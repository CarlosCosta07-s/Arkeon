//! Ponte entre o worker de display e a composição Platinum na thread da janela.
//!
//! O worker temporal só atualiza o frame pendente e acorda Winit. O compositor
//! GX/Eidos permanece dentro de PlatinumFrameRenderQueue, que deve ser mantido
//! na thread principal e drenado por WindowHost::run_with_frame_callback. Assim,
//! nenhum estado de backend 3D que não seja Send atravessa threads.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use arkeon_engine::GameRuntime;
use arkeon_engine::idle_frame_pump::IdleFrameCallbacks;
use arkeon_engine::settings::ApplicationSettings;

use crate::{
    Hardware2dHostSession, HostRenderHandle, PlatinumFrameHostError, PlatinumFrameHostOutput,
    PlatinumFrameHostRequest, PlatinumFrameHostSession,
};

/// Callback leve e thread-safe usado por IdleFramePump no worker de display.
///
/// Ele não acessa GuestMemorySession nem executa o compositor. Somente publica
/// o número do frame mais recente e acorda o event loop principal.
pub struct PlatinumIdleFrameCallbacks {
    pending_frame: Arc<AtomicU64>,
    tick_pending: Arc<std::sync::atomic::AtomicBool>,
    output: Option<HostRenderHandle>,
    last_signal_error: Arc<Mutex<Option<String>>>,
}

impl std::fmt::Debug for PlatinumIdleFrameCallbacks {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PlatinumIdleFrameCallbacks")
            .field("has_window_notifier", &self.output.is_some())
            .field("pending_frame", &self.pending_frame.load(Ordering::Acquire))
            .finish_non_exhaustive()
    }
}

impl IdleFrameCallbacks for PlatinumIdleFrameCallbacks {
    fn begin_frame(&mut self, _frame_number: u64) {
        // Input/gameplay é publicado pelo executor Nitro; este sinalizador não
        // inventa estado de controle nem avança lógica de jogo.
    }

    fn commit_vblank(&mut self, _frame_number: u64) {
        // O worker de display atualiza DISPSTAT/VCOUNT; commits específicos do
        // jogo continuam pertencendo ao loop Nitro.
    }

    fn render(&mut self, frame_number: u64) {
        // Coalesce frames quando o event loop/GPU está mais lento que o clock DS.
        self.pending_frame.store(frame_number, Ordering::Release);
        if let Some(output) = &self.output
            && !self.tick_pending.swap(true, Ordering::AcqRel)
            && let Err(error) = output.request_frame_callback()
        {
            self.tick_pending.store(false, Ordering::Release);
            *self
                .last_signal_error
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(error.to_string());
        }
    }
}

/// Consumidor não-Send de frames pendentes, mantido na thread principal da janela.
///
/// PlatinumFrameHostSession contém estado de backend GX/Eidos que deve
/// permanecer no contexto da thread que o criou. Chame render_pending dentro
/// do callback de WindowHost::run_with_frame_callback, nunca no worker temporal.
pub struct PlatinumFrameRenderQueue {
    runtime: Arc<GameRuntime>,
    frame_host: PlatinumFrameHostSession,
    settings: ApplicationSettings,
    request: PlatinumFrameHostRequest,
    output: Option<HostRenderHandle>,
    pending_frame: Arc<AtomicU64>,
    tick_pending: Arc<std::sync::atomic::AtomicBool>,
    last_signal_error: Arc<Mutex<Option<String>>>,
    last_render_error: Option<String>,
    last_rendered_frame: Option<u64>,
}

impl std::fmt::Debug for PlatinumFrameRenderQueue {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PlatinumFrameRenderQueue")
            .field("request", &self.request)
            .field("has_presenter", &self.output.is_some())
            .field("last_rendered_frame", &self.last_rendered_frame)
            .field("pending_frame", &self.pending_frame.load(Ordering::Acquire))
            .finish_non_exhaustive()
    }
}

impl PlatinumFrameRenderQueue {
    /// Cria o callback worker e o consumidor da thread principal em conjunto.
    ///
    /// O chamador deve guardar o consumidor na thread que criou o compositor e
    /// passá-lo a WindowHost::run_with_frame_callback. A cena e o orçamento GX
    /// são explícitos; nenhuma suposição sobre Field/Battle é feita aqui.
    pub fn new(
        runtime: Arc<GameRuntime>,
        presentation: Hardware2dHostSession,
        settings: ApplicationSettings,
        request: PlatinumFrameHostRequest,
        output: Option<HostRenderHandle>,
    ) -> Result<(PlatinumIdleFrameCallbacks, Self), PlatinumFrameHostError> {
        let frame_host = PlatinumFrameHostSession::new(presentation)?;
        let pending_frame = Arc::new(AtomicU64::new(0));
        let tick_pending = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let last_signal_error = Arc::new(Mutex::new(None));

        let callbacks = PlatinumIdleFrameCallbacks {
            pending_frame: Arc::clone(&pending_frame),
            tick_pending: Arc::clone(&tick_pending),
            output: output.clone(),
            last_signal_error: Arc::clone(&last_signal_error),
        };
        let queue = Self {
            runtime,
            frame_host,
            settings,
            request,
            output,
            pending_frame,
            tick_pending,
            last_signal_error,
            last_render_error: None,
            last_rendered_frame: None,
        };
        Ok((callbacks, queue))
    }

    /// Compõe o frame mais recente, se houver, no contexto da thread principal.
    ///
    /// Frames intermediários são coalescidos: o compositor trabalha sempre na
    /// amostra mais recente disponível quando o event loop acorda. O worker DS
    /// continua avançando independentemente, e os pedidos IF continuam latched.
    pub fn render_pending(&mut self) -> Result<Option<u64>, String> {
        self.tick_pending.store(false, Ordering::Release);
        let frame_number = self.pending_frame.swap(0, Ordering::AcqRel);
        if frame_number == 0 {
            return Ok(None);
        }

        let rendered: Result<PlatinumFrameHostOutput, String> = self
            .runtime
            .with_platinum_guest_memory_mut(|guest| match self.output.as_ref() {
                Some(output) => self.frame_host.render_configured_and_submit(
                    guest,
                    &self.settings,
                    self.request,
                    output,
                ),
                None => self
                    .frame_host
                    .render_configured(guest, &self.settings, self.request),
            })
            .map_err(|error| format!("sessão guest Platinum no frame {frame_number}: {error}"))?;

        if let Err(error) = rendered {
            let error =
                format!("composição/apresentação Platinum no frame {frame_number}: {error}");
            self.last_render_error = Some(error.clone());
            return Err(error);
        }

        self.last_render_error = None;
        self.last_rendered_frame = Some(frame_number);
        Ok(Some(frame_number))
    }

    /// Frame mais recente que chegou à composição/submissão.
    #[must_use]
    pub const fn last_rendered_frame(&self) -> Option<u64> {
        self.last_rendered_frame
    }

    /// Retira o último erro de render ou de notificação do event loop.
    #[must_use]
    pub fn take_last_render_error(&mut self) -> Option<String> {
        self.last_render_error.take().or_else(|| {
            self.last_signal_error
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take()
        })
    }

    /// Indica se há um frame aguardando para ser composto.
    #[must_use]
    pub fn has_pending_frame(&self) -> bool {
        self.pending_frame.load(Ordering::Acquire) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::PlatinumFrameRenderQueue;
    use arkeon_engine::GameRuntime;
    use arkeon_engine::battle_remaster::{BattleFormat, BattleUiPage};
    use arkeon_engine::idle_frame_pump::IdleFrameCallbacks;
    use arkeon_engine::settings::ApplicationSettings;
    use arkeon_engine::unified_view::PlatinumScene;
    use arkeon_renderer::present::{PresentationLayout, ScreenArrangement};
    use std::sync::Arc;

    #[test]
    fn render_queue_reports_missing_guest_without_fabricating_a_frame() {
        let runtime = Arc::new(GameRuntime::new());
        let presentation = super::Hardware2dHostSession::new(PresentationLayout::Dual {
            arrangement: ScreenArrangement::Stacked,
            gap: 0,
            swap_screens: false,
        });
        let (mut callbacks, mut queue) = PlatinumFrameRenderQueue::new(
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

        assert!(queue.has_pending_frame());
        assert!(queue.render_pending().unwrap_err().contains("sessão guest"));
        assert_eq!(queue.last_rendered_frame(), None);
        assert!(!queue.has_pending_frame());
    }

    #[test]
    fn new_frame_replaces_an_older_unconsumed_frame() {
        let runtime = Arc::new(GameRuntime::new());
        let presentation = super::Hardware2dHostSession::new(PresentationLayout::Dual {
            arrangement: ScreenArrangement::Stacked,
            gap: 0,
            swap_screens: false,
        });
        let (mut callbacks, queue) = PlatinumFrameRenderQueue::new(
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

        callbacks.render(4);
        callbacks.render(8);
        assert!(queue.has_pending_frame());
        assert_eq!(queue.pending_frame.load(Ordering::Acquire), 8);
    }
}
