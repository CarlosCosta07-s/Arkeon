//! Integração do estado gráfico DS aos rasterizadores e ao compositor 2D.
//!
//! Este módulo lê snapshots guest de registradores, palette RAM, OAM e VRAM,
//! constrói automaticamente BG/OBJ, resolve janelas/efeitos e gera uma tela
//! RGBA8 de 256x192. O estado é fornecido pelo runtime; este módulo não acessa
//! endereços guest nem depende do dispositivo de janela.
//!
//! A implementação é original do Arkeon. O Eidos é referência comportamental.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::affine_bg::AffineBgTransform;
use crate::background_builder::{
    BackgroundBuildError, RenderedBackground, render_affine_background, render_bitmap_background,
    render_extended_affine_background, render_text_background,
};
use crate::color_effects::{
    ColorEffectConfig, ColorEffectError, ColorEffectMode, brighten_bgr555, darken_bgr555,
};
use crate::compose::{
    ComposeError, ComposePalettes, RgbaBgInput, RgbaComposeScene, compose_rgba_with_windows,
    compose_rgba_with_windows_and_effects,
};
use crate::display::{BackgroundKind, DisplayControl, DisplayEngine, DisplayMode};
use crate::g3d::G3dFrameBuffer;
use crate::mosaic::MosaicRegisters;
use crate::obj::{ObjError, ObjLayer, ObjMapping};
use crate::palette::bgr555_to_rgba;
use crate::present::{
    DS_SCREEN_HEIGHT, DS_SCREEN_WIDTH, PresentationError, PresentationLayout, PresentedFrame,
    compose_presented_frame,
};
use crate::vram::{VRAM_TOTAL_SIZE, Vram, VramError, VramWindow};
use crate::windows::{ObjWindowMask, RectWindow, WindowError, WindowSystem};

/// Tamanho da janela de registradores 2D de cada engine.
pub const DS_DISPLAY_REGISTER_BYTES: usize = 0x70;
/// Tamanho da palette RAM física combinada.
pub const DS_DISPLAY_PALETTE_BYTES: usize = 0x800;
/// Tamanho da OAM física combinada.
pub const DS_DISPLAY_OAM_BYTES: usize = 0x800;
/// Tamanho da OAM de um único engine.
pub const DS_DISPLAY_ENGINE_OAM_BYTES: usize = 0x400;

/// Offset do DISPCNT dentro da janela de registradores.
pub const REG_DISPCNT: usize = 0x00;
/// Offset do primeiro BGxCNT.
pub const REG_BG0CNT: usize = 0x08;
/// Offset dos registradores de scroll BG0..BG3.
pub const REG_BG0HOFS: usize = 0x10;
/// Offset do primeiro registrador affine BG2PA.
pub const REG_BG2PA: usize = 0x20;
/// Offset dos registradores WIN0H/WIN1H/WIN0V/WIN1V.
pub const REG_WIN0H: usize = 0x40;
/// Offset dos registradores WININ/WINOUT.
pub const REG_WININ: usize = 0x48;
/// Offset do registrador MOSAIC.
pub const REG_MOSAIC: usize = 0x4C;
/// Offset do registrador BLDCNT.
pub const REG_BLDCNT: usize = 0x50;
/// Offset do registrador BLDALPHA.
pub const REG_BLDALPHA: usize = 0x52;
/// Offset do registrador BLDY.
pub const REG_BLDY: usize = 0x54;
/// Offset do registrador MASTER_BRIGHT.
pub const REG_MASTER_BRIGHT: usize = 0x6C;

/// Snapshots imutáveis que alimentam o renderer 2D.
///
/// main_registers e sub_registers contêm os 0x70 bytes das janelas
/// 0x04000000 e 0x04001000. palette_ram e oam contêm os 0x800 bytes físicos.
/// vram_physical_bytes contém os bancos A–I na ordem física e os controles
/// correspondem a VRAMCNT_A..I. Capture todos no mesmo limite de frame/VBlank.
#[derive(Debug, Clone, Copy)]
pub struct Hardware2dMemory<'a> {
    /// Registradores do engine principal, começando por DISPCNT.
    pub main_registers: &'a [u8],
    /// Registradores do engine secundário, começando por DISPCNT.
    pub sub_registers: &'a [u8],
    /// Palette RAM: main BG, main OBJ, sub BG, sub OBJ.
    pub palette_ram: &'a [u8],
    /// OAM: 1 KiB do engine principal seguido de 1 KiB do secundário.
    pub oam: &'a [u8],
    /// Bytes físicos dos bancos A–I.
    pub vram_physical_bytes: &'a [u8],
    /// VRAMCNT_A..I na ordem dos bancos físicos.
    pub vram_bank_controls: [u8; 9],
}

/// Advertências de recursos que ainda não fazem parte do caminho 2D integrado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hardware2dWarning {
    /// O BG0 3D foi omitido porque nenhum framebuffer foi fornecido.
    ThreeDimensionalBgOmitted {
        /// Índice do background (nesta variante, BG0).
        bg_index: u8,
    },
    /// O large bitmap do display mode 6 ainda não tem construtor automático.
    LargeBitmapBgOmitted {
        /// Índice do background omitido.
        bg_index: u8,
    },
    /// A combinação de BG mode não é suportada pelo renderer atual.
    UnsupportedBgOmitted {
        /// Índice do background omitido.
        bg_index: u8,
    },
    /// OBJ precisou ser omitido por conter um modo ainda não composto.
    ObjectLayerOmitted(ObjError),
    /// OAM 8bpp pediu paleta OBJ estendida, ainda não ligada ao rasterizador.
    ExtendedObjectPaletteOmitted,
    /// O compositor Eidos reportou recursos de hardware ainda não reproduzidos.
    EidosUnsupportedFeatures {
        /// Máscara de funcionalidades por engine.
        flags: u32,
    },
}

/// Uma tela de um engine DS, pronta para composição/apresentação.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hardware2dFrame {
    /// Largura física da tela.
    pub width: u32,
    /// Altura física da tela.
    pub height: u32,
    /// Pixels RGBA8 em ordem de linhas.
    pub pixels: Vec<[u8; 4]>,
    /// Recursos não representados no quadro produzido.
    pub warnings: Vec<Hardware2dWarning>,
}

/// Resultado das duas telas mais o canvas de apresentação.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hardware2dPairFrame {
    /// Engine principal, apresentado na posição de tela superior.
    pub main: Hardware2dFrame,
    /// Engine secundário, apresentado na posição de tela inferior.
    pub sub: Hardware2dFrame,
    /// Canvas dual/single-screen composto pelo layout selecionado.
    pub presented: PresentedFrame,
}

/// Falhas ao montar um quadro 2D a partir do estado DS.
#[derive(Debug)]
pub enum Hardware2dError {
    /// Os snapshots não possuem os tamanhos físicos esperados.
    InvalidSnapshot {
        /// Nome do backing inválido.
        name: &'static str,
        /// Quantidade recebida.
        actual: usize,
        /// Quantidade exigida.
        expected: usize,
    },
    /// O display selecionou um modo que ainda não tem saída integrada.
    UnsupportedDisplayMode(DisplayMode),
    /// Falha ao sincronizar ou ler VRAM.
    Vram(VramError),
    /// Falha ao construir/rasterizar um background.
    Background(BackgroundBuildError),
    /// Falha ao ler/renderizar OAM e OBJ.
    Object(ObjError),
    /// Falha ao construir o sistema de janelas.
    Window(WindowError),
    /// Falha de composição RGBA.
    Compose(ComposeError),
    /// Falha ao montar o canvas das duas telas.
    Presentation(PresentationError),
    /// Coeficientes ou modo de efeito de cor inválidos.
    ColorEffect(ColorEffectError),
    /// O framebuffer 3D fornecido não tem as dimensões nativas do DS.
    InvalidThreeDimensionalFrame {
        /// Largura recebida.
        width: u32,
        /// Altura recebida.
        height: u32,
    },
}

impl Display for Hardware2dError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSnapshot {
                name,
                actual,
                expected,
            } => {
                write!(
                    formatter,
                    "snapshot {name} contém {actual} bytes; esperado {expected}"
                )
            }
            Self::UnsupportedDisplayMode(mode) => {
                write!(
                    formatter,
                    "modo de display {mode:?} ainda não tem saída integrada"
                )
            }
            Self::Vram(error) => write!(formatter, "VRAM 2D: {error}"),
            Self::Background(error) => write!(formatter, "background 2D: {error}"),
            Self::Object(error) => write!(formatter, "OBJ 2D: {error}"),
            Self::Window(error) => write!(formatter, "janelas 2D: {error}"),
            Self::Compose(error) => write!(formatter, "composição 2D: {error}"),
            Self::Presentation(error) => write!(formatter, "apresentação DS: {error}"),
            Self::ColorEffect(error) => write!(formatter, "efeitos de cor DS: {error}"),
            Self::InvalidThreeDimensionalFrame { width, height } => write!(
                formatter,
                "framebuffer BG0 3D tem {width}×{height}; esperado 256×192"
            ),
        }
    }
}

impl Error for Hardware2dError {}

impl From<VramError> for Hardware2dError {
    fn from(error: VramError) -> Self {
        Self::Vram(error)
    }
}

impl From<BackgroundBuildError> for Hardware2dError {
    fn from(error: BackgroundBuildError) -> Self {
        Self::Background(error)
    }
}

impl From<ObjError> for Hardware2dError {
    fn from(error: ObjError) -> Self {
        Self::Object(error)
    }
}

impl From<WindowError> for Hardware2dError {
    fn from(error: WindowError) -> Self {
        Self::Window(error)
    }
}

impl From<ComposeError> for Hardware2dError {
    fn from(error: ComposeError) -> Self {
        Self::Compose(error)
    }
}

impl From<PresentationError> for Hardware2dError {
    fn from(error: PresentationError) -> Self {
        Self::Presentation(error)
    }
}

impl From<ColorEffectError> for Hardware2dError {
    fn from(error: ColorEffectError) -> Self {
        Self::ColorEffect(error)
    }
}

/// Renderiza o estado de um engine 2D, sem acessar diretamente memória guest.
///
/// O chamador deve sincronizar Vram com o snapshot físico/VRAMCNT antes da
/// chamada. O retorno já inclui BG, OBJ, janelas, mosaic, prioridades, blend,
/// brighten/darken e master brightness para o engine selecionado.
pub fn render_display_engine(
    vram: &Vram,
    memory: &Hardware2dMemory<'_>,
    engine: DisplayEngine,
) -> Result<Hardware2dFrame, Hardware2dError> {
    render_display_engine_with_3d(vram, memory, engine, None)
}

/// Renderiza um engine 2D e, quando BG0 estiver em modo 3D, injeta o framebuffer
/// já rasterizado na lista de backgrounds antes da composição de prioridades.
///
/// O framebuffer 3D deve representar a saída de BG0 em 256×192. Ele passa pelo
/// compositor comum do DS, portanto BG1–BG3, OBJ, windows, blend e brilho podem
/// ser aplicados segundo os registradores atuais. Esta API não interpreta a
/// display list GX nem gera a cena a partir dos comandos FIFO.
///
/// # Errors
///
/// Retorna InvalidThreeDimensionalFrame quando a saída 3D não tiver 256×192.
pub fn render_display_engine_with_3d(
    vram: &Vram,
    memory: &Hardware2dMemory<'_>,
    engine: DisplayEngine,
    bg0_3d: Option<&G3dFrameBuffer>,
) -> Result<Hardware2dFrame, Hardware2dError> {
    if let Some(frame) = bg0_3d
        && (frame.width() != DS_SCREEN_WIDTH || frame.height() != DS_SCREEN_HEIGHT)
    {
        return Err(Hardware2dError::InvalidThreeDimensionalFrame {
            width: frame.width(),
            height: frame.height(),
        });
    }
    validate_display_snapshot(memory)?;
    let registers = registers_for_engine(memory, engine);
    let dispcnt = read_u32(registers, REG_DISPCNT);
    let display = DisplayControl::new(engine, dispcnt);

    if dispcnt & (1 << 7) != 0 {
        return Ok(solid_frame([255, 255, 255, 255], Vec::new()));
    }

    match display.display_mode() {
        DisplayMode::Off => return Ok(solid_frame([0, 0, 0, 255], Vec::new())),
        DisplayMode::Graphics => {}
        mode => return Err(Hardware2dError::UnsupportedDisplayMode(mode)),
    }

    let (bg_palette_offset, obj_palette_offset, oam_offset, obj_window) = match engine {
        DisplayEngine::Main => (0x000, 0x200, 0x000, VramWindow::MainObj),
        DisplayEngine::Sub => (0x400, 0x600, 0x400, VramWindow::SubObj),
    };
    let bg_palette = read_palette(memory.palette_ram, bg_palette_offset);
    let obj_palette = read_palette(memory.palette_ram, obj_palette_offset);
    let palettes = ComposePalettes {
        background: &bg_palette,
        objects: &obj_palette,
    };

    let mosaic = MosaicRegisters::from_register(read_u16(registers, REG_MOSAIC));
    let mut warnings = Vec::new();
    let mut backgrounds = Vec::new();
    backgrounds
        .try_reserve_exact(4)
        .map_err(|_| Hardware2dError::InvalidSnapshot {
            name: "BG layer allocation",
            actual: 0,
            expected: 4,
        })?;

    for bg_index in 0..4_u8 {
        let bgcnt = read_u16(registers, REG_BG0CNT + usize::from(bg_index) * 2);
        let scroll_offset = REG_BG0HOFS + usize::from(bg_index) * 4;
        let hofs = read_u16(registers, scroll_offset);
        let vofs = read_u16(registers, scroll_offset + 2);
        let Some(bg_registers) = display.background(bg_index, bgcnt, hofs, vofs) else {
            continue;
        };

        let mut rendered = match bg_registers.kind {
            BackgroundKind::Disabled => continue,
            BackgroundKind::ThreeD => {
                let Some(frame) = bg0_3d.filter(|_| engine == DisplayEngine::Main && bg_index == 0)
                else {
                    warnings.push(Hardware2dWarning::ThreeDimensionalBgOmitted { bg_index });
                    continue;
                };
                RenderedBackground {
                    bg_index,
                    priority: bg_registers.priority,
                    width: frame.width(),
                    height: frame.height(),
                    rgba: frame.color().to_vec(),
                }
            }
            BackgroundKind::Unsupported => {
                warnings.push(Hardware2dWarning::UnsupportedBgOmitted { bg_index });
                continue;
            }
            BackgroundKind::LargeBitmap => {
                warnings.push(Hardware2dWarning::LargeBitmapBgOmitted { bg_index });
                continue;
            }
            BackgroundKind::Text => {
                render_text_background(vram, display, bg_index, bgcnt, hofs, vofs, &bg_palette)?
            }
            BackgroundKind::Affine => {
                let transform = read_affine_transform(registers, bg_index);
                render_affine_background(vram, display, bg_index, bgcnt, transform, &bg_palette)?
            }
            BackgroundKind::Extended => {
                let transform = read_affine_transform(registers, bg_index);
                if bgcnt & (1 << 7) != 0 {
                    render_bitmap_background(
                        vram,
                        display,
                        bg_index,
                        bgcnt,
                        transform,
                        &bg_palette,
                    )?
                } else {
                    render_extended_affine_background(
                        vram,
                        display,
                        bg_index,
                        bgcnt,
                        transform,
                        &bg_palette,
                    )?
                }
            }
        };

        if bg_registers.mosaic {
            rendered.rgba = mosaic
                .background()
                .apply_rgba(DS_SCREEN_WIDTH, DS_SCREEN_HEIGHT, &rendered.rgba)
                .map_err(|_| Hardware2dError::InvalidSnapshot {
                    name: "BG mosaic raster",
                    actual: rendered.rgba.len(),
                    expected: (DS_SCREEN_WIDTH * DS_SCREEN_HEIGHT) as usize,
                })?;
        }
        backgrounds.push(rendered);
    }

    let object_result = if display.object_enabled() {
        let oam = &memory.oam[oam_offset..oam_offset + DS_DISPLAY_ENGINE_OAM_BYTES];
        if display.raw() & (1 << 31) != 0 && has_active_8bpp_object(oam) {
            warnings.push(Hardware2dWarning::ExtendedObjectPaletteOmitted);
            None
        } else {
            let mut object_tiles = vec![0_u8; obj_window.size()];
            vram.read_window(obj_window, 0, &mut object_tiles)?;
            let mapping = if display.object_mapping_1d() {
                ObjMapping::OneDimensional {
                    boundary_shift: display.object_boundary_shift(),
                }
            } else {
                ObjMapping::TwoDimensional
            };
            let layer = ObjLayer::new(oam, &object_tiles, mapping)?;
            match layer.render_frame_with_mosaic(
                DS_SCREEN_WIDTH,
                DS_SCREEN_HEIGHT,
                mosaic.objects(),
            ) {
                Ok(result) => Some(result),
                Err(error @ ObjError::ModeUnsupported(_)) => {
                    warnings.push(Hardware2dWarning::ObjectLayerOmitted(error));
                    None
                }
                Err(error) => return Err(Hardware2dError::Object(error)),
            }
        }
    } else {
        None
    };

    let zero_window_mask = vec![0_u8; (DS_SCREEN_WIDTH * DS_SCREEN_HEIGHT) as usize];
    let obj_window_mask = object_result
        .as_ref()
        .map(|result| result.obj_window_mask.as_slice())
        .unwrap_or(zero_window_mask.as_slice());
    let winin = read_u16(registers, REG_WININ);
    let winout = read_u16(registers, REG_WININ + 2);
    let win0 = decode_rect_window(
        display.window0_enabled(),
        read_u16(registers, REG_WIN0H),
        read_u16(registers, REG_WIN0H + 4),
        winin as u8,
    );
    let win1 = decode_rect_window(
        display.window1_enabled(),
        read_u16(registers, REG_WIN0H + 2),
        read_u16(registers, REG_WIN0H + 6),
        (winin >> 8) as u8,
    );
    let object_window = if display.object_window_enabled() {
        Some(ObjWindowMask {
            pixels: obj_window_mask,
            width: DS_SCREEN_WIDTH,
            height: DS_SCREEN_HEIGHT,
            layers: (winout >> 8) as u8,
        })
    } else {
        None
    };
    let windows = WindowSystem::new(
        DS_SCREEN_WIDTH,
        DS_SCREEN_HEIGHT,
        win0,
        win1,
        object_window,
        winout as u8,
    )?;

    let rgba_backgrounds = backgrounds
        .iter()
        .map(|background| RgbaBgInput {
            pixels: background.rgba.as_slice(),
            priority: background.priority,
            bg_index: background.bg_index,
        })
        .collect::<Vec<_>>();
    let scene = RgbaComposeScene {
        indexed_bgs: &[],
        rgba_bgs: &rgba_backgrounds,
        objects: object_result
            .as_ref()
            .map(|result| result.pixels.as_slice()),
        palettes,
    };

    let effect = read_color_effect(registers)?;
    let mut pixels = if let Some(effect) = effect {
        compose_rgba_with_windows_and_effects(
            DS_SCREEN_WIDTH,
            DS_SCREEN_HEIGHT,
            scene,
            &windows,
            effect,
        )?
    } else {
        compose_rgba_with_windows(DS_SCREEN_WIDTH, DS_SCREEN_HEIGHT, scene, &windows)?
    };

    apply_master_brightness(&mut pixels, read_u16(registers, REG_MASTER_BRIGHT));
    Ok(Hardware2dFrame {
        width: DS_SCREEN_WIDTH,
        height: DS_SCREEN_HEIGHT,
        pixels,
        warnings,
    })
}

/// Renderer 2D com armazenamento de VRAM persistente entre quadros.
///
/// Manter o mapa físico vivo evita recriar a tabela de páginas e os slots de
/// textura/paleta a cada frame. O chamador continua responsável por fornecer
/// snapshots coerentes do mesmo limite de VBlank.
#[derive(Debug, Clone)]
pub struct Hardware2dRenderer {
    vram: Vram,
}

impl Default for Hardware2dRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl Hardware2dRenderer {
    /// Cria o renderer com VRAM e mapas inicialmente zerados.
    #[must_use]
    pub fn new() -> Self {
        Self { vram: Vram::new() }
    }

    /// Sincroniza a VRAM e compõe ambos os engines no mesmo snapshot lógico.
    ///
    /// O engine principal alimenta a tela superior; o secundário alimenta a
    /// tela inferior. O layout final pode manter as duas telas ou selecionar
    /// uma delas.
    pub fn render_pair(
        &mut self,
        memory: &Hardware2dMemory<'_>,
        layout: PresentationLayout,
    ) -> Result<Hardware2dPairFrame, Hardware2dError> {
        self.render_pair_with_main_3d(memory, layout, None)
    }

    /// Renderiza ambos os engines, usando um framebuffer opcional para BG0 3D.
    ///
    /// O frame 3D já deve ter sido rasterizado no tamanho nativo de 256×192.
    /// Ele é composto com BG1–BG3 e OBJ do engine principal pelos registradores
    /// de prioridade/windows/blend de Platinum.
    pub fn render_pair_with_main_3d(
        &mut self,
        memory: &Hardware2dMemory<'_>,
        layout: PresentationLayout,
        main_bg0_3d: Option<&G3dFrameBuffer>,
    ) -> Result<Hardware2dPairFrame, Hardware2dError> {
        validate_display_snapshot(memory)?;
        if memory.vram_physical_bytes.len() != VRAM_TOTAL_SIZE {
            return Err(Hardware2dError::InvalidSnapshot {
                name: "physical VRAM",
                actual: memory.vram_physical_bytes.len(),
                expected: VRAM_TOTAL_SIZE,
            });
        }

        self.vram
            .sync_physical_snapshot(memory.vram_physical_bytes, memory.vram_bank_controls)?;
        let main =
            render_display_engine_with_3d(&self.vram, memory, DisplayEngine::Main, main_bg0_3d)?;
        let sub = render_display_engine(&self.vram, memory, DisplayEngine::Sub)?;
        let presented = compose_presented_frame(&main.pixels, &sub.pixels, layout)?;
        Ok(Hardware2dPairFrame {
            main,
            sub,
            presented,
        })
    }

    /// Renderiza somente o engine principal a partir do último snapshot sincronizado.
    pub fn render_main(
        &self,
        memory: &Hardware2dMemory<'_>,
    ) -> Result<Hardware2dFrame, Hardware2dError> {
        render_display_engine(&self.vram, memory, DisplayEngine::Main)
    }

    /// Renderiza somente o engine principal com uma saída 3D pré-rasterizada.
    pub fn render_main_with_3d(
        &self,
        memory: &Hardware2dMemory<'_>,
        bg0_3d: Option<&G3dFrameBuffer>,
    ) -> Result<Hardware2dFrame, Hardware2dError> {
        render_display_engine_with_3d(&self.vram, memory, DisplayEngine::Main, bg0_3d)
    }

    /// Renderiza somente o engine secundário a partir do último snapshot sincronizado.
    pub fn render_sub(
        &self,
        memory: &Hardware2dMemory<'_>,
    ) -> Result<Hardware2dFrame, Hardware2dError> {
        render_display_engine(&self.vram, memory, DisplayEngine::Sub)
    }

    /// Geração do mapa/dados VRAM atualmente mantido pelo renderer.
    #[must_use]
    pub const fn vram_generation(&self) -> u64 {
        self.vram.generation()
    }
}

/// Atalho stateless para testes e ferramentas. O loop de frames deve manter
/// uma instância de Hardware2dRenderer e chamar render_pair repetidamente.
pub fn render_display_pair(
    memory: &Hardware2dMemory<'_>,
    layout: PresentationLayout,
) -> Result<Hardware2dPairFrame, Hardware2dError> {
    Hardware2dRenderer::new().render_pair(memory, layout)
}

fn validate_display_snapshot(memory: &Hardware2dMemory<'_>) -> Result<(), Hardware2dError> {
    for (name, actual, expected) in [
        (
            "main display registers",
            memory.main_registers.len(),
            DS_DISPLAY_REGISTER_BYTES,
        ),
        (
            "sub display registers",
            memory.sub_registers.len(),
            DS_DISPLAY_REGISTER_BYTES,
        ),
        (
            "palette RAM",
            memory.palette_ram.len(),
            DS_DISPLAY_PALETTE_BYTES,
        ),
        ("OAM", memory.oam.len(), DS_DISPLAY_OAM_BYTES),
    ] {
        if actual != expected {
            return Err(Hardware2dError::InvalidSnapshot {
                name,
                actual,
                expected,
            });
        }
    }
    Ok(())
}

fn registers_for_engine<'a>(memory: &'a Hardware2dMemory<'_>, engine: DisplayEngine) -> &'a [u8] {
    match engine {
        DisplayEngine::Main => memory.main_registers,
        DisplayEngine::Sub => memory.sub_registers,
    }
}

fn read_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn read_palette(bytes: &[u8], base: usize) -> Vec<u16> {
    (0..256)
        .map(|index| read_u16(bytes, base + index * 2) & 0x7FFF)
        .collect()
}

fn read_affine_transform(registers: &[u8], bg_index: u8) -> AffineBgTransform {
    let base = REG_BG2PA + usize::from(bg_index - 2) * 0x10;
    AffineBgTransform::from_registers(
        read_u16(registers, base) as i16,
        read_u16(registers, base + 2) as i16,
        read_u16(registers, base + 4) as i16,
        read_u16(registers, base + 6) as i16,
        read_u32(registers, base + 8),
        read_u32(registers, base + 12),
    )
}

fn decode_rect_window(enabled: bool, horizontal: u16, vertical: u16, layers: u8) -> RectWindow {
    if !enabled {
        return RectWindow::disabled();
    }
    RectWindow::new(
        u32::from(horizontal >> 8),
        u32::from(horizontal & 0xFF),
        u32::from(vertical >> 8),
        u32::from(vertical & 0xFF),
        layers,
    )
}

fn read_color_effect(registers: &[u8]) -> Result<Option<ColorEffectConfig>, Hardware2dError> {
    let bldcnt = read_u16(registers, REG_BLDCNT);
    let mode = (bldcnt >> 6) & 3;
    if mode == 0 {
        return Ok(None);
    }
    let first_targets = (bldcnt & 0x3F) as u8;
    let second_targets = ((bldcnt >> 8) & 0x3F) as u8;
    let effect_mode = match mode {
        1 => {
            let alpha = read_u16(registers, REG_BLDALPHA);
            ColorEffectMode::AlphaBlend {
                eva: (alpha & 0x1F).min(16) as u8,
                evb: ((alpha >> 8) & 0x1F).min(16) as u8,
            }
        }
        2 => ColorEffectMode::Brighten {
            evy: (read_u16(registers, REG_BLDY) & 0x1F).min(16) as u8,
        },
        _ => ColorEffectMode::Darken {
            evy: (read_u16(registers, REG_BLDY) & 0x1F).min(16) as u8,
        },
    };
    Ok(Some(ColorEffectConfig::new(
        effect_mode,
        first_targets,
        second_targets,
    )?))
}

fn has_active_8bpp_object(oam: &[u8]) -> bool {
    for index in 0..128 {
        let offset = index * 8;
        let attr0 = read_u16(oam, offset);
        let affine = attr0 & 0x0100 != 0;
        let disabled = !affine && attr0 & 0x0200 != 0;
        if !disabled && attr0 & 0x2000 != 0 {
            return true;
        }
    }
    false
}

fn apply_master_brightness(pixels: &mut [[u8; 4]], register: u16) {
    let mode = (register >> 14) & 3;
    let coefficient = (register & 0x1F).min(16) as u8;
    if mode == 0 || mode == 3 || coefficient == 0 {
        return;
    }
    for pixel in pixels {
        let color = rgba_to_bgr555(*pixel);
        let adjusted = if mode == 1 {
            brighten_bgr555(color, coefficient)
        } else {
            darken_bgr555(color, coefficient)
        };
        let mut rgba = bgr555_to_rgba(adjusted);
        rgba[3] = pixel[3];
        *pixel = rgba;
    }
}

fn rgba_to_bgr555(pixel: [u8; 4]) -> u16 {
    let red = ((u16::from(pixel[0]) * 31 + 127) / 255) & 0x1F;
    let green = ((u16::from(pixel[1]) * 31 + 127) / 255) & 0x1F;
    let blue = ((u16::from(pixel[2]) * 31 + 127) / 255) & 0x1F;
    red | (green << 5) | (blue << 10)
}

fn solid_frame(color: [u8; 4], warnings: Vec<Hardware2dWarning>) -> Hardware2dFrame {
    Hardware2dFrame {
        width: DS_SCREEN_WIDTH,
        height: DS_SCREEN_HEIGHT,
        pixels: vec![color; (DS_SCREEN_WIDTH * DS_SCREEN_HEIGHT) as usize],
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DS_DISPLAY_OAM_BYTES, DS_DISPLAY_PALETTE_BYTES, DS_DISPLAY_REGISTER_BYTES,
        Hardware2dMemory, REG_BG0CNT, REG_DISPCNT, render_display_engine, render_display_pair,
    };
    use crate::display::DisplayEngine;
    use crate::present::{PresentationLayout, ScreenArrangement};
    use crate::vram::VRAM_TOTAL_SIZE;

    #[test]
    fn composes_a_text_background_from_register_palette_oam_and_vram_snapshots() {
        let mut main_registers = vec![0_u8; DS_DISPLAY_REGISTER_BYTES];
        let sub_registers = vec![0_u8; DS_DISPLAY_REGISTER_BYTES];
        let mut palette_ram = vec![0_u8; DS_DISPLAY_PALETTE_BYTES];
        let oam = vec![0_u8; DS_DISPLAY_OAM_BYTES];
        let mut physical_vram = vec![0_u8; VRAM_TOTAL_SIZE];
        let mut controls = [0_u8; 9];

        main_registers[REG_DISPCNT..REG_DISPCNT + 4]
            .copy_from_slice(&0x0001_0100_u32.to_le_bytes());
        main_registers[REG_BG0CNT..REG_BG0CNT + 2].copy_from_slice(&0_u16.to_le_bytes());
        palette_ram[2..4].copy_from_slice(&0x001F_u16.to_le_bytes());

        physical_vram[0..2].copy_from_slice(&1_u16.to_le_bytes());
        physical_vram[32..64].fill(0x11);
        controls[0] = 0x81;

        let memory = Hardware2dMemory {
            main_registers: &main_registers,
            sub_registers: &sub_registers,
            palette_ram: &palette_ram,
            oam: &oam,
            vram_physical_bytes: &physical_vram,
            vram_bank_controls: controls,
        };
        let mut vram = crate::vram::Vram::new();
        vram.sync_physical_snapshot(&physical_vram, controls)
            .unwrap();
        let frame = render_display_engine(&vram, &memory, DisplayEngine::Main).unwrap();

        assert_eq!(frame.width, 256);
        assert_eq!(frame.height, 192);
        assert_eq!(frame.pixels[0], [255, 0, 0, 255]);
        assert!(frame.warnings.is_empty());
    }

    #[test]
    fn bg0_three_dimensional_frame_is_composed_with_2d_backgrounds() {
        use super::render_display_engine_with_3d;
        use crate::g3d::G3dFrameBuffer;

        let mut main_registers = vec![0_u8; DS_DISPLAY_REGISTER_BYTES];
        let sub_registers = vec![0_u8; DS_DISPLAY_REGISTER_BYTES];
        let palette_ram = vec![0_u8; DS_DISPLAY_PALETTE_BYTES];
        let oam = vec![0_u8; DS_DISPLAY_OAM_BYTES];
        let physical_vram = vec![0_u8; VRAM_TOTAL_SIZE];
        let controls = [0_u8; 9];

        // Graphics mode, BG0 enabled and the 3D BG0 flag.
        main_registers[REG_DISPCNT..REG_DISPCNT + 4]
            .copy_from_slice(&0x0001_0108_u32.to_le_bytes());
        let memory = Hardware2dMemory {
            main_registers: &main_registers,
            sub_registers: &sub_registers,
            palette_ram: &palette_ram,
            oam: &oam,
            vram_physical_bytes: &physical_vram,
            vram_bank_controls: controls,
        };
        let mut vram = crate::vram::Vram::new();
        vram.sync_physical_snapshot(&physical_vram, controls)
            .unwrap();
        let mut bg0 = G3dFrameBuffer::new(256, 192).unwrap();
        bg0.clear([24, 64, 112, 255], u32::MAX);

        let frame =
            render_display_engine_with_3d(&vram, &memory, DisplayEngine::Main, Some(&bg0)).unwrap();

        assert_eq!(frame.pixels[0], [24, 64, 112, 255]);
        assert!(
            !frame
                .warnings
                .contains(&super::Hardware2dWarning::ThreeDimensionalBgOmitted { bg_index: 0 })
        );
    }

    #[test]
    fn higher_priority_2d_background_is_composed_over_bg0_3d() {
        use super::render_display_engine_with_3d;
        use crate::g3d::G3dFrameBuffer;

        let mut main_registers = vec![0_u8; DS_DISPLAY_REGISTER_BYTES];
        let sub_registers = vec![0_u8; DS_DISPLAY_REGISTER_BYTES];
        let mut palette_ram = vec![0_u8; DS_DISPLAY_PALETTE_BYTES];
        let oam = vec![0_u8; DS_DISPLAY_OAM_BYTES];
        let mut physical_vram = vec![0_u8; VRAM_TOTAL_SIZE];
        let mut controls = [0_u8; 9];

        // BG0 e BG1 ativos; BG0 usa 3D, BG1 tem prioridade 0 e BG0 prioridade 1.
        main_registers[REG_DISPCNT..REG_DISPCNT + 4]
            .copy_from_slice(&0x0001_0308_u32.to_le_bytes());
        main_registers[REG_BG0CNT..REG_BG0CNT + 2].copy_from_slice(&1_u16.to_le_bytes());
        main_registers[REG_BG0CNT + 2..REG_BG0CNT + 4].copy_from_slice(&0_u16.to_le_bytes());
        palette_ram[2..4].copy_from_slice(&0x001F_u16.to_le_bytes());

        physical_vram[0..2].copy_from_slice(&1_u16.to_le_bytes());
        physical_vram[32..64].fill(0x11);
        controls[0] = 0x81;

        let memory = Hardware2dMemory {
            main_registers: &main_registers,
            sub_registers: &sub_registers,
            palette_ram: &palette_ram,
            oam: &oam,
            vram_physical_bytes: &physical_vram,
            vram_bank_controls: controls,
        };
        let mut vram = crate::vram::Vram::new();
        vram.sync_physical_snapshot(&physical_vram, controls)
            .unwrap();
        let mut bg0 = G3dFrameBuffer::new(256, 192).unwrap();
        bg0.clear([24, 64, 112, 255], u32::MAX);

        let frame =
            render_display_engine_with_3d(&vram, &memory, DisplayEngine::Main, Some(&bg0)).unwrap();

        // BG1 usa a paleta vermelha e deve aparecer acima do BG0 3D azul.
        assert_eq!(frame.pixels[0], [255, 0, 0, 255]);
    }

    #[test]
    fn bg0_three_dimensional_frame_must_use_native_ds_dimensions() {
        use super::{Hardware2dError, render_display_engine_with_3d};
        use crate::g3d::G3dFrameBuffer;

        let main_registers = vec![0_u8; DS_DISPLAY_REGISTER_BYTES];
        let sub_registers = vec![0_u8; DS_DISPLAY_REGISTER_BYTES];
        let palette_ram = vec![0_u8; DS_DISPLAY_PALETTE_BYTES];
        let oam = vec![0_u8; DS_DISPLAY_OAM_BYTES];
        let physical_vram = vec![0_u8; VRAM_TOTAL_SIZE];
        let memory = Hardware2dMemory {
            main_registers: &main_registers,
            sub_registers: &sub_registers,
            palette_ram: &palette_ram,
            oam: &oam,
            vram_physical_bytes: &physical_vram,
            vram_bank_controls: [0; 9],
        };
        let mut vram = crate::vram::Vram::new();
        vram.sync_physical_snapshot(&physical_vram, [0; 9]).unwrap();
        let bg0 = G3dFrameBuffer::new(128, 96).unwrap();

        assert!(matches!(
            render_display_engine_with_3d(&vram, &memory, DisplayEngine::Main, Some(&bg0),),
            Err(Hardware2dError::InvalidThreeDimensionalFrame {
                width: 128,
                height: 96,
            })
        ));
    }

    #[test]
    fn render_pair_composes_both_screens_into_the_default_dual_layout() {
        let main_registers = vec![0_u8; DS_DISPLAY_REGISTER_BYTES];
        let sub_registers = vec![0_u8; DS_DISPLAY_REGISTER_BYTES];
        let palette_ram = vec![0_u8; DS_DISPLAY_PALETTE_BYTES];
        let oam = vec![0_u8; DS_DISPLAY_OAM_BYTES];
        let physical_vram = vec![0_u8; VRAM_TOTAL_SIZE];
        let memory = Hardware2dMemory {
            main_registers: &main_registers,
            sub_registers: &sub_registers,
            palette_ram: &palette_ram,
            oam: &oam,
            vram_physical_bytes: &physical_vram,
            vram_bank_controls: [0; 9],
        };

        let pair = render_display_pair(
            &memory,
            PresentationLayout::Dual {
                arrangement: ScreenArrangement::Stacked,
                gap: 0,
                swap_screens: false,
            },
        )
        .unwrap();

        assert_eq!((pair.presented.width, pair.presented.height), (256, 384));
        assert_eq!(pair.main.pixels.len(), 256 * 192);
        assert_eq!(pair.sub.pixels.len(), 256 * 192);
    }

    #[test]
    fn rejects_partial_or_malformed_memory_snapshots() {
        let main_registers = vec![0_u8; DS_DISPLAY_REGISTER_BYTES - 1];
        let sub_registers = vec![0_u8; DS_DISPLAY_REGISTER_BYTES];
        let palette_ram = vec![0_u8; DS_DISPLAY_PALETTE_BYTES];
        let oam = vec![0_u8; DS_DISPLAY_OAM_BYTES];
        let physical_vram = vec![0_u8; VRAM_TOTAL_SIZE];
        let memory = Hardware2dMemory {
            main_registers: &main_registers,
            sub_registers: &sub_registers,
            palette_ram: &palette_ram,
            oam: &oam,
            vram_physical_bytes: &physical_vram,
            vram_bank_controls: [0; 9],
        };

        assert!(render_display_pair(&memory, PresentationLayout::default()).is_err());
    }

    #[test]
    fn master_brightness_register_changes_final_3d_frame_and_preserves_alpha() {
        use super::{REG_DISPCNT, REG_MASTER_BRIGHT, render_display_engine_with_3d};
        use crate::g3d::G3dFrameBuffer;

        fn render_pixel(master_brightness: u16) -> [u8; 4] {
            let mut main_registers = vec![0_u8; DS_DISPLAY_REGISTER_BYTES];
            main_registers[REG_DISPCNT..REG_DISPCNT + 4]
                .copy_from_slice(&0x0001_0108_u32.to_le_bytes());
            main_registers[REG_MASTER_BRIGHT..REG_MASTER_BRIGHT + 2]
                .copy_from_slice(&master_brightness.to_le_bytes());

            let sub_registers = vec![0_u8; DS_DISPLAY_REGISTER_BYTES];
            let palette_ram = vec![0_u8; DS_DISPLAY_PALETTE_BYTES];
            let oam = vec![0_u8; DS_DISPLAY_OAM_BYTES];
            let physical_vram = vec![0_u8; VRAM_TOTAL_SIZE];
            let controls = [0_u8; 9];
            let memory = Hardware2dMemory {
                main_registers: &main_registers,
                sub_registers: &sub_registers,
                palette_ram: &palette_ram,
                oam: &oam,
                vram_physical_bytes: &physical_vram,
                vram_bank_controls: controls,
            };

            let mut vram = crate::vram::Vram::new();
            vram.sync_physical_snapshot(&physical_vram, controls).unwrap();
            let mut bg0 = G3dFrameBuffer::new(256, 192).unwrap();
            bg0.clear([24, 64, 112, 73], u32::MAX);

            render_display_engine_with_3d(
                &vram,
                &memory,
                DisplayEngine::Main,
                Some(&bg0),
            )
            .unwrap()
            .pixels[0]
        }

        assert_eq!(render_pixel(0x8010), [0, 0, 0, 73]);
        assert_eq!(render_pixel(0x4010), [255, 255, 255, 73]);
    }

}
