//! ABI host do serviço MI requerido pelo bootstrap ARM9 de Platinum.
//!
//! A implementação reproduz a parte usada por MI_Init no NitroSDK fixado:
//! atribuir todo o WRAM compartilhado ao ARM7 e parar DMA0. Ela não implementa
//! transferências DMA; somente o estado MMIO necessário para esta inicialização.

use core::cell::{Cell, RefCell};
use core::marker::PhantomData;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};
use arkeon_ds_services::{
    DMA_STOP_CLEAR_MASK_HIGH, DMA0_CONTROL_HIGH_ADDRESS, VRAMCNT_REGISTER_BASE,
};

const MI_WRAM_ARM7_ALL: u8 = 0x03;

thread_local! {
    static ACTIVE_SESSIONS: RefCell<Vec<(u64, NonNull<GuestMemorySession>)>> =
        const { RefCell::new(Vec::new()) };
    static NEXT_BINDING_ID: Cell<u64> = const { Cell::new(1) };
}

static API_FAILURES: AtomicU64 = AtomicU64::new(0);

/// Guarda que vincula MI_Init à sessão guest ARM9 atual.
///
/// O borrow mutável da sessão permanece exclusivo até o guarda ser descartado.
/// O guarda é local à thread, não pode ser enviado e restaura bindings externos
/// quando chamadas são aninhadas.
#[must_use = "mantenha o binding vivo durante a chamada C MI_Init"]
pub struct MiApiBindingGuard<'session> {
    id: u64,
    _session: PhantomData<&'session mut GuestMemorySession>,
    _not_send_or_sync: PhantomData<Rc<()>>,
}

/// Instala a sessão guest para chamadas C do serviço MI.
pub fn bind_mi_api(session: &mut GuestMemorySession) -> MiApiBindingGuard<'_> {
    let id = NEXT_BINDING_ID.with(|next| {
        let id = next.get();
        next.set(id.checked_add(1).unwrap_or(1));
        id
    });
    ACTIVE_SESSIONS.with(|sessions| sessions.borrow_mut().push((id, NonNull::from(session))));
    MiApiBindingGuard {
        id,
        _session: PhantomData,
        _not_send_or_sync: PhantomData,
    }
}

impl Drop for MiApiBindingGuard<'_> {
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

    // SAFETY: bind_mi_api mantém o borrow mutável exclusivo no lifetime do
    // guarda, que é !Send/!Sync e remove o ponteiro ao sair do escopo.
    Some(operation(unsafe { pointer.as_mut() }))
}

/// Número de chamadas MI C sem sessão válida ou que falharam no MMIO guest.
///
/// MI_Init possui ABI void; o host precisa consultar esta métrica para impedir
/// que uma etapa incompleta seja tratada como inicialização bem-sucedida.
#[must_use]
pub fn mi_api_failure_count() -> u64 {
    API_FAILURES.load(Ordering::Acquire)
}

fn write_wram_bank(
    session: &mut GuestMemorySession,
    mode: u8,
) -> Result<(), crate::guest_memory::GuestMemoryError> {
    session.write(
        GuestMemoryDomain::Arm9,
        GuestAddress::new(VRAMCNT_REGISTER_BASE + 7),
        &[mode],
    )
}

/// Atualiza o registrador WRAMCNT pelo símbolo C NitroSDK MI_SetWramBank.
///
/// O enum Nitro aceita somente os quatro modos 0–3. Valores inválidos ou
/// ausência de sessão são contabilizados, pois a ABI original retorna void.
#[allow(non_snake_case)]
#[unsafe(export_name = "MI_SetWramBank")]
pub extern "C" fn mi_set_wram_bank(mode: i32) {
    let result = with_active_session_mut(|session| {
        if !(0..=3).contains(&mode) {
            return false;
        }
        write_wram_bank(session, mode as u8).is_ok()
    });

    if !matches!(result, Some(true)) {
        API_FAILURES.fetch_add(1, Ordering::Relaxed);
    }
}

/// Lê o modo WRAMCNT atual pelo símbolo C NitroSDK MI_GetWramBank.
#[allow(non_snake_case)]
#[unsafe(export_name = "MI_GetWramBank")]
pub extern "C" fn mi_get_wram_bank() -> i32 {
    let result = with_active_session_mut(|session| {
        let mut value = [0_u8; 1];
        session
            .read(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(VRAMCNT_REGISTER_BASE + 7),
                &mut value,
            )
            .map(|()| i32::from(value[0] & 0x03))
    });

    match result {
        Some(Ok(mode)) => mode,
        Some(Err(_)) | None => {
            API_FAILURES.fetch_add(1, Ordering::Relaxed);
            0
        }
    }
}

/// NitroSDK MI_Init para o endpoint ARM9.
///
/// Executa MI_SetWramBank(MI_WRAM_ARM7_ALL) e MI_StopDma(0) usando o MMIO da
/// sessão ativa. Interrupções são desabilitadas durante a operação e sempre
/// restauradas, inclusive quando uma escrita/leitura MMIO falha.
///
/// A função não inicia transferências DMA nem implementa o mecanismo DMA.
#[allow(non_snake_case)]
#[unsafe(export_name = "MI_Init")]
pub extern "C" fn mi_init() {
    let result = with_active_session_mut(|session| {
        write_wram_bank(session, MI_WRAM_ARM7_ALL).and_then(|()| {
                // MI_SetWramBank precedes MI_StopDma in the SDK. Only the DMA
                // stop transaction masks interrupts.
                let irq_state = crate::os_irq_ffi::OS_DisableInterrupts();
                let dma_operation = (|| {
                    let control_address = GuestAddress::new(DMA0_CONTROL_HIGH_ADDRESS);
                    let control = session.read_u16_le(GuestMemoryDomain::Arm9, control_address)?;
                    session.write_u16_le(
                        GuestMemoryDomain::Arm9,
                        control_address,
                        control & !DMA_STOP_CLEAR_MASK_HIGH,
                    )?;
                    Ok::<(), crate::guest_memory::GuestMemoryError>(())
                })();
                let _ = crate::os_irq_ffi::OS_RestoreInterrupts(irq_state);
                dma_operation
            })
    });

    if !matches!(result, Some(Ok(()))) {
        API_FAILURES.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::{bind_mi_api, mi_api_failure_count, mi_init};
    use crate::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};
    use arkeon_ds_services::{
        DMA_STOP_CLEAR_MASK_HIGH, DMA0_CONTROL_HIGH_ADDRESS, VRAMCNT_REGISTER_BASE,
    };

    #[test]
    fn mi_init_sets_wram_to_arm7_and_stops_dma0_without_clobbering_other_bits() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(64, 32);
        let control_address = GuestAddress::new(DMA0_CONTROL_HIGH_ADDRESS);
        let original_control = 0xFFFF_u16;

        session
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(VRAMCNT_REGISTER_BASE + 7),
                &[0],
            )
            .expect("preparar WRAMCNT inicial ARM9");
        let shared_wram = GuestAddress::new(arkeon_ds_services::SHARED_WRAM_GUEST_BASE + 0x100);
        session
            .write(GuestMemoryDomain::Arm9, shared_wram, &[0xA9])
            .expect("gravar bytes antes de atribuir WRAM ao ARM7");
        let mut arm7_before = [0xFF];
        session
            .read(GuestMemoryDomain::Arm7, shared_wram, &mut arm7_before)
            .expect("ARM7 não tem WRAM antes de MI_Init");
        assert_eq!(arm7_before, [0]);
        session
            .write_u16_le(GuestMemoryDomain::Arm9, control_address, original_control)
            .expect("preparar DMA0CNT");
        let before_failures = mi_api_failure_count();

        {
            let _binding = bind_mi_api(&mut session);
            mi_init();
        }

        let mut wram = [0_u8; 1];
        session
            .read(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(VRAMCNT_REGISTER_BASE + 7),
                &mut wram,
            )
            .expect("ler WRAMCNT");
        let control_after = session
            .read_u16_le(GuestMemoryDomain::Arm9, control_address)
            .expect("ler DMA0CNT");
        assert_eq!(wram, [3]);
        assert_eq!(control_after, original_control & !DMA_STOP_CLEAR_MASK_HIGH);

        let mut arm7_after = [0];
        let mut arm9_after = [0xFF];
        session
            .read(GuestMemoryDomain::Arm7, shared_wram, &mut arm7_after)
            .expect("ARM7 recebe a janela compartilhada depois de MI_Init");
        session
            .read(GuestMemoryDomain::Arm9, shared_wram, &mut arm9_after)
            .expect("ARM9 deixa de possuir a janela depois de MI_Init");
        assert_eq!(arm7_after, [0xA9]);
        assert_eq!(arm9_after, [0]);
        assert_eq!(
            mi_api_failure_count(),
            before_failures,
            "MI_Init deve reportar sucesso somente após as duas operações MMIO"
        );
    }

    #[test]
    fn mi_set_and_get_wram_bank_expose_all_nitro_modes() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(64, 32);
        let failures_before = mi_api_failure_count();
        {
            let _binding = bind_mi_api(&mut session);
            for mode in 0..=3 {
                super::mi_set_wram_bank(mode);
                assert_eq!(super::mi_get_wram_bank(), mode);
            }
            super::mi_set_wram_bank(4);
            assert_eq!(super::mi_get_wram_bank(), 3);
        }
        assert_eq!(mi_api_failure_count(), failures_before + 1);
    }

    #[test]
    fn mi_init_without_a_bound_session_is_reported_as_failure() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let before_failures = mi_api_failure_count();
        mi_init();
        assert_eq!(mi_api_failure_count(), before_failures + 1);
    }

    #[test]
    fn nested_bindings_restore_the_outer_session() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let mut outer = GuestMemorySession::new(64, 32);
        let mut inner = GuestMemorySession::new(64, 32);
        let control_address = GuestAddress::new(DMA0_CONTROL_HIGH_ADDRESS);
        outer
            .write_u16_le(GuestMemoryDomain::Arm9, control_address, 0xFFFF)
            .expect("preparar DMA outer");
        inner
            .write_u16_le(GuestMemoryDomain::Arm9, control_address, 0x1234)
            .expect("preparar DMA inner");

        {
            let _outer_binding = bind_mi_api(&mut outer);
            {
                let _inner_binding = bind_mi_api(&mut inner);
                mi_init();
            }
            mi_init();
        }

        assert_eq!(
            outer.read_u16_le(GuestMemoryDomain::Arm9, control_address),
            Ok(!DMA_STOP_CLEAR_MASK_HIGH)
        );
        assert_eq!(
            inner.read_u16_le(GuestMemoryDomain::Arm9, control_address),
            Ok(0x1234 & !DMA_STOP_CLEAR_MASK_HIGH)
        );
    }
}
