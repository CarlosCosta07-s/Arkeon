//! Ponte entre snapshots guest de Platinum, o renderer 2D e o presenter host.
//!
//! A máquina de jogo continua em arkeon-engine, independente de GPU e janela.
//! Este crate de plataforma lê snapshots imutáveis da GuestMemorySession,
//! transforma-os em uma cena de hardware 2D e opcionalmente envia o canvas ao
//! WGPU. Nenhuma API de janela entra no renderer puro.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use arkeon_ds_services::{
    DISPLAY_MAIN_REGISTERS_BASE, DsInputError, DsTouchPoint, DsVramView, VRAM_LCDC_ADDRESS_BASE,
};
use arkeon_eidos_native::hardware_2d::{
    EidosHardware2dError, EidosHardware2dState, render as render_eidos_hardware_2d,
};
use arkeon_engine::battle_remaster::{
    BattleCommand, BattleRemasterLayout, BattleTouchPoint, BattleUiAction, BattleUiPage,
    BattleWidgetKind,
};
use arkeon_engine::display_layout::Viewport;
use arkeon_engine::guest_memory::{
    GuestAddress, GuestMemoryDomain, GuestMemoryError, GuestMemorySession,
};
use arkeon_engine::settings::{
    ApplicationSettings, DualScreenOrientation, PresentationMode as SettingsPresentationMode,
    SettingsValidationError,
};
use arkeon_engine::unified_view::{
    PlatinumScene, PresentationMode as UnifiedPresentationMode, SceneLayerSource, ScenePlan,
    resolve_scene,
};
use arkeon_renderer::eidos_native::{EidosMatrix4, EidosNsbmdNsbtxScene, EidosNsbmdSceneError};
use arkeon_renderer::g3d::G3dFrameBuffer;
use arkeon_renderer::hardware_2d::{
    Hardware2dError, Hardware2dFrame, Hardware2dMemory, Hardware2dPairFrame, Hardware2dRenderer,
    Hardware2dWarning,
};
use arkeon_renderer::present::{
    PresentationLayout, PresentedFrame, ScreenArrangement, compose_presented_frame,
};
use arkeon_renderer::unified_present::{
    LayerBlit, LayerComposeError, LayerRect, LayerSourceFrame, compose_layered_frame,
};

use crate::eidos_model_host::{EidosNsbmdPlayer, EidosNsbmdPlayerError, EidosNsbmdPlayerUpdate};
use crate::{HostRenderError, HostRenderHandle};

/// Erros ao obter snapshots, renderizar ou apresentar um frame 2D.
#[derive(Debug)]
pub enum Hardware2dHostError {
    /// O renderer encontrou estado guest inválido ou recurso ainda não suportado.
    Renderer(Hardware2dError),
    /// O presenter host recusou o canvas final.
    Presenter(HostRenderError),
    /// O compositor por camadas recusou uma receita ou uma fonte RGBA.
    LayerCompose(LayerComposeError),
    /// Não foi possível reservar o overlay Remaster.
    OverlayAllocationFailed,
    /// As preferências do aplicativo são inválidas e não podem ser aplicadas.
    InvalidSettings(SettingsValidationError),
    /// O decoder/renderizador Eidos recusou a cena NSBMD/NSBTX.
    EidosModel(EidosNsbmdSceneError),
    /// O relógio ou a pose do player NSBMD/NSBCA falhou.
    EidosPlayer(EidosNsbmdPlayerError),
    /// O compositor 2D nativo do Eidos falhou.
    EidosHardware2d(EidosHardware2dError),
    /// O acesso aos backings da sessão guest falhou.
    GuestMemory(GuestMemoryError),
}

impl Display for Hardware2dHostError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Renderer(error) => write!(formatter, "renderer 2D: {error}"),
            Self::Presenter(error) => write!(formatter, "presenter 2D: {error}"),
            Self::LayerCompose(error) => write!(formatter, "composição One Screen: {error}"),
            Self::OverlayAllocationFailed => {
                write!(formatter, "não foi possível reservar o overlay Remaster")
            }
            Self::InvalidSettings(error) => write!(formatter, "preferências inválidas: {error}"),
            Self::EidosModel(error) => write!(formatter, "modelo Eidos para BG0 3D: {error}"),
            Self::EidosPlayer(error) => write!(formatter, "player NSBMD/NSBCA: {error}"),
            Self::EidosHardware2d(error) => write!(formatter, "compositor 2D Eidos: {error}"),
            Self::GuestMemory(error) => write!(formatter, "memória guest: {error}"),
        }
    }
}

impl Error for Hardware2dHostError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Renderer(error) => Some(error),
            Self::Presenter(error) => Some(error),
            Self::LayerCompose(error) => Some(error),
            Self::OverlayAllocationFailed => None,
            Self::InvalidSettings(error) => Some(error),
            Self::EidosModel(error) => Some(error),
            Self::EidosPlayer(error) => Some(error),
            Self::EidosHardware2d(error) => Some(error),
            Self::GuestMemory(error) => Some(error),
        }
    }
}

impl From<Hardware2dError> for Hardware2dHostError {
    fn from(error: Hardware2dError) -> Self {
        Self::Renderer(error)
    }
}

impl From<HostRenderError> for Hardware2dHostError {
    fn from(error: HostRenderError) -> Self {
        Self::Presenter(error)
    }
}

impl From<LayerComposeError> for Hardware2dHostError {
    fn from(error: LayerComposeError) -> Self {
        Self::LayerCompose(error)
    }
}

impl From<SettingsValidationError> for Hardware2dHostError {
    fn from(error: SettingsValidationError) -> Self {
        Self::InvalidSettings(error)
    }
}

impl From<EidosHardware2dError> for Hardware2dHostError {
    fn from(error: EidosHardware2dError) -> Self {
        Self::EidosHardware2d(error)
    }
}

impl From<GuestMemoryError> for Hardware2dHostError {
    fn from(error: GuestMemoryError) -> Self {
        Self::GuestMemory(error)
    }
}

/// Parâmetros comuns para renderizar e submeter uma cena unificada.
///
/// Agrupa os dados variáveis da cena para manter pequenas as APIs de submissão.
#[derive(Debug, Clone, Copy)]
pub struct UnifiedSceneRequest<'a> {
    /// Cena Platinum que está sendo apresentada.
    pub scene: PlatinumScene,
    /// Formato de batalha quando a cena for Battle.
    pub battle_format: arkeon_engine::battle_remaster::BattleFormat,
    /// Página de interface de batalha solicitada.
    pub battle_page: BattleUiPage,
    /// Frame BG0 3D já rasterizado; None mantém o caminho 2D atual.
    pub main_bg0_3d: Option<&'a G3dFrameBuffer>,
}

impl<'a> UnifiedSceneRequest<'a> {
    /// Cria uma requisição sem uma imagem BG0 3D pré-rasterizada.
    #[must_use]
    pub const fn new(
        scene: PlatinumScene,
        battle_format: arkeon_engine::battle_remaster::BattleFormat,
        battle_page: BattleUiPage,
    ) -> Self {
        Self {
            scene,
            battle_format,
            battle_page,
            main_bg0_3d: None,
        }
    }

    /// Associa um framebuffer BG0 3D produzido por uma etapa anterior.
    #[must_use]
    pub const fn with_main_bg0_3d(mut self, frame: &'a G3dFrameBuffer) -> Self {
        self.main_bg0_3d = Some(frame);
        self
    }
}

/// Frame host com o plano de cena resolvido e o canvas final.
/// Os frames main/sub originais continuam disponíveis para diagnóstico.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hardware2dUnifiedFrame {
    /// Plano One Screen ou Dual Screen escolhido para esta cena.
    pub plan: ScenePlan,
    /// Engine principal renderizado pelo pipeline 2D.
    pub main: Hardware2dFrame,
    /// Engine secundário renderizado pelo pipeline 2D.
    pub sub: Hardware2dFrame,
    /// Canvas final entregue ao presenter.
    pub presented: PresentedFrame,
}

/// Delta de animação e câmera usados ao atualizar/renderizar um player NSBMD.
#[derive(Debug, Clone, Copy)]
pub struct EidosNsbmdFrameUpdate<'a> {
    /// Delta de frame em fx32 20.12.
    pub frame_delta_fx32: i32,
    /// Matriz de visão do modelo.
    pub view: &'a EidosMatrix4,
    /// Matriz de projeção do modelo.
    pub projection: &'a EidosMatrix4,
}

/// Resultado de atualizar um player NSBMD/NSBCA e compor o canvas Platinum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hardware2dEidosPlayerFrame {
    /// Frame composto pelo pipeline 2D Platinum.
    pub frame: Hardware2dUnifiedFrame,
    /// Informações da atualização da animação.
    pub animation: EidosNsbmdPlayerUpdate,
}

impl Hardware2dUnifiedFrame {
    /// Converte um ponto já expresso em coordenadas lógicas 640×360 em ação de UI.
    ///
    /// A ação deve ser encaminhada pelo futuro adaptador de entrada ao
    /// BattleSubscreen/BattleContext de Platinum. Este método só faz hit testing;
    /// não executa comandos nem altera o estado da batalha.
    #[must_use]
    pub fn battle_action_at(&self, x: u32, y: u32) -> Option<BattleUiAction> {
        match &self.plan {
            ScenePlan::OneScreen(recipe) => recipe
                .battle_layout()
                .and_then(|layout| layout.hit_test(x, y)),
            ScenePlan::DualScreen | ScenePlan::DualScreenFallback { .. } => None,
        }
    }

    /// Converte coordenadas físicas da janela em uma ação de batalha.
    ///
    /// A viewport deve usar o mesmo canvas 640×360 entregue ao presenter.
    /// Toques nas barras letterbox ou fora do canvas retornam None.
    #[must_use]
    pub fn battle_action_from_window(
        &self,
        viewport: &Viewport,
        window_x: i32,
        window_y: i32,
    ) -> Option<BattleUiAction> {
        let (canvas_x, canvas_y) = viewport.window_to_canvas(window_x, window_y)?;
        self.battle_action_at(canvas_x, canvas_y)
    }

    /// Converte um toque da janela para um ponto válido na tela de toque DS.
    ///
    /// Só retorna pontos para Fight/Bag/Pokemon/Run e slots de golpe cujas
    /// regiões originais de BattleSubscreen foram verificadas. Alvos e modais
    /// permanecem sem despacho até validar o mapeamento original.
    #[must_use]
    pub fn battle_touch_from_window(
        &self,
        viewport: &Viewport,
        window_x: i32,
        window_y: i32,
    ) -> Option<BattleTouchPoint> {
        let action = self.battle_action_from_window(viewport, window_x, window_y)?;
        let page = match &self.plan {
            ScenePlan::OneScreen(recipe) => recipe.battle_layout()?.page(),
            ScenePlan::DualScreen | ScenePlan::DualScreenFallback { .. } => return None,
        };
        action.platinum_touch_point_for_page(page)
    }

    /// Atualiza somente o stylus pendente da sessão guest para o próximo frame.
    ///
    /// Não publica nem avança o frame: o GameRuntime/Touch Panel mantém a ordem
    /// original de amostragem e publicação. Um toque fora de um controle
    /// reconhecido libera o stylus, preservando os botões físicos.
    pub fn set_battle_touch_from_window(
        &self,
        guest: &GuestMemorySession,
        viewport: &Viewport,
        window_x: i32,
        window_y: i32,
    ) -> Result<bool, DsInputError> {
        let point = self
            .battle_touch_from_window(viewport, window_x, window_y)
            .map(|point| DsTouchPoint::new(point.x, point.y))
            .transpose()?;
        guest.set_touch_point(point)?;
        Ok(point.is_some())
    }
}

/// Sessão de renderização 2D host, com mapas VRAM reutilizados entre quadros.
///
/// O objeto não possui ROM nem dados extraídos. Em cada chamada, lê snapshots
/// da GuestMemorySession e usa o estado que o código guest escreveu.
pub struct Hardware2dHostSession {
    renderer: Hardware2dRenderer,
    layout: PresentationLayout,
}

impl Hardware2dHostSession {
    /// Cria uma sessão host para o layout dual/single informado.
    #[must_use]
    pub fn new(layout: PresentationLayout) -> Self {
        Self {
            renderer: Hardware2dRenderer::new(),
            layout,
        }
    }

    /// Atualiza o layout sem recriar os mapas persistentes de VRAM.
    pub fn set_layout(&mut self, layout: PresentationLayout) {
        self.layout = layout;
    }

    /// Layout usado no próximo quadro.
    #[must_use]
    pub const fn layout(&self) -> PresentationLayout {
        self.layout
    }

    /// Renderiza as duas telas a partir do estado atual da sessão guest.
    ///
    /// Os snapshots são capturados sequencialmente. O chamador deve executar
    /// este método na fronteira do frame em que o estado visual já foi
    /// confirmado, depois das escritas guest e do commit de VBlank.
    pub fn render(
        &mut self,
        guest: &GuestMemorySession,
    ) -> Result<Hardware2dPairFrame, Hardware2dHostError> {
        self.render_with_main_3d(guest, None)
    }

    /// Renderiza os dois engines e injeta uma saída BG0 3D já rasterizada.
    ///
    /// A saída 3D deve ter 256×192 pixels e só é usada quando DISPCNT realmente
    /// seleciona BG0 3D. O renderer 2D aplica então as prioridades, windows e
    /// efeitos registrados pelo jogo sobre o mesmo framebuffer.
    pub fn render_with_main_3d(
        &mut self,
        guest: &GuestMemorySession,
        main_bg0_3d: Option<&G3dFrameBuffer>,
    ) -> Result<Hardware2dPairFrame, Hardware2dHostError> {
        let display = guest.display_memory_snapshot();
        let vram = guest.vram_memory_snapshot();
        let memory = Hardware2dMemory {
            main_registers: display.main_registers(),
            sub_registers: display.sub_registers(),
            palette_ram: display.palette_ram(),
            oam: display.oam(),
            vram_physical_bytes: vram.physical_bytes(),
            vram_bank_controls: vram.bank_controls(),
        };
        self.renderer
            .render_pair_with_main_3d(&memory, self.layout, main_bg0_3d)
            .map_err(Hardware2dHostError::Renderer)
    }

    /// Renderiza o estado real do DS com o compositor de hardware 2D do Eidos.
    ///
    /// Esta rota lê as janelas BG/OBJ já traduzidas pelo MMIO guest, usa os
    /// nove bancos VRAM físicos para captura LCDC e publica de volta alterações
    /// de DISPCAPCNT/VRAM feitas pelo compositor. A rota Rust acima permanece
    /// disponível como fallback para comparação e diagnóstico.
    pub fn render_eidos_with_main_3d(
        &mut self,
        guest: &mut GuestMemorySession,
        main_bg0_3d: Option<&G3dFrameBuffer>,
    ) -> Result<Hardware2dPairFrame, Hardware2dHostError> {
        const IO_BYTES: usize = 0x1070;
        const MAIN_BG_BYTES: usize = 0x80000;
        const SUB_BG_BYTES: usize = 0x20000;
        const MAIN_OBJ_BYTES: usize = 0x40000;
        const SUB_OBJ_BYTES: usize = 0x20000;
        const BG_EXTPAL_BYTES: usize = 0x8000;
        const OBJ_EXTPAL_BYTES: usize = 0x2000;
        const PHYSICAL_VRAM_BYTES: usize = 0xA4000;

        let display = guest.display_memory_snapshot();
        let vram = guest.vram_memory_snapshot();

        let mut io = vec![0_u8; IO_BYTES];
        io[..display.main_registers().len()].copy_from_slice(display.main_registers());
        io[0x1000..0x1000 + display.sub_registers().len()].copy_from_slice(display.sub_registers());
        io[0x304..0x306].copy_from_slice(display.power_control());

        let main_bg = read_guest_window(guest, 0x0600_0000, MAIN_BG_BYTES)?;
        let sub_bg = read_guest_window(guest, 0x0620_0000, SUB_BG_BYTES)?;
        let main_obj = read_guest_window(guest, 0x0640_0000, MAIN_OBJ_BYTES)?;
        let sub_obj = read_guest_window(guest, 0x0660_0000, SUB_OBJ_BYTES)?;

        let mut main_bg_extpal = vec![0_u8; BG_EXTPAL_BYTES];
        let mut main_obj_extpal = vec![0_u8; OBJ_EXTPAL_BYTES];
        let mut sub_bg_extpal = vec![0_u8; BG_EXTPAL_BYTES];
        let mut sub_obj_extpal = vec![0_u8; OBJ_EXTPAL_BYTES];
        if !vram.read_view(DsVramView::MainBgExtendedPalette, 0, &mut main_bg_extpal)
            || !vram.read_view(DsVramView::MainObjExtendedPalette, 0, &mut main_obj_extpal)
            || !vram.read_view(DsVramView::SubBgExtendedPalette, 0, &mut sub_bg_extpal)
            || !vram.read_view(DsVramView::SubObjExtendedPalette, 0, &mut sub_obj_extpal)
        {
            return Err(Hardware2dHostError::EidosHardware2d(
                EidosHardware2dError::NativeRenderFailed(-2),
            ));
        }

        let mut physical_vram = vram.physical_bytes().to_vec();
        if physical_vram.len() < PHYSICAL_VRAM_BYTES {
            return Err(Hardware2dHostError::EidosHardware2d(
                EidosHardware2dError::InvalidBuffer {
                    name: "physical VRAM",
                    expected: PHYSICAL_VRAM_BYTES,
                    actual: physical_vram.len(),
                },
            ));
        }
        let original_physical_vram = physical_vram.clone();
        let original_capture = io[0x64..0x68].to_vec();
        let bank_controls = vram.bank_controls();
        let rgba3d = main_bg0_3d.map(G3dFrameBuffer::color);

        let native_frame = {
            let mut native_state = EidosHardware2dState {
                io: &mut io,
                palette: display.palette_ram(),
                oam: display.oam(),
                main_bg: &main_bg,
                sub_bg: &sub_bg,
                main_obj: &main_obj,
                sub_obj: &sub_obj,
                main_bg_extpal: &main_bg_extpal,
                main_obj_extpal: &main_obj_extpal,
                sub_bg_extpal: &sub_bg_extpal,
                sub_obj_extpal: &sub_obj_extpal,
                physical_vram: &mut physical_vram,
                vram_controls: bank_controls,
                rgba3d,
            };
            render_eidos_hardware_2d(&mut native_state)?
        };

        if io[0x64..0x68] != original_capture {
            guest.write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(DISPLAY_MAIN_REGISTERS_BASE + 0x64),
                &io[0x64..0x68],
            )?;
        }

        const BANK_OFFSETS: [usize; 4] = [0x00000, 0x20000, 0x40000, 0x60000];
        for (index, offset) in BANK_OFFSETS.into_iter().enumerate() {
            let mapped_to_lcdc =
                bank_controls[index] & 0x80 != 0 && bank_controls[index] & 0x07 == 0;
            let end = offset + 0x20000;
            if mapped_to_lcdc && original_physical_vram[offset..end] != physical_vram[offset..end] {
                guest.write(
                    GuestMemoryDomain::Arm9,
                    GuestAddress::new(VRAM_LCDC_ADDRESS_BASE + offset as u32),
                    &physical_vram[offset..end],
                )?;
            }
        }

        let main_on_top = u16::from_le_bytes(*display.power_control()) & 0x8000 != 0;
        let (main_pixels, sub_pixels) = if main_on_top {
            (native_frame.top, native_frame.bottom)
        } else {
            (native_frame.bottom, native_frame.top)
        };
        let main_warnings = if native_frame.unsupported[0] == 0 {
            Vec::new()
        } else {
            vec![Hardware2dWarning::EidosUnsupportedFeatures {
                flags: native_frame.unsupported[0],
            }]
        };
        let sub_warnings = if native_frame.unsupported[1] == 0 {
            Vec::new()
        } else {
            vec![Hardware2dWarning::EidosUnsupportedFeatures {
                flags: native_frame.unsupported[1],
            }]
        };
        let main = Hardware2dFrame {
            width: 256,
            height: 192,
            pixels: main_pixels,
            warnings: main_warnings,
        };
        let sub = Hardware2dFrame {
            width: 256,
            height: 192,
            pixels: sub_pixels,
            warnings: sub_warnings,
        };
        let presented = compose_presented_frame(&main.pixels, &sub.pixels, self.layout)
            .map_err(|error| Hardware2dHostError::Renderer(Hardware2dError::Presentation(error)))?;
        Ok(Hardware2dPairFrame {
            main,
            sub,
            presented,
        })
    }

    /// Resolve a cena usando o compositor de hardware 2D nativo do Eidos.
    pub fn render_unified_with_eidos_main_3d(
        &mut self,
        guest: &mut GuestMemorySession,
        mode: UnifiedPresentationMode,
        scene: PlatinumScene,
        battle_format: arkeon_engine::battle_remaster::BattleFormat,
        battle_page: BattleUiPage,
        main_bg0_3d: Option<&G3dFrameBuffer>,
    ) -> Result<Hardware2dUnifiedFrame, Hardware2dHostError> {
        let pair = self.render_eidos_with_main_3d(guest, main_bg0_3d)?;
        compose_unified_pair(pair, mode, scene, battle_format, battle_page)
    }

    /// Renderiza o estado guest e envia o canvas composto para o presenter.
    ///
    /// O frame completo é retornado para diagnóstico/captura depois que o
    /// presenter aceita o upload. Uma falha de apresentação não altera o estado
    /// guest nem descarta a sessão persistente do renderer.
    pub fn render_and_submit(
        &mut self,
        guest: &GuestMemorySession,
        output: &HostRenderHandle,
    ) -> Result<Hardware2dPairFrame, Hardware2dHostError> {
        let frame = self.render(guest)?;
        output.submit_frame(&frame.presented)?;
        Ok(frame)
    }

    /// Resolve uma cena e monta o canvas One Screen a partir dos buffers reais dos engines.
    ///
    /// A cena Field usa o engine principal em um viewport 4:3 centralizado dentro
    /// do canvas 16:9. Batalhas acrescentam um overlay transparente com a geometria
    /// Remaster; ele desenha comandos e regiões de toque, mas não inventa nomes,
    /// HP, golpes ou alvos que ainda não estejam ligados ao BattleSystem.
    ///
    /// Cenas desconhecidas preservam o canvas Dual Screen configurado na sessão.
    pub fn render_unified(
        &mut self,
        guest: &GuestMemorySession,
        mode: UnifiedPresentationMode,
        scene: PlatinumScene,
        battle_format: arkeon_engine::battle_remaster::BattleFormat,
        battle_page: BattleUiPage,
    ) -> Result<Hardware2dUnifiedFrame, Hardware2dHostError> {
        self.render_unified_with_main_3d(guest, mode, scene, battle_format, battle_page, None)
    }

    /// Resolve uma cena One Screen usando um framebuffer BG0 3D já rasterizado.
    ///
    /// Esta é a rota de integração do palco 3D com o canvas Remaster. A geração
    /// do framebuffer a partir da FIFO/lista GX de Platinum continua sendo
    /// responsabilidade de uma etapa anterior do pipeline 3D.
    pub fn render_unified_with_main_3d(
        &mut self,
        guest: &GuestMemorySession,
        mode: UnifiedPresentationMode,
        scene: PlatinumScene,
        battle_format: arkeon_engine::battle_remaster::BattleFormat,
        battle_page: BattleUiPage,
        main_bg0_3d: Option<&G3dFrameBuffer>,
    ) -> Result<Hardware2dUnifiedFrame, Hardware2dHostError> {
        let pair = self.render_with_main_3d(guest, main_bg0_3d)?;
        compose_unified_pair(pair, mode, scene, battle_format, battle_page)
    }

    /// Renderiza usando as preferências persistidas do aplicativo.
    ///
    /// Settings.screen.presentation seleciona Dual ou Remaster. Orientação,
    /// intervalo e ordem das telas são aplicados ao caminho clássico e também
    /// permanecem como fallback quando a cena Remaster ainda não tem receita.
    pub fn render_configured(
        &mut self,
        guest: &GuestMemorySession,
        settings: &ApplicationSettings,
        scene: PlatinumScene,
        battle_format: arkeon_engine::battle_remaster::BattleFormat,
        battle_page: BattleUiPage,
    ) -> Result<Hardware2dUnifiedFrame, Hardware2dHostError> {
        self.render_configured_with_main_3d(
            guest,
            settings,
            scene,
            battle_format,
            battle_page,
            None,
        )
    }

    /// Renderiza uma cena NSBMD/NSBTX Eidos como a fonte BG0 3D do compositor.
    ///
    /// O resultado passa pelo pipeline 2D Platinum, incluindo prioridades,
    /// windows, blending e o layout escolhido nas preferências do aplicativo.
    /// A imagem Eidos substitui a fonte BG0 3D deste quadro; ela não é fundida
    /// com a FIFO GX nem fornece profundidade compatível com o Z-buffer Platinum.
    ///
    /// # Errors
    ///
    /// Retorna erro quando o decoder Eidos, o framebuffer ou o compositor falhar.
    pub fn render_configured_with_eidos_nsbmd_scene(
        &mut self,
        guest: &GuestMemorySession,
        settings: &ApplicationSettings,
        request: UnifiedSceneRequest<'_>,
        model: &EidosNsbmdNsbtxScene,
        view: &EidosMatrix4,
        projection: &EidosMatrix4,
    ) -> Result<Hardware2dUnifiedFrame, Hardware2dHostError> {
        let main_bg0_3d = model
            .render_g3d_frame_buffer(256, 192, view, projection)
            .map_err(Hardware2dHostError::EidosModel)?;
        self.render_configured_with_main_3d(
            guest,
            settings,
            request.scene,
            request.battle_format,
            request.battle_page,
            Some(&main_bg0_3d),
        )
    }

    /// Atualiza um player NSBMD/NSBCA e compõe sua imagem como BG0 de Platinum.
    ///
    /// Esta função integra relógio, aplicação de pose, rasterização Eidos e o
    /// compositor 2D do jogo num único caminho. O BG0 resultante continua sendo
    /// uma imagem já rasterizada; não combina seu Z com a FIFO GX de Platinum.
    ///
    /// # Errors
    ///
    /// Retorna erro se a animação, o modelo, a rasterização ou o compositor falhar.
    pub fn update_and_render_configured_with_eidos_nsbmd_player(
        &mut self,
        guest: &GuestMemorySession,
        settings: &ApplicationSettings,
        request: UnifiedSceneRequest<'_>,
        player: &mut EidosNsbmdPlayer,
        update: EidosNsbmdFrameUpdate<'_>,
    ) -> Result<Hardware2dEidosPlayerFrame, Hardware2dHostError> {
        let animation = player
            .update_and_apply(update.frame_delta_fx32)
            .map_err(Hardware2dHostError::EidosPlayer)?;
        let frame = self.render_configured_with_eidos_nsbmd_scene(
            guest,
            settings,
            request,
            player.scene(),
            update.view,
            update.projection,
        )?;
        Ok(Hardware2dEidosPlayerFrame { frame, animation })
    }

    /// Renderiza pelas preferências persistidas e injeta BG0 3D rasterizado.
    pub fn render_configured_with_main_3d(
        &mut self,
        guest: &GuestMemorySession,
        settings: &ApplicationSettings,
        scene: PlatinumScene,
        battle_format: arkeon_engine::battle_remaster::BattleFormat,
        battle_page: BattleUiPage,
        main_bg0_3d: Option<&G3dFrameBuffer>,
    ) -> Result<Hardware2dUnifiedFrame, Hardware2dHostError> {
        settings.validate()?;
        let arrangement = match settings.screen.dual_orientation {
            DualScreenOrientation::Vertical => ScreenArrangement::Stacked,
            DualScreenOrientation::Horizontal => ScreenArrangement::SideBySide,
        };
        self.set_layout(PresentationLayout::Dual {
            arrangement,
            gap: settings.screen.gap,
            swap_screens: settings.screen.swap_screens,
        });

        let mode = match settings.screen.presentation {
            SettingsPresentationMode::DualScreen => UnifiedPresentationMode::DualScreen,
            SettingsPresentationMode::Remaster => UnifiedPresentationMode::OneScreenRemaster,
        };
        self.render_unified_with_main_3d(
            guest,
            mode,
            scene,
            battle_format,
            battle_page,
            main_bg0_3d,
        )
    }

    /// Aplica as preferências e renderiza com o compositor de hardware 2D Eidos.
    pub fn render_configured_with_eidos_main_3d(
        &mut self,
        guest: &mut GuestMemorySession,
        settings: &ApplicationSettings,
        scene: PlatinumScene,
        battle_format: arkeon_engine::battle_remaster::BattleFormat,
        battle_page: BattleUiPage,
        main_bg0_3d: Option<&G3dFrameBuffer>,
    ) -> Result<Hardware2dUnifiedFrame, Hardware2dHostError> {
        settings.validate()?;
        let arrangement = match settings.screen.dual_orientation {
            DualScreenOrientation::Vertical => ScreenArrangement::Stacked,
            DualScreenOrientation::Horizontal => ScreenArrangement::SideBySide,
        };
        self.set_layout(PresentationLayout::Dual {
            arrangement,
            gap: settings.screen.gap,
            swap_screens: settings.screen.swap_screens,
        });
        let mode = match settings.screen.presentation {
            SettingsPresentationMode::DualScreen => UnifiedPresentationMode::DualScreen,
            SettingsPresentationMode::Remaster => UnifiedPresentationMode::OneScreenRemaster,
        };
        self.render_unified_with_eidos_main_3d(
            guest,
            mode,
            scene,
            battle_format,
            battle_page,
            main_bg0_3d,
        )
    }

    /// Variante Eidos que também envia o canvas composto ao presenter host.
    pub fn render_configured_with_eidos_main_3d_and_submit(
        &mut self,
        guest: &mut GuestMemorySession,
        settings: &ApplicationSettings,
        request: UnifiedSceneRequest<'_>,
        output: &HostRenderHandle,
    ) -> Result<Hardware2dUnifiedFrame, Hardware2dHostError> {
        let frame = self.render_configured_with_eidos_main_3d(
            guest,
            settings,
            request.scene,
            request.battle_format,
            request.battle_page,
            request.main_bg0_3d,
        )?;
        output.submit_frame(&frame.presented)?;
        Ok(frame)
    }

    /// Renderiza com as preferências do aplicativo e envia o canvas final ao host.
    pub fn render_configured_and_submit(
        &mut self,
        guest: &GuestMemorySession,
        settings: &ApplicationSettings,
        scene: PlatinumScene,
        battle_format: arkeon_engine::battle_remaster::BattleFormat,
        battle_page: BattleUiPage,
        output: &HostRenderHandle,
    ) -> Result<Hardware2dUnifiedFrame, Hardware2dHostError> {
        self.render_configured_with_main_3d_and_submit(
            guest,
            settings,
            UnifiedSceneRequest::new(scene, battle_format, battle_page),
            output,
        )
    }

    /// Aplica as preferências, compõe BG0 3D quando fornecido e submete ao WGPU.
    pub fn render_configured_with_main_3d_and_submit(
        &mut self,
        guest: &GuestMemorySession,
        settings: &ApplicationSettings,
        request: UnifiedSceneRequest<'_>,
        output: &HostRenderHandle,
    ) -> Result<Hardware2dUnifiedFrame, Hardware2dHostError> {
        let frame = self.render_configured_with_main_3d(
            guest,
            settings,
            request.scene,
            request.battle_format,
            request.battle_page,
            request.main_bg0_3d,
        )?;
        output.submit_frame(&frame.presented)?;
        Ok(frame)
    }

    /// Renderiza uma cena unificada e envia o canvas final à janela host.
    pub fn render_unified_and_submit(
        &mut self,
        guest: &GuestMemorySession,
        mode: UnifiedPresentationMode,
        scene: PlatinumScene,
        battle_format: arkeon_engine::battle_remaster::BattleFormat,
        battle_page: BattleUiPage,
        output: &HostRenderHandle,
    ) -> Result<Hardware2dUnifiedFrame, Hardware2dHostError> {
        self.render_unified_with_main_3d_and_submit(
            guest,
            mode,
            UnifiedSceneRequest::new(scene, battle_format, battle_page),
            output,
        )
    }

    /// Compõe uma cena com BG0 3D opcional e submete o canvas ao WGPU.
    pub fn render_unified_with_main_3d_and_submit(
        &mut self,
        guest: &GuestMemorySession,
        mode: UnifiedPresentationMode,
        request: UnifiedSceneRequest<'_>,
        output: &HostRenderHandle,
    ) -> Result<Hardware2dUnifiedFrame, Hardware2dHostError> {
        let frame = self.render_unified_with_main_3d(
            guest,
            mode,
            request.scene,
            request.battle_format,
            request.battle_page,
            request.main_bg0_3d,
        )?;
        output.submit_frame(&frame.presented)?;
        Ok(frame)
    }

    /// Geração atual do mapa/dados VRAM do renderer persistente.
    #[must_use]
    pub const fn vram_generation(&self) -> u64 {
        self.renderer.vram_generation()
    }
}

fn read_guest_window(
    guest: &GuestMemorySession,
    address: u32,
    length: usize,
) -> Result<Vec<u8>, Hardware2dHostError> {
    let mut bytes = vec![0_u8; length];
    guest.read(
        GuestMemoryDomain::Arm9,
        GuestAddress::new(address),
        &mut bytes,
    )?;
    Ok(bytes)
}

fn compose_unified_pair(
    pair: Hardware2dPairFrame,
    mode: UnifiedPresentationMode,
    scene: PlatinumScene,
    battle_format: arkeon_engine::battle_remaster::BattleFormat,
    battle_page: BattleUiPage,
) -> Result<Hardware2dUnifiedFrame, Hardware2dHostError> {
    let plan = resolve_scene(mode, scene, battle_format, battle_page);
    let presented = match &plan {
        ScenePlan::DualScreen | ScenePlan::DualScreenFallback { .. } => pair.presented.clone(),
        ScenePlan::OneScreen(recipe) => {
            let overlay = match recipe.battle_layout() {
                Some(layout) => render_battle_overlay(layout)?,
                None => transparent_overlay()?,
            };
            let sources = [
                LayerSourceFrame {
                    width: pair.main.width,
                    height: pair.main.height,
                    pixels: &pair.main.pixels,
                },
                LayerSourceFrame {
                    width: REMASTER_UI_LOGICAL_WIDTH,
                    height: REMASTER_UI_LOGICAL_HEIGHT,
                    pixels: &overlay,
                },
            ];
            let mut blits = Vec::with_capacity(recipe.layers().len());
            for layer in recipe.layers() {
                let (source_index, source_rect) = match layer.source {
                    SceneLayerSource::MainEngineComposite => {
                        (0, LayerRect::new(0, 0, pair.main.width, pair.main.height))
                    }
                    SceneLayerSource::BattleRemasterUi => (
                        1,
                        LayerRect::new(0, 0, REMASTER_UI_LOGICAL_WIDTH, REMASTER_UI_LOGICAL_HEIGHT),
                    ),
                };
                blits.push(LayerBlit {
                    source_index,
                    source: source_rect,
                    destination: LayerRect::new(
                        layer.destination.x,
                        layer.destination.y,
                        layer.destination.w,
                        layer.destination.h,
                    ),
                    opacity: 255,
                });
            }
            compose_layered_frame(
                recipe.canvas_size().0,
                recipe.canvas_size().1,
                &sources,
                &blits,
                [8, 12, 20, 255],
            )?
        }
    };

    Ok(Hardware2dUnifiedFrame {
        plan,
        main: pair.main,
        sub: pair.sub,
        presented,
    })
}

const REMASTER_UI_LOGICAL_WIDTH: u32 = 640;
const REMASTER_UI_LOGICAL_HEIGHT: u32 = 360;

fn transparent_overlay() -> Result<Vec<[u8; 4]>, Hardware2dHostError> {
    let count = (REMASTER_UI_LOGICAL_WIDTH * REMASTER_UI_LOGICAL_HEIGHT) as usize;
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(count)
        .map_err(|_| Hardware2dHostError::OverlayAllocationFailed)?;
    pixels.resize(count, [0, 0, 0, 0]);
    Ok(pixels)
}

fn render_battle_overlay(
    layout: &BattleRemasterLayout,
) -> Result<Vec<[u8; 4]>, Hardware2dHostError> {
    let mut pixels = transparent_overlay()?;
    for placement in layout.widgets() {
        let rect = placement.bounds;
        let bounds = (rect.x, rect.y, rect.w, rect.h);
        match placement.kind {
            BattleWidgetKind::OpponentStatus { .. } => {
                draw_panel(&mut pixels, bounds, [17, 27, 42, 232], [86, 125, 157, 255]);
            }
            BattleWidgetKind::PlayerStatus { .. } => {
                draw_panel(&mut pixels, bounds, [17, 27, 42, 232], [91, 147, 132, 255]);
            }
            BattleWidgetKind::Message => {
                draw_panel(&mut pixels, bounds, [9, 17, 29, 238], [120, 157, 187, 255]);
            }
            BattleWidgetKind::Command(command) => {
                let (fill, label) = match command {
                    BattleCommand::Fight => ([35, 105, 160, 245], "FIGHT"),
                    BattleCommand::Bag => ([45, 78, 112, 245], "BAG"),
                    BattleCommand::Pokemon => ([45, 78, 112, 245], "POKEMON"),
                    BattleCommand::Run => ([45, 78, 112, 245], "RUN"),
                };
                draw_panel(&mut pixels, bounds, fill, [174, 207, 225, 255]);
                draw_text_centered(&mut pixels, bounds, label, [248, 250, 255, 255], 2);
            }
            BattleWidgetKind::MoveRow { slot } => {
                draw_panel(&mut pixels, bounds, [27, 49, 70, 238], [116, 157, 184, 255]);
                let label = match slot {
                    0 => "MOVE 1",
                    1 => "MOVE 2",
                    2 => "MOVE 3",
                    _ => "MOVE 4",
                };
                draw_text_centered(&mut pixels, bounds, label, [238, 244, 250, 255], 2);
            }
            BattleWidgetKind::TargetRow { battler } => {
                draw_panel(&mut pixels, bounds, [31, 58, 66, 238], [120, 179, 163, 255]);
                let label = if battler % 2 == 0 {
                    "TARGET 1"
                } else {
                    "TARGET 2"
                };
                draw_text_centered(&mut pixels, bounds, label, [238, 248, 244, 255], 2);
            }
            BattleWidgetKind::BagModal => {
                draw_panel(&mut pixels, bounds, [12, 24, 39, 244], [154, 185, 205, 255]);
                draw_text_centered(&mut pixels, bounds, "BAG", [248, 250, 255, 255], 2);
            }
            BattleWidgetKind::PartyModal => {
                draw_panel(&mut pixels, bounds, [12, 24, 39, 244], [154, 185, 205, 255]);
                draw_text_centered(&mut pixels, bounds, "POKEMON", [248, 250, 255, 255], 2);
            }
            BattleWidgetKind::ModalBackButton => {
                draw_panel(&mut pixels, bounds, [39, 68, 91, 255], [194, 213, 225, 255]);
                draw_text_centered(&mut pixels, bounds, "BACK", [248, 250, 255, 255], 1);
            }
            BattleWidgetKind::PromptChoice { accepted } => {
                let (label, fill) = if accepted {
                    ("YES", [35, 105, 78, 245])
                } else {
                    ("NO", [101, 54, 55, 245])
                };
                draw_panel(&mut pixels, bounds, fill, [205, 218, 225, 255]);
                draw_text_centered(&mut pixels, bounds, label, [255, 255, 255, 255], 1);
            }
        }
    }
    Ok(pixels)
}

fn draw_panel(
    pixels: &mut [[u8; 4]],
    bounds: (u32, u32, u32, u32),
    fill: [u8; 4],
    border: [u8; 4],
) {
    let (x, y, width, height) = bounds;
    if width == 0 || height == 0 {
        return;
    }
    for row in 0..height {
        for column in 0..width {
            let edge = row == 0 || column == 0 || row + 1 == height || column + 1 == width;
            let pixel = if edge { border } else { fill };
            let offset = ((y + row) * REMASTER_UI_LOGICAL_WIDTH + x + column) as usize;
            if let Some(destination) = pixels.get_mut(offset) {
                *destination = pixel;
            }
        }
    }
}

fn draw_text_centered(
    pixels: &mut [[u8; 4]],
    bounds: (u32, u32, u32, u32),
    text: &str,
    color: [u8; 4],
    scale: u32,
) {
    let glyph_width = 3 * scale;
    let spacing = scale;
    let total_width = text.chars().count() as u32 * (glyph_width + spacing) - spacing;
    let start_x = bounds.0 + bounds.2.saturating_sub(total_width) / 2;
    let start_y = bounds.1 + bounds.3.saturating_sub(5 * scale) / 2;
    for (index, character) in text.chars().enumerate() {
        let pattern = glyph3x5(character);
        let origin_x = start_x + index as u32 * (glyph_width + spacing);
        for (row, bits) in pattern.iter().enumerate() {
            for column in 0..3_u32 {
                if bits & (1 << (2 - column)) != 0 {
                    fill_rect(
                        pixels,
                        origin_x + column * scale,
                        start_y + row as u32 * scale,
                        scale,
                        scale,
                        color,
                    );
                }
            }
        }
    }
}

fn fill_rect(pixels: &mut [[u8; 4]], x: u32, y: u32, width: u32, height: u32, color: [u8; 4]) {
    for row in 0..height {
        let start = ((y + row) * REMASTER_UI_LOGICAL_WIDTH + x) as usize;
        let end = start + width as usize;
        if end <= pixels.len() {
            pixels[start..end].fill(color);
        }
    }
}

fn glyph3x5(character: char) -> [u8; 5] {
    match character {
        'A' => [2, 5, 7, 5, 5],
        'B' => [6, 5, 6, 5, 6],
        'C' => [3, 4, 4, 4, 3],
        'E' => [7, 4, 6, 4, 7],
        'F' => [7, 4, 6, 4, 4],
        'G' => [3, 4, 5, 5, 3],
        'H' => [5, 5, 7, 5, 5],
        'I' => [7, 2, 2, 2, 7],
        'K' => [5, 5, 6, 5, 5],
        'L' => [4, 4, 4, 4, 7],
        'M' => [5, 7, 7, 5, 5],
        'N' => [5, 7, 7, 7, 5],
        'O' => [2, 5, 5, 5, 2],
        'P' => [6, 5, 6, 4, 4],
        'R' => [6, 5, 6, 5, 5],
        'S' => [3, 4, 2, 1, 6],
        'T' => [7, 2, 2, 2, 2],
        'U' => [5, 5, 5, 5, 7],
        'V' => [5, 5, 5, 5, 2],
        'Y' => [5, 5, 2, 2, 2],
        '1' => [2, 6, 2, 2, 7],
        '2' => [6, 1, 2, 4, 7],
        '3' => [6, 1, 2, 1, 6],
        '4' => [5, 5, 7, 1, 1],
        _ => [0; 5],
    }
}

#[cfg(test)]
mod tests {
    use arkeon_ds_services::{
        DISPLAY_MAIN_REGISTERS_BASE, DISPLAY_POWER_CONTROL_ADDRESS, DS_PALETTE_RAM_BASE,
        DsTouchPoint, VRAMCNT_REGISTER_BASE,
    };
    use arkeon_engine::battle_remaster::{
        BattleCommand, BattleFormat, BattleTouchPoint, BattleUiAction, BattleUiPage,
    };
    use arkeon_engine::display_layout::Viewport;
    use arkeon_engine::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};
    use arkeon_engine::settings::{
        ApplicationSettings, DualScreenOrientation, PresentationMode as SettingsPresentationMode,
    };
    use arkeon_engine::unified_view::{
        PlatinumScene, PresentationMode as UnifiedPresentationMode, ScenePlan,
    };
    use arkeon_renderer::g3d::G3dFrameBuffer;
    use arkeon_renderer::present::{PresentationLayout, ScreenArrangement};

    use super::Hardware2dHostSession;

    fn guest_with_text_bg() -> GuestMemorySession {
        let mut guest = GuestMemorySession::new(64, 64);
        let domain = GuestMemoryDomain::Arm9;
        guest
            .write(domain, GuestAddress::new(VRAMCNT_REGISTER_BASE), &[0x81])
            .expect("mapear banco A para Main BG");
        guest
            .write(
                domain,
                GuestAddress::new(DISPLAY_MAIN_REGISTERS_BASE),
                &0x0001_0100_u32.to_le_bytes(),
            )
            .expect("habilitar BG0 no main engine");
        guest
            .write(
                domain,
                GuestAddress::new(DISPLAY_MAIN_REGISTERS_BASE + 0x08),
                &0_u16.to_le_bytes(),
            )
            .expect("configurar BG0 texto");
        guest
            .write(
                domain,
                GuestAddress::new(DS_PALETTE_RAM_BASE + 2),
                &0x001F_u16.to_le_bytes(),
            )
            .expect("definir vermelho na paleta BG");

        let mut tile_map_and_data = vec![0_u8; 64];
        tile_map_and_data[..2].copy_from_slice(&1_u16.to_le_bytes());
        tile_map_and_data[32..64].fill(0x11);
        guest
            .write(domain, GuestAddress::new(0x0600_0000), &tile_map_and_data)
            .expect("escrever mapa e tile BG");
        guest
    }

    #[test]
    fn guest_memory_snapshot_flows_through_renderer_into_dual_screen_canvas() {
        let guest = guest_with_text_bg();
        let layout = PresentationLayout::Dual {
            arrangement: ScreenArrangement::Stacked,
            gap: 0,
            swap_screens: false,
        };
        let mut renderer = Hardware2dHostSession::new(layout);
        let frame = renderer.render(&guest).expect("renderizar snapshots guest");

        assert_eq!(frame.main.pixels[0], [255, 0, 0, 255]);
        assert_eq!(frame.sub.pixels[0], [0, 0, 0, 255]);
        assert_eq!((frame.presented.width, frame.presented.height), (256, 384));
        assert!(frame.main.warnings.is_empty());
        assert_eq!(renderer.vram_generation(), 1);
    }

    #[test]
    fn eidos_hardware_compositor_uses_guest_vram_and_powcnt1_screen_order() {
        let mut guest = guest_with_text_bg();
        guest
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(DISPLAY_POWER_CONTROL_ADDRESS),
                &0x8000_u16.to_le_bytes(),
            )
            .expect("selecionar engine principal na tela superior");

        let layout = PresentationLayout::Dual {
            arrangement: ScreenArrangement::Stacked,
            gap: 0,
            swap_screens: false,
        };
        let mut renderer = Hardware2dHostSession::new(layout);
        let frame = renderer
            .render_eidos_with_main_3d(&mut guest, None)
            .expect("compor estado DS com Eidos");

        assert_eq!(frame.main.pixels[0], [255, 0, 0, 255]);
        assert_eq!(frame.sub.pixels[0], [255, 255, 255, 255]);
        assert_eq!((frame.presented.width, frame.presented.height), (256, 384));
    }

    #[test]
    fn one_screen_can_compose_pre_rasterized_bg0_3d_into_the_main_engine() {
        let mut guest = guest_with_text_bg();
        guest
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(DISPLAY_MAIN_REGISTERS_BASE),
                &0x0001_0108_u32.to_le_bytes(),
            )
            .expect("habilitar BG0 3D no main engine");

        let mut bg0 = G3dFrameBuffer::new(256, 192).unwrap();
        bg0.clear([22, 54, 88, 255], u32::MAX);
        let mut renderer = Hardware2dHostSession::new(PresentationLayout::default());
        let frame = renderer
            .render_unified_with_main_3d(
                &guest,
                UnifiedPresentationMode::OneScreenRemaster,
                PlatinumScene::Battle,
                BattleFormat::Single,
                BattleUiPage::Entry,
                Some(&bg0),
            )
            .expect("compor palco BG0 3D com a UI Remaster");

        assert_eq!(frame.main.pixels[0], [22, 54, 88, 255]);
        assert_eq!(frame.presented.pixels[80], [22, 54, 88, 255]);
        assert!(!frame.main.warnings.iter().any(|warning| matches!(
            warning,
            arkeon_renderer::hardware_2d::Hardware2dWarning::ThreeDimensionalBgOmitted {
                bg_index: 0
            }
        )));
    }

    #[test]
    fn one_screen_field_composes_main_engine_without_distorting_its_aspect_ratio() {
        let guest = guest_with_text_bg();
        let mut renderer = Hardware2dHostSession::new(PresentationLayout::default());
        let frame = renderer
            .render_unified(
                &guest,
                UnifiedPresentationMode::OneScreenRemaster,
                PlatinumScene::Field,
                BattleFormat::Single,
                BattleUiPage::Entry,
            )
            .expect("compor cena de campo");

        assert!(matches!(frame.plan, ScenePlan::OneScreen(_)));
        assert_eq!((frame.presented.width, frame.presented.height), (640, 360));
        assert_eq!(frame.presented.pixels[0], [8, 12, 20, 255]);
        assert_eq!(frame.presented.pixels[80], frame.main.pixels[0]);
        assert_eq!(renderer.vram_generation(), 1);
    }

    #[test]
    fn one_screen_battle_adds_only_the_remaster_command_overlay() {
        let guest = guest_with_text_bg();
        let mut renderer = Hardware2dHostSession::new(PresentationLayout::default());
        let frame = renderer
            .render_unified(
                &guest,
                UnifiedPresentationMode::OneScreenRemaster,
                PlatinumScene::Battle,
                BattleFormat::Single,
                BattleUiPage::Action,
            )
            .expect("compor batalha Remaster");

        assert!(matches!(frame.plan, ScenePlan::OneScreen(_)));
        assert_eq!((frame.presented.width, frame.presented.height), (640, 360));
        // O comando Fight ocupa a região inferior direita, sem substituir o fundo.
        assert_ne!(frame.presented.pixels[188 * 640 + 440], [8, 12, 20, 255]);
        // O pixel do campo continua presente fora dos painéis do HUD.
        assert_eq!(
            frame.presented.pixels[120 * 640 + 100],
            frame.main.pixels[64 * 256 + 10]
        );
    }

    #[test]
    fn remaster_frame_hit_testing_returns_semantic_commands_without_executing_them() {
        let guest = guest_with_text_bg();
        let mut renderer = Hardware2dHostSession::new(PresentationLayout::default());
        let frame = renderer
            .render_unified(
                &guest,
                UnifiedPresentationMode::OneScreenRemaster,
                PlatinumScene::Battle,
                BattleFormat::Single,
                BattleUiPage::Action,
            )
            .expect("compor batalha Remaster");

        assert_eq!(
            frame.battle_action_at(440, 188),
            Some(BattleUiAction::ChooseCommand(BattleCommand::Fight))
        );
        assert_eq!(
            frame.battle_action_at(540, 188),
            Some(BattleUiAction::ChooseCommand(BattleCommand::Bag))
        );
        assert_eq!(frame.battle_action_at(400, 180), None);
    }

    #[test]
    fn battle_window_touch_uses_the_presenter_viewport_and_rejects_letterbox_bars() {
        let guest = guest_with_text_bg();
        let mut renderer = Hardware2dHostSession::new(PresentationLayout::default());
        let frame = renderer
            .render_unified(
                &guest,
                UnifiedPresentationMode::OneScreenRemaster,
                PlatinumScene::Battle,
                BattleFormat::Single,
                BattleUiPage::Action,
            )
            .expect("compor batalha Remaster");
        let viewport = Viewport::fit(640, 360, 1280, 800, true).unwrap();

        // O canvas 16:9 é centralizado verticalmente na janela 1280×800.
        assert_eq!(
            frame.battle_action_from_window(&viewport, 880, 416),
            Some(BattleUiAction::ChooseCommand(BattleCommand::Fight))
        );
        assert_eq!(frame.battle_action_from_window(&viewport, 10, 10), None);
    }

    #[test]
    fn battle_touch_is_translated_to_original_platinum_screen_coordinates() {
        let guest = guest_with_text_bg();
        let mut renderer = Hardware2dHostSession::new(PresentationLayout::default());
        let frame = renderer
            .render_unified(
                &guest,
                UnifiedPresentationMode::OneScreenRemaster,
                PlatinumScene::Battle,
                BattleFormat::Single,
                BattleUiPage::Action,
            )
            .expect("compor batalha Remaster");
        let viewport = Viewport::fit(640, 360, 1280, 800, true).unwrap();

        assert_eq!(
            frame.battle_touch_from_window(&viewport, 880, 416),
            Some(BattleTouchPoint { x: 128, y: 84 })
        );
        assert_eq!(
            frame.battle_touch_from_window(&viewport, 1080, 416),
            Some(BattleTouchPoint { x: 40, y: 168 })
        );
        assert_eq!(
            frame.battle_touch_from_window(&viewport, 948, 512),
            Some(BattleTouchPoint { x: 216, y: 168 })
        );
        assert_eq!(
            frame.battle_touch_from_window(&viewport, 1140, 512),
            Some(BattleTouchPoint { x: 128, y: 172 })
        );
        assert_eq!(frame.battle_touch_from_window(&viewport, 10, 10), None);
        // Alvos ainda não têm correspondência segura para todos os layouts.
    }

    #[test]
    fn prompt_touch_uses_the_original_platinum_yes_no_regions() {
        let guest = guest_with_text_bg();
        let mut renderer = Hardware2dHostSession::new(PresentationLayout::default());
        let frame = renderer
            .render_unified(
                &guest,
                UnifiedPresentationMode::OneScreenRemaster,
                PlatinumScene::Battle,
                BattleFormat::Single,
                BattleUiPage::Prompt,
            )
            .expect("compor prompt de batalha");
        let viewport = Viewport::fit(640, 360, 1280, 800, true).unwrap();

        assert_eq!(
            frame.battle_touch_from_window(&viewport, 944, 492),
            Some(BattleTouchPoint { x: 128, y: 68 })
        );
        assert_eq!(
            frame.battle_touch_from_window(&viewport, 1136, 492),
            Some(BattleTouchPoint { x: 128, y: 140 })
        );
    }

    #[test]
    fn host_battle_touch_updates_only_pending_stylus_and_releases_outside_widgets() {
        let guest = guest_with_text_bg();
        let mut renderer = Hardware2dHostSession::new(PresentationLayout::default());
        let frame = renderer
            .render_unified(
                &guest,
                UnifiedPresentationMode::OneScreenRemaster,
                PlatinumScene::Battle,
                BattleFormat::Single,
                BattleUiPage::Action,
            )
            .expect("compor batalha Remaster");
        let viewport = Viewport::fit(640, 360, 1280, 800, true).unwrap();

        guest
            .set_input_state(arkeon_ds_services::DsInputState {
                buttons: arkeon_ds_services::DS_KEY_A,
                touch: None,
                lid_closed: false,
            })
            .unwrap();
        assert!(
            frame
                .set_battle_touch_from_window(&guest, &viewport, 880, 416)
                .unwrap()
        );
        let pending = guest.ds_input_service().pending_state();
        assert_eq!(pending.buttons, arkeon_ds_services::DS_KEY_A);
        assert_eq!(pending.touch, Some(DsTouchPoint::new(128, 84).unwrap()));

        assert!(
            !frame
                .set_battle_touch_from_window(&guest, &viewport, 10, 10)
                .unwrap()
        );
        let released = guest.ds_input_service().pending_state();
        assert_eq!(released.buttons, arkeon_ds_services::DS_KEY_A);
        assert_eq!(released.touch, None);
    }

    #[test]
    fn configured_default_preserves_dual_screen_and_applies_orientation() {
        let guest = guest_with_text_bg();
        let mut renderer = Hardware2dHostSession::new(PresentationLayout::default());
        let mut settings = ApplicationSettings::default();
        settings.screen.dual_orientation = DualScreenOrientation::Horizontal;
        settings.screen.gap = 12;
        settings.screen.swap_screens = true;

        let frame = renderer
            .render_configured(
                &guest,
                &settings,
                PlatinumScene::Unmapped,
                BattleFormat::Single,
                BattleUiPage::Entry,
            )
            .expect("aplicar preferências Dual");

        assert_eq!(frame.plan, ScenePlan::DualScreen);
        assert_eq!((frame.presented.width, frame.presented.height), (524, 192));
        assert_eq!(
            renderer.layout(),
            PresentationLayout::Dual {
                arrangement: ScreenArrangement::SideBySide,
                gap: 12,
                swap_screens: true,
            }
        );
    }

    #[test]
    fn configured_remaster_uses_scene_recipes_and_dual_fallback() {
        let guest = guest_with_text_bg();
        let mut renderer = Hardware2dHostSession::new(PresentationLayout::default());
        let mut settings = ApplicationSettings::default();
        settings.screen.presentation = SettingsPresentationMode::Remaster;

        let field = renderer
            .render_configured(
                &guest,
                &settings,
                PlatinumScene::Field,
                BattleFormat::Single,
                BattleUiPage::Entry,
            )
            .expect("renderizar campo Remaster");
        assert!(matches!(field.plan, ScenePlan::OneScreen(_)));
        assert_eq!((field.presented.width, field.presented.height), (640, 360));

        let fallback = renderer
            .render_configured(
                &guest,
                &settings,
                PlatinumScene::Unmapped,
                BattleFormat::Single,
                BattleUiPage::Entry,
            )
            .expect("usar fallback para cena sem receita");
        assert!(matches!(
            fallback.plan,
            ScenePlan::DualScreenFallback { .. }
        ));
        assert_eq!(
            (fallback.presented.width, fallback.presented.height),
            (256, 384)
        );
    }

    #[test]
    fn invalid_application_settings_are_rejected_before_changing_host_layout() {
        let guest = guest_with_text_bg();
        let original = PresentationLayout::default();
        let mut renderer = Hardware2dHostSession::new(original);
        let mut settings = ApplicationSettings::default();
        settings.screen.gap = 1000;

        let result = renderer.render_configured(
            &guest,
            &settings,
            PlatinumScene::Field,
            BattleFormat::Single,
            BattleUiPage::Entry,
        );
        assert!(matches!(
            result,
            Err(super::Hardware2dHostError::InvalidSettings(_))
        ));
        assert_eq!(renderer.layout(), original);
    }

    #[test]
    fn unmapped_scene_keeps_the_classic_dual_canvas() {
        let guest = guest_with_text_bg();
        let mut renderer = Hardware2dHostSession::new(PresentationLayout::default());
        let frame = renderer
            .render_unified(
                &guest,
                UnifiedPresentationMode::OneScreenRemaster,
                PlatinumScene::Unmapped,
                BattleFormat::Single,
                BattleUiPage::Entry,
            )
            .expect("fallback dual");

        assert!(matches!(frame.plan, ScenePlan::DualScreenFallback { .. }));
        assert_eq!((frame.presented.width, frame.presented.height), (256, 384));
    }

    #[test]
    fn repeated_frames_reuse_vram_maps_and_follow_palette_writes() {
        let mut guest = guest_with_text_bg();
        let mut renderer = Hardware2dHostSession::new(PresentationLayout::default());

        let first = renderer.render(&guest).expect("primeiro quadro");
        assert_eq!(first.main.pixels[0], [255, 0, 0, 255]);
        let first_generation = renderer.vram_generation();

        guest
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(DS_PALETTE_RAM_BASE + 2),
                &0x03E0_u16.to_le_bytes(),
            )
            .expect("atualizar a paleta em guest memory");
        let second = renderer.render(&guest).expect("segundo quadro");

        assert_eq!(second.main.pixels[0], [0, 255, 0, 255]);
        assert_eq!(renderer.vram_generation(), first_generation);
    }
}
