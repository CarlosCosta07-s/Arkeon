//! ABI C session-aware para as chamadas de callback PXI do NitroSDK.
//!
//! Os símbolos exportados seguem os protótipos Nitro. O host liga cada chamada
//! C à sessão ativa por um guarda TLS explícito; não existe singleton global de
//! cartucho nem ponteiro cru armazenado fora da duração da sessão.

#![allow(unsafe_code)]

use core::cell::{Cell, RefCell};
use core::ffi::c_int;
use core::marker::PhantomData;
use std::rc::Rc;

use arkeon_ds_services::pxi::PxiCReceiveCallback;

use crate::guest_memory::{GuestMemoryDomain, PxiReceiveService};

#[derive(Clone)]
struct ActivePxiBinding {
    service: PxiReceiveService,
    domain: GuestMemoryDomain,
}

thread_local! {
    static ACTIVE_BINDINGS: RefCell<Vec<(u64, ActivePxiBinding)>> =
        const { RefCell::new(Vec::new()) };
    static NEXT_BINDING_ID: Cell<u64> = const { Cell::new(1) };
}

/// Guarda que mantém os símbolos C de PXI ligados a uma sessão e endpoint.
///
/// O guarda não pode ser enviado a outra thread: o vínculo existe somente na
/// thread que executa o código C original. Drop remove o escopo correspondente,
/// preservando corretamente vínculos externos mesmo quando há chamadas aninhadas.
#[must_use = "mantenha o guarda vivo durante a chamada C que usa PXI"]
pub struct PxiApiBindingGuard {
    id: u64,
    _not_send_or_sync: PhantomData<Rc<()>>,
}

/// Instala o serviço PXI de uma sessão para as chamadas C feitas nesta thread.
///
/// O binding é empilhado e pode ser aninhado. Ao descartar o guarda, o binding
/// anterior volta a ser o ativo. A sessão continua sendo proprietária do estado.
#[must_use]
pub fn bind_pxi_api(service: PxiReceiveService, domain: GuestMemoryDomain) -> PxiApiBindingGuard {
    let id = NEXT_BINDING_ID.with(|next| {
        let id = next.get();
        next.set(id.checked_add(1).unwrap_or(1));
        id
    });

    ACTIVE_BINDINGS.with(|bindings| {
        bindings
            .borrow_mut()
            .push((id, ActivePxiBinding { service, domain }));
    });

    PxiApiBindingGuard {
        id,
        _not_send_or_sync: PhantomData,
    }
}

fn active_binding() -> Option<ActivePxiBinding> {
    ACTIVE_BINDINGS.with(|bindings| bindings.borrow().last().map(|(_, binding)| binding.clone()))
}

impl Drop for PxiApiBindingGuard {
    fn drop(&mut self) {
        ACTIVE_BINDINGS.with(|bindings| {
            let mut bindings = bindings.borrow_mut();
            if let Some(index) = bindings.iter().rposition(|(id, _)| *id == self.id) {
                bindings.remove(index);
            }
        });
    }
}

/// NitroSDK: PXI_SetFifoRecvCallback(int fifotag, PXIFifoCallback callback).
///
/// A tabela de callbacks e o bit correspondente de OSSystemWork são
/// atualizados no mesmo serviço PXI pertencente à sessão ativa. Sem binding
/// ativo ou com uma tag inválida, a chamada é ignorada com segurança.
#[unsafe(export_name = "PXI_SetFifoRecvCallback")]
pub extern "C" fn pxi_set_fifo_recv_callback(
    fifotag: c_int,
    callback: Option<PxiCReceiveCallback>,
) {
    let Ok(tag) = u8::try_from(fifotag) else {
        return;
    };
    let Some(binding) = active_binding() else {
        return;
    };

    let _ = binding
        .service
        .set_c_callback(binding.domain, tag, callback);
}

/// NitroSDK: BOOL PXI_IsCallbackReady(int fifotag, PXIProc proc).
///
/// Os valores proc seguem o enum NitroSDK: ARM9 = 0 e ARM7 = 1. Retorna
/// FALSE para tags/processadores inválidos ou quando não há sessão vinculada.
#[unsafe(export_name = "PXI_IsCallbackReady")]
pub extern "C" fn pxi_is_callback_ready(fifotag: c_int, proc: c_int) -> c_int {
    let Ok(tag) = u8::try_from(fifotag) else {
        return 0;
    };
    let domain = match proc {
        0 => GuestMemoryDomain::Arm9,
        1 => GuestMemoryDomain::Arm7,
        _ => return 0,
    };
    let Some(binding) = active_binding() else {
        return 0;
    };

    c_int::from(
        binding
            .service
            .is_callback_ready(domain, tag)
            .unwrap_or(false),
    )
}

#[cfg(test)]
mod tests {
    use super::{bind_pxi_api, pxi_is_callback_ready, pxi_set_fifo_recv_callback};
    use crate::guest_memory::{GuestMemoryDomain, GuestMemorySession};
    use core::ffi::c_int;

    extern "C" fn receive_noop(_tag: c_int, _data: u32, _error: c_int) {}

    #[test]
    fn c_callback_abi_updates_the_bound_sessions_shared_checker() {
        let session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_pxi_api(session.pxi_receive_service(), GuestMemoryDomain::Arm9);

        pxi_set_fifo_recv_callback(13, Some(receive_noop));

        assert_eq!(pxi_is_callback_ready(13, 0), 1);
        assert_eq!(pxi_is_callback_ready(13, 1), 0);
        assert_eq!(
            session.pxi_callback_ready_mask(GuestMemoryDomain::Arm9),
            1 << 13
        );

        pxi_set_fifo_recv_callback(13, None);

        assert_eq!(pxi_is_callback_ready(13, 0), 0);
        assert_eq!(session.pxi_callback_ready_mask(GuestMemoryDomain::Arm9), 0);
    }

    #[test]
    fn nested_bindings_restore_the_previous_game_session() {
        let outer = GuestMemorySession::new(4096, 4096);
        let inner = GuestMemorySession::new(4096, 4096);
        let _outer_binding = bind_pxi_api(outer.pxi_receive_service(), GuestMemoryDomain::Arm9);

        pxi_set_fifo_recv_callback(7, Some(receive_noop));
        assert_eq!(pxi_is_callback_ready(7, 0), 1);

        {
            let _inner_binding = bind_pxi_api(inner.pxi_receive_service(), GuestMemoryDomain::Arm9);
            assert_eq!(pxi_is_callback_ready(7, 0), 0);
            pxi_set_fifo_recv_callback(8, Some(receive_noop));
            assert_eq!(pxi_is_callback_ready(8, 0), 1);
        }

        assert_eq!(pxi_is_callback_ready(7, 0), 1);
        assert_eq!(pxi_is_callback_ready(8, 0), 0);
        assert_eq!(
            outer.pxi_callback_ready_mask(GuestMemoryDomain::Arm9),
            1 << 7
        );
        assert_eq!(
            inner.pxi_callback_ready_mask(GuestMemoryDomain::Arm9),
            1 << 8
        );
    }

    #[test]
    fn invalid_tags_and_processor_ids_fail_closed() {
        let session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_pxi_api(session.pxi_receive_service(), GuestMemoryDomain::Arm9);

        pxi_set_fifo_recv_callback(-1, Some(receive_noop));
        pxi_set_fifo_recv_callback(32, Some(receive_noop));

        assert_eq!(pxi_is_callback_ready(-1, 0), 0);
        assert_eq!(pxi_is_callback_ready(32, 0), 0);
        assert_eq!(pxi_is_callback_ready(13, 2), 0);
        assert_eq!(session.pxi_callback_ready_mask(GuestMemoryDomain::Arm9), 0);
    }

    #[test]
    fn calls_without_an_active_session_do_not_retain_or_share_callbacks() {
        pxi_set_fifo_recv_callback(5, Some(receive_noop));
        assert_eq!(pxi_is_callback_ready(5, 0), 0);
    }
}
