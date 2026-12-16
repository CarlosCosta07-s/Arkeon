//! Pump de bordas do display dirigido exclusivamente pelo contexto Nitro idle.
//!
//! NitroMain continua sendo o único loop de gameplay. Quando todas as threads
//! Nitro aguardam, o host processa uma borda física por chamada do halt hook;
//! o dispatcher entrega as IRQs somente depois que o hook retorna.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use arkeon_ds_services::{
    IrqMask, OsThreadHostRuntime, OsThreadIdlePump, OsThreadQueueId, OsThreadSchedulerError,
};

use crate::GameRuntime;
use crate::frame_pacer::{RESYNC_AFTER_LATE_FRAMES, rounded_frame_nanos};
use crate::os_tick::HostMonotonicClock;
use crate::scanline_clock::{
    ScanlineClock, ScanlineDeadline, ScanlineEdge, VISIBLE_SCANLINES_PER_FRAME,
};
use crate::timer3::Timer3ClockError;

/// Estratégia de espera do host até a próxima borda do display DS.
pub trait FrameWaiter: Send + Sync + 'static {
    /// Aguarda, aproximadamente, a duração informada.
    ///
    /// A próxima borda permanece ancorada no clock absoluto do DS. Atrasos do
    /// waiter não deslocam as bordas seguintes; o pump as recupera em ordem.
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

fn default_frame_waiter() -> Arc<dyn FrameWaiter> {
    #[cfg(target_os = "windows")]
    {
        Arc::new(crate::windows_frame_waiter::WindowsHighResolutionFrameWaiter::new())
    }
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        Arc::new(crate::posix_frame_waiter::PosixMonotonicFrameWaiter)
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "android")))]
    {
        Arc::new(ThreadSleepFrameWaiter)
    }
}

/// Etapas de plataforma executadas quando o jogo está em Halt.
pub trait IdleFrameCallbacks: Send + 'static {
    /// Atualiza entrada e dispositivos antes do commit de VBlank.
    ///
    /// Este callback não executa gameplay: NitroMain continua responsável pela
    /// lógica do jogo, enquanto este ponto atualiza somente a camada host.
    fn begin_frame(&mut self, frame_number: u64);

    /// Confirma os registros/buffers de vídeo que só mudam em VBlank.
    fn commit_vblank(&mut self, frame_number: u64);

    /// Renderiza o estado confirmado para os buffers nativos do host.
    fn render(&mut self, frame_number: u64);
}

struct IdleFrameState<C> {
    callbacks: C,
    clock: HostMonotonicClock,
    scanline_clock: ScanlineClock,
    display_frame_base: u64,
    pending_deadline: Option<ScanlineDeadline>,
    issued_frames: u64,
    resynchronizations: u64,
    last_timer_error: Option<Timer3ClockError>,
    last_dispatched_irqs: IrqMask,
}

fn lock_state<C>(state: &Mutex<IdleFrameState<C>>) -> MutexGuard<'_, IdleFrameState<C>> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Erros ao configurar o ciclo idle do boot nativo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdleFramePumpError {
    /// A máscara de VBlank é necessária para o fallback sem sessão guest.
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

/// Mantém ativo o halt hook que produz bordas do display durante o idle.
pub struct IdleFramePump<C: IdleFrameCallbacks> {
    host_pump: OsThreadIdlePump,
    state: Arc<Mutex<IdleFrameState<C>>>,
}

impl<C: IdleFrameCallbacks> IdleFramePump<C> {
    /// Instala o produtor de bordas no host idle da sessão.
    ///
    /// O pump não chama uma etapa de gameplay. Ele publica a posição DISPSTAT /
    /// VCOUNT em HBlank e início de scanline; na linha 192 confirma e renderiza
    /// o frame. Com sessão Platinum ativa, a própria configuração DISPSTAT
    /// controla quais pedidos IF serão gerados. Sem sessão, usa o VBlank
    /// fornecido como fallback. O handle deve permanecer vivo até o teardown.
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
            default_frame_waiter(),
        )
    }

    /// Instala o pump com uma estratégia de espera fornecida pela plataforma.
    ///
    /// Windows pode injetar um waiter baseado em temporizador de alta resolução;
    /// Linux e Android podem selecionar mecanismos nativos próprios. Cada prazo
    /// é calculado a partir do clock DS absoluto, e a sequência de bordas não
    /// deriva quando o waiter acorda depois do prazo.
    ///
    /// # Errors
    ///
    /// Retorna erro se a máscara de fallback for vazia ou o scheduler recusar
    /// a criação do hook idle.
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
        let display_frame_base = runtime.completed_frame_count();
        let state = Arc::new(Mutex::new(IdleFrameState {
            callbacks,
            clock,
            scanline_clock: ScanlineClock::new(epoch),
            display_frame_base,
            pending_deadline: None,
            issued_frames: 0,
            resynchronizations: 0,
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
                    let (deadline, display_frame_base, remaining_nanos, prime_frame) = {
                        let mut state = lock_state(&callback_state);
                        let now = state.clock.elapsed_nanos();
                        let mut prime_frame = None;

                        if state.pending_deadline.is_none() {
                            // Prime DISPSTAT/VCOUNT at the epoch before the
                            // first HBlank, so the first edge is not lost.
                            prime_frame = Some(state.display_frame_base);
                            let epoch = state.scanline_clock.epoch_nanos();
                            state.pending_deadline = Some(
                                state
                                    .scanline_clock
                                    .next_deadline(epoch)
                                    .expect("primeiro prazo de scanline deve ser válido"),
                            );
                        }

                        let pending = state
                            .pending_deadline
                            .expect("o prazo de scanline deve estar reservado");
                        let lateness = u128::from(now.saturating_sub(pending.deadline_nanos));
                        if lateness > rounded_frame_nanos(RESYNC_AFTER_LATE_FRAMES) {
                            // Do not replay seconds of stale HBlank/VCOUNT
                            // edges after suspend or debugger pauses. Resume at
                            // the next logical display frame, never backwards.
                            state.resynchronizations = state
                                .resynchronizations
                                .checked_add(1)
                                .expect("contador de reancoragens esgotado");
                            let next_frame = callback_runtime
                                .completed_frame_count()
                                .checked_add(1)
                                .expect("contador de frames do runtime esgotado");
                            state.display_frame_base = next_frame;
                            state.scanline_clock = ScanlineClock::new(now);
                            state.pending_deadline = Some(
                                state
                                    .scanline_clock
                                    .next_deadline(now)
                                    .expect("prazo após reancoragem deve ser válido"),
                            );
                            prime_frame = Some(next_frame);
                        }

                        let deadline = state
                            .pending_deadline
                            .expect("o prazo de scanline deve estar reservado");
                        (
                            deadline,
                            state.display_frame_base,
                            deadline.deadline_nanos.saturating_sub(now),
                            prime_frame,
                        )
                    };

                    // A amostra inicial (ou a recuperação após pausa longa) é
                    // uma borda de início de linha. Retornar agora permite que
                    // o dispatcher trate a IRQ antes de esperar o próximo HBlank.
                    if let Some(frame) = prime_frame {
                        callback_runtime
                            .update_platinum_display_timing(frame, 0, 0)
                            .expect("posição inicial do display DS deve ser válida");
                        return;
                    }

                    if remaining_nanos > 0 {
                        callback_waiter.wait_for(Duration::from_nanos(remaining_nanos));
                    }

                    // Timer 3 é independente do display; amostrá-lo em cada
                    // borda sub-frame evita depender exclusivamente de VBlank.
                    if let Err(error) = crate::timer3_ffi::request_host_timer3_irq()
                        && error != Timer3ClockError::NotStarted
                    {
                        lock_state(&callback_state).last_timer_error = Some(error);
                    }

                    let display_frame = display_frame_base
                        .checked_add(deadline.frame)
                        .expect("índice guest de frame esgotado");
                    let timing_events = callback_runtime
                        .update_platinum_display_timing(
                            display_frame,
                            deadline.line,
                            deadline.cycle_in_line,
                        )
                        .expect("borda temporal do display DS deve ser válida");

                    let is_vblank_start = deadline.edge == ScanlineEdge::ScanlineStart
                        && u64::from(deadline.line) == VISIBLE_SCANLINES_PER_FRAME;
                    if is_vblank_start {
                        let frame = callback_runtime
                            .completed_frame_count()
                            .checked_add(1)
                            .expect("contador de frames do runtime esgotado");
                        lock_state(&callback_state).callbacks.begin_frame(frame);

                        let commit_state = Arc::clone(&callback_state);
                        let render_state = Arc::clone(&callback_state);
                        if timing_events.is_some() {
                            // DISPSTAT/IF was updated above. Do not synthesize
                            // a second VBlank request: its enable bit belongs
                            // to the original guest register state.
                            callback_runtime.complete_display_frame_after_render(
                                move |frame_number| {
                                    lock_state(&commit_state)
                                        .callbacks
                                        .commit_vblank(frame_number);
                                },
                                move |frame_number| {
                                    lock_state(&render_state).callbacks.render(frame_number);
                                },
                            );
                        } else {
                            // Headless/synthetic fallback without an attached
                            // ARM9 session. This preserves the legacy contract.
                            callback_runtime
                                .prepare_vblank_after_render(
                                    vblank_mask,
                                    move |frame_number| {
                                        lock_state(&commit_state)
                                            .callbacks
                                            .commit_vblank(frame_number);
                                    },
                                    move |frame_number| {
                                        lock_state(&render_state).callbacks.render(frame_number);
                                    },
                                )
                                .expect("máscara VBlank validada ao iniciar o pump");
                        }

                        let mut state = lock_state(&callback_state);
                        state.issued_frames = state
                            .issued_frames
                            .checked_add(1)
                            .expect("contador de frames emitidos esgotado");
                    }

                    // Continue from the previous physical edge, not from the
                    // late wake time, so missed edges are delivered one by one.
                    let mut state = lock_state(&callback_state);
                    state.pending_deadline = Some(
                        state
                            .scanline_clock
                            .next_deadline_after(deadline)
                            .expect("próxima borda de scanline deve ser válida"),
                    );
                },
                move || {
                    let delivered = return_runtime.dispatch_pending_platform_irqs();
                    lock_state(&return_state).last_dispatched_irqs = delivered;
                },
            )
            .map_err(IdleFramePumpError::Scheduler)?;

        Ok(Self { host_pump, state })
    }

    /// Quantidade de frames concluídos pelo provider de display.
    #[must_use]
    pub fn issued_frames(&self) -> u64 {
        lock_state(&self.state).issued_frames
    }

    /// Quantidade de reancoragens após pausas superiores a quatro frames.
    #[must_use]
    pub fn resynchronizations(&self) -> u64 {
        lock_state(&self.state).resynchronizations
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
