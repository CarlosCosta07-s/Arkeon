//! Símbolos C do serviço global OS Tick para unidades de jogo hospedeiras.
//!
//! As assinaturas seguem o contrato documentado do NitroSDK:
//! OS_InitTick(void), OS_IsTickAvailable(void) -> BOOL e
//! OS_GetTick(void) -> OSTick (u64). A implementação host usa Instant;
//! não reserva um registrador de timer físico nem gera IRQ de hardware.

use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use crate::os_tick::{HostMonotonicClock, OsTickClock};

#[derive(Debug, Default)]
struct GlobalOsTick {
    source: Option<HostMonotonicClock>,
    clock: OsTickClock,
    uninitialized_reads: u64,
}

impl GlobalOsTick {
    fn initialize(&mut self) {
        if self.source.is_some() {
            return;
        }

        let source = HostMonotonicClock::new();
        self.clock.start(source.elapsed_nanos());
        self.source = Some(source);
    }

    fn is_available(&self) -> bool {
        self.source.is_some()
    }

    fn get_tick(&mut self) -> u64 {
        let Some(elapsed_nanos) = self.source.as_ref().map(HostMonotonicClock::elapsed_nanos)
        else {
            self.uninitialized_reads = self.uninitialized_reads.saturating_add(1);
            // O NitroSDK exige OS_InitTick antes de OS_GetTick. Como a ABI C
            // não tem canal de erro, o host retorna zero sem provocar panic.
            return 0;
        };

        self.clock
            .sample(elapsed_nanos)
            .unwrap_or_else(|_| self.clock.current_tick().unwrap_or(0))
    }
}

static GLOBAL_OS_TICK: OnceLock<Mutex<GlobalOsTick>> = OnceLock::new();

fn low_word(tick: u64) -> u16 {
    u16::try_from(tick & u64::from(u16::MAX)).unwrap_or_default()
}

fn global_state() -> MutexGuard<'static, GlobalOsTick> {
    GLOBAL_OS_TICK
        .get_or_init(|| Mutex::new(GlobalOsTick::default()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// Devolve o OS Tick ao estado anterior a `OS_InitTick` (power-on).
///
/// Necessário porque `OS_InitTick` é one-shot: sem isso o jogo reiniciado
/// herdaria a origem monotônica da sessão anterior.
pub(crate) fn reset_os_tick_for_machine_reset() {
    *global_state() = GlobalOsTick::default();
}

/// Inicializa o relógio global do OS Tick uma única vez.
///
/// Equivale ao contrato observável de `OS_InitTick`: a primeira leitura após
/// a inicialização parte de uma nova origem monotônica. Chamadas seguintes são no-op, como no SDK.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_InitTick() {
    global_state().initialize();
}

/// Informa se o relógio global recebeu `OS_InitTick`.
///
/// Retorna 1 para TRUE e 0 para FALSE, usando o retorno inteiro de 32 bits
/// correspondente ao BOOL do ABI C do NitroSDK.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_IsTickAvailable() -> i32 {
    if global_state().is_available() { 1 } else { 0 }
}

/// Retorna os 16 bits inferiores do tick global.
///
/// Corresponde ao contrato C de `OS_GetTickLo` observado em Platinum.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_GetTickLo() -> u16 {
    low_word(global_state().get_tick())
}

/// Retorna o tick global como inteiro sem sinal de 64 bits.
///
/// O contrato do NitroSDK exige inicialização anterior. Se um chamador violar
/// essa precondição, o host retorna zero e incrementa o contador de diagnóstico
/// consultável por `uninitialized_os_tick_read_count`.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_GetTick() -> u64 {
    global_state().get_tick()
}

/// Número de chamadas C a OS_GetTick feitas antes da inicialização.
///
/// Este contador é diagnóstico exclusivo do host e não faz parte da ABI DS.
#[must_use]
pub fn uninitialized_os_tick_read_count() -> u64 {
    global_state().uninitialized_reads
}

#[cfg(test)]
mod tests {
    use super::{
        GlobalOsTick, OS_GetTick, OS_GetTickLo, OS_InitTick, OS_IsTickAvailable, low_word,
    };

    #[test]
    fn low_word_extracts_the_lower_sixteen_bits() {
        assert_eq!(low_word(0x0123_4567_89AB_CDEF), 0xCDEF);
        assert_eq!(low_word(u64::MAX), u16::MAX);
    }

    #[test]
    fn local_service_models_init_available_and_monotonic_get() {
        let mut state = GlobalOsTick::default();
        assert!(!state.is_available());

        state.initialize();
        assert!(state.is_available());

        let first = state.get_tick();
        let second = state.get_tick();
        assert!(second >= first);
    }

    #[test]
    fn tick_initialization_is_one_shot_and_does_not_reset_the_epoch() {
        let mut state = GlobalOsTick::default();
        state.initialize();
        let initial_epoch = state.clock.epoch_nanos();
        std::thread::sleep(std::time::Duration::from_millis(2));
        let elapsed_tick = state.get_tick();
        assert!(elapsed_tick > 0);

        state.initialize();
        assert_eq!(state.clock.epoch_nanos(), initial_epoch);
        assert!(state.get_tick() >= elapsed_tick);
    }

    #[test]
    fn c_symbols_initialize_a_global_monotonic_tick_clock() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        OS_InitTick();
        assert_eq!(OS_IsTickAvailable(), 1);

        let first = OS_GetTick();
        let second = OS_GetTick();
        let _low = OS_GetTickLo();
        assert!(second >= first);
    }

    #[test]
    fn uninitialized_service_returns_zero_and_counts_contract_violation() {
        let mut state = GlobalOsTick::default();
        assert_eq!(state.get_tick(), 0);
        assert_eq!(state.uninitialized_reads, 1);
    }
}
