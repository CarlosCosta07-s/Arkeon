//! BG extended affine do Nintendo DS.
//!
//! Esta variante usa entradas de mapa de 16 bits, tiles 8bpp e a mesma
//! transformação inversa PA/PB/PC/PD 8.8 das camadas affine regulares.
//! Cada entrada contém tile nos bits 0..9, H-flip no bit 10, V-flip no
//! bit 11 e linha de paleta nos bits 12..15.
//!
//! Quando uma paleta estendida é fornecida, a linha seleciona 256 cores
//! dentro do slot de 16 linhas. Sem paleta estendida, usa-se a paleta BG
//! normal de 256 entradas e a linha do mapa é ignorada. A implementação é
//! independente; nenhum código ou asset de Eidos foi copiado.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::affine_bg::{AffineBgSize, AffineBgTransform};
use crate::palette::bgr555_to_rgba;

/// Paleta BG estendida completa: 16 linhas x 256 cores BGR555.
pub const EXTENDED_BG_PALETTE_COLORS: usize = 16 * 256;

/// Tamanho em bytes de um slot de paleta BG estendida.
pub const EXTENDED_BG_PALETTE_BYTES: usize = EXTENDED_BG_PALETTE_COLORS * 2;

/// Erros ao construir ou rasterizar um BG extended affine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtendedAffineError {
    /// O mapa não contém dois bytes por entrada de tile na dimensão selecionada.
    MapSizeMismatch {
        /// Quantidade de bytes esperada.
        expected: usize,
        /// Quantidade de bytes recebida.
        actual: usize,
    },
    /// O índice de tile de 10 bits aponta para fora do buffer 8bpp.
    TileOutOfRange {
        /// Índice de tile do mapa.
        tile: u16,
    },
    /// A paleta BG normal precisa ter pelo menos 256 cores.
    BasePaletteTooSmall {
        /// Quantidade de cores disponível.
        actual: usize,
    },
    /// O slot de paleta estendida precisa ter 4096 cores BGR555.
    ExtendedPaletteTooSmall {
        /// Quantidade de cores disponível.
        actual: usize,
    },
    /// As dimensões da saída excederam o domínio de índices do host.
    OutputSizeOverflow,
    /// Não foi possível reservar o framebuffer de saída.
    AllocationFailed,
}

impl Display for ExtendedAffineError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::MapSizeMismatch { expected, actual } => {
                write!(
                    formatter,
                    "mapa extended affine com {actual} bytes; esperado {expected}"
                )
            }
            Self::TileOutOfRange { tile } => {
                write!(formatter, "tile extended affine {tile} fora do buffer")
            }
            Self::BasePaletteTooSmall { actual } => {
                write!(
                    formatter,
                    "paleta BG normal com {actual} cores; esperado 256"
                )
            }
            Self::ExtendedPaletteTooSmall { actual } => write!(
                formatter,
                "paleta BG estendida com {actual} cores; esperado {EXTENDED_BG_PALETTE_COLORS}"
            ),
            Self::OutputSizeOverflow => {
                formatter.write_str("dimensões extended affine excedem o limite do host")
            }
            Self::AllocationFailed => {
                formatter.write_str("não foi possível reservar a saída extended affine")
            }
        }
    }
}

impl Error for ExtendedAffineError {}

/// Resultado de uma consulta de pixel no mapa extended affine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtendedAffinePixel {
    /// Coordenada fora da área sem wrap ou índice de tile transparente (0).
    Transparent,
    /// Índice 8bpp e linha de paleta de quatro bits da entrada do mapa.
    Indexed {
        /// Índice de cor 8bpp (1..=255).
        index: u8,
        /// Linha da paleta estendida (0..=15).
        palette_row: u8,
    },
}

/// BG extended affine host-side sobre mapa e tiles lineares.
#[derive(Debug, Clone, Copy)]
pub struct ExtendedAffineBg<'a> {
    size: AffineBgSize,
    map: &'a [u8],
    tiles: &'a [u8],
    transform: AffineBgTransform,
    wrap: bool,
}

impl<'a> ExtendedAffineBg<'a> {
    /// Cria a camada e valida o tamanho exato do mapa de entradas u16.
    ///
    /// Cada entrada ocupa dois bytes little-endian. O buffer de caracteres é
    /// composto por tiles 8x8 de 64 bytes, endereçados pelo campo de 10 bits.
    pub fn new(
        size: AffineBgSize,
        map: &'a [u8],
        tiles: &'a [u8],
    ) -> Result<Self, ExtendedAffineError> {
        let expected = size
            .map_bytes()
            .checked_mul(2)
            .ok_or(ExtendedAffineError::OutputSizeOverflow)?;
        if map.len() != expected {
            return Err(ExtendedAffineError::MapSizeMismatch {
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

    /// Define PA/PB/PC/PD 8.8 e BGxX/BGxY signed 20.8.
    #[must_use]
    pub const fn with_transform(mut self, transform: AffineBgTransform) -> Self {
        self.transform = transform;
        self
    }

    /// Define o bit wrap/overflow da camada.
    #[must_use]
    pub const fn with_wrap(mut self, wrap: bool) -> Self {
        self.wrap = wrap;
        self
    }

    /// Dimensão do mapa em pixels.
    #[must_use]
    pub const fn size(&self) -> AffineBgSize {
        self.size
    }

    /// Transformação ativa.
    #[must_use]
    pub const fn transform(&self) -> AffineBgTransform {
        self.transform
    }

    /// Estado do wrap.
    #[must_use]
    pub const fn wraps(&self) -> bool {
        self.wrap
    }

    /// Consulta um pixel de tela, aplicando a matriz affine e os flags do mapa.
    ///
    /// O mapa é row-major: entry = tile_y * (width / 8) + tile_x.
    pub fn pixel(
        &self,
        screen_x: u32,
        screen_y: u32,
    ) -> Result<ExtendedAffinePixel, ExtendedAffineError> {
        let (width, height) = self.size.dimensions();
        let (reference_x, reference_y) = self.transform.normalized_reference();
        let source_x = floor_fixed_8(
            i64::from(reference_x)
                + i64::from(self.transform.pa) * i64::from(screen_x)
                + i64::from(self.transform.pb) * i64::from(screen_y),
        );
        let source_y = floor_fixed_8(
            i64::from(reference_y)
                + i64::from(self.transform.pc) * i64::from(screen_x)
                + i64::from(self.transform.pd) * i64::from(screen_y),
        );

        let (source_x, source_y) = if self.wrap {
            (
                (source_x as u32 & (width - 1)),
                (source_y as u32 & (height - 1)),
            )
        } else if source_x < 0
            || source_y < 0
            || source_x as u32 >= width
            || source_y as u32 >= height
        {
            return Ok(ExtendedAffinePixel::Transparent);
        } else {
            (source_x as u32, source_y as u32)
        };

        let tiles_wide = width / 8;
        let tile_x = source_x / 8;
        let tile_y = source_y / 8;
        let entry_index = (tile_y * tiles_wide + tile_x) as usize;
        let byte_offset = entry_index * 2;
        let entry = u16::from_le_bytes([self.map[byte_offset], self.map[byte_offset + 1]]);

        let tile = entry & 0x03FF;
        let mut local_x = source_x % 8;
        let mut local_y = source_y % 8;
        if entry & 0x0400 != 0 {
            local_x = 7 - local_x;
        }
        if entry & 0x0800 != 0 {
            local_y = 7 - local_y;
        }
        let tile_offset = usize::from(tile) * 64;
        let pixel_offset = tile_offset + (local_y * 8 + local_x) as usize;
        let index = *self
            .tiles
            .get(pixel_offset)
            .ok_or(ExtendedAffineError::TileOutOfRange { tile })?;
        if index == 0 {
            return Ok(ExtendedAffinePixel::Transparent);
        }
        Ok(ExtendedAffinePixel::Indexed {
            index,
            palette_row: (entry >> 12) as u8,
        })
    }

    /// Renderiza RGBA8 usando a paleta BG normal e, opcionalmente, uma paleta estendida.
    ///
    /// Quando extended_palette é Some, o índice é palette_row * 256 + index.
    /// Quando é None, a linha do mapa é ignorada e o índice seleciona uma das
    /// 256 cores BG normais.
    ///
    /// # Errors
    ///
    /// Retorna erro se uma paleta for pequena demais, uma referência de tile
    /// estiver fora do buffer ou a saída não puder ser alocada.
    pub fn render_rgba(
        &self,
        base_palette: &[u16],
        extended_palette: Option<&[u16]>,
        width: u32,
        height: u32,
    ) -> Result<Vec<[u8; 4]>, ExtendedAffineError> {
        if base_palette.len() < 256 {
            return Err(ExtendedAffineError::BasePaletteTooSmall {
                actual: base_palette.len(),
            });
        }
        if let Some(palette) = extended_palette
            && palette.len() < EXTENDED_BG_PALETTE_COLORS
        {
            return Err(ExtendedAffineError::ExtendedPaletteTooSmall {
                actual: palette.len(),
            });
        }

        let count = usize::try_from(width)
            .ok()
            .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
            .ok_or(ExtendedAffineError::OutputSizeOverflow)?;
        let mut output = Vec::new();
        output
            .try_reserve_exact(count)
            .map_err(|_| ExtendedAffineError::AllocationFailed)?;

        for y in 0..height {
            for x in 0..width {
                let rgba = match self.pixel(x, y)? {
                    ExtendedAffinePixel::Transparent => [0, 0, 0, 0],
                    ExtendedAffinePixel::Indexed { index, palette_row } => {
                        let palette_index = if extended_palette.is_some() {
                            usize::from(palette_row) * 256 + usize::from(index)
                        } else {
                            usize::from(index)
                        };
                        let color = match extended_palette {
                            Some(palette) => palette[palette_index],
                            None => base_palette[usize::from(index)],
                        };
                        bgr555_to_rgba(color)
                    }
                };
                output.push(rgba);
            }
        }
        Ok(output)
    }
}

fn floor_fixed_8(value: i64) -> i32 {
    if value >= 0 {
        (value >> 8) as i32
    } else {
        -(((-value) + 255) >> 8) as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map_128(entries: &[(usize, u16)]) -> Vec<u8> {
        let mut map = vec![0_u8; AffineBgSize::S128x128.map_bytes() * 2];
        for &(index, entry) in entries {
            map[index * 2..index * 2 + 2].copy_from_slice(&entry.to_le_bytes());
        }
        map
    }

    fn gradient_tile() -> Vec<u8> {
        let mut tiles = vec![0_u8; 128];
        for y in 0..8 {
            for x in 0..8 {
                tiles[64 + y * 8 + x] = (x + 1) as u8;
            }
        }
        tiles
    }

    #[test]
    fn decodes_16_bit_map_tile_flip_and_palette_row() {
        let map = map_128(&[(0, 1 | 0x0400 | (3 << 12))]);
        let tiles = gradient_tile();
        let bg = ExtendedAffineBg::new(AffineBgSize::S128x128, &map, &tiles).unwrap();
        assert_eq!(
            bg.pixel(0, 0).unwrap(),
            ExtendedAffinePixel::Indexed {
                index: 8,
                palette_row: 3,
            }
        );
        assert_eq!(
            bg.pixel(7, 0).unwrap(),
            ExtendedAffinePixel::Indexed {
                index: 1,
                palette_row: 3,
            }
        );
        assert_eq!(bg.pixel(8, 0).unwrap(), ExtendedAffinePixel::Transparent);
    }

    #[test]
    fn extended_palette_selects_a_256_color_row_and_normal_palette_ignores_row() {
        let map = map_128(&[(0, 1 | (3 << 12))]);
        let tiles = gradient_tile();
        let bg = ExtendedAffineBg::new(AffineBgSize::S128x128, &map, &tiles).unwrap();

        let mut base = vec![0_u16; 256];
        base[1] = 0x001F;
        let mut ext = vec![0_u16; EXTENDED_BG_PALETTE_COLORS];
        ext[3 * 256 + 1] = 0x03E0;

        let from_ext = bg.render_rgba(&base, Some(&ext), 1, 1).unwrap();
        let from_base = bg.render_rgba(&base, None, 1, 1).unwrap();
        assert_eq!(from_ext[0], bgr555_to_rgba(0x03E0));
        assert_eq!(from_base[0], bgr555_to_rgba(0x001F));
    }

    #[test]
    fn affine_reference_and_wrap_are_shared_with_regular_affine_bgs() {
        let mut map = map_128(&[(15, 1)]);
        let tiles = gradient_tile();
        let bg = ExtendedAffineBg::new(AffineBgSize::S128x128, &map, &tiles)
            .unwrap()
            .with_transform(AffineBgTransform::from_registers(
                0x0100,
                0,
                0,
                0x0100,
                (-8_i32 * 256) as u32,
                0,
            ));
        assert_eq!(bg.pixel(0, 0).unwrap(), ExtendedAffinePixel::Transparent);
        assert_eq!(
            bg.with_wrap(true).pixel(0, 0).unwrap(),
            ExtendedAffinePixel::Indexed {
                index: 1,
                palette_row: 0
            }
        );
    }

    #[test]
    fn rejects_short_map_palettes_and_missing_tiles() {
        assert_eq!(
            ExtendedAffineBg::new(AffineBgSize::S128x128, &[0; 2], &[]).unwrap_err(),
            ExtendedAffineError::MapSizeMismatch {
                expected: AffineBgSize::S128x128.map_bytes() * 2,
                actual: 2,
            }
        );

        let map = map_128(&[(0, 4)]);
        let bg = ExtendedAffineBg::new(AffineBgSize::S128x128, &map, &[]).unwrap();
        assert_eq!(
            bg.pixel(0, 0),
            Err(ExtendedAffineError::TileOutOfRange { tile: 4 })
        );
        assert_eq!(
            bg.render_rgba(&[], None, 1, 1),
            Err(ExtendedAffineError::BasePaletteTooSmall { actual: 0 })
        );
        let base = [0_u16; 256];
        assert_eq!(
            bg.render_rgba(&base, Some(&[]), 1, 1),
            Err(ExtendedAffineError::ExtendedPaletteTooSmall { actual: 0 })
        );
    }
}
