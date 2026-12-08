//! Pipeline de quadro 2D que conecta snapshots guest ao renderer DS.
//!
//! Esta camada é a fronteira entre os serviços de memória do DS e o renderer
//! independente de plataforma. Ela captura os bytes físicos A-I e os
//! registradores de vídeo uma vez por quadro, rasteriza BG/OBJ, compõe as duas
//! telas e produz um canvas pronto para o presenter host.
//!
//! O BG0 3D e modos de display ainda não implementados são reportados como
//! pendências explícitas; nunca são substituídos por conteúdo fictício.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use arkeon_ds_services::display_memory::DsDisplayMemorySnapshot;
use arkeon_ds_services::vram_memory::DsVramMemorySnapshot;
use arkeon_renderer::affine_bg::AffineBgTransform;
use arkeon_renderer::background_builder::{
    BackgroundBuildError, RenderedBackground, render_affine_background, render_bitmap_background,
    render_extended_affine_background, render_text_background,
};
use arkeon_renderer::color_effects::{ColorEffectConfig, ColorEffectMode};
use arkeon_renderer::compose::{
    ComposeError, ComposePalettes, RgbaBgInput, RgbaComposeScene,
    compose_rgba_with_windows_and_effects,
};
use arkeon_renderer::display::{
    BackgroundKind, DisplayControl, DisplayEngine, DisplayMode, ObjectRegisters,
};
use arkeon_renderer::mosaic::{MosaicError, MosaicRegisters};
use arkeon_renderer::obj::{ObjError, ObjLayer, ObjMapping, ObjRenderResult};
use arkeon_renderer::present::{
    DS_SCREEN_HEIGHT, DS_SCREEN_WIDTH, PresentationError, PresentationLayout, PresentedFrame,
    compose_presented_frame,
};
use arkeon_renderer::vram::{Vram, VramError, VramWindow};
use arkeon_renderer::windows::{ObjWindowMask, RectWindow, WindowError, WindowSystem};

const DISPCNT: usize = 0x00;
const BG0CNT: usize = 0x08;
const BG0HOFS: usize = 0x10;
const BG2PA: usize = 0x20;
const BG3PA: usize = 0x30;
const WIN0H: usize = 0x40;
const WIN1H: usize = 0x42;
const WIN0V: usize = 0x44;
const WIN1V: usize = 0x46;
const WININ: usize = 0x48;
const WINOUT: usize = 0x4A;
const MOSAIC: usize = 0x4C;
const BLDCNT: usize = 0x50;
const BLDALPHA: usize = 0x52;
const BLDY: usize = 0x54;

const PALETTE_BYTES_PER_ENGINE: usize = 0x400;
const OAM_BYTES_PER_ENGINE: usize = 0x400;
const MAIN_OBJ_VRAM_BYTES: usize = 0x40000;
const SUB_OBJ_VRAM_BYTES: usize = 0x20000;

/// Motivo pelo qual uma camada ou modo ainda não pode ser desenhado pelo pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingDisplayFeatureKind {
    /// O plano BG0 3D aguarda a integração do executor GX.
    ThreeDBackground,
    /// O modo large bitmap ainda não possui construtor integrado.
    LargeBitmapBackground,
    /// O BG mode selecionou uma combinação ainda não suportada.
    UnsupportedBackground(BackgroundKind),
    /// O engine usa uma saída direta de VRAM que ainda não foi integrada.
    VramDisplayMode,
    /// O engine usa uma saída direta de memória principal ainda não integrada.
    MainMemoryDisplayMode,
}

/// Recurso que foi identificado no estado DS, mas não foi rasterizado nesta etapa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingDisplayFeature {
    /// Engine que solicitou o recurso.
    pub engine: DisplayEngine,
    /// Índice BG, quando a pendência pertence a uma camada.
    pub bg_index: Option<u8>,
    /// Motivo da pendência.
    pub kind: PendingDisplayFeatureKind,
}

/// Evidências de origem do quadro e lista de recursos ainda não conectados.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplayPipelineReport {
    /// Geração dos bancos físicos/VRAMCNT usada no quadro.
    pub vram_generation: u64,
    /// Geração de DISPCNT, BG registers, palette RAM e OAM usada no quadro.
    pub display_generation: u64,
    /// Recursos reconhecidos mas não renderizados.
    pub pending_features: Vec<PendingDisplayFeature>,
}

/// Resultado do pipeline: framebuffers nativos e canvas de apresentação.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedDsFrame {
    /// Framebuffer da tela superior (Main Engine), 256×192 RGBA8.
    pub top: Vec<[u8; 4]>,
    /// Framebuffer da tela inferior (Sub Engine), 256×192 RGBA8.
    pub bottom: Vec<[u8; 4]>,
    /// Canvas dual/single pronto para conversão em GpuUploadFrame.
    pub presented: PresentedFrame,
    /// Gerações de memória e recursos ainda pendentes neste quadro.
    pub report: DisplayPipelineReport,
}

/// Falhas ao conectar memória guest, rasterizadores e compositor 2D.
#[derive(Debug)]
pub enum DisplayPipelineError {
    /// Snapshot físico VRAM inválido ou leitura de janela/slot fora dos limites.
    Vram(VramError),
    /// Um rasterizador BG não conseguiu ler ou interpretar seus dados.
    Background(BackgroundBuildError),
    /// O rasterizador OBJ recusou OAM, mapeamento ou atributo.
    Object(ObjError),
    /// O compositor rejeitou uma camada ou configuração de composição.
    Composition(ComposeError),
    /// A configuração de janelas não corresponde ao framebuffer.
    Windows(WindowError),
    /// A aplicação de mosaico falhou.
    Mosaic(MosaicError),
    /// A montagem do canvas dual/single falhou.
    Presentation(PresentationError),
}

impl Display for DisplayPipelineError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Vram(error) => write!(formatter, "pipeline 2D / VRAM: {error}"),
            Self::Background(error) => write!(formatter, "pipeline 2D / BG: {error}"),
            Self::Object(error) => write!(formatter, "pipeline 2D / OBJ: {error}"),
            Self::Composition(error) => write!(formatter, "pipeline 2D / composição: {error}"),
            Self::Windows(error) => write!(formatter, "pipeline 2D / janelas: {error}"),
            Self::Mosaic(error) => write!(formatter, "pipeline 2D / mosaico: {error}"),
            Self::Presentation(error) => write!(formatter, "pipeline 2D / apresentação: {error}"),
        }
    }
}

impl Error for DisplayPipelineError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Vram(error) => Some(error),
            Self::Background(error) => Some(error),
            Self::Object(error) => Some(error),
            Self::Composition(error) => Some(error),
            Self::Windows(error) => Some(error),
            Self::Mosaic(error) => Some(error),
            Self::Presentation(error) => Some(error),
        }
    }
}

impl From<VramError> for DisplayPipelineError {
    fn from(error: VramError) -> Self {
        Self::Vram(error)
    }
}
impl From<BackgroundBuildError> for DisplayPipelineError {
    fn from(error: BackgroundBuildError) -> Self {
        Self::Background(error)
    }
}
impl From<ObjError> for DisplayPipelineError {
    fn from(error: ObjError) -> Self {
        Self::Object(error)
    }
}
impl From<ComposeError> for DisplayPipelineError {
    fn from(error: ComposeError) -> Self {
        Self::Composition(error)
    }
}
impl From<WindowError> for DisplayPipelineError {
    fn from(error: WindowError) -> Self {
        Self::Windows(error)
    }
}
impl From<MosaicError> for DisplayPipelineError {
    fn from(error: MosaicError) -> Self {
        Self::Mosaic(error)
    }
}
impl From<PresentationError> for DisplayPipelineError {
    fn from(error: PresentationError) -> Self {
        Self::Presentation(error)
    }
}

/// Renderiza um quadro completo a partir dos snapshots dos serviços DS.
///
/// O snapshot VRAM é sincronizado uma única vez. Cada engine recebe seu
/// DISPCNT, BG registers, paletas e OAM correspondentes; os resultados são
/// compostos e montados no layout solicitado.
///
/// # Errors
///
/// Retorna erro se VRAM, qualquer rasterizador, compositor, janelas ou canvas
/// receber dados incompatíveis. Camadas GX e modos de display ainda ausentes
/// são registrados em `report.pending_features`.
/// Pipeline persistente do compositor 2D DS.
///
/// Mantém os mapas VRAM entre quadros: quando apenas os bytes mudam, a
/// sincronização atualiza a memória sem reconstruir o mapeamento dos bancos.
/// Deve existir uma instância por sessão de jogo/renderização.
pub struct Ds2dFramePipeline {
    vram: Vram,
}

impl Default for Ds2dFramePipeline {
    fn default() -> Self {
        Self::new()
    }
}

impl Ds2dFramePipeline {
    /// Cria um pipeline com memória VRAM e mapas inicialmente vazios.
    #[must_use]
    pub fn new() -> Self {
        Self { vram: Vram::new() }
    }

    /// Renderiza um quadro a partir dos snapshots atuais dos serviços DS.
    ///
    /// O mapeamento de VRAM é mantido entre chamadas, enquanto o estado de
    /// registradores, paletas e OAM é consumido do snapshot do quadro atual.
    pub fn render_frame(
        &mut self,
        vram_snapshot: &DsVramMemorySnapshot,
        display_snapshot: &DsDisplayMemorySnapshot,
        layout: PresentationLayout,
    ) -> Result<RenderedDsFrame, DisplayPipelineError> {
        self.vram.sync_physical_snapshot(
            vram_snapshot.physical_bytes(),
            vram_snapshot.bank_controls(),
        )?;

        let mut pending_features = Vec::new();
        let top = render_engine(
            &self.vram,
            display_snapshot,
            DisplayEngine::Main,
            &mut pending_features,
        )?;
        let bottom = render_engine(
            &self.vram,
            display_snapshot,
            DisplayEngine::Sub,
            &mut pending_features,
        )?;
        let presented = compose_presented_frame(&top, &bottom, layout)?;

        Ok(RenderedDsFrame {
            top,
            bottom,
            presented,
            report: DisplayPipelineReport {
                vram_generation: vram_snapshot.generation(),
                display_generation: display_snapshot.generation(),
                pending_features,
            },
        })
    }

    /// Captura os snapshots da sessão e renderiza o quadro em uma única chamada.
    pub fn render_guest_memory(
        &mut self,
        session: &crate::guest_memory::GuestMemorySession,
        layout: PresentationLayout,
    ) -> Result<RenderedDsFrame, DisplayPipelineError> {
        let vram_snapshot = session.vram_memory_snapshot();
        let display_snapshot = session.display_memory_snapshot();
        self.render_frame(&vram_snapshot, &display_snapshot, layout)
    }

    /// Geração do mapa VRAM atualmente sincronizado ao pipeline.
    #[must_use]
    pub const fn vram_generation(&self) -> u64 {
        self.vram.generation()
    }
}

/// Atalho de quadro único. Sessões contínuas devem manter um
/// `Ds2dFramePipeline` e reutilizá-lo a cada VBlank.
pub fn render_ds_frame(
    vram_snapshot: &DsVramMemorySnapshot,
    display_snapshot: &DsDisplayMemorySnapshot,
    layout: PresentationLayout,
) -> Result<RenderedDsFrame, DisplayPipelineError> {
    Ds2dFramePipeline::new().render_frame(vram_snapshot, display_snapshot, layout)
}

fn render_engine(
    vram: &Vram,
    snapshot: &DsDisplayMemorySnapshot,
    engine: DisplayEngine,
    pending: &mut Vec<PendingDisplayFeature>,
) -> Result<Vec<[u8; 4]>, DisplayPipelineError> {
    let registers = match engine {
        DisplayEngine::Main => snapshot.main_registers(),
        DisplayEngine::Sub => snapshot.sub_registers(),
    };
    let display = DisplayControl::new(engine, read_u32(registers, DISPCNT));

    match display.display_mode() {
        DisplayMode::Off => return Ok(black_screen()),
        DisplayMode::Vram => {
            pending.push(PendingDisplayFeature {
                engine,
                bg_index: None,
                kind: PendingDisplayFeatureKind::VramDisplayMode,
            });
            return Ok(black_screen());
        }
        DisplayMode::MainMemory => {
            pending.push(PendingDisplayFeature {
                engine,
                bg_index: None,
                kind: PendingDisplayFeatureKind::MainMemoryDisplayMode,
            });
            return Ok(black_screen());
        }
        DisplayMode::Graphics => {}
    }

    let (bg_palette, obj_palette, oam) = engine_resources(snapshot, engine);
    let mosaic_registers = MosaicRegisters::from_register(read_u16(registers, MOSAIC));

    let mut rendered_bgs: Vec<RenderedBackground> = Vec::new();
    for bg_index in 0..4_u8 {
        if !display.background_enabled(bg_index) {
            continue;
        }

        let bgcnt_offset = BG0CNT + usize::from(bg_index) * 2;
        let bgcnt = read_u16(registers, bgcnt_offset);
        let scroll_offset = BG0HOFS + usize::from(bg_index) * 4;
        let hofs = read_u16(registers, scroll_offset);
        let vofs = read_u16(registers, scroll_offset + 2);
        let Some(bg_registers) = display.background(bg_index, bgcnt, hofs, vofs) else {
            continue;
        };

        let transform = affine_transform(registers, bg_index);
        let mut rendered = match bg_registers.kind {
            BackgroundKind::Disabled => continue,
            BackgroundKind::Text => {
                render_text_background(vram, display, bg_index, bgcnt, hofs, vofs, &bg_palette)?
            }
            BackgroundKind::Affine => {
                render_affine_background(vram, display, bg_index, bgcnt, transform, &bg_palette)?
            }
            BackgroundKind::Extended => {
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
            BackgroundKind::ThreeD => {
                pending.push(PendingDisplayFeature {
                    engine,
                    bg_index: Some(bg_index),
                    kind: PendingDisplayFeatureKind::ThreeDBackground,
                });
                continue;
            }
            BackgroundKind::LargeBitmap => {
                pending.push(PendingDisplayFeature {
                    engine,
                    bg_index: Some(bg_index),
                    kind: PendingDisplayFeatureKind::LargeBitmapBackground,
                });
                continue;
            }
            BackgroundKind::Unsupported => {
                pending.push(PendingDisplayFeature {
                    engine,
                    bg_index: Some(bg_index),
                    kind: PendingDisplayFeatureKind::UnsupportedBackground(bg_registers.kind),
                });
                continue;
            }
        };

        if bg_registers.mosaic {
            rendered.rgba = mosaic_registers.background().apply_rgba(
                DS_SCREEN_WIDTH,
                DS_SCREEN_HEIGHT,
                &rendered.rgba,
            )?;
        }
        rendered_bgs.push(rendered);
    }

    let obj_render = render_objects(vram, engine, display, mosaic_registers, oam)?;
    let obj_window = if display.object_window_enabled() && display.object_enabled() {
        Some(ObjWindowMask {
            pixels: &obj_render.obj_window_mask,
            width: DS_SCREEN_WIDTH,
            height: DS_SCREEN_HEIGHT,
            layers: ((read_u16(registers, WINOUT) >> 8) & 0x3F) as u8,
        })
    } else {
        None
    };

    let winin = read_u16(registers, WININ);
    let winout = read_u16(registers, WINOUT);
    let win0 = if display.window0_enabled() {
        rect_window(
            read_u16(registers, WIN0H),
            read_u16(registers, WIN0V),
            (winin & 0x3F) as u8,
        )
    } else {
        RectWindow::disabled()
    };
    let win1 = if display.window1_enabled() {
        rect_window(
            read_u16(registers, WIN1H),
            read_u16(registers, WIN1V),
            ((winin >> 8) & 0x3F) as u8,
        )
    } else {
        RectWindow::disabled()
    };
    let windows = WindowSystem::new(
        DS_SCREEN_WIDTH,
        DS_SCREEN_HEIGHT,
        win0,
        win1,
        obj_window,
        (winout & 0x3F) as u8,
    )?;

    let rgba_bgs: Vec<RgbaBgInput<'_>> = rendered_bgs
        .iter()
        .map(|bg| RgbaBgInput {
            pixels: &bg.rgba,
            priority: bg.priority,
            bg_index: bg.bg_index,
        })
        .collect();

    let empty_objects = Vec::new();
    let object_pixels = if display.object_enabled() {
        obj_render.pixels.as_slice()
    } else {
        empty_objects.as_slice()
    };
    let effects = color_effects(registers);
    let pixels = compose_rgba_with_windows_and_effects(
        DS_SCREEN_WIDTH,
        DS_SCREEN_HEIGHT,
        RgbaComposeScene {
            indexed_bgs: &[],
            rgba_bgs: &rgba_bgs,
            objects: display.object_enabled().then_some(object_pixels),
            palettes: ComposePalettes {
                background: &bg_palette,
                objects: &obj_palette,
            },
        },
        &windows,
        effects,
    )?;
    Ok(pixels)
}

fn render_objects(
    vram: &Vram,
    engine: DisplayEngine,
    display: DisplayControl,
    mosaic: MosaicRegisters,
    oam: &[u8],
) -> Result<ObjRenderResult, DisplayPipelineError> {
    if !display.object_enabled() {
        let count = (DS_SCREEN_WIDTH * DS_SCREEN_HEIGHT) as usize;
        return Ok(ObjRenderResult {
            pixels: vec![Default::default(); count],
            obj_window_mask: vec![0; count],
        });
    }

    let (window, tile_bytes) = match engine {
        DisplayEngine::Main => (VramWindow::MainObj, MAIN_OBJ_VRAM_BYTES),
        DisplayEngine::Sub => (VramWindow::SubObj, SUB_OBJ_VRAM_BYTES),
    };
    let mut tiles = vec![0; tile_bytes];
    vram.read_window(window, 0, &mut tiles)?;

    let mapping = ObjectRegisters::from(display);
    let mapping = if mapping.one_dimensional {
        ObjMapping::OneDimensional {
            boundary_shift: mapping.boundary_shift,
        }
    } else {
        ObjMapping::TwoDimensional
    };
    let layer = ObjLayer::new(oam, &tiles, mapping)?;
    Ok(layer.render_frame_with_mosaic(DS_SCREEN_WIDTH, DS_SCREEN_HEIGHT, mosaic.objects())?)
}

fn engine_resources<'a>(
    snapshot: &'a DsDisplayMemorySnapshot,
    engine: DisplayEngine,
) -> (Vec<u16>, Vec<u16>, &'a [u8]) {
    let palette = snapshot.palette_ram();
    let oam = snapshot.oam();
    let (bg_offset, obj_offset, oam_offset) = match engine {
        DisplayEngine::Main => (0, 0x200, 0),
        DisplayEngine::Sub => (0x400, 0x600, OAM_BYTES_PER_ENGINE),
    };
    (
        palette_words(&palette[bg_offset..bg_offset + PALETTE_BYTES_PER_ENGINE]),
        palette_words(&palette[obj_offset..obj_offset + PALETTE_BYTES_PER_ENGINE]),
        &oam[oam_offset..oam_offset + OAM_BYTES_PER_ENGINE],
    )
}

fn palette_words(bytes: &[u8]) -> Vec<u16> {
    bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect()
}

fn affine_transform(registers: &[u8], bg_index: u8) -> AffineBgTransform {
    let base = if bg_index == 2 { BG2PA } else { BG3PA };
    AffineBgTransform::from_registers(
        read_u16(registers, base) as i16,
        read_u16(registers, base + 2) as i16,
        read_u16(registers, base + 4) as i16,
        read_u16(registers, base + 6) as i16,
        read_u32(registers, base + 8),
        read_u32(registers, base + 12),
    )
}

fn rect_window(horizontal: u16, vertical: u16, layers: u8) -> RectWindow {
    RectWindow::new(
        u32::from(horizontal >> 8),
        u32::from(horizontal & 0xFF),
        u32::from(vertical >> 8),
        u32::from(vertical & 0xFF),
        layers,
    )
}

fn color_effects(registers: &[u8]) -> ColorEffectConfig {
    let control = read_u16(registers, BLDCNT);
    let alpha = read_u16(registers, BLDALPHA);
    let brightness = (read_u16(registers, BLDY) & 0x1F).min(16) as u8;
    let mode = match (control >> 6) & 3 {
        1 => ColorEffectMode::AlphaBlend {
            eva: (alpha & 0x1F).min(16) as u8,
            evb: ((alpha >> 8) & 0x1F).min(16) as u8,
        },
        2 => ColorEffectMode::Brighten { evy: brightness },
        3 => ColorEffectMode::Darken { evy: brightness },
        _ => ColorEffectMode::None,
    };
    ColorEffectConfig::new(mode, (control & 0x3F) as u8, ((control >> 8) & 0x3F) as u8)
        .expect("coeficientes de hardware já limitados a 0..=16")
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

fn black_screen() -> Vec<[u8; 4]> {
    vec![[0, 0, 0, 255]; (DS_SCREEN_WIDTH * DS_SCREEN_HEIGHT) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;
    use arkeon_ds_services::display_memory::{
        DISPLAY_MAIN_REGISTERS_BASE, DISPLAY_SUB_REGISTERS_BASE, DS_PALETTE_RAM_BASE,
        DsDisplayMemory,
    };
    use arkeon_ds_services::vram_memory::DsVramMemory;

    #[test]
    fn disabled_displays_produce_a_valid_dual_screen_canvas() {
        let vram = DsVramMemory::new();
        let display = DsDisplayMemory::new();
        let result = render_ds_frame(
            &vram.snapshot(),
            &display.snapshot(),
            PresentationLayout::default(),
        )
        .unwrap();

        assert_eq!(
            (result.presented.width, result.presented.height),
            (256, 384)
        );
        assert_eq!(result.top.len(), 256 * 192);
        assert_eq!(result.bottom.len(), 256 * 192);
        assert!(result.top.iter().all(|pixel| *pixel == [0, 0, 0, 255]));
        assert!(result.bottom.iter().all(|pixel| *pixel == [0, 0, 0, 255]));
        assert!(result.report.pending_features.is_empty());
    }

    #[test]
    fn graphics_mode_rasterizes_text_bg_from_guest_vram_and_palette() {
        let mut vram = DsVramMemory::new();
        assert!(vram.write_control_bytes(0, &[0x81])); // Bank A -> Main BG.
        assert!(vram.write_guest(0x0600_0000, &vec![0; 2048]));
        assert!(vram.write_guest(0x0600_4000, &vec![0x11; 32]));

        let mut display = DsDisplayMemory::new();
        assert!(display.write_guest(
            DISPLAY_MAIN_REGISTERS_BASE,
            &((1_u32 << 16) | (1 << 8)).to_le_bytes(),
        ));
        assert!(display.write_guest(
            DISPLAY_MAIN_REGISTERS_BASE + 0x08,
            &(1_u16 << 2).to_le_bytes(),
        ));
        assert!(display.write_guest(DS_PALETTE_RAM_BASE + 2, &0x001F_u16.to_le_bytes(),));
        // Leave the Sub Engine disabled; only the top framebuffer is red.
        let result = render_ds_frame(
            &vram.snapshot(),
            &display.snapshot(),
            PresentationLayout::default(),
        )
        .unwrap();

        assert_eq!(result.top[0], [255, 0, 0, 255]);
        assert_eq!(result.bottom[0], [0, 0, 0, 255]);
        assert!(result.report.pending_features.is_empty());
    }

    #[test]
    fn persistent_pipeline_refreshes_vram_bytes_without_rebuilding_the_session() {
        let mut vram = DsVramMemory::new();
        assert!(vram.write_control_bytes(0, &[0x81]));
        assert!(vram.write_guest(0x0600_0000, &vec![0; 2048]));
        assert!(vram.write_guest(0x0600_4000, &vec![0x11; 32]));

        let mut display = DsDisplayMemory::new();
        assert!(display.write_guest(
            DISPLAY_MAIN_REGISTERS_BASE,
            &((1_u32 << 16) | (1 << 8)).to_le_bytes(),
        ));
        assert!(display.write_guest(
            DISPLAY_MAIN_REGISTERS_BASE + 0x08,
            &(1_u16 << 2).to_le_bytes(),
        ));
        assert!(display.write_guest(
            DS_PALETTE_RAM_BASE + 2,
            &0x001F_u16.to_le_bytes(),
        ));
        assert!(display.write_guest(
            DS_PALETTE_RAM_BASE + 4,
            &0x03E0_u16.to_le_bytes(),
        ));

        let mut pipeline = Ds2dFramePipeline::new();
        let first = pipeline
            .render_frame(
                &vram.snapshot(),
                &display.snapshot(),
                PresentationLayout::default(),
            )
            .unwrap();
        assert_eq!(first.top[0], [255, 0, 0, 255]);

        // Atualiza o tile já mapeado sem alterar VRAMCNT: o pipeline deve
        // observar os novos bytes no frame seguinte, mantendo seus mapas.
        assert!(vram.write_guest(0x0600_4000, &vec![0x22; 32]));
        let second = pipeline
            .render_frame(
                &vram.snapshot(),
                &display.snapshot(),
                PresentationLayout::default(),
            )
            .unwrap();

        assert_eq!(second.top[0], [0, 255, 0, 255]);
        assert_eq!(second.report.vram_generation, vram.generation());
    }

    #[test]
    fn main_bg0_3d_is_reported_until_gx_is_connected() {
        let mut display = DsDisplayMemory::new();
        assert!(display.write_guest(
            DISPLAY_MAIN_REGISTERS_BASE,
            &((1_u32 << 16) | (1 << 8) | (1 << 3)).to_le_bytes(),
        ));
        assert!(display.write_guest(DISPLAY_SUB_REGISTERS_BASE, &0_u32.to_le_bytes(),));
        let result = render_ds_frame(
            &DsVramMemory::new().snapshot(),
            &display.snapshot(),
            PresentationLayout::default(),
        )
        .unwrap();

        assert!(
            result
                .report
                .pending_features
                .contains(&PendingDisplayFeature {
                    engine: DisplayEngine::Main,
                    bg_index: Some(0),
                    kind: PendingDisplayFeatureKind::ThreeDBackground,
                })
        );
    }
}
