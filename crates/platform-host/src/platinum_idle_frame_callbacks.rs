//! Adaptador do worker de display independente para o compositor Platinum.
//!
//! O worker de tempo/IdleFramePump chama estes callbacks no limite de frame.
//! A callback de render adquire a GuestMemorySession retida por GameRuntime,
//! drena GX e compõe/submete o frame. Não executa gameplay nem escolhe a cena:
//! o chamador fornece explicitamente PlatinumFrameHostRequest.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use arkeon_engine::GameRuntime;
use arkeon_engine::idle_frame_pump::IdleFrameCallbacks;
use arkeon_engine::settings::ApplicationSettings;

use crate::{
    Hardware2dHostSession, HostRenderHandle, PlatinumFrameHostError, PlatinumFrameHostOutput,
    PlatinumFrameHostRequest, PlatinumFrameHostSession,
};

/// Callbacks de apresentação que consomem o mesmo guest retido por GameRuntime.
pub struct PlatinumIdleFrameCallbacks {
    runtime: Arc<GameRuntime>,
    frame_host: Mutex<PlatinumFrameHostSession>,
    settings: ApplicationSettings,
    request: PlatinumFrameHostRequest,
    output: Option<HostRenderHandle>,
    last_render_error: Mutex<Option<String>>,
    last_rendered_frame: AtomicU64,
}

impl std::fmt::Debug for PlatinumIdleFrameCallbacks {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PlatinumIdleFrameCallbacks")
            .field("request", &self.request)
            .field("has_presenter", &self.output.is_some())
            .field(
                "last_rendered_frame",
                &self.last_rendered_frame.load(Ordering::Acquire),
            )
            .finish_non_exhaustive()
    }
}

impl PlatinumIdleFrameCallbacks {
    /// Cria o adaptador com compositor persistente e presenter opcional.
    ///
    /// A geometria 2D/3D do host é mantida entre frames. O callback não assume
    /// que a cena atual seja Field ou Battle: o chamador passa a requisição que
    /// corresponde ao estado de aplicação que já foi inicializado.
    pub fn new(
        runtime: Arc<GameRuntime>,
        presentation: Hardware2dHostSession,
        settings: ApplicationSettings,
        request: PlatinumFrameHostRequest,
        output: Option<HostRenderHandle>,
    ) -> Result<Self, PlatinumFrameHostError> {
        Ok(Self {
            runtime,
            frame_host: Mutex::new(PlatinumFrameHostSession::new(presentation)?),
            settings,
            request,
            output,
            last_render_error: Mutex::new(None),
            last_rendered_frame: AtomicU64::new(0),
        })
    }

    /// Número do último frame que chegou à composição e ao presenter (se houver).
    #[must_use]
    pub fn last_rendered_frame(&self) -> Option<u64> {
        let frame = self.last_rendered_frame.load(Ordering::Acquire);
        (frame != 0).then_some(frame)
    }

    /// Retira o último erro de acesso ao guest, renderização ou submissão.
    #[must_use]
    pub fn take_last_render_error(&self) -> Option<String> {
        self.last_render_error
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    fn render_guest_frame(&self, frame_number: u64) -> Result<PlatinumFrameHostOutput, String> {
        let mut frame_host = self
            .frame_host
            .lock()
            .unwrap_or_else(PoisonError::into_inner);

        let rendered = self
            .runtime
            .with_platinum_guest_memory_mut(|guest| match self.output.as_ref() {
                Some(output) => frame_host.render_configured_and_submit(
                    guest,
                    &self.settings,
                    self.request,
                    output,
                ),
                None => frame_host.render_configured(guest, &self.settings, self.request),
            })
            .map_err(|error| format!("sessão guest Platinum no frame {frame_number}: {error}"))?;

        rendered.map_err(|error| {
            format!("composição/apresentação Platinum no frame {frame_number}: {error}")
        })
    }
}

impl IdleFrameCallbacks for PlatinumIdleFrameCallbacks {
    fn begin_frame(&mut self, _frame_number: u64) {
        // A entrada guest e o estado de gameplay são publicados pelo executor
        // Nitro; este adaptador não inventa estado de input nem avança gameplay.
    }

    fn commit_vblank(&mut self, _frame_number: u64) {
        // O commit MMIO de DISPSTAT/VCOUNT pertence ao worker de display e ao
        // GameRuntime; buffers específicos do jogo serão confirmados pelo loop Nitro.
    }

    fn render(&mut self, frame_number: u64) {
        match self.render_guest_frame(frame_number) {
            Ok(_) => {
                self.last_rendered_frame
                    .store(frame_number, Ordering::Release);
                *self
                    .last_render_error
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = None;
            }
            Err(error) => {
                *self
                    .last_render_error
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = Some(error);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PlatinumIdleFrameCallbacks;
    use arkeon_engine::GameRuntime;
    use arkeon_engine::battle_remaster::{BattleFormat, BattleUiPage};
    use arkeon_engine::settings::ApplicationSettings;
    use arkeon_engine::unified_view::PlatinumScene;
    use arkeon_renderer::present::{PresentationLayout, ScreenArrangement};
    use std::sync::Arc;

    #[test]
    fn renderer_reports_missing_guest_without_fabricating_a_frame() {
        let runtime = Arc::new(GameRuntime::new());
        let presentation = super::Hardware2dHostSession::new(PresentationLayout::Dual {
            arrangement: ScreenArrangement::Stacked,
            gap: 0,
            swap_screens: false,
        });
        let mut callbacks = PlatinumIdleFrameCallbacks::new(
            runtime,
            presentation,
            ApplicationSettings::default(),
            super::PlatinumFrameHostRequest::new(
                PlatinumScene::Field,
                BattleFormat::Single,
                BattleUiPage::Action,
                128,
            ),
            None,
        )
        .expect("criar compositor Platinum");

        callbacks.begin_frame(1);
        callbacks.commit_vblank(1);
        callbacks.render(1);

        assert_eq!(callbacks.last_rendered_frame(), None);
        let error = callbacks
            .take_last_render_error()
            .expect("a ausência de guest deve ser relatada");
        assert!(error.contains("sessão ARM9") || error.contains("sessão guest"));
    }
}
