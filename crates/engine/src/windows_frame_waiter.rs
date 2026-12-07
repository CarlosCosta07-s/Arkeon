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

/// Aguarda deadlines curtos usando temporizadores de alta resolução do Windows.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsHighResolutionFrameWaiter;

impl FrameWaiter for WindowsHighResolutionFrameWaiter {
    fn wait_for(&self, duration: Duration) {
        if duration.is_zero() {
            return;
        }

        let due_ticks = duration.as_nanos().saturating_add(99) / 100;
        let Ok(due_ticks) = i64::try_from(due_ticks) else {
            thread::sleep(duration);
            return;
        };
        if due_ticks == 0 {
            return;
        }
        let due_time = -due_ticks;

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

