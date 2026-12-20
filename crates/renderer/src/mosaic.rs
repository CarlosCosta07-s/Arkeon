//! Mosaico de BG e OBJ conforme o registrador MOSAIC do Nintendo DS.
//!
//! O registrador guarda quatro dimensões independentes: H/V para BG no byte
//! baixo e H/V para OBJ no byte alto. Cada campo representa tamanho menos um,
//! portanto o intervalo efetivo de cada eixo é 1..=16 pixels.
//!
//! A amostragem usa a origem global da grade da tela: (x - x % H, y - y % V).
//! BGs rasterizados são amostrados nessa grade depois de sua transformação;
//! OBJ usa a mesma fase de tela, mas limita a amostra ao canvas daquele sprite.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::bg_text::IndexedPixel;

/// Erros ao aplicar mosaico a um buffer de pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MosaicError {
    /// Largura ou altura do quadro é zero.
    EmptyTarget,
    /// Dimensão de mosaico fora do intervalo 1..=16.
    InvalidSize {
        /// Largura recebida.
        horizontal: u8,
        /// Altura recebida.
        vertical: u8,
    },
    /// O buffer não possui exatamente um pixel por posição do quadro.
    PixelCountMismatch {
        /// Quantidade de pixels esperada.
        expected: usize,
        /// Quantidade de pixels recebida.
        actual: usize,
    },
    /// A multiplicação das dimensões excedeu o limite de usize.
    TargetSizeOverflow,
    /// Não foi possível reservar a memória do quadro de saída.
    AllocationFailed,
}

impl Display for MosaicError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyTarget => {
                formatter.write_str("alvo de mosaico precisa ter dimensões positivas")
            }
            Self::InvalidSize {
                horizontal,
                vertical,
            } => write!(
                formatter,
                "tamanho de mosaico inválido: {horizontal}x{vertical}; esperado 1..=16"
            ),
            Self::PixelCountMismatch { expected, actual } => write!(
                formatter,
                "buffer de mosaico com {actual} pixels; esperado {expected}"
            ),
            Self::TargetSizeOverflow => {
                formatter.write_str("dimensões do mosaico excedem o limite de memória")
            }
            Self::AllocationFailed => {
                formatter.write_str("não foi possível reservar o buffer de mosaico")
            }
        }
    }
}

impl Error for MosaicError {}

/// Tamanho da célula de mosaico para um tipo de camada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MosaicSize {
    horizontal: u8,
    vertical: u8,
}

impl MosaicSize {
    /// Tamanho neutro 1x1: não altera a imagem.
    #[must_use]
    pub const fn one() -> Self {
        Self {
            horizontal: 1,
            vertical: 1,
        }
    }

    /// Cria um tamanho explícito entre 1 e 16 pixels por eixo.
    ///
    /// # Errors
    ///
    /// Retorna `InvalidSize` se qualquer eixo estiver fora de 1..=16.
    pub fn new(horizontal: u8, vertical: u8) -> Result<Self, MosaicError> {
        if !(1..=16).contains(&horizontal) || !(1..=16).contains(&vertical) {
            return Err(MosaicError::InvalidSize {
                horizontal,
                vertical,
            });
        }
        Ok(Self {
            horizontal,
            vertical,
        })
    }

    /// Cria tamanho a partir dos campos H/V codificados como tamanho menos um.
    #[must_use]
    pub const fn from_register_fields(horizontal_minus_one: u8, vertical_minus_one: u8) -> Self {
        Self {
            horizontal: (horizontal_minus_one & 0x0F) + 1,
            vertical: (vertical_minus_one & 0x0F) + 1,
        }
    }

    /// Largura horizontal da célula, em pixels.
    #[must_use]
    pub const fn horizontal(self) -> u8 {
        self.horizontal
    }

    /// Altura vertical da célula, em pixels.
    #[must_use]
    pub const fn vertical(self) -> u8 {
        self.vertical
    }

    /// Retorna o primeiro pixel da célula que contém a coordenada de tela.
    #[must_use]
    pub const fn source_position(self, x: u32, y: u32) -> (u32, u32) {
        (x - x % self.horizontal as u32, y - y % self.vertical as u32)
    }

    /// Aplica a grade ao buffer indexado, preservando transparência e banco.
    ///
    /// # Errors
    ///
    /// Retorna erro se as dimensões forem zero, excederem `usize`, ou se o
    /// buffer não contiver exatamente `width * height` pixels.
    pub fn apply_indexed(
        self,
        width: u32,
        height: u32,
        pixels: &[IndexedPixel],
    ) -> Result<Vec<IndexedPixel>, MosaicError> {
        let count = checked_pixel_count(width, height)?;
        if pixels.len() != count {
            return Err(MosaicError::PixelCountMismatch {
                expected: count,
                actual: pixels.len(),
            });
        }
        let mut output = Vec::new();
        output
            .try_reserve_exact(count)
            .map_err(|_| MosaicError::AllocationFailed)?;
        for y in 0..height {
            for x in 0..width {
                let (source_x, source_y) = self.source_position(x, y);
                let source_index = source_y as usize * width as usize + source_x as usize;
                output.push(pixels[source_index]);
            }
        }
        Ok(output)
    }

    /// Aplica a grade a um buffer RGBA8; alpha zero também é propagado.
    ///
    /// # Errors
    ///
    /// Retorna erro se as dimensões forem zero, excederem `usize`, ou se o
    /// buffer não contiver exatamente `width * height` pixels.
    pub fn apply_rgba(
        self,
        width: u32,
        height: u32,
        pixels: &[[u8; 4]],
    ) -> Result<Vec<[u8; 4]>, MosaicError> {
        let count = checked_pixel_count(width, height)?;
        if pixels.len() != count {
            return Err(MosaicError::PixelCountMismatch {
                expected: count,
                actual: pixels.len(),
            });
        }
        let mut output = Vec::new();
        output
            .try_reserve_exact(count)
            .map_err(|_| MosaicError::AllocationFailed)?;
        for y in 0..height {
            for x in 0..width {
                let (source_x, source_y) = self.source_position(x, y);
                let source_index = source_y as usize * width as usize + source_x as usize;
                output.push(pixels[source_index]);
            }
        }
        Ok(output)
    }
}

/// Os quatro tamanhos do registrador MOSAIC (0x0400004C/0x0400104C).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MosaicRegisters {
    bg: MosaicSize,
    obj: MosaicSize,
}

impl MosaicRegisters {
    /// Decodifica o valor completo de MOSAIC.
    ///
    /// Bits 0..3/4..7 são H/V de BG; bits 8..11/12..15 são H/V de OBJ.
    #[must_use]
    pub const fn from_register(value: u16) -> Self {
        Self {
            bg: MosaicSize::from_register_fields(value as u8, (value >> 4) as u8),
            obj: MosaicSize::from_register_fields((value >> 8) as u8, (value >> 12) as u8),
        }
    }

    /// Tamanho de mosaico configurado para BG.
    #[must_use]
    pub const fn background(self) -> MosaicSize {
        self.bg
    }

    /// Tamanho de mosaico configurado para OBJ.
    #[must_use]
    pub const fn objects(self) -> MosaicSize {
        self.obj
    }
}

fn checked_pixel_count(width: u32, height: u32) -> Result<usize, MosaicError> {
    if width == 0 || height == 0 {
        return Err(MosaicError::EmptyTarget);
    }
    usize::try_from(width)
        .ok()
        .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
        .ok_or(MosaicError::TargetSizeOverflow)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_bg_and_obj_sizes_from_register_halves() {
        let registers = MosaicRegisters::from_register(0x3100);
        assert_eq!(registers.background(), MosaicSize::one());
        assert_eq!(registers.objects(), MosaicSize::new(2, 4).unwrap());

        let registers = MosaicRegisters::from_register(0x0031);
        assert_eq!(registers.background(), MosaicSize::new(2, 4).unwrap());
        assert_eq!(registers.objects(), MosaicSize::one());
    }

    #[test]
    fn indexed_mosaic_samples_the_top_left_of_each_screen_cell() {
        let pixels = (0..15)
            .map(|index| IndexedPixel {
                bank: (index / 16) as u8,
                index: index as u8,
            })
            .collect::<Vec<_>>();
        let result = MosaicSize::new(2, 4)
            .unwrap()
            .apply_indexed(3, 5, &pixels)
            .unwrap();

        assert_eq!(result[0].index, 0);
        assert_eq!(result[1].index, 0);
        assert_eq!(result[2].index, 2);
        assert_eq!(result[9].index, 0);
        assert_eq!(result[12].index, 12);
        assert_eq!(result[14].index, 14);
    }

    #[test]
    fn rgba_mosaic_propagates_transparency_and_full_color() {
        let pixels = [
            [255, 0, 0, 255],
            [0, 255, 0, 0],
            [0, 0, 255, 255],
            [255, 255, 0, 255],
        ];
        let result = MosaicSize::new(2, 2)
            .unwrap()
            .apply_rgba(2, 2, &pixels)
            .unwrap();
        assert_eq!(result, vec![pixels[0]; 4]);
    }

    #[test]
    fn rejects_invalid_sizes_and_mismatched_pixel_counts() {
        assert_eq!(
            MosaicSize::new(17, 1),
            Err(MosaicError::InvalidSize {
                horizontal: 17,
                vertical: 1
            })
        );
        assert_eq!(
            MosaicSize::new(2, 2).unwrap().apply_rgba(2, 2, &[]),
            Err(MosaicError::PixelCountMismatch {
                expected: 4,
                actual: 0
            })
        );
        assert_eq!(
            MosaicSize::one().apply_indexed(0, 1, &[]),
            Err(MosaicError::EmptyTarget)
        );
    }
}
