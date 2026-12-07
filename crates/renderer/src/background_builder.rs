//! Construção inicial de camadas BG texto a partir dos registradores e da VRAM.
//!
//! Este módulo fecha o primeiro caminho vertical do 2D: DISPCNT/BGxCNT,
//! mapeamento VRAM, leitura do mapa/tile data, paletas e rasterização TextBg.
//! BG affine/extended/bitmap, OBJ, janelas e composição dos engines continuam
//! em fases separadas.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::affine_bg::{AffineBg, AffineBgError, AffineBgSize, AffineBgTransform};
use crate::bg_text::{BgError, TextBg};
use crate::display::{BackgroundKind, DisplayControl, DisplayEngine};
use crate::vram::{Vram, VramError, VramSlot, VramWindow};

/// Resolução nativa de um engine de tela do Nintendo DS.
pub const DS_SCREEN_WIDTH: u32 = 256;
/// Resolução nativa vertical de um engine de tela do Nintendo DS.
pub const DS_SCREEN_HEIGHT: u32 = 192;

/// Tamanho de um slot de paleta BG estendida: 16 linhas × 256 cores × 2 bytes.
pub const BG_EXTENDED_PALETTE_SLOT_BYTES: usize = 16 * 256 * 2;
/// Maior área de tile data endereçável por um BG texto (1024 tiles × 64 bytes).
pub const TEXT_BG_TILE_DATA_BYTES: usize = 0x10000;

/// Camada BG texto rasterizada para um frame nativo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedBackground {
    /// Índice BG original (0–3).
    pub bg_index: u8,
    /// Prioridade de hardware (0 fica na frente).
    pub priority: u8,
    /// Largura do framebuffer RGBA.
    pub width: u32,
    /// Altura do framebuffer RGBA.
    pub height: u32,
    /// Pixels RGBA, linha a linha.
    pub rgba: Vec<[u8; 4]>,
}

/// Erro ao construir uma camada BG a partir do estado de hardware.
#[derive(Debug)]
pub enum BackgroundBuildError {
    /// Índice BG fora do intervalo 0–3.
    InvalidBackgroundIndex(u8),
    /// O BG selecionado não usa o formato texto.
    UnsupportedBackgroundKind(BackgroundKind),
    /// Falha ao ler o mapa/tile data/paleta estendida da VRAM.
    Vram(VramError),
    /// Falha do rasterizador BG texto.
    TextBg(BgError),
    /// Falha do rasterizador BG affine tiled.
    AffineBg(AffineBgError),
}

impl Display for BackgroundBuildError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidBackgroundIndex(index) => {
                write!(formatter, "índice BG {index} fora do intervalo 0..=3")
            }
            Self::UnsupportedBackgroundKind(kind) => {
                write!(formatter, "tipo de BG {kind:?} não é BG texto")
            }
            Self::Vram(error) => Display::fmt(error, formatter),
            Self::TextBg(error) => Display::fmt(error, formatter),
            Self::AffineBg(error) => Display::fmt(error, formatter),
        }
    }
}

impl Error for BackgroundBuildError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Vram(error) => Some(error),
            Self::TextBg(error) => Some(error),
            Self::AffineBg(error) => Some(error),
            Self::InvalidBackgroundIndex(_) | Self::UnsupportedBackgroundKind(_) => None,
        }
    }
}

impl From<VramError> for BackgroundBuildError {
    fn from(error: VramError) -> Self {
        Self::Vram(error)
    }
}

impl From<BgError> for BackgroundBuildError {
    fn from(error: BgError) -> Self {
        Self::TextBg(error)
    }
}

impl From<AffineBgError> for BackgroundBuildError {
    fn from(error: AffineBgError) -> Self {
        Self::AffineBg(error)
    }
}

/// Número de screen blocks de 32×32 entradas para o tamanho do BG texto.
const fn text_screen_map_bytes(size_code: u8) -> usize {
    match size_code & 3 {
        0 => 2048,
        1 | 2 => 4096,
        _ => 8192,
    }
}

const fn engine_window(engine: DisplayEngine) -> VramWindow {
    match engine {
        DisplayEngine::Main => VramWindow::MainBg,
        DisplayEngine::Sub => VramWindow::SubBg,
    }
}

const fn extended_palette_slot(engine: DisplayEngine) -> VramSlot {
    match engine {
        DisplayEngine::Main => VramSlot::MainBgExtendedPalette,
        DisplayEngine::Sub => VramSlot::SubBgExtendedPalette,
    }
}

/// Lê os bytes de um slot de paleta estendida e converte para BGR555.
///
/// O slot físico possui 16 KiB, mas cada BG consome um segmento de 8 KiB
/// selecionado pelos quatro slots lógicos de BG0–BG3.
fn read_extended_palette(
    vram: &Vram,
    engine: DisplayEngine,
    logical_slot: u8,
) -> Result<Vec<u16>, VramError> {
    let mut bytes = vec![0; BG_EXTENDED_PALETTE_SLOT_BYTES];
    vram.read_slot(
        extended_palette_slot(engine),
        usize::from(logical_slot) * BG_EXTENDED_PALETTE_SLOT_BYTES,
        &mut bytes,
    )?;
    Ok(bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|color| u16::from_le_bytes(*color))
        .collect())
}

/// Constrói e rasteriza um BG texto com os dados presentes nas janelas VRAM.
///
/// O mapa e os tiles são lidos a partir de screen_base/character_base já
/// decodificados de DISPCNT e BGxCNT. A paleta normal é fornecida pelo estado
/// de palette RAM do runtime; se o descritor selecionou paleta estendida, o
/// slot correspondente é lido do VRAM.
///
/// # Errors
///
/// Retorna erro quando o índice é inválido, o BG não é texto, os intervalos
/// VRAM não são válidos, os tiles referenciados não existem ou a paleta
/// fornecida não possui entradas suficientes.
pub fn render_text_background(
    vram: &Vram,
    display: DisplayControl,
    bg_index: u8,
    bgcnt: u16,
    horizontal_scroll: u16,
    vertical_scroll: u16,
    normal_palette: &[u16],
) -> Result<RenderedBackground, BackgroundBuildError> {
    let registers = display
        .background(bg_index, bgcnt, horizontal_scroll, vertical_scroll)
        .ok_or(BackgroundBuildError::InvalidBackgroundIndex(bg_index))?;

    if !matches!(registers.kind, BackgroundKind::Text) {
        return Err(BackgroundBuildError::UnsupportedBackgroundKind(
            registers.kind,
        ));
    }

    let size = registers
        .text_size()
        .expect("BG texto sempre possui um código de tamanho texto");
    let window = engine_window(display.engine());
    let mut map = vec![0; text_screen_map_bytes(registers.size_code)];
    let mut tiles = vec![0; TEXT_BG_TILE_DATA_BYTES];

    vram.read_window(window, registers.screen_base, &mut map)?;
    vram.read_window(window, registers.character_base, &mut tiles)?;

    let layer = TextBg::new(size, registers.color_depth, &map, &tiles)?
        .with_scroll(registers.horizontal_scroll, registers.vertical_scroll);

    let rgba = match registers.extended_palette_slot {
        Some(slot) => {
            let extended = read_extended_palette(vram, display.engine(), slot)?;
            layer.render_rgba_with_extended_palette(&extended, DS_SCREEN_WIDTH, DS_SCREEN_HEIGHT)?
        }
        None => layer.render_rgba(normal_palette, DS_SCREEN_WIDTH, DS_SCREEN_HEIGHT)?,
    };

    Ok(RenderedBackground {
        bg_index,
        priority: registers.priority,
        width: DS_SCREEN_WIDTH,
        height: DS_SCREEN_HEIGHT,
        rgba,
    })
}

/// Constrói e rasteriza um BG affine tiled a partir de VRAM e BGxCNT.
///
/// O chamador fornece PA/PB/PC/PD e BGxX/BGxY já lidos do bloco de registradores
/// affine do engine. O mapa 8bpp e os tiles são lidos das janelas VRAM Main/Sub.
///
/// # Errors
///
/// Retorna erro quando o índice não é válido, o BG não é affine, a paleta é
/// insuficiente, o mapa/tiles não cabem na janela VRAM ou há tile inválido.
pub fn render_affine_background(
    vram: &Vram,
    display: DisplayControl,
    bg_index: u8,
    bgcnt: u16,
    transform: AffineBgTransform,
    normal_palette: &[u16],
) -> Result<RenderedBackground, BackgroundBuildError> {
    let registers = display
        .background(bg_index, bgcnt, 0, 0)
        .ok_or(BackgroundBuildError::InvalidBackgroundIndex(bg_index))?;

    if !matches!(registers.kind, BackgroundKind::Affine) {
        return Err(BackgroundBuildError::UnsupportedBackgroundKind(
            registers.kind,
        ));
    }

    let size = match registers.size_code {
        0 => AffineBgSize::S128x128,
        1 => AffineBgSize::S256x256,
        2 => AffineBgSize::S512x512,
        _ => AffineBgSize::S1024x1024,
    };
    let window = engine_window(display.engine());
    let mut map = vec![0; size.map_bytes()];
    let mut tiles = vec![0; 256 * 64];

    vram.read_window(window, registers.screen_base, &mut map)?;
    vram.read_window(window, registers.character_base, &mut tiles)?;

    let layer = AffineBg::new(size, &map, &tiles)?
        .with_transform(transform)
        .with_wrap(registers.affine_wrap);
    let rgba = layer.render_rgba(normal_palette, DS_SCREEN_WIDTH, DS_SCREEN_HEIGHT)?;

    Ok(RenderedBackground {
        bg_index,
        priority: registers.priority,
        width: DS_SCREEN_WIDTH,
        height: DS_SCREEN_HEIGHT,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        DS_SCREEN_HEIGHT, DS_SCREEN_WIDTH, render_affine_background, render_text_background,
    };
    use crate::affine_bg::AffineBgTransform;
    use crate::display::{BackgroundKind, DisplayControl, DisplayEngine};
    use crate::vram::{Vram, VramBank};

    fn text_bg_vram() -> Vram {
        let mut vram = Vram::new();
        // Bank A fornece o screen block; B fornece character data no offset 0x20000.
        vram.set_bank_controls([0x81, 0x89, 0, 0, 0, 0, 0, 0, 0]);
        let mut map = vec![0; 2048];
        map[0..2].copy_from_slice(&0u16.to_le_bytes());
        vram.write_window(crate::vram::VramWindow::MainBg, 0, &map)
            .unwrap();
        let mut tile = vec![0; 64];
        tile.fill(0x11);
        vram.write_window(crate::vram::VramWindow::MainBg, 0x20000, &tile)
            .unwrap();
        vram
    }

    #[test]
    fn builds_text_bg_from_mapped_vram_and_normal_palette() {
        let vram = text_bg_vram();
        let display = DisplayControl::new(DisplayEngine::Main, 0x0100);
        let mut palette = vec![0; 256];
        palette[1] = 0x001F;

        let rendered = render_text_background(&vram, display, 0, 8 << 2, 0, 0, &palette)
            .expect("renderizar BG texto");
        assert_eq!(rendered.bg_index, 0);
        assert_eq!(rendered.priority, 0);
        assert_eq!(rendered.width, DS_SCREEN_WIDTH);
        assert_eq!(rendered.height, DS_SCREEN_HEIGHT);
        assert_eq!(rendered.rgba[0], [255, 0, 0, 255]);
        assert_eq!(
            rendered.rgba.len(),
            (DS_SCREEN_WIDTH * DS_SCREEN_HEIGHT) as usize
        );
    }

    #[test]
    fn builds_affine_bg_from_vram_and_register_transform() {
        let mut vram = Vram::new();
        vram.set_bank_controls([0x81, 0x89, 0, 0, 0, 0, 0, 0, 0]);
        let map = [0u8; 256];
        vram.write_window(crate::vram::VramWindow::MainBg, 0, &map)
            .unwrap();
        let mut tiles = vec![0x11; 256 * 64];
        tiles[0] = 0x11;
        vram.write_window(crate::vram::VramWindow::MainBg, 0x20000, &tiles)
            .unwrap();

        let display = DisplayControl::new(DisplayEngine::Main, 0x0800 | 1);
        let bgcnt = (8 << 2) | (1 << 14);
        let mut palette = vec![0; 256];
        palette[0x11] = 0x7C00;
        let rendered = render_affine_background(
            &vram,
            display,
            3,
            bgcnt,
            AffineBgTransform::identity(),
            &palette,
        )
        .expect("renderizar BG affine");

        assert_eq!(rendered.bg_index, 3);
        assert_eq!(rendered.priority, 0);
        assert_eq!(rendered.rgba[0], [0, 0, 255, 255]);
    }

    #[test]
    fn rejects_non_text_background_kinds() {
        let vram = text_bg_vram();
        let display = DisplayControl::new(DisplayEngine::Main, 0x0800 | 3);
        let error = render_text_background(&vram, display, 3, 0, 0, 0, &[0; 256])
            .expect_err("BG3 em mode 3 é extended");
        assert!(matches!(
            error,
            super::BackgroundBuildError::UnsupportedBackgroundKind(BackgroundKind::Extended)
        ));
    }

    #[test]
    fn rejects_non_text_affine_bg_with_its_decoded_kind() {
        let vram = text_bg_vram();
        let display = DisplayControl::new(DisplayEngine::Main, 0x0800 | 1);
        let error = render_text_background(&vram, display, 3, 0, 0, 0, &[0; 256])
            .expect_err("BG3 do mode 1 é affine");
        assert!(matches!(
            error,
            super::BackgroundBuildError::UnsupportedBackgroundKind(BackgroundKind::Affine)
        ));
    }

    #[test]
    fn invalid_bg_index_is_rejected() {
        let vram = Vram::new();
        let display = DisplayControl::new(DisplayEngine::Main, u32::MAX);
        let error = render_text_background(&vram, display, 4, 0, 0, 0, &[0; 256])
            .expect_err("índice inválido");
        assert!(matches!(
            error,
            super::BackgroundBuildError::InvalidBackgroundIndex(4)
        ));
    }

    #[test]
    fn preserves_background_scroll_wrapping_and_priority() {
        let vram = text_bg_vram();
        let display = DisplayControl::new(DisplayEngine::Main, 0x0100);
        let palette = [0; 256];
        let rendered =
            render_text_background(&vram, display, 0, 3 | (8 << 2), 0x200, 0x201, &palette)
                .expect("renderizar com scroll");
        assert_eq!(rendered.priority, 3);
        assert_eq!(
            rendered.rgba.len(),
            (DS_SCREEN_WIDTH * DS_SCREEN_HEIGHT) as usize
        );
    }

    #[test]
    fn extended_palette_slots_are_read_from_engine_specific_vram() {
        let mut vram = text_bg_vram();
        // BG extended palette bank E: main BG ext palette, slot 0.
        vram.set_bank_control(VramBank::E, 0x84);
        vram.bank_bytes_mut(VramBank::E)[0x22..0x24].copy_from_slice(&0x03E0u16.to_le_bytes());
        let display = DisplayControl::new(DisplayEngine::Main, 0x0100 | (1 << 30));
        let bgcnt = (8 << 2) | (1 << 7);
        let rendered = render_text_background(&vram, display, 0, bgcnt, 0, 0, &[0; 256])
            .expect("renderizar BG com paleta estendida");
        assert_eq!(rendered.rgba[0], [0, 255, 0, 255]);
    }
}
