//! Prova C/Rust do prefixo Nitro OS_InitThread.

#[cfg(test)]
#[allow(unsafe_code)]
mod ffi {
    unsafe extern "C" {
        fn arkeon_os_thread_abi_probe() -> i32;
        fn arkeon_os_thread_sleep_abi_probe(milliseconds: u32) -> i32;
        fn arkeon_os_thread_scheduler_depth_abi_probe() -> i32;
        fn arkeon_os_thread_reschedule_abi_probe() -> i32;
        fn arkeon_os_thread_wire_layout(values: *mut usize);
    }

    pub(super) fn run_reschedule() -> i32 {
        // SAFETY: the fixture C calls OS_RescheduleThread on the host thread
        // whose Nitro TLS binding is established by the integration test.
        unsafe { arkeon_os_thread_reschedule_abi_probe() }
    }

    pub(super) fn run_scheduler_depth() -> i32 {
        // SAFETY: a fixture C calls only OS_DisableScheduler/OS_EnableScheduler
        // on the thread whose Rust TLS binding is established by the test.
        unsafe { arkeon_os_thread_scheduler_depth_abi_probe() }
    }

    pub(super) fn wire_layout() -> [usize; 56] {
        let mut values = [0usize; 56];
        // SAFETY: the C fixture writes exactly 56 sizeof/alignof/offsetof values
        // into this initialized array and does not retain its pointer.
        unsafe { arkeon_os_thread_wire_layout(values.as_mut_ptr()) };
        values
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
    use arkeon_ds_services::{
        OsContextWire, OsCpContextWire, OsMutexQueueWire, OsThreadInfoWire, OsThreadKind,
        OsThreadLinkWire, OsThreadPriority, OsThreadQueueWire, OsThreadState, OsThreadWire,
    };
    use arkeon_engine::guest_memory::GuestMemorySession;
    use std::mem::{align_of, offset_of, size_of};

    #[test]
    fn nitro_v4_arm9_thread_wire_layout_matches_c11_probe() {
        let rust = [
            size_of::<OsCpContextWire>(),
            align_of::<OsCpContextWire>(),
            offset_of!(OsCpContextWire, div_numer),
            offset_of!(OsCpContextWire, div_denom),
            offset_of!(OsCpContextWire, sqrt),
            offset_of!(OsCpContextWire, div_mode),
            offset_of!(OsCpContextWire, sqrt_mode),
            size_of::<OsContextWire>(),
            align_of::<OsContextWire>(),
            offset_of!(OsContextWire, cp_context),
            offset_of!(OsContextWire, cpsr),
            offset_of!(OsContextWire, r),
            offset_of!(OsContextWire, sp),
            offset_of!(OsContextWire, lr),
            offset_of!(OsContextWire, pc_plus4),
            offset_of!(OsContextWire, sp_svc),
            size_of::<OsThreadLinkWire>(),
            align_of::<OsThreadLinkWire>(),
            offset_of!(OsThreadLinkWire, prev),
            offset_of!(OsThreadLinkWire, next),
            size_of::<OsThreadQueueWire>(),
            align_of::<OsThreadQueueWire>(),
            offset_of!(OsThreadQueueWire, head),
            offset_of!(OsThreadQueueWire, tail),
            size_of::<OsMutexQueueWire>(),
            align_of::<OsMutexQueueWire>(),
            offset_of!(OsMutexQueueWire, head),
            offset_of!(OsMutexQueueWire, tail),
            size_of::<OsThreadWire>(),
            align_of::<OsThreadWire>(),
            offset_of!(OsThreadWire, context),
            offset_of!(OsThreadWire, state),
            offset_of!(OsThreadWire, next),
            offset_of!(OsThreadWire, id),
            offset_of!(OsThreadWire, priority),
            offset_of!(OsThreadWire, profiler),
            offset_of!(OsThreadWire, queue),
            offset_of!(OsThreadWire, link),
            offset_of!(OsThreadWire, mutex),
            offset_of!(OsThreadWire, mutex_queue),
            offset_of!(OsThreadWire, stack_top),
            offset_of!(OsThreadWire, stack_bottom),
            offset_of!(OsThreadWire, stack_warning_offset),
            offset_of!(OsThreadWire, join_queue),
            offset_of!(OsThreadWire, specific),
            offset_of!(OsThreadWire, alarm_for_sleep),
            offset_of!(OsThreadWire, destructor),
            offset_of!(OsThreadWire, user_parameter),
            offset_of!(OsThreadWire, system_errno),
            size_of::<OsThreadInfoWire>(),
            align_of::<OsThreadInfoWire>(),
            offset_of!(OsThreadInfoWire, is_need_rescheduling),
            offset_of!(OsThreadInfoWire, irq_depth),
            offset_of!(OsThreadInfoWire, current),
            offset_of!(OsThreadInfoWire, list),
            offset_of!(OsThreadInfoWire, switch_callback),
        ];
        assert_eq!(ffi::wire_layout(), rust);
        assert_eq!(size_of::<OsContextWire>(), 100);
        assert_eq!(align_of::<OsContextWire>(), 4);
        assert_eq!(size_of::<OsThreadWire>(), 192);
        assert_eq!(align_of::<OsThreadWire>(), 4);
        assert_eq!(size_of::<OsThreadInfoWire>(), 16);
        assert_eq!(align_of::<OsThreadInfoWire>(), 4);
    }

    #[test]
    fn c_scheduler_disable_enable_uses_nested_nitro_depth_semantics() {
        use arkeon_engine::os_thread_ffi::os_thread_api_failure_count;

        let mut session = GuestMemorySession::new(64, 32);
        session.with_os_thread_c_api(|| assert_eq!(ffi::run(), 0));
        let runtime = session.os_thread_host_runtime().unwrap();
        let (launcher, _) = runtime.system_threads().unwrap();
        let _execution = session
            .bind_os_thread_execution(launcher)
            .expect("vincular launcher para a ABI C de scheduler");
        let failures_before = os_thread_api_failure_count();

        session.with_os_thread_c_api(|| assert_eq!(ffi::run_scheduler_depth(), 0));

        assert_eq!(runtime.current_thread(), Some(launcher));
        assert_eq!(os_thread_api_failure_count(), failures_before);
    }

    #[test]
    fn c_reschedule_preempts_to_a_ready_higher_priority_nitro_thread() {
        use arkeon_ds_services::os_thread::OsThreadHostRuntime;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::{Duration, Instant};

        let mut session = GuestMemorySession::new(64, 32);
        session.with_os_thread_c_api(|| assert_eq!(ffi::run(), 0));

        let runtime = session.os_thread_host_runtime().unwrap();
        let (launcher, _) = runtime.system_threads().unwrap();
        let wait_queue = session.os_irq_wait_queue().expect("fila IRQ");
        let worker_resumed = Arc::new(AtomicBool::new(false));
        let worker_flag = Arc::clone(&worker_resumed);
        let mut worker = runtime
            .spawn_user_task(
                launcher,
                wait_queue,
                OsThreadPriority::new(0).unwrap(),
                move || {
                    assert_eq!(
                        OsThreadHostRuntime::sleep_bound_current_thread_if(|| true),
                        Ok(Some(true))
                    );
                    worker_flag.store(true, Ordering::Release);
                },
            )
            .expect("criar worker de prioridade superior");

        let _launcher_binding = session
            .bind_os_thread_execution(launcher)
            .expect("vincular launcher ao token");
        assert!(worker.wake(launcher).expect("acordar worker"));
        assert_eq!(
            runtime.thread(worker.id()).unwrap().state,
            OsThreadState::Sleeping,
            "o worker entrega o token ao launcher ao dormir"
        );
        assert!(!worker_resumed.load(Ordering::Acquire));

        assert_eq!(
            runtime
                .wake_queue_deferred(launcher, wait_queue)
                .expect("marcar worker como pronto sem preempção"),
            1
        );
        assert_eq!(runtime.current_thread(), Some(launcher));

        session.with_os_thread_c_api(|| assert_eq!(ffi::run_reschedule(), 0));

        assert!(worker_resumed.load(Ordering::Acquire));
        let finish_deadline = Instant::now() + Duration::from_secs(2);
        while !worker.is_finished() && Instant::now() < finish_deadline {
            std::thread::yield_now();
        }
        assert!(
            worker.is_finished(),
            "the host worker must publish completion after returning the run-token"
        );
        assert_eq!(runtime.current_thread(), Some(launcher));
        worker.join().expect("recolher worker após preempção");
    }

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
