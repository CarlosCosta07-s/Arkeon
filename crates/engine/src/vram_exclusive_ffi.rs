//! ABI host para a exclusividade VRAM do NitroSDK ARM9.
//!
//! O estado de ownership é armazenado na GuestMemorySession ativa. O módulo
//! exporta os três símbolos OSi_* chamados pelo código NitroSDK, sem estado
//! singleton compartilhado entre sessões.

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

/// Guarda que vincula os símbolos C OSi_* à sessão guest ARM9 atual.
#[must_use = "mantenha o binding vivo durante as chamadas C OSi_*"]
pub struct VramExclusiveApiBindingGuard<'session> {
    id: u64,
    _session: PhantomData<&'session mut GuestMemorySession>,
    _not_send_or_sync: PhantomData<Rc<()>>,
}

/// Instala uma sessão guest como backing dos locks VRAM C.
pub fn bind_vram_exclusive_api(
    session: &mut GuestMemorySession,
) -> VramExclusiveApiBindingGuard<'_> {
    let id = NEXT_BINDING_ID.with(|next| {
        let id = next.get();
        next.set(id.checked_add(1).unwrap_or(1));
        id
    });
    ACTIVE_SESSIONS.with(|sessions| sessions.borrow_mut().push((id, NonNull::from(session))));
    VramExclusiveApiBindingGuard {
        id,
        _session: PhantomData,
        _not_send_or_sync: PhantomData,
    }
}

impl Drop for VramExclusiveApiBindingGuard<'_> {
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

    // SAFETY: bind_vram_exclusive_api mantém o borrow mutável exclusivo no
    // lifetime do guarda, que é !Send/!Sync e remove o ponteiro ao sair do escopo.
    Some(operation(unsafe { pointer.as_mut() }))
}

/// Número de chamadas OSi_* sem sessão vinculada.
#[must_use]
pub fn vram_exclusive_api_failure_count() -> u64 {
    API_FAILURES.load(Ordering::Acquire)
}

/// Inicializa o bitmap e os nove lock IDs de VRAM do endpoint ARM9.
#[allow(non_snake_case)]
#[unsafe(export_name = "OSi_InitVramExclusive")]
pub extern "C" fn osi_init_vram_exclusive() {
    if !matches!(
        with_active_session_mut(|session| session.initialize_vram_exclusive_locks()),
        Some(())
    ) {
        API_FAILURES.fetch_add(1, Ordering::Relaxed);
    }
}

/// Tenta adquirir um conjunto de banks VRAM; retorna BOOL C como i32.
#[allow(non_snake_case)]
#[unsafe(export_name = "OSi_TryLockVram")]
pub extern "C" fn osi_try_lock_vram(bank: u16, lock_id: u16) -> i32 {
    match with_active_session_mut(|session| session.try_lock_vram_banks(bank, lock_id)) {
        Some(acquired) => i32::from(acquired),
        None => {
            API_FAILURES.fetch_add(1, Ordering::Relaxed);
            0
        }
    }
}

/// Libera somente as banks VRAM que pertencem ao lock ID informado.
#[allow(non_snake_case)]
#[unsafe(export_name = "OSi_UnlockVram")]
pub extern "C" fn osi_unlock_vram(bank: u16, lock_id: u16) {
    if !matches!(
        with_active_session_mut(|session| session.unlock_vram_banks(bank, lock_id)),
        Some(())
    ) {
        API_FAILURES.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        bind_vram_exclusive_api, osi_init_vram_exclusive, osi_try_lock_vram, osi_unlock_vram,
        vram_exclusive_api_failure_count,
    };
    use crate::guest_memory::GuestMemorySession;

    #[test]
    fn exported_osi_functions_use_the_session_backing() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(64, 32);
        let failures_before = vram_exclusive_api_failure_count();
        {
            let _binding = bind_vram_exclusive_api(&mut session);
            osi_init_vram_exclusive();
            assert_eq!(osi_try_lock_vram(0x0003, 7), 1);
            assert_eq!(osi_try_lock_vram(0x0002, 8), 0);
            assert_eq!(osi_try_lock_vram(0x0002, 7), 1);
            osi_unlock_vram(0x0001, 8);
            assert_eq!(osi_try_lock_vram(0x0001, 8), 0);
            osi_unlock_vram(0x0001, 7);
            assert_eq!(osi_try_lock_vram(0x0001, 8), 1);
        }
        assert_eq!(session.vram_exclusive_locks().occupied_mask(), 0x0003);
        assert_eq!(session.vram_exclusive_locks().owner(0), Some(8));
        assert_eq!(session.vram_exclusive_locks().owner(1), Some(7));
        assert_eq!(vram_exclusive_api_failure_count(), failures_before);
    }

    #[test]
    fn no_session_is_reported_and_try_lock_fails_closed() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let failures_before = vram_exclusive_api_failure_count();
        assert_eq!(osi_try_lock_vram(1, 3), 0);
        osi_init_vram_exclusive();
        osi_unlock_vram(1, 3);
        assert_eq!(vram_exclusive_api_failure_count(), failures_before + 3);
    }

    #[test]
    fn nested_bindings_restore_the_previous_guest_session() {
        let mut outer = GuestMemorySession::new(64, 32);
        let mut inner = GuestMemorySession::new(64, 32);
        {
            let _outer = bind_vram_exclusive_api(&mut outer);
            assert_eq!(osi_try_lock_vram(1, 10), 1);
            {
                let _inner = bind_vram_exclusive_api(&mut inner);
                assert_eq!(osi_try_lock_vram(1, 10), 1);
                assert_eq!(osi_try_lock_vram(1, 20), 0);
            }
            assert_eq!(osi_try_lock_vram(1, 20), 0);
        }
        assert_eq!(outer.vram_exclusive_locks().owner(0), Some(10));
        assert_eq!(inner.vram_exclusive_locks().owner(0), Some(10));
    }
}
