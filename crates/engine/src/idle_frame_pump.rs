//! Worker host para o relógio de display DS e hook Nitro Idle para despacho de IRQ.
//!
//! NitroMain continua sendo o único loop de gameplay. Um worker host independente
//! avança DISPSTAT/VCOUNT e confirma/renderiza frames mesmo enquanto uma thread
//! guest possui o run-token. O contexto Nitro Idle apenas aguarda um sinal e toma
//! pedidos IF quando o scheduler lhe entrega o token; callbacks C nunca rodam no
//! produtor temporal sob o borrow da memória guest.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::thread::JoinHandle;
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

/// Etapas de plataforma executadas pelo worker de display no limite de VBlank.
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

#[derive(Debug, Default)]
struct IdleWakeState {
    pending: bool,
    stopped: bool,
}

/// Sinal latched entre o worker temporal independente e o contexto Nitro Idle.
#[derive(Debug, Default, Clone)]
struct IdleWakeSignal {
    state: Arc<(Mutex<IdleWakeState>, Condvar)>,
}

impl IdleWakeSignal {
    fn notify(&self) {
        let (lock, changed) = &*self.state;
        let mut state = lock.lock().unwrap_or_else(PoisonError::into_inner);
        if !state.stopped {
            state.pending = true;
            changed.notify_one();
        }
    }

    fn wait(&self) {
        let (lock, changed) = &*self.state;
        let mut state = lock.lock().unwrap_or_else(PoisonError::into_inner);
        while !state.pending && !state.stopped {
            state = changed.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
        state.pending = false;
    }

    fn stop(&self) {
        let (lock, changed) = &*self.state;
        let mut state = lock.lock().unwrap_or_else(PoisonError::into_inner);
        state.stopped = true;
        changed.notify_all();
    }
}

/// Worker de tempo/display que não depende do token Nitro Idle.
struct DisplayClockWorker {
    stop: Arc<AtomicBool>,
    wake_signal: IdleWakeSignal,
    worker: Option<JoinHandle<()>>,
}

impl DisplayClockWorker {
    fn stop_and_join(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.wake_signal.stop();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for DisplayClockWorker {
    fn drop(&mut self) {
        self.stop_and_join();
    }
}

fn display_clock_worker_loop<C: IdleFrameCallbacks>(
    runtime: Arc<GameRuntime>,
    state: Arc<Mutex<IdleFrameState<C>>>,
    waiter: Arc<dyn FrameWaiter>,
    wake_signal: IdleWakeSignal,
    stop: Arc<AtomicBool>,
    vblank_mask: IrqMask,
) {
    while !stop.load(Ordering::Acquire) {
        let (deadline, display_frame_base, remaining_nanos, prime_frame) = {
            let mut state = lock_state(&state);
            let now = state.clock.elapsed_nanos();
            let mut prime_frame = None;

            if state.pending_deadline.is_none() {
                // Inicializa DISPSTAT/VCOUNT na linha zero antes do primeiro HBlank.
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
                // Não reproduzir segundos de bordas HBlank/VCOUNT atrasadas após
                // suspensão ou pausa do depurador; retomar no próximo frame lógico.
                state.resynchronizations = state
                    .resynchronizations
                    .checked_add(1)
                    .expect("contador de reancoragens esgotado");
                let next_frame = runtime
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

        if let Some(frame) = prime_frame {
            let events = runtime
                .update_platinum_display_timing(frame, 0, 0)
                .expect("posição inicial do display DS deve ser válida");
            if events.is_some_and(|events| {
                events.hblank_irq_requested
                    || events.vblank_irq_requested
                    || events.vcount_irq_requested
            }) {
                wake_signal.notify();
            }
            continue;
        }

        if remaining_nanos > 0 {
            waiter.wait_for(Duration::from_nanos(remaining_nanos));
        }
        if stop.load(Ordering::Acquire) {
            break;
        }

        // Timer 3 é independente do display e só gera sinal no overflow real.
        let timer3_requested = match crate::timer3_ffi::request_host_timer3_irq() {
            Ok(requested) => requested,
            Err(Timer3ClockError::NotStarted) => false,
            Err(error) => {
                lock_state(&state).last_timer_error = Some(error);
                false
            }
        };

        let display_frame = display_frame_base
            .checked_add(deadline.frame)
            .expect("índice guest de frame esgotado");
        let timing_events = runtime
            .update_platinum_display_timing(display_frame, deadline.line, deadline.cycle_in_line)
            .expect("borda temporal do display DS deve ser válida");

        let mut wake_idle = timer3_requested
            || timing_events.is_some_and(|events| {
                events.hblank_irq_requested
                    || events.vblank_irq_requested
                    || events.vcount_irq_requested
            });

        let is_vblank_start = deadline.edge == ScanlineEdge::ScanlineStart
            && u64::from(deadline.line) == VISIBLE_SCANLINES_PER_FRAME;
        if is_vblank_start {
            let frame = runtime
                .completed_frame_count()
                .checked_add(1)
                .expect("contador de frames do runtime esgotado");
            lock_state(&state).callbacks.begin_frame(frame);

            let commit_state = Arc::clone(&state);
            let render_state = Arc::clone(&state);
            if timing_events.is_some() {
                // A sessão guest já publicou DISPSTAT/IF. Não criar VBlank sintético.
                runtime.complete_display_frame_after_render(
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
                // Fallback headless sem sessão ARM9 anexada.
                runtime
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

            let mut state = lock_state(&state);
            state.issued_frames = state
                .issued_frames
                .checked_add(1)
                .expect("contador de frames emitidos esgotado");

            // Desperta Idle também no limite de frame para drenar IRQs de outros
            // periféricos (por exemplo PXI) que não tenham sinalizador de display.
            wake_idle = true;
        }

        // Continue da borda anterior, não do instante tardio de wake-up.
        {
            let mut state = lock_state(&state);
            state.pending_deadline = Some(
                state
                    .scanline_clock
                    .next_deadline_after(deadline)
                    .expect("próxima borda de scanline deve ser válida"),
            );
        }

        if wake_idle {
            wake_signal.notify();
        }
    }
}

/// Erros ao configurar o ciclo idle do boot nativo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdleFramePumpError {
    /// A máscara de VBlank é necessária para o fallback sem sessão guest.
    EmptyVblankMask,
    /// O scheduler recusou a criação do host idle.
    Scheduler(OsThreadSchedulerError),
    /// O host não conseguiu iniciar o worker independente de tempo/display.
    ClockWorkerSpawn,
}

impl std::fmt::Display for IdleFramePumpError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyVblankMask => formatter.write_str("máscara VBlank vazia"),
            Self::Scheduler(error) => write!(formatter, "scheduler idle: {error}"),
            Self::ClockWorkerSpawn => {
                formatter.write_str("não foi possível iniciar o worker de tempo/display")
            }
        }
    }
}

impl std::error::Error for IdleFramePumpError {}

/// Mantém ativo o halt hook que produz bordas do display durante o idle.
pub struct IdleFramePump<C: IdleFrameCallbacks> {
    host_pump: OsThreadIdlePump,
    clock_worker: DisplayClockWorker,
    state: Arc<Mutex<IdleFrameState<C>>>,
}

impl<C: IdleFrameCallbacks> IdleFramePump<C> {
    /// Instala o relógio independente e conecta o contexto Nitro Idle ao despacho de IRQ.
    ///
    /// O worker não chama uma etapa de gameplay. Ele publica DISPSTAT/VCOUNT
    /// em HBlank e início de scanline; na linha 192 confirma e renderiza o frame.
    /// Com sessão Platinum ativa, DISPSTAT controla quais pedidos IF são gerados.
    /// Sem sessão, usa o VBlank fornecido como fallback. O hook Nitro Idle espera
    /// por sinais e despacha pedidos quando o scheduler lhe entrega o token.
    /// O handle deve permanecer vivo até o teardown.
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

    /// Instala o relógio independente com uma estratégia de espera da plataforma.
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

        let wake_signal = IdleWakeSignal::default();
        let idle_signal = wake_signal.clone();
        let return_state = Arc::clone(&state);
        let return_runtime = Arc::clone(&runtime);
        let host_pump = threads
            .spawn_idle_halt_hook_with_return(
                wait_queue,
                move || {
                    // Keep the native C NitroSDK view aligned with the idle host
                    // thread before its halt hook or IRQ dispatcher touches game state.
                    let _ = crate::os_thread_ffi::publish_bound_os_thread_host_current();
                    // Nitro Idle does not advance the clock. It blocks here until
                    // the independent display/Timer3 worker latches an IRQ or
                    // a VBlank boundary asks it to drain another host source.
                    idle_signal.wait();
                },
                move || {
                    let delivered = return_runtime.dispatch_pending_platform_irqs();
                    lock_state(&return_state).last_dispatched_irqs = delivered;
                },
            )
            .map_err(IdleFramePumpError::Scheduler)?;

        let clock_stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&clock_stop);
        let worker_runtime = Arc::clone(&runtime);
        let worker_state = Arc::clone(&state);
        let worker_waiter = Arc::clone(&waiter);
        let worker_signal = wake_signal.clone();
        let clock_thread = thread::Builder::new()
            .name("arkeon-display-clock".to_owned())
            .spawn(move || {
                display_clock_worker_loop(
                    worker_runtime,
                    worker_state,
                    worker_waiter,
                    worker_signal,
                    worker_stop,
                    vblank_mask,
                );
            });

        let clock_thread = match clock_thread {
            Ok(worker) => worker,
            Err(_) => {
                wake_signal.stop();
                drop(host_pump);
                return Err(IdleFramePumpError::ClockWorkerSpawn);
            }
        };
        let clock_worker = DisplayClockWorker {
            stop: clock_stop,
            wake_signal,
            worker: Some(clock_thread),
        };

        Ok(Self {
            host_pump,
            clock_worker,
            state,
        })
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

impl<C: IdleFrameCallbacks> Drop for IdleFramePump<C> {
    fn drop(&mut self) {
        // Stop/join the independent producer before OsThreadIdlePump is dropped;
        // its hook may be waiting on the signal owned by that producer.
        self.clock_worker.stop_and_join();
    }
}

#[cfg(test)]
mod tests {
    use super::{IdleFrameCallbacks, IdleFramePump};
    use crate::GameRuntime;
    use arkeon_ds_services::{IrqMask, OsThreadHostRuntime};
    use std::sync::Arc;
    use std::thread;
    use std::time::{Duration, Instant};

    #[derive(Debug, Default)]
    struct NoopFrameCallbacks;

    impl IdleFrameCallbacks for NoopFrameCallbacks {
        fn begin_frame(&mut self, _frame_number: u64) {}
        fn commit_vblank(&mut self, _frame_number: u64) {}
        fn render(&mut self, _frame_number: u64) {}
    }

    #[test]
    fn display_clock_advances_while_nitro_idle_does_not_own_the_run_token() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let vblank = IrqMask::new(1);
        crate::os_irq_ffi::clear_host_irq_requests(vblank);

        let runtime = Arc::new(GameRuntime::new());
        let threads = OsThreadHostRuntime::new().expect("scheduler Nitro host");
        let (launcher, _) = threads.system_threads().expect("threads de sistema");
        let wait_queue = threads
            .create_wait_queue(launcher)
            .expect("fila de espera do launcher");

        let pump = IdleFramePump::start(
            Arc::clone(&runtime),
            &threads,
            wait_queue,
            IrqMask::new(1),
            NoopFrameCallbacks,
        )
        .expect("worker independente do display");
        assert_eq!(threads.current_thread(), Some(launcher));

        let deadline = Instant::now() + Duration::from_secs(2);
        while runtime.completed_frame_count() < 2 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }

        assert_eq!(
            threads.current_thread(),
            Some(launcher),
            "o launcher deve continuar com o run-token enquanto o relógio host avança"
        );
        assert!(
            runtime.completed_frame_count() >= 2,
            "o worker de display deve publicar frames sem depender da thread Idle"
        );

        drop(pump);
        crate::os_irq_ffi::clear_host_irq_requests(vblank);
    }
}
