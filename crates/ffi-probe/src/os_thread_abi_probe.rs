//! Prova C/Rust do prefixo Nitro OS_InitThread.

#[cfg(test)]
#[allow(unsafe_code)]
mod ffi {
    unsafe extern "C" {
        fn arkeon_os_thread_abi_probe() -> i32;
    }

    pub(super) fn run() -> i32 {
        // SAFETY: a fixture C não recebe nem retém ponteiros; chama apenas
        // OS_InitThread(void) e OS_IsThreadAvailable(void).
        unsafe { arkeon_os_thread_abi_probe() }
    }
}

#[cfg(test)]
mod tests {
    use super::ffi;
    use arkeon_ds_services::{OsThreadKind, OsThreadPriority, OsThreadState};
    use arkeon_engine::guest_memory::GuestMemorySession;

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
