//! Símbolos C NitroSDK do checker da pilha IRQ ligados à sessão guest ativa.
//!
//! O vínculo é thread-local e limitado a uma chamada síncrona do host. Ele usa
//! um ponteiro emprestado para a sessão, protegido por um guarda que não pode
//! ser movido entre threads nem sobreviver ao borrow mutável da sessão.

#![allow(unsafe_code)]

use core::cell::{Cell, RefCell};
use core::ffi::c_int;
use core::marker::PhantomData;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::guest_memory::GuestMemorySession;
use crate::platinum_irq_stack::{
    PlatinumIrqStackStatus, initialize_platinum_irq_stack_checker,
    platinum_irq_stack_status, set_platinum_irq_stack_warning_offset,
};

const OS_STACK_NO_ERROR: c_int = 0;
const OS_STACK_OVERFLOW: c_int = 1;
const OS_STACK_ABOUT_TO_OVERFLOW: c_int = 2;
const OS_STACK_UNDERFLOW: c_int = 3;
/// Sentinel host-only: a sessão não estava vinculada ou a leitura falhou.
const OS_STACK_HOST_SERVICE_ERROR: c_int = -1;

thread_local! {
    static ACTIVE_SESSIONS: RefCell<Vec<(u64, NonNull<GuestMemorySession>)>> =
        const { RefCell::new(Vec::new()) };
    static NEXT_BINDING_ID: Cell<u64> = const { Cell::new(1) };
}

static API_FAILURES: AtomicU64 = AtomicU64::new(0);

/// Guarda que liga os símbolos C do checker IRQ a uma sessão guest.
///
/// O borrow exclusivo impede que a sessão seja movida ou acessada pelo host
/// enquanto o C original está usando os seus serviços. O guarda é local à
/// thread e remove exatamente o vínculo que instalou, inclusive em escopos
/// aninhados.
#[must_use = "mantenha o guarda vivo durante a chamada C que usa o checker IRQ"]
pub struct PlatinumIrqStackApiBindingGuard<'session> {
    id: u64,
    _session: PhantomData<&'session mut GuestMemorySession>,
    _not_send_or_sync: PhantomData<Rc<()>>,
}

/// Vincula a sessão guest corrente aos símbolos C OS_SetIrqStackChecker,
/// OS_SetIrqStackWarningOffset e OS_GetIrqStackStatus.
pub fn bind_platinum_irq_stack_api(
    session: &mut GuestMemorySession,
) -> PlatinumIrqStackApiBindingGuard<'_> {
    let id = NEXT_BINDING_ID.with(|next| {
        let id = next.get();
        next.set(id.checked_add(1).unwrap_or(1));
        id
    });
    let pointer = NonNull::from(session);

    ACTIVE_SESSIONS.with(|sessions| sessions.borrow_mut().push((id, pointer)));

    PlatinumIrqStackApiBindingGuard {
        id,
        _session: PhantomData,
        _not_send_or_sync: PhantomData,
    }
}

impl Drop for PlatinumIrqStackApiBindingGuard<'_> {
    fn drop(&mut self) {
        ACTIVE_SESSIONS.with(|sessions| {
            let mut sessions = sessions.borrow_mut();
            if let Some(index) = sessions.iter().rposition(|(id, _)| *id == self.id) {
                sessions.remove(index);
            }
        });
    }
}

fn with_active_session_mut<R>(
    operation: impl FnOnce(&mut GuestMemorySession) -> R,
) -> Option<R> {
    let mut pointer = ACTIVE_SESSIONS.with(|sessions| {
        sessions.borrow().last().map(|(_, pointer)| *pointer)
    })?;

    // SAFETY: bind_platinum_irq_stack_api obtains this pointer from an exclusive
    // borrow of GuestMemorySession. Its guard carries that borrow's lifetime,
    // is !Send/!Sync, and removes the pointer on Drop. The only way to reach
    // this function is on the same thread while that guard is alive. The
    // closure completes before another access can obtain a mutable reference.
    Some(operation(unsafe { pointer.as_mut() }))
}

/// Número acumulado de falhas nas chamadas C do checker IRQ.
///
/// A ABI Nitro usa funções void para os dois setters. O host expõe este contador
/// para que o bootstrap possa detectar uma chamada sem binding ou uma falha de
/// acesso guest sem inventar um valor válido de OSStackStatus.
#[must_use]
pub fn platinum_irq_stack_api_failure_count() -> u64 {
    API_FAILURES.load(Ordering::Acquire)
}

/// NitroSDK OS_SetIrqStackChecker: grava os marcadores de base e topo na sessão ativa.
#[unsafe(export_name = "OS_SetIrqStackChecker")]
pub extern "C" fn os_set_irq_stack_checker() {
    let result = with_active_session_mut(initialize_platinum_irq_stack_checker);
    if !matches!(result, Some(Ok(()))) {
        API_FAILURES.fetch_add(1, Ordering::Relaxed);
    }
}

/// NitroSDK OS_SetIrqStackWarningOffset: instala o marcador intermediário da pilha IRQ.
#[unsafe(export_name = "OS_SetIrqStackWarningOffset")]
pub extern "C" fn os_set_irq_stack_warning_offset(offset: u32) {
    let result = with_active_session_mut(|session| {
        set_platinum_irq_stack_warning_offset(session, offset)
    });
    if !matches!(result, Some(Ok(()))) {
        API_FAILURES.fetch_add(1, Ordering::Relaxed);
    }
}

/// NitroSDK OS_GetIrqStackStatus: retorna OSStackStatus ou -1 em erro do serviço host.
#[unsafe(export_name = "OS_GetIrqStackStatus")]
pub extern "C" fn os_get_irq_stack_status() -> c_int {
    let result = with_active_session_mut(platinum_irq_stack_status);
    match result {
        Some(Ok(status)) => match status {
            PlatinumIrqStackStatus::NoError => OS_STACK_NO_ERROR,
            PlatinumIrqStackStatus::Overflow => OS_STACK_OVERFLOW,
            PlatinumIrqStackStatus::AboutToOverflow => OS_STACK_ABOUT_TO_OVERFLOW,
            PlatinumIrqStackStatus::Underflow => OS_STACK_UNDERFLOW,
        },
        Some(Err(_)) | None => {
            API_FAILURES.fetch_add(1, Ordering::Relaxed);
            OS_STACK_HOST_SERVICE_ERROR
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        bind_platinum_irq_stack_api, os_get_irq_stack_status, os_set_irq_stack_checker,
        os_set_irq_stack_warning_offset, with_active_session_mut,
    };
    use crate::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};
    use crate::platinum_irq_stack::{
        PLATINUM_IRQ_STACK_BOTTOM_MAGIC, PLATINUM_IRQ_STACK_TOP_MAGIC,
        PLATINUM_IRQ_STACK_WARNING_MAGIC,
    };

    fn session_with_dtcm() -> GuestMemorySession {
        let size = arkeon_cartridge::PLATINUM_SDK_TS_DTCM_SIZE as usize;
        let mut session = GuestMemorySession::new(size, size);
        session
            .allocate_region(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_DTCM_BASE),
                size,
            )
            .expect("mapear DTCM de 16 KiB");
        session
    }

    #[test]
    fn exported_sdk_symbols_use_the_bound_session_and_nitro_status_values() {
        let mut session = session_with_dtcm();
        {
            let _binding = bind_platinum_irq_stack_api(&mut session);
            os_set_irq_stack_checker();
            assert_eq!(os_get_irq_stack_status(), 0);

            os_set_irq_stack_warning_offset(0x100);
            assert_eq!(os_get_irq_stack_status(), 0);

            with_active_session_mut(|session| {
                session
                    .write_u32_le(
                        GuestMemoryDomain::Arm9,
                        GuestAddress::new(
                            arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_START + 0x100,
                        ),
                        0,
                    )
                    .expect("corromper marcador warning");
            })
            .expect("sessão vinculada");
            assert_eq!(os_get_irq_stack_status(), 2);

            with_active_session_mut(|session| {
                session
                    .write_u32_le(
                        GuestMemoryDomain::Arm9,
                        GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_START),
                        0,
                    )
                    .expect("corromper marcador superior");
            })
            .expect("sessão vinculada");
            assert_eq!(os_get_irq_stack_status(), 1);
        }

        assert_eq!(
            session.read_u32_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_START),
            ),
            Ok(0)
        );
        assert_eq!(
            session.read_u32_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_END - 4),
            ),
            Ok(PLATINUM_IRQ_STACK_BOTTOM_MAGIC)
        );
        assert_eq!(PLATINUM_IRQ_STACK_TOP_MAGIC, 0x7BF9_DD5B);
        assert_eq!(PLATINUM_IRQ_STACK_WARNING_MAGIC, 0x597D_FBD9);
    }

    #[test]
    fn unbound_status_reports_host_service_error_instead_of_no_error() {
        assert_eq!(os_get_irq_stack_status(), -1);
    }
}
