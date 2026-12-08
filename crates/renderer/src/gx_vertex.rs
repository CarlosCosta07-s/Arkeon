//! Execução inicial de atributos, posições e listas de vértices da Geometry Engine DS.
//!
//! Este estágio transforma VTX commands em triângulos clip-space usando as
//! matrizes GX, recorta no volume homogêneo e oferece rasterização de cor ou
//! textura no framebuffer de software. Materiais, iluminação e culling ainda
//! não cobrem todas as regras da Geometry Engine DS.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::mem;

use crate::g3d::{
    FX32_ONE, G3dClipVertex, G3dError, G3dFrameBuffer, G3dMatrix4, clip_triangle_homogeneous,
};
use crate::g3d_texture::{G3dTexture, G3dTextureError};
use crate::vram::Vram;
use crate::gx_fifo::{GxCommand, GxCommandStreamError, GxOpcode, decode_gx_command_stream};
use crate::gx_matrix::{GxMatrixEngine, GxMatrixError};

/// Tipo de lista definido pelos dois bits menos significativos de BEGIN_VTXS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum GxPrimitiveMode {
    /// Triângulos independentes; cada três vértices formam uma face.
    Triangles = 0,
    /// Quadriláteros independentes; cada quatro vértices formam uma face.
    Quads = 1,
    /// Faixa de triângulos com winding alternado.
    TriangleStrip = 2,
    /// Faixa de quadriláteros definida por pares de vértices.
    QuadStrip = 3,
}

impl GxPrimitiveMode {
    const fn from_parameter(parameter: u32) -> Self {
        match parameter & 0x3 {
            0 => Self::Triangles,
            1 => Self::Quads,
            2 => Self::TriangleStrip,
            _ => Self::QuadStrip,
        }
    }
}

/// Vértice emitido pelo estágio GX, já transformado para clip-space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GxVertex {
    /// Posição homogênea XYZW no espaço de clip, formato fx32.
    pub clip_position: [i32; 4],
    /// Cor RGB expandida de 5 para 8 bits por canal; alpha provisório opaco.
    pub color: [u8; 4],
    /// Coordenadas S/T assinadas, preservadas com quatro bits fracionários.
    pub texture_coordinates: [i16; 2],
    /// Normal assinada de 10 bits preservada no formato nativo do comando.
    pub normal: [i16; 3],
}

impl GxVertex {
    /// Converte a posição/cor para a estrutura usada pelo clipping homogêneo.
    #[must_use]
    pub const fn clip_vertex(self) -> G3dClipVertex {
        G3dClipVertex::with_texture_coordinates(
            self.clip_position,
            self.color,
            [
                i32::from(self.texture_coordinates[0]),
                i32::from(self.texture_coordinates[1]),
            ],
        )
    }
}

/// Registradores de material que pertencem ao polígono emitido pelo GX.
///
/// Os valores são mantidos crus para que os próximos estágios de rasterização
/// possam interpretar os bits de alpha/culling/modo, formato e paleta de
/// textura sem perder informação do display list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GxPolygonState {
    /// POLYGON_ATTR ativo no BEGIN_VTXS que iniciou a primitiva.
    pub attributes: u32,
    /// TEXIMAGE_PARAM ativo quando o polígono foi construído.
    pub texture_image_parameters: u32,
    /// PLTT_BASE ativo quando o polígono foi construído.
    pub texture_palette_base: u32,
}

impl GxPolygonState {
    /// Alpha de 5 bits do registrador POLYGON_ATTR.
    #[must_use]
    pub const fn alpha(self) -> u8 {
        ((self.attributes >> 16) & 0x1F) as u8
    }

    /// Modo de rasterização: modulate, decal, toon ou shadow.
    #[must_use]
    pub const fn polygon_mode(self) -> u8 {
        ((self.attributes >> 4) & 0x03) as u8
    }

    /// Modo de culling de faces codificado nos bits 6–7.
    #[must_use]
    pub const fn culling_mode(self) -> u8 {
        ((self.attributes >> 6) & 0x03) as u8
    }

    /// Formato de textura DS codificado em TEXIMAGE_PARAM.
    #[must_use]
    pub const fn texture_format(self) -> u8 {
        ((self.texture_image_parameters >> 26) & 0x07) as u8
    }

    /// Indica se o polígono solicita uma textura.
    #[must_use]
    pub const fn textured(self) -> bool {
        self.texture_format() != 0
    }

    /// Largura da textura em texels, conforme o expoente de TEXIMAGE_PARAM.
    #[must_use]
    pub const fn texture_width(self) -> u16 {
        8 << ((self.texture_image_parameters >> 20) & 0x07)
    }

    /// Altura da textura em texels, conforme o expoente de TEXIMAGE_PARAM.
    #[must_use]
    pub const fn texture_height(self) -> u16 {
        8 << ((self.texture_image_parameters >> 23) & 0x07)
    }

    /// Endereço de início no slot Texture, em bytes.
    #[must_use]
    pub const fn texture_address(self) -> usize {
        ((self.texture_image_parameters & 0xFFFF) << 3) as usize
    }

    /// Indica se a entrada de paleta zero deve ser transparente.
    #[must_use]
    pub const fn color_zero_transparent(self) -> bool {
        self.texture_image_parameters & (1 << 29) != 0
    }

    /// Indica se coordenadas S devem repetir.
    #[must_use]
    pub const fn repeat_s(self) -> bool {
        self.texture_image_parameters & (1 << 16) != 0
    }

    /// Indica se coordenadas T devem repetir.
    #[must_use]
    pub const fn repeat_t(self) -> bool {
        self.texture_image_parameters & (1 << 17) != 0
    }

    /// Indica se o eixo S alterna espelhamento a cada período.
    #[must_use]
    pub const fn flip_s(self) -> bool {
        self.texture_image_parameters & (1 << 18) != 0
    }

    /// Indica se o eixo T alterna espelhamento a cada período.
    #[must_use]
    pub const fn flip_t(self) -> bool {
        self.texture_image_parameters & (1 << 19) != 0
    }

    /// Modo de transformação de coordenadas de textura (bits 30–31).
    #[must_use]
    pub const fn texture_coordinate_transform_mode(self) -> u8 {
        ((self.texture_image_parameters >> 30) & 0x03) as u8
    }

    /// Indica se o polígono aceita faces de frente (POLYGON_ATTR bit 7).
    #[must_use]
    pub const fn draws_front_faces(self) -> bool {
        self.attributes & (1 << 7) != 0
    }

    /// Indica se o polígono aceita faces de trás (POLYGON_ATTR bit 6).
    #[must_use]
    pub const fn draws_back_faces(self) -> bool {
        self.attributes & (1 << 6) != 0
    }

    /// Identificador de polígono (bits 24–29).
    #[must_use]
    pub const fn polygon_id(self) -> u8 {
        ((self.attributes >> 24) & 0x3F) as u8
    }

    /// Máscara de luz ativada (bits 0–3).
    #[must_use]
    pub const fn light_mask(self) -> u8 {
        (self.attributes & 0x0F) as u8
    }

    /// Ativa a escrita de profundidade para polígonos transparentes.
    #[must_use]
    pub const fn update_depth_for_translucent(self) -> bool {
        self.attributes & (1 << 11) != 0
    }

    /// Aceita fragmentos com profundidade igual à armazenada.
    #[must_use]
    pub const fn depth_equal_test(self) -> bool {
        self.attributes & (1 << 14) != 0
    }

    /// Indica participação do polígono no efeito de fog.
    #[must_use]
    pub const fn fog_enabled(self) -> bool {
        self.attributes & (1 << 15) != 0
    }
}

/// Triângulo construído a partir de uma lista GX.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GxTriangle {
    /// Três vértices em ordem, incluindo winding para culling futuro.
    pub vertices: [GxVertex; 3],
    /// Snapshot dos registradores de material deste polígono.
    pub state: GxPolygonState,
}

/// Erro ao executar comandos de atributos e vértices GX.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GxVertexError {
    /// Número de palavras recebido diferente do especificado pelo opcode.
    InvalidParameterCount {
        /// Opcode original.
        opcode: u8,
        /// Quantidade requerida.
        expected: usize,
        /// Quantidade recebida.
        actual: usize,
    },
    /// Um comando de posição foi emitido fora de BEGIN_VTXS/END_VTXS.
    VertexOutsideList(u8),
    /// Um teste de caixa/posição não pode sobrescrever estado durante uma lista aberta.
    TestCommandInsideVertexList(u8),
    /// O comando pertence a uma parte do GX ainda não executada neste módulo.
    UnsupportedOpcode(u8),
    /// VTX_DIFF ultrapassou o intervalo de coordenadas assinadas de 16 bits.
    CoordinateOverflow,
    /// Falha ao reservar memória para vértices ou triângulos.
    AllocationFailed,
    /// Erro na execução das operações matriciais.
    Matrix(GxMatrixError),
    /// Erro ao transformar uma posição homogênea.
    Geometry(G3dError),
    /// Erro ao decodificar ou resolver uma textura DS.
    Texture(G3dTextureError),
    /// Modo de transformação S/T ainda não implementado pelo renderer.
    UnsupportedTextureCoordinateTransform(u8),
    /// Erro ao decodificar command words do fluxo.
    CommandStream(GxCommandStreamError),
}

impl Display for GxVertexError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidParameterCount {
                opcode,
                expected,
                actual,
            } => write!(
                formatter,
                "opcode GX 0x{opcode:02X} exige {expected} parâmetros, recebeu {actual}"
            ),
            Self::VertexOutsideList(opcode) => write!(
                formatter,
                "opcode GX 0x{opcode:02X} emitiu vértice fora de uma lista"
            ),
            Self::TestCommandInsideVertexList(opcode) => write!(
                formatter,
                "opcode de teste GX 0x{opcode:02X} não pode ser executado dentro de uma lista"
            ),
            Self::UnsupportedOpcode(opcode) => write!(
                formatter,
                "opcode GX 0x{opcode:02X} ainda não é executado pelo estágio de vértices"
            ),
            Self::CoordinateOverflow => {
                write!(
                    formatter,
                    "VTX_DIFF excedeu o intervalo de coordenadas de 16 bits"
                )
            }
            Self::AllocationFailed => {
                write!(
                    formatter,
                    "não foi possível reservar memória para geometria GX"
                )
            }
            Self::Matrix(error) => write!(formatter, "matriz GX: {error}"),
            Self::Geometry(error) => write!(formatter, "transformação 3D: {error}"),
            Self::Texture(error) => write!(formatter, "textura GX: {error}"),
            Self::UnsupportedTextureCoordinateTransform(mode) => {
                write!(formatter, "modo de transformação de textura GX não suportado: {mode}")
            }
            Self::CommandStream(error) => write!(formatter, "fluxo GX: {error}"),
        }
    }
}

impl Error for GxVertexError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Matrix(error) => Some(error),
            Self::Geometry(error) => Some(error),
            Self::Texture(error) => Some(error),
            Self::CommandStream(error) => Some(error),
            Self::InvalidParameterCount { .. }
            | Self::VertexOutsideList(_)
            | Self::TestCommandInsideVertexList(_)
            | Self::UnsupportedOpcode(_)
            | Self::CoordinateOverflow
            | Self::AllocationFailed
            | Self::UnsupportedTextureCoordinateTransform(_) => None,
        }
    }
}

impl From<GxMatrixError> for GxVertexError {
    fn from(error: GxMatrixError) -> Self {
        Self::Matrix(error)
    }
}

impl From<G3dError> for GxVertexError {
    fn from(error: G3dError) -> Self {
        Self::Geometry(error)
    }
}

impl From<G3dTextureError> for GxVertexError {
    fn from(error: G3dTextureError) -> Self {
        Self::Texture(error)
    }
}

impl From<GxCommandStreamError> for GxVertexError {
    fn from(error: GxCommandStreamError) -> Self {
        Self::CommandStream(error)
    }
}

/// Estado incremental para comandos de posição, atributos e primitivas GX.
#[derive(Debug, Clone)]
pub struct GxVertexEngine {
    matrices: GxMatrixEngine,
    position: [i32; 3],
    color: [u8; 4],
    texture_coordinates: [i16; 2],
    normal: [i16; 3],
    primitive_mode: Option<GxPrimitiveMode>,
    list_vertices: Vec<GxVertex>,
    triangles: Vec<GxTriangle>,
    polygon_attributes: u32,
    pending_polygon_attributes: u32,
    texture_image_parameters: u32,
    texture_palette_base: u32,
    position_test_result: [i32; 4],
    vector_test_result: [i16; 3],
    box_test_result: bool,
}

impl Default for GxVertexEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl GxVertexEngine {
    /// Cria o estágio com matrizes identidade e atributos neutros de software.
    #[must_use]
    pub fn new() -> Self {
        Self {
            matrices: GxMatrixEngine::new(),
            position: [0, 0, 0],
            color: [255, 255, 255, 255],
            texture_coordinates: [0, 0],
            normal: [0, 0, 0],
            primitive_mode: None,
            list_vertices: Vec::new(),
            triangles: Vec::new(),
            polygon_attributes: 0,
            pending_polygon_attributes: 0,
            texture_image_parameters: 0,
            texture_palette_base: 0,
            position_test_result: [0; 4],
            vector_test_result: [0; 3],
            box_test_result: false,
        }
    }

    /// Estado matricial controlado pelos comandos MTX_*.
    #[must_use]
    pub const fn matrices(&self) -> &GxMatrixEngine {
        &self.matrices
    }

    /// Resultado XYZW do último POS_TEST, em fx32.
    #[must_use]
    pub const fn position_test_result(&self) -> [i32; 4] {
        self.position_test_result
    }

    /// Resultado XYZ do último VEC_TEST, em signed 4.12.
    #[must_use]
    pub const fn vector_test_result(&self) -> [i16; 3] {
        self.vector_test_result
    }

    /// Resultado de interseção do último BOX_TEST.
    #[must_use]
    pub const fn box_test_result(&self) -> bool {
        self.box_test_result
    }

    /// Aplica o acknowledge W1C de GXSTAT ao estado de matrizes.
    pub fn acknowledge_gxstat_write(&mut self) {
        self.matrices.acknowledge_gxstat_write();
    }

    /// Última posição local XYZ, em fx32.
    #[must_use]
    pub const fn current_position(&self) -> [i32; 3] {
        self.position
    }

    /// Modo ativo da lista de primitivas.
    #[must_use]
    pub const fn primitive_mode(&self) -> Option<GxPrimitiveMode> {
        self.primitive_mode
    }

    /// Triângulos produzidos desde a última chamada de take_triangles.
    #[must_use]
    pub fn triangles(&self) -> &[GxTriangle] {
        &self.triangles
    }

    /// Vértices ainda acumulados na lista atual, antes de completar a primitiva.
    #[must_use]
    pub fn pending_vertices(&self) -> &[GxVertex] {
        &self.list_vertices
    }

    /// Decodifica e executa uma sequência de command words já delimitada.
    ///
    /// O fluxo usa o layout compacto do FIFO/display-list. A aplicação não é
    /// transacional: se um comando posterior falhar, os comandos anteriores
    /// já terão atualizado o estado do executor.
    ///
    /// # Errors
    ///
    /// Retorna erro de enquadramento, matriz, atributos, posição ou opcode
    /// ainda não implementado.
    pub fn apply_words(&mut self, words: &[u32]) -> Result<(), GxVertexError> {
        let commands = decode_gx_command_stream(words)?;
        for command in &commands {
            self.apply(command)?;
        }
        Ok(())
    }

    /// Aplica uma instrução GX ao estado de matrizes ou da lista de vértices.
    ///
    /// Os atributos de cor, normal e UV são mantidos entre vértices. Cada
    /// comando VTX atualiza a posição e emite imediatamente um vértice,
    /// conforme o comportamento documentado do hardware.
    ///
    /// # Errors
    ///
    /// Retorna erro para parâmetro inválido, vértice fora de lista, delta fora
    /// do intervalo, comando ainda não implementado ou falha de transformação.
    pub fn apply(&mut self, command: &GxCommand) -> Result<(), GxVertexError> {
        let expected = command.opcode.parameter_count();
        if command.parameters.len() != expected {
            return Err(GxVertexError::InvalidParameterCount {
                opcode: command.raw_opcode,
                expected,
                actual: command.parameters.len(),
            });
        }

        match command.opcode {
            GxOpcode::NoOp => Ok(()),
            GxOpcode::MatrixMode
            | GxOpcode::PushMatrix
            | GxOpcode::PopMatrix
            | GxOpcode::StoreMatrix
            | GxOpcode::RestoreMatrix
            | GxOpcode::Identity
            | GxOpcode::LoadMatrix4x4
            | GxOpcode::LoadMatrix4x3
            | GxOpcode::MultiplyMatrix4x4
            | GxOpcode::MultiplyMatrix4x3
            | GxOpcode::MultiplyMatrix3x3
            | GxOpcode::Scale
            | GxOpcode::Translate => self.matrices.apply(command).map_err(Into::into),
            GxOpcode::Color => {
                self.color = decode_color(command.parameters[0]);
                Ok(())
            }
            GxOpcode::Normal => {
                let parameter = command.parameters[0];
                self.normal = [
                    sign_extend(parameter & 0x3FF, 10) as i16,
                    sign_extend((parameter >> 10) & 0x3FF, 10) as i16,
                    sign_extend((parameter >> 20) & 0x3FF, 10) as i16,
                ];
                Ok(())
            }
            GxOpcode::TexCoord => {
                let parameter = command.parameters[0];
                self.texture_coordinates =
                    [parameter as u16 as i16, (parameter >> 16) as u16 as i16];
                Ok(())
            }
            GxOpcode::PolygonAttributes => {
                self.pending_polygon_attributes = command.parameters[0];
                Ok(())
            }
            GxOpcode::TextureImageParameters => {
                self.texture_image_parameters = command.parameters[0];
                Ok(())
            }
            GxOpcode::TexturePaletteBase => {
                self.texture_palette_base = command.parameters[0];
                Ok(())
            }
            GxOpcode::BeginVertices => {
                self.end_vertex_list();
                self.polygon_attributes = self.pending_polygon_attributes;
                self.primitive_mode = Some(GxPrimitiveMode::from_parameter(command.parameters[0]));
                Ok(())
            }
            // END_VTXS is a compatibility dummy on real DS hardware.
            GxOpcode::EndVertices => Ok(()),
            // SWAP_BUFFERS is the frame boundary for the current geometry list.
            GxOpcode::SwapBuffers => {
                self.end_vertex_list();
                Ok(())
            }
            GxOpcode::Vertex16
            | GxOpcode::Vertex10
            | GxOpcode::VertexXY
            | GxOpcode::VertexXZ
            | GxOpcode::VertexYZ
            | GxOpcode::VertexRelative => self.apply_position_command(command),
            GxOpcode::BoxTest => self.apply_box_test(command),
            GxOpcode::PositionTest => self.apply_position_test(command),
            GxOpcode::VectorTest => self.apply_vector_test(command),
            _ => Err(GxVertexError::UnsupportedOpcode(command.raw_opcode)),
        }
    }

    /// Fecha a lista atual e devolve os triângulos acumulados.
    ///
    /// Primitivas separadas incompletas são descartadas. Faixas já produziram
    /// seus triângulos à medida que os vértices chegaram.
    pub fn take_triangles(&mut self) -> Vec<GxTriangle> {
        self.end_vertex_list();
        mem::take(&mut self.triangles)
    }

    /// Recorta e rasteriza a geometria usando somente cor de vértice.
    ///
    /// Este caminho permanece como fallback e como referência determinística
    /// para primitivas sem textura. O framebuffer não é limpo automaticamente.
    pub fn rasterize_into(&self, target: &mut G3dFrameBuffer) -> Result<usize, GxVertexError> {
        self.rasterize_internal(target, None)
    }

    /// Recorta e rasteriza as primitivas, resolvendo texturas nos slots de VRAM.
    ///
    /// Texturas são decodificadas uma vez por par TEXIMAGE_PARAM/PLTT_BASE
    /// durante a chamada e reutilizadas por todos os triângulos equivalentes.
    /// Modulate e decal usam sampling nearest e interpolação perspective-correct.
    ///
    /// # Errors
    ///
    /// Retorna erro para textura ausente/corrompida, modo de coordenadas S/T
    /// ainda não implementado, toon/shadow ou falha de clipping/projeção.
    pub fn rasterize_textured_into(
        &self,
        target: &mut G3dFrameBuffer,
        vram: &Vram,
    ) -> Result<usize, GxVertexError> {
        self.rasterize_internal(target, Some(vram))
    }

    fn rasterize_internal(
        &self,
        target: &mut G3dFrameBuffer,
        vram: Option<&Vram>,
    ) -> Result<usize, GxVertexError> {
        let width = target.width();
        let height = target.height();
        let mut written_pixels = 0_usize;
        let mut texture_cache: Vec<((u32, u32), G3dTexture)> = Vec::new();

        for triangle in &self.triangles {
            let textured = triangle.state.textured() && vram.is_some();
            if textured && triangle.state.texture_coordinate_transform_mode() > 1 {
                return Err(GxVertexError::UnsupportedTextureCoordinateTransform(
                    triangle.state.texture_coordinate_transform_mode(),
                ));
            }

            let clipped =
                clip_triangle_homogeneous(triangle.vertices.map(GxVertex::clip_vertex))?;
            if clipped.len() < 3 {
                continue;
            }

            let mut projected = Vec::new();
            projected
                .try_reserve_exact(clipped.len())
                .map_err(|_| GxVertexError::AllocationFailed)?;
            let mut invalid_clip_w = false;

            for vertex in clipped {
                match G3dMatrix4::project_with_texture_coordinates(
                    vertex.position,
                    vertex.color,
                    vertex.texture_coordinates,
                    width,
                    height,
                ) {
                    Ok(screen_vertex) => projected.push(screen_vertex),
                    Err(G3dError::InvalidClipW) => {
                        invalid_clip_w = true;
                        break;
                    }
                    Err(error) => return Err(GxVertexError::Geometry(error)),
                }
            }

            if invalid_clip_w || projected.len() < 3 {
                continue;
            }

            if textured {
                let state = triangle.state;
                let key = (
                    state.texture_image_parameters,
                    state.texture_palette_base,
                );
                let texture_index = if let Some(index) =
                    texture_cache.iter().position(|(cached_key, _)| *cached_key == key)
                {
                    index
                } else {
                    let texture = G3dTexture::decode_from_vram(
                        vram.expect("textured path has a VRAM reference"),
                        key.0,
                        key.1,
                    )?;
                    texture_cache
                        .try_reserve(1)
                        .map_err(|_| GxVertexError::AllocationFailed)?;
                    texture_cache.push((key, texture));
                    texture_cache.len() - 1
                };
                let texture = &texture_cache[texture_index].1;

                for index in 1..projected.len() - 1 {
                    written_pixels = written_pixels.saturating_add(
                        target.draw_textured_triangle(
                            projected[0],
                            projected[index],
                            projected[index + 1],
                            texture,
                            state.repeat_s(),
                            state.repeat_t(),
                            state.flip_s(),
                            state.flip_t(),
                            state.alpha(),
                            state.polygon_mode(),
                            state.depth_equal_test(),
                            state.update_depth_for_translucent(),
                        )?,
                    );
                }
            } else {
                for index in 1..projected.len() - 1 {
                    written_pixels = written_pixels.saturating_add(target.draw_triangle(
                        projected[0],
                        projected[index],
                        projected[index + 1],
                    ));
                }
            }
        }

        Ok(written_pixels)
    }

    fn apply_position_test(&mut self, command: &GxCommand) -> Result<(), GxVertexError> {
        if self.primitive_mode.is_some() {
            return Err(GxVertexError::TestCommandInsideVertexList(
                command.raw_opcode,
            ));
        }
        let packed_xy = command.parameters[0];
        let packed_z = command.parameters[1];
        let x = signed_i16(packed_xy);
        let y = signed_i16(packed_xy >> 16);
        let z = signed_i16(packed_z);
        self.position = [x, y, z];

        let position = self
            .matrices
            .position()
            .transform_homogeneous([x, y, z, FX32_ONE])?;
        self.position_test_result = self.matrices.projection().transform_homogeneous(position)?;
        Ok(())
    }

    fn apply_vector_test(&mut self, command: &GxCommand) -> Result<(), GxVertexError> {
        let packed = command.parameters[0];
        // Entrada signed 1.9 convertida para FX32 (20.12).
        let vector = [
            sign_extend(packed & 0x3FF, 10) << 3,
            sign_extend((packed >> 10) & 0x3FF, 10) << 3,
            sign_extend((packed >> 20) & 0x3FF, 10) << 3,
            0,
        ];
        let transformed = self.matrices.directional().transform_homogeneous(vector)?;
        self.vector_test_result = [
            transformed[0] as i16,
            transformed[1] as i16,
            transformed[2] as i16,
        ];
        Ok(())
    }

    fn apply_box_test(&mut self, command: &GxCommand) -> Result<(), GxVertexError> {
        if self.primitive_mode.is_some() {
            return Err(GxVertexError::TestCommandInsideVertexList(
                command.raw_opcode,
            ));
        }
        // Origem XYZ e extensões X/Y/Z assinadas em 4.12.
        let p0 = command.parameters[0];
        let p1 = command.parameters[1];
        let p2 = command.parameters[2];
        let origin = [signed_i16(p0), signed_i16(p0 >> 16), signed_i16(p1)];
        let extent = [signed_i16(p1 >> 16), signed_i16(p2), signed_i16(p2 >> 16)];

        let mut clip_corners = [[0_i32; 4]; 8];
        for (index, corner) in clip_corners.iter_mut().enumerate() {
            let x = if index & 1 == 0 {
                origin[0]
            } else {
                origin[0]
                    .checked_add(extent[0])
                    .ok_or(GxVertexError::CoordinateOverflow)?
            };
            let y = if index & 2 == 0 {
                origin[1]
            } else {
                origin[1]
                    .checked_add(extent[1])
                    .ok_or(GxVertexError::CoordinateOverflow)?
            };
            let z = if index & 4 == 0 {
                origin[2]
            } else {
                origin[2]
                    .checked_add(extent[2])
                    .ok_or(GxVertexError::CoordinateOverflow)?
            };
            let position = self
                .matrices
                .position()
                .transform_homogeneous([x, y, z, FX32_ONE])?;
            *corner = self.matrices.projection().transform_homogeneous(position)?;
        }

        // Rejeição conservadora: fora se todos os oito cantos falharem no mesmo plano.
        // A verificação SAT completa e flags de polígonos continuam futuros.
        self.box_test_result = true;
        for plane in 0..6 {
            let all_outside = clip_corners.iter().all(|corner| {
                let x = i64::from(corner[0]);
                let y = i64::from(corner[1]);
                let z = i64::from(corner[2]);
                let w = i64::from(corner[3]);
                match plane {
                    0 => x + w < 0,
                    1 => w - x < 0,
                    2 => y + w < 0,
                    3 => w - y < 0,
                    4 => z + w < 0,
                    _ => w - z < 0,
                }
            });
            if all_outside {
                self.box_test_result = false;
                break;
            }
        }
        Ok(())
    }

    fn current_polygon_state(&self) -> GxPolygonState {
        GxPolygonState {
            attributes: self.polygon_attributes,
            texture_image_parameters: self.texture_image_parameters,
            texture_palette_base: self.texture_palette_base,
        }
    }

    fn end_vertex_list(&mut self) {
        self.primitive_mode = None;
        self.list_vertices.clear();
    }

    fn apply_position_command(&mut self, command: &GxCommand) -> Result<(), GxVertexError> {
        if self.primitive_mode.is_none() {
            return Err(GxVertexError::VertexOutsideList(command.raw_opcode));
        }
        let parameter = command.parameters[0];
        match command.opcode {
            GxOpcode::Vertex16 => {
                let second = command.parameters[1];
                self.position = [
                    signed_i16(parameter),
                    signed_i16(parameter >> 16),
                    signed_i16(second),
                ];
            }
            GxOpcode::Vertex10 => {
                self.position = [
                    sign_extend(parameter & 0x3FF, 10) << 6,
                    sign_extend((parameter >> 10) & 0x3FF, 10) << 6,
                    sign_extend((parameter >> 20) & 0x3FF, 10) << 6,
                ];
            }
            GxOpcode::VertexXY => {
                self.position[0] = signed_i16(parameter);
                self.position[1] = signed_i16(parameter >> 16);
            }
            GxOpcode::VertexXZ => {
                self.position[0] = signed_i16(parameter);
                self.position[2] = signed_i16(parameter >> 16);
            }
            GxOpcode::VertexYZ => {
                self.position[1] = signed_i16(parameter);
                self.position[2] = signed_i16(parameter >> 16);
            }
            GxOpcode::VertexRelative => {
                // The 10-bit signed fields are sign-extended directly into
                // the 16-bit FX12 coordinate register. Their effective range
                // is only +/- 0.125; no left shift is performed.
                let deltas = [
                    sign_extend(parameter & 0x3FF, 10),
                    sign_extend((parameter >> 10) & 0x3FF, 10),
                    sign_extend((parameter >> 20) & 0x3FF, 10),
                ];
                let mut next_position = self.position;
                for (coordinate, delta) in next_position.iter_mut().zip(deltas) {
                    let value = coordinate
                        .checked_add(delta)
                        .ok_or(GxVertexError::CoordinateOverflow)?;
                    if !(i16::MIN as i32..=i16::MAX as i32).contains(&value) {
                        return Err(GxVertexError::CoordinateOverflow);
                    }
                    *coordinate = value;
                }
                self.position = next_position;
            }
            _ => return Err(GxVertexError::UnsupportedOpcode(command.raw_opcode)),
        }

        self.emit_vertex(command.raw_opcode)
    }

    fn emit_vertex(&mut self, raw_opcode: u8) -> Result<(), GxVertexError> {
        let Some(mode) = self.primitive_mode else {
            return Err(GxVertexError::VertexOutsideList(raw_opcode));
        };

        let local_position = [
            self.position[0],
            self.position[1],
            self.position[2],
            FX32_ONE,
        ];
        let view_position = self
            .matrices
            .position()
            .transform_homogeneous(local_position)?;
        let clip_position = self
            .matrices
            .projection()
            .transform_homogeneous(view_position)?;

        self.list_vertices
            .try_reserve(1)
            .map_err(|_| GxVertexError::AllocationFailed)?;
        let mut texture_coordinates = self.texture_coordinates;
        let transform_mode = ((self.texture_image_parameters >> 30) & 0x03) as u8;
        if transform_mode == 1 {
            let transformed = self.matrices.texture().transform_homogeneous([
                i32::from(texture_coordinates[0]) << 8,
                i32::from(texture_coordinates[1]) << 8,
                0,
                FX32_ONE,
            ])?;
            texture_coordinates = [
                i16::try_from(transformed[0] >> 8)
                    .map_err(|_| GxVertexError::CoordinateOverflow)?,
                i16::try_from(transformed[1] >> 8)
                    .map_err(|_| GxVertexError::CoordinateOverflow)?,
            ];
        }

        self.list_vertices.push(GxVertex {
            clip_position,
            color: self.color,
            texture_coordinates,
            normal: self.normal,
        });

        self.assemble_primitive(mode)
    }

    fn assemble_primitive(&mut self, mode: GxPrimitiveMode) -> Result<(), GxVertexError> {
        let count = self.list_vertices.len();
        match mode {
            GxPrimitiveMode::Triangles if count >= 3 && count.is_multiple_of(3) => {
                let triangle = [
                    self.list_vertices[count - 3],
                    self.list_vertices[count - 2],
                    self.list_vertices[count - 1],
                ];
                self.push_triangle(triangle)
            }
            GxPrimitiveMode::Quads if count >= 4 && count.is_multiple_of(4) => {
                let quad = [
                    self.list_vertices[count - 4],
                    self.list_vertices[count - 3],
                    self.list_vertices[count - 2],
                    self.list_vertices[count - 1],
                ];
                self.push_quad([quad[0], quad[1], quad[2], quad[3]])
            }
            GxPrimitiveMode::TriangleStrip if count >= 3 => {
                let triangle = if count % 2 == 1 {
                    [
                        self.list_vertices[count - 3],
                        self.list_vertices[count - 2],
                        self.list_vertices[count - 1],
                    ]
                } else {
                    [
                        self.list_vertices[count - 2],
                        self.list_vertices[count - 3],
                        self.list_vertices[count - 1],
                    ]
                };
                self.push_triangle(triangle)
            }
            GxPrimitiveMode::QuadStrip if count >= 4 && count.is_multiple_of(2) => {
                let quad = [
                    self.list_vertices[count - 4],
                    self.list_vertices[count - 3],
                    self.list_vertices[count - 1],
                    self.list_vertices[count - 2],
                ];
                self.push_quad(quad)
            }
            _ => Ok(()),
        }
    }

    fn push_triangle(&mut self, vertices: [GxVertex; 3]) -> Result<(), GxVertexError> {
        self.triangles
            .try_reserve(1)
            .map_err(|_| GxVertexError::AllocationFailed)?;
        self.triangles.push(GxTriangle {
            vertices,
            state: self.current_polygon_state(),
        });
        Ok(())
    }

    fn push_quad(&mut self, vertices: [GxVertex; 4]) -> Result<(), GxVertexError> {
        self.triangles
            .try_reserve(2)
            .map_err(|_| GxVertexError::AllocationFailed)?;
        let state = self.current_polygon_state();
        self.triangles.push(GxTriangle {
            vertices: [vertices[0], vertices[1], vertices[2]],
            state,
        });
        self.triangles.push(GxTriangle {
            vertices: [vertices[0], vertices[2], vertices[3]],
            state,
        });
        Ok(())
    }
}

fn decode_color(parameter: u32) -> [u8; 4] {
    let expand = |value: u32| ((value << 3) | (value >> 2)) as u8;
    [
        expand(parameter & 0x1F),
        expand((parameter >> 5) & 0x1F),
        expand((parameter >> 10) & 0x1F),
        255,
    ]
}

fn sign_extend(value: u32, bits: u32) -> i32 {
    let shift = 32 - bits;
    ((value << shift) as i32) >> shift
}

fn signed_i16(value: u32) -> i32 {
    i32::from(value as u16 as i16)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(opcode: GxOpcode, parameters: &[u32]) -> GxCommand {
        GxCommand {
            raw_opcode: opcode as u8,
            opcode,
            parameters: parameters.to_vec(),
        }
    }

    fn begin(engine: &mut GxVertexEngine, mode: u32) {
        engine
            .apply(&command(GxOpcode::BeginVertices, &[mode]))
            .unwrap();
    }

    fn vertex16(x: i16, y: i16, z: i16) -> GxCommand {
        command(
            GxOpcode::Vertex16,
            &[
                u32::from(x as u16) | (u32::from(y as u16) << 16),
                u32::from(z as u16),
            ],
        )
    }

    #[test]
    fn vertex16_uses_signed_fx12_coordinates_and_position_projection_matrices() {
        let mut engine = GxVertexEngine::new();
        begin(&mut engine, 0);
        engine.apply(&command(GxOpcode::MatrixMode, &[1])).unwrap();
        engine
            .apply(&command(GxOpcode::Translate, &[FX32_ONE as u32, 0, 0]))
            .unwrap();
        engine.apply(&command(GxOpcode::MatrixMode, &[0])).unwrap();
        engine
            .apply(&command(GxOpcode::Translate, &[0, FX32_ONE as u32, 0]))
            .unwrap();
        engine.apply(&vertex16(FX32_ONE as i16, 0, 0)).unwrap();

        let triangles = engine.take_triangles();
        assert!(triangles.is_empty());

        begin(&mut engine, 0);
        engine.apply(&vertex16(0, 0, 0)).unwrap();
        engine.apply(&vertex16(FX32_ONE as i16, 0, 0)).unwrap();
        engine.apply(&vertex16(0, FX32_ONE as i16, 0)).unwrap();
        let triangle = engine.take_triangles()[0];
        assert_eq!(
            triangle.vertices[0].clip_position,
            [FX32_ONE, FX32_ONE, 0, FX32_ONE]
        );
        assert_eq!(
            triangle.vertices[1].clip_position,
            [2 * FX32_ONE, FX32_ONE, 0, FX32_ONE]
        );
    }

    #[test]
    fn polygon_state_is_snapshotted_and_polygon_attributes_wait_for_next_begin() {
        let mut engine = GxVertexEngine::new();
        let first_attributes = (19_u32 << 16) | (1 << 6) | (1 << 11) | (1 << 15);
        let first_texture = (4_u32 << 26) | (1 << 16) | (1 << 17) | (1 << 29);
        let first_palette = 0x123;

        engine
            .apply(&command(GxOpcode::PolygonAttributes, &[first_attributes]))
            .unwrap();
        engine
            .apply(&command(GxOpcode::TextureImageParameters, &[first_texture]))
            .unwrap();
        engine
            .apply(&command(GxOpcode::TexturePaletteBase, &[first_palette]))
            .unwrap();

        begin(&mut engine, 0);
        engine.apply(&vertex16(0, 0, 0)).unwrap();
        engine.apply(&vertex16(FX32_ONE as i16, 0, 0)).unwrap();
        engine.apply(&vertex16(0, FX32_ONE as i16, 0)).unwrap();

        // POLYGON_ATTR não muda a primitiva que já começou.
        let second_attributes = 7_u32 << 16;
        engine
            .apply(&command(GxOpcode::PolygonAttributes, &[second_attributes]))
            .unwrap();
        let first = engine.take_triangles().remove(0);
        assert_eq!(first.state.attributes, first_attributes);
        assert_eq!(first.state.texture_image_parameters, first_texture);
        assert_eq!(first.state.texture_palette_base, first_palette);
        assert_eq!(first.state.alpha(), 19);
        assert_eq!(first.state.culling_mode(), 1);
        assert_eq!(first.state.texture_format(), 4);
        assert!(first.state.textured());
        assert_eq!(first.state.texture_width(), 8);
        assert_eq!(first.state.texture_height(), 8);
        assert!(first.state.repeat_s());
        assert!(first.state.repeat_t());
        assert!(first.state.color_zero_transparent());
        assert!(first.state.draws_back_faces());
        assert!(!first.state.draws_front_faces());
        assert_eq!(first.state.polygon_id(), 0);
        assert!(first.state.update_depth_for_translucent());
        assert!(!first.state.depth_equal_test());
        assert!(first.state.fog_enabled());

        begin(&mut engine, 0);
        engine.apply(&vertex16(0, 0, 0)).unwrap();
        engine.apply(&vertex16(FX32_ONE as i16, 0, 0)).unwrap();
        engine.apply(&vertex16(0, FX32_ONE as i16, 0)).unwrap();
        let second = engine.take_triangles().remove(0);
        assert_eq!(second.state.attributes, second_attributes);
    }

    #[test]
    fn end_vertices_is_a_hardware_no_op_inside_an_open_list() {
        let mut engine = GxVertexEngine::new();
        begin(&mut engine, 0);
        engine.apply(&vertex16(0, 0, 0)).unwrap();
        engine.apply(&command(GxOpcode::EndVertices, &[])).unwrap();
        assert_eq!(engine.primitive_mode(), Some(GxPrimitiveMode::Triangles));
        engine.apply(&vertex16(FX32_ONE as i16, 0, 0)).unwrap();
        engine.apply(&vertex16(0, FX32_ONE as i16, 0)).unwrap();

        assert_eq!(engine.triangles().len(), 1);
    }

    #[test]
    fn vertex10_expands_six_fractional_bits_to_fx12() {
        let mut engine = GxVertexEngine::new();
        begin(&mut engine, 0);
        let parameter = 64_u32 | (0x3C0_u32 << 10);
        engine
            .apply(&command(GxOpcode::Vertex10, &[parameter]))
            .unwrap();

        assert_eq!(engine.current_position(), [FX32_ONE, -FX32_ONE, 0]);
    }

    #[test]
    fn vertex16_sign_extends_all_three_coordinates() {
        let mut engine = GxVertexEngine::new();
        begin(&mut engine, 0);
        engine.apply(&vertex16(-1, -2, i16::MIN)).unwrap();

        assert_eq!(engine.current_position(), [-1, -2, i16::MIN as i32]);
    }

    #[test]
    fn partial_vertex_commands_reuse_unspecified_coordinates() {
        let mut engine = GxVertexEngine::new();
        begin(&mut engine, 0);
        engine.apply(&vertex16(10, 20, 30)).unwrap();
        engine
            .apply(&command(GxOpcode::VertexXY, &[40_u32 | (50_u32 << 16)]))
            .unwrap();

        assert_eq!(engine.current_position(), [40, 50, 30]);
        assert_eq!(engine.triangles().len(), 0);
    }

    #[test]
    fn relative_vertex_sign_extends_small_deltas_into_fx12() {
        let mut engine = GxVertexEngine::new();
        begin(&mut engine, 0);
        engine.apply(&vertex16(100, -100, 0)).unwrap();

        let delta = 8_u32 | (0x3F8 << 10) | (4 << 20);
        engine
            .apply(&command(GxOpcode::VertexRelative, &[delta]))
            .unwrap();

        assert_eq!(engine.current_position(), [108, -108, 4]);
    }

    #[test]
    fn colors_normals_and_texture_coordinates_persist_between_vertices() {
        let mut engine = GxVertexEngine::new();
        begin(&mut engine, 0);
        engine.apply(&command(GxOpcode::Color, &[0x7FFF])).unwrap();
        let normal = 0x1FF | (0x200 << 10) | (0x001 << 20);
        engine.apply(&command(GxOpcode::Normal, &[normal])).unwrap();
        let uv = 0xFFF0_0010;
        engine.apply(&command(GxOpcode::TexCoord, &[uv])).unwrap();
        engine.apply(&vertex16(0, 0, 0)).unwrap();
        engine.apply(&vertex16(1, 1, 1)).unwrap();

        assert_eq!(engine.pending_vertices().len(), 2);
        assert!(engine.pending_vertices().iter().all(|vertex| {
            vertex.color == [255, 255, 255, 255]
                && vertex.normal == [511, -512, 1]
                && vertex.texture_coordinates == [16, -16]
        }));
        assert_eq!(engine.current_position(), [1, 1, 1]);
    }

    #[test]
    fn clips_projects_and_rasterizes_triangle_into_software_framebuffer() {
        let mut engine = GxVertexEngine::new();
        begin(&mut engine, GxPrimitiveMode::Triangles as u32);
        engine.apply(&command(GxOpcode::Color, &[0x001F])).unwrap();
        engine
            .apply(&vertex16((-FX32_ONE / 2) as i16, (-FX32_ONE / 2) as i16, 0))
            .unwrap();
        engine
            .apply(&vertex16((FX32_ONE / 2) as i16, (-FX32_ONE / 2) as i16, 0))
            .unwrap();
        engine
            .apply(&vertex16(0, (FX32_ONE / 2) as i16, 0))
            .unwrap();

        let mut target = G3dFrameBuffer::new(16, 16).unwrap();
        let written = engine.rasterize_into(&mut target).unwrap();

        assert!(written > 0);
        assert!(target.color().contains(&[255, 0, 0, 255]));
    }

    #[test]
    fn rasterizes_a_textured_gx_triangle_from_mapped_texture_vram() {
        use crate::vram::VramBank;

        let mut vram = Vram::new();
        vram.set_bank_control(VramBank::A, 0x83); // Bank A -> Texture slot.
        let texels = vram.bank_bytes_mut(VramBank::A);
        for pixel in texels[..128].chunks_exact_mut(2) {
            pixel.copy_from_slice(&0x801F_u16.to_le_bytes());
        }

        let mut engine = GxVertexEngine::new();
        engine
            .apply(&command(
                GxOpcode::PolygonAttributes,
                &[(31_u32 << 16) | (1 << 6) | (1 << 7)],
            ))
            .unwrap();
        engine
            .apply(&command(GxOpcode::TextureImageParameters, &[7 << 26]))
            .unwrap();
        begin(&mut engine, GxPrimitiveMode::Triangles as u32);
        engine
            .apply(&vertex16((-FX32_ONE / 2) as i16, (-FX32_ONE / 2) as i16, 0))
            .unwrap();
        engine
            .apply(&vertex16((FX32_ONE / 2) as i16, (-FX32_ONE / 2) as i16, 0))
            .unwrap();
        engine
            .apply(&vertex16(0, (FX32_ONE / 2) as i16, 0))
            .unwrap();

        let mut target = G3dFrameBuffer::new(16, 16).unwrap();
        let written = engine.rasterize_textured_into(&mut target, &vram).unwrap();

        assert!(written > 0);
        assert!(target.color().contains(&[255, 0, 0, 255]));
    }

    #[test]
    fn triangle_outside_clip_volume_does_not_write_to_framebuffer() {
        let mut engine = GxVertexEngine::new();
        begin(&mut engine, GxPrimitiveMode::Triangles as u32);
        engine
            .apply(&vertex16((2 * FX32_ONE) as i16, 0, 0))
            .unwrap();
        engine
            .apply(&vertex16((3 * FX32_ONE) as i16, FX32_ONE as i16, 0))
            .unwrap();
        engine
            .apply(&vertex16((4 * FX32_ONE) as i16, -(FX32_ONE as i16), 0))
            .unwrap();

        let mut target = G3dFrameBuffer::new(16, 16).unwrap();
        assert_eq!(engine.rasterize_into(&mut target).unwrap(), 0);
        assert!(target.color().iter().all(|pixel| *pixel == [0, 0, 0, 0]));
    }

    #[test]
    fn separate_quads_become_two_triangles_and_strips_alternate_winding() {
        let mut engine = GxVertexEngine::new();
        begin(&mut engine, GxPrimitiveMode::Quads as u32);
        for index in 0..4_i16 {
            engine.apply(&vertex16(index, 0, 0)).unwrap();
        }
        let quad_triangles = engine.take_triangles();
        assert_eq!(quad_triangles.len(), 2);
        assert_eq!(
            quad_triangles[1].vertices[1].clip_position,
            quad_triangles[0].vertices[2].clip_position
        );

        begin(&mut engine, GxPrimitiveMode::TriangleStrip as u32);
        for index in 0..4_i16 {
            engine.apply(&vertex16(index, 0, 0)).unwrap();
        }
        let strip_triangles = engine.take_triangles();
        assert_eq!(strip_triangles.len(), 2);
        assert_eq!(
            strip_triangles[1].vertices[0].clip_position,
            strip_triangles[0].vertices[2].clip_position
        );
        assert_eq!(
            strip_triangles[1].vertices[1].clip_position,
            strip_triangles[0].vertices[1].clip_position
        );
    }

    #[test]
    fn quad_strip_emits_one_quad_for_each_new_vertex_pair() {
        let mut engine = GxVertexEngine::new();
        begin(&mut engine, GxPrimitiveMode::QuadStrip as u32);
        for index in 0..6_i16 {
            engine.apply(&vertex16(index, 0, 0)).unwrap();
        }

        assert_eq!(engine.triangles().len(), 4);
        let triangles = engine.take_triangles();
        assert_eq!(triangles.len(), 4);
    }

    #[test]
    fn rejects_vertices_outside_a_list_and_incomplete_commands() {
        let mut engine = GxVertexEngine::new();
        assert_eq!(
            engine.apply(&vertex16(0, 0, 0)),
            Err(GxVertexError::VertexOutsideList(0x23))
        );
        assert!(matches!(
            engine.apply(&command(GxOpcode::Vertex16, &[0])),
            Err(GxVertexError::InvalidParameterCount { .. })
        ));
    }

    #[test]
    fn rejects_relative_position_overflow_in_hardware_coordinate_range() {
        let mut engine = GxVertexEngine::new();
        begin(&mut engine, 0);
        engine.apply(&vertex16(i16::MAX, 0, 0)).unwrap();
        assert_eq!(
            engine.apply(&command(GxOpcode::VertexRelative, &[1])),
            Err(GxVertexError::CoordinateOverflow)
        );
    }

    #[test]
    fn position_test_transforms_and_updates_local_position_registers() {
        let mut engine = GxVertexEngine::new();
        engine
            .apply(&command(
                GxOpcode::PositionTest,
                &[0x2000_1000, 0x0000_3000],
            ))
            .unwrap();
        assert_eq!(
            engine.position_test_result(),
            [0x1000, 0x2000, 0x3000, FX32_ONE]
        );
        assert_eq!(engine.current_position(), [0x1000, 0x2000, 0x3000]);
    }

    #[test]
    fn vector_test_transforms_signed_1_9_components_to_signed_4_12_results() {
        let mut engine = GxVertexEngine::new();
        let packed = 64_u32 | (0x3C0_u32 << 10) | (128_u32 << 20);
        engine
            .apply(&command(GxOpcode::VectorTest, &[packed]))
            .unwrap();
        assert_eq!(
            engine.vector_test_result(),
            [0x0200_i16, -0x0200_i16, 0x0400_i16]
        );
    }

    #[test]
    fn box_test_detects_intersection_and_rejects_a_box_outside_the_right_plane() {
        let mut engine = GxVertexEngine::new();
        engine
            .apply(&command(GxOpcode::BoxTest, &[0, 0x0400_0000, 0x0400_0400]))
            .unwrap();
        assert!(engine.box_test_result());
        engine
            .apply(&command(
                GxOpcode::BoxTest,
                &[0x0000_2000, 0x0400_0000, 0x0400_0400],
            ))
            .unwrap();
        assert!(!engine.box_test_result());
    }

    #[test]
    fn position_and_box_tests_are_rejected_inside_open_vertex_lists() {
        let mut engine = GxVertexEngine::new();
        begin(&mut engine, GxPrimitiveMode::Triangles as u32);
        assert_eq!(
            engine.apply(&command(GxOpcode::PositionTest, &[0, 0])),
            Err(GxVertexError::TestCommandInsideVertexList(0x71))
        );
        assert_eq!(
            engine.apply(&command(GxOpcode::BoxTest, &[0, 0, 0])),
            Err(GxVertexError::TestCommandInsideVertexList(0x70))
        );
    }

    #[test]
    fn texture_and_polygon_register_commands_update_their_guest_state() {
        let mut engine = GxVertexEngine::new();
        let attributes = (17_u32 << 16) | (1 << 7);
        let texture = (7_u32 << 26) | (1 << 18) | (1 << 16);
        let palette = 0x345;

        engine
            .apply(&command(GxOpcode::PolygonAttributes, &[attributes]))
            .unwrap();
        engine
            .apply(&command(GxOpcode::TextureImageParameters, &[texture]))
            .unwrap();
        engine
            .apply(&command(GxOpcode::TexturePaletteBase, &[palette]))
            .unwrap();

        begin(&mut engine, GxPrimitiveMode::Triangles as u32);
        engine.apply(&vertex16(0, 0, 0)).unwrap();
        engine.apply(&vertex16(FX32_ONE as i16, 0, 0)).unwrap();
        engine.apply(&vertex16(0, FX32_ONE as i16, 0)).unwrap();

        let triangle = engine.take_triangles().remove(0);
        assert_eq!(triangle.state.attributes, attributes);
        assert_eq!(triangle.state.texture_image_parameters, texture);
        assert_eq!(triangle.state.texture_palette_base, palette);
        assert_eq!(triangle.state.alpha(), 17);
        assert_eq!(triangle.state.culling_mode(), 2);
        assert_eq!(triangle.state.texture_format(), 7);
        assert!(triangle.state.textured());
    }

    #[test]
    fn decodes_and_executes_a_small_packed_triangle_stream() {
        let mut engine = GxVertexEngine::new();
        let words = [
            u32::from_le_bytes([0x40, 0x23, 0x23, 0x23]),
            0,
            0,
            0,
            FX32_ONE as u32,
            0,
            (FX32_ONE as u32) << 16,
            0,
        ];

        // The packed stream contains BEGIN_VTXS followed by three VTX_16
        // commands. Parameters follow each opcode in order.
        engine.apply_words(&words).unwrap();
        assert_eq!(engine.triangles().len(), 1);
        assert_eq!(engine.take_triangles().len(), 1);
    }
}
