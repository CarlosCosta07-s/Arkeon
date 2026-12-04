//! Camada de fundo (BG) em modo texto do DS.
//!
//! Contrato de hardware implementado:
//! - tamanhos 256x256, 512x256, 256x512 e 512x512, formados por blocos de
//!   32x32 entradas de 2 bytes (2 KiB), dispostos conforme o tamanho;
//! - entrada do mapa: bits 0-9 tile, bit 10 espelho horizontal, bit 11 espelho
//!   vertical, bits 12-15 banco de paleta (somente 4 bpp);
//! - tiles 8x8 de 4 bpp (32 bytes, nibble baixo = pixel da esquerda) ou 8 bpp
//!   (64 bytes); índice 0 é transparente;
//! - rolagem de 9 bits com repetição (wrap) dentro do tamanho da camada.
//!
//! Não implementado: paletas estendidas de 8 bpp, mosaico, janelas e efeitos de
//! cor. Entradas que apontam para tiles fora do buffer geram erro em vez de
//! fingir sucesso.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::palette::bgr555_to_rgba;

/// Bytes de um bloco de mapa (32x32 entradas de 2 bytes).
pub const SCREEN_BLOCK_BYTES: usize = 32 * 32 * 2;

/// Resolve o slot de paleta estendida do engine para um BG texto.
///
/// O engine possui quatro slots: BG0/BG1 selecionam os slots 0/1 por padrão;
/// com BGxCNT bit 13 ativo, eles passam a usar 2/3. BG2/BG3 continuam usando
/// seus próprios slots 2/3. DISPCNT bit 30 ainda precisa habilitar globalmente
/// a paleta estendida; esta função resolve somente a escolha do slot.
///
/// Retorna None para um índice BG fora de 0..=3.
#[must_use]
pub const fn text_extended_palette_slot(bg_index: u8, alternate_bg0_bg1: bool) -> Option<u8> {
    if bg_index >= 4 {
        None
    } else if bg_index < 2 && alternate_bg0_bg1 {
        Some(bg_index + 2)
    } else {
        Some(bg_index)
    }
}


/// Profundidade de cor dos tiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorDepth {
    /// 16 cores por banco de paleta.
    Bpp4,
    /// 256 cores.
    Bpp8,
}

impl ColorDepth {
    const fn tile_bytes(self) -> usize {
        match self {
            Self::Bpp4 => 32,
            Self::Bpp8 => 64,
        }
    }
}

/// Tamanho da camada em pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BgSize {
    /// 256x256.
    S256x256,
    /// 512x256.
    S512x256,
    /// 256x512.
    S256x512,
    /// 512x512.
    S512x512,
}

impl BgSize {
    const fn dimensions(self) -> (u32, u32) {
        match self {
            Self::S256x256 => (256, 256),
            Self::S512x256 => (512, 256),
            Self::S256x512 => (256, 512),
            Self::S512x512 => (512, 512),
        }
    }

    const fn block_count(self) -> usize {
        match self {
            Self::S256x256 => 1,
            Self::S512x256 | Self::S256x512 => 2,
            Self::S512x512 => 4,
        }
    }
}

/// Pixel indexado: banco de paleta e índice de cor (0 = transparente).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IndexedPixel {
    /// Banco de paleta (sempre 0 em 8 bpp).
    pub bank: u8,
    /// Índice de cor; 0 significa transparente.
    pub index: u8,
}

impl IndexedPixel {
    /// Se o pixel não é transparente.
    #[must_use]
    pub const fn is_opaque(self) -> bool {
        self.index != 0
    }
}

/// Erros de configuração ou renderização.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BgError {
    /// O mapa não tem exatamente o tamanho dos blocos do formato.
    MapSizeMismatch {
        /// Bytes esperados.
        expected: usize,
        /// Bytes recebidos.
        actual: usize,
    },
    /// A entrada do mapa referencia um tile fora do buffer de tiles.
    TileOutOfRange {
        /// Número do tile pedido.
        tile: u16,
    },
    /// O buffer de saída não comporta largura x altura.
    OutputTooSmall,
    /// A paleta tem menos entradas que o necessário.
    PaletteTooSmall,
    /// Paleta estendida BG só pode ser aplicada ao formato tiled 8bpp.
    ExtendedPaletteRequires8Bpp,
    /// Um slot BG estendido precisa de 16 linhas de 256 cores BGR555.
    ExtendedPaletteTooSmall {
        /// Quantidade de entradas fornecida.
        actual: usize,
    },
    /// Dimensões do framebuffer excedem a faixa de índices do host.
    OutputSizeOverflow,
    /// Não foi possível reservar memória para o framebuffer.
    AllocationFailed,
}

impl Display for BgError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::MapSizeMismatch { expected, actual } => {
                write!(formatter, "mapa com {actual} bytes; esperado {expected}")
            }
            Self::TileOutOfRange { tile } => write!(formatter, "tile {tile} fora do buffer"),
            Self::OutputTooSmall => write!(formatter, "buffer de saída pequeno demais"),
            Self::PaletteTooSmall => write!(formatter, "paleta pequena demais"),
            Self::ExtendedPaletteRequires8Bpp => {
                write!(formatter, "paleta estendida BG requer tiles 8bpp")
            }
            Self::ExtendedPaletteTooSmall { actual } => write!(
                formatter,
                "paleta BG estendida com {actual} entradas; esperado 4096"
            ),
            Self::OutputSizeOverflow => write!(formatter, "dimensões BG excedem o limite do host"),
            Self::AllocationFailed => {
                write!(formatter, "não foi possível reservar o framebuffer BG")
            }
        }
    }
}

impl Error for BgError {}

/// Camada BG em modo texto sobre buffers já fornecidos.
#[derive(Debug, Clone, Copy)]
pub struct TextBg<'a> {
    size: BgSize,
    depth: ColorDepth,
    map: &'a [u8],
    tiles: &'a [u8],
    scroll_x: u16,
    scroll_y: u16,
}

impl<'a> TextBg<'a> {
    /// Cria a camada validando o tamanho do mapa.
    pub fn new(
        size: BgSize,
        depth: ColorDepth,
        map: &'a [u8],
        tiles: &'a [u8],
    ) -> Result<Self, BgError> {
        let expected = size.block_count() * SCREEN_BLOCK_BYTES;
        if map.len() != expected {
            return Err(BgError::MapSizeMismatch {
                expected,
                actual: map.len(),
            });
        }
        Ok(Self {
            size,
            depth,
            map,
            tiles,
            scroll_x: 0,
            scroll_y: 0,
        })
    }

    /// Define a rolagem (9 bits; valores maiores são reduzidos).
    #[must_use]
    pub const fn with_scroll(mut self, x: u16, y: u16) -> Self {
        self.scroll_x = x & 0x1FF;
        self.scroll_y = y & 0x1FF;
        self
    }

    fn entry(&self, tile_x: u32, tile_y: u32) -> u16 {
        // Blocos de 32x32 entradas; a ordem depende do tamanho da camada.
        let block_x = tile_x / 32;
        let block_y = tile_y / 32;
        let block = match self.size {
            BgSize::S256x256 => 0,
            BgSize::S512x256 => block_x,
            BgSize::S256x512 => block_y,
            BgSize::S512x512 => block_y * 2 + block_x,
        } as usize;
        let within = ((tile_y % 32) * 32 + (tile_x % 32)) as usize;
        let offset = block * SCREEN_BLOCK_BYTES + within * 2;
        u16::from_le_bytes([self.map[offset], self.map[offset + 1]])
    }

    fn pixel_and_entry(&self, x: u32, y: u32) -> Result<(IndexedPixel, u16), BgError> {
        let (width, height) = self.size.dimensions();
        let wx = (x + u32::from(self.scroll_x)) % width;
        let wy = (y + u32::from(self.scroll_y)) % height;
        let entry = self.entry(wx / 8, wy / 8);
        let tile = entry & 0x3FF;
        let mut px = wx % 8;
        let mut py = wy % 8;
        if entry & 0x0400 != 0 {
            px = 7 - px;
        }
        if entry & 0x0800 != 0 {
            py = 7 - py;
        }
        let base = usize::from(tile) * self.depth.tile_bytes();
        let index = match self.depth {
            ColorDepth::Bpp4 => {
                let byte = *self
                    .tiles
                    .get(base + (py * 4 + px / 2) as usize)
                    .ok_or(BgError::TileOutOfRange { tile })?;
                if px.is_multiple_of(2) {
                    byte & 0x0F
                } else {
                    byte >> 4
                }
            }
            ColorDepth::Bpp8 => *self
                .tiles
                .get(base + (py * 8 + px) as usize)
                .ok_or(BgError::TileOutOfRange { tile })?,
        };
        let bank = match self.depth {
            ColorDepth::Bpp4 => (entry >> 12) as u8,
            ColorDepth::Bpp8 => 0,
        };
        Ok((IndexedPixel { bank, index }, entry))
    }

    /// Pixel da camada na posição de tela `(x, y)`, já com a rolagem aplicada.
    pub fn pixel(&self, x: u32, y: u32) -> Result<IndexedPixel, BgError> {
        self.pixel_and_entry(x, y).map(|(pixel, _entry)| pixel)
    }

    /// Renderiza `width` x `height` pixels indexados a partir da origem da tela.
    pub fn render(&self, width: u32, height: u32) -> Result<Vec<IndexedPixel>, BgError> {
        let count = (width as usize)
            .checked_mul(height as usize)
            .ok_or(BgError::OutputTooSmall)?;
        let mut out = Vec::with_capacity(count);
        for y in 0..height {
            for x in 0..width {
                out.push(self.pixel(x, y)?);
            }
        }
        Ok(out)
    }

    /// Renderiza em RGBA8 com a paleta BGR555 fornecida (transparente com alfa 0).
    ///
    /// Em 4 bpp a cor é `palette[banco * 16 + índice]`; em 8 bpp, `palette[índice]`.
    pub fn render_rgba(
        &self,
        palette: &[u16],
        width: u32,
        height: u32,
    ) -> Result<Vec<[u8; 4]>, BgError> {
        // 4 bpp usa 16 bancos de 16 cores; 8 bpp usa 256 cores: ambos 256 entradas.
        if palette.len() < 256 {
            return Err(BgError::PaletteTooSmall);
        }
        Ok(self
            .render(width, height)?
            .into_iter()
            .map(|pixel| {
                if !pixel.is_opaque() {
                    return [0, 0, 0, 0];
                }
                let slot = match self.depth {
                    ColorDepth::Bpp4 => usize::from(pixel.bank) * 16 + usize::from(pixel.index),
                    ColorDepth::Bpp8 => usize::from(pixel.index),
                };
                bgr555_to_rgba(palette[slot])
            })
            .collect())
    }

    /// Renderiza texto BG 8bpp com um slot de paleta estendida (16 x 256 cores).
    ///
    /// O chamador escolhe o slot BG apropriado conforme BGnCNT e o mapeamento
    /// de paletas do engine. Os bits 12..15 da entrada de mapa escolhem uma
    /// linha de 256 cores; o índice de tile em si continua sendo 8bpp. Índice
    /// zero mantém transparência.
    ///
    /// # Errors
    ///
    /// Retorna erro se a camada não for 8bpp, o slot tiver menos de 4096
    /// cores, algum tile não existir ou a saída não puder ser alocada.
    pub fn render_rgba_with_extended_palette(
        &self,
        extended_palette: &[u16],
        width: u32,
        height: u32,
    ) -> Result<Vec<[u8; 4]>, BgError> {
        if self.depth != ColorDepth::Bpp8 {
            return Err(BgError::ExtendedPaletteRequires8Bpp);
        }
        if extended_palette.len() < 16 * 256 {
            return Err(BgError::ExtendedPaletteTooSmall {
                actual: extended_palette.len(),
            });
        }
        let count = usize::try_from(width)
            .ok()
            .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
            .ok_or(BgError::OutputSizeOverflow)?;
        let mut output = Vec::new();
        output
            .try_reserve_exact(count)
            .map_err(|_| BgError::AllocationFailed)?;
        for y in 0..height {
            for x in 0..width {
                let (pixel, entry) = self.pixel_and_entry(x, y)?;
                if !pixel.is_opaque() {
                    output.push([0, 0, 0, 0]);
                } else {
                    let palette_row = usize::from((entry >> 12) & 0x0F);
                    let palette_index = palette_row * 256 + usize::from(pixel.index);
                    output.push(bgr555_to_rgba(extended_palette[palette_index]));
                }
            }
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map_256(entries: &[(usize, u16)]) -> Vec<u8> {
        let mut map = vec![0u8; SCREEN_BLOCK_BYTES];
        for &(position, value) in entries {
            map[position * 2..position * 2 + 2].copy_from_slice(&value.to_le_bytes());
        }
        map
    }

    /// Tile 4 bpp onde o pixel (x, y) vale `1 + x` (nibble) para a linha 0 e 0 nas demais.
    fn tile_4bpp_row0_gradient() -> Vec<u8> {
        let mut tile = vec![0u8; 32];
        // pixels 0..7 da linha 0 = 1..8 ; byte = baixo(esq) | alto(dir)
        for i in 0..4u8 {
            let left = 1 + 2 * i;
            let right = 2 + 2 * i;
            tile[i as usize] = left | (right << 4);
        }
        tile
    }

    #[test]
    fn rejects_wrong_map_size() {
        let err = TextBg::new(BgSize::S512x256, ColorDepth::Bpp4, &[0; 2048], &[]).unwrap_err();
        assert_eq!(
            err,
            BgError::MapSizeMismatch {
                expected: 4096,
                actual: 2048
            }
        );
    }

    #[test]
    fn nibble_order_low_is_left() {
        let map = map_256(&[(0, 0)]);
        let tiles = tile_4bpp_row0_gradient();
        let bg = TextBg::new(BgSize::S256x256, ColorDepth::Bpp4, &map, &tiles).unwrap();
        for x in 0..8 {
            assert_eq!(bg.pixel(x, 0).unwrap().index, 1 + x as u8);
            assert_eq!(bg.pixel(x, 1).unwrap().index, 0);
        }
    }

    #[test]
    fn horizontal_and_vertical_flip() {
        let tiles = tile_4bpp_row0_gradient();
        let hflip = map_256(&[(0, 0x0400)]);
        let bg = TextBg::new(BgSize::S256x256, ColorDepth::Bpp4, &hflip, &tiles).unwrap();
        assert_eq!(bg.pixel(0, 0).unwrap().index, 8);
        assert_eq!(bg.pixel(7, 0).unwrap().index, 1);

        let vflip = map_256(&[(0, 0x0800)]);
        let bg = TextBg::new(BgSize::S256x256, ColorDepth::Bpp4, &vflip, &tiles).unwrap();
        assert_eq!(bg.pixel(3, 7).unwrap().index, 4);
        assert_eq!(bg.pixel(3, 0).unwrap().index, 0);
    }

    #[test]
    fn palette_bank_from_entry_bits_12_to_15() {
        let tiles = tile_4bpp_row0_gradient();
        let map = map_256(&[(0, 0xA000)]);
        let bg = TextBg::new(BgSize::S256x256, ColorDepth::Bpp4, &map, &tiles).unwrap();
        assert_eq!(bg.pixel(0, 0).unwrap().bank, 10);
    }

    #[test]
    fn eight_bpp_has_no_bank_and_64_byte_tiles() {
        let mut tiles = vec![0u8; 128];
        tiles[64 + 8 + 3] = 200; // tile 1, linha 1, coluna 3
        let map = map_256(&[(0, 1), (1, 0xF001)]);
        let bg = TextBg::new(BgSize::S256x256, ColorDepth::Bpp8, &map, &tiles).unwrap();
        assert_eq!(
            bg.pixel(3, 1).unwrap(),
            IndexedPixel {
                bank: 0,
                index: 200
            }
        );
        assert_eq!(
            bg.pixel(8 + 3, 1).unwrap(),
            IndexedPixel {
                bank: 0,
                index: 200
            }
        );
    }

    #[test]
    fn eight_bpp_text_uses_extended_palette_row_from_map_entry() {
        let map = map_256(&[(0, 1 | (3 << 12))]);
        let mut tiles = vec![0_u8; 128];
        tiles[64] = 7;
        let bg = TextBg::new(BgSize::S256x256, ColorDepth::Bpp8, &map, &tiles).unwrap();

        let mut palette = vec![0_u16; 16 * 256];
        palette[3 * 256 + 7] = 0x03E0;
        palette[7] = 0x001F;
        let output = bg
            .render_rgba_with_extended_palette(&palette, 1, 1)
            .unwrap();
        assert_eq!(output[0], bgr555_to_rgba(0x03E0));
    }

    #[test]
    fn text_bg_extended_palette_slot_matches_bg0_bg1_alternate_selection() {
        assert_eq!(text_extended_palette_slot(0, false), Some(0));
        assert_eq!(text_extended_palette_slot(1, false), Some(1));
        assert_eq!(text_extended_palette_slot(0, true), Some(2));
        assert_eq!(text_extended_palette_slot(1, true), Some(3));
        assert_eq!(text_extended_palette_slot(2, true), Some(2));
        assert_eq!(text_extended_palette_slot(3, true), Some(3));
        assert_eq!(text_extended_palette_slot(4, true), None);
    }

    #[test]
    fn extended_text_palette_requires_8bpp_and_full_slot() {
        let map = map_256(&[(0, 0)]);
        let bg4 = TextBg::new(BgSize::S256x256, ColorDepth::Bpp4, &map, &[0; 32]).unwrap();
        assert_eq!(
            bg4.render_rgba_with_extended_palette(&[0; 4096], 1, 1),
            Err(BgError::ExtendedPaletteRequires8Bpp)
        );

        let bg8 = TextBg::new(BgSize::S256x256, ColorDepth::Bpp8, &map, &[0; 64]).unwrap();
        assert_eq!(
            bg8.render_rgba_with_extended_palette(&[0; 256], 1, 1),
            Err(BgError::ExtendedPaletteTooSmall { actual: 256 })
        );
    }

    #[test]
    fn scroll_wraps_inside_layer() {
        let tiles = tile_4bpp_row0_gradient();
        let map = map_256(&[(0, 0)]);
        let bg = TextBg::new(BgSize::S256x256, ColorDepth::Bpp4, &map, &tiles).unwrap();
        // rolar 256 em X volta ao início
        let scrolled = bg.with_scroll(256, 0);
        assert_eq!(scrolled.pixel(0, 0).unwrap().index, 1);
        // rolar 1 em X: tela x=0 mostra pixel 1 do tile
        let scrolled = bg.with_scroll(1, 0);
        assert_eq!(scrolled.pixel(0, 0).unwrap().index, 2);
        // rolar além do mundo: tela x=255 com scroll 1 envolve para x=0
        assert_eq!(scrolled.pixel(255, 0).unwrap().index, 1);
    }

    #[test]
    fn scroll_masks_to_nine_bits() {
        let map = map_256(&[]);
        let bg = TextBg::new(BgSize::S256x256, ColorDepth::Bpp4, &map, &[0; 32]).unwrap();
        assert_eq!(bg.with_scroll(0x201, 0x3FF).scroll_x, 1);
        assert_eq!(bg.with_scroll(0x201, 0x3FF).scroll_y, 0x1FF);
    }

    #[test]
    fn block_layout_for_512_sizes() {
        let tiles = {
            let mut t = vec![0u8; 32 * 5];
            for tile in 1..5usize {
                t[tile * 32] = tile as u8; // pixel (0,0) do tile = número
            }
            t
        };
        // 512x512: bloco 0 TL tile1, bloco 1 TR tile2, bloco 2 BL tile3, bloco 3 BR tile4
        let mut map = vec![0u8; 4 * SCREEN_BLOCK_BYTES];
        for (block, tile) in [(0usize, 1u16), (1, 2), (2, 3), (3, 4)] {
            map[block * SCREEN_BLOCK_BYTES..block * SCREEN_BLOCK_BYTES + 2]
                .copy_from_slice(&tile.to_le_bytes());
        }
        let bg = TextBg::new(BgSize::S512x512, ColorDepth::Bpp4, &map, &tiles).unwrap();
        assert_eq!(bg.pixel(0, 0).unwrap().index, 1);
        assert_eq!(bg.pixel(256, 0).unwrap().index, 2);
        assert_eq!(bg.pixel(0, 256).unwrap().index, 3);
        assert_eq!(bg.pixel(256, 256).unwrap().index, 4);

        // 512x256: dois blocos lado a lado
        let bg = TextBg::new(
            BgSize::S512x256,
            ColorDepth::Bpp4,
            &map[..2 * SCREEN_BLOCK_BYTES],
            &tiles,
        )
        .unwrap();
        assert_eq!(bg.pixel(256, 0).unwrap().index, 2);

        // 256x512: dois blocos empilhados (o segundo é o bloco 1 do buffer)
        let bg = TextBg::new(
            BgSize::S256x512,
            ColorDepth::Bpp4,
            &map[..2 * SCREEN_BLOCK_BYTES],
            &tiles,
        )
        .unwrap();
        assert_eq!(bg.pixel(0, 256).unwrap().index, 2);
    }

    #[test]
    fn missing_tile_is_an_error_not_blank() {
        let map = map_256(&[(0, 5)]);
        let bg = TextBg::new(BgSize::S256x256, ColorDepth::Bpp4, &map, &[0; 32]).unwrap();
        assert_eq!(bg.pixel(0, 0), Err(BgError::TileOutOfRange { tile: 5 }));
        assert!(bg.render(8, 8).is_err());
    }

    #[test]
    fn render_rgba_uses_bank_and_transparency() {
        let tiles = tile_4bpp_row0_gradient();
        let map = map_256(&[(0, 0x1000)]); // banco 1
        let bg = TextBg::new(BgSize::S256x256, ColorDepth::Bpp4, &map, &tiles).unwrap();
        let mut palette = vec![0u16; 256];
        palette[16 + 1] = 0x001F; // banco 1, índice 1 = vermelho
        let rgba = bg.render_rgba(&palette, 8, 2).unwrap();
        assert_eq!(rgba[0], [255, 0, 0, 255]);
        assert_eq!(rgba[1], bgr555_to_rgba(0));
        assert_eq!(rgba[8], [0, 0, 0, 0]); // linha 1 transparente
        assert_eq!(
            bg.render_rgba(&palette[..16], 8, 2),
            Err(BgError::PaletteTooSmall)
        );
    }

    #[test]
    fn render_size_matches_request() {
        let map = map_256(&[]);
        let bg = TextBg::new(BgSize::S256x256, ColorDepth::Bpp4, &map, &[0; 32]).unwrap();
        assert_eq!(bg.render(256, 192).unwrap().len(), 256 * 192);
    }
}
