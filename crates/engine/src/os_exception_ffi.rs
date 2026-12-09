//! ABI host para OS_InitException e o registro do handler de exceção NitroSDK.
//!
//! O módulo preserva o comportamento observável de OS_InitException nos
//! endereços guest Main RAM/DTCM. O token de OSi_ExceptionHandler armazenado
//! em memória guest é um endereço host truncado para 32 bits; não é código ARM
//! nem pode ser chamado pelo guest. Captura real de exceções, contexto ARM e
//! vetores CP15 ainda não são implementados.

#![allow(unsafe_code)]

use core::cell::{Cell, RefCell};
use core::ffi::c_void;
use core::marker::PhantomData;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::guest_memory::GuestMemorySession;

/// Endereço guest espelhado usado pelo NitroSDK para o word do debugger.
pub const OS_EXCEPTION_DEBUGGER_VECTOR_GUEST_ADDRESS: u32 = 0x027F_FD9C;
/// Backing físico Main RAM de 4 MiB correspondente ao endereço guest espelhado.
pub const OS_EXCEPTION_DEBUGGER_VECTOR_PHYSICAL_ADDRESS: u32 = 0x023F_FD9C;
/// Slot DTCM definido por HW_DTCM_SYSRV + HW_DTCM_SYSRV_OFS_EXCP_VECTOR.
pub const OS_EXCEPTION_DTCM_VECTOR_ADDRESS: u32 =
    arkeon_cartridge::PLATINUM_SDK_TS_DTCM_BASE + 0x3FDC;
/// Limite inferior inclusivo dos endereços de debugger aceitos pelo NitroSDK.
pub const OS_EXCEPTION_DEBUGGER_HANDLER_START: u32 = 0x0260_0000;
/// Limite superior exclusivo dos endereços de debugger aceitos pelo NitroSDK.
pub const OS_EXCEPTION_DEBUGGER_HANDLER_END: u32 = 0x0280_0000;

/// Assinatura do callback NitroSDK OS_SetUserExceptionHandler.
pub type OsExceptionHandler = extern "C" fn(u32, *mut c_void);

/// Estado observável do adaptador host OS_InitException.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OsExceptionInitReport {
    /// True quando o ponteiro preexistente de debugger passou na validação Nitro.
    pub debugger_handler_preserved: bool,
    /// Ponteiro de debugger preservado, se válido.
    pub debugger_handler: Option<u32>,
    /// Valor mantido no slot de vetor de exceção do DTCM.
    pub exception_vector_value: u32,
    /// Valor mantido no word espelhado do debugger.
    pub debugger_vector_value: u32,
    /// Token host gravado quando não havia debugger válido.
    pub host_exception_handler_token: u32,
}

thread_local! {
    static ACTIVE_SESSIONS: RefCell<Vec<(u64, NonNull<GuestMemorySession>)>> =
        const { RefCell::new(Vec::new()) };
    static NEXT_BINDING_ID: Cell<u64> = const { Cell::new(1) };
}

static API_FAILURES: AtomicU64 = AtomicU64::new(0);
static HOST_EXCEPTION_HANDLER_CALLS: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
pub(crate) static OS_EXCEPTION_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Guarda que vincula os símbolos C de exceção a uma sessão guest exclusiva.
#[must_use = "mantenha o binding vivo durante a chamada C síncrona"]
pub struct OsExceptionApiBindingGuard<'session> {
    id: u64,
    _session: PhantomData<&'session mut GuestMemorySession>,
    _not_send_or_sync: PhantomData<Rc<()>>,
}

/// Vincula OS_InitException e as APIs de handler de usuário à sessão guest.
pub fn bind_os_exception_api(session: &mut GuestMemorySession) -> OsExceptionApiBindingGuard<'_> {
    let id = NEXT_BINDING_ID.with(|next| {
        let id = next.get();
        next.set(id.checked_add(1).unwrap_or(1));
        id
    });
    ACTIVE_SESSIONS.with(|sessions| sessions.borrow_mut().push((id, NonNull::from(session))));
    OsExceptionApiBindingGuard {
        id,
        _session: PhantomData,
        _not_send_or_sync: PhantomData,
    }
}

impl Drop for OsExceptionApiBindingGuard<'_> {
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
    // SAFETY: the guard carries the exclusive session borrow, is !Send/!Sync,
    // and removes the pointer when its scope ends on the same thread.
    Some(operation(unsafe { pointer.as_mut() }))
}

/// Exportado somente como token gravado em memória guest. Nunca deve ser chamado como código ARM.
#[inline(never)]
#[unsafe(export_name = "OSi_ExceptionHandler")]
pub extern "C" fn os_exception_handler_marker() -> ! {
    HOST_EXCEPTION_HANDLER_CALLS.fetch_add(1, Ordering::Relaxed);
    std::process::abort()
}

/// Retorna o token host truncado gravado no slot de vetor guest de 32 bits.
#[must_use]
pub fn host_exception_handler_guest_token() -> u32 {
    os_exception_handler_marker as *const () as usize as u32
}

/// Número de falhas em chamadas C sem sessão vinculada ou com backing ausente.
#[must_use]
pub fn os_exception_api_failure_count() -> u64 {
    API_FAILURES.load(Ordering::Acquire)
}

/// Número de vezes que o marcador host de exceção foi chamado inesperadamente.
#[must_use]
pub fn os_exception_handler_invocation_count() -> u64 {
    HOST_EXCEPTION_HANDLER_CALLS.load(Ordering::Acquire)
}

/// NitroSDK OS_InitException.
#[allow(non_snake_case)]
#[unsafe(export_name = "OS_InitException")]
pub extern "C" fn os_init_exception() {
    let result = with_active_session_mut(GuestMemorySession::initialize_os_exception_service);
    if !matches!(result, Some(Ok(_))) {
        API_FAILURES.fetch_add(1, Ordering::Relaxed);
    }
}

/// NitroSDK OS_SetUserExceptionHandler. O callback fica retido para futura
/// integração de diagnóstico host; nenhum contexto ou registrador ARM é sintetizado.
#[allow(non_snake_case)]
#[unsafe(export_name = "OS_SetUserExceptionHandler")]
pub extern "C" fn os_set_user_exception_handler(
    handler: Option<OsExceptionHandler>,
    argument: *mut c_void,
) {
    let result = with_active_session_mut(|session| {
        session.set_os_user_exception_handler(handler, argument as usize);
    });
    if result.is_none() {
        API_FAILURES.fetch_add(1, Ordering::Relaxed);
    }
}

/// NitroSDK OS_EnableUserExceptionHandlerOnDebugger. O host registra a solicitação
/// somente quando um debugger válido foi preservado; não instala um hook ARM/CP15.
#[allow(non_snake_case)]
#[unsafe(export_name = "OS_EnableUserExceptionHandlerOnDebugger")]
pub extern "C" fn os_enable_user_exception_handler_on_debugger() {
    let result = with_active_session_mut(|session| {
        session.request_os_user_exception_debugger_hook();
    });
    if result.is_none() {
        API_FAILURES.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        bind_os_exception_api, os_enable_user_exception_handler_on_debugger,
        os_exception_api_failure_count, os_init_exception, os_set_user_exception_handler,
    };
    use crate::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};
    use core::ffi::c_void;

    extern "C" fn user_handler(_: u32, _: *mut c_void) {}

    fn mapped_session() -> GuestMemorySession {
        let main_size = (arkeon_ds_services::PLATINUM_ARM9_MAIN_RAM_END
            - arkeon_ds_services::PLATINUM_ARM9_MAIN_RAM_BASE) as usize;
        let dtcm_size = arkeon_cartridge::PLATINUM_SDK_TS_DTCM_SIZE as usize;
        let mut session = GuestMemorySession::new(main_size + dtcm_size, main_size);
        session.allocate_arm9_main_ram().unwrap();
        session
            .allocate_region(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_DTCM_BASE),
                dtcm_size,
            )
            .unwrap();
        session
    }

    #[test]
    fn user_handler_registration_is_session_scoped_and_init_clears_it() {
        let _guard = super::OS_EXCEPTION_TEST_LOCK.lock().unwrap();
        let mut session = mapped_session();
        let failures_before = os_exception_api_failure_count();
        {
            let _binding = bind_os_exception_api(&mut session);
            os_set_user_exception_handler(Some(user_handler), 0x1234_usize as *mut c_void);
            super::with_active_session_mut(|active| {
                assert!(active.os_user_exception_handler_registered());
                assert_eq!(active.os_user_exception_handler_argument(), 0x1234);
            })
            .expect("session bound");
            os_init_exception();
            super::with_active_session_mut(|active| {
                assert!(!active.os_user_exception_handler_registered());
                assert_eq!(active.os_user_exception_handler_argument(), 0);
            })
            .expect("session bound after OS_InitException");
        }
        assert_eq!(os_exception_api_failure_count(), failures_before);
        assert!(session.os_exception_is_initialized());
    }

    #[test]
    fn debugger_hook_request_is_retained_only_for_a_valid_debugger() {
        let _guard = super::OS_EXCEPTION_TEST_LOCK.lock().unwrap();
        let mut session = mapped_session();
        let debugger = GuestAddress::new(super::OS_EXCEPTION_DEBUGGER_VECTOR_PHYSICAL_ADDRESS);
        session
            .write_u32_le(GuestMemoryDomain::Arm9, debugger, 0x0260_1000)
            .unwrap();
        {
            let _binding = bind_os_exception_api(&mut session);
            os_init_exception();
            os_enable_user_exception_handler_on_debugger();
            super::with_active_session_mut(|active| {
                assert_eq!(active.os_exception_debugger_handler(), Some(0x0260_1000));
                assert!(active.os_exception_debugger_hook_requested());
            })
            .expect("session bound");
        }
    }
}
