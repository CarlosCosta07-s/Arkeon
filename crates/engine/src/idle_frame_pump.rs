//! Frame pump dirigido exclusivamente pelo contexto Nitro idle.
//!
//! Diferente de FrameDriver, este pump não chama uma etapa de gameplay. O jogo
//! continua executando seu próprio NitroMain e só cede o token ao idle quando
//! entra em OS_WaitIrq. O idle aguarda a cadência física do DS, atualiza serviços
//! host, confirma VBlank, renderiza e então entrega a IRQ para acordar o jogo.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use arkeon_ds_services::{
    IrqMask, OsThreadHostRuntime, OsThreadIdlePump, OsThreadQueueId, OsThreadSchedulerError,
};

use crate::frame_pacer::FramePacer;
use crate::os_tick::HostMonotonicClock;
use crate::GameRuntime;

/// Etapas de plataforma executadas quando o jogo está em Halt.
pub trait IdleFrameCallbacks: Send + 'static {
    /// Atualiza entrada e dispositivos antes do limite de VBlank.
    ///
    /// Este callback não é o step do jogo: o código de gameplay permanece em
    /// NitroMain, e este ponto serve à camada host/ARM7/periféricos.
    fn begin_frame(&mut self, frame_number: u64);

    /// Confirma os registros/buffers de vídeo que só mudam em VBlank.
    fn commit_vblank(&mut self, frame_number: u64);

    /// Renderiza o estado confirmado para os buffers nativos do host.
    fn render(&mut self, frame_number: u64);
}

struct IdleFrameState<C> {
    callbacks: C,
    clock: HostMonotonicClock,
    pacer: FramePacer,
}

fn lock_state<C>(state: &Mutex<IdleFrameState<C>>) -> MutexGuard<'_, IdleFrameState<C>> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Erros ao configurar o ciclo idle do boot nativo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdleFramePumpError {
    /// O VBlank precisa de uma máscara de interrupção não vazia.
    EmptyVblankMask,
    /// O scheduler recusou a criação do host idle.
    Scheduler(OsThreadSchedulerError),
}

impl std::fmt::Display for IdleFramePumpError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyVblankMask => formatter.write_str("máscara VBlank vazia"),
            Self::Scheduler(error) => write!(formatter, "scheduler idle: {error}"),
        }
    }
}

impl std::error::Error for IdleFramePumpError {}

/// Mantém ativo o halt hook que produz os frames enquanto o jogo está ocioso.
pub struct IdleFramePump<C: IdleFrameCallbacks> {
    host_pump: OsThreadIdlePump,
    state: Arc<Mutex<IdleFrameState<C>>>,
}

impl<C: IdleFrameCallbacks> IdleFramePump<C> {
    /// Instala o produtor de frame no host idle da sessão.
    ///
    /// O pump só executa quando o scheduler seleciona a identidade idle. Ele
    /// espera os prazos absolutos de FramePacer (sem assumir 60 Hz), chama os
    /// callbacks de periféricos/commit/render e entrega VBlank depois da
    /// renderização. runtime deve ter um único produtor de VBlank durante a
    /// sessão. O handle retornado precisa permanecer vivo até o encerramento.
    pub fn start(
        runtime: Arc<GameRuntime>,
        threads: &OsThreadHostRuntime,
        wait_queue: OsThreadQueueId,
        vblank_mask: IrqMask,
        callbacks: C,
    ) -> Result<Self, IdleFramePumpError> {
        if vblank_mask.is_empty() {
            return Err(IdleFramePumpError::EmptyVblankMask);
        }

        let clock = HostMonotonicClock::new();
        let epoch = clock.elapsed_nanos();
        let state = Arc::new(Mutex::new(IdleFrameState {
            callbacks,
            clock,
            pacer: FramePacer::new(epoch),
        }));

        let callback_state = Arc::clone(&state);
        let callback_runtime = Arc::clone(&runtime);
        let host_pump = threads
            .spawn_idle_halt_hook(wait_queue, move || {
                let remaining_nanos = {
                    let mut state = lock_state(&callback_state);
                    let now = state.clock.elapsed_nanos();
                    let deadline = state
                        .pacer
                        .next_deadline(now)
                        .expect("relógio monotônico e prazo do frame devem ser válidos");
                    deadline.remaining_nanos(now)
                };
                if remaining_nanos > 0 {
                    thread::sleep(Duration::from_nanos(remaining_nanos));
                }

                let frame = callback_runtime
                    .completed_frame_count()
                    .checked_add(1)
                    .expect("contador de frames do runtime esgotado");
                {
                    let mut state = lock_state(&callback_state);
                    state.callbacks.begin_frame(frame);
                }

                callback_runtime
                    .signal_vblank_after_render(
                        vblank_mask,
                        |frame_number| {
                            lock_state(&callback_state)
                                .callbacks
                                .commit_vblank(frame_number);
                        },
                        |frame_number| {
                            lock_state(&callback_state)
                                .callbacks
                                .render(frame_number);
                        },
                    )
                    .expect("máscara VBlank validada ao iniciar o pump");
            })
            .map_err(IdleFramePumpError::Scheduler)?;

        Ok(Self {
            host_pump,
            state,
        })
    }

    /// Número de prazos de frame emitidos pelo pacer.
    #[must_use]
    pub fn issued_frames(&self) -> u64 {
        lock_state(&self.state).pacer.issued_frames()
    }

    /// Quantidade de reancoragens após pausas longas.
    #[must_use]
    pub fn resynchronizations(&self) -> u64 {
        lock_state(&self.state).pacer.resynchronizations()
    }

    /// Mantém o handle host observável no diagnóstico do proprietário.
    #[must_use]
    pub fn host_pump(&self) -> &OsThreadIdlePump {
        &self.host_pump
    }
}
