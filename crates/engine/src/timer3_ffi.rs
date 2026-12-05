//! ABI C do serviço Timer usado diretamente por src/timer.c de Platinum.
//!
//! O host calcula o timestamp desde um epoch monotônico, usando a mesma razão
//! de clock/prescaler 33.513.982 / 64. O handler Timer 3 é registrado na tabela
//! host e sinaliza a flag IRQ, mas nenhum registrador ou timer físico do DS é
//! acessado. A plataforma ainda precisa entregar eventos Timer 3 ao dispatcher.

use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use arkeon_ds_services::IrqMask;

use crate::os_irq_ffi::{
    OS_EnableIrqMask, OS_IE_TIMER3, OS_SetIrqCheckFlag, OS_SetIrqFunction, OsIrqFunction,
    dispatch_host_irq, raise_host_irq_request,
};
use crate::os_tick::HostMonotonicClock;
use crate::timer3::{Timer3Clock, Timer3ClockError, Timer3OverflowTracker};

#[derive(Debug, Default)]
struct GlobalTimer3 {
    source: Option<HostMonotonicClock>,
    clock: Timer3Clock,
    overflow_tracker: Timer3OverflowTracker,
    uninitialized_reads: u64,
}

impl GlobalTimer3 {
    fn start(&mut self) {
        let source = HostMonotonicClock::new();
        self.clock.start(source.elapsed_nanos());
        self.overflow_tracker.reset();
        self.source = Some(source);
    }

    fn current_timestamp(&mut self) -> u64 {
        let Some(elapsed_nanos) = self.source.as_ref().map(HostMonotonicClock::elapsed_nanos)
        else {
            self.uninitialized_reads = self.uninitialized_reads.saturating_add(1);
            // Timer_Start é uma precondição em Platinum. A ABI C não possui
            // canal de erro; o host retorna zero e mantém diagnóstico local.
            return 0;
        };

        self.clock
            .sample(elapsed_nanos)
            .unwrap_or_else(|_| self.clock.timestamp().unwrap_or(0))
    }

    fn poll_irq_at(&mut self, monotonic_nanos: u64) -> Result<bool, Timer3ClockError> {
        let timestamp = self.clock.sample(monotonic_nanos)?;
        if !self.overflow_tracker.observe(timestamp >> 16) {
            return Ok(false);
        }

        let timer3_mask = IrqMask::new(OS_IE_TIMER3);
        let delivered = dispatch_host_irq(timer3_mask).intersects(timer3_mask);
        if delivered {
            self.overflow_tracker.mark_delivered();
        }
        Ok(delivered)
    }

    fn request_irq_at(&mut self, monotonic_nanos: u64) -> Result<bool, Timer3ClockError> {
        let timestamp = self.clock.sample(monotonic_nanos)?;
        if !self.overflow_tracker.observe(timestamp >> 16) {
            return Ok(false);
        }

        raise_host_irq_request(IrqMask::new(OS_IE_TIMER3));
        Ok(true)
    }

    fn request_irq(&mut self) -> Result<bool, Timer3ClockError> {
        let Some(elapsed_nanos) = self.source.as_ref().map(HostMonotonicClock::elapsed_nanos)
        else {
            return Err(Timer3ClockError::NotStarted);
        };
        self.request_irq_at(elapsed_nanos)
    }

    fn poll_irq(&mut self) -> Result<bool, Timer3ClockError> {
        let Some(elapsed_nanos) = self.source.as_ref().map(HostMonotonicClock::elapsed_nanos)
        else {
            return Err(Timer3ClockError::NotStarted);
        };
        self.poll_irq_at(elapsed_nanos)
    }
}

static GLOBAL_TIMER3: OnceLock<Mutex<GlobalTimer3>> = OnceLock::new();

fn global_state() -> MutexGuard<'static, GlobalTimer3> {
    GLOBAL_TIMER3
        .get_or_init(|| Mutex::new(GlobalTimer3::default()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

extern "C" fn timer3_irq_handler() {
    // O Timer 3 é configurado como one-shot pelo contrato do NitroSDK.
    // O dispatcher remove o registro antes da chamada; o handler sinaliza a
    // flag de overflow e registra a si mesmo para o próximo evento.
    OS_SetIrqCheckFlag(OS_IE_TIMER3);
    OS_SetIrqFunction(OS_IE_TIMER3, Some(timer3_irq_handler as OsIrqFunction));
}

/// Reinicia o epoch monotônico do Timer 3, registra o handler e habilita a máscara.
///
/// A ABI coincide com a função própria `Timer_Start(void)` declarada por
/// Platinum. O host não programa TM3CNT nem habilita IME global.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn Timer_Start() {
    global_state().start();
    OS_SetIrqFunction(OS_IE_TIMER3, Some(timer3_irq_handler as OsIrqFunction));
    OS_EnableIrqMask(OS_IE_TIMER3);
}

/// Polls the C ABI Timer 3 clock and dispatches an elapsed overflow when enabled.
///
/// The platform event loop should call this method regularly. A single pending
/// event is retained while IE or IME blocks dispatch; repeated overflows while
/// pending coalesce, matching the hardware interrupt-flag bit.
///
/// Returns Ok(true) only when the dispatcher accepts a Timer 3 IRQ, Ok(false)
/// when no overflow is due or the logical IRQ gates block delivery, and
/// Err(NotStarted) if Timer_Start has not established the timer epoch.
pub fn poll_host_timer3_irq() -> Result<bool, Timer3ClockError> {
    global_state().poll_irq()
}

/// Samples Timer 3 and latches its IF request without dispatching the handler.
///
/// Native boot calls this while the Idle halt hook is active. The OS takes the
/// request only after the hook returns; a masked request remains pending.
pub fn request_host_timer3_irq() -> Result<bool, Timer3ClockError> {
    global_state().request_irq()
}

/// Marks the observed Timer 3 overflow as delivered after the OS dispatcher takes it.
pub fn mark_host_timer3_irq_delivered() {
    global_state().overflow_tracker.mark_delivered();
}

/// Retorna o timestamp de 64 bits do Timer 3.
///
/// Antes de `Timer_Start`, retorna zero e incrementa o diagnóstico host
/// consultável por `uninitialized_timer3_read_count`.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn Timer_GetCurrentTimestamp() -> u64 {
    global_state().current_timestamp()
}

/// Converte ticks do Timer 3 em milissegundos pela razão DS/prescaler 64.
///
/// A operação usa 128 bits intermediários e satura o resultado em u64 para
/// evitar overflow no host.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn Timer_TicksToMilliSeconds(ticks: u64) -> u64 {
    Timer3Clock::ticks_to_milliseconds(ticks)
}

/// Converte ticks do Timer 3 em segundos pela razão DS/prescaler 64.
///
/// A operação usa 128 bits intermediários e satura o resultado em u64 para
/// evitar overflow no host.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn Timer_TicksToSeconds(ticks: u64) -> u64 {
    Timer3Clock::ticks_to_seconds(ticks)
}

/// Número de leituras C de timestamp feitas antes de `Timer_Start`.
///
/// Contador de diagnóstico host; não pertence à ABI de Platinum.
#[must_use]
pub fn uninitialized_timer3_read_count() -> u64 {
    global_state().uninitialized_reads
}

#[cfg(test)]
mod tests {
    use super::GlobalTimer3;
    use crate::timer3::Timer3Clock;

    #[test]
    fn local_service_requires_start_and_returns_monotonic_timestamps() {
        let mut service = GlobalTimer3::default();
        assert_eq!(service.current_timestamp(), 0);
        assert_eq!(service.uninitialized_reads, 1);

        service.start();
        let first = service.current_timestamp();
        let second = service.current_timestamp();
        assert!(second >= first);
        assert_eq!(service.uninitialized_reads, 1);
    }

    #[test]
    fn deferred_timer3_poll_latches_if_without_running_its_handler() {
        use super::{GlobalTimer3, Timer3Clock};
        use crate::os_irq_ffi::{OS_IE_TIMER3, dispatch_pending_host_irqs, raise_host_irq_request};
        use arkeon_ds_services::IrqMask;

        let mut timer = GlobalTimer3::default();
        assert_eq!(timer.request_irq_at(0), Err(crate::timer3::Timer3ClockError::NotStarted));
        timer.start();
        let before = timer.clock.timestamp().unwrap();
        let overflow_nanos = Timer3Clock::ticks_to_milliseconds(65_536)
            .saturating_mul(1_000_000)
            .saturating_add(2_000_000);
        let _ = timer.request_irq_at(overflow_nanos);
        assert!(timer.overflow_tracker.is_pending());
        // A request can be pending before an IE-enabled dispatcher chooses to take it.
        raise_host_irq_request(IrqMask::new(OS_IE_TIMER3));
        assert!(timer.overflow_tracker.is_pending());
        assert_eq!(timer.clock.timestamp(), Some(before.max(0)));
        let _ = dispatch_pending_host_irqs();
    }

    #[test]
    fn exported_conversion_contract_uses_ds_timer_prescaler() {
        assert_eq!(Timer3Clock::ticks_to_milliseconds(523_655), 999);
        assert_eq!(Timer3Clock::ticks_to_milliseconds(523_656), 1_000);
        assert_eq!(Timer3Clock::ticks_to_seconds(523_655), 0);
        assert_eq!(Timer3Clock::ticks_to_seconds(523_656), 1);
    }
}
