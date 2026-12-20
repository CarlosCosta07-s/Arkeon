//! Background bitmap affine do Nintendo DS.
//!
//! Cobre os formatos estendidos de bitmap indexado 8bpp e direct-color 16bpp.
//! O caminho 8bpp usa índice zero transparente e paleta BG; o caminho de
//! 16bpp usa BGR555 nos 15 bits inferiores e bit 15 como alpha. Os dois
//! formatos reutilizam a transformação affine BG2/BG3.
//!
//! Large bitmap (512x1024 e 1024x512) existe somente no engine A e usa 8bpp.
//! Este módulo valida essa restrição, mas não configura DISPCNT nem bancos VRAM.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::affine_bg::AffineBgTransform;
use crate::palette::bgr555_to_rgba;

/// Engine 2D ao qual o bitmap está associado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AffineBitmapEngine {
    /// Engine A (tela principal), que também suporta large bitmap.
    Main,
    /// Engine B (tela secundária).
    Sub,
}

/// Formato de pixel de um bitmap affine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AffineBitmapFormat {
    /// Pixel de 8 bits que indexa a paleta BG de 256 cores; índice zero é transparente.
    Indexed8,
    /// BGR555 little-endian; bit 15 indica se o pixel é opaco.
    DirectColor16,
}

/// Dimensão de saída do bitmap affine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AffineBitmapSize {
    /// Bitmap de 128x128 pixels.
    S128x128,
    /// Bitmap de 256x256 pixels.
    S256x256,
    /// Bitmap de 512x256 pixels.
    S512x256,
    /// Bitmap de 512x512 pixels.
    S512x512,
    /// Large bitmap de 1024x512 pixels (somente engine A, 8bpp).
    Large1024x512,
    /// Large bitmap de 512x1024 pixels (somente engine A, 8bpp).
    Large512x1024,
}

impl AffineBitmapSize {
    /// Largura e altura em pixels.
    #[must_use]
    pub const fn dimensions(self) -> (u32, u32) {
        match self {
            Self::S128x128 => (128, 128),
            Self::S256x256 => (256, 256),
            Self::S512x256 => (512, 256),
            Self::S512x512 => (512, 512),
            Self::Large1024x512 => (1024, 512),
            Self::Large512x1024 => (512, 1024),
        }
    }

    /// Indica se o formato usa os modos large bitmap do engine A.
    #[must_use]
    pub const fn is_large(self) -> bool {
        matches!(self, Self::Large1024x512 | Self::Large512x1024)
    }

    /// Quantidade mínima de bytes do framebuffer.
    #[must_use]
    pub const fn required_bytes(self, format: AffineBitmapFormat) -> usize {
        let (width, height) = self.dimensions();
        let bytes_per_pixel = match format {
            AffineBitmapFormat::Indexed8 => 1,
            AffineBitmapFormat::DirectColor16 => 2,
        };
        (width as usize) * (height as usize) * bytes_per_pixel
    }
}

/// Representação de um pixel após consultar o bitmap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AffineBitmapPixel {
    /// Pixel transparente (índice 0 em 8bpp ou bit 15 zerado em 16bpp).
    Transparent,
    /// Índice de paleta BG não-zero.
    Indexed(u8),
    /// Cor BGR555 em 15 bits, já validada como opaca.
    DirectColor(u16),
}

/// Erros de configuração, acesso e renderização de bitmap affine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AffineBitmapError {
    /// O buffer de pixels é menor que a dimensão e profundidade selecionadas.
    BufferTooSmall {
        /// Quantidade mínima de bytes.
        expected: usize,
        /// Quantidade de bytes fornecida.
        actual: usize,
    },
    /// Large bitmap só é suportado no engine A.
    LargeBitmapRequiresMainEngine,
    /// Large bitmap só suporta o formato de pixels indexado 8bpp.
    LargeBitmapRequiresIndexed8,
    /// O formato indexado precisa de uma paleta de 256 cores.
    PaletteTooSmall {
        /// Quantidade de entradas disponível.
        actual: usize,
    },
    /// Não foi possível reservar memória para a imagem renderizada.
    AllocationFailed,
    /// As dimensões de saída excedem o domínio de índices suportado.
    OutputSizeOverflow,
}

/// Bitmap affine com buffer de origem emprestado.
#[derive(Debug, Clone, Copy)]
pub struct AffineBitmapBg<'a> {
    size: AffineBitmapSize,
    format: AffineBitmapFormat,
    engine: AffineBitmapEngine,
    pixels: &'a [u8],
    transform: AffineBgTransform,
    wrap: bool,
}

impl<'a> AffineBitmapBg<'a> {
    /// Cria o bitmap e valida as combinações engine/tamanho/formato.
    ///
    /// pixels é tratado como um framebuffer linear row-major. Bytes extras
    /// após a dimensão configurada são ignorados.
    pub fn new(
        size: AffineBitmapSize,
        format: AffineBitmapFormat,
        engine: AffineBitmapEngine,
        pixels: &'a [u8],
    ) -> Result<Self, AffineBitmapError> {
        if size.is_large() && engine != AffineBitmapEngine::Main {
            return Err(AffineBitmapError::LargeBitmapRequiresMainEngine);
        }
        if size.is_large() && format != AffineBitmapFormat::Indexed8 {
            return Err(AffineBitmapError::LargeBitmapRequiresIndexed8);
        }
        let expected = size.required_bytes(format);
        if pixels.len() < expected {
            return Err(AffineBitmapError::BufferTooSmall {
                expected,
                actual: pixels.len(),
            });
        }
        Ok(Self {
            size,
            format,
            engine,
            pixels,
            transform: AffineBgTransform::identity(),
            wrap: false,
        })
    }

    /// Define a matriz affine e a origem de referência 20.8.
    #[must_use]
    pub const fn with_transform(mut self, transform: AffineBgTransform) -> Self {
        self.transform = transform;
        self
    }

    /// Define o bit de wrap/area overflow do BG affine.
    #[must_use]
    pub const fn with_wrap(mut self, wrap: bool) -> Self {
        self.wrap = wrap;
        self
    }

    /// Retorna a dimensão do bitmap.
    #[must_use]
    pub const fn size(&self) -> AffineBitmapSize {
        self.size
    }

    /// Retorna o formato do pixel de origem.
    #[must_use]
    pub const fn format(&self) -> AffineBitmapFormat {
        self.format
    }

    /// Retorna o engine associado.
    #[must_use]
    pub const fn engine(&self) -> AffineBitmapEngine {
        self.engine
    }

    /// Retorna a matriz affine ativa.
    #[must_use]
    pub const fn transform(&self) -> AffineBgTransform {
        self.transform
    }

    /// Indica se coordenadas fora da área são repetidas.
    #[must_use]
    pub const fn wraps(&self) -> bool {
        self.wrap
    }

    /// Consulta um pixel de tela transformando-o para o framebuffer de origem.
    pub fn pixel(&self, screen_x: u32, screen_y: u32) -> AffineBitmapPixel {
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
            return AffineBitmapPixel::Transparent;
        }

        let pixel_index = source_y as usize * width as usize + source_x as usize;
        match self.format {
            AffineBitmapFormat::Indexed8 => {
                let index = self.pixels[pixel_index];
                if index == 0 {
                    AffineBitmapPixel::Transparent
                } else {
                    AffineBitmapPixel::Indexed(index)
                }
            }
            AffineBitmapFormat::DirectColor16 => {
                let byte_offset = pixel_index * 2;
                let raw =
                    u16::from_le_bytes([self.pixels[byte_offset], self.pixels[byte_offset + 1]]);
                if raw & 0x8000 == 0 {
                    AffineBitmapPixel::Transparent
                } else {
                    AffineBitmapPixel::DirectColor(raw & 0x7FFF)
                }
            }
        }
    }

    /// Renderiza a região em RGBA8.
    ///
    /// Para Indexed8, palette precisa conter 256 cores BGR555. Para
    /// DirectColor16, a paleta é ignorada e a transparência vem do bit 15.
    pub fn render_rgba(
        &self,
        palette: &[u16],
        width: u32,
        height: u32,
    ) -> Result<Vec<[u8; 4]>, AffineBitmapError> {
        if self.format == AffineBitmapFormat::Indexed8 && palette.len() < 256 {
            return Err(AffineBitmapError::PaletteTooSmall {
                actual: palette.len(),
            });
        }
        let count = usize::try_from(width)
            .ok()
            .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
            .ok_or(AffineBitmapError::OutputSizeOverflow)?;
        let mut output = Vec::new();
        output
            .try_reserve_exact(count)
            .map_err(|_| AffineBitmapError::AllocationFailed)?;
        for y in 0..height {
            for x in 0..width {
                let rgba = match self.pixel(x, y) {
                    AffineBitmapPixel::Transparent => [0, 0, 0, 0],
                    AffineBitmapPixel::Indexed(index) => {
                        bgr555_to_rgba(palette[usize::from(index)])
                    }
                    AffineBitmapPixel::DirectColor(color) => bgr555_to_rgba(color),
                };
                output.push(rgba);
            }
        }
        Ok(output)
    }
}

impl Display for AffineBitmapError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::BufferTooSmall { expected, actual } => {
                write!(
                    formatter,
                    "buffer bitmap com {actual} bytes; esperado no mínimo {expected}"
                )
            }
            Self::LargeBitmapRequiresMainEngine => {
                formatter.write_str("large bitmap só é suportado pelo engine A")
            }
            Self::LargeBitmapRequiresIndexed8 => {
                formatter.write_str("large bitmap só suporta formato indexado 8bpp")
            }
            Self::PaletteTooSmall { actual } => {
                write!(
                    formatter,
                    "paleta bitmap com {actual} entradas; esperado 256"
                )
            }
            Self::AllocationFailed => {
                formatter.write_str("não foi possível reservar o framebuffer bitmap")
            }
            Self::OutputSizeOverflow => {
                formatter.write_str("dimensões bitmap de saída excedem os limites suportados")
            }
        }
    }
}

impl Error for AffineBitmapError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexed_bitmap_uses_palette_and_reserves_index_zero_for_transparency() {
        let mut pixels = vec![0_u8; 128 * 128];
        pixels[0] = 1;
        pixels[1] = 2;
        let bg = AffineBitmapBg::new(
            AffineBitmapSize::S128x128,
            AffineBitmapFormat::Indexed8,
            AffineBitmapEngine::Main,
            &pixels,
        )
        .unwrap();
        assert_eq!(bg.pixel(0, 0), AffineBitmapPixel::Indexed(1));
        assert_eq!(bg.pixel(1, 0), AffineBitmapPixel::Indexed(2));
        assert_eq!(bg.pixel(2, 0), AffineBitmapPixel::Transparent);

        let mut palette = vec![0_u16; 256];
        palette[1] = 0x001F;
        palette[2] = 0x03E0;
        let rgba = bg.render_rgba(&palette, 3, 1).unwrap();
        assert_eq!(rgba[0], bgr555_to_rgba(0x001F));
        assert_eq!(rgba[1], bgr555_to_rgba(0x03E0));
        assert_eq!(rgba[2], [0, 0, 0, 0]);
    }

    #[test]
    fn direct_color_bitmap_uses_bit_15_as_alpha() {
        let mut pixels = vec![0_u8; 128 * 128 * 2];
        pixels[0..2].copy_from_slice(&0xFC00_u16.to_le_bytes());
        pixels[2..4].copy_from_slice(&0x001F_u16.to_le_bytes());
        let bg = AffineBitmapBg::new(
            AffineBitmapSize::S128x128,
            AffineBitmapFormat::DirectColor16,
            AffineBitmapEngine::Sub,
            &pixels,
        )
        .unwrap();
        assert_eq!(bg.pixel(0, 0), AffineBitmapPixel::DirectColor(0x7C00));
        assert_eq!(bg.pixel(1, 0), AffineBitmapPixel::Transparent);

        let rgba = bg.render_rgba(&[], 2, 1).unwrap();
        assert_eq!(rgba[0], bgr555_to_rgba(0x7C00));
        assert_eq!(rgba[1], [0, 0, 0, 0]);
    }

    #[test]
    fn affine_transform_and_wrap_apply_to_bitmap_coordinates() {
        let mut pixels = vec![0_u8; 128 * 128];
        pixels[0] = 1;
        pixels[127] = 9;
        let transform = AffineBgTransform {
            reference_x: -0x0100,
            ..AffineBgTransform::identity()
        };
        let clipped = AffineBitmapBg::new(
            AffineBitmapSize::S128x128,
            AffineBitmapFormat::Indexed8,
            AffineBitmapEngine::Main,
            &pixels,
        )
        .unwrap()
        .with_transform(transform);
        assert_eq!(clipped.pixel(0, 0), AffineBitmapPixel::Transparent);
        let wrapped = clipped.with_wrap(true);
        assert_eq!(wrapped.pixel(0, 0), AffineBitmapPixel::Indexed(9));
    }

    #[test]
    fn large_bitmap_is_restricted_to_engine_a_and_8bpp() {
        let pixels = vec![0_u8; 1024 * 512];
        assert_eq!(
            AffineBitmapBg::new(
                AffineBitmapSize::Large1024x512,
                AffineBitmapFormat::Indexed8,
                AffineBitmapEngine::Sub,
                &pixels,
            )
            .unwrap_err(),
            AffineBitmapError::LargeBitmapRequiresMainEngine
        );
        assert_eq!(
            AffineBitmapBg::new(
                AffineBitmapSize::Large1024x512,
                AffineBitmapFormat::DirectColor16,
                AffineBitmapEngine::Main,
                &pixels,
            )
            .unwrap_err(),
            AffineBitmapError::LargeBitmapRequiresIndexed8
        );
        assert!(
            AffineBitmapBg::new(
                AffineBitmapSize::Large1024x512,
                AffineBitmapFormat::Indexed8,
                AffineBitmapEngine::Main,
                &pixels,
            )
            .is_ok()
        );
    }

    #[test]
    fn reports_standard_and_large_bitmap_sizes_and_storage_requirements() {
        assert_eq!(AffineBitmapSize::S128x128.dimensions(), (128, 128));
        assert_eq!(AffineBitmapSize::S256x256.dimensions(), (256, 256));
        assert_eq!(AffineBitmapSize::S512x256.dimensions(), (512, 256));
        assert_eq!(AffineBitmapSize::S512x512.dimensions(), (512, 512));
        assert_eq!(AffineBitmapSize::Large512x1024.dimensions(), (512, 1024));
        assert_eq!(AffineBitmapSize::Large1024x512.dimensions(), (1024, 512));
        assert_eq!(
            AffineBitmapSize::S512x256.required_bytes(AffineBitmapFormat::Indexed8),
            512 * 256
        );
        assert_eq!(
            AffineBitmapSize::S512x512.required_bytes(AffineBitmapFormat::DirectColor16),
            512 * 512 * 2
        );
        assert_eq!(
            AffineBitmapSize::Large1024x512.required_bytes(AffineBitmapFormat::Indexed8),
            1024 * 512
        );
    }

    #[test]
    fn validates_minimum_source_buffer_and_palette_sizes() {
        assert_eq!(
            AffineBitmapBg::new(
                AffineBitmapSize::S128x128,
                AffineBitmapFormat::DirectColor16,
                AffineBitmapEngine::Main,
                &[0; 32],
            )
            .unwrap_err(),
            AffineBitmapError::BufferTooSmall {
                expected: 128 * 128 * 2,
                actual: 32,
            }
        );
        let pixels = vec![1_u8; 128 * 128];
        let bg = AffineBitmapBg::new(
            AffineBitmapSize::S128x128,
            AffineBitmapFormat::Indexed8,
            AffineBitmapEngine::Main,
            &pixels,
        )
        .unwrap();
        assert_eq!(
            bg.render_rgba(&[0; 8], 1, 1),
            Err(AffineBitmapError::PaletteTooSmall { actual: 8 })
        );
    }
}
