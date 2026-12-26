//! Tradução C de endereços guest, vinculada a uma sessão e domínio ARM.
//!
//! O binding é TLS, empilhado e exclusivo. A ABI recebe o tamanho e o
//! alinhamento do tipo C, para que o mapa valide o intervalo antes de expor
//! qualquer ponteiro. Esta etapa só traduz backings comuns já mapeados;
//! registradores, VRAM, palette/OAM, entrada, OSSystemWork e PXI continuam
//! exigindo os dispatchers próprios.

use core::cell::{Cell, RefCell};
use core::ffi::c_void;
use core::marker::PhantomData;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};

#[derive(Clone, Copy)]
struct ActiveDsAddressBinding {
    session: NonNull<GuestMemorySession>,
    domain: GuestMemoryDomain,
}

thread_local! {
    static ACTIVE_BINDINGS: RefCell<Vec<(u64, ActiveDsAddressBinding)>> =
        const { RefCell::new(Vec::new()) };
    static NEXT_BINDING_ID: Cell<u64> = const { Cell::new(1) };
}

static API_FAILURES: AtomicU64 = AtomicU64::new(0);

/// Guarda o vínculo entre `Arkeon_DsPtr` e uma sessão guest.
///
/// O tipo não pode ser enviado a outra thread. Seu lifetime mantém o borrow
/// exclusivo da sessão até o último uso do ponteiro C traduzido.
#[must_use = "mantenha o guarda vivo enquanto o código C puder acessar memória guest"]
pub struct DsAddressApiBindingGuard<'session> {
    id: u64,
    previous_translator: Option<arkeon_ds_sdk_compat::DsAddressTranslator>,
    _session: PhantomData<&'session mut GuestMemorySession>,
    _not_send_or_sync: PhantomData<Rc<()>>,
}

/// Instala uma sessão e um espaço ARM9/ARM7 como destino do tradutor C.
pub fn bind_ds_address_api(
    session: &mut GuestMemorySession,
    domain: GuestMemoryDomain,
) -> DsAddressApiBindingGuard<'_> {
    let id = NEXT_BINDING_ID.with(|next| {
        let id = next.get();
        next.set(id.checked_add(1).unwrap_or(1));
        id
    });
    let binding = ActiveDsAddressBinding {
        session: NonNull::from(session),
        domain,
    };

    ACTIVE_BINDINGS.with(|bindings| bindings.borrow_mut().push((id, binding)));
    let previous_translator =
        arkeon_ds_sdk_compat::exchange_ds_address_translator(Some(arkeon_ds_ptr));

    // The NNS model adapter stores stable callbacks; actual memory access is
    // dispatched through this thread's active GuestMemorySession binding.
    crate::gx_vram_ffi::install_nns_g3d_texture_callbacks();
    crate::gx_obj_transfer_ffi::install_nns_g2d_obj_transfer_callbacks();
    crate::gfd_vram_ffi::install_nns_gfd_callbacks();

    DsAddressApiBindingGuard {
        id,
        previous_translator,
        _session: PhantomData,
        _not_send_or_sync: PhantomData,
    }
}

impl Drop for DsAddressApiBindingGuard<'_> {
    fn drop(&mut self) {
        ACTIVE_BINDINGS.with(|bindings| {
            let mut bindings = bindings.borrow_mut();
            if let Some(index) = bindings.iter().rposition(|(id, _)| *id == self.id) {
                bindings.remove(index);
            }
        });
        arkeon_ds_sdk_compat::exchange_ds_address_translator(self.previous_translator);
    }
}

/// Executa uma operação sobre a sessão C ativa nesta thread e domínio.
pub(crate) fn with_active_session_mut<R>(
    operation: impl FnOnce(&mut GuestMemorySession, GuestMemoryDomain) -> R,
) -> Option<R> {
    let binding =
        ACTIVE_BINDINGS.with(|bindings| bindings.borrow().last().map(|(_, value)| *value))?;
    let mut session_pointer = binding.session;

    // SAFETY: bind_ds_address_api recebe &mut GuestMemorySession e devolve um
    // guarda que mantém esse borrow exclusivo, é !Send/!Sync e remove o ponteiro
    // ao sair do escopo. A closure termina antes da próxima chamada FFI poder
    // criar outra referência mutável. O código C só recebe um ponteiro cru e
    // deve usá-lo enquanto o mesmo guarda continuar vivo.
    Some(operation(
        unsafe { session_pointer.as_mut() },
        binding.domain,
    ))
}

/// Número acumulado de falhas na tradução de endereços solicitada pelo código C.
///
/// O bootstrap deve comparar este contador antes/depois de cada etapa nativa.
/// A ABI C retorna NULL em falha em vez de fabricar um ponteiro válido.
#[must_use]
pub fn ds_address_api_failure_count() -> u64 {
    API_FAILURES.load(Ordering::Acquire)
}

/// Resolve um endereço guest para o backing host do domínio atualmente vinculado.
///
/// O chamador C deve informar o tamanho e alinhamento do tipo que vai acessar.
/// Retorna NULL quando não existe binding, quando o intervalo não está mapeado,
/// quando o alinhamento é inválido ou quando o endereço pertence a um dispositivo
/// que ainda não possui uma API de ponteiro apropriada. O ponteiro não pode ser
/// guardado depois de o binding ser removido.
#[unsafe(export_name = "Arkeon_DsPtr")]
pub extern "C" fn arkeon_ds_ptr(
    address: u32,
    access_size: u32,
    required_alignment: u32,
) -> *mut c_void {
    if access_size == 0
        || required_alignment == 0
        || !required_alignment.is_power_of_two()
        || !address.is_multiple_of(required_alignment)
    {
        API_FAILURES.fetch_add(1, Ordering::Relaxed);
        return std::ptr::null_mut();
    }

    // O C Nitro forneceu um endereço guest alinhado segundo o contrato DS.
    // Os adaptadores MI acessam bytes little-endian, portanto o backing host
    // não precisa compartilhar o alinhamento de palavra do hardware ARM.
    let result = with_active_session_mut(|session, domain| {
        session.resolve_host_pointer(domain, GuestAddress::new(address), access_size as usize, 1)
    });

    match result {
        Some(Ok(pointer)) => pointer.as_ptr().cast::<c_void>(),
        Some(Err(_)) | None => {
            API_FAILURES.fetch_add(1, Ordering::Relaxed);
            std::ptr::null_mut()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{arkeon_ds_ptr, bind_ds_address_api, ds_address_api_failure_count};
    use crate::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};

    fn session_with_main_ram() -> GuestMemorySession {
        let mut session = GuestMemorySession::new(4096, 4096);
        session
            .allocate_region(GuestMemoryDomain::Arm9, GuestAddress::new(0x0200_8000), 64)
            .expect("mapear backing de RAM guest");
        session
    }

    #[test]
    fn c_translator_returns_only_a_checked_aligned_mapped_ram_pointer() {
        let mut session = session_with_main_ram();
        {
            let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
            let pointer = arkeon_ds_ptr(0x0200_8008, 4, 4);
            assert!(!pointer.is_null());
            assert_eq!((pointer as usize) % 4, 0);

            // SAFETY: o binding mantém a sessão exclusiva; o intervalo de quatro
            // bytes foi validado antes da obtenção do ponteiro e continua mapeado.
            unsafe { pointer.cast::<u32>().write(0xA55A_1234) };
        }

        assert_eq!(
            session.read_u32_le(GuestMemoryDomain::Arm9, GuestAddress::new(0x0200_8008),),
            Ok(0xA55A_1234)
        );
    }

    #[test]
    fn c_translator_refuses_unbound_unmapped_misaligned_and_device_addresses() {
        let before = ds_address_api_failure_count();
        assert!(arkeon_ds_ptr(0x0200_8000, 4, 4).is_null());

        let mut session = session_with_main_ram();
        {
            let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
            assert!(arkeon_ds_ptr(0x0200_8040, 4, 4).is_null());
            assert!(arkeon_ds_ptr(0x0200_8001, 4, 4).is_null());
            assert!(arkeon_ds_ptr(0x0400_0000, 4, 4).is_null());
            assert!(arkeon_ds_ptr(0x0600_0000, 4, 4).is_null());
        }

        assert!(ds_address_api_failure_count() >= before + 5);
    }

    #[test]
    fn nested_bindings_restore_the_previous_guest_session() {
        let mut outer = session_with_main_ram();
        let mut inner = session_with_main_ram();
        outer
            .write_u32_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0200_8008),
                0x1111_2222,
            )
            .expect("gravar valor externo");
        inner
            .write_u32_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0200_8008),
                0x3333_4444,
            )
            .expect("gravar valor interno");

        {
            let _outer_binding = bind_ds_address_api(&mut outer, GuestMemoryDomain::Arm9);
            let outer_pointer = arkeon_ds_ptr(0x0200_8008, 4, 4);
            assert!(!outer_pointer.is_null());

            {
                let _inner_binding = bind_ds_address_api(&mut inner, GuestMemoryDomain::Arm9);
                let inner_pointer = arkeon_ds_ptr(0x0200_8008, 4, 4);
                assert!(!inner_pointer.is_null());
                assert_ne!(outer_pointer, inner_pointer);
            }

            let restored_pointer = arkeon_ds_ptr(0x0200_8008, 4, 4);
            assert_eq!(outer_pointer, restored_pointer);
        }
    }
}
