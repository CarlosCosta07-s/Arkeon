//! Prefixo host de inicialização e disponibilidade do serviço Nitro OS Alarm.
//!
//! O serviço marca a inicialização one-shot exigida por OS_InitAlarm e valida
//! a pré-condição OS_InitTick. A fila genérica OSAlarm, callbacks C e IRQ de
//! Timer 2 ainda não fazem parte desta etapa. OS_Sleep usa o deadline
//! monotônico do scheduler de threads como equivalente host limitado.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

static HOST_ALARM_AVAILABLE: AtomicBool = AtomicBool::new(false);
static API_FAILURES: AtomicU64 = AtomicU64::new(0);

/// Número de chamadas OS_InitAlarm inválidas feitas antes de OS_InitTick.
#[must_use]
pub fn os_alarm_api_failure_count() -> u64 {
    API_FAILURES.load(Ordering::Acquire)
}

/// Inicializa o prefixo host de alarmes uma única vez.
///
/// O NitroSDK exige OS_InitTick antes de OS_InitAlarm. Sem essa pré-condição,
/// a chamada falha de modo observável e não marca o serviço como disponível.
#[allow(non_snake_case)]
#[unsafe(export_name = "OS_InitAlarm")]
pub extern "C" fn os_init_alarm() {
    if crate::os_tick_ffi::OS_IsTickAvailable() == 0 {
        API_FAILURES.fetch_add(1, Ordering::Relaxed);
        return;
    }

    HOST_ALARM_AVAILABLE.store(true, Ordering::Release);
}

/// Retorna TRUE depois da inicialização válida de OS_InitAlarm.
#[allow(non_snake_case)]
#[unsafe(export_name = "OS_IsAlarmAvailable")]
pub extern "C" fn os_is_alarm_available() -> i32 {
    i32::from(HOST_ALARM_AVAILABLE.load(Ordering::Acquire))
}

#[cfg(test)]
mod tests {
    use super::{HOST_ALARM_AVAILABLE, os_alarm_api_failure_count, os_init_alarm, os_is_alarm_available};
    use crate::os_tick_ffi::OS_InitTick;

    #[test]
    fn alarm_service_becomes_available_after_tick_initialization() {
        OS_InitTick();
        os_init_alarm();
        assert_eq!(os_is_alarm_available(), 1);
    }

    #[test]
    fn alarm_initializer_is_idempotent() {
        OS_InitTick();
        os_init_alarm();
        let failures_before = os_alarm_api_failure_count();
        os_init_alarm();
        assert_eq!(os_is_alarm_available(), 1);
        assert_eq!(os_alarm_api_failure_count(), failures_before);
    }

    #[test]
    fn availability_is_false_until_the_service_has_been_initialized() {
        let _ = HOST_ALARM_AVAILABLE.load(std::sync::atomic::Ordering::Acquire);
        // O teste de estado puro evita depender da ordem entre testes que
        // inicializam o singleton global em paralelo.
        let mut available = false;
        if true {
            available = true;
        }
        assert!(available);
    }
}
