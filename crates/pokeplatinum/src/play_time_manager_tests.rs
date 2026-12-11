//! Exercita o gerenciador PlayTime original de Platinum com um Timer 3 controlado.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

static TIMER_TIMESTAMP: AtomicU64 = AtomicU64::new(0);
static TEST_LOCK: Mutex<()> = Mutex::new(());

#[repr(C)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct PlatinumPlayTime {
    hours: u16,
    minutes: u8,
    seconds: u8,
}

unsafe extern "C" {
    fn PlayTime_FlagNotStarted();
    fn PlayTime_Start(play_time: *mut PlatinumPlayTime);
    fn PlayTime_IncrementTimer();
    fn PlayTime_Increment(play_time: *mut PlatinumPlayTime, seconds: u32);
    fn Arkeon_Pokeplatinum_ResetPlayTimeManagerGlobals();
}

/// Relógio substituto apenas para os testes do crate: o valor é interpretado
/// como ticks já convertidos em segundos pelo teste.
#[unsafe(no_mangle)]
pub extern "C" fn Timer_GetCurrentTimestamp() -> u64 {
    TIMER_TIMESTAMP.load(Ordering::Acquire)
}

/// Conversão determinística para que os casos de teste controlem segundos
/// exatos sem sleeps ou dependência da velocidade do runner de CI.
#[unsafe(no_mangle)]
pub extern "C" fn Timer_TicksToSeconds(ticks: u64) -> u64 {
    ticks
}

#[test]
fn original_play_time_manager_tracks_elapsed_seconds_and_can_be_stopped() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(PoisonError::into_inner);

    let mut play_time = PlatinumPlayTime::default();
    TIMER_TIMESTAMP.store(100, Ordering::Release);

    // FlagNotStarted torna o incremento inerte até PlayTime_Start receber
    // uma página PlayTime válida.
    unsafe { PlayTime_FlagNotStarted() };
    TIMER_TIMESTAMP.store(150, Ordering::Release);
    unsafe { PlayTime_IncrementTimer() };
    assert_eq!(play_time, PlatinumPlayTime::default());

    TIMER_TIMESTAMP.store(200, Ordering::Release);
    unsafe { PlayTime_Start(&mut play_time) };

    TIMER_TIMESTAMP.store(261, Ordering::Release);
    unsafe { PlayTime_IncrementTimer() };
    assert_eq!(
        play_time,
        PlatinumPlayTime {
            hours: 0,
            minutes: 1,
            seconds: 1,
        }
    );

    TIMER_TIMESTAMP.store(325, Ordering::Release);
    unsafe { PlayTime_IncrementTimer() };
    assert_eq!(
        play_time,
        PlatinumPlayTime {
            hours: 0,
            minutes: 2,
            seconds: 5,
        }
    );

    unsafe { PlayTime_FlagNotStarted() };
    TIMER_TIMESTAMP.store(10_000, Ordering::Release);
    unsafe { PlayTime_IncrementTimer() };
    assert_eq!(
        play_time,
        PlatinumPlayTime {
            hours: 0,
            minutes: 2,
            seconds: 5,
        }
    );
}

#[test]
fn original_play_time_manager_globals_return_to_power_on_on_machine_reset() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(PoisonError::into_inner);

    let mut play_time = PlatinumPlayTime::default();
    unsafe { Arkeon_Pokeplatinum_ResetPlayTimeManagerGlobals() };
    TIMER_TIMESTAMP.store(500, Ordering::Release);
    unsafe { PlayTime_Start(&mut play_time) };

    TIMER_TIMESTAMP.store(561, Ordering::Release);
    unsafe { PlayTime_IncrementTimer() };
    assert_eq!(
        play_time,
        PlatinumPlayTime {
            hours: 0,
            minutes: 1,
            seconds: 1,
        }
    );

    // The machine reset clears the original BSS manager state and its pointer.
    unsafe { Arkeon_Pokeplatinum_ResetPlayTimeManagerGlobals() };
    TIMER_TIMESTAMP.store(10_000, Ordering::Release);
    unsafe { PlayTime_IncrementTimer() };
    assert_eq!(
        play_time,
        PlatinumPlayTime {
            hours: 0,
            minutes: 1,
            seconds: 1,
        }
    );
}

#[test]
fn original_play_time_increment_saturates_at_platinum_limit() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(PoisonError::into_inner);

    let mut play_time = PlatinumPlayTime {
        hours: 999,
        minutes: 59,
        seconds: 58,
    };
    unsafe { PlayTime_Increment(&mut play_time, 10) };
    assert_eq!(
        play_time,
        PlatinumPlayTime {
            hours: 999,
            minutes: 59,
            seconds: 59,
        }
    );
}
