//! ABI host para OS_InitThread, OS_IsThreadAvailable, OS_DisableScheduler, OS_EnableScheduler, OS_RescheduleThread, OS_YieldThread e OS_Sleep.
//!
//! Esta camada inicializa o scheduler host por GuestMemorySession e publica
//! os registros C host-native launcher/idle em OSi_ThreadInfo. A criação de
//! OSThread de usuário, o wakeup C e o idle event pump continuam pendentes.

use core::cell::{Cell, RefCell};
use core::marker::PhantomData;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::guest_memory::GuestMemorySession;
use crate::os_tick::{ds_ticks_to_elapsed_nanos, milliseconds_to_ds_ticks};
use arkeon_ds_services::OsThreadState;
use arkeon_ds_services::os_thread::OsThreadHostRuntime;
use std::time::Duration;

thread_local! {
    static ACTIVE_SESSIONS: RefCell<Vec<(u64, NonNull<GuestMemorySession>)>> =
        const { RefCell::new(Vec::new()) };
    static NEXT_BINDING_ID: Cell<u64> = const { Cell::new(1) };
}

static API_FAILURES: AtomicU64 = AtomicU64::new(0);

/// Guarda que vincula OS_InitThread e OS_IsThreadAvailable à sessão guest atual.
#[must_use = "mantenha o binding vivo durante as chamadas C de thread"]
pub struct OsThreadApiBindingGuard<'session> {
    id: u64,
    _session: PhantomData<&'session mut GuestMemorySession>,
    _not_send_or_sync: PhantomData<Rc<()>>,
}

/// Instala uma sessão guest como destino dos símbolos C de inicialização de threads.
pub fn bind_os_thread_api(session: &mut GuestMemorySession) -> OsThreadApiBindingGuard<'_> {
    let id = NEXT_BINDING_ID.with(|next| {
        let id = next.get();
        next.set(id.checked_add(1).unwrap_or(1));
        id
    });
    ACTIVE_SESSIONS.with(|sessions| sessions.borrow_mut().push((id, NonNull::from(session))));
    OsThreadApiBindingGuard {
        id,
        _session: PhantomData,
        _not_send_or_sync: PhantomData,
    }
}

impl Drop for OsThreadApiBindingGuard<'_> {
    fn drop(&mut self) {
        ACTIVE_SESSIONS.with(|sessions| {
            let mut sessions = sessions.borrow_mut();
            if let Some(index) = sessions.iter().rposition(|(id, _)| *id == self.id) {
                sessions.remove(index);
            }
        });
    }
}

fn with_active_session_mut<R>(operation: impl FnOnce(&mut GuestMemorySession) -> R) -> Option<R> {
    let mut pointer =
        ACTIVE_SESSIONS.with(|sessions| sessions.borrow().last().map(|(_, pointer)| *pointer))?;

    // SAFETY: bind_os_thread_api mantém o borrow mutável exclusivo no lifetime
    // do guarda, que é !Send/!Sync e remove o ponteiro ao sair do escopo.
    Some(operation(unsafe { pointer.as_mut() }))
}

/// Publica OSi_ThreadInfo.current quando o binding representa launcher ou idle.
///
/// A thread host idle chama esta função ao receber o token; funções Nitro que
/// bloqueiam chamam-na novamente ao retomar. O pump também é usado em testes
/// headless sem OS_InitThread, portanto a ausência dos registros C é um no-op.
pub(crate) fn publish_bound_os_thread_host_current() -> bool {
    let Some(thread_id) = OsThreadHostRuntime::bound_current_thread_id() else {
        return false;
    };
    if thread_id.get() > 1 {
        // O registro OSThread C de usuário ainda não foi implementado.
        return false;
    }

    let state = arkeon_pokeplatinum::system_abi::os_thread_host_state();
    if state[2] == 0 {
        // O scheduler pode ser usado isoladamente sem os objetos C do NitroSDK.
        return true;
    }

    let Some(previous_id) = arkeon_pokeplatinum::system_abi::os_thread_host_current_id() else {
        API_FAILURES.fetch_add(1, Ordering::Relaxed);
        return false;
    };
    let Some(previous_state) = OsThreadHostRuntime::bound_thread_state(previous_id) else {
        API_FAILURES.fetch_add(1, Ordering::Relaxed);
        return false;
    };
    let previous_waiting = previous_state == OsThreadState::Sleeping;
    let previous_terminated = previous_state == OsThreadState::Terminated;
    let published = arkeon_pokeplatinum::system_abi::publish_os_thread_host_current(
        thread_id.get(),
        previous_waiting,
        previous_terminated,
    );
    if !published {
        API_FAILURES.fetch_add(1, Ordering::Relaxed);
    }
    published
}

/// Número de chamadas OS_* de thread sem sessão válida ou com falha no host.
#[must_use]
pub fn os_thread_api_failure_count() -> u64 {
    API_FAILURES.load(Ordering::Acquire)
}

/// Inicializa launcher/idle e o scheduler da sessão host uma única vez.
///
/// A thread idle host fica registrada no scheduler, mas o event pump só pode
/// ser iniciado depois que a plataforma fornecer o produtor de frame/IRQ.
#[allow(non_snake_case)]
#[unsafe(export_name = "OS_InitThread")]
pub extern "C" fn os_init_thread() {
    let result = with_active_session_mut(GuestMemorySession::initialize_os_thread_runtime_once);
    match result {
        Some(Ok(true)) => {
            if !arkeon_pokeplatinum::system_abi::initialize_os_thread_host_state() {
                API_FAILURES.fetch_add(1, Ordering::Relaxed);
            }
        }
        // A sessão já publicou seus objetos C host-native. Não os zere nem
        // os reconstrua: código nativo pode manter OSThread* para esses records.
        Some(Ok(false)) => {}
        _ => {
            API_FAILURES.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Retorna TRUE se OS_InitThread já inicializou o scheduler desta sessão.
#[allow(non_snake_case)]
#[unsafe(export_name = "OS_IsThreadAvailable")]
pub extern "C" fn os_is_thread_available() -> i32 {
    match with_active_session_mut(|session| session.os_thread_host_runtime().is_some()) {
        Some(available) => i32::from(available),
        None => {
            API_FAILURES.fetch_add(1, Ordering::Relaxed);
            0
        }
    }
}

/// Cede o run-token da thread Nitro vinculada e aguarda sua retomada.
#[allow(non_snake_case)]
#[unsafe(export_name = "OS_YieldThread")]
pub extern "C" fn os_yield_thread() {
    match OsThreadHostRuntime::yield_bound_current_thread() {
        Ok(Some(_)) => {
            let _ = publish_bound_os_thread_host_current();
        }
        _ => {
            API_FAILURES.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Reavalia a fila Nitro e entrega o token a uma thread pronta de maior prioridade.
#[allow(non_snake_case)]
#[unsafe(export_name = "OS_RescheduleThread")]
pub extern "C" fn os_reschedule_thread() {
    match OsThreadHostRuntime::reschedule_bound_current_thread() {
        Ok(Some(_)) => {
            let _ = publish_bound_os_thread_host_current();
        }
        _ => {
            API_FAILURES.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Desabilita o reagendamento Nitro e retorna a profundidade anterior.
#[allow(non_snake_case)]
#[unsafe(export_name = "OS_DisableScheduler")]
pub extern "C" fn os_disable_scheduler() -> u32 {
    match OsThreadHostRuntime::disable_bound_current_scheduler() {
        Ok(Some(previous_depth)) => previous_depth,
        _ => {
            API_FAILURES.fetch_add(1, Ordering::Relaxed);
            0
        }
    }
}

/// Reabilita o reagendamento Nitro e retorna a profundidade anterior.
#[allow(non_snake_case)]
#[unsafe(export_name = "OS_EnableScheduler")]
pub extern "C" fn os_enable_scheduler() -> u32 {
    match OsThreadHostRuntime::enable_bound_current_scheduler() {
        Ok(Some(previous_depth)) => {
            let _ = publish_bound_os_thread_host_current();
            previous_depth
        }
        _ => {
            API_FAILURES.fetch_add(1, Ordering::Relaxed);
            0
        }
    }
}

/// Converte OS_Sleep em duração host usando a mesma conversão inteira de ticks
/// definida por OS_MilliSecondsToTicks no NitroSDK.
fn os_sleep_duration(milliseconds: u32) -> Duration {
    let ticks = milliseconds_to_ds_ticks(milliseconds);
    if ticks == 0 {
        return Duration::ZERO;
    }

    // ds_ticks_to_elapsed_nanos arredonda para baixo; um nanossegundo extra
    // garante que a amostra monotônica já alcançou o tick de disparo.
    let nanos = ds_ticks_to_elapsed_nanos(ticks).saturating_add(1);
    Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
}

/// Suspende a thread corrente até que o prazo convertido de ticks DS vença.
///
/// O scheduler devolve o run-token durante a espera. Um wakeup antecipado
/// faz a thread voltar a dormir, como OSi_SleepAlarmCallback/OS_Sleep no SDK.
/// A fila OSAlarm genérica e a IRQ de Timer 2 não estão implementadas por esta
/// compatibilidade host limitada.
#[allow(non_snake_case)]
#[unsafe(export_name = "OS_Sleep")]
pub extern "C" fn os_sleep(milliseconds: u32) {
    if crate::os_tick_ffi::OS_IsTickAvailable() == 0
        || crate::os_alarm_ffi::os_is_alarm_available() == 0
    {
        API_FAILURES.fetch_add(1, Ordering::Relaxed);
        return;
    }

    let duration = os_sleep_duration(milliseconds);
    match OsThreadHostRuntime::sleep_bound_current_thread_for(duration) {
        Ok(Some(_)) => {
            let _ = publish_bound_os_thread_host_current();
        }
        _ => {
            API_FAILURES.fetch_add(1, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        bind_os_thread_api, os_init_thread, os_is_thread_available, os_thread_api_failure_count,
    };
    use crate::guest_memory::GuestMemorySession;
    use arkeon_ds_services::{OsThreadKind, OsThreadPriority, OsThreadState};

    #[test]
    fn os_init_thread_creates_launcher_idle_scheduler_once() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(64, 32);
        let failures_before = os_thread_api_failure_count();

        {
            let _binding = bind_os_thread_api(&mut session);
            assert_eq!(os_is_thread_available(), 0);
            os_init_thread();
            assert_eq!(os_is_thread_available(), 1);

            // OS_InitThread é one-shot e não recria as identidades.
            os_init_thread();
            assert_eq!(os_is_thread_available(), 1);
        }

        let runtime = session
            .os_thread_host_runtime()
            .expect("scheduler inicializado pela ABI C");
        let (launcher, idle) = runtime.system_threads().expect("launcher e idle Nitro");
        let launcher_state = runtime.thread(launcher).expect("registro launcher");
        let idle_state = runtime.thread(idle).expect("registro idle");

        assert_eq!(launcher_state.kind, OsThreadKind::Launcher);
        assert_eq!(launcher_state.priority, OsThreadPriority::LAUNCHER);
        assert_eq!(launcher_state.state, OsThreadState::Running);
        assert_eq!(launcher_state.id.get(), 0);
        assert_eq!(idle_state.kind, OsThreadKind::Idle);
        assert_eq!(idle_state.priority, OsThreadPriority::IDLE);
        assert_eq!(idle_state.state, OsThreadState::Ready);
        assert_eq!(idle_state.id.get(), 1);

        // O C original recebe objetos host-native, separados dos wires guest.
        assert_eq!(
            arkeon_pokeplatinum::system_abi::os_thread_host_state(),
            [1, 1, 1, 1, 0, 16, 1, 1, 1, 32, 272, 32, 1, 0, 0, 1]
        );

        // A segunda chamada não cria identidades adicionais.
        assert_eq!(runtime.thread_count(), 2);
        assert_eq!(os_thread_api_failure_count(), failures_before);
    }

    #[test]
    #[allow(clippy::redundant_closure)] // C ABI exige closure Rust para FnOnce.
    fn os_yield_hands_off_the_run_token_and_waits_for_resumption() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        use super::{os_init_thread, os_yield_thread};
        use crate::guest_memory::GuestMemorySession;
        use arkeon_ds_services::OsThreadPriority;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        let mut session = GuestMemorySession::new(64, 32);
        session.with_os_thread_c_api(|| os_init_thread());
        let runtime = session
            .os_thread_host_runtime()
            .expect("scheduler Nitro inicializado");
        let (launcher, _) = runtime.system_threads().expect("launcher e idle");
        let wait_queue = session.os_irq_wait_queue().expect("fila IRQ");
        let worker_ran = Arc::new(AtomicBool::new(false));
        let worker_flag = Arc::clone(&worker_ran);
        let mut worker = runtime
            .spawn_user_task(
                launcher,
                wait_queue,
                OsThreadPriority::LAUNCHER,
                move || {
                    // A thread de usuário devolve o token ao launcher e só
                    // continua depois que o launcher cede o token novamente.
                    os_yield_thread();
                    worker_flag.store(true, Ordering::Release);
                },
            )
            .expect("criar worker host");

        let _launcher_binding = session
            .bind_os_thread_execution(launcher)
            .expect("vincular launcher");
        assert!(worker.wake(launcher).expect("acordar worker"));
        assert!(!worker.is_finished(), "worker deve aguardar a retomada");

        os_yield_thread();
        assert!(
            !worker.is_finished(),
            "o worker deve ter cedido o token e aguardado sua retomada"
        );
        os_yield_thread();

        worker.join().expect("recolher worker encerrado");
        assert!(worker.is_finished(), "worker deve terminar após a retomada");
        assert!(worker_ran.load(Ordering::Acquire));
    }

    #[test]
    fn os_sleep_requires_tick_alarm_and_a_bound_nitro_thread() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        use super::{os_sleep, os_thread_api_failure_count};
        use crate::os_alarm_ffi::os_init_alarm;
        use crate::os_tick_ffi::OS_InitTick;

        OS_InitTick();
        os_init_alarm();
        let before = os_thread_api_failure_count();
        os_sleep(0);
        assert_eq!(os_thread_api_failure_count(), before + 1);
    }

    #[test]
    #[allow(clippy::redundant_closure)] // C ABI exige closure Rust para FnOnce.
    fn os_sleep_releases_and_reclaims_the_bound_run_token() {
        use super::{os_init_thread, os_sleep, os_sleep_duration};
        use crate::guest_memory::GuestMemorySession;
        use crate::os_alarm_ffi::os_init_alarm;
        use crate::os_tick_ffi::OS_InitTick;
        use std::time::Instant;

        let mut session = GuestMemorySession::new(64, 32);
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        session.with_os_thread_c_api(|| os_init_thread());
        let (launcher, _) = session
            .os_thread_host_runtime()
            .unwrap()
            .system_threads()
            .unwrap();
        let _execution = session.bind_os_thread_execution(launcher).unwrap();
        OS_InitTick();
        os_init_alarm();

        let expected = os_sleep_duration(3);
        let started = Instant::now();
        os_sleep(3);
        assert!(started.elapsed() >= expected);
    }

    #[test]
    fn os_thread_bindings_isolate_guest_sessions() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let mut first = GuestMemorySession::new(64, 32);
        let mut second = GuestMemorySession::new(64, 32);

        {
            let _binding = bind_os_thread_api(&mut first);
            os_init_thread();
            assert_eq!(os_is_thread_available(), 1);
        }
        {
            let _binding = bind_os_thread_api(&mut second);
            assert_eq!(os_is_thread_available(), 0);
            os_init_thread();
            assert_eq!(os_is_thread_available(), 1);
        }

        let first_runtime = first.os_thread_host_runtime().expect("primeira sessão");
        let second_runtime = second.os_thread_host_runtime().expect("segunda sessão");
        assert_eq!(first_runtime.thread_count(), 2);
        assert_eq!(second_runtime.thread_count(), 2);
    }

    #[test]
    fn os_thread_symbols_fail_closed_without_a_bound_session() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let before = os_thread_api_failure_count();
        os_init_thread();
        assert_eq!(os_is_thread_available(), 0);
        assert_eq!(os_thread_api_failure_count(), before + 2);
    }

    #[test]
    fn os_init_thread_persists_one_irq_queue_for_the_session() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(64, 32);
        {
            let _binding = bind_os_thread_api(&mut session);
            os_init_thread();
        }

        let runtime = session.os_thread_host_runtime().unwrap();
        let (launcher, _) = runtime.system_threads().unwrap();
        let queue = session.os_irq_wait_queue().expect("fila IRQ persistente");

        {
            let _execution = session
                .bind_os_thread_execution(launcher)
                .expect("vincular launcher à fila IRQ");
            assert_eq!(runtime.current_thread(), Some(launcher));
            assert_eq!(runtime.wait_queue_waiter_count(queue), Ok(0));
        }

        assert_eq!(session.os_irq_wait_queue(), Some(queue));
        let before = os_thread_api_failure_count();
        {
            let _binding = bind_os_thread_api(&mut session);
            os_init_thread();
        }
        assert_eq!(session.os_irq_wait_queue(), Some(queue));
        assert_eq!(runtime.thread_count(), 2);
        assert_eq!(os_thread_api_failure_count(), before);
    }

    #[test]
    #[allow(clippy::redundant_closure)] // C ABI exige closure Rust para FnOnce.
    fn os_sleep_publishes_the_idle_record_and_launcher_after_resume() {
        use super::{os_init_thread, os_sleep, publish_bound_os_thread_host_current};
        use crate::guest_memory::GuestMemorySession;
        use crate::os_alarm_ffi::os_init_alarm;
        use crate::os_tick_ffi::OS_InitTick;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::thread;
        use std::time::Duration;

        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(64, 32);
        session.with_os_thread_c_api(|| os_init_thread());

        let runtime = session
            .os_thread_host_runtime()
            .expect("scheduler Nitro inicializado");
        let (launcher, _) = runtime.system_threads().expect("launcher e idle");
        let wait_queue = session.os_irq_wait_queue().expect("fila IRQ da sessão");
        let idle_published = Arc::new(AtomicBool::new(false));
        let launcher_waiting = Arc::new(AtomicBool::new(false));
        let observed_idle = Arc::clone(&idle_published);
        let observed_launcher_waiting = Arc::clone(&launcher_waiting);

        let idle_pump = runtime
            .spawn_idle_halt_hook(wait_queue, move || {
                let published = publish_bound_os_thread_host_current();
                let state = arkeon_pokeplatinum::system_abi::os_thread_host_state();
                if published && state[12] == 0 && state[13] == 1 {
                    observed_idle.store(true, Ordering::Release);
                    observed_launcher_waiting.store(state[14] == 1, Ordering::Release);
                }
                thread::sleep(Duration::from_millis(1));
            })
            .expect("iniciar a thread host idle");

        let _execution = session
            .bind_os_thread_execution(launcher)
            .expect("vincular launcher");
        OS_InitTick();
        os_init_alarm();
        os_sleep(8);

        assert!(
            idle_published.load(Ordering::Acquire),
            "a thread idle deve publicar seu registro C durante OS_Sleep"
        );
        assert!(
            launcher_waiting.load(Ordering::Acquire),
            "o registro C do launcher deve refletir o estado WAITING durante OS_Sleep"
        );
        let state = arkeon_pokeplatinum::system_abi::os_thread_host_state();
        assert_eq!(
            &state[12..14],
            &[1, 0],
            "launcher deve ser republicado depois de retomar"
        );

        drop(idle_pump);
    }
}
