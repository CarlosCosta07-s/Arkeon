//! Temporizador de alta resolução para o pacing do Windows.
//!
//! Usa um waitable timer do kernel, com CREATE_WAITABLE_TIMER_HIGH_RESOLUTION
//! quando suportado. Em sistemas sem esse recurso, tenta um waitable timer
//! comum e, se a API falhar, recorre ao temporizador portátil da biblioteca padrão.

use std::ptr;
use std::thread;
use std::time::Duration;

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, INFINITE, SetWaitableTimer,
    TIMER_ALL_ACCESS, WaitForSingleObject,
};

use crate::idle_frame_pump::FrameWaiter;

fn relative_due_time(duration: Duration) -> Option<i64> {
    if duration.is_zero() {
        return None;
    }
    let ticks = duration.as_nanos().saturating_add(99) / 100;
    let ticks = i64::try_from(ticks).ok()?;
    (ticks != 0).then_some(-ticks)
}

/// Aguarda deadlines curtos usando temporizadores de alta resolução do Windows.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsHighResolutionFrameWaiter;

impl FrameWaiter for WindowsHighResolutionFrameWaiter {
    fn wait_for(&self, duration: Duration) {
        let Some(due_time) = relative_due_time(duration) else {
            return;
        };

        // Windows 10 1803+ aceita o sinalizador de timer de alta resolução.
        // A segunda tentativa mantém compatibilidade com versões anteriores.
        let timer = unsafe {
            let high_resolution = CreateWaitableTimerExW(
                ptr::null(),
                ptr::null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS,
            );
            if high_resolution.is_null() {
                CreateWaitableTimerExW(ptr::null(), ptr::null(), 0, TIMER_ALL_ACCESS)
            } else {
                high_resolution
            }
        };

        if timer.is_null() {
            thread::sleep(duration);
            return;
        }

        let configured = unsafe { SetWaitableTimer(timer, &due_time, 0, None, ptr::null(), 0) };
        let waited = if configured != 0 {
            // O timer é one-shot; não há callback/APC nem dependência do loop da janela.
            unsafe { WaitForSingleObject(timer, INFINITE) == 0 }
        } else {
            false
        };

        unsafe {
            let _ = CloseHandle(timer);
        }

        if !waited {
            thread::sleep(duration);
        }
    }
}


#[cfg(test)]
mod tests {
    use super::relative_due_time;
    use std::time::Duration;

    #[test]
    fn rounds_relative_due_time_up_to_100_nanosecond_units() {
        assert_eq!(relative_due_time(Duration::from_nanos(1)), Some(-1));
        assert_eq!(relative_due_time(Duration::from_nanos(100)), Some(-1));
        assert_eq!(relative_due_time(Duration::from_nanos(101)), Some(-2));
        assert_eq!(relative_due_time(Duration::from_millis(1)), Some(-10_000));
    }

    #[test]
    fn zero_or_unrepresentable_duration_does_not_create_a_timer_deadline() {
        assert_eq!(relative_due_time(Duration::ZERO), None);
        assert_eq!(relative_due_time(Duration::MAX), None);
    }
}
