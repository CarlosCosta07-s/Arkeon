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

use crate::GameRuntime;
use crate::frame_pacer::{FrameDeadline, FramePacer};
use crate::os_tick::HostMonotonicClock;
use crate::timer3::Timer3ClockError;

/// Estratégia de espera do host até o próximo limite de frame DS.
pub trait FrameWaiter: Send + Sync + 'static {
    /// Aguarda, aproximadamente, a duração informada.
    ///
    /// A duração é recalculada a partir do relógio monotônico antes de cada
    /// frame. Implementações de plataforma devem evitar deriva acumulativa.
    fn wait_for(&self, duration: Duration);
}

/// Espera padrão portátil usando o temporizador da biblioteca padrão.
#[derive(Debug, Default, Clone, Copy)]
pub struct ThreadSleepFrameWaiter;

impl FrameWaiter for ThreadSleepFrameWaiter {
    fn wait_for(&self, duration: Duration) {
        thread::sleep(duration);
    }
}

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
    pending_deadline: Option<FrameDeadline>,
    last_timer_error: Option<Timer3ClockError>,
    last_dispatched_irqs: IrqMask,
}

fn lock_state<C>(state: &Mutex<IdleFrameState<C>>) -> MutexGuard<'_, IdleFrameState<C>> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Erros ao configurar o ciclo idle do boot nativo.
#[derive(Debug, Clone, PartialEq, Eq)]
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
        Self::start_with_waiter(
            runtime,
            threads,
            wait_queue,
            vblank_mask,
            callbacks,
            Arc::new(ThreadSleepFrameWaiter),
        )
    }

    /// Instala o pump com uma estratégia de espera fornecida pela plataforma.
    ///
    /// Windows pode injetar um waiter baseado em temporizador de alta resolução;
    /// Linux e Android podem selecionar mecanismos nativos próprios. A estratégia
    /// recebe somente a duração restante, enquanto o relógio monotônico e o
    /// FramePacer continuam sob controle do engine.
    ///
    /// # Errors
    ///
    /// Retorna erro se a máscara VBlank for vazia ou o scheduler recusar o hook.
    pub fn start_with_waiter(
        runtime: Arc<GameRuntime>,
        threads: &OsThreadHostRuntime,
        wait_queue: OsThreadQueueId,
        vblank_mask: IrqMask,
        callbacks: C,
        waiter: Arc<dyn FrameWaiter>,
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
            pending_deadline: None,
            last_timer_error: None,
            last_dispatched_irqs: IrqMask::new(0),
        }));

        let callback_state = Arc::clone(&state);
        let callback_runtime = Arc::clone(&runtime);
        let callback_waiter = Arc::clone(&waiter);
        let return_state = Arc::clone(&state);
        let return_runtime = Arc::clone(&runtime);
        let host_pump = threads
            .spawn_idle_halt_hook_with_return(
                wait_queue,
                move || {
                    let remaining_nanos = {
                        let mut state = lock_state(&callback_state);
                        let now = state.clock.elapsed_nanos();
                        if state.pending_deadline.is_none() {
                            state.pending_deadline =
                                Some(state.pacer.next_deadline(now).expect(
                                    "relógio monotônico e prazo do frame devem ser válidos",
                                ));
                        }
                        state
                            .pending_deadline
                            .expect("o prazo do frame acabou de ser reservado")
                            .remaining_nanos(now)
                    };
                    if remaining_nanos > 0 {
                        callback_waiter.wait_for(Duration::from_nanos(remaining_nanos));
                    }

                    // Timer 3 é um evento independente de VBlank. O overflow
                    // vira um pedido IF e será tomado no retorno deste halt hook.
                    if let Err(error) = crate::timer3_ffi::request_host_timer3_irq()
                        && error != Timer3ClockError::NotStarted
                    {
                        lock_state(&callback_state).last_timer_error = Some(error);
                    }

                    let frame = callback_runtime
                        .completed_frame_count()
                        .checked_add(1)
                        .expect("contador de frames do runtime esgotado");
                    {
                        let mut state = lock_state(&callback_state);
                        state.callbacks.begin_frame(frame);
                    }

                    // O pedido IF é levantado no limite de VBlank. O handler
                    // C só roda quando a callback retorna ao dispatcher do OS.
                    lock_state(&callback_state).pending_deadline = None;
                    callback_runtime
                        .prepare_vblank_after_render(
                            vblank_mask,
                            |frame_number| {
                                lock_state(&callback_state)
                                    .callbacks
                                    .commit_vblank(frame_number);
                            },
                            |frame_number| {
                                lock_state(&callback_state).callbacks.render(frame_number);
                            },
                        )
                        .expect("máscara VBlank validada ao iniciar o pump");
                },
                move || {
                    let delivered = return_runtime.dispatch_pending_platform_irqs();
                    lock_state(&return_state).last_dispatched_irqs = delivered;
                },
            )
            .map_err(IdleFramePumpError::Scheduler)?;

        Ok(Self { host_pump, state })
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

    /// Máscara de IRQs que o dispatcher tomou após o último retorno do halt hook.
    #[must_use]
    pub fn last_dispatched_irqs(&self) -> IrqMask {
        lock_state(&self.state).last_dispatched_irqs
    }

    /// Último erro ao observar o Timer 3; `NotStarted` é normal antes de Timer_Start.
    #[must_use]
    pub fn last_timer_error(&self) -> Option<Timer3ClockError> {
        lock_state(&self.state).last_timer_error
    }

    /// Mantém o handle host observável no diagnóstico do proprietário.
    #[must_use]
    pub fn host_pump(&self) -> &OsThreadIdlePump {
        &self.host_pump
    }
}
