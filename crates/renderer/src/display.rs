//! Decodificação de DISPCNT e BGxCNT dos dois engines 2D do Nintendo DS.
//!
//! Esta camada transforma registradores crus em descritores tipados. Ela não
//! lê memória, não cria rasters e não decide o conteúdo dos buffers: esses
//! passos ficam no construtor de camadas que consumirá Vram e estes descritores.

use crate::bg_text::{ColorDepth, BgSize, text_extended_palette_slot};

/// Engine de exibição do Nintendo DS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DisplayEngine {
    /// Engine principal, normalmente ligado à tela superior.
    Main,
    /// Engine secundário, normalmente ligado à tela inferior.
    Sub,
}

/// Modo global de saída selecionado em DISPCNT bits 16–17.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayMode {
    /// Saída desligada.
    Off,
    /// Composição gráfica normal.
    Graphics,
    /// Exibição direta de um banco LCDC como framebuffer.
    Vram,
    /// Exibição de memória principal (modo exclusivo do engine principal).
    MainMemory,
}

/// Tipo de camada BG permitido pelo BG mode e índice do background.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundKind {
    /// Camada desabilitada por DISPCNT ou sem tipo neste BG mode.
    Disabled,
    /// BG texto 4bpp/8bpp.
    Text,
    /// BG affine tiled regular.
    Affine,
    /// BG extended: tiled, affine ou bitmap conforme BGxCNT.
    Extended,
    /// Large bitmap do BG2 no mode 6 do engine principal.
    LargeBitmap,
    /// Camada 3D do engine principal no BG0.
    ThreeD,
    /// Combinação não suportada pelo hardware/renderizador atual.
    Unsupported,
}

/// Configuração de apresentação e composição decodificada de DISPCNT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DisplayControl {
    engine: DisplayEngine,
    raw: u32,
}

impl DisplayControl {
    /// Decodifica DISPCNT sem descartar o valor original.
    #[must_use]
    pub const fn new(engine: DisplayEngine, raw: u32) -> Self {
        Self { engine, raw }
    }

    /// Engine ao qual este conjunto de registradores pertence.
    #[must_use]
    pub const fn engine(self) -> DisplayEngine {
        self.engine
    }

    /// Valor cru de DISPCNT.
    #[must_use]
    pub const fn raw(self) -> u32 {
        self.raw
    }

    /// Modo global de apresentação.
    #[must_use]
    pub const fn display_mode(self) -> DisplayMode {
        match (self.raw >> 16) & 3 {
            0 => DisplayMode::Off,
            1 => DisplayMode::Graphics,
            2 => DisplayMode::Vram,
            _ => DisplayMode::MainMemory,
        }
    }

    /// BG mode (0–7).
    #[must_use]
    pub const fn background_mode(self) -> u8 {
        (self.raw & 7) as u8
    }

    /// Retorna se o BG indicado está habilitado em DISPCNT.
    #[must_use]
    pub const fn background_enabled(self, bg_index: u8) -> bool {
        bg_index < 4 && self.raw & (0x100 << bg_index) != 0
    }

    /// Retorna se o OBJ está habilitado.
    #[must_use]
    pub const fn object_enabled(self) -> bool {
        self.raw & (1 << 12) != 0
    }

    /// Retorna se WIN0, WIN1 ou OBJ window estão habilitadas.
    #[must_use]
    pub const fn window0_enabled(self) -> bool {
        self.raw & (1 << 13) != 0
    }

    /// Retorna se WIN1 está habilitada.
    #[must_use]
    pub const fn window1_enabled(self) -> bool {
        self.raw & (1 << 14) != 0
    }

    /// Retorna se OBJ window está habilitada.
    #[must_use]
    pub const fn object_window_enabled(self) -> bool {
        self.raw & (1 << 15) != 0
    }

    /// Retorna se o engine suporta e habilita paletas BG estendidas.
    #[must_use]
    pub const fn background_extended_palettes_enabled(self) -> bool {
        matches!(self.engine, DisplayEngine::Main | DisplayEngine::Sub)
            && self.raw & (1 << 30) != 0
    }

    /// Endereço base alto da região de caracteres (somente main engine).
    #[must_use]
    pub const fn character_base_high(self) -> usize {
        match self.engine {
            DisplayEngine::Main => (((self.raw >> 24) & 7) as usize) * 0x10000,
            DisplayEngine::Sub => 0,
        }
    }

    /// Endereço base alto da região de mapas (somente main engine).
    #[must_use]
    pub const fn screen_base_high(self) -> usize {
        match self.engine {
            DisplayEngine::Main => (((self.raw >> 27) & 7) as usize) * 0x10000,
            DisplayEngine::Sub => 0,
        }
    }

    /// Tipo efetivo do BG, aplicando a tabela de BG modes do hardware.
    ///
    /// O BG0 3D tem precedência sobre o tipo tabulado quando o engine principal
    /// habilita DISPCNT bit 3 e BG0. O mode 6 do engine secundário e o mode 7
    /// não possuem combinação gráfica suportada.
    #[must_use]
    pub const fn background_kind(self, bg_index: u8) -> BackgroundKind {
        if bg_index >= 4 || !self.background_enabled(bg_index) {
            return BackgroundKind::Disabled;
        }

        if self.background_mode() == 7
            || (self.background_mode() == 6 && matches!(self.engine, DisplayEngine::Sub))
        {
            return BackgroundKind::Unsupported;
        }

        if bg_index == 0
            && matches!(self.engine, DisplayEngine::Main)
            && self.raw & (1 << 3) != 0
        {
            return BackgroundKind::ThreeD;
        }

        let mode = self.background_mode();
        match mode {
            0 => BackgroundKind::Text,
            1 => match bg_index {
                3 => BackgroundKind::Affine,
                _ => BackgroundKind::Text,
            },
            2 => match bg_index {
                2 | 3 => BackgroundKind::Affine,
                _ => BackgroundKind::Text,
            },
            3 => match bg_index {
                3 => BackgroundKind::Extended,
                _ => BackgroundKind::Text,
            },
            4 => match bg_index {
                2 => BackgroundKind::Affine,
                3 => BackgroundKind::Extended,
                _ => BackgroundKind::Text,
            },
            5 => match bg_index {
                2 | 3 => BackgroundKind::Extended,
                _ => BackgroundKind::Text,
            },
            6 => match bg_index {
                0 => BackgroundKind::Text,
                2 if matches!(self.engine, DisplayEngine::Main) => BackgroundKind::LargeBitmap,
                _ => BackgroundKind::Disabled,
            },
            _ => BackgroundKind::Unsupported,
        }
    }

    /// Decodifica BGxCNT e seus registradores de scroll.
    ///
    /// Retorna None quando o índice BG está fora de 0..=3. A camada pode
    /// continuar desabilitada; o chamador consulta kind para decidir se cria
    /// um raster.
    #[must_use]
    pub const fn background(
        self,
        bg_index: u8,
        bgcnt: u16,
        horizontal_scroll: u16,
        vertical_scroll: u16,
    ) -> Option<BackgroundRegisters> {
        if bg_index >= 4 {
            return None;
        }

        let kind = self.background_kind(bg_index);
        let depth = if bgcnt & (1 << 7) != 0 {
            ColorDepth::Bpp8
        } else {
            ColorDepth::Bpp4
        };
        let alternate_palette = bgcnt & (1 << 13) != 0;
        let uses_extended_palette = matches!(kind, BackgroundKind::Text)
            && depth as u8 == ColorDepth::Bpp8 as u8
            && self.background_extended_palettes_enabled();
        let palette_slot = if uses_extended_palette {
            text_extended_palette_slot(bg_index, alternate_palette)
        } else {
            None
        };

        Some(BackgroundRegisters {
            index: bg_index,
            kind,
            priority: (bgcnt & 3) as u8,
            character_base: self.character_base_high()
                + (((bgcnt >> 2) & 0xF) as usize) * 0x4000,
            screen_base: self.screen_base_high()
                + (((bgcnt >> 8) & 0x1F) as usize) * 0x800,
            bitmap_base: (((bgcnt >> 8) & 0x1F) as usize) * 0x4000,
            mosaic: bgcnt & (1 << 6) != 0,
            color_depth: depth,
            size_code: ((bgcnt >> 14) & 3) as u8,
            affine_wrap: bgcnt & (1 << 13) != 0,
            alternate_extended_palette: alternate_palette,
            extended_palette_slot: palette_slot,
            horizontal_scroll: horizontal_scroll & 0x01FF,
            vertical_scroll: vertical_scroll & 0x01FF,
            raw: bgcnt,
        })
    }

    /// Modo de mapeamento OBJ: true para 1D, false para 2D.
    #[must_use]
    pub const fn object_mapping_1d(self) -> bool {
        self.raw & (1 << 4) != 0
    }

    /// Granularidade 1D OBJ (0..=3): 32, 64, 128 ou 256 bytes.
    #[must_use]
    pub const fn object_boundary_shift(self) -> u8 {
        ((self.raw >> 20) & 3) as u8
    }

    /// Tamanho em bytes do limite usado pelo mapeamento OBJ 1D.
    #[must_use]
    pub const fn object_boundary_bytes(self) -> usize {
        32 << self.object_boundary_shift()
    }
}

/// Registradores BGxCNT/HOFS/VOFS já decodificados para construção da camada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackgroundRegisters {
    /// Número do BG (0–3).
    pub index: u8,
    /// Tipo determinado por BG mode e DISPCNT.
    pub kind: BackgroundKind,
    /// Prioridade (0–3; menor valor fica na frente).
    pub priority: u8,
    /// Base de caracteres/tile data em bytes.
    pub character_base: usize,
    /// Base de mapa de tiles em bytes.
    pub screen_base: usize,
    /// Base de bitmap em bytes (camadas bitmap).
    pub bitmap_base: usize,
    /// Habilitação de mosaico.
    pub mosaic: bool,
    /// Profundidade de cor indicada por BGxCNT.
    pub color_depth: ColorDepth,
    /// Bits 14–15 de BGxCNT; interpretados conforme kind.
    pub size_code: u8,
    /// Área de wrap/overflow das camadas affine.
    pub affine_wrap: bool,
    /// Seleção alternativa da paleta estendida nos BG0/BG1.
    pub alternate_extended_palette: bool,
    /// Slot de paleta estendida resolvido; None quando não se aplica.
    pub extended_palette_slot: Option<u8>,
    /// Scroll horizontal (9 bits).
    pub horizontal_scroll: u16,
    /// Scroll vertical (9 bits).
    pub vertical_scroll: u16,
    /// BGxCNT original.
    pub raw: u16,
}

impl BackgroundRegisters {
    /// Decodifica o tamanho de BG texto (BGxCNT bits 14–15).
    #[must_use]
    pub const fn text_size(self) -> Option<BgSize> {
        if !matches!(self.kind, BackgroundKind::Text) {
            return None;
        }
        match self.size_code {
            0 => Some(BgSize::S256x256),
            1 => Some(BgSize::S512x256),
            2 => Some(BgSize::S256x512),
            _ => Some(BgSize::S512x512),
        }
    }
}

/// Configuração OBJ derivada de DISPCNT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObjectRegisters {
    /// OBJ visível.
    pub enabled: bool,
    /// Mapeamento de tiles 1D ou 2D.
    pub one_dimensional: bool,
    /// Granularidade 1D de 32, 64, 128 ou 256 bytes.
    pub boundary_shift: u8,
    /// Tamanho em bytes da granularidade 1D.
    pub boundary_bytes: usize,
}

impl From<DisplayControl> for ObjectRegisters {
    fn from(display: DisplayControl) -> Self {
        Self {
            enabled: display.object_enabled(),
            one_dimensional: display.object_mapping_1d(),
            boundary_shift: display.object_boundary_shift(),
            boundary_bytes: display.object_boundary_bytes(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{BackgroundKind, DisplayControl, DisplayEngine, DisplayMode, ObjectRegisters};

    #[test]
    fn decodes_display_modes_and_engine_flags() {
        let display = DisplayControl::new(DisplayEngine::Main, (1 << 16) | (1 << 12) | (1 << 13));
        assert_eq!(display.display_mode(), DisplayMode::Graphics);
        assert!(display.object_enabled());
        assert!(display.window0_enabled());
        assert!(!display.window1_enabled());
        assert!(!display.object_window_enabled());

        assert_eq!(
            DisplayControl::new(DisplayEngine::Sub, 3 << 16).display_mode(),
            DisplayMode::MainMemory
        );
        assert_eq!(
            DisplayControl::new(DisplayEngine::Main, 2 << 16).display_mode(),
            DisplayMode::Vram
        );
        assert_eq!(
            DisplayControl::new(DisplayEngine::Main, 0).display_mode(),
            DisplayMode::Off
        );
    }

    #[test]
    fn follows_the_hardware_bg_mode_table() {
        let expected = [
            [BackgroundKind::Text; 4],
            [
                BackgroundKind::Text,
                BackgroundKind::Text,
                BackgroundKind::Text,
                BackgroundKind::Affine,
            ],
            [
                BackgroundKind::Text,
                BackgroundKind::Text,
                BackgroundKind::Affine,
                BackgroundKind::Affine,
            ],
            [
                BackgroundKind::Text,
                BackgroundKind::Text,
                BackgroundKind::Text,
                BackgroundKind::Extended,
            ],
            [
                BackgroundKind::Text,
                BackgroundKind::Text,
                BackgroundKind::Affine,
                BackgroundKind::Extended,
            ],
            [
                BackgroundKind::Text,
                BackgroundKind::Text,
                BackgroundKind::Extended,
                BackgroundKind::Extended,
            ],
            [
                BackgroundKind::Text,
                BackgroundKind::Disabled,
                BackgroundKind::LargeBitmap,
                BackgroundKind::Disabled,
            ],
            [BackgroundKind::Unsupported; 4],
        ];

        for (mode, kinds) in expected.into_iter().enumerate() {
            let enabled = 0x0F00 | mode as u32;
            let display = DisplayControl::new(DisplayEngine::Main, enabled);
            for (bg, expected_kind) in kinds.into_iter().enumerate() {
                assert_eq!(display.background_kind(bg as u8), expected_kind);
            }
        }

        let sub_mode6 = DisplayControl::new(DisplayEngine::Sub, 0x0F00 | 6);
        assert_eq!(sub_mode6.background_kind(2), BackgroundKind::Unsupported);
    }

    #[test]
    fn main_bg0_3d_overrides_the_table_only_when_enabled() {
        let display = DisplayControl::new(DisplayEngine::Main, 0x0100 | (1 << 3));
        assert_eq!(display.background_kind(0), BackgroundKind::ThreeD);
        assert_eq!(display.background_kind(1), BackgroundKind::Disabled);

        let sub = DisplayControl::new(DisplayEngine::Sub, 0x0100 | (1 << 3));
        assert_eq!(sub.background_kind(0), BackgroundKind::Text);
    }

    #[test]
    fn decodes_main_engine_base_fields_and_sub_engine_ignores_them() {
        let high = (3 << 24) | (2 << 27);
        let bgcnt = (5 << 2) | (7 << 8);
        let main = DisplayControl::new(DisplayEngine::Main, high);
        let bg = main.background(0, bgcnt, 0, 0).unwrap();
        assert_eq!(bg.character_base, 3 * 0x10000 + 5 * 0x4000);
        assert_eq!(bg.screen_base, 2 * 0x10000 + 7 * 0x800);
        assert_eq!(bg.bitmap_base, 7 * 0x4000);

        let sub = DisplayControl::new(DisplayEngine::Sub, high);
        let sub_bg = sub.background(0, bgcnt, 0, 0).unwrap();
        assert_eq!(sub_bg.character_base, 5 * 0x4000);
        assert_eq!(sub_bg.screen_base, 7 * 0x800);
    }

    #[test]
    fn decodes_scroll_priority_depth_and_mosaic() {
        let display = DisplayControl::new(DisplayEngine::Main, 0x0100);
        let bgcnt = 3 | (1 << 6) | (1 << 7) | (2 << 14);
        let bg = display.background(0, bgcnt, 0xFFFF, 0x0201).unwrap();
        assert_eq!(bg.priority, 3);
        assert!(bg.mosaic);
        assert_eq!(bg.color_depth, crate::bg_text::ColorDepth::Bpp8);
        assert_eq!(bg.text_size().unwrap(), crate::bg_text::BgSize::S256x512);
        assert_eq!(bg.horizontal_scroll, 0x1FF);
        assert_eq!(bg.vertical_scroll, 1);
    }

    #[test]
    fn resolves_extended_palette_slot_only_when_globally_enabled() {
        let display = DisplayControl::new(DisplayEngine::Main, 0x0900 | (1 << 30));
        let bg0 = display.background(0, (1 << 7) | (1 << 13), 0, 0).unwrap();
        let bg1 = display.background(1, (1 << 7), 0, 0).unwrap();
        assert_eq!(bg0.extended_palette_slot, Some(2));
        assert_eq!(bg1.extended_palette_slot, Some(1));

        let disabled = DisplayControl::new(DisplayEngine::Main, 0x0900);
        assert_eq!(
            disabled
                .background(0, 1 << 7, 0, 0)
                .unwrap()
                .extended_palette_slot,
            None
        );
    }

    #[test]
    fn decodes_obj_boundary_and_mapping() {
        let display = DisplayControl::new(DisplayEngine::Main, (1 << 12) | (1 << 4) | (2 << 20));
        let object = ObjectRegisters::from(display);
        assert!(object.enabled);
        assert!(object.one_dimensional);
        assert_eq!(object.boundary_shift, 2);
        assert_eq!(object.boundary_bytes, 128);
    }

    #[test]
    fn rejects_invalid_background_indices() {
        let display = DisplayControl::new(DisplayEngine::Main, u32::MAX);
        assert!(display.background(4, 0, 0, 0).is_none());
        assert_eq!(display.background_kind(4), BackgroundKind::Disabled);
    }
}
