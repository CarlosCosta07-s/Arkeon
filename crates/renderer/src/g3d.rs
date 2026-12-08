//! Primeira base de rasterização 3D por software do Arkeon.
//!
//! Este módulo é independente da janela, GPU e dados do jogo. Ele fornece
//! matrizes fx32, projeção de vértices e rasterização triangular com buffer
//! de profundidade. Ainda não é o pipeline GX completo: display lists,
//! clipping homogêneo, texturas DS, iluminação, fog e edge marking ficam
//! para incrementos próprios.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Número de bits fracionários do formato fx32 do NitroSDK.
pub const FX32_SHIFT: u32 = 12;
/// Valor fx32 que representa um.
pub const FX32_ONE: i32 = 1 << FX32_SHIFT;
/// Precisão subpixel da coordenada de tela.
pub const G3D_SUBPIXEL_SCALE: i32 = 16;

/// Erro de configuração, transformação ou rasterização 3D.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum G3dError {
    /// A largura ou altura do framebuffer é zero.
    /// A largura ou altura do framebuffer é zero.
    EmptyTarget,
    /// As dimensões não cabem nos índices suportados.
    /// As dimensões excedem o domínio de índices suportado.
    TargetSizeOverflow,
    /// Não foi possível reservar a memória dos buffers.
    /// Não foi possível reservar memória para os buffers.
    AllocationFailed,
    /// O buffer RGBA8 não contém exatamente quatro bytes por pixel.
    InvalidRgbaLength {
        /// Quantidade de bytes esperada.
        expected: usize,
        /// Quantidade de bytes recebida.
        actual: usize,
    },
    /// Uma operação matricial excedeu o intervalo de fx32.
    /// O resultado de uma operação matricial não cabe em fx32.
    MatrixOverflow,
    /// O vértice tem W zero ou está atrás da câmera.
    /// O vértice tem W zero ou está atrás da câmera.
    InvalidClipW,
    /// A projeção excedeu o intervalo das coordenadas de tela.
    /// A coordenada projetada excede o intervalo de tela suportado.
    ScreenCoordinateOverflow,
    /// O modo de polígono GX ainda não está implementado.
    UnsupportedPolygonMode(u8),
}

impl Display for G3dError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyTarget => {
                formatter.write_str("alvo 3D precisa ter largura e altura positivas")
            }
            Self::TargetSizeOverflow => {
                formatter.write_str("dimensões do alvo 3D excedem os limites suportados")
            }
            Self::AllocationFailed => {
                formatter.write_str("não foi possível reservar os buffers 3D")
            }
            Self::InvalidRgbaLength { expected, actual } => write!(
                formatter,
                "buffer RGBA8 tem {actual} bytes; eram esperados {expected}"
            ),
            Self::MatrixOverflow => formatter.write_str("resultado matricial não cabe em fx32"),
            Self::InvalidClipW => formatter.write_str("vértice com W nulo ou atrás da câmera"),
            Self::ScreenCoordinateOverflow => {
                formatter.write_str("coordenada projetada excede o formato de tela")
            }
            Self::UnsupportedPolygonMode(mode) => {
                write!(formatter, "modo de polígono GX não implementado: {mode}")
            }
        }
    }
}

impl Error for G3dError {}

/// Matriz 4x4 fx32 armazenada por linhas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct G3dMatrix4 {
    rows: [[i32; 4]; 4],
}

impl G3dMatrix4 {
    /// Cria uma matriz diretamente a partir de suas quatro linhas.
    #[must_use]
    pub const fn from_rows(rows: [[i32; 4]; 4]) -> Self {
        Self { rows }
    }

    /// Retorna as quatro linhas da matriz na ordem de armazenamento.
    #[must_use]
    pub const fn rows(&self) -> &[[i32; 4]; 4] {
        &self.rows
    }

    /// Cria a matriz identidade.
    #[must_use]
    pub const fn identity() -> Self {
        Self {
            rows: [
                [FX32_ONE, 0, 0, 0],
                [0, FX32_ONE, 0, 0],
                [0, 0, FX32_ONE, 0],
                [0, 0, 0, FX32_ONE],
            ],
        }
    }

    /// Cria uma matriz de translação a partir de valores fx32.
    #[must_use]
    pub const fn translation(x: i32, y: i32, z: i32) -> Self {
        let mut matrix = Self::identity();
        matrix.rows[0][3] = x;
        matrix.rows[1][3] = y;
        matrix.rows[2][3] = z;
        matrix
    }

    /// Cria uma matriz de escala a partir de valores fx32.
    #[must_use]
    pub const fn scale(x: i32, y: i32, z: i32) -> Self {
        let mut matrix = Self::identity();
        matrix.rows[0][0] = x;
        matrix.rows[1][1] = y;
        matrix.rows[2][2] = z;
        matrix
    }

    /// Retorna uma linha da matriz, ou None quando o índice não existe.
    #[must_use]
    pub const fn row(self, index: usize) -> Option<[i32; 4]> {
        if index < 4 {
            Some(self.rows[index])
        } else {
            None
        }
    }

    /// Multiplica duas matrizes com acumulação larga e resultado fx32.
    pub fn multiply(self, rhs: Self) -> Result<Self, G3dError> {
        let mut rows = [[0_i32; 4]; 4];
        for (row_index, row) in rows.iter_mut().enumerate() {
            for (column, output) in row.iter_mut().enumerate() {
                let mut accumulator = 0_i128;
                for inner in 0..4 {
                    accumulator += i128::from(self.rows[row_index][inner])
                        * i128::from(rhs.rows[inner][column]);
                }
                let shifted = accumulator >> FX32_SHIFT;
                *output = i32::try_from(shifted).map_err(|_| G3dError::MatrixOverflow)?;
            }
        }
        Ok(Self { rows })
    }

    /// Transforma uma posição xyz fx32, assumindo W igual a um.
    pub fn transform_position(self, position: [i32; 3]) -> Result<[i32; 4], G3dError> {
        self.transform_homogeneous([position[0], position[1], position[2], FX32_ONE])
    }

    /// Transforma um vetor homogêneo XYZW fx32 preservando sua componente W.
    ///
    /// Ao contrário de transform_position, este método não força W para um;
    /// isso permite encadear a matriz de posição e a matriz de projeção sem
    /// perder a coordenada homogênea produzida pela primeira transformação.
    pub fn transform_homogeneous(self, input: [i32; 4]) -> Result<[i32; 4], G3dError> {
        let mut output = [0_i32; 4];
        for (row_index, result) in output.iter_mut().enumerate() {
            let mut accumulator = 0_i128;
            for (column, value) in input.iter().enumerate() {
                accumulator += i128::from(self.rows[row_index][column]) * i128::from(*value);
            }
            *result =
                i32::try_from(accumulator >> FX32_SHIFT).map_err(|_| G3dError::MatrixOverflow)?;
        }
        Ok(output)
    }

    /// Projeta coordenadas homogêneas para espaço de tela e profundidade.
    ///
    /// O volume de entrada usa X/Y/Z em -W..=W. A coordenada de tela é Q4.
    pub fn project(
        clip: [i32; 4],
        color: [u8; 4],
        width: u32,
        height: u32,
    ) -> Result<G3dScreenVertex, G3dError> {
        if width == 0 || height == 0 {
            return Err(G3dError::EmptyTarget);
        }
        let w = i128::from(clip[3]);
        if w <= 0 {
            return Err(G3dError::InvalidClipW);
        }
        let ndc_x = (i128::from(clip[0]) << FX32_SHIFT) / w;
        let ndc_y = (i128::from(clip[1]) << FX32_SHIFT) / w;
        let ndc_z = (i128::from(clip[2]) << FX32_SHIFT) / w;
        let x_q4 = ((ndc_x + i128::from(FX32_ONE)) * i128::from(width) * 8) / i128::from(FX32_ONE);
        let y_q4 = ((i128::from(FX32_ONE) - ndc_y) * i128::from(height) * 8) / i128::from(FX32_ONE);
        let z = ndc_z.clamp(-i128::from(FX32_ONE), i128::from(FX32_ONE));
        let depth =
            ((z + i128::from(FX32_ONE)) * i128::from(u32::MAX)) / (i128::from(FX32_ONE) * 2);
        let inverse_w =
            u64::try_from((1_i128 << 32) / w).map_err(|_| G3dError::ScreenCoordinateOverflow)?;
        Ok(G3dScreenVertex {
            x_q4: i32::try_from(x_q4).map_err(|_| G3dError::ScreenCoordinateOverflow)?,
            y_q4: i32::try_from(y_q4).map_err(|_| G3dError::ScreenCoordinateOverflow)?,
            depth: u32::try_from(depth).map_err(|_| G3dError::ScreenCoordinateOverflow)?,
            color,
            texture_coordinates: [0; 2],
            inverse_w,
        })
    }

    /// Projeta uma posição e preserva UVs para sampling perspective-correct.
    pub fn project_with_texture_coordinates(
        clip: [i32; 4],
        color: [u8; 4],
        texture_coordinates: [i32; 2],
        width: u32,
        height: u32,
    ) -> Result<G3dScreenVertex, G3dError> {
        let mut vertex = Self::project(clip, color, width, height)?;
        vertex.texture_coordinates = texture_coordinates;
        Ok(vertex)
    }
}

/// Vértice em coordenadas homogêneas de clip, antes da divisão por W.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct G3dClipVertex {
    /// Posição XYZW no formato fx32.
    pub position: [i32; 4],
    /// Cor RGBA8 interpolada pelo pipeline.
    pub color: [u8; 4],
    /// Coordenadas de textura em unidades DS 16.4 (um texel = 16).
    pub texture_coordinates: [i32; 2],
}

impl G3dClipVertex {
    /// Cria um vértice homogêneo sem coordenadas de textura.
    #[must_use]
    pub const fn new(position: [i32; 4], color: [u8; 4]) -> Self {
        Self {
            position,
            color,
            texture_coordinates: [0; 2],
        }
    }

    /// Cria um vértice homogêneo com coordenadas S/T DS 16.4.
    #[must_use]
    pub const fn with_texture_coordinates(
        position: [i32; 4],
        color: [u8; 4],
        texture_coordinates: [i32; 2],
    ) -> Self {
        Self {
            position,
            color,
            texture_coordinates,
        }
    }
}

/// Recorta um triângulo contra os seis planos do volume homogêneo DS.
///
/// O volume válido é -W <= X,Y,Z <= W. O resultado contém de zero a nove
/// vértices, em ordem de contorno; o chamador triangula o polígono como um fan
/// antes de chamar G3dMatrix4::project. Posições e cores são interpoladas nas
/// interseções. W zero pode permanecer somente no vértice degenerado da origem
/// e será recusado pela projeção.
///
/// # Errors
///
/// Retorna AllocationFailed se não conseguir reservar o armazenamento de
/// trabalho.
pub fn clip_triangle_homogeneous(
    triangle: [G3dClipVertex; 3],
) -> Result<Vec<G3dClipVertex>, G3dError> {
    let mut input = Vec::new();
    input
        .try_reserve(3)
        .map_err(|_| G3dError::AllocationFailed)?;
    input.extend(triangle);

    for plane in 0..6 {
        if input.is_empty() {
            break;
        }

        let mut output = Vec::new();
        output
            .try_reserve(input.len() + 1)
            .map_err(|_| G3dError::AllocationFailed)?;

        let mut previous = *input.last().expect("polígono não vazio");
        let mut previous_distance = clip_plane_distance(previous.position, plane);
        let mut previous_inside = previous_distance >= 0;

        for current in input.iter().copied() {
            let current_distance = clip_plane_distance(current.position, plane);
            let current_inside = current_distance >= 0;

            match (previous_inside, current_inside) {
                (true, true) => push_clip_vertex(&mut output, current),
                (true, false) => push_clip_vertex(
                    &mut output,
                    interpolate_clip_vertex(
                        previous,
                        current,
                        previous_distance,
                        current_distance,
                    )?,
                ),
                (false, true) => {
                    push_clip_vertex(
                        &mut output,
                        interpolate_clip_vertex(
                            previous,
                            current,
                            previous_distance,
                            current_distance,
                        )?,
                    );
                    push_clip_vertex(&mut output, current);
                }
                (false, false) => {}
            }

            previous = current;
            previous_distance = current_distance;
            previous_inside = current_inside;
        }

        if output.len() > 1 && output.first() == output.last() {
            output.pop();
        }
        input = output;
    }

    Ok(input)
}

fn push_clip_vertex(output: &mut Vec<G3dClipVertex>, vertex: G3dClipVertex) {
    if output.last() != Some(&vertex) {
        output.push(vertex);
    }
}

fn clip_plane_distance(position: [i32; 4], plane: usize) -> i128 {
    let x = i128::from(position[0]);
    let y = i128::from(position[1]);
    let z = i128::from(position[2]);
    let w = i128::from(position[3]);
    match plane {
        0 => x + w,
        1 => w - x,
        2 => y + w,
        3 => w - y,
        4 => z + w,
        _ => w - z,
    }
}

fn interpolate_clip_vertex(
    start: G3dClipVertex,
    end: G3dClipVertex,
    start_distance: i128,
    end_distance: i128,
) -> Result<G3dClipVertex, G3dError> {
    let denominator = start_distance - end_distance;
    if denominator == 0 {
        return Err(G3dError::MatrixOverflow);
    }

    let mut position = [0; 4];
    let mut color = [0; 4];
    let mut texture_coordinates = [0; 2];
    for (index, output) in position.iter_mut().enumerate() {
        let start_value = i128::from(start.position[index]);
        let delta = i128::from(end.position[index]) - start_value;
        let value = start_value + delta * start_distance / denominator;
        *output = i32::try_from(value).map_err(|_| G3dError::MatrixOverflow)?;
    }
    for (index, output) in color.iter_mut().enumerate() {
        let start_value = i128::from(start.color[index]);
        let delta = i128::from(end.color[index]) - start_value;
        let value = start_value + delta * start_distance / denominator;
        *output = u8::try_from(value.clamp(0, 255)).map_err(|_| G3dError::MatrixOverflow)?;
    }
    for (index, output) in texture_coordinates.iter_mut().enumerate() {
        let start_value = i128::from(start.texture_coordinates[index]);
        let delta = i128::from(end.texture_coordinates[index]) - start_value;
        let value = start_value + delta * start_distance / denominator;
        *output = i32::try_from(value).map_err(|_| G3dError::MatrixOverflow)?;
    }

    Ok(G3dClipVertex {
        position,
        color,
        texture_coordinates,
    })
}

/// Vértice projetado, com posição Q4, profundidade, cor e atributos de textura.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct G3dScreenVertex {
    /// Coordenada X em dezesseis avos de pixel.
    pub x_q4: i32,
    /// Coordenada Y em dezesseis avos de pixel.
    pub y_q4: i32,
    /// Profundidade normalizada; valores menores estão mais próximos.
    pub depth: u32,
    /// Cor RGBA8 interpolada pelo rasterizador.
    pub color: [u8; 4],
    /// Coordenadas S/T DS 16.4 preservadas para interpolação em perspectiva.
    pub texture_coordinates: [i32; 2],
    /// Recíproco de W em ponto fixo Q32 para correção de perspectiva.
    pub inverse_w: u64,
}

impl G3dScreenVertex {
    /// Cria um vértice em pixels inteiros.
    #[must_use]
    pub const fn at_pixel(x: i32, y: i32, depth: u32, color: [u8; 4]) -> Self {
        Self {
            x_q4: x * G3D_SUBPIXEL_SCALE,
            y_q4: y * G3D_SUBPIXEL_SCALE,
            depth,
            color,
            texture_coordinates: [0; 2],
            inverse_w: 1 << 20,
        }
    }
}

/// Framebuffer RGBA8 associado a um buffer de profundidade u32.
#[derive(Debug, Clone)]
pub struct G3dFrameBuffer {
    width: u32,
    height: u32,
    color: Vec<[u8; 4]>,
    depth: Vec<u32>,
}

impl G3dFrameBuffer {
    /// Aloca um framebuffer transparente e inicia profundidade no máximo.
    pub fn new(width: u32, height: u32) -> Result<Self, G3dError> {
        if width == 0 || height == 0 {
            return Err(G3dError::EmptyTarget);
        }
        if width > i32::MAX as u32 || height > i32::MAX as u32 {
            return Err(G3dError::TargetSizeOverflow);
        }
        let count = usize::try_from(width)
            .ok()
            .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
            .ok_or(G3dError::TargetSizeOverflow)?;
        let mut color = Vec::new();
        let mut depth = Vec::new();
        color
            .try_reserve_exact(count)
            .map_err(|_| G3dError::AllocationFailed)?;
        depth
            .try_reserve_exact(count)
            .map_err(|_| G3dError::AllocationFailed)?;
        color.resize(count, [0, 0, 0, 0]);
        depth.resize(count, u32::MAX);
        Ok(Self {
            width,
            height,
            color,
            depth,
        })
    }

    /// Largura em pixels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Altura em pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Pixels RGBA8 em ordem de linha.
    #[must_use]
    pub fn color(&self) -> &[[u8; 4]] {
        &self.color
    }

    /// Profundidade de cada pixel em ordem de linha.
    #[must_use]
    pub fn depth(&self) -> &[u32] {
        &self.depth
    }

    /// Limpa cor e profundidade.
    pub fn clear(&mut self, color: [u8; 4], depth: u32) {
        self.color.fill(color);
        self.depth.fill(depth);
    }

    /// Substitui a cor com bytes RGBA8 row-major e reinicia o buffer Z.
    ///
    /// A imagem de origem pode vir de um renderer externo (por exemplo, Eidos).
    /// O framebuffer recebe somente a imagem final; não recebe profundidade
    /// por pixel do renderer de origem.
    ///
    /// # Errors
    ///
    /// Retorna erro quando o buffer não contém exatamente quatro bytes por pixel.
    pub fn replace_rgba8_bytes(&mut self, rgba: &[u8]) -> Result<(), G3dError> {
        let expected = self
            .color
            .len()
            .checked_mul(4)
            .ok_or(G3dError::TargetSizeOverflow)?;
        if rgba.len() != expected {
            return Err(G3dError::InvalidRgbaLength {
                expected,
                actual: rgba.len(),
            });
        }

        let (rgba_pixels, remainder) = rgba.as_chunks::<4>();
        debug_assert!(remainder.is_empty());
        for (pixel, rgba_pixel) in self.color.iter_mut().zip(rgba_pixels) {
            *pixel = *rgba_pixel;
        }
        self.depth.fill(u32::MAX);
        Ok(())
    }

    /// Cria um framebuffer a partir de uma imagem RGBA8 row-major.
    ///
    /// A profundidade começa em u32::MAX, pois a imagem importada não carrega
    /// o buffer Z do renderer de origem.
    pub fn from_rgba8_bytes(width: u32, height: u32, rgba: &[u8]) -> Result<Self, G3dError> {
        let mut framebuffer = Self::new(width, height)?;
        framebuffer.replace_rgba8_bytes(rgba)?;
        Ok(framebuffer)
    }

    /// Rasteriza um triângulo com interpolação de cor/profundidade e teste Z.
    ///
    /// O retorno é a quantidade de pixels cujo teste de profundidade passou.
    /// As coordenadas fora do framebuffer são limitadas pelo bounding box.
    pub fn draw_triangle(
        &mut self,
        a: G3dScreenVertex,
        mut b: G3dScreenVertex,
        mut c: G3dScreenVertex,
    ) -> usize {
        let mut area = orient(a, b, c.x_q4, c.y_q4);
        if area == 0 {
            return 0;
        }
        if area < 0 {
            std::mem::swap(&mut b, &mut c);
            area = -area;
        }

        let min_x = a
            .x_q4
            .min(b.x_q4)
            .min(c.x_q4)
            .div_euclid(G3D_SUBPIXEL_SCALE);
        let max_x = a
            .x_q4
            .max(b.x_q4)
            .max(c.x_q4)
            .div_euclid(G3D_SUBPIXEL_SCALE);
        let min_y = a
            .y_q4
            .min(b.y_q4)
            .min(c.y_q4)
            .div_euclid(G3D_SUBPIXEL_SCALE);
        let max_y = a
            .y_q4
            .max(b.y_q4)
            .max(c.y_q4)
            .div_euclid(G3D_SUBPIXEL_SCALE);
        let min_x = min_x.max(0).min(self.width as i32 - 1);
        let max_x = max_x.max(0).min(self.width as i32 - 1);
        let min_y = min_y.max(0).min(self.height as i32 - 1);
        let max_y = max_y.max(0).min(self.height as i32 - 1);
        if min_x > max_x || min_y > max_y {
            return 0;
        }

        let mut written = 0;
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let px = x * G3D_SUBPIXEL_SCALE + G3D_SUBPIXEL_SCALE / 2;
                let py = y * G3D_SUBPIXEL_SCALE + G3D_SUBPIXEL_SCALE / 2;
                let w0 = orient(b, c, px, py);
                let w1 = orient(c, a, px, py);
                let w2 = orient(a, b, px, py);
                if w0 < 0 || w1 < 0 || w2 < 0 {
                    continue;
                }

                let z = interpolate_u32(w0, a.depth, w1, b.depth, w2, c.depth, area);
                let index = y as usize * self.width as usize + x as usize;
                if z >= self.depth[index] {
                    continue;
                }
                self.depth[index] = z;
                for channel in 0..4 {
                    self.color[index][channel] = interpolate_u8(
                        w0,
                        a.color[channel],
                        w1,
                        b.color[channel],
                        w2,
                        c.color[channel],
                        area,
                    );
                }
                written += 1;
            }
        }
        written
    }

    /// Rasteriza um triângulo texturizado com interpolação perspective-correct.
    ///
    /// Os UVs estão em DS 16.4; o sampler usa ponto mais próximo. Os modos
    /// modulate (0) e decal (1) são suportados. A translucidez é composta sobre
    /// o pixel 3D anterior, e o depth só é atualizado para polígonos opacos
    /// ou quando o bit de atualização de profundidade está ativo.
    ///
    /// # Errors
    ///
    /// Retorna UnsupportedPolygonMode para toon/shadow até que os respectivos
    /// mapas de toon e regras de sombra estejam conectados.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_textured_triangle(
        &mut self,
        a: G3dScreenVertex,
        mut b: G3dScreenVertex,
        mut c: G3dScreenVertex,
        texture: &crate::g3d_texture::G3dTexture,
        repeat_s: bool,
        repeat_t: bool,
        flip_s: bool,
        flip_t: bool,
        polygon_alpha: u8,
        polygon_mode: u8,
        depth_equal_test: bool,
        update_depth_for_translucent: bool,
    ) -> Result<usize, G3dError> {
        if polygon_mode > 1 {
            return Err(G3dError::UnsupportedPolygonMode(polygon_mode));
        }
        if polygon_alpha == 0 {
            return Ok(0);
        }

        let mut area = orient(a, b, c.x_q4, c.y_q4);
        if area == 0 {
            return Ok(0);
        }
        if area < 0 {
            std::mem::swap(&mut b, &mut c);
            area = -area;
        }

        let min_x = a
            .x_q4
            .min(b.x_q4)
            .min(c.x_q4)
            .div_euclid(G3D_SUBPIXEL_SCALE)
            .max(0)
            .min(self.width as i32 - 1);
        let max_x = a
            .x_q4
            .max(b.x_q4)
            .max(c.x_q4)
            .div_euclid(G3D_SUBPIXEL_SCALE)
            .max(0)
            .min(self.width as i32 - 1);
        let min_y = a
            .y_q4
            .min(b.y_q4)
            .min(c.y_q4)
            .div_euclid(G3D_SUBPIXEL_SCALE)
            .max(0)
            .min(self.height as i32 - 1);
        let max_y = a
            .y_q4
            .max(b.y_q4)
            .max(c.y_q4)
            .div_euclid(G3D_SUBPIXEL_SCALE)
            .max(0)
            .min(self.height as i32 - 1);
        if min_x > max_x || min_y > max_y {
            return Ok(0);
        }

        let alpha_scale = u32::from(polygon_alpha.min(31)) * 255 / 31;
        let mut written = 0_usize;
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let px = x * G3D_SUBPIXEL_SCALE + G3D_SUBPIXEL_SCALE / 2;
                let py = y * G3D_SUBPIXEL_SCALE + G3D_SUBPIXEL_SCALE / 2;
                let w0 = orient(b, c, px, py);
                let w1 = orient(c, a, px, py);
                let w2 = orient(a, b, px, py);
                if w0 < 0 || w1 < 0 || w2 < 0 {
                    continue;
                }

                let inverse_w = w0 * i128::from(a.inverse_w)
                    + w1 * i128::from(b.inverse_w)
                    + w2 * i128::from(c.inverse_w);
                if inverse_w <= 0 {
                    continue;
                }
                let s_over_w = w0 * i128::from(a.texture_coordinates[0]) * i128::from(a.inverse_w)
                    + w1 * i128::from(b.texture_coordinates[0]) * i128::from(b.inverse_w)
                    + w2 * i128::from(c.texture_coordinates[0]) * i128::from(c.inverse_w);
                let t_over_w = w0 * i128::from(a.texture_coordinates[1]) * i128::from(a.inverse_w)
                    + w1 * i128::from(b.texture_coordinates[1]) * i128::from(b.inverse_w)
                    + w2 * i128::from(c.texture_coordinates[1]) * i128::from(c.inverse_w);
                let s = (s_over_w / inverse_w).div_euclid(16);
                let t = (t_over_w / inverse_w).div_euclid(16);
                let s = i32::try_from(s).unwrap_or(if s < 0 { i32::MIN } else { i32::MAX });
                let t = i32::try_from(t).unwrap_or(if t < 0 { i32::MIN } else { i32::MAX });
                let texel = texture.sample(s, t, repeat_s, repeat_t, flip_s, flip_t);

                let z = interpolate_u32(w0, a.depth, w1, b.depth, w2, c.depth, area);
                let index = y as usize * self.width as usize + x as usize;
                if (depth_equal_test && z > self.depth[index])
                    || (!depth_equal_test && z >= self.depth[index])
                {
                    continue;
                }

                let mut vertex_color = [0_u8; 4];
                for channel in 0..4 {
                    vertex_color[channel] = interpolate_u8(
                        w0,
                        a.color[channel],
                        w1,
                        b.color[channel],
                        w2,
                        c.color[channel],
                        area,
                    );
                }
                let texture_alpha = u32::from(texel[3]);
                let source_alpha = texture_alpha * alpha_scale / 255;
                if source_alpha == 0 {
                    continue;
                }

                let mut source_rgb = [0_u8; 3];
                for channel in 0..3 {
                    source_rgb[channel] = match polygon_mode {
                        0 => {
                            (u32::from(texel[channel]) * u32::from(vertex_color[channel]) / 255)
                                as u8
                        }
                        1 => {
                            ((u32::from(texel[channel]) * texture_alpha
                                + u32::from(vertex_color[channel]) * (255 - texture_alpha))
                                / 255) as u8
                        }
                        _ => unreachable!("polygon mode validated above"),
                    };
                }

                let destination = self.color[index];
                let destination_alpha = u32::from(destination[3]);
                let inverse_alpha = 255 - source_alpha;
                let output_alpha = source_alpha + destination_alpha * inverse_alpha / 255;
                if output_alpha == 0 {
                    continue;
                }
                for channel in 0..3 {
                    let source = u32::from(source_rgb[channel]) * source_alpha;
                    let destination =
                        u32::from(destination[channel]) * destination_alpha * inverse_alpha / 255;
                    self.color[index][channel] =
                        ((source + destination) / output_alpha).min(255) as u8;
                }
                self.color[index][3] = output_alpha.min(255) as u8;

                if source_alpha == 255 || update_depth_for_translucent {
                    self.depth[index] = z;
                }
                written += 1;
            }
        }

        Ok(written)
    }
}

fn orient(a: G3dScreenVertex, b: G3dScreenVertex, x: i32, y: i32) -> i128 {
    (i128::from(b.x_q4) - i128::from(a.x_q4)) * (i128::from(y) - i128::from(a.y_q4))
        - (i128::from(b.y_q4) - i128::from(a.y_q4)) * (i128::from(x) - i128::from(a.x_q4))
}

fn interpolate_u32(w0: i128, v0: u32, w1: i128, v1: u32, w2: i128, v2: u32, area: i128) -> u32 {
    let value = (w0 * i128::from(v0) + w1 * i128::from(v1) + w2 * i128::from(v2)) / area;
    value.clamp(0, i128::from(u32::MAX)) as u32
}

fn interpolate_u8(w0: i128, v0: u8, w1: i128, v1: u8, w2: i128, v2: u8, area: i128) -> u8 {
    let value = (w0 * i128::from(v0) + w1 * i128::from(v1) + w2 * i128::from(v2)) / area;
    value.clamp(0, 255) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::g3d_texture::{G3dTexture, GxTextureFormat};

    const RED: [u8; 4] = [255, 0, 0, 255];
    const GREEN: [u8; 4] = [0, 255, 0, 255];

    #[test]
    fn fixed_point_identity_and_translation_preserve_positions() {
        let position = [12 * FX32_ONE, -3 * FX32_ONE, 7 * FX32_ONE];
        assert_eq!(
            G3dMatrix4::identity().transform_position(position),
            Ok([position[0], position[1], position[2], FX32_ONE])
        );
        assert_eq!(
            G3dMatrix4::translation(FX32_ONE, 2 * FX32_ONE, 0).transform_position(position),
            Ok([13 * FX32_ONE, -FX32_ONE, 7 * FX32_ONE, FX32_ONE])
        );
    }

    #[test]
    fn homogeneous_transform_preserves_input_w() {
        let matrix = G3dMatrix4::identity();
        assert_eq!(
            matrix.transform_homogeneous([FX32_ONE, -FX32_ONE, 0, FX32_ONE / 2]),
            Ok([FX32_ONE, -FX32_ONE, 0, FX32_ONE / 2])
        );
        assert_eq!(
            matrix.transform_position([FX32_ONE, -FX32_ONE, 0]),
            Ok([FX32_ONE, -FX32_ONE, 0, FX32_ONE])
        );
    }

    #[test]
    fn matrix_multiplication_composes_scale_and_translation() {
        let matrix = G3dMatrix4::translation(FX32_ONE, 0, 0)
            .multiply(G3dMatrix4::scale(2 * FX32_ONE, FX32_ONE, FX32_ONE))
            .unwrap();
        assert_eq!(
            matrix.transform_position([3 * FX32_ONE, 0, 0]).unwrap()[0],
            7 * FX32_ONE
        );
    }

    #[test]
    fn projection_maps_clip_center_to_target_center() {
        let vertex = G3dMatrix4::project([0, 0, 0, FX32_ONE], RED, 256, 192).unwrap();
        assert_eq!((vertex.x_q4, vertex.y_q4), (128 * 16, 96 * 16));
        assert_eq!(vertex.depth, u32::MAX / 2);
    }

    #[test]
    fn clips_triangle_crossing_left_plane_and_interpolates_attributes() {
        let clipped = clip_triangle_homogeneous([
            G3dClipVertex::new([-2 * FX32_ONE, 0, 0, FX32_ONE], RED),
            G3dClipVertex::new([0, -FX32_ONE, 0, FX32_ONE], GREEN),
            G3dClipVertex::new([0, FX32_ONE, 0, FX32_ONE], GREEN),
        ])
        .unwrap();

        assert_eq!(clipped.len(), 4);
        assert!(clipped.iter().all(|vertex| {
            let [x, y, z, w] = vertex.position;
            -w <= x && x <= w && -w <= y && y <= w && -w <= z && z <= w
        }));
        assert!(clipped.iter().any(|vertex| vertex.position[0] == -FX32_ONE));
        assert!(clipped.iter().any(|vertex| vertex.color[0] > 0
            && vertex.color[0] < 255
            && vertex.color[1] > 0
            && vertex.color[1] < 255));
    }

    #[test]
    fn avoids_duplicate_vertices_when_triangle_touches_a_clip_plane() {
        let triangle = [
            G3dClipVertex::new([-FX32_ONE, 0, 0, FX32_ONE], RED),
            G3dClipVertex::new([0, -FX32_ONE / 2, 0, FX32_ONE], GREEN),
            G3dClipVertex::new([0, FX32_ONE / 2, 0, FX32_ONE], GREEN),
        ];
        let clipped = clip_triangle_homogeneous(triangle).unwrap();
        assert_eq!(clipped.len(), 3);
    }

    #[test]
    fn discards_triangle_fully_outside_a_clip_plane() {
        let clipped = clip_triangle_homogeneous([
            G3dClipVertex::new([2 * FX32_ONE, 0, 0, FX32_ONE], RED),
            G3dClipVertex::new([3 * FX32_ONE, FX32_ONE, 0, FX32_ONE], GREEN),
            G3dClipVertex::new([4 * FX32_ONE, -FX32_ONE, 0, FX32_ONE], GREEN),
        ])
        .unwrap();
        assert!(clipped.is_empty());
    }

    #[test]
    fn keeps_triangle_fully_inside_clip_volume() {
        let triangle = [
            G3dClipVertex::new([0, 0, 0, FX32_ONE], RED),
            G3dClipVertex::new([FX32_ONE / 2, 0, 0, FX32_ONE], GREEN),
            G3dClipVertex::new([0, FX32_ONE / 2, 0, FX32_ONE], GREEN),
        ];
        assert_eq!(clip_triangle_homogeneous(triangle).unwrap(), triangle);
    }

    #[test]
    fn imports_rgba8_bytes_and_resets_depth() {
        let rgba = [255_u8, 0, 0, 255, 0, 255, 0, 128];
        let mut target = G3dFrameBuffer::new(2, 1).unwrap();
        target.depth.fill(12);
        target.replace_rgba8_bytes(&rgba).unwrap();

        assert_eq!(target.color(), &[[255, 0, 0, 255], [0, 255, 0, 128]]);
        assert_eq!(target.depth(), &[u32::MAX, u32::MAX]);
    }

    #[test]
    fn rejects_rgba8_buffers_with_wrong_length() {
        let error = G3dFrameBuffer::from_rgba8_bytes(1, 1, &[255, 0, 0]).unwrap_err();
        assert_eq!(
            error,
            G3dError::InvalidRgbaLength {
                expected: 4,
                actual: 3,
            }
        );
    }

    #[test]
    fn triangle_writes_color_and_depth() {
        let mut target = G3dFrameBuffer::new(4, 4).unwrap();
        let a = G3dScreenVertex::at_pixel(0, 0, 100, RED);
        let b = G3dScreenVertex::at_pixel(4, 0, 100, GREEN);
        let c = G3dScreenVertex::at_pixel(0, 4, 100, GREEN);
        assert!(target.draw_triangle(a, b, c) > 0);
        assert_ne!(target.color()[0], [0, 0, 0, 0]);
        assert_eq!(target.depth()[0], 100);
    }

    #[test]
    fn nearer_triangle_occludes_farther_geometry() {
        let mut target = G3dFrameBuffer::new(2, 2).unwrap();
        let triangle = |depth, color| {
            [
                G3dScreenVertex::at_pixel(0, 0, depth, color),
                G3dScreenVertex::at_pixel(2, 0, depth, color),
                G3dScreenVertex::at_pixel(0, 2, depth, color),
            ]
        };
        let far = triangle(500, RED);
        let near = triangle(100, GREEN);
        target.draw_triangle(far[0], far[1], far[2]);
        target.draw_triangle(near[0], near[1], near[2]);
        target.draw_triangle(far[0], far[1], far[2]);
        assert_eq!(target.color()[0], GREEN);
        assert_eq!(target.depth()[0], 100);
    }

    #[test]
    fn textured_triangle_interpolates_uvs_and_samples_different_texels() {
        let mut texels = Vec::new();
        for color in [0x801F_u16, 0x83E0, 0xFC00, 0xFFFF] {
            texels.extend_from_slice(&color.to_le_bytes());
        }
        let texture =
            G3dTexture::decode(GxTextureFormat::Direct, 2, 2, &texels, &[], false).unwrap();

        let white = [255, 255, 255, 255];
        let mut a = G3dScreenVertex::at_pixel(0, 0, 100, white);
        let mut b = G3dScreenVertex::at_pixel(4, 0, 100, white);
        let mut c = G3dScreenVertex::at_pixel(0, 4, 100, white);
        a.texture_coordinates = [0, 0];
        b.texture_coordinates = [32, 0];
        c.texture_coordinates = [0, 32];

        let mut target = G3dFrameBuffer::new(4, 4).unwrap();
        let written = target
            .draw_textured_triangle(
                a, b, c, &texture, false, false, false, false, 31, 0, false, false,
            )
            .unwrap();

        assert!(written > 0);
        assert_eq!(target.color()[0], RED);
        assert_eq!(target.color()[2], GREEN);
    }

    #[test]
    fn decal_preserves_partial_texture_alpha_and_optional_translucent_depth_write() {
        let mut palette = vec![0_u8; 64];
        palette[..2].copy_from_slice(&0x001F_u16.to_le_bytes());
        let texels = vec![0b1000_0000_u8; 8 * 8];
        let texture =
            G3dTexture::decode(GxTextureFormat::A3I5, 8, 8, &texels, &palette, false).unwrap();
        let blue = [0, 0, 255, 255];
        let a = G3dScreenVertex::at_pixel(0, 0, 100, blue);
        let b = G3dScreenVertex::at_pixel(2, 0, 100, blue);
        let c = G3dScreenVertex::at_pixel(0, 2, 100, blue);

        let mut translucent = G3dFrameBuffer::new(2, 2).unwrap();
        translucent
            .draw_textured_triangle(
                a, b, c, &texture, false, false, false, false, 31, 1, false, false,
            )
            .unwrap();
        assert_eq!(translucent.color()[0], [145, 0, 110, 145]);
        assert_eq!(translucent.depth()[0], u32::MAX);

        let mut depth_writing = G3dFrameBuffer::new(2, 2).unwrap();
        depth_writing
            .draw_textured_triangle(
                a, b, c, &texture, false, false, false, false, 31, 1, false, true,
            )
            .unwrap();
        assert_eq!(depth_writing.color()[0], [145, 0, 110, 145]);
        assert_eq!(depth_writing.depth()[0], 100);
    }

    #[test]
    fn rejects_empty_targets_and_invalid_projection_w() {
        assert_eq!(
            G3dFrameBuffer::new(0, 1).unwrap_err(),
            G3dError::EmptyTarget
        );
        assert_eq!(
            G3dMatrix4::project([0, 0, 0, 0], RED, 256, 192),
            Err(G3dError::InvalidClipW)
        );
    }
}
