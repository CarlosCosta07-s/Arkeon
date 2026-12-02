//! Exportações C host para os serviços de flags/espera de IRQ do NitroSDK.
//!
//! Esta ponte implementa somente a área de flags observáveis por
//! OS_GetIrqCheckFlag/OS_ClearIrqCheckFlag/OS_SetIrqCheckFlag/OS_WaitIrq/
//! OS_WaitVBlankIntr/OS_GetVBlankCount.
//! Ela não registra handlers, não habilita IRQs físicas, não acessa
//! registradores do DS e não reproduz o scheduler Nitro.
//! A espera usa uma Condvar hospedeira e bloqueia a thread chamadora.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::OnceLock;

use arkeon_ds_services::{IrqMask, IrqWaitError, IrqWaitQueue};

static HOST_IRQ_QUEUE: OnceLock<IrqWaitQueue> = OnceLock::new();
static CLEAR_WAIT_CALLS: [AtomicU64; 32] = [const { AtomicU64::new(0) }; 32];
static HOST_VBLANK_COUNT: AtomicU32 = AtomicU32::new(0);
static INVALID_CALLS: AtomicU64 = AtomicU64::new(0);

/// Máscara NitroSDK do evento VBlank (bit 0 da IE/IF do Nintendo DS).
pub const OS_IE_V_BLANK: u32 = 1 << 0;

/// Registra um VBlank entregue pelo adaptador de plataforma.
///
/// O contador é global ao processo, tem largura u32 e faz wrap como o contador
/// documentado do NitroSDK.
pub fn record_host_vblank() -> u32 {
    HOST_VBLANK_COUNT
        .fetch_add(1, Ordering::AcqRel)
        .wrapping_add(1)
}

/// Retorna o contador global de VBlank do host.
#[must_use]
pub fn host_vblank_count() -> u32 {
    HOST_VBLANK_COUNT.load(Ordering::Acquire)
}

fn host_irq_queue() -> &'static IrqWaitQueue {
    HOST_IRQ_QUEUE.get_or_init(IrqWaitQueue::new)
}

/// Publica flags na fila global utilizada pelas exportações C.
///
/// O adaptador de plataforma deve chamar esta função quando entregar um evento
/// ao runtime que também precise acordar código C upstream.
pub fn signal_host_irq_check_flag(mask: IrqMask) -> Result<(), IrqWaitError> {
    host_irq_queue().signal(mask)
}

/// Retorna as flags globais pendentes sem consumi-las.
#[must_use]
pub fn pending_host_irq_check_flags() -> IrqMask {
    host_irq_queue().pending()
}

/// Consulta todas as flags globais pendentes sem consumi-las.
#[must_use]
pub fn get_host_irq_check_flags() -> IrqMask {
    host_irq_queue().pending()
}

/// Limpa flags globais e retorna os bits que estavam pendentes.
pub fn clear_host_irq_check_flags(mask: IrqMask) -> Result<IrqMask, IrqWaitError> {
    host_irq_queue().clear(mask)
}

/// Espera qualquer flag selecionada usando a semântica de OS_WaitIrq.
///
/// Quando `clear` é verdadeiro, as flags antigas são limpas antes da espera.
/// A flag que acorda a chamada permanece pendente após o retorno, como no
/// contrato NitroSDK. O bloqueio é feito pela Condvar do host; não há troca
/// explícita pelo scheduler Nitro.
pub fn wait_host_irq(mask: IrqMask, clear: bool) -> Result<IrqMask, IrqWaitError> {
    if clear {
        host_irq_queue().clear(mask)?;
        let mut bits = mask.bits();
        while bits != 0 {
            let bit = bits.trailing_zeros() as usize;
            CLEAR_WAIT_CALLS[bit].fetch_add(1, Ordering::Release);
            bits &= bits - 1;
        }
    }

    host_irq_queue().wait_for_any(mask, false)
}

/// Número de chamadas com limpeza prévia para a primeira fonte da máscara.
///
/// Útil para instrumentação e testes por fonte. Não representa contador de
/// interrupções geradas.
#[must_use]
pub fn host_irq_clear_wait_call_count(mask: IrqMask) -> u64 {
    if mask.is_empty() {
        return 0;
    }

    let first_bit = mask.bits().trailing_zeros() as usize;
    CLEAR_WAIT_CALLS[first_bit].load(Ordering::Acquire)
}

/// Número de chamadas OS_WaitIrq C rejeitadas por máscara vazia.
#[must_use]
pub fn invalid_host_irq_call_count() -> u64 {
    INVALID_CALLS.load(Ordering::Relaxed)
}

/// Retorna o contador global de VBlank do host.
///
/// O valor avança quando o adaptador entrega VBlank por GameRuntime.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_GetVBlankCount() -> u32 {
    host_vblank_count()
}

/// Retorna todas as flags globais de IRQ atualmente pendentes.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_GetIrqCheckFlag() -> u32 {
    get_host_irq_check_flags().bits()
}

/// Limpa as flags de IRQ selecionadas.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_ClearIrqCheckFlag(intr: u32) {
    if intr != 0 && clear_host_irq_check_flags(IrqMask::new(intr)).is_err() {
        INVALID_CALLS.fetch_add(1, Ordering::Relaxed);
    }
}

/// Marca as flags de interrupção solicitadas, conforme OS_SetIrqCheckFlag.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_SetIrqCheckFlag(intr: u32) {
    if intr != 0 && signal_host_irq_check_flag(IrqMask::new(intr)).is_err() {
        INVALID_CALLS.fetch_add(1, Ordering::Relaxed);
    }
}

/// Aguarda o próximo VBlank usando a flag oficial OS_IE_V_BLANK.
///
/// Assim como OS_WaitVBlankIntr do NitroSDK, limpa uma flag VBlank antiga
/// antes de bloquear e retorna quando uma nova flag é publicada.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_WaitVBlankIntr() {
    if wait_host_irq(IrqMask::new(OS_IE_V_BLANK), true).is_err() {
        INVALID_CALLS.fetch_add(1, Ordering::Relaxed);
    }
}

/// Aguarda flags selecionadas, conforme OS_WaitIrq(BOOL, OSIrqMask).
///
/// BOOL é representado por inteiro C de 32 bits e OSIrqMask por u32.
/// Máscaras vazias são rejeitadas com retorno imediato para evitar deadlock
/// indefinido em código host; a chamada inválida fica disponível em diagnóstico.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_WaitIrq(clear: i32, irq_flags: u32) {
    if wait_host_irq(IrqMask::new(irq_flags), clear != 0).is_err() {
        INVALID_CALLS.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        clear_host_irq_check_flags, get_host_irq_check_flags,
        host_irq_clear_wait_call_count, pending_host_irq_check_flags,
        signal_host_irq_check_flag, wait_host_irq, OS_IE_V_BLANK,
    };
    use arkeon_ds_services::IrqMask;
    use std::thread;
    use std::time::{Duration, Instant};

    #[test]
    fn clear_true_discards_old_flags_and_waits_for_a_new_event() {
        let mask = IrqMask::new(1 << 30);
        let _ = clear_host_irq_check_flags(mask);
        signal_host_irq_check_flag(mask).unwrap();

        let previous_wait_calls = host_irq_clear_wait_call_count(mask);
        let waiter = thread::spawn(move || wait_host_irq(mask, true));

        let deadline = Instant::now() + Duration::from_secs(2);
        while host_irq_clear_wait_call_count(mask) == previous_wait_calls {
            assert!(Instant::now() < deadline, "waiter não iniciou a espera");
            thread::yield_now();
        }

        assert!(!pending_host_irq_check_flags().intersects(mask));
        signal_host_irq_check_flag(mask).unwrap();
        assert_eq!(waiter.join().unwrap(), Ok(mask));
        assert!(pending_host_irq_check_flags().intersects(mask));

        clear_host_irq_check_flags(mask).unwrap();
    }

    #[test]
    fn clear_false_returns_for_a_latched_flag_without_consuming_it() {
        let mask = IrqMask::new(1 << 29);
        let _ = clear_host_irq_check_flags(mask);
        signal_host_irq_check_flag(mask).unwrap();

        assert_eq!(wait_host_irq(mask, false), Ok(mask));
        assert!(pending_host_irq_check_flags().intersects(mask));

        clear_host_irq_check_flags(mask).unwrap();
    }

    #[test]
    fn wait_vblank_intr_consumes_stale_flag_before_waiting_for_next() {
        let mask = IrqMask::new(OS_IE_V_BLANK);
        let _ = clear_host_irq_check_flags(mask);
        signal_host_irq_check_flag(mask).unwrap();
        let previous_waits = host_irq_clear_wait_call_count(mask);

        let waiter = thread::spawn(move || wait_host_irq(mask, true));

        let deadline = Instant::now() + Duration::from_secs(2);
        while host_irq_clear_wait_call_count(mask) == previous_waits {
            assert!(Instant::now() < deadline, "wait VBlank não iniciou");
            thread::yield_now();
        }

        assert!(!pending_host_irq_check_flags().intersects(mask));
        signal_host_irq_check_flag(mask).unwrap();
        assert_eq!(waiter.join().unwrap(), Ok(mask));
        assert!(pending_host_irq_check_flags().intersects(mask));

        clear_host_irq_check_flags(mask).unwrap();
    }

    #[test]
    fn get_and_clear_expose_only_the_requested_pending_bits() {
        let first = IrqMask::new(1 << 25);
        let second = IrqMask::new(1 << 24);
        let _ = clear_host_irq_check_flags(first | second);

        signal_host_irq_check_flag(first | second).unwrap();
        assert_eq!(get_host_irq_check_flags().intersection(first | second), first | second);
        assert_eq!(clear_host_irq_check_flags(first), Ok(first));
        assert_eq!(get_host_irq_check_flags().intersection(first | second), second);

        clear_host_irq_check_flags(second).unwrap();
    }

    #[test]
    fn game_runtime_publishes_events_to_the_c_compatibility_queue() {
        let mask = IrqMask::new(1 << 27);
        let _ = clear_host_irq_check_flags(mask);
        let runtime = crate::GameRuntime::new();

        runtime.signal_irq_check_flag(mask).unwrap();

        assert!(pending_host_irq_check_flags().intersects(mask));
        runtime.clear_irq_check_flags(mask).unwrap();
    }
}
