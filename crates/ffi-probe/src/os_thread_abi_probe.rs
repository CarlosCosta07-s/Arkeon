//! Prova C/Rust do prefixo Nitro OS_InitThread.

#[cfg(test)]
#[allow(unsafe_code)]
mod ffi {
    unsafe extern "C" {
        fn arkeon_os_thread_abi_probe() -> i32;
        fn arkeon_os_thread_sleep_abi_probe(milliseconds: u32) -> i32;
    }

    pub(super) fn run() -> i32 {
        // SAFETY: a fixture C não recebe nem retém ponteiros; chama apenas
        // OS_InitThread(void) e OS_IsThreadAvailable(void).
        unsafe { arkeon_os_thread_abi_probe() }
    }

    pub(super) fn run_sleep(milliseconds: u32) -> i32 {
        // SAFETY: a função C recebe apenas o atraso em milissegundos e chama
        // OS_IsThreadAvailable, OS_InitTick, OS_InitAlarm e OS_Sleep.
        unsafe { arkeon_os_thread_sleep_abi_probe(milliseconds) }
    }
}

#[cfg(test)]
mod tests {
    use super::ffi;
    use arkeon_ds_services::{OsThreadKind, OsThreadPriority, OsThreadState};
    use arkeon_engine::guest_memory::GuestMemorySession;

    #[test]
    fn c_calls_os_sleep_with_the_bound_launcher_and_nitro_tick_alarm_services() {
        use arkeon_engine::os_tick::{ds_ticks_to_elapsed_nanos, milliseconds_to_ds_ticks};
        use std::time::{Duration, Instant};

        let mut session = GuestMemorySession::new(64, 32);
        session.with_os_thread_c_api(|| assert_eq!(ffi::run(), 0));

        let runtime = session.os_thread_host_runtime().unwrap();
        let (launcher, _) = runtime.system_threads().unwrap();
        let _execution = session
            .bind_os_thread_execution(launcher)
            .expect("vincular launcher para executar OS_Sleep");

        let milliseconds = 5;
        let ticks = milliseconds_to_ds_ticks(milliseconds);
        let expected_nanos = ds_ticks_to_elapsed_nanos(ticks).saturating_add(1);
        let expected = Duration::from_nanos(u64::try_from(expected_nanos).unwrap());
        let started = Instant::now();
        session.with_os_thread_c_api(|| {
            assert_eq!(ffi::run_sleep(milliseconds), 0);
        });

        assert!(started.elapsed() >= expected);
        assert_eq!(runtime.current_thread(), Some(launcher));
    }

    #[test]
    fn c_calls_os_init_thread_and_checks_launcher_idle_state() {
        let mut session = GuestMemorySession::new(64, 32);
        session.with_os_thread_c_api(|| assert_eq!(ffi::run(), 0));

        let runtime = session
            .os_thread_host_runtime()
            .expect("OS_InitThread deve armazenar o scheduler da sessão");
        let (launcher, idle) = runtime.system_threads().expect("identidades Nitro");
        let launcher_state = runtime.thread(launcher).expect("launcher");
        let idle_state = runtime.thread(idle).expect("idle");

        assert_eq!(launcher_state.kind, OsThreadKind::Launcher);
        assert_eq!(launcher_state.priority, OsThreadPriority::LAUNCHER);
        assert_eq!(launcher_state.state, OsThreadState::Running);
        assert_eq!(idle_state.kind, OsThreadKind::Idle);
        assert_eq!(idle_state.priority, OsThreadPriority::IDLE);
        assert_eq!(idle_state.state, OsThreadState::Ready);
    }
}
