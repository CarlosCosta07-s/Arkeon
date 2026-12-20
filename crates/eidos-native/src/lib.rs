//! Camada nativa C99 reutilizada do Eidos e isolada para integração com o Arkeon.
//!
//! O crate compila os motores 2D/3D, áudio e frame do Eidos. A interface Rust
//! publica somente operações pequenas e estáveis; os leitores de formatos e
//! serviços específicos de Pokémon Platinum continuam nos crates existentes.
//!
//! A plataforma SDL3/OpenGL/SDL3 GPU está preservada em `third_party/eidos`,
//! mas seu host ainda precisa de um adaptador para substituir a janela Winit/WGPU
//! sem importar a interface ou os fluxos de jogo específicos de Black/White.

use std::ffi::{CString, c_char, c_void};
use std::fmt::{self, Display, Formatter};
use std::ptr::NonNull;

#[allow(unsafe_code)]
pub mod hardware_2d;
#[allow(unsafe_code)]
pub mod hardware_3d;

/// Metadados de uma shape extraída de um modelo NSBMD.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EidosModelShape {
    /// Índice da shape no dicionário do modelo.
    pub index: u32,
    /// Índice do material Nitro, ou u32::MAX se não houver associação.
    pub material: u32,
    /// Quantidade de vértices compilados do display list.
    pub vertices: u32,
    /// Quantidade de polígonos compilados do display list.
    pub polygons: u32,
    /// Índice do node/bone, ou u32::MAX quando não associado.
    pub node: u32,
    /// Nome da textura referenciada pelo material, quando conhecido.
    pub texture_name: Option<String>,
}

/// Node/bone de um modelo NSBMD, com as transformações decodificadas pelo Eidos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EidosModelNode {
    /// Índice no dicionário Nitro.
    pub index: u32,
    /// Nome do node (até 16 bytes ASCII).
    pub name: String,
    /// Byte bruto de flags do registro NSBMD.
    pub flags: u8,
    /// O registro armazena uma translação explícita.
    pub has_translation: bool,
    /// O registro armazena uma rotação explícita.
    pub has_rotation: bool,
    /// O registro armazena uma escala explícita.
    pub has_scale: bool,
    /// A rotação usa a matriz completa em vez da forma compactada.
    pub rotation_full: bool,
    /// Node pai; None identifica a raiz.
    pub parent: Option<u32>,
    /// Campo pivot bruto do registro.
    pub pivot: u16,
    /// Translação em fx32 20.12.
    pub translation: [i32; 3],
    /// Escala em fx32 20.12.
    pub scale: [i32; 3],
    /// Matriz local de rotação.
    pub rotation: EidosMatrix4,
    /// Matriz local composta (scale * rotation * translation).
    pub local: EidosMatrix4,
    /// Matriz mundial composta com os ancestrais.
    pub world: EidosMatrix4,
}

/// Uma ocorrência de desenho de shape sob um node, na ordem do render-command stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EidosModelDraw {
    /// Índice da shape no dicionário do modelo.
    pub shape: u32,
    /// Node que aplica a transformação nesta ocorrência.
    pub node: u32,
}

/// Uma textura RGBA8 emprestada para uma shape de modelo NSBMD.
///
/// O nome deve corresponder ao identificador de textura da shape (até 16 bytes).
/// Os pixels são lidos durante a chamada de renderização e nunca são assumidos
/// pelo modelo.
#[derive(Debug, Clone, Copy)]
pub struct EidosModelTextureBinding<'a> {
    /// Nome Nitro da textura, conforme o campo de textura da shape.
    pub name: &'a str,
    /// Imagem RGBA8 preparada pelo decoder nativo ou pelo renderer do Arkeon.
    pub image: &'a EidosRgbaImage,
}

/// Modelo NSBMD carregado de um membro NARC em memória.
///
/// O VFS/NARC Rust do Arkeon localiza e lê o membro. O motor Eidos copia os
/// bytes e extrai shapes, hierarquia de nodes e display lists GX.
pub struct EidosNsbmdModel {
    handle: NonNull<c_void>,
}

/// Forces the Eidos C model bridge into a downstream static link.
///
/// This is a harmless native capability probe; a null model handle must
/// produce a zero shape count.
#[must_use]
pub fn ensure_native_linked() -> bool {
    ffi::native_link_anchor()
}

impl EidosNsbmdModel {
    /// Carrega um NSBMD a partir dos bytes de um único membro NARC.
    pub fn from_narc_member(data: &[u8]) -> Result<Self, EidosNativeError> {
        const MAX_MODEL_BYTES: usize = 64 * 1024 * 1024;
        if data.len() <= 32 || data.len() > MAX_MODEL_BYTES {
            return Err(EidosNativeError::InvalidModelData);
        }
        let handle = ffi::model_open_bytes(data).ok_or(EidosNativeError::InvalidModelData)?;
        Ok(Self { handle })
    }

    /// Número de shapes do modelo.
    #[must_use]
    pub fn shape_count(&self) -> u32 {
        ffi::model_shape_count(self.handle)
    }

    /// Número de vértices compilados a partir das display lists GX.
    #[must_use]
    pub fn vertex_count(&self) -> u32 {
        ffi::model_vertex_count(self.handle)
    }

    /// Número de polígonos compilados a partir das display lists GX.
    #[must_use]
    pub fn polygon_count(&self) -> u32 {
        ffi::model_polygon_count(self.handle)
    }

    /// Número de nodes/bones do modelo.
    #[must_use]
    pub fn node_count(&self) -> u32 {
        ffi::model_node_count(self.handle)
    }

    /// Retorna os metadados de uma shape, ou None se o índice não existir.
    #[must_use]
    pub fn shape(&self, index: u32) -> Option<EidosModelShape> {
        let mut raw_name = [0 as c_char; 17];
        let mut material = u32::MAX;
        let mut vertices = 0;
        let mut polygons = 0;
        let mut node = u32::MAX;
        if !ffi::model_shape_info(
            self.handle,
            index,
            &mut raw_name,
            &mut material,
            &mut vertices,
            &mut polygons,
            &mut node,
        ) {
            return None;
        }
        let name_bytes: Vec<u8> = raw_name
            .iter()
            .map(|byte| *byte as u8)
            .take_while(|byte| *byte != 0)
            .collect();
        let texture_name = String::from_utf8_lossy(&name_bytes).into_owned();
        Some(EidosModelShape {
            index,
            material,
            vertices,
            polygons,
            node,
            texture_name: (!texture_name.is_empty()).then_some(texture_name),
        })
    }

    /// Número de ocorrências shape/node no render-command stream.
    #[must_use]
    pub fn draw_count(&self) -> u32 {
        ffi::model_draw_count(self.handle)
    }

    /// Retorna uma ocorrência de desenho; shapes instanciadas podem aparecer várias vezes.
    #[must_use]
    pub fn draw(&self, index: u32) -> Option<EidosModelDraw> {
        let mut shape = u32::MAX;
        let mut node = u32::MAX;
        if !ffi::model_draw_info(self.handle, index, &mut shape, &mut node) {
            return None;
        }
        Some(EidosModelDraw { shape, node })
    }

    /// Retorna um node com os dados originais e suas matrizes local/world atuais.
    #[must_use]
    pub fn node(&self, index: u32) -> Option<EidosModelNode> {
        let mut raw_name = [0 as c_char; 17];
        let mut flags = 0;
        let mut has_translation = 0;
        let mut has_rotation = 0;
        let mut has_scale = 0;
        let mut rotation_full = 0;
        let mut parent = -1;
        let mut pivot = 0;
        let mut translation = [0_i32; 3];
        let mut scale = [0_i32; 3];
        let mut rotation = [0_i32; 16];
        let mut local = [0_i32; 16];
        let mut world = [0_i32; 16];
        if !ffi::model_node_info(
            self.handle,
            index,
            &mut raw_name,
            &mut flags,
            &mut has_translation,
            &mut has_rotation,
            &mut has_scale,
            &mut rotation_full,
            &mut parent,
            &mut pivot,
            &mut translation,
            &mut scale,
            &mut rotation,
            &mut local,
            &mut world,
        ) {
            return None;
        }

        let name_bytes: Vec<u8> = raw_name
            .iter()
            .map(|byte| *byte as u8)
            .take_while(|byte| *byte != 0)
            .collect();
        let name = String::from_utf8(name_bytes).ok()?;
        if !name.is_ascii() {
            return None;
        }

        Some(EidosModelNode {
            index,
            name,
            flags,
            has_translation: has_translation != 0,
            has_rotation: has_rotation != 0,
            has_scale: has_scale != 0,
            rotation_full: rotation_full != 0,
            parent: u32::try_from(parent).ok(),
            pivot,
            translation,
            scale,
            rotation: EidosMatrix4 { elements: rotation },
            local: EidosMatrix4 { elements: local },
            world: EidosMatrix4 { elements: world },
        })
    }

    /// Substitui a pose local de um node e recalcula as matrizes mundiais dos descendentes.
    ///
    /// O grafo de pais/filhos lido do render-command stream é preservado. A matriz
    /// deve usar o mesmo layout row-major fx32 20.12 do parser nativo.
    pub fn set_node_local(
        &mut self,
        index: u32,
        local: &EidosMatrix4,
    ) -> Result<(), EidosNativeError> {
        if ffi::model_set_node_local(self.handle, index, &local.elements) {
            Ok(())
        } else {
            Err(EidosNativeError::ModelNodeIndexOutOfRange(index))
        }
    }

    /// Renderiza o modelo usando matrizes view/projection fx32 20.12, sem bindings.
    pub fn render_rgba(
        &self,
        width: u32,
        height: u32,
        view: &EidosMatrix4,
        projection: &EidosMatrix4,
    ) -> Result<EidosRgbaImage, EidosNativeError> {
        self.render_rgba_with_textures(width, height, view, projection, &[])
    }

    /// Renderiza o modelo e associa texturas RGBA8 aos nomes usados pelas shapes.
    ///
    /// As imagens são emprestadas somente durante a renderização. O chamador
    /// pode reutilizar a mesma imagem em diversas shapes e modelos.
    pub fn render_rgba_with_textures(
        &self,
        width: u32,
        height: u32,
        view: &EidosMatrix4,
        projection: &EidosMatrix4,
        bindings: &[EidosModelTextureBinding<'_>],
    ) -> Result<EidosRgbaImage, EidosNativeError> {
        if width == 0 || height == 0 || width > 4096 || height > 4096 {
            return Err(EidosNativeError::InvalidRasterDimensions);
        }
        if bindings.len() > 4096 {
            return Err(EidosNativeError::InvalidTextureData);
        }

        let mut c_names = Vec::new();
        c_names
            .try_reserve_exact(bindings.len())
            .map_err(|_| EidosNativeError::RasterAllocationFailed)?;
        let mut raw_bindings = Vec::new();
        raw_bindings
            .try_reserve_exact(bindings.len())
            .map_err(|_| EidosNativeError::RasterAllocationFailed)?;

        for binding in bindings {
            if binding.name.is_empty() || binding.name.len() > 16 {
                return Err(EidosNativeError::InvalidTextureData);
            }
            let expected_bytes = usize::try_from(binding.image.width)
                .ok()
                .and_then(|w| {
                    usize::try_from(binding.image.height)
                        .ok()
                        .and_then(|h| w.checked_mul(h))
                })
                .and_then(|pixels| pixels.checked_mul(4))
                .ok_or(EidosNativeError::InvalidTextureData)?;
            if binding.image.width == 0
                || binding.image.height == 0
                || binding.image.width > 4096
                || binding.image.height > 4096
                || binding.image.pixels.len() != expected_bytes
            {
                return Err(EidosNativeError::InvalidTextureData);
            }
            let c_name =
                CString::new(binding.name).map_err(|_| EidosNativeError::InvalidTextureData)?;
            c_names.push(c_name);
        }

        for (binding, c_name) in bindings.iter().zip(c_names.iter()) {
            raw_bindings.push(RawEidosTextureInput {
                name: c_name.as_ptr(),
                width: binding.image.width,
                height: binding.image.height,
                rgba: binding.image.pixels.as_ptr(),
                rgba_size: binding.image.pixels.len(),
            });
        }

        let byte_count = usize::try_from(width)
            .ok()
            .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or(EidosNativeError::InvalidRasterDimensions)?;
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(byte_count)
            .map_err(|_| EidosNativeError::RasterAllocationFailed)?;
        pixels.resize(byte_count, 0);
        if ffi::model_render_with_textures(
            self.handle,
            width,
            height,
            &view.elements,
            &projection.elements,
            &raw_bindings,
            &mut pixels,
        ) != 0
        {
            return Err(EidosNativeError::ModelRenderFailed);
        }
        Ok(EidosRgbaImage {
            width,
            height,
            pixels,
        })
    }
}

impl Drop for EidosNsbmdModel {
    fn drop(&mut self) {
        ffi::model_close(self.handle);
    }
}

/// Metadados de uma textura indexada em um membro NSBTX.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EidosNsbtxTextureInfo {
    /// Índice da entrada no dicionário Nitro.
    pub index: u32,
    /// Nome usado para associar o recurso ao material NSBMD.
    pub name: String,
    /// Largura em pixels.
    pub width: u32,
    /// Altura em pixels.
    pub height: u32,
    /// Formato GX DS (1 a 7).
    pub format: u32,
}

/// Arquivo NSBTX carregado de um membro NARC e mantido em memória nativa.
pub struct EidosNsbtxArchive {
    handle: NonNull<c_void>,
}

impl EidosNsbtxArchive {
    /// Abre um membro NSBTX já validado/localizado pelo NARC/VFS do Arkeon.
    ///
    /// O motor nativo mantém uma cópia limitada a 64 MiB; não retém o slice do chamador.
    pub fn from_narc_member(data: &[u8]) -> Result<Self, EidosNativeError> {
        const MAX_TEXTURE_ARCHIVE_BYTES: usize = 64 * 1024 * 1024;
        if data.len() < 16 || data.len() > MAX_TEXTURE_ARCHIVE_BYTES {
            return Err(EidosNativeError::InvalidTextureArchiveData);
        }
        let handle = ffi::texture_archive_open_bytes(data)
            .ok_or(EidosNativeError::InvalidTextureArchiveData)?;
        Ok(Self { handle })
    }

    /// Quantidade de entradas no dicionário de texturas.
    #[must_use]
    pub fn texture_count(&self) -> u32 {
        ffi::texture_archive_count(self.handle)
    }

    /// Metadados de uma textura, ou None quando o índice não existe/é inválido.
    #[must_use]
    pub fn texture_info(&self, index: u32) -> Option<EidosNsbtxTextureInfo> {
        let mut raw_name = [0 as c_char; 17];
        let mut width = 0;
        let mut height = 0;
        let mut format = 0;
        if !ffi::texture_archive_info(
            self.handle,
            index,
            &mut raw_name,
            &mut width,
            &mut height,
            &mut format,
        ) {
            return None;
        }
        let name_bytes: Vec<u8> = raw_name
            .iter()
            .map(|byte| *byte as u8)
            .take_while(|byte| *byte != 0)
            .collect();
        let name = String::from_utf8(name_bytes).ok()?;
        if name.is_empty() || !name.is_ascii() {
            return None;
        }
        Some(EidosNsbtxTextureInfo {
            index,
            name,
            width,
            height,
            format,
        })
    }

    /// Decodifica uma entrada NSBTX em RGBA8, incluindo a resolução da paleta.
    pub fn decode_texture(&self, index: u32) -> Result<EidosRgbaImage, EidosNativeError> {
        let info = self
            .texture_info(index)
            .ok_or(EidosNativeError::TextureIndexOutOfRange(index))?;
        let byte_count = usize::try_from(info.width)
            .ok()
            .and_then(|w| {
                usize::try_from(info.height)
                    .ok()
                    .and_then(|h| w.checked_mul(h))
            })
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or(EidosNativeError::InvalidTextureData)?;
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(byte_count)
            .map_err(|_| EidosNativeError::RasterAllocationFailed)?;
        pixels.resize(byte_count, 0);
        if ffi::texture_archive_decode(self.handle, index, &mut pixels) != 0 {
            return Err(EidosNativeError::InvalidTextureData);
        }
        Ok(EidosRgbaImage {
            width: info.width,
            height: info.height,
            pixels,
        })
    }
}

impl Drop for EidosNsbtxArchive {
    fn drop(&mut self) {
        ffi::texture_archive_close(self.handle);
    }
}

/// Sessão de reprodução SSEQ criada a partir de um SDAT.
///
/// A sessão possui uma cópia dos bytes SDAT e mantém o estado do sequenciador
/// e do mixer nativos. Chame `mix_stereo` a partir do callback/worker de áudio
/// do host; o método escreve PCM16 estéreo intercalado no buffer fornecido.
pub struct EidosAudioSession {
    handle: NonNull<c_void>,
}

/// Matriz 4x4 fx32 produzida pelo motor nativo do Eidos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EidosMatrix4 {
    /// Dezesseis elementos em armazenamento row-major, com 12 bits fracionários.
    pub elements: [i32; 16],
}

/// Vértice de uma primitiva no espaço homogêneo de clip do GX.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EidosClipVertex {
    /// Posição XYZW em fx32, com 12 bits fracionários.
    pub position: [i32; 4],
    /// Cor RGB de oito bits por canal.
    pub color: [u8; 3],
}

/// Erro retornado pela camada de integração nativa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EidosNativeError {
    /// O tamanho calculado pela biblioteca nativa é zero ou não representável.
    InvalidTextureSize,
    /// As dimensões do alvo de rasterização estão fora do intervalo suportado.
    InvalidRasterDimensions,
    /// Não foi possível reservar o framebuffer temporário.
    RasterAllocationFailed,
    /// O rasterizador nativo recusou a solicitação ou o buffer.
    RasterizationFailed,
    /// O SDAT está inválido ou o índice de sequência não existe.
    InvalidSdatOrSequence,
    /// A duração máxima de preparação do áudio está fora do intervalo permitido.
    InvalidAudioDuration,
    /// O ganho de uma trilha SSEQ não é um valor finito.
    InvalidAudioGain,
    /// O índice de trilha SSEQ precisa estar entre 0 e 15.
    AudioTrackIndexOutOfRange(u8),
    /// O buffer de áudio excede o limite de frames da API nativa.
    AudioBufferTooLarge,
    /// Os bytes da textura ou sua paleta não formam uma textura DS válida.
    InvalidTextureData,
    /// O membro fornecido não contém um arquivo NSBTX/TEX0 válido.
    InvalidTextureArchiveData,
    /// O índice não existe no dicionário de texturas NSBTX.
    TextureIndexOutOfRange(u32),
    /// A lista de comandos GX é inválida ou não produz polígonos.
    InvalidDisplayList,
    /// A lista de comandos GX excede o limite de tamanho do adaptador.
    DisplayListTooLarge,
    /// O membro NARC não contém um NSBMD válido ou está truncado.
    InvalidModelData,
    /// A renderização do modelo falhou ao criar o framebuffer.
    ModelRenderFailed,
    /// O índice solicitado não existe na hierarquia de nodes NSBMD.
    ModelNodeIndexOutOfRange(u32),
}

impl Display for EidosNativeError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidTextureSize => {
                formatter.write_str("o motor Eidos recusou as dimensões/formato de textura")
            }
            Self::InvalidRasterDimensions => {
                formatter.write_str("dimensões do alvo Eidos fora do intervalo suportado")
            }
            Self::RasterAllocationFailed => {
                formatter.write_str("não foi possível reservar o framebuffer Eidos")
            }
            Self::RasterizationFailed => {
                formatter.write_str("o rasterizador Eidos recusou a solicitação")
            }
            Self::InvalidSdatOrSequence => {
                formatter.write_str("o SDAT é inválido ou a sequência não pôde ser aberta")
            }
            Self::InvalidAudioDuration => {
                formatter.write_str("a duração máxima de preparação do áudio é inválida")
            }
            Self::InvalidAudioGain => {
                formatter.write_str("o ganho da trilha SSEQ precisa ser finito")
            }
            Self::AudioTrackIndexOutOfRange(index) => {
                write!(
                    formatter,
                    "índice de trilha SSEQ fora do intervalo 0..15: {index}"
                )
            }
            Self::AudioBufferTooLarge => {
                formatter.write_str("o bloco de áudio excede o limite de frames")
            }
            Self::InvalidTextureData => {
                formatter.write_str("os dados/paleta não formam uma textura DS válida")
            }
            Self::InvalidTextureArchiveData => {
                formatter.write_str("o membro não contém um arquivo NSBTX/TEX0 válido")
            }
            Self::TextureIndexOutOfRange(index) => {
                write!(
                    formatter,
                    "índice de textura NSBTX fora do intervalo: {index}"
                )
            }
            Self::InvalidDisplayList => {
                formatter.write_str("a lista de comandos GX é inválida ou não contém polígonos")
            }
            Self::DisplayListTooLarge => {
                formatter.write_str("a lista de comandos GX excede o limite de 64 MiB")
            }
            Self::InvalidModelData => {
                formatter.write_str("o membro NARC não contém um modelo NSBMD válido")
            }
            Self::ModelRenderFailed => {
                formatter.write_str("o renderer nativo não conseguiu rasterizar o modelo")
            }
            Self::ModelNodeIndexOutOfRange(index) => {
                write!(formatter, "índice de node NSBMD fora do intervalo: {index}")
            }
        }
    }
}

impl std::error::Error for EidosNativeError {}

#[repr(C)]
struct RawEidosTextureInput {
    name: *const c_char,
    width: u32,
    height: u32,
    rgba: *const u8,
    rgba_size: usize,
}

#[allow(unsafe_code)]
mod ffi {
    use super::RawEidosTextureInput;
    use std::ffi::{c_char, c_void};
    use std::ptr::NonNull;

    unsafe extern "C" {
        fn arkeon_eidos_matrix_identity(output: *mut i32);
        fn arkeon_eidos_texture_byte_size(format: u32, width: u32, height: u32) -> u32;
        fn arkeon_eidos_note_frequency_hz(played_note: i32) -> f64;
        fn arkeon_eidos_ticks_to_ms(ticks: u64) -> u64;
        fn arkeon_eidos_raster_solid_triangle(
            width: u32,
            height: u32,
            clip_positions: *const i32,
            colors: *const u8,
            output: *mut u8,
            output_capacity: usize,
        ) -> i32;
        fn arkeon_eidos_texture_decode(
            format: u32,
            width: u32,
            height: u32,
            texel: *const u8,
            texel_bytes: u32,
            palette: *const u8,
            palette_bytes: u32,
            color0_transparent: i32,
            output: *mut u8,
            output_capacity: usize,
        ) -> i32;
        fn arkeon_eidos_texture_archive_open_bytes(data: *const u8, size: usize) -> *mut c_void;
        fn arkeon_eidos_texture_archive_close(handle: *mut c_void);
        fn arkeon_eidos_texture_archive_count(handle: *const c_void) -> u32;
        fn arkeon_eidos_texture_archive_info(
            handle: *const c_void,
            index: u32,
            name: *mut c_char,
            width: *mut u32,
            height: *mut u32,
            format: *mut u32,
        ) -> i32;
        fn arkeon_eidos_texture_archive_decode(
            handle: *const c_void,
            index: u32,
            output: *mut u8,
            output_capacity: usize,
        ) -> i32;
        fn arkeon_eidos_gx_render_display_list(
            stream: *const u8,
            stream_size: u32,
            width: u32,
            height: u32,
            output: *mut u8,
            output_capacity: usize,
            commands: *mut u32,
            vertices: *mut u32,
            polygons: *mut u32,
            consumed: *mut u32,
        ) -> i32;
        fn arkeon_eidos_model_open_bytes(data: *const u8, size: usize) -> *mut c_void;
        fn arkeon_eidos_model_close(handle: *mut c_void);
        fn arkeon_eidos_model_shape_count(handle: *const c_void) -> u32;
        fn arkeon_eidos_model_vertex_count(handle: *const c_void) -> u32;
        fn arkeon_eidos_model_polygon_count(handle: *const c_void) -> u32;
        fn arkeon_eidos_model_node_count(handle: *const c_void) -> u32;
        fn arkeon_eidos_model_shape_info(
            handle: *const c_void,
            index: u32,
            texture_name: *mut c_char,
            material: *mut u32,
            vertices: *mut u32,
            polygons: *mut u32,
            node: *mut u32,
        ) -> i32;
        fn arkeon_eidos_model_draw_count(handle: *const c_void) -> u32;
        fn arkeon_eidos_model_draw_info(
            handle: *const c_void,
            index: u32,
            shape: *mut u32,
            node: *mut u32,
        ) -> i32;
        fn arkeon_eidos_model_node_info(
            handle: *const c_void,
            index: u32,
            name: *mut c_char,
            flags: *mut u8,
            has_translation: *mut u8,
            has_rotation: *mut u8,
            has_scale: *mut u8,
            rotation_full: *mut u8,
            parent: *mut i32,
            pivot: *mut u16,
            translation: *mut i32,
            scale: *mut i32,
            rotation: *mut i32,
            local: *mut i32,
            world: *mut i32,
        ) -> i32;
        fn arkeon_eidos_model_set_node_local(
            handle: *mut c_void,
            index: u32,
            local_matrix: *const i32,
        ) -> i32;
        fn arkeon_eidos_model_render_with_textures(
            handle: *const c_void,
            width: u32,
            height: u32,
            view_matrix: *const i32,
            projection_matrix: *const i32,
            textures: *const RawEidosTextureInput,
            texture_count: u32,
            output: *mut u8,
            output_capacity: usize,
        ) -> i32;
        fn arkeon_eidos_audio_open(
            sdat_data: *const c_void,
            sdat_size: usize,
            sequence_index: u32,
            max_seconds: f64,
            looped: i32,
        ) -> *mut c_void;
        fn arkeon_eidos_audio_mix(handle: *mut c_void, output: *mut i16, frames: u32);
        fn arkeon_eidos_audio_frames(handle: *const c_void) -> u64;
        fn arkeon_eidos_audio_tick(handle: *const c_void) -> u64;
        fn arkeon_eidos_audio_voice_overflows(handle: *const c_void) -> u32;
        fn arkeon_eidos_audio_track_mask(handle: *const c_void) -> u32;
        fn arkeon_eidos_audio_voice_mask(handle: *const c_void) -> u32;
        fn arkeon_eidos_audio_sequence_loops(handle: *const c_void) -> i32;
        fn arkeon_eidos_audio_set_loop(handle: *mut c_void, enabled: i32) -> i32;
        fn arkeon_eidos_audio_set_track_gain(handle: *mut c_void, track_no: i32, gain: f64) -> i32;
        fn arkeon_eidos_audio_finished(handle: *const c_void) -> i32;
        fn arkeon_eidos_audio_close(handle: *mut c_void);
    }

    pub(super) fn matrix_identity() -> [i32; 16] {
        let mut output = [0_i32; 16];
        // SAFETY: output aponta para 16 elementos i32 graváveis, conforme o contrato C.
        unsafe { arkeon_eidos_matrix_identity(output.as_mut_ptr()) };
        output
    }

    pub(super) fn texture_byte_size(format: u32, width: u32, height: u32) -> u32 {
        // SAFETY: a função C recebe apenas valores escalares e não retém ponteiros.
        unsafe { arkeon_eidos_texture_byte_size(format, width, height) }
    }

    pub(super) fn texture_archive_open_bytes(data: &[u8]) -> Option<NonNull<c_void>> {
        // SAFETY: o C copia os bytes antes de retornar e mantém apenas a cópia.
        let handle = unsafe { arkeon_eidos_texture_archive_open_bytes(data.as_ptr(), data.len()) };
        NonNull::new(handle)
    }

    pub(super) fn texture_archive_close(handle: NonNull<c_void>) {
        // SAFETY: handle pertence a uma sessão viva e é consumido uma única vez.
        unsafe { arkeon_eidos_texture_archive_close(handle.as_ptr()) };
    }

    pub(super) fn texture_archive_count(handle: NonNull<c_void>) -> u32 {
        // SAFETY: handle representa um arquivo NSBTX ainda vivo.
        unsafe { arkeon_eidos_texture_archive_count(handle.as_ptr()) }
    }

    pub(super) fn texture_archive_info(
        handle: NonNull<c_void>,
        index: u32,
        name: &mut [c_char; 17],
        width: &mut u32,
        height: &mut u32,
        format: &mut u32,
    ) -> bool {
        // SAFETY: os buffers de saída são graváveis e não são retidos pelo C.
        unsafe {
            arkeon_eidos_texture_archive_info(
                handle.as_ptr(),
                index,
                name.as_mut_ptr(),
                width,
                height,
                format,
            ) == 0
        }
    }

    pub(super) fn texture_archive_decode(
        handle: NonNull<c_void>,
        index: u32,
        output: &mut [u8],
    ) -> i32 {
        // SAFETY: output permanece válido até o C terminar de copiar os pixels.
        unsafe {
            arkeon_eidos_texture_archive_decode(
                handle.as_ptr(),
                index,
                output.as_mut_ptr(),
                output.len(),
            )
        }
    }

    pub(super) fn texture_decode(
        format: u32,
        width: u32,
        height: u32,
        texel: &[u8],
        palette: &[u8],
        color0_transparent: bool,
        output: &mut [u8],
    ) -> i32 {
        let texel_bytes = match u32::try_from(texel.len()) {
            Ok(size) => size,
            Err(_) => return -1,
        };
        let palette_bytes = match u32::try_from(palette.len()) {
            Ok(size) => size,
            Err(_) => return -1,
        };
        // SAFETY: os slices permanecem válidos durante a chamada C, que não
        // retém seus ponteiros; o buffer de saída tem a capacidade informada.
        unsafe {
            arkeon_eidos_texture_decode(
                format,
                width,
                height,
                texel.as_ptr(),
                texel_bytes,
                palette.as_ptr(),
                palette_bytes,
                i32::from(color0_transparent),
                output.as_mut_ptr(),
                output.len(),
            )
        }
    }

    // This wrapper mirrors the native C ABI and its separate output counters.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn gx_render_display_list(
        stream: &[u8],
        width: u32,
        height: u32,
        output: &mut [u8],
        commands: &mut u32,
        vertices: &mut u32,
        polygons: &mut u32,
        consumed: &mut u32,
    ) -> i32 {
        let stream_size = match u32::try_from(stream.len()) {
            Ok(size) => size,
            Err(_) => return -1,
        };
        // SAFETY: stream e output são slices válidos; os quatro contadores
        // são ponteiros graváveis e não são retidos pelo código C.
        unsafe {
            arkeon_eidos_gx_render_display_list(
                stream.as_ptr(),
                stream_size,
                width,
                height,
                output.as_mut_ptr(),
                output.len(),
                commands,
                vertices,
                polygons,
                consumed,
            )
        }
    }

    pub(super) fn model_open_bytes(data: &[u8]) -> Option<NonNull<c_void>> {
        // SAFETY: o C valida os dados, copia os bytes e não retém o ponteiro Rust.
        let handle = unsafe { arkeon_eidos_model_open_bytes(data.as_ptr(), data.len()) };
        NonNull::new(handle)
    }

    /*
     * Link anchor used by crates that consume the C model adapter directly.
     * A null handle is a documented no-op for model_shape_count.
     */
    pub(super) fn native_link_anchor() -> bool {
        // SAFETY: model_shape_count explicitly returns zero for a null handle.
        unsafe { arkeon_eidos_model_shape_count(std::ptr::null()) == 0 }
    }

    pub(super) fn model_close(handle: NonNull<c_void>) {
        // SAFETY: handle pertence a um modelo vivo e é consumido uma única vez.
        unsafe { arkeon_eidos_model_close(handle.as_ptr()) };
    }

    pub(super) fn model_shape_count(handle: NonNull<c_void>) -> u32 {
        // SAFETY: handle representa um modelo vivo.
        unsafe { arkeon_eidos_model_shape_count(handle.as_ptr()) }
    }

    pub(super) fn model_vertex_count(handle: NonNull<c_void>) -> u32 {
        // SAFETY: handle representa um modelo vivo.
        unsafe { arkeon_eidos_model_vertex_count(handle.as_ptr()) }
    }

    pub(super) fn model_polygon_count(handle: NonNull<c_void>) -> u32 {
        // SAFETY: handle representa um modelo vivo.
        unsafe { arkeon_eidos_model_polygon_count(handle.as_ptr()) }
    }

    pub(super) fn model_node_count(handle: NonNull<c_void>) -> u32 {
        // SAFETY: handle representa um modelo vivo.
        unsafe { arkeon_eidos_model_node_count(handle.as_ptr()) }
    }

    pub(super) fn model_shape_info(
        handle: NonNull<c_void>,
        index: u32,
        texture_name: &mut [c_char; 17],
        material: &mut u32,
        vertices: &mut u32,
        polygons: &mut u32,
        node: &mut u32,
    ) -> bool {
        // SAFETY: os parâmetros de saída apontam para valores graváveis; C não os retém.
        unsafe {
            arkeon_eidos_model_shape_info(
                handle.as_ptr(),
                index,
                texture_name.as_mut_ptr(),
                material,
                vertices,
                polygons,
                node,
            ) == 0
        }
    }

    pub(super) fn model_draw_count(handle: NonNull<c_void>) -> u32 {
        // SAFETY: handle representa um modelo vivo.
        unsafe { arkeon_eidos_model_draw_count(handle.as_ptr()) }
    }

    pub(super) fn model_draw_info(
        handle: NonNull<c_void>,
        index: u32,
        shape: &mut u32,
        node: &mut u32,
    ) -> bool {
        // SAFETY: os ponteiros shape/node são graváveis e não são retidos pelo C.
        unsafe { arkeon_eidos_model_draw_info(handle.as_ptr(), index, shape, node) == 0 }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn model_node_info(
        handle: NonNull<c_void>,
        index: u32,
        name: &mut [c_char; 17],
        flags: &mut u8,
        has_translation: &mut u8,
        has_rotation: &mut u8,
        has_scale: &mut u8,
        rotation_full: &mut u8,
        parent: &mut i32,
        pivot: &mut u16,
        translation: &mut [i32; 3],
        scale: &mut [i32; 3],
        rotation: &mut [i32; 16],
        local: &mut [i32; 16],
        world: &mut [i32; 16],
    ) -> bool {
        // SAFETY: todos os arrays e escalares de saída são buffers graváveis;
        // o C só copia os valores e não retém nenhum ponteiro.
        unsafe {
            arkeon_eidos_model_node_info(
                handle.as_ptr(),
                index,
                name.as_mut_ptr(),
                flags,
                has_translation,
                has_rotation,
                has_scale,
                rotation_full,
                parent,
                pivot,
                translation.as_mut_ptr(),
                scale.as_mut_ptr(),
                rotation.as_mut_ptr(),
                local.as_mut_ptr(),
                world.as_mut_ptr(),
            ) == 0
        }
    }

    pub(super) fn model_set_node_local(
        handle: NonNull<c_void>,
        index: u32,
        local: &[i32; 16],
    ) -> bool {
        // SAFETY: a matriz tem exatamente 16 fx32 e não é retida após a chamada.
        unsafe { arkeon_eidos_model_set_node_local(handle.as_ptr(), index, local.as_ptr()) == 0 }
    }

    pub(super) fn model_render_with_textures(
        handle: NonNull<c_void>,
        width: u32,
        height: u32,
        view: &[i32; 16],
        projection: &[i32; 16],
        textures: &[RawEidosTextureInput],
        output: &mut [u8],
    ) -> i32 {
        let texture_count = match u32::try_from(textures.len()) {
            Ok(count) => count,
            Err(_) => return -1,
        };
        // SAFETY: nomes C, imagens RGBA, matrizes e saída permanecem vivos
        // até a função retornar; o motor só toma emprestados os pixels.
        unsafe {
            arkeon_eidos_model_render_with_textures(
                handle.as_ptr(),
                width,
                height,
                view.as_ptr(),
                projection.as_ptr(),
                textures.as_ptr(),
                texture_count,
                output.as_mut_ptr(),
                output.len(),
            )
        }
    }

    pub(super) fn note_frequency_hz(played_note: i32) -> f64 {
        // SAFETY: a função C recebe apenas um inteiro e devolve um double por valor.
        unsafe { arkeon_eidos_note_frequency_hz(played_note) }
    }

    pub(super) fn ticks_to_ms(ticks: u64) -> u64 {
        // SAFETY: a função C recebe e devolve inteiros de 64 bits por valor.
        unsafe { arkeon_eidos_ticks_to_ms(ticks) }
    }

    pub(super) fn raster_solid_triangle(
        width: u32,
        height: u32,
        positions: &[[i32; 4]; 3],
        colors: &[[u8; 3]; 3],
        output: &mut [u8],
    ) -> i32 {
        // SAFETY: os arrays são contíguos e têm exatamente 12 i32 e 9 u8; output
        // tem o comprimento informado e permanece válido durante a chamada C.
        unsafe {
            arkeon_eidos_raster_solid_triangle(
                width,
                height,
                positions.as_ptr().cast(),
                colors.as_ptr().cast(),
                output.as_mut_ptr(),
                output.len(),
            )
        }
    }

    pub(super) fn audio_open(
        data: &[u8],
        sequence_index: u32,
        max_seconds: f64,
        looped: bool,
    ) -> Option<NonNull<c_void>> {
        // SAFETY: o C copia os bytes antes de retornar e não retém o ponteiro Rust.
        let handle = unsafe {
            arkeon_eidos_audio_open(
                data.as_ptr().cast(),
                data.len(),
                sequence_index,
                max_seconds,
                i32::from(looped),
            )
        };
        NonNull::new(handle)
    }

    pub(super) fn audio_mix(handle: NonNull<c_void>, output: &mut [[i16; 2]], frames: u32) {
        // SAFETY: output contém exatamente frames pares estéreo contíguos.
        unsafe {
            arkeon_eidos_audio_mix(handle.as_ptr(), output.as_mut_ptr().cast(), frames);
        }
    }

    pub(super) fn audio_frames(handle: NonNull<c_void>) -> u64 {
        // SAFETY: handle pertence a um EidosAudioSession ainda vivo.
        unsafe { arkeon_eidos_audio_frames(handle.as_ptr()) }
    }

    pub(super) fn audio_tick(handle: NonNull<c_void>) -> u64 {
        // SAFETY: handle pertence a um EidosAudioSession ainda vivo.
        unsafe { arkeon_eidos_audio_tick(handle.as_ptr()) }
    }

    pub(super) fn audio_voice_overflows(handle: NonNull<c_void>) -> u32 {
        // SAFETY: handle pertence a uma sessão de áudio ainda viva.
        unsafe { arkeon_eidos_audio_voice_overflows(handle.as_ptr()) }
    }

    pub(super) fn audio_track_mask(handle: NonNull<c_void>) -> u32 {
        // SAFETY: handle pertence a uma sessão de áudio ainda viva.
        unsafe { arkeon_eidos_audio_track_mask(handle.as_ptr()) }
    }

    pub(super) fn audio_voice_mask(handle: NonNull<c_void>) -> u32 {
        // SAFETY: handle pertence a uma sessão de áudio ainda viva.
        unsafe { arkeon_eidos_audio_voice_mask(handle.as_ptr()) }
    }

    pub(super) fn audio_sequence_loops(handle: NonNull<c_void>) -> bool {
        // SAFETY: handle pertence a uma sessão de áudio ainda viva.
        unsafe { arkeon_eidos_audio_sequence_loops(handle.as_ptr()) != 0 }
    }

    pub(super) fn audio_set_loop(handle: NonNull<c_void>, enabled: bool) -> bool {
        // SAFETY: handle pertence a uma sessão viva e a chamada não retém ponteiros.
        unsafe { arkeon_eidos_audio_set_loop(handle.as_ptr(), i32::from(enabled)) == 0 }
    }

    pub(super) fn audio_set_track_gain(handle: NonNull<c_void>, track_no: u8, gain: f64) -> bool {
        // SAFETY: os argumentos são escalares e handle pertence a uma sessão viva.
        unsafe {
            arkeon_eidos_audio_set_track_gain(handle.as_ptr(), i32::from(track_no), gain) == 0
        }
    }

    pub(super) fn audio_finished(handle: NonNull<c_void>) -> bool {
        // SAFETY: handle pertence a um EidosAudioSession ainda vivo.
        unsafe { arkeon_eidos_audio_finished(handle.as_ptr()) != 0 }
    }

    pub(super) fn audio_close(handle: NonNull<c_void>) {
        // SAFETY: este handle é consumido uma única vez pela implementação Drop.
        unsafe { arkeon_eidos_audio_close(handle.as_ptr()) };
    }
}

/// Imagem RGBA8 produzida pelo motor nativo do Eidos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EidosRgbaImage {
    /// Largura em pixels.
    pub width: u32,
    /// Altura em pixels.
    pub height: u32,
    /// Pixels RGBA8 em ordem row-major, da linha superior para a inferior.
    pub pixels: Vec<u8>,
}

/// Resultado da execução de uma display list GX e de sua rasterização software.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EidosGxFrame {
    /// Imagem RGBA8 resultante.
    pub image: EidosRgbaImage,
    /// Quantidade de comandos GX executados.
    pub commands: u32,
    /// Quantidade de vértices gerados.
    pub vertices: u32,
    /// Quantidade de polígonos gerados.
    pub polygons: u32,
    /// Número de bytes consumidos da display list.
    pub bytes_consumed: u32,
}

impl EidosAudioSession {
    /// Abre uma sequência SSEQ pelo índice de uma tabela SDAT.
    ///
    /// A duração máxima limita a preparação interna do player. Os dados SDAT
    /// são copiados, portanto o slice de entrada pode ser liberado depois da chamada.
    pub fn open_sdat_sequence(
        sdat: &[u8],
        sequence_index: u32,
        max_seconds: f64,
        looped: bool,
    ) -> Result<Self, EidosNativeError> {
        const MAX_SDAT_BYTES: usize = 256 * 1024 * 1024;
        if sdat.is_empty() || sdat.len() > MAX_SDAT_BYTES {
            return Err(EidosNativeError::InvalidSdatOrSequence);
        }
        if !max_seconds.is_finite() || max_seconds <= 0.0 || max_seconds > 3600.0 {
            return Err(EidosNativeError::InvalidAudioDuration);
        }
        let handle = ffi::audio_open(sdat, sequence_index, max_seconds, looped)
            .ok_or(EidosNativeError::InvalidSdatOrSequence)?;
        Ok(Self { handle })
    }

    /// Mistura frames PCM16 estéreo intercalados no buffer fornecido.
    ///
    /// O buffer representa pares `[left, right]`; o mixer sempre preenche todos
    /// os frames, incluindo silêncio após o término da sequência.
    pub fn mix_stereo(&mut self, output: &mut [[i16; 2]]) -> Result<(), EidosNativeError> {
        if output.is_empty() {
            return Ok(());
        }
        let frames =
            u32::try_from(output.len()).map_err(|_| EidosNativeError::AudioBufferTooLarge)?;
        ffi::audio_mix(self.handle, output, frames);
        Ok(())
    }

    /// Quantidade de frames PCM processados desde a abertura.
    #[must_use]
    pub fn frames_played(&self) -> u64 {
        ffi::audio_frames(self.handle)
    }

    /// Posição do sequenciador em ticks SSEQ (48 por semínima).
    #[must_use]
    pub fn sequence_tick(&self) -> u64 {
        ffi::audio_tick(self.handle)
    }

    /// Máscara das trilhas SSEQ que a sequência abriu (bits 0 a 15).
    #[must_use]
    pub fn track_mask(&self) -> u32 {
        ffi::audio_track_mask(self.handle)
    }

    /// Máscara das vozes do mixer que estão ativas no instante da consulta.
    #[must_use]
    pub fn voice_mask(&self) -> u32 {
        ffi::audio_voice_mask(self.handle)
    }

    /// Quantidade de note-ons descartados por falta de voz livre.
    #[must_use]
    pub fn voice_overflows(&self) -> u32 {
        ffi::audio_voice_overflows(self.handle)
    }

    /// Indica se a própria sequência contém um loop de SSEQ.
    #[must_use]
    pub fn sequence_loops(&self) -> bool {
        ffi::audio_sequence_loops(self.handle)
    }

    /// Ativa ou desativa a repetição do player após o fim da sequência.
    pub fn set_loop(&mut self, enabled: bool) -> Result<(), EidosNativeError> {
        if ffi::audio_set_loop(self.handle, enabled) {
            Ok(())
        } else {
            Err(EidosNativeError::InvalidSdatOrSequence)
        }
    }

    /// Define o ganho multiplicador de uma trilha SSEQ (0..15).
    ///
    /// 1.0 mantém o volume original da trilha e 0.0 a silencia.
    pub fn set_track_gain(&mut self, track_no: u8, gain: f64) -> Result<(), EidosNativeError> {
        if track_no >= 16 {
            return Err(EidosNativeError::AudioTrackIndexOutOfRange(track_no));
        }
        if !gain.is_finite() {
            return Err(EidosNativeError::InvalidAudioGain);
        }
        if ffi::audio_set_track_gain(self.handle, track_no, gain) {
            Ok(())
        } else {
            Err(EidosNativeError::InvalidSdatOrSequence)
        }
    }

    /// Informa se a sequência terminou e não está configurada para repetir.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        ffi::audio_finished(self.handle)
    }
}

impl Drop for EidosAudioSession {
    fn drop(&mut self) {
        ffi::audio_close(self.handle);
    }
}

/// Decodifica uma textura DS em RGBA8 usando o decoder nativo Eidos.
///
/// A paleta é uma sequência little-endian de cores BGR555. Formatos direct
/// color não precisam de paleta. As dimensões são limitadas a 4096x4096.
pub fn decode_texture_rgba(
    format: u32,
    width: u32,
    height: u32,
    texel: &[u8],
    palette: &[u8],
    color0_transparent: bool,
) -> Result<EidosRgbaImage, EidosNativeError> {
    if width == 0 || height == 0 || width > 4096 || height > 4096 {
        return Err(EidosNativeError::InvalidTextureData);
    }
    let byte_count = usize::try_from(width)
        .ok()
        .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or(EidosNativeError::InvalidTextureData)?;
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(byte_count)
        .map_err(|_| EidosNativeError::RasterAllocationFailed)?;
    pixels.resize(byte_count, 0);

    if ffi::texture_decode(
        format,
        width,
        height,
        texel,
        palette,
        color0_transparent,
        &mut pixels,
    ) != 0
    {
        return Err(EidosNativeError::InvalidTextureData);
    }

    Ok(EidosRgbaImage {
        width,
        height,
        pixels,
    })
}

/// Executa comandos GX de uma display list e rasteriza a geometria resultante.
///
/// A versão inicial não faz lookup de texturas por material; ela executa a
/// geometria GX, as matrizes e o rasterizador software com as cores de vértice.
/// O stream não pode exceder 64 MiB.
pub fn render_gx_display_list(
    stream: &[u8],
    width: u32,
    height: u32,
) -> Result<EidosGxFrame, EidosNativeError> {
    const MAX_DISPLAY_LIST_BYTES: usize = 64 * 1024 * 1024;
    if stream.is_empty() {
        return Err(EidosNativeError::InvalidDisplayList);
    }
    if stream.len() > MAX_DISPLAY_LIST_BYTES {
        return Err(EidosNativeError::DisplayListTooLarge);
    }
    if width == 0 || height == 0 || width > 4096 || height > 4096 {
        return Err(EidosNativeError::InvalidRasterDimensions);
    }

    let byte_count = usize::try_from(width)
        .ok()
        .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or(EidosNativeError::InvalidRasterDimensions)?;
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(byte_count)
        .map_err(|_| EidosNativeError::RasterAllocationFailed)?;
    pixels.resize(byte_count, 0);

    let mut commands = 0;
    let mut vertices = 0;
    let mut polygons = 0;
    let mut bytes_consumed = 0;
    if ffi::gx_render_display_list(
        stream,
        width,
        height,
        &mut pixels,
        &mut commands,
        &mut vertices,
        &mut polygons,
        &mut bytes_consumed,
    ) != 0
    {
        return Err(EidosNativeError::InvalidDisplayList);
    }

    Ok(EidosGxFrame {
        image: EidosRgbaImage {
            width,
            height,
            pixels,
        },
        commands,
        vertices,
        polygons,
        bytes_consumed,
    })
}

/// Retorna a matriz identidade 4x4 do motor C99 do Eidos.
#[must_use]
pub fn matrix_identity() -> EidosMatrix4 {
    EidosMatrix4 {
        elements: ffi::matrix_identity(),
    }
}

/// Calcula o tamanho dos dados de textura DS usando a implementação do Eidos.
///
/// Retorna erro para dimensões/formato recusados pela implementação nativa.
pub fn texture_byte_size(format: u32, width: u32, height: u32) -> Result<usize, EidosNativeError> {
    let size = ffi::texture_byte_size(format, width, height);
    if size == 0 {
        return Err(EidosNativeError::InvalidTextureSize);
    }
    usize::try_from(size).map_err(|_| EidosNativeError::InvalidTextureSize)
}

/// Retorna a frequência de uma nota SSEQ segundo a implementação de áudio do Eidos.
#[must_use]
pub fn note_frequency_hz(played_note: i32) -> f64 {
    ffi::note_frequency_hz(played_note)
}

/// Converte ticks do relógio DS em milissegundos usando a implementação do Eidos.
#[must_use]
pub fn ticks_to_millis(ticks: u64) -> u64 {
    ffi::ticks_to_ms(ticks)
}

/// Rasteriza um triângulo colorido no motor software GX do Eidos.
///
/// A saída contém RGBA8 em ordem row-major. As posições devem estar em espaço
/// homogêneo de clip, usando fx32 com 12 bits fracionários.
pub fn rasterize_solid_triangle(
    width: u32,
    height: u32,
    vertices: [EidosClipVertex; 3],
) -> Result<Vec<u8>, EidosNativeError> {
    if width == 0 || height == 0 || width > 4096 || height > 4096 {
        return Err(EidosNativeError::InvalidRasterDimensions);
    }
    let byte_count = usize::try_from(width)
        .ok()
        .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or(EidosNativeError::InvalidRasterDimensions)?;
    let mut output = Vec::new();
    output
        .try_reserve_exact(byte_count)
        .map_err(|_| EidosNativeError::RasterAllocationFailed)?;
    output.resize(byte_count, 0);

    let positions = vertices.map(|vertex| vertex.position);
    let colors = vertices.map(|vertex| vertex.color);
    if ffi::raster_solid_triangle(width, height, &positions, &colors, &mut output) != 0 {
        return Err(EidosNativeError::RasterizationFailed);
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::{
        EidosAudioSession, EidosClipVertex, EidosNativeError, EidosNsbmdModel, decode_texture_rgba,
        matrix_identity, note_frequency_hz, rasterize_solid_triangle, render_gx_display_list,
        texture_byte_size, ticks_to_millis,
    };

    #[test]
    fn native_matrix_identity_uses_fx32_layout() {
        let matrix = matrix_identity();
        let one = 1_i32 << 12;
        assert_eq!(
            matrix.elements,
            [one, 0, 0, 0, 0, one, 0, 0, 0, 0, one, 0, 0, 0, 0, one,]
        );
    }

    #[test]
    fn native_texture_sizes_cover_all_ds_formats() {
        let pixels = 8_u32 * 8;
        let expected = [
            (1, pixels),
            (2, pixels / 4),
            (3, pixels / 2),
            (4, pixels),
            (5, 4 * 6),
            (6, pixels),
            (7, pixels * 2),
        ];
        for (format, expected_size) in expected {
            assert_eq!(
                texture_byte_size(format, 8, 8),
                Ok(expected_size as usize),
                "texture format {format}"
            );
        }
    }

    #[test]
    fn native_texture_decoder_expands_direct_bgr555_to_rgba() {
        let image = decode_texture_rgba(7, 1, 1, &[0xff, 0xff], &[], false)
            .expect("Eidos decodes one direct-color BGR555 texel");
        assert_eq!(image.width, 1);
        assert_eq!(image.height, 1);
        assert_eq!(image.pixels, [255, 255, 255, 255]);
    }

    #[test]
    fn native_texture_decoder_rejects_truncated_input() {
        let result = decode_texture_rgba(7, 2, 2, &[0xff, 0x7f], &[], false);
        assert!(matches!(result, Err(EidosNativeError::InvalidTextureData)));
    }

    #[test]
    fn native_nsbtx_archive_accepts_a_valid_empty_texture_dictionary() {
        fn put_u16(bytes: &mut [u8], offset: usize, value: u16) {
            bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
        }
        fn put_u32(bytes: &mut [u8], offset: usize, value: u32) {
            bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }

        // Synthetic BTX0 -> TEX0 with valid, empty texture/palette dictionaries.
        // No game data or extracted asset is used by this fixture.
        let block_size = 0x50_u32;
        let mut bytes = vec![0_u8; 0x14 + block_size as usize];
        bytes[0..4].copy_from_slice(b"BTX0");
        let file_size = bytes.len() as u32;
        put_u32(&mut bytes, 8, file_size);
        put_u16(&mut bytes, 12, 0x10);
        put_u16(&mut bytes, 14, 1);
        put_u32(&mut bytes, 16, 0x14);

        let tex0 = &mut bytes[0x14..];
        tex0[0..4].copy_from_slice(b"TEX0");
        put_u32(tex0, 4, block_size);
        put_u32(tex0, 0x14, 0x4c);
        put_u32(tex0, 0x24, 0x4c);
        for offset in [0x3c, 0x44] {
            tex0[offset] = 0;
            tex0[offset + 1] = 0;
            put_u16(tex0, offset + 2, 8);
            put_u16(tex0, offset + 4, 8);
            put_u16(tex0, offset + 6, 12);
        }

        let archive = super::EidosNsbtxArchive::from_narc_member(&bytes)
            .expect("Eidos parses a valid synthetic NSBTX member");
        assert_eq!(archive.texture_count(), 0);
        assert!(archive.texture_info(0).is_none());
        assert!(matches!(
            archive.decode_texture(0),
            Err(EidosNativeError::TextureIndexOutOfRange(0))
        ));
    }

    #[test]
    fn native_nsbtx_archive_rejects_invalid_member_bytes() {
        assert!(matches!(
            super::EidosNsbtxArchive::from_narc_member(b"not an NSBTX"),
            Err(EidosNativeError::InvalidTextureArchiveData)
        ));
    }

    #[test]
    fn native_gx_interpreter_rasterizes_a_display_list() {
        fn push_word(output: &mut Vec<u8>, word: u32) {
            output.extend_from_slice(&word.to_le_bytes());
        }

        let mut stream = Vec::new();
        push_word(&mut stream, u32::from_le_bytes([0x40, 0x20, 0x23, 0x23]));
        push_word(&mut stream, 0); // BEGIN_VTXS: triangles
        push_word(&mut stream, 31); // COLOR: full red in BGR555
        push_word(&mut stream, 0xf800_f800); // VTX_16: (-0.5, -0.5)
        push_word(&mut stream, 0); // z
        push_word(&mut stream, 0xf800_0800); // VTX_16: (0.5, -0.5)
        push_word(&mut stream, 0); // z
        push_word(&mut stream, u32::from_le_bytes([0x23, 0x41, 0, 0]));
        push_word(&mut stream, 0x0000_0000); // VTX_16: (0, 0.5)
        push_word(&mut stream, 0); // z; END_VTXS has no parameters

        let frame = render_gx_display_list(&stream, 64, 48)
            .expect("Eidos executes and rasterizes the GX command stream");
        assert_eq!(frame.commands, 6);
        assert_eq!(frame.vertices, 3);
        assert_eq!(frame.polygons, 1);
        assert_eq!(frame.bytes_consumed as usize, stream.len());
        let red_pixels = frame
            .image
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[0] > 0 && pixel[1] == 0 && pixel[2] == 0)
            .count();
        assert!(
            red_pixels > 0,
            "the GX display list must reach the rasterizer"
        );
    }

    #[test]
    fn native_gx_rasterizer_draws_a_clip_space_triangle() {
        let one = 1_i32 << 12;
        let vertices = [
            EidosClipVertex {
                position: [-one / 2, -one / 2, 0, one],
                color: [255, 0, 0],
            },
            EidosClipVertex {
                position: [one / 2, -one / 2, 0, one],
                color: [255, 0, 0],
            },
            EidosClipVertex {
                position: [0, one / 2, 0, one],
                color: [255, 0, 0],
            },
        ];
        let pixels = rasterize_solid_triangle(64, 48, vertices)
            .expect("Eidos rasterizes an in-bounds triangle");
        let (rgba_pixels, remainder) = pixels.as_chunks::<4>();
        assert!(remainder.is_empty());
        let red_pixels = rgba_pixels
            .iter()
            .filter(|pixel| pixel[0] > 0 && pixel[1] == 0 && pixel[2] == 0)
            .count();
        assert!(
            red_pixels > 0,
            "the software GX rasterizer must draw pixels"
        );
    }

    #[test]
    fn native_nsbmd_loader_rejects_invalid_member_bytes() {
        let result = EidosNsbmdModel::from_narc_member(b"not an NSBMD member");
        assert!(matches!(result, Err(EidosNativeError::InvalidModelData)));
    }

    #[test]
    fn native_audio_rejects_malformed_sdat() {
        let result = EidosAudioSession::open_sdat_sequence(b"not an SDAT", 0, 5.0, false);
        assert!(matches!(
            result,
            Err(EidosNativeError::InvalidSdatOrSequence)
        ));
    }

    #[test]
    fn native_audio_rejects_invalid_max_duration() {
        let result = EidosAudioSession::open_sdat_sequence(b"SDAT", 0, f64::NAN, false);
        assert!(matches!(
            result,
            Err(EidosNativeError::InvalidAudioDuration)
        ));
    }

    #[test]
    fn native_audio_and_clock_helpers_return_valid_values() {
        let frequency = note_frequency_hz(69);
        assert!(frequency.is_finite());
        assert!(frequency > 0.0);
        assert_eq!(ticks_to_millis(0), 0);
        assert!(ticks_to_millis(560_190) > 0);
    }
}
