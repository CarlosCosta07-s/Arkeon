//! Sessão composta do quadro Platinum: FIFO GX, framebuffer 3D e compositor 2D.
//!
//! Esta camada mantém o renderer independente do loop de jogo. O adaptador
//! externo avança a lógica guest e chama render_configured na fronteira do frame;
//! o método drena o orçamento GX, atualiza o framebuffer de saída e injeta-o
//! como BG0 no compositor 2D.

use core::fmt::{self, Display, Formatter};
use std::error::Error;

use arkeon_engine::battle_remaster::{BattleFormat, BattleUiPage};
use arkeon_engine::guest_memory::GuestMemorySession;
use arkeon_engine::settings::ApplicationSettings;
use arkeon_engine::unified_view::PlatinumScene;

use crate::{
    GxGeometryDrainReport, GxGeometryHostError, GxGeometryHostSession, Hardware2dHostError,
    Hardware2dHostSession, Hardware2dUnifiedFrame, HostRenderHandle, UnifiedSceneRequest,
};

/// Erro ao processar ou apresentar um quadro Platinum.
#[derive(Debug)]
pub enum PlatinumFrameHostError {
    /// O consumo da FIFO ou a execução dos comandos GX falhou.
    Geometry(GxGeometryHostError),
    /// O compositor 2D ou o presenter host falhou.
    Presentation(Hardware2dHostError),
}

impl Display for PlatinumFrameHostError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Geometry(error) => write!(formatter, "Geometry Engine host: {error}"),
            Self::Presentation(error) => write!(formatter, "apresentação Platinum: {error}"),
        }
    }
}

impl Error for PlatinumFrameHostError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Geometry(error) => Some(error),
            Self::Presentation(error) => Some(error),
        }
    }
}

impl From<GxGeometryHostError> for PlatinumFrameHostError {
    fn from(error: GxGeometryHostError) -> Self {
        Self::Geometry(error)
    }
}

impl From<Hardware2dHostError> for PlatinumFrameHostError {
    fn from(error: Hardware2dHostError) -> Self {
        Self::Presentation(error)
    }
}

/// Dados de cena e orçamento para processar um quadro Platinum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumFrameHostRequest {
    /// Cena que será apresentada.
    pub scene: PlatinumScene,
    /// Formação da batalha quando scene for Battle.
    pub battle_format: BattleFormat,
    /// Página da interface de batalha.
    pub battle_page: BattleUiPage,
    /// Máximo de entradas retiradas do PIPE nesta chamada.
    pub max_fifo_entries: usize,
}

impl PlatinumFrameHostRequest {
    /// Cria uma requisição explícita de cena e orçamento GX.
    #[must_use]
    pub const fn new(
        scene: PlatinumScene,
        battle_format: BattleFormat,
        battle_page: BattleUiPage,
        max_fifo_entries: usize,
    ) -> Self {
        Self {
            scene,
            battle_format,
            battle_page,
            max_fifo_entries,
        }
    }
}

/// Resultado do processamento GX e da composição 2D de um quadro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatinumFrameHostOutput {
    /// Resultado do orçamento de consumo da FIFO GX.
    pub geometry: GxGeometryDrainReport,
    /// Cena 2D final, incluindo BG0 3D quando DISPCNT o habilita.
    pub presentation: Hardware2dUnifiedFrame,
}

/// Sessão host que conecta o consumidor GX ao compositor DS/One Screen.
pub struct PlatinumFrameHostSession {
    geometry: GxGeometryHostSession,
    presentation: Hardware2dHostSession,
}

impl PlatinumFrameHostSession {
    /// Cria a sessão com o compositor 2D já configurado pelo chamador.
    ///
    /// # Errors
    ///
    /// Retorna erro se os framebuffers internos da Geometry Engine não puderem
    /// ser alocados.
    pub fn new(presentation: Hardware2dHostSession) -> Result<Self, PlatinumFrameHostError> {
        Ok(Self {
            geometry: GxGeometryHostSession::new()?,
            presentation,
        })
    }

    /// Drena até max_fifo_entries e compõe o quadro com o framebuffer 3D atual.
    ///
    /// O chamador deve publicar as escritas guest e confirmar o VBlank antes
    /// de chamar este método. Uma instrução que ainda não recebeu todos os
    /// parâmetros permanece no assembler GX para a próxima chamada.
    ///
    /// # Errors
    ///
    /// Retorna erro se o consumidor GX, o compositor 2D ou a validação das
    /// preferências falhar.
    pub fn render_configured(
        &mut self,
        guest: &mut GuestMemorySession,
        settings: &ApplicationSettings,
        request: PlatinumFrameHostRequest,
    ) -> Result<PlatinumFrameHostOutput, PlatinumFrameHostError> {
        let geometry = self
            .geometry
            .drain_guest_fifo(guest, request.max_fifo_entries)?;
        let presentation = self.presentation.render_configured_with_main_3d(
            guest,
            settings,
            request.scene,
            request.battle_format,
            request.battle_page,
            Some(self.geometry.front_buffer()),
        )?;

        Ok(PlatinumFrameHostOutput {
            geometry,
            presentation,
        })
    }

    /// Variante que também envia o canvas composto ao presenter da janela.
    ///
    /// # Errors
    ///
    /// Retorna erro se o consumo GX, o compositor ou a submissão à janela falhar.
    pub fn render_configured_and_submit(
        &mut self,
        guest: &mut GuestMemorySession,
        settings: &ApplicationSettings,
        request: PlatinumFrameHostRequest,
        output: &HostRenderHandle,
    ) -> Result<PlatinumFrameHostOutput, PlatinumFrameHostError> {
        let geometry = self
            .geometry
            .drain_guest_fifo(guest, request.max_fifo_entries)?;
        let request = UnifiedSceneRequest::new(
            request.scene,
            request.battle_format,
            request.battle_page,
        )
        .with_main_bg0_3d(self.geometry.front_buffer());
        let presentation = self
            .presentation
            .render_configured_with_main_3d_and_submit(guest, settings, request, output)?;

        Ok(PlatinumFrameHostOutput {
            geometry,
            presentation,
        })
    }

    /// Referência ao consumidor GX para telemetria e inspeção.
    #[must_use]
    pub const fn geometry(&self) -> &GxGeometryHostSession {
        &self.geometry
    }

    /// Acesso mutável ao consumidor GX, por exemplo para executar um orçamento
    /// de comandos separado da composição deste quadro.
    pub fn geometry_mut(&mut self) -> &mut GxGeometryHostSession {
        &mut self.geometry
    }

    /// Acesso ao compositor persistente para consultar o layout ou a geração VRAM.
    #[must_use]
    pub const fn presentation(&self) -> &Hardware2dHostSession {
        &self.presentation
    }

    /// Acesso mutável ao compositor persistente.
    pub fn presentation_mut(&mut self) -> &mut Hardware2dHostSession {
        &mut self.presentation
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arkeon_ds_services::geometry_fifo::GX_GXFIFO_ADDRESS_BASE;
    use arkeon_engine::guest_memory::{GuestAddress, GuestMemoryDomain};
    use arkeon_engine::unified_view::ScenePlan;
    use arkeon_renderer::present::{PresentationLayout, ScreenArrangement};

    #[test]
    fn composed_frame_drains_swap_and_uses_the_current_gx_framebuffer() {
        let mut guest = GuestMemorySession::new(32, 16);
        let gxfifo = GuestAddress::new(GX_GXFIFO_ADDRESS_BASE);
        guest
            .write_u32_le(GuestMemoryDomain::Arm9, gxfifo, 0x50)
            .unwrap();
        guest
            .write_u32_le(GuestMemoryDomain::Arm9, gxfifo, 0)
            .unwrap();

        let presentation = Hardware2dHostSession::new(PresentationLayout::Dual {
            arrangement: ScreenArrangement::Stacked,
            gap: 0,
            swap_screens: false,
        });
        let mut host = PlatinumFrameHostSession::new(presentation).unwrap();
        let output = host
            .render_configured(
                &mut guest,
                &ApplicationSettings::default(),
                PlatinumFrameHostRequest::new(
                    PlatinumScene::Field,
                    BattleFormat::Single,
                    BattleUiPage::Action,
                    1,
                ),
            )
            .unwrap();

        assert_eq!(output.geometry.entries_consumed, 1);
        assert_eq!(output.geometry.frame_boundaries, 1);
        assert_eq!(output.presentation.plan, ScenePlan::DualScreen);
        assert_eq!(output.presentation.presented.width, 256);
        assert_eq!(output.presentation.presented.height, 384);
    }
}
