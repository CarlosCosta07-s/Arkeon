//! Sprites OBJ do DS lidos da OAM.
//!
//! Contrato de hardware implementado:
//! - OAM de 128 entradas de 8 bytes (atributos 0, 1, 2 e um campo de rotação
//!   compartilhado que este módulo não usa);
//! - formas e tamanhos: quadrado 8/16/32/64, horizontal 16x8/32x8/32x16/64x32,
//!   vertical 8x16/8x32/16x32/32x64; a forma 3 é proibida;
//! - Y de 8 bits com repetição (um sprite em y=250 aparece nas primeiras linhas),
//!   X de 9 bits com sinal;
//! - 4 bpp (banco de paleta) ou 8 bpp, índice 0 transparente, espelhamentos;
//! - mapeamento de tiles 2D (32 tiles por linha) ou 1D (com granularidade);
//! - sprites afins com matriz 8.8 compartilhada pelos quatro campos de parâmetro
//!   da OAM, inverse-map ao redor do centro e canvas double-size;
//! - modo OBJ window: união dos pixels não-transparentes das sprites OAM 2;
//! - prioridade 0-3: menor número vence; em empate vence a menor posição na OAM.
//!
//! Não implementado e rejeitado com erro explícito: modos semitransparente e
//! bitmap OBJ. O mosaico de OBJ usa a grade global da tela.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::bg_text::{ColorDepth, IndexedPixel};

/// Número de sprites na OAM.
pub const OBJ_COUNT: usize = 128;
/// Bytes por entrada da OAM.
pub const OAM_ENTRY_BYTES: usize = 8;
/// Bytes totais da OAM de uma engine.
pub const OAM_BYTES: usize = OBJ_COUNT * OAM_ENTRY_BYTES;

/// Como os números de tile mapeiam para a memória de tiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjMapping {
    /// Tiles consecutivos; o número é multiplicado por `32 << boundary_shift` bytes.
    OneDimensional {
        /// Granularidade: 0 a 3 (32, 64, 128 ou 256 bytes).
        boundary_shift: u8,
    },
    /// Matriz de 32 tiles de 32 bytes por linha.
    TwoDimensional,
}

/// Modo de composição selecionado pelos bits 10..11 de attr0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjMode {
    /// Sprite colorida normal.
    Normal,
    /// Sprite semitransparente (ainda não integrada ao blend OBJ).
    SemiTransparent,
    /// Sprite que contribui para a máscara OBJ window, não para a cor final.
    Window,
    /// Sprite bitmap direct-color (ainda não suportada no OBJ renderer).
    Bitmap,
}

/// Atributos decodificados de um sprite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObjAttributes {
    /// Linha do topo (0-255, com repetição).
    pub y: u8,
    /// Coluna da esquerda (-256..=255).
    pub x: i16,
    /// Largura em pixels.
    pub width: u32,
    /// Altura em pixels.
    pub height: u32,
    /// Profundidade de cor.
    pub depth: ColorDepth,
    /// Modo OAM dos bits 10..11 de attr0.
    pub mode: ObjMode,
    /// Número do tile inicial (unidades de 32 bytes em 2D).
    pub tile: u16,
    /// Prioridade 0-3.
    pub priority: u8,
    /// Banco de paleta (4 bpp).
    pub bank: u8,
    /// Espelho horizontal.
    pub hflip: bool,
    /// Espelho vertical.
    pub vflip: bool,
    /// Se o sprite está desabilitado.
    pub disabled: bool,
    /// Se attr0 habilita o mosaico para este sprite.
    pub mosaic: bool,
    /// Se o sprite usa a matriz afim armazenada na OAM.
    pub affine: bool,
    /// Se a caixa de saída dobra de largura e altura.
    pub double_size: bool,
    /// Índice da matriz afim (0..=31), ignorado para sprites normais.
    pub affine_index: u8,
}

/// Erros de decodificação ou renderização.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjError {
    /// A OAM não tem exatamente 1024 bytes.
    BadOamSize(usize),
    /// A forma 3 é proibida pelo hardware.
    ProhibitedShape(usize),
    /// Índice de matriz afim fora da faixa de 0..=31.
    BadAffineIndex(u8),
    /// Modo de sprite ainda não suportado (semitransparente ou bitmap).
    ModeUnsupported(usize),
    /// O sprite referencia tiles fora do buffer.
    TileOutOfRange(usize),
    /// Granularidade de mapeamento 1D inválida.
    BadBoundary(u8),
    /// Dimensões do framebuffer excederam a faixa de usize.
    OutputSizeOverflow,
    /// Não foi possível reservar a memória do framebuffer.
    AllocationFailed,
}

impl Display for ObjError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadOamSize(n) => write!(formatter, "OAM com {n} bytes; esperado {OAM_BYTES}"),
            Self::ProhibitedShape(i) => write!(formatter, "sprite {i}: forma 3 proibida"),
            Self::BadAffineIndex(i) => {
                write!(formatter, "índice de matriz OBJ afim fora da faixa: {i}")
            }
            Self::ModeUnsupported(i) => write!(formatter, "sprite {i}: modo não suportado"),
            Self::TileOutOfRange(i) => write!(formatter, "sprite {i}: tile fora do buffer"),
            Self::BadBoundary(b) => write!(formatter, "granularidade 1D inválida: {b}"),
            Self::OutputSizeOverflow => {
                formatter.write_str("dimensões OBJ excedem o limite de memória")
            }
            Self::AllocationFailed => {
                formatter.write_str("não foi possível reservar o framebuffer OBJ")
            }
        }
    }
}

impl Error for ObjError {}

/// Decodifica os três atributos de um sprite. `index` só serve para diagnóstico.
pub fn decode(index: usize, attr0: u16, attr1: u16, attr2: u16) -> Result<ObjAttributes, ObjError> {
    let affine = attr0 & 0x0100 != 0;
    let disable_or_double = attr0 & 0x0200 != 0;
    let mode_bits = (attr0 >> 10) & 3;
    let mode = match mode_bits {
        0 => ObjMode::Normal,
        1 => ObjMode::SemiTransparent,
        2 => ObjMode::Window,
        _ => ObjMode::Bitmap,
    };
    let mosaic = attr0 & 0x1000 != 0;
    let shape = (attr0 >> 14) & 3;
    let size = (attr1 >> 14) & 3;

    let disabled = !affine && disable_or_double;
    // Sprites desabilitados não são renderizados; os demais recursos só são
    // validados quando o sprite está ativo. Em OBJ afim, attr1[13:9] seleciona
    // a matriz e attr0 bit 9 significa double-size, não disable.
    if !disabled && matches!(mode, ObjMode::SemiTransparent | ObjMode::Bitmap) {
        return Err(ObjError::ModeUnsupported(index));
    }
    let (width, height) = match (shape, size) {
        (0, s) => {
            let side = 8u32 << s;
            (side, side)
        }
        (1, 0) => (16, 8),
        (1, 1) => (32, 8),
        (1, 2) => (32, 16),
        (1, 3) => (64, 32),
        (2, 0) => (8, 16),
        (2, 1) => (8, 32),
        (2, 2) => (16, 32),
        (2, 3) => (32, 64),
        _ => return Err(ObjError::ProhibitedShape(index)),
    };
    let raw_x = (attr1 & 0x1FF) as i16;
    let x = if raw_x >= 256 { raw_x - 512 } else { raw_x };
    Ok(ObjAttributes {
        y: (attr0 & 0xFF) as u8,
        x,
        width,
        height,
        mode,
        depth: if attr0 & 0x2000 != 0 {
            ColorDepth::Bpp8
        } else {
            ColorDepth::Bpp4
        },
        tile: attr2 & 0x3FF,
        priority: ((attr2 >> 10) & 3) as u8,
        bank: (attr2 >> 12) as u8,
        hflip: !affine && attr1 & 0x1000 != 0,
        vflip: !affine && attr1 & 0x2000 != 0,
        disabled,
        mosaic,
        affine,
        double_size: affine && disable_or_double,
        affine_index: if affine {
            ((attr1 >> 9) & 0x1F) as u8
        } else {
            0
        },
    })
}

/// Matriz affine de um canal OBJ (PA, PB, PC, PD em 8.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObjAffineMatrix {
    /// Incremento X de origem por pixel X de saída.
    pub pa: i16,
    /// Incremento X de origem por pixel Y de saída.
    pub pb: i16,
    /// Incremento Y de origem por pixel X de saída.
    pub pc: i16,
    /// Incremento Y de origem por pixel Y de saída.
    pub pd: i16,
}

impl ObjAffineMatrix {
    /// Matriz identidade para uma imagem sem rotação/escala.
    #[must_use]
    pub const fn identity() -> Self {
        Self {
            pa: 0x0100,
            pb: 0,
            pc: 0,
            pd: 0x0100,
        }
    }
}

/// Aplica o shift 8.8 do hardware, descartando a fração e arredondando
/// coordenadas negativas em direção a menos infinito.
fn affine_floor_8(value: i64) -> i32 {
    if value >= 0 {
        (value >> 8) as i32
    } else {
        -(((-value) + 255) >> 8) as i32
    }
}

/// Pixel de sprite com sua prioridade.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ObjPixel {
    /// Cor indexada (índice 0 = sem sprite neste pixel).
    pub pixel: IndexedPixel,
    /// Prioridade do sprite vencedor.
    pub priority: u8,
}

/// Resultado da etapa OBJ: pixels de cor e máscara OBJ window separados.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjRenderResult {
    /// Buffer de cor OBJ; sprites em modo Window nunca aparecem neste buffer.
    pub pixels: Vec<ObjPixel>,
    /// Máscara por pixel: valor não-zero indica que algum OBJ mode 2 cobre a posição.
    pub obj_window_mask: Vec<u8>,
}

/// Conjunto de sprites sobre uma OAM e uma memória de tiles.
#[derive(Debug, Clone, Copy)]
pub struct ObjLayer<'a> {
    oam: &'a [u8],
    tiles: &'a [u8],
    mapping: ObjMapping,
}

impl<'a> ObjLayer<'a> {
    /// Cria a camada validando o tamanho da OAM e a granularidade.
    pub fn new(oam: &'a [u8], tiles: &'a [u8], mapping: ObjMapping) -> Result<Self, ObjError> {
        if oam.len() != OAM_BYTES {
            return Err(ObjError::BadOamSize(oam.len()));
        }
        if let ObjMapping::OneDimensional { boundary_shift } = mapping
            && boundary_shift > 3
        {
            return Err(ObjError::BadBoundary(boundary_shift));
        }
        Ok(Self {
            oam,
            tiles,
            mapping,
        })
    }

    fn attributes(&self, index: usize) -> Result<ObjAttributes, ObjError> {
        let base = index * OAM_ENTRY_BYTES;
        let word = |offset: usize| {
            u16::from_le_bytes([self.oam[base + offset], self.oam[base + offset + 1]])
        };
        decode(index, word(0), word(2), word(4))
    }

    /// Lê a matriz de 8.8 escolhida pelo índice de cinco bits.
    ///
    /// A matriz N usa os campos attr3 das entradas OAM `4*N + 0..=3`: PA,
    /// PB, PC e PD. Essas palavras são compartilhadas por grupos de quatro
    /// sprites e coexistem com entradas OAM normais/desabilitadas.
    pub fn affine_matrix(&self, index: u8) -> Result<ObjAffineMatrix, ObjError> {
        if index >= 32 {
            return Err(ObjError::BadAffineIndex(index));
        }
        let first_oam = usize::from(index) * 4;
        let parameter = |slot: usize| {
            let offset = slot * OAM_ENTRY_BYTES + 6;
            i16::from_le_bytes([self.oam[offset], self.oam[offset + 1]])
        };
        Ok(ObjAffineMatrix {
            pa: parameter(first_oam),
            pb: parameter(first_oam + 1),
            pc: parameter(first_oam + 2),
            pd: parameter(first_oam + 3),
        })
    }

    fn sprite_pixel(
        &self,
        index: usize,
        sprite: &ObjAttributes,
        sx: u32,
        sy: u32,
    ) -> Result<u8, ObjError> {
        let sx = if sprite.hflip {
            sprite.width - 1 - sx
        } else {
            sx
        };
        let sy = if sprite.vflip {
            sprite.height - 1 - sy
        } else {
            sy
        };
        let (col, row) = ((sx / 8) as usize, (sy / 8) as usize);
        let (px, py) = ((sx % 8) as usize, (sy % 8) as usize);
        let tile_bytes = match sprite.depth {
            ColorDepth::Bpp4 => 32,
            ColorDepth::Bpp8 => 64,
        };
        let tile_offset = match self.mapping {
            ObjMapping::TwoDimensional => {
                (usize::from(sprite.tile) + row * 32) * 32 + col * tile_bytes
            }
            ObjMapping::OneDimensional { boundary_shift } => {
                let tiles_wide = (sprite.width / 8) as usize;
                usize::from(sprite.tile) * (32usize << boundary_shift)
                    + (row * tiles_wide + col) * tile_bytes
            }
        };
        let get = |offset: usize| {
            self.tiles
                .get(tile_offset + offset)
                .copied()
                .ok_or(ObjError::TileOutOfRange(index))
        };
        Ok(match sprite.depth {
            ColorDepth::Bpp4 => {
                let byte = get(py * 4 + px / 2)?;
                if px.is_multiple_of(2) {
                    byte & 0x0F
                } else {
                    byte >> 4
                }
            }
            ColorDepth::Bpp8 => get(py * 8 + px)?,
        })
    }

    /// Renderiza `width` x `height` pixels sem ampliar blocos de mosaico (tamanho 1x1).
    ///
    /// Para OBJ com attr0 bit 12 ativo, use `render_with_mosaic` com o tamanho
    /// configurado no byte alto de MOSAIC.
    pub fn render(&self, width: u32, height: u32) -> Result<Vec<ObjPixel>, ObjError> {
        self.render_with_mosaic(width, height, crate::mosaic::MosaicSize::one())
    }

    /// Renderiza OBJ aplicando a grade de mosaico global a sprites com attr0 bit 12.
    ///
    /// A fase é calculada pelas coordenadas finais da tela, não pela origem de
    /// cada sprite. Se a origem da célula estiver antes da caixa do OBJ, a
    /// amostra é limitada à primeira coluna/linha da própria caixa.
    pub fn render_with_mosaic(
        &self,
        width: u32,
        height: u32,
        mosaic: crate::mosaic::MosaicSize,
    ) -> Result<Vec<ObjPixel>, ObjError> {
        self.render_frame_with_mosaic(width, height, mosaic)
            .map(|frame| frame.pixels)
    }

    /// Renderiza a pilha OBJ e a união de máscaras das sprites em modo OAM 2.
    ///
    /// OBJ window não usa a cor nem a prioridade para mesclar com outras
    /// sprites: todo pixel não-transparente de uma sprite Window liga o byte
    /// correspondente da máscara. A máscara pronta pode ser passada a
    /// `WindowSystem::new` como `ObjWindowMask`.
    pub fn render_frame_with_mosaic(
        &self,
        width: u32,
        height: u32,
        mosaic: crate::mosaic::MosaicSize,
    ) -> Result<ObjRenderResult, ObjError> {
        let pixel_count = usize::try_from(width)
            .ok()
            .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
            .ok_or(ObjError::OutputSizeOverflow)?;
        let mut out = Vec::new();
        let mut obj_window_mask = Vec::new();
        out.try_reserve_exact(pixel_count)
            .map_err(|_| ObjError::AllocationFailed)?;
        obj_window_mask
            .try_reserve_exact(pixel_count)
            .map_err(|_| ObjError::AllocationFailed)?;
        out.resize(pixel_count, ObjPixel::default());
        obj_window_mask.resize(pixel_count, 0_u8);

        for index in 0..OBJ_COUNT {
            let sprite = self.attributes(index)?;
            if sprite.disabled {
                continue;
            }
            let matrix = if sprite.affine {
                Some(self.affine_matrix(sprite.affine_index)?)
            } else {
                None
            };
            let canvas_width = if sprite.double_size {
                sprite.width * 2
            } else {
                sprite.width
            };
            let canvas_height = if sprite.double_size {
                sprite.height * 2
            } else {
                sprite.height
            };
            let origin_x = if sprite.double_size {
                (sprite.width / 2) as i32
            } else {
                0
            };
            let origin_y = if sprite.double_size {
                (sprite.height / 2) as u8
            } else {
                0
            };
            let canvas_left = i32::from(sprite.x) - origin_x;
            let canvas_top = sprite.y.wrapping_sub(origin_y);

            for line in 0..height {
                let canvas_y = (line.wrapping_sub(u32::from(canvas_top))) & 0xFF;
                if canvas_y >= canvas_height {
                    continue;
                }
                for canvas_x in 0..canvas_width {
                    let screen_x = canvas_left + canvas_x as i32;
                    if screen_x < 0 || screen_x >= width as i32 {
                        continue;
                    }

                    let sample_canvas_x = if sprite.mosaic {
                        let phase = screen_x as u32 % u32::from(mosaic.horizontal());
                        canvas_x.saturating_sub(phase)
                    } else {
                        canvas_x
                    };
                    let sample_canvas_y = if sprite.mosaic {
                        let phase = line % u32::from(mosaic.vertical());
                        canvas_y.saturating_sub(phase)
                    } else {
                        canvas_y
                    };

                    let (source_x, source_y) = if let Some(matrix) = matrix {
                        let dx = sample_canvas_x as i32 - (canvas_width / 2) as i32;
                        let dy = sample_canvas_y as i32 - (canvas_height / 2) as i32;
                        let tx = affine_floor_8(
                            i64::from(matrix.pa) * i64::from(dx)
                                + i64::from(matrix.pb) * i64::from(dy),
                        ) + (sprite.width / 2) as i32;
                        let ty = affine_floor_8(
                            i64::from(matrix.pc) * i64::from(dx)
                                + i64::from(matrix.pd) * i64::from(dy),
                        ) + (sprite.height / 2) as i32;
                        if tx < 0
                            || ty < 0
                            || tx >= sprite.width as i32
                            || ty >= sprite.height as i32
                        {
                            continue;
                        }
                        (tx as u32, ty as u32)
                    } else {
                        (sample_canvas_x, sample_canvas_y)
                    };

                    let color = self.sprite_pixel(index, &sprite, source_x, source_y)?;
                    if color == 0 {
                        continue;
                    }
                    let position = (line * width) as usize + screen_x as usize;
                    if sprite.mode == ObjMode::Window {
                        obj_window_mask[position] = 1;
                        continue;
                    }
                    let slot = &mut out[position];
                    // Menor número de prioridade vence; empate mantém o menor índice na OAM.
                    if !slot.pixel.is_opaque() || sprite.priority < slot.priority {
                        *slot = ObjPixel {
                            pixel: IndexedPixel {
                                bank: match sprite.depth {
                                    ColorDepth::Bpp4 => sprite.bank,
                                    ColorDepth::Bpp8 => 0,
                                },
                                index: color,
                            },
                            priority: sprite.priority,
                        };
                    }
                }
            }
        }
        Ok(ObjRenderResult {
            pixels: out,
            obj_window_mask,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn oam_with(entries: &[(usize, u16, u16, u16)]) -> Vec<u8> {
        // Sprites não listados ficam desabilitados.
        let mut oam = vec![0u8; OAM_BYTES];
        for index in 0..OBJ_COUNT {
            oam[index * 8..index * 8 + 2].copy_from_slice(&0x0200u16.to_le_bytes());
        }
        for &(index, a0, a1, a2) in entries {
            oam[index * 8..index * 8 + 2].copy_from_slice(&a0.to_le_bytes());
            oam[index * 8 + 2..index * 8 + 4].copy_from_slice(&a1.to_le_bytes());
            oam[index * 8 + 4..index * 8 + 6].copy_from_slice(&a2.to_le_bytes());
        }
        oam
    }

    /// Tile 4 bpp totalmente preenchido com o índice `color`.
    fn solid_tile(color: u8) -> Vec<u8> {
        vec![color | (color << 4); 32]
    }

    #[test]
    fn decode_all_shapes_and_sizes() {
        let expected = [
            [(8, 8), (16, 16), (32, 32), (64, 64)],
            [(16, 8), (32, 8), (32, 16), (64, 32)],
            [(8, 16), (8, 32), (16, 32), (32, 64)],
        ];
        for (shape, row) in expected.iter().enumerate() {
            for (size, &(w, h)) in row.iter().enumerate() {
                let a = decode(0, (shape as u16) << 14, (size as u16) << 14, 0).unwrap();
                assert_eq!((a.width, a.height), (w, h), "shape {shape} size {size}");
            }
        }
        assert_eq!(decode(7, 3 << 14, 0, 0), Err(ObjError::ProhibitedShape(7)));
    }

    #[test]
    fn decode_fields() {
        let a = decode(
            0,
            0x2000 | 0x80,
            0x3000 | 0x1FF,
            (2 << 10) | (5 << 12) | 0x155,
        )
        .unwrap();
        assert_eq!(a.y, 0x80);
        assert_eq!(a.x, -1);
        assert_eq!(a.depth, ColorDepth::Bpp8);
        assert!(a.hflip && a.vflip);
        assert_eq!((a.priority, a.bank, a.tile), (2, 5, 0x155));
        assert_eq!(decode(0, 0, 255, 0).unwrap().x, 255);
        assert_eq!(decode(0, 0, 256, 0).unwrap().x, -256);
    }

    #[test]
    fn unsupported_features_fail_loudly_but_disabled_is_skipped() {
        let affine = decode(1, 0x0100, (7 << 9) | 0x100, 0).unwrap();
        assert!(affine.affine);
        assert!(!affine.double_size);
        assert_eq!(affine.affine_index, 7);
        let doubled = decode(1, 0x0300, 0, 0).unwrap();
        assert!(doubled.affine && doubled.double_size);
        assert_eq!(decode(2, 0x0400, 0, 0), Err(ObjError::ModeUnsupported(2)));
        assert_eq!(decode(2, 0x0800, 0, 0).unwrap().mode, ObjMode::Window);
        assert_eq!(decode(2, 0x0C00, 0, 0), Err(ObjError::ModeUnsupported(2)));
        assert!(decode(3, 0x1000, 0, 0).unwrap().mosaic);
        assert!(decode(4, 0x0200 | 0x0400 | 0x1000, 0, 0).unwrap().disabled);
    }

    #[test]
    fn obj_window_mode_builds_a_mask_without_painting_color_pixels() {
        // A window OBJ at x=1: first source pixel is transparent, second is 1.
        let oam = oam_with(&[(0, 0x0800, 1, 0)]);
        let mut tiles = vec![0_u8; 32];
        tiles[0] = 0x10;
        let layer = ObjLayer::new(&oam, &tiles, ObjMapping::TwoDimensional).unwrap();
        let frame = layer
            .render_frame_with_mosaic(8, 8, crate::mosaic::MosaicSize::one())
            .unwrap();

        assert_eq!(frame.obj_window_mask[1], 0);
        assert_eq!(frame.obj_window_mask[2], 1);
        assert_eq!(frame.obj_window_mask[3], 0);
        assert!(!frame.pixels[2].pixel.is_opaque());
    }

    #[test]
    fn obj_mosaic_uses_screen_grid_phase_and_clamps_to_the_sprite_origin() {
        use crate::mosaic::MosaicSize;

        // An 8x8 4bpp sprite at x=1. Tile row 0 contains 1..8.
        let oam = oam_with(&[(0, 0x1000, 1, 0)]);
        let mut tiles = vec![0_u8; 32];
        for x in 0..8 {
            let value = u8::try_from(x + 1).unwrap();
            let byte = x / 2;
            if x % 2 == 0 {
                tiles[byte] = value;
            } else {
                tiles[byte] |= value << 4;
            }
        }
        let layer = ObjLayer::new(&oam, &tiles, ObjMapping::TwoDimensional).unwrap();
        let out = layer
            .render_with_mosaic(16, 8, MosaicSize::new(2, 4).unwrap())
            .unwrap();

        // The global grid starts at screen x=0, before the sprite at x=1.
        // It clamps the sample to sprite column 0, then repeats screen
        // columns 2/3 from sprite column 1, 4/5 from column 3, etc.
        assert_eq!(out[1].pixel.index, 1);
        assert_eq!(out[2].pixel.index, 2);
        assert_eq!(out[3].pixel.index, 2);
        assert_eq!(out[4].pixel.index, 4);
        assert_eq!(out[5].pixel.index, 4);
        // Global vertical period is four: rows 0..3 share source row 0.
        assert_eq!(out[2 * 16 + 2].pixel.index, 2);
        assert_eq!(out[3 * 16 + 2].pixel.index, 2);
        assert_eq!(out[4 * 16 + 2].pixel.index, 0);
        assert!(!out[4 * 16 + 2].pixel.is_opaque());
    }

    #[test]
    fn reads_shared_affine_matrix_words_from_four_oam_parameter_slots() {
        let mut oam = oam_with(&[(0, 0x0100, 3 << 9, 0)]);
        for (slot, value) in [0_i16, 256, -256, 0].into_iter().enumerate() {
            let offset = slot * OAM_ENTRY_BYTES + 6;
            oam[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
        }
        let layer = ObjLayer::new(&oam, &[], ObjMapping::TwoDimensional).unwrap();
        assert_eq!(
            layer.affine_matrix(0).unwrap(),
            ObjAffineMatrix {
                pa: 0,
                pb: 256,
                pc: -256,
                pd: 0,
            }
        );
        assert_eq!(layer.affine_matrix(32), Err(ObjError::BadAffineIndex(32)));
    }

    #[test]
    fn affine_sprite_uses_inverse_mapping_and_double_size_canvas() {
        let mut oam = oam_with(&[(0, 0x230A, 20, 0)]);
        for (slot, value) in [0_i16, 256, -256, 0].into_iter().enumerate() {
            let offset = slot * OAM_ENTRY_BYTES + 6;
            oam[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
        }
        let mut tiles = vec![0_u8; 64];
        for (index, value) in tiles.iter_mut().enumerate() {
            *value = (index + 1) as u8;
        }
        let layer = ObjLayer::new(&oam, &tiles, ObjMapping::TwoDimensional).unwrap();
        let out = layer.render(64, 32).unwrap();

        // The 8x8 source is centred at (24,14), although the double-size
        // destination begins at (16,6) and occupies 16x16 pixels.
        assert_eq!(out[(14 * 64 + 24) as usize].pixel.index, 37);
        // Quarter-turn inverse-map: moving down samples +X; moving right samples -Y.
        assert_eq!(out[(15 * 64 + 24) as usize].pixel.index, 38);
        assert_eq!(out[(14 * 64 + 25) as usize].pixel.index, 29);
        assert!(!out[(6 * 64 + 16) as usize].pixel.is_opaque());
        assert!(!out[(22 * 64 + 32) as usize].pixel.is_opaque());
    }

    #[test]
    fn renders_solid_sprite_at_position() {
        let oam = oam_with(&[(0, 10, 20, 0)]); // 8x8, y=10, x=20, tile 0
        let tiles = solid_tile(3);
        let layer = ObjLayer::new(&oam, &tiles, ObjMapping::TwoDimensional).unwrap();
        let out = layer.render(64, 32).unwrap();
        assert_eq!(out[(10 * 64 + 20) as usize].pixel.index, 3);
        assert_eq!(out[(17 * 64 + 27) as usize].pixel.index, 3);
        assert!(!out[(18 * 64 + 20) as usize].pixel.is_opaque());
        assert!(!out[(10 * 64 + 28) as usize].pixel.is_opaque());
    }

    #[test]
    fn y_wraps_and_x_is_signed() {
        // 16x16 em y=250: ocupa linhas 250..255 e 0..9; x=-4 corta a esquerda.
        let oam = oam_with(&[(0, 250, (1 << 14) | 0x1FC, 0)]);
        let mut tiles = vec![0u8; 32 * 128];
        for tile in [0usize, 1, 32, 33] {
            tiles[tile * 32..tile * 32 + 32].copy_from_slice(&solid_tile(1));
        }
        let layer = ObjLayer::new(&oam, &tiles, ObjMapping::TwoDimensional).unwrap();
        let out = layer.render(32, 16).unwrap();
        assert!(out[0].pixel.is_opaque()); // linha 0, x=0 (coluna 4 do sprite)
        assert!(out[(9 * 32 + 11) as usize].pixel.is_opaque());
        assert!(!out[(10 * 32) as usize].pixel.is_opaque());
        assert!(!out[12].pixel.is_opaque()); // x=12 fora (sprite cobre -4..11)
    }

    #[test]
    fn flips_mirror_the_sprite() {
        let mut tile = vec![0u8; 32];
        tile[0] = 0x01; // pixel (0,0) = 1
        let oam = oam_with(&[(0, 0, 0x1000 | 0x2000, 0)]);
        let layer = ObjLayer::new(&oam, &tile, ObjMapping::TwoDimensional).unwrap();
        let out = layer.render(8, 8).unwrap();
        assert_eq!(out[7 * 8 + 7].pixel.index, 1);
        assert!(!out[0].pixel.is_opaque());
    }

    #[test]
    fn priority_lower_wins_and_ties_keep_oam_order() {
        let mut tiles = solid_tile(1);
        tiles.extend(solid_tile(2));
        tiles.extend(solid_tile(3));
        let oam = oam_with(&[
            (0, 0, 0, 2 << 10),       // prio 2, cor 1
            (1, 0, 0, (1 << 10) | 1), // prio 1, cor 2 -> vence o 0
            (2, 0, 0, (1 << 10) | 2), // prio 1, cor 3 -> empata com o 1; perde
        ]);
        let layer = ObjLayer::new(
            &oam,
            &tiles,
            ObjMapping::OneDimensional { boundary_shift: 0 },
        )
        .unwrap();
        let out = layer.render(8, 8).unwrap();
        assert_eq!(out[0].pixel.index, 2);
        assert_eq!(out[0].priority, 1);
    }

    #[test]
    fn mapping_2d_uses_32_tile_rows_and_1d_is_consecutive() {
        // Sprite 8x16: dois tiles verticais. Em 2D o segundo está 32 tiles depois.
        let mut tiles = vec![0u8; 32 * 40];
        tiles[0..32].copy_from_slice(&solid_tile(1));
        tiles[32 * 32..32 * 33].copy_from_slice(&solid_tile(2));
        let oam = oam_with(&[(0, 2 << 14, 0, 0)]);
        let layer = ObjLayer::new(&oam, &tiles, ObjMapping::TwoDimensional).unwrap();
        let out = layer.render(8, 16).unwrap();
        assert_eq!(out[0].pixel.index, 1);
        assert_eq!(out[8 * 8].pixel.index, 2);

        // Em 1D o segundo tile é o seguinte, e a granularidade escala o número.
        let mut tiles = vec![0u8; 64 * 4];
        tiles[64..64 + 32].copy_from_slice(&solid_tile(5)); // tile 1 com granularidade 64
        tiles[64 + 32..64 + 64].copy_from_slice(&solid_tile(6));
        let oam = oam_with(&[(0, 2 << 14, 0, 1)]);
        let layer = ObjLayer::new(
            &oam,
            &tiles,
            ObjMapping::OneDimensional { boundary_shift: 1 },
        )
        .unwrap();
        let out = layer.render(8, 16).unwrap();
        assert_eq!(out[0].pixel.index, 5);
        assert_eq!(out[8 * 8].pixel.index, 6);
    }

    #[test]
    fn eight_bpp_sprite_ignores_bank() {
        let mut tiles = vec![0u8; 64];
        tiles[0] = 77;
        let oam = oam_with(&[(0, 0x2000, 0, 0xF000)]);
        let layer = ObjLayer::new(
            &oam,
            &tiles,
            ObjMapping::OneDimensional { boundary_shift: 0 },
        )
        .unwrap();
        let out = layer.render(8, 8).unwrap();
        assert_eq!(out[0].pixel, IndexedPixel { bank: 0, index: 77 });
    }

    #[test]
    fn missing_tiles_and_bad_inputs_are_errors() {
        let oam = oam_with(&[(0, 0, 0, 5)]);
        let layer = ObjLayer::new(
            &oam,
            &[0; 32],
            ObjMapping::OneDimensional { boundary_shift: 0 },
        )
        .unwrap();
        assert_eq!(layer.render(8, 8), Err(ObjError::TileOutOfRange(0)));
        assert_eq!(
            ObjLayer::new(&oam[..8], &[], ObjMapping::TwoDimensional).unwrap_err(),
            ObjError::BadOamSize(8)
        );
        assert_eq!(
            ObjLayer::new(&oam, &[], ObjMapping::OneDimensional { boundary_shift: 4 }).unwrap_err(),
            ObjError::BadBoundary(4)
        );
    }
}
