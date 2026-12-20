//! Background affine tiled (rotoscale) do Nintendo DS.
//!
//! O modo affine regular usa mapa row-major com entradas de 8 bits, tiles 8bpp
//! de 8x8 pixels e uma matriz inversa de transformação PA/PB/PC/PD em 8.8.
//! Os registradores de referência X/Y são valores assinados de 20.8 guardados
//! em registradores de 28 bits. O bit de wrap do BG controla se coordenadas
//! fora do mapa são repetidas ou transparentes.
//!
//! Este módulo não implementa extended affine (mapas 16-bit/paletas estendidas)
//! nem os modos bitmap. Essas variantes possuem layouts e formatos de pixel
//! diferentes e serão tratadas em módulos próprios.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::bg_text::IndexedPixel;
use crate::palette::bgr555_to_rgba;

/// Erros ao configurar ou renderizar um BG affine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AffineBgError {
    /// O mapa não contém exatamente uma entrada por tile da dimensão escolhida.
    MapSizeMismatch {
        /// Quantidade de bytes requerida.
        expected: usize,
        /// Quantidade de bytes fornecida.
        actual: usize,
    },
    /// O índice de tile selecionado aponta para fora do buffer.
    TileOutOfRange {
        /// Índice de tile de 8 bits encontrado no mapa.
        tile: u8,
    },
    /// A paleta fornecida não possui as 256 cores exigidas pelo modo 8bpp.
    PaletteTooSmall {
        /// Quantidade de entradas disponível.
        actual: usize,
    },
    /// O tamanho solicitado não pode ser reservado no host.
    AllocationFailed,
    /// Largura e altura de saída excedem o domínio de índices suportado.
    OutputSizeOverflow,
}

/// Dimensão quadrada suportada pelo affine tiled regular.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AffineBgSize {
    /// Mapa de 128x128 pixels (16x16 tiles).
    S128x128,
    /// Mapa de 256x256 pixels (32x32 tiles).
    S256x256,
    /// Mapa de 512x512 pixels (64x64 tiles).
    S512x512,
    /// Mapa de 1024x1024 pixels (128x128 tiles).
    S1024x1024,
}

impl AffineBgSize {
    /// Dimensão horizontal e vertical em pixels.
    #[must_use]
    pub const fn dimensions(self) -> (u32, u32) {
        match self {
            Self::S128x128 => (128, 128),
            Self::S256x256 => (256, 256),
            Self::S512x512 => (512, 512),
            Self::S1024x1024 => (1024, 1024),
        }
    }

    /// Quantidade de bytes que o mapa row-major precisa conter.
    #[must_use]
    pub const fn map_bytes(self) -> usize {
        let (width, height) = self.dimensions();
        (width as usize / 8) * (height as usize / 8)
    }
}

/// Matriz de transformação e ponto de referência dos registradores BG affine.
///
/// PA/PB/PC/PD são coeficientes assinados 8.8. A referência é assinada 20.8,
/// armazenada como inteiro em unidades de 1/256 de pixel. Os valores são a
/// transformação inversa: cada pixel de tela consulta uma posição no BG.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AffineBgTransform {
    /// Incremento de X de origem para cada pixel horizontal de tela (8.8).
    pub pa: i16,
    /// Incremento de X de origem para cada pixel vertical de tela (8.8).
    pub pb: i16,
    /// Incremento de Y de origem para cada pixel horizontal de tela (8.8).
    pub pc: i16,
    /// Incremento de Y de origem para cada pixel vertical de tela (8.8).
    pub pd: i16,
    /// Referência X assinada 20.8 (unidades 1/256 de pixel).
    pub reference_x: i32,
    /// Referência Y assinada 20.8 (unidades 1/256 de pixel).
    pub reference_y: i32,
}

impl AffineBgTransform {
    /// Transformação identidade: um pixel de tela consulta o mesmo pixel do BG.
    #[must_use]
    pub const fn identity() -> Self {
        Self {
            pa: 0x0100,
            pb: 0,
            pc: 0,
            pd: 0x0100,
            reference_x: 0,
            reference_y: 0,
        }
    }

    /// Constrói uma matriz a partir dos valores de registrador de referência.
    ///
    /// BGxX e BGxY são armazenados em 28 bits; o bit 27 é o sinal e os oito
    /// bits menos significativos representam a fração.
    #[must_use]
    pub const fn from_registers(
        pa: i16,
        pb: i16,
        pc: i16,
        pd: i16,
        reference_x: u32,
        reference_y: u32,
    ) -> Self {
        Self {
            pa,
            pb,
            pc,
            pd,
            reference_x: sign_extend_28(reference_x),
            reference_y: sign_extend_28(reference_y),
        }
    }

    /// Converte uma referência 28-bit de registrador para i32 assinado.
    #[must_use]
    pub const fn sign_extend_reference(value: u32) -> i32 {
        sign_extend_28(value)
    }

    /// Retorna X/Y normalizados ao domínio assinado de 28 bits dos registradores.
    ///
    /// Também protege as camadas contra valores preenchidos diretamente nos
    /// campos públicos em vez de usar `from_registers`.
    #[must_use]
    pub const fn normalized_reference(self) -> (i32, i32) {
        (
            sign_extend_28(self.reference_x as u32),
            sign_extend_28(self.reference_y as u32),
        )
    }
}

const fn sign_extend_28(value: u32) -> i32 {
    let masked = value & 0x0FFF_FFFF;
    if masked & 0x0800_0000 != 0 {
        (masked as i32) | !0x0FFF_FFFF
    } else {
        masked as i32
    }
}

/// Camada affine tiled regular sobre mapa e tiles fornecidos pelo chamador.
#[derive(Debug, Clone, Copy)]
pub struct AffineBg<'a> {
    size: AffineBgSize,
    map: &'a [u8],
    tiles: &'a [u8],
    transform: AffineBgTransform,
    wrap: bool,
}

impl<'a> AffineBg<'a> {
    /// Cria o BG e valida o tamanho exato do mapa row-major.
    ///
    /// Cada byte do mapa seleciona um tile 8bpp de 64 bytes. O buffer de tiles
    /// pode conter até 256 tiles, pois a entrada de mapa tem 8 bits.
    pub fn new(size: AffineBgSize, map: &'a [u8], tiles: &'a [u8]) -> Result<Self, AffineBgError> {
        let expected = size.map_bytes();
        if map.len() != expected {
            return Err(AffineBgError::MapSizeMismatch {
                expected,
                actual: map.len(),
            });
        }
        Ok(Self {
            size,
            map,
            tiles,
            transform: AffineBgTransform::identity(),
            wrap: false,
        })
    }

    /// Define os coeficientes e a referência affine.
    #[must_use]
    pub const fn with_transform(mut self, transform: AffineBgTransform) -> Self {
        self.transform = transform;
        self
    }

    /// Define o bit de wrap de área do BG affine.
    #[must_use]
    pub const fn with_wrap(mut self, wrap: bool) -> Self {
        self.wrap = wrap;
        self
    }

    /// Retorna a dimensão do mapa em pixels.
    #[must_use]
    pub const fn size(&self) -> AffineBgSize {
        self.size
    }

    /// Retorna a transformação ativa.
    #[must_use]
    pub const fn transform(&self) -> AffineBgTransform {
        self.transform
    }

    /// Informa se a área fora do mapa é repetida.
    #[must_use]
    pub const fn wraps(&self) -> bool {
        self.wrap
    }

    /// Retorna o pixel indexado na coordenada de tela, com a transformação.
    ///
    /// O índice 0 é transparente, assim como nas camadas paletizadas do DS.
    pub fn pixel(&self, screen_x: u32, screen_y: u32) -> Result<IndexedPixel, AffineBgError> {
        let (width, height) = self.size.dimensions();
        let x = i64::from(screen_x);
        let y = i64::from(screen_y);
        let (reference_x, reference_y) = self.transform.normalized_reference();
        let source_x_fixed = i64::from(reference_x)
            + i64::from(self.transform.pa) * x
            + i64::from(self.transform.pb) * y;
        let source_y_fixed = i64::from(reference_y)
            + i64::from(self.transform.pc) * x
            + i64::from(self.transform.pd) * y;

        // Os registradores usam 8 bits fracionários. A conversão aritmética
        // preserva o arredondamento para baixo de coordenadas negativas.
        let mut source_x = source_x_fixed >> 8;
        let mut source_y = source_y_fixed >> 8;
        if self.wrap {
            source_x = source_x.rem_euclid(i64::from(width));
            source_y = source_y.rem_euclid(i64::from(height));
        } else if source_x < 0
            || source_y < 0
            || source_x >= i64::from(width)
            || source_y >= i64::from(height)
        {
            return Ok(IndexedPixel::default());
        }

        let tile_width = width / 8;
        let tile_x = source_x as u32 / 8;
        let tile_y = source_y as u32 / 8;
        let map_index = (tile_y * tile_width + tile_x) as usize;
        let tile = self.map[map_index];
        let pixel_x = source_x as usize % 8;
        let pixel_y = source_y as usize % 8;
        let tile_offset = usize::from(tile) * 64;
        let pixel_offset = tile_offset + pixel_y * 8 + pixel_x;
        let index = *self
            .tiles
            .get(pixel_offset)
            .ok_or(AffineBgError::TileOutOfRange { tile })?;

        Ok(IndexedPixel { bank: 0, index })
    }

    /// Renderiza uma região da tela para pixels indexados.
    pub fn render(&self, width: u32, height: u32) -> Result<Vec<IndexedPixel>, AffineBgError> {
        let count = usize::try_from(width)
            .ok()
            .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
            .ok_or(AffineBgError::OutputSizeOverflow)?;
        let mut output = Vec::new();
        output
            .try_reserve_exact(count)
            .map_err(|_| AffineBgError::AllocationFailed)?;
        for y in 0..height {
            for x in 0..width {
                output.push(self.pixel(x, y)?);
            }
        }
        Ok(output)
    }

    /// Renderiza a região para RGBA8 com uma paleta BGR555 de 256 cores.
    pub fn render_rgba(
        &self,
        palette: &[u16],
        width: u32,
        height: u32,
    ) -> Result<Vec<[u8; 4]>, AffineBgError> {
        if palette.len() < 256 {
            return Err(AffineBgError::PaletteTooSmall {
                actual: palette.len(),
            });
        }
        let count = usize::try_from(width)
            .ok()
            .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
            .ok_or(AffineBgError::OutputSizeOverflow)?;
        let mut output = Vec::new();
        output
            .try_reserve_exact(count)
            .map_err(|_| AffineBgError::AllocationFailed)?;
        for y in 0..height {
            for x in 0..width {
                let pixel = self.pixel(x, y)?;
                output.push(if pixel.is_opaque() {
                    bgr555_to_rgba(palette[usize::from(pixel.index)])
                } else {
                    [0, 0, 0, 0]
                });
            }
        }
        Ok(output)
    }
}

impl Display for AffineBgError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::MapSizeMismatch { expected, actual } => {
                write!(
                    formatter,
                    "mapa affine com {actual} bytes; esperado {expected}"
                )
            }
            Self::TileOutOfRange { tile } => {
                write!(formatter, "tile affine {tile} fora do buffer de tiles")
            }
            Self::PaletteTooSmall { actual } => {
                write!(
                    formatter,
                    "paleta affine com {actual} entradas; esperado 256"
                )
            }
            Self::AllocationFailed => {
                formatter.write_str("não foi possível reservar o framebuffer affine")
            }
            Self::OutputSizeOverflow => {
                formatter.write_str("dimensões de saída affine excedem os limites suportados")
            }
        }
    }
}

impl Error for AffineBgError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (Vec<u8>, Vec<u8>) {
        let mut map = vec![0_u8; AffineBgSize::S128x128.map_bytes()];
        map[0] = 1;
        map[1] = 2;
        map[15] = 3;
        let mut tiles = vec![0_u8; 4 * 64];
        tiles[64..128].fill(1);
        tiles[128..192].fill(2);
        tiles[192..256].fill(3);
        (map, tiles)
    }

    #[test]
    fn identity_matrix_samples_row_major_affine_map_and_8bpp_tiles() {
        let (map, tiles) = fixture();
        let bg = AffineBg::new(AffineBgSize::S128x128, &map, &tiles).unwrap();
        assert_eq!(bg.pixel(0, 0).unwrap().index, 1);
        assert_eq!(bg.pixel(8, 0).unwrap().index, 2);
        assert_eq!(bg.pixel(0, 8).unwrap().index, 0);
    }

    #[test]
    fn affine_matrix_rotates_and_translates_screen_coordinates() {
        let (map, tiles) = fixture();
        let transform = AffineBgTransform {
            pa: 0,
            pb: 0x0100,
            pc: -0x0100,
            pd: 0,
            reference_x: 8 << 8,
            reference_y: 0,
        };
        let bg = AffineBg::new(AffineBgSize::S128x128, &map, &tiles)
            .unwrap()
            .with_transform(transform);
        assert_eq!(bg.pixel(0, 0).unwrap().index, 2);
        assert_eq!(bg.pixel(0, 1).unwrap().index, 2);
    }

    #[test]
    fn out_of_area_pixels_are_transparent_or_wrap_when_enabled() {
        let (map, tiles) = fixture();
        let transform = AffineBgTransform {
            reference_x: -0x0100,
            ..AffineBgTransform::identity()
        };
        let clipped = AffineBg::new(AffineBgSize::S128x128, &map, &tiles)
            .unwrap()
            .with_transform(transform);
        assert_eq!(clipped.pixel(0, 0).unwrap(), IndexedPixel::default());

        let wrapped = clipped.with_wrap(true);
        assert_eq!(wrapped.pixel(0, 0).unwrap().index, 3);
    }

    #[test]
    fn register_references_are_sign_extended_from_28_bits() {
        assert_eq!(
            AffineBgTransform::sign_extend_reference(0x07FF_FFFF),
            0x07FF_FFFF
        );
        assert_eq!(
            AffineBgTransform::sign_extend_reference(0x0800_0000),
            -0x0800_0000
        );
        assert_eq!(AffineBgTransform::sign_extend_reference(0x0FFF_FF00), -256);
        let transform = AffineBgTransform::from_registers(256, 0, 0, 256, 0x0FFF_FF00, 0);
        assert_eq!(transform.reference_x, -256);
    }

    #[test]
    fn public_reference_fields_are_normalized_to_signed_28_bit_registers() {
        let transform = AffineBgTransform {
            reference_x: 0x0800_0000,
            reference_y: 0x0FFF_FF00,
            ..AffineBgTransform::identity()
        };
        assert_eq!(transform.normalized_reference(), (-0x0800_0000, -256));
    }

    #[test]
    fn rejects_short_maps_tiles_and_palettes() {
        assert_eq!(
            AffineBg::new(AffineBgSize::S128x128, &[0; 255], &[]).unwrap_err(),
            AffineBgError::MapSizeMismatch {
                expected: 256,
                actual: 255
            }
        );
        let map = vec![255_u8; 256];
        let bg = AffineBg::new(AffineBgSize::S128x128, &map, &[]).unwrap();
        assert_eq!(
            bg.pixel(0, 0),
            Err(AffineBgError::TileOutOfRange { tile: 255 })
        );
        let (map, tiles) = fixture();
        let bg = AffineBg::new(AffineBgSize::S128x128, &map, &tiles).unwrap();
        assert_eq!(
            bg.render_rgba(&[0; 16], 1, 1),
            Err(AffineBgError::PaletteTooSmall { actual: 16 })
        );
    }
}
