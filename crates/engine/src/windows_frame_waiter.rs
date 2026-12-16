//! Temporizador reutilizável de alta resolução para as bordas do display DS.
//!
//! Um único waitable timer do kernel é criado por waiter e reutilizado durante
//! toda a sessão. O pump pode acordar dezenas de milhares de vezes por segundo;
//! criar/fechar um HANDLE em cada HBlank/VCOUNT seria custo evitável no caminho
//! crítico. Quando a criação/configuração do timer falha, o waiter usa sleep
//! portátil como fallback.

use std::ptr;
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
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

fn create_waitable_timer() -> Option<isize> {
    // Windows 10 1803+ aceita o sinalizador de timer de alta resolução.
    // A segunda tentativa mantém compatibilidade com versões anteriores.
    let high_resolution = unsafe {
        CreateWaitableTimerExW(
            ptr::null(),
            ptr::null(),
            CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
            TIMER_ALL_ACCESS,
        )
    };
    let timer = if high_resolution.is_null() {
        unsafe { CreateWaitableTimerExW(ptr::null(), ptr::null(), 0, TIMER_ALL_ACCESS) }
    } else {
        high_resolution
    };
    (!timer.is_null()).then_some(timer as isize)
}

/// Aguarda deadlines curtos usando um waitable timer persistente do Windows.
pub struct WindowsHighResolutionFrameWaiter {
    /// HANDLE é representado como isize para manter o estado Mutex Send/Sync.
    timer: Mutex<Option<isize>>,
}

impl std::fmt::Debug for WindowsHighResolutionFrameWaiter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let timer = *self
            .timer
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        formatter
            .debug_struct("WindowsHighResolutionFrameWaiter")
            .field("has_waitable_timer", &timer.is_some())
            .finish()
    }
}

impl WindowsHighResolutionFrameWaiter {
    /// Cria uma vez o HANDLE reutilizado por todos os deadlines desta sessão.
    #[must_use]
    pub fn new() -> Self {
        Self {
            timer: Mutex::new(create_waitable_timer()),
        }
    }

    /// Informa se a criação do waitable timer do kernel foi bem-sucedida.
    #[must_use]
    pub fn uses_waitable_timer(&self) -> bool {
        self.timer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }
}

impl Default for WindowsHighResolutionFrameWaiter {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameWaiter for WindowsHighResolutionFrameWaiter {
    fn wait_for(&self, duration: Duration) {
        let Some(due_time) = relative_due_time(duration) else {
            return;
        };

        let waited = {
            let timer = self
                .timer
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let Some(handle) = *timer else {
                false
            };
            if let Some(handle) = *timer {
                let handle = handle as HANDLE;
                // O timer é one-shot e fica associado ao waiter. O lock garante
                // que duas threads não reprogramem o mesmo HANDLE simultaneamente.
                let configured =
                    unsafe { SetWaitableTimer(handle, &due_time, 0, None, ptr::null(), 0) };
                configured != 0 && unsafe { WaitForSingleObject(handle, INFINITE) == 0 }
            } else {
                false
            }
        };

        if !waited {
            thread::sleep(duration);
        }
    }
}

impl Drop for WindowsHighResolutionFrameWaiter {
    fn drop(&mut self) {
        let timer = self
            .timer
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(handle) = timer {
            // Drop ocorre depois que o Arc que guarda o waiter deixa de existir.
            unsafe {
                let _ = CloseHandle(handle as HANDLE);
            }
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
