//! ABI host do prefixo de inicialização Nitro VAlarm ARM9.
//!
//! Exporta OS_InitVAlarm e OS_IsVAlarmAvailable. O agendador de callbacks por
//! scanline permanece separado até o host publicar VCount reais por frame.

use core::cell::{Cell, RefCell};
use core::marker::PhantomData;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::guest_memory::GuestMemorySession;

thread_local! {
    static ACTIVE_SESSIONS: RefCell<Vec<(u64, NonNull<GuestMemorySession>)>> =
        const { RefCell::new(Vec::new()) };
    static NEXT_BINDING_ID: Cell<u64> = const { Cell::new(1) };
}

static API_FAILURES: AtomicU64 = AtomicU64::new(0);

/// Guarda que vincula OS_InitVAlarm à sessão guest ARM9 atual.
#[must_use = "mantenha o binding vivo durante as chamadas C VAlarm"]
pub struct VAlarmApiBindingGuard<'session> {
    id: u64,
    _session: PhantomData<&'session mut GuestMemorySession>,
    _not_send_or_sync: PhantomData<Rc<()>>,
}

/// Instala uma sessão guest como destino dos símbolos C VAlarm.
pub fn bind_v_alarm_api(session: &mut GuestMemorySession) -> VAlarmApiBindingGuard<'_> {
    let id = NEXT_BINDING_ID.with(|next| {
        let id = next.get();
        next.set(id.checked_add(1).unwrap_or(1));
        id
    });
    ACTIVE_SESSIONS.with(|sessions| sessions.borrow_mut().push((id, NonNull::from(session))));
    VAlarmApiBindingGuard {
        id,
        _session: PhantomData,
        _not_send_or_sync: PhantomData,
    }
}

impl Drop for VAlarmApiBindingGuard<'_> {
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

    // SAFETY: bind_v_alarm_api mantém o borrow mutável exclusivo no lifetime
    // do guarda, que é !Send/!Sync e remove o ponteiro ao sair do escopo.
    Some(operation(unsafe { pointer.as_mut() }))
}

/// Número de chamadas VAlarm C sem sessão guest vinculada.
#[must_use]
pub fn v_alarm_api_failure_count() -> u64 {
    API_FAILURES.load(Ordering::Acquire)
}

/// Inicializa a fila VAlarm vazia e desabilita a interrupção VCount na primeira chamada.
#[allow(non_snake_case)]
#[unsafe(export_name = "OS_InitVAlarm")]
pub extern "C" fn os_init_v_alarm() {
    let initialized = with_active_session_mut(GuestMemorySession::initialize_v_alarm_once);
    match initialized {
        Some(true) => {
            let _ = crate::os_irq_ffi::OS_DisableIrqMask(crate::os_irq_ffi::OS_IE_V_COUNT);
        }
        Some(false) => {}
        None => {
            API_FAILURES.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Retorna TRUE quando OS_InitVAlarm já foi executado para a sessão vinculada.
#[allow(non_snake_case)]
#[unsafe(export_name = "OS_IsVAlarmAvailable")]
pub extern "C" fn os_is_v_alarm_available() -> i32 {
    match with_active_session_mut(|session| session.v_alarm_is_available()) {
        Some(available) => i32::from(available),
        None => {
            API_FAILURES.fetch_add(1, Ordering::Relaxed);
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        bind_v_alarm_api, os_init_v_alarm, os_is_v_alarm_available, v_alarm_api_failure_count,
    };
    use crate::guest_memory::GuestMemorySession;
    use crate::os_irq_ffi::{
        IRQ_CONTROL_TEST_LOCK, OS_EnableIrqMask, OS_GetIrqMask, OS_IE_V_COUNT, OS_SetIrqMask,
    };

    #[test]
    fn os_init_v_alarm_resets_state_and_disables_vcount_once() {
        let _irq_guard = IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let previous_mask = OS_GetIrqMask();
        OS_SetIrqMask(previous_mask | OS_IE_V_COUNT);

        let mut session = GuestMemorySession::new(64, 32);
        {
            let _binding = bind_v_alarm_api(&mut session);
            assert_eq!(os_is_v_alarm_available(), 0);
            os_init_v_alarm();
            assert_eq!(os_is_v_alarm_available(), 1);
            assert_eq!(OS_GetIrqMask() & OS_IE_V_COUNT, 0);

            // NitroSDK só desabilita VCount dentro do bloco de primeira chamada.
            OS_EnableIrqMask(OS_IE_V_COUNT);
            os_init_v_alarm();
            assert_ne!(OS_GetIrqMask() & OS_IE_V_COUNT, 0);
        }

        assert!(session.v_alarm_is_available());
        OS_SetIrqMask(previous_mask);
    }

    #[test]
    fn v_alarm_symbols_fail_closed_without_a_bound_session() {
        let _irq_guard = IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let before = v_alarm_api_failure_count();
        os_init_v_alarm();
        assert_eq!(os_is_v_alarm_available(), 0);
        assert_eq!(v_alarm_api_failure_count(), before + 2);
    }

    #[test]
    fn v_alarm_state_is_isolated_between_guest_sessions() {
        let _irq_guard = IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let mut first = GuestMemorySession::new(64, 32);
        let second = GuestMemorySession::new(64, 32);
        {
            let _binding = bind_v_alarm_api(&mut first);
            os_init_v_alarm();
            assert_eq!(os_is_v_alarm_available(), 1);
        }
        {
            let mut second = second;
            let _binding = bind_v_alarm_api(&mut second);
            assert_eq!(os_is_v_alarm_available(), 0);
            os_init_v_alarm();
            assert_eq!(os_is_v_alarm_available(), 1);
        }
        assert!(first.v_alarm_is_available());
    }
}
