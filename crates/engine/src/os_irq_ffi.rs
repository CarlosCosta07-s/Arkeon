//! Exportações C host para os serviços de flags/espera de IRQ do NitroSDK.
//!
//! Esta ponte implementa flags de verificação, espera, registro/consulta de
//! ponteiros de handler e despacho lógico de eventos no processo hospedeiro.
//! Ela não implementa o dispatcher físico nem habilita IRQs de hardware.
//! Threads vinculadas à sessão dormem e retomam pelo scheduler Nitro host; chamadas
//! fora de uma thread vinculada usam a Condvar de compatibilidade.

use std::cell::Cell;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use arkeon_ds_services::{IrqMask, IrqWaitError, IrqWaitQueue, OsThreadHostRuntime};

static HOST_IRQ_QUEUE: OnceLock<IrqWaitQueue> = OnceLock::new();
static CLEAR_WAIT_CALLS: [AtomicU64; 32] = [const { AtomicU64::new(0) }; 32];
static HOST_VBLANK_COUNT: AtomicU32 = AtomicU32::new(0);
/// Host IF register: requests are latched here and taken after the halt hook returns.
static HOST_PENDING_IRQ_REQUESTS: AtomicU32 = AtomicU32::new(0);
static HOST_ENABLED_IRQ_MASK: AtomicU32 = AtomicU32::new(0);
static HOST_IRQ_MASTER_ENABLED: AtomicU32 = AtomicU32::new(0);
static INVALID_CALLS: AtomicU64 = AtomicU64::new(0);
static ARM7_PEER_SERVICE_ERRORS: AtomicU64 = AtomicU64::new(0);

/// CPSR I-bit do ARM: um representa IRQ desabilitada.
pub const OS_INTRMODE_IRQ_DISABLE: u32 = 1 << 7;

thread_local! {
    /// Estado CPSR IRQ salvo por thread guest, independente do IME global.
    static HOST_CPSR_IRQ_MASKED: Cell<u32> = const { Cell::new(0) };
    /// Impede reentrada quando um handler altera IE/IME ou restaura CPSR.
    static HOST_IRQ_DISPATCHING: Cell<bool> = const { Cell::new(false) };
    /// Adia o handoff até que todos os callbacks da IRQ tenham retornado.
    static HOST_IRQ_WAKE_PENDING: Cell<bool> = const { Cell::new(false) };
}

/// C-compatible IRQ handler signature used by the NitroSDK.
pub type OsIrqFunction = extern "C" fn();

static HOST_IRQ_FUNCTIONS: OnceLock<Mutex<[Option<OsIrqFunction>; 32]>> = OnceLock::new();

#[cfg(test)]
pub(crate) static IRQ_CONTROL_TEST_LOCK: Mutex<()> = Mutex::new(());

extern "C" fn host_empty_irq_handler() {}

fn host_irq_functions() -> &'static Mutex<[Option<OsIrqFunction>; 32]> {
    HOST_IRQ_FUNCTIONS.get_or_init(|| Mutex::new([Some(host_empty_irq_handler); 32]))
}

fn lock_host_irq_functions() -> std::sync::MutexGuard<'static, [Option<OsIrqFunction>; 32]> {
    host_irq_functions()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Máscara NitroSDK do evento VBlank (bit 0 da IE/IF do Nintendo DS).
pub const OS_IE_V_BLANK: u32 = 1 << 0;

/// Máscara NitroSDK do evento HBlank (bit 1 da IE/IF do Nintendo DS).
pub const OS_IE_H_BLANK: u32 = 1 << 1;

/// Máscara NitroSDK do evento VCount compare (bit 2 da IE/IF do Nintendo DS).
pub const OS_IE_V_COUNT: u32 = 1 << 2;

/// Máscara NitroSDK do evento Timer 3 (IE bit 6 no Nintendo DS).
pub const OS_IE_TIMER3: u32 = 1 << 6;

/// Máscara NitroSDK do evento FIFO PXI send-empty (IRQ 17).
pub const OS_IE_FIFO_SEND: u32 = 1 << 17;
/// Máscara NitroSDK do evento FIFO PXI receive-not-empty (IRQ 18).
pub const OS_IE_FIFO_RECV: u32 = 1 << 18;

fn dispatch_enabled_irq_bits(active_bits: u32) -> IrqMask {
    if active_bits == 0 {
        return IrqMask::new(0);
    }

    let callbacks = {
        let mut handlers = lock_host_irq_functions();
        let mut callbacks = [None; 32];
        let mut bits = active_bits;

        while bits != 0 {
            let bit = bits.trailing_zeros() as usize;
            callbacks[bit] = handlers[bit];

            // NitroSDK releases Timer0-Timer3 handler registrations after the
            // first interrupt; the handler must register itself again.
            if (3..=6).contains(&bit) {
                handlers[bit] = Some(host_empty_irq_handler);
            }

            bits &= bits - 1;
        }

        callbacks
    };

    if active_bits & OS_IE_V_BLANK != 0 {
        HOST_VBLANK_COUNT.fetch_add(1, Ordering::AcqRel);
    }

    for callback in callbacks.into_iter().flatten() {
        callback();
    }

    IrqMask::new(active_bits)
}

/// Dispatches enabled host IRQ sources through the registered handler table.
///
/// This is an immediate compatibility path for explicit host/test injection.
/// Native boot uses raise_host_irq_request and dispatch_pending_host_irqs so
/// handlers run only after the idle halt hook has returned.
pub fn dispatch_host_irq(mask: IrqMask) -> IrqMask {
    if HOST_IRQ_MASTER_ENABLED.load(Ordering::Acquire) == 0 {
        return IrqMask::new(0);
    }

    let active_bits = mask.bits() & HOST_ENABLED_IRQ_MASK.load(Ordering::Acquire);
    let Some(_guard) = HostIrqDispatchGuard::enter() else {
        return IrqMask::new(0);
    };
    dispatch_enabled_irq_bits(active_bits)
}

/// Returns the IF-style interrupt requests not yet taken by the OS dispatcher.
#[must_use]
pub fn pending_host_irq_requests() -> IrqMask {
    IrqMask::new(HOST_PENDING_IRQ_REQUESTS.load(Ordering::Acquire))
}

/// Clears selected IF-style requests and returns the bits that were pending.
pub fn clear_host_irq_requests(mask: IrqMask) -> IrqMask {
    IrqMask::new(HOST_PENDING_IRQ_REQUESTS.fetch_and(!mask.bits(), Ordering::AcqRel))
        .intersection(mask)
}

/// Latches an IF-style host interrupt request without running its handler.
///
/// This is the hardware half of an event: the independent display/timer
/// producer raises the request, and the OS dispatcher takes it at a guest
/// safe point or after the Idle halt hook returns.
pub fn raise_host_irq_request(mask: IrqMask) {
    if !mask.is_empty() {
        HOST_PENDING_IRQ_REQUESTS.fetch_or(mask.bits(), Ordering::AcqRel);
    }
}

struct HostIrqDispatchGuard;

impl HostIrqDispatchGuard {
    fn enter() -> Option<Self> {
        HOST_IRQ_DISPATCHING.with(|dispatching| {
            if dispatching.replace(true) {
                None
            } else {
                Some(Self)
            }
        })
    }
}

impl Drop for HostIrqDispatchGuard {
    fn drop(&mut self) {
        HOST_IRQ_DISPATCHING.with(|dispatching| dispatching.set(false));
        let wake_pending = HOST_IRQ_WAKE_PENDING.with(|pending| pending.replace(false));
        if wake_pending && OsThreadHostRuntime::wake_bound_current_wait_queue().is_err() {
            INVALID_CALLS.fetch_add(1, Ordering::Relaxed);
        }
    }
}

fn take_pending_host_irqs(excluded_bits: u32) -> IrqMask {
    loop {
        if HOST_IRQ_MASTER_ENABLED.load(Ordering::Acquire) == 0 {
            return IrqMask::new(0);
        }

        let pending = HOST_PENDING_IRQ_REQUESTS.load(Ordering::Acquire);
        let eligible = pending & HOST_ENABLED_IRQ_MASK.load(Ordering::Acquire) & !excluded_bits;
        if eligible == 0 {
            return IrqMask::new(0);
        }

        let remaining = pending & !eligible;
        if HOST_PENDING_IRQ_REQUESTS
            .compare_exchange(pending, remaining, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            continue;
        }

        return IrqMask::new(eligible);
    }
}

/// Takes all currently eligible pending requests and runs their handlers.
///
/// Requests blocked by IE or IME remain pending, matching the latched IF bit.
/// New requests raised while handlers run remain set for the next dispatch.
pub fn dispatch_pending_host_irqs() -> IrqMask {
    let Some(_guard) = HostIrqDispatchGuard::enter() else {
        return IrqMask::new(0);
    };
    let eligible = take_pending_host_irqs(0);
    dispatch_enabled_irq_bits(eligible.bits())
}

/// Delivers pending requests at a guest instruction safe point.
///
/// Unlike the idle-return dispatcher, this path runs only after the guest has
/// restored CPSR IRQs and only for sources whose IE/IME bits are enabled. PXI
/// IRQ18 is left pending when it still has the default empty handler so the
/// GameRuntime adapter can service its Rust FIFO fallback.
fn dispatch_pending_guest_safe_point() {
    let irq_unmasked = HOST_CPSR_IRQ_MASKED.with(Cell::get) == 0;
    if !irq_unmasked || HOST_IRQ_MASTER_ENABLED.load(Ordering::Acquire) == 0 {
        return;
    }

    let fifo_handler_missing = host_irq_has_default_handler(OS_IE_FIFO_RECV);
    let excluded = if fifo_handler_missing {
        OS_IE_FIFO_RECV
    } else {
        0
    };
    let Some(_guard) = HostIrqDispatchGuard::enter() else {
        return;
    };
    let requested = take_pending_host_irqs(excluded);
    if requested.is_empty() {
        return;
    }
    let delivered = dispatch_enabled_irq_bits(requested.bits());

    if delivered.intersects(IrqMask::new(OS_IE_TIMER3)) {
        crate::timer3_ffi::mark_host_timer3_irq_delivered();
    }
    if signal_host_irq_check_flag(delivered).is_err() {
        INVALID_CALLS.fetch_add(1, Ordering::Relaxed);
    }
}

/// Delivers one VBlank through the logical host IE/IME configuration.
///
/// The count advances before the registered VBlank callback runs, allowing
/// that callback and any waiter it wakes to observe the new count.
pub fn dispatch_host_vblank() -> bool {
    let vblank = IrqMask::new(OS_IE_V_BLANK);
    if HOST_IRQ_MASTER_ENABLED.load(Ordering::Acquire) == 0
        || HOST_ENABLED_IRQ_MASK.load(Ordering::Acquire) & OS_IE_V_BLANK == 0
    {
        return false;
    }

    let Some(_guard) = HostIrqDispatchGuard::enter() else {
        return false;
    };
    !dispatch_enabled_irq_bits(vblank.bits()).is_empty()
}

/// Retorna o contador global de VBlank do host.
#[must_use]
pub fn host_vblank_count() -> u32 {
    HOST_VBLANK_COUNT.load(Ordering::Acquire)
}

fn host_irq_queue() -> &'static IrqWaitQueue {
    HOST_IRQ_QUEUE.get_or_init(IrqWaitQueue::new)
}

/// Publica flags na fila de compatibilidade C e acorda a fila Nitro vinculada.
///
/// O dispatcher chama esta função depois de executar os handlers C. Quando a
/// entrega parte do idle pump, o wakeup é deferred: a thread idle termina o
/// dispatcher e cede o run-token ao waiter ao retornar.
pub fn signal_host_irq_check_flag(mask: IrqMask) -> Result<(), IrqWaitError> {
    let queue = host_irq_queue();
    let pending_before = queue.pending();
    queue.signal(mask)?;
    let newly_pending = mask.bits() & !pending_before.bits();
    if newly_pending == 0 {
        return Ok(());
    }

    // Handler callbacks may themselves publish check flags. Do not transfer
    // the Nitro run-token in the middle of the IRQ dispatcher; the guard
    // performs a single scheduler handoff after all callbacks have returned.
    if HOST_IRQ_DISPATCHING.with(Cell::get) {
        HOST_IRQ_WAKE_PENDING.with(|pending| pending.set(true));
        return Ok(());
    }

    OsThreadHostRuntime::wake_bound_current_wait_queue()
        .map_err(|_| IrqWaitError::SchedulerHandoff)?;
    Ok(())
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
fn record_clear_wait(mask: IrqMask) {
    let mut bits = mask.bits();
    while bits != 0 {
        let bit = bits.trailing_zeros() as usize;
        CLEAR_WAIT_CALLS[bit].fetch_add(1, Ordering::Release);
        bits &= bits - 1;
    }
}

/// Waits for a matching flag, optionally clearing only the previous flag first.
///
/// OS_WaitIrq leaves a newly-set check flag pending after returning, while
/// OS_WaitVBlankIntr consumes the flag it returns on. The separate helper
/// below models that single-consumer VBlank behavior.
fn wait_host_irq_on_bound_thread(
    mask: IrqMask,
    consume: bool,
) -> Result<Option<IrqMask>, IrqWaitError> {
    loop {
        let mut observed = None;
        let mut wait_error = None;
        let slept = OsThreadHostRuntime::sleep_bound_current_thread_if(|| {
            match host_irq_queue().try_wait_for_any(mask, consume) {
                Ok(Some(flags)) => {
                    observed = Some(flags);
                    false
                }
                Ok(None) => true,
                Err(error) => {
                    wait_error = Some(error);
                    false
                }
            }
        })
        .map_err(|_| IrqWaitError::SchedulerHandoff)?;

        match slept {
            None => return Ok(None),
            Some(true) => {
                let _ = crate::os_thread_ffi::publish_bound_os_thread_host_current();
                continue;
            }
            Some(false) => {
                let _ = crate::os_thread_ffi::publish_bound_os_thread_host_current();
                if let Some(error) = wait_error {
                    return Err(error);
                }
                return observed.map(Some).ok_or(IrqWaitError::SchedulerHandoff);
            }
        }
    }
}

/// Espera qualquer flag selecionada usando a semântica de OS_WaitIrq.
///
/// Em uma thread vinculada ao scheduler, o waiter dorme na fila Nitro associada
/// e libera o token. Fora de uma sessão vinculada, usa o fallback Condvar.
pub fn wait_host_irq(mask: IrqMask, clear: bool) -> Result<IrqMask, IrqWaitError> {
    if clear {
        host_irq_queue().clear(mask)?;
        record_clear_wait(mask);
    }
    if let Some(observed) = wait_host_irq_on_bound_thread(mask, false)? {
        return Ok(observed);
    }
    host_irq_queue().wait_for_any(mask, false)
}

/// Aguarda uma flag nova e consome o evento que liberou o waiter.
/// Apenas um waiter consome cada flag VBlank.
pub fn wait_host_irq_consuming(mask: IrqMask) -> Result<IrqMask, IrqWaitError> {
    host_irq_queue().clear(mask)?;
    record_clear_wait(mask);
    if let Some(observed) = wait_host_irq_on_bound_thread(mask, true)? {
        return Ok(observed);
    }
    host_irq_queue().wait_for_any(mask, true)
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

/// Obtém a máscara IE habilitada no estado hospedeiro.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_GetIrqMask() -> u32 {
    HOST_ENABLED_IRQ_MASK.load(Ordering::Acquire)
}

/// Substitui a máscara IE inteira e retorna o valor anterior.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_SetIrqMask(intr: u32) -> u32 {
    let previous = HOST_ENABLED_IRQ_MASK.swap(intr, Ordering::AcqRel);
    dispatch_pending_guest_safe_point();
    previous
}

/// Limpa os pedidos IF selecionados e retorna a máscara IF anterior.
///
/// A máscara retornada representa todo o IF anterior, como no NitroSDK; a
/// operação de limpeza aplica write-one-to-clear somente aos bits solicitados.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_ResetRequestIrqMask(intr: u32) -> u32 {
    let previous_ime = OS_DisableIrq();
    let previous_requests = pending_host_irq_requests();
    clear_host_irq_requests(IrqMask::new(intr));
    let _ = OS_RestoreIrq(previous_ime);
    previous_requests.bits()
}

/// Habilita os bits IE solicitados e retorna a máscara anterior.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_EnableIrqMask(intr: u32) -> u32 {
    let previous = HOST_ENABLED_IRQ_MASK.fetch_or(intr, Ordering::AcqRel);
    dispatch_pending_guest_safe_point();
    previous
}

/// Desabilita os bits IE solicitados e retorna a máscara anterior.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_DisableIrqMask(intr: u32) -> u32 {
    HOST_ENABLED_IRQ_MASK.fetch_and(!intr, Ordering::AcqRel)
}

/// Habilita o master enable IME e retorna seu estado anterior como BOOL.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_EnableIrq() -> i32 {
    let previous = HOST_IRQ_MASTER_ENABLED.swap(1, Ordering::AcqRel) as i32;
    dispatch_pending_guest_safe_point();
    previous
}

/// Desabilita o master enable IME e retorna seu estado anterior como BOOL.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_DisableIrq() -> i32 {
    HOST_IRQ_MASTER_ENABLED.swap(0, Ordering::AcqRel) as i32
}

/// Restaura o estado IME solicitado e retorna o estado que estava ativo.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_RestoreIrq(enable: i32) -> i32 {
    let previous = HOST_IRQ_MASTER_ENABLED.swap(u32::from(enable != 0), Ordering::AcqRel) as i32;
    dispatch_pending_guest_safe_point();
    previous
}

/// Desabilita IRQs no estado CPSR da thread guest e retorna o I-bit anterior.
///
/// Diferente de OS_DisableIrq, esta função não altera o master enable IME.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_DisableInterrupts() -> u32 {
    HOST_CPSR_IRQ_MASKED.with(|state| state.replace(OS_INTRMODE_IRQ_DISABLE))
}

/// Habilita IRQs no estado CPSR da thread guest e retorna o I-bit anterior.
///
/// Diferente de OS_EnableIrq, esta função não altera o master enable IME.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_EnableInterrupts() -> u32 {
    let previous = HOST_CPSR_IRQ_MASKED.with(|state| state.replace(0));
    dispatch_pending_guest_safe_point();
    previous
}

/// Restaura o I-bit CPSR salvo e entrega um passo cooperativo ao peer ARM7.
///
/// O valor recebido é OSIntrMode (u32), mas somente o bit IRQ-disable 0x80
/// controla IRQ. O retorno contém somente o estado anterior desse bit, como
/// no contrato NitroSDK. O turno ARM7 só ocorre quando a chamada vem de uma
/// thread vinculada que possui o run-token; falhas são registradas para
/// diagnóstico porque a ABI original não oferece canal de erro.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_RestoreInterrupts(state: u32) -> u32 {
    let previous =
        HOST_CPSR_IRQ_MASKED.with(|current| current.replace(state & OS_INTRMODE_IRQ_DISABLE));
    match OsThreadHostRuntime::service_bound_arm7_peer_step() {
        Ok(Some(true)) => crate::pxi_ffi::service_bound_arm7_fifo_step(),
        Ok(None | Some(false)) => {}
        Err(_) => {
            ARM7_PEER_SERVICE_ERRORS.fetch_add(1, Ordering::Relaxed);
        }
    }
    dispatch_pending_guest_safe_point();
    previous
}

/// Número de falhas ao tentar entregar o turno ARM7 por OS_RestoreInterrupts.
#[must_use]
pub fn arm7_peer_service_error_count() -> u64 {
    ARM7_PEER_SERVICE_ERRORS.load(Ordering::Acquire)
}

/// Initializes the host IRQ wait infrastructure without replacing handlers.
///
/// The ARM9 NitroSDK implementation initializes its IRQ-thread wait queue; it
/// does not clear OS_IRQTable, IF requests, IE/IME state, or the VBlank count.
/// The host scheduler owns the per-thread wait queue, while this module keeps a
/// separate event latch. Initializing that latch here must preserve handlers
/// registered earlier by PXI_Init (notably IRQ18).
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_InitIrqTable() {
    let _ = host_irq_queue();
}

#[cfg(test)]
fn reset_host_irq_state_for_tests() {
    lock_host_irq_functions().fill(Some(host_empty_irq_handler));
    HOST_PENDING_IRQ_REQUESTS.store(0, Ordering::Release);
    HOST_ENABLED_IRQ_MASK.store(0, Ordering::Release);
    HOST_IRQ_MASTER_ENABLED.store(0, Ordering::Release);
    HOST_VBLANK_COUNT.store(0, Ordering::Release);
}

/// Devolve o controlador de interrupções host ao estado de power-on.
///
/// Limpa OS_IRQTable (handlers vazios), IF, IE, IME, check flags, contador de
/// VBlank e contadores de diagnóstico. Só pode ser chamado pelo reset de
/// máquina, sem threads de jogo esperando em OS_WaitIrq.
pub(crate) fn reset_host_irq_state_for_machine_reset() {
    lock_host_irq_functions().fill(Some(host_empty_irq_handler));
    HOST_PENDING_IRQ_REQUESTS.store(0, Ordering::Release);
    HOST_ENABLED_IRQ_MASK.store(0, Ordering::Release);
    HOST_IRQ_MASTER_ENABLED.store(0, Ordering::Release);
    HOST_VBLANK_COUNT.store(0, Ordering::Release);
    let _ = host_irq_queue().clear(IrqMask::new(u32::MAX));
    for calls in &CLEAR_WAIT_CALLS {
        calls.store(0, Ordering::Release);
    }
    INVALID_CALLS.store(0, Ordering::Release);
    ARM7_PEER_SERVICE_ERRORS.store(0, Ordering::Release);
    HOST_CPSR_IRQ_MASKED.with(|state| state.set(0));
    HOST_IRQ_DISPATCHING.with(|state| state.set(false));
    HOST_IRQ_WAKE_PENDING.with(|state| state.set(false));
}

/// Registers a C handler for every interrupt source selected in the mask.
///
/// An empty mask is ignored. Passing None clears the selected host entries.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_SetIrqFunction(intr_bit: u32, function: Option<OsIrqFunction>) {
    if intr_bit == 0 {
        return;
    }

    let mut handlers = lock_host_irq_functions();
    let mut bits = intr_bit;
    while bits != 0 {
        let bit = bits.trailing_zeros() as usize;
        handlers[bit] = function;
        bits &= bits - 1;
    }
}

/// Returns true only while the selected IRQ still uses the default empty handler.
///
/// The host PXI service uses this to avoid draining the FIFO a second time once
/// the original Nitro C handler has been registered for IRQ 18.
pub(crate) fn host_irq_has_default_handler(intr: u32) -> bool {
    if intr.count_ones() != 1 {
        return false;
    }

    let bit = intr.trailing_zeros() as usize;
    let default_handler: OsIrqFunction = host_empty_irq_handler;
    lock_host_irq_functions()[bit]
        .is_some_and(|handler| std::ptr::fn_addr_eq(handler, default_handler))
}

/// Returns the handler for one interrupt source, or None for an invalid mask.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_GetIrqFunction(intr: u32) -> Option<OsIrqFunction> {
    if intr.count_ones() != 1 {
        return None;
    }

    let bit = intr.trailing_zeros() as usize;
    lock_host_irq_functions()[bit]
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
/// antes de bloquear e consome a nova flag que libera o waiter.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_WaitVBlankIntr() {
    if wait_host_irq_consuming(IrqMask::new(OS_IE_V_BLANK)).is_err() {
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
        IRQ_CONTROL_TEST_LOCK, OS_DisableInterrupts, OS_EnableInterrupts, OS_INTRMODE_IRQ_DISABLE,
        OS_RestoreInterrupts, arm7_peer_service_error_count, clear_host_irq_check_flags,
        get_host_irq_check_flags, host_irq_clear_wait_call_count, pending_host_irq_check_flags,
        signal_host_irq_check_flag, wait_host_irq,
    };
    use arkeon_ds_services::IrqMask;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    #[test]
    fn restore_interrupts_restores_only_the_cpsr_irq_bit_and_services_arm7() {
        use arkeon_ds_services::{OsThreadHostRuntime, PxiArm7StartupPeer, PxiIpcSyncLink};

        let _irq_guard = IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let runtime = OsThreadHostRuntime::new().unwrap();
        let (launcher, _) = runtime.system_threads().unwrap();
        let queue = runtime.create_wait_queue(launcher).unwrap();
        let link = PxiIpcSyncLink::new();
        runtime
            .install_arm7_peer(PxiArm7StartupPeer::new(link.clone()))
            .expect("instalar peer ARM7");
        let _binding = runtime.bind_current_thread(launcher, queue).unwrap();

        assert_eq!(OS_DisableInterrupts(), 0);
        link.write_arm9_subpintf(0x0800);
        assert_eq!(OS_RestoreInterrupts(0), OS_INTRMODE_IRQ_DISABLE);
        assert_eq!(link.arm7_sync_nibble(), 7);
        assert_eq!(OS_EnableInterrupts(), 0);
        assert_eq!(arm7_peer_service_error_count(), 0);
    }

    #[test]
    fn restore_interrupts_does_not_run_a_peer_without_a_bound_guest_thread() {
        let _irq_guard = IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let before = arm7_peer_service_error_count();
        assert_eq!(OS_RestoreInterrupts(OS_INTRMODE_IRQ_DISABLE), 0);
        assert_eq!(arm7_peer_service_error_count(), before);
    }

    #[test]
    fn scheduler_bound_irq_wait_releases_and_regains_the_run_token() {
        use arkeon_ds_services::{OsThreadHostRuntime, OsThreadPriority};
        use std::sync::{Arc, Mutex};

        let mask = IrqMask::new(1 << 23);
        let _ = clear_host_irq_check_flags(mask);
        let runtime = OsThreadHostRuntime::new().unwrap();
        let (launcher, _) = runtime.system_threads().unwrap();
        let queue = runtime.create_wait_queue(launcher).unwrap();
        let worker = runtime
            .create_thread(launcher, OsThreadPriority::new(5).unwrap())
            .unwrap();
        let worker_runtime = runtime.clone();
        let result = Arc::new(Mutex::new(None));
        let worker_result = Arc::clone(&result);

        let handle = thread::spawn(move || {
            worker_runtime.wait_for_turn(worker).unwrap();
            let _binding = worker_runtime.bind_current_thread(worker, queue).unwrap();
            let waited = wait_host_irq(mask, false);
            *worker_result.lock().unwrap() = Some(waited);
            worker_runtime.terminate_current(worker).unwrap();
        });

        let _launcher_binding = runtime.bind_current_thread(launcher, queue).unwrap();
        assert_eq!(runtime.wake_thread(launcher, worker), Ok(true));
        assert_eq!(runtime.wait_queue_waiter_count(queue), Ok(1));
        signal_host_irq_check_flag(mask).unwrap();
        handle.join().unwrap();

        assert_eq!(*result.lock().unwrap(), Some(Ok(mask)));
        assert_eq!(
            runtime.thread(worker).unwrap().state,
            arkeon_ds_services::os_thread::OsThreadState::Terminated
        );
        assert_eq!(runtime.current_thread(), Some(launcher));
        clear_host_irq_check_flags(mask).unwrap();
    }

    static PENDING_IRQ_TEST_CALLS: AtomicU32 = AtomicU32::new(0);

    extern "C" fn pending_irq_test_handler() {
        PENDING_IRQ_TEST_CALLS.fetch_add(1, Ordering::AcqRel);
    }

    #[test]
    fn raised_hblank_irq_is_not_taken_until_the_pending_dispatcher_runs() {
        let _guard = IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let mask = IrqMask::new(super::OS_IE_H_BLANK);
        let previous_ime = super::OS_EnableIrq();
        let previous_ie = super::OS_EnableIrqMask(mask.bits());
        super::OS_SetIrqFunction(mask.bits(), Some(pending_irq_test_handler));
        PENDING_IRQ_TEST_CALLS.store(0, Ordering::Release);
        let before = super::HOST_PENDING_IRQ_REQUESTS.load(Ordering::Acquire);

        super::raise_host_irq_request(mask);
        assert_eq!(PENDING_IRQ_TEST_CALLS.load(Ordering::Acquire), 0);
        assert_ne!(
            super::HOST_PENDING_IRQ_REQUESTS.load(Ordering::Acquire) & mask.bits(),
            0
        );

        assert_eq!(super::dispatch_pending_host_irqs(), mask);
        assert_eq!(PENDING_IRQ_TEST_CALLS.load(Ordering::Acquire), 1);
        assert_eq!(
            super::HOST_PENDING_IRQ_REQUESTS.load(Ordering::Acquire) & mask.bits(),
            0
        );

        super::OS_SetIrqFunction(mask.bits(), None);
        super::OS_SetIrqMask(previous_ie);
        super::OS_RestoreIrq(previous_ime);
        let _ = before;
    }

    #[test]
    fn irq_check_flag_wakeup_is_deferred_until_the_dispatch_guard_is_released() {
        use super::{HostIrqDispatchGuard, signal_host_irq_check_flag};
        use arkeon_ds_services::{OsThreadHostRuntime, OsThreadPriority};
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        let _irq_guard = IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mask = IrqMask::new(1 << 22);
        clear_host_irq_check_flags(mask).unwrap();

        let runtime = OsThreadHostRuntime::new().unwrap();
        let (launcher, _) = runtime.system_threads().unwrap();
        let queue = runtime.create_wait_queue(launcher).unwrap();
        let completed = Arc::new(AtomicBool::new(false));
        let worker_completed = Arc::clone(&completed);
        let mut task = runtime
            .spawn_user_task(
                launcher,
                queue,
                OsThreadPriority::new(5).unwrap(),
                move || {
                    assert_eq!(wait_host_irq(mask, false), Ok(mask));
                    worker_completed.store(true, Ordering::Release);
                },
            )
            .unwrap();

        let _binding = runtime.bind_current_thread(launcher, queue).unwrap();
        assert_eq!(task.wake(launcher), Ok(true));

        let dispatch_guard = HostIrqDispatchGuard::enter().expect("guard de dispatch livre");
        signal_host_irq_check_flag(mask).unwrap();
        assert!(
            !completed.load(Ordering::Acquire),
            "waiter não pode preemptar a thread launcher dentro do dispatcher"
        );

        drop(dispatch_guard);
        assert!(completed.load(Ordering::Acquire));
        task.join().unwrap();
        clear_host_irq_check_flags(mask).unwrap();
    }

    #[test]
    fn pending_irq_is_taken_when_guest_restores_cpsr_and_remains_pending_while_masked() {
        let _guard = IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let mask = IrqMask::new(super::OS_IE_H_BLANK);
        let previous_ie = super::OS_SetIrqMask(mask.bits());
        let previous_ime = super::OS_EnableIrq();
        let previous_cpsr = super::OS_DisableInterrupts();
        super::clear_host_irq_requests(mask);
        super::clear_host_irq_check_flags(mask).unwrap();
        PENDING_IRQ_TEST_CALLS.store(0, Ordering::Release);
        super::OS_SetIrqFunction(mask.bits(), Some(pending_irq_test_handler));

        super::raise_host_irq_request(mask);
        super::OS_RestoreInterrupts(super::OS_INTRMODE_IRQ_DISABLE);
        assert_eq!(PENDING_IRQ_TEST_CALLS.load(Ordering::Acquire), 0);
        assert_eq!(super::pending_host_irq_requests().intersection(mask), mask);

        // Restoring the unmasked CPSR is the point where the guest can take it.
        super::OS_RestoreInterrupts(0);
        assert_eq!(PENDING_IRQ_TEST_CALLS.load(Ordering::Acquire), 1);
        assert_eq!(
            super::pending_host_irq_requests().intersection(mask),
            IrqMask::new(0)
        );
        assert_eq!(
            super::pending_host_irq_check_flags().intersection(mask),
            mask
        );

        super::OS_SetIrqFunction(mask.bits(), None);
        super::clear_host_irq_check_flags(mask).unwrap();
        super::OS_RestoreInterrupts(previous_cpsr);
        super::OS_SetIrqMask(previous_ie);
        super::OS_RestoreIrq(previous_ime);
    }

    #[test]
    fn pending_irq_waits_for_ie_and_is_taken_when_source_is_enabled() {
        let _guard = IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let mask = IrqMask::new(super::OS_IE_H_BLANK);
        let previous_ie = super::OS_SetIrqMask(0);
        let previous_ime = super::OS_EnableIrq();
        let previous_cpsr = super::OS_EnableInterrupts();
        super::clear_host_irq_requests(mask);
        super::clear_host_irq_check_flags(mask).unwrap();
        PENDING_IRQ_TEST_CALLS.store(0, Ordering::Release);
        super::OS_SetIrqFunction(mask.bits(), Some(pending_irq_test_handler));

        super::raise_host_irq_request(mask);
        super::dispatch_pending_guest_safe_point();
        assert_eq!(PENDING_IRQ_TEST_CALLS.load(Ordering::Acquire), 0);
        assert_eq!(super::pending_host_irq_requests().intersection(mask), mask);

        super::OS_EnableIrqMask(mask.bits());
        assert_eq!(PENDING_IRQ_TEST_CALLS.load(Ordering::Acquire), 1);
        assert_eq!(
            super::pending_host_irq_requests().intersection(mask),
            IrqMask::new(0)
        );

        super::OS_SetIrqFunction(mask.bits(), None);
        super::clear_host_irq_check_flags(mask).unwrap();
        super::OS_RestoreInterrupts(previous_cpsr);
        super::OS_SetIrqMask(previous_ie);
        super::OS_RestoreIrq(previous_ime);
    }

    #[test]
    fn pending_pxi_irq_with_default_handler_is_left_for_runtime_fallback() {
        let _guard = IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let mask = IrqMask::new(super::OS_IE_FIFO_RECV);
        let previous_ie = super::OS_SetIrqMask(mask.bits());
        let previous_ime = super::OS_EnableIrq();
        let previous_cpsr = super::OS_EnableInterrupts();
        super::clear_host_irq_requests(mask);
        super::clear_host_irq_check_flags(mask).unwrap();

        super::raise_host_irq_request(mask);
        super::dispatch_pending_guest_safe_point();
        assert_eq!(super::pending_host_irq_requests().intersection(mask), mask);
        assert!(!super::pending_host_irq_check_flags().intersects(mask));

        super::clear_host_irq_requests(mask);
        super::OS_SetIrqMask(previous_ie);
        super::OS_RestoreIrq(previous_ime);
        super::OS_RestoreInterrupts(previous_cpsr);
    }

    static PXI_RUNTIME_CALLBACK_CALLS: AtomicU32 = AtomicU32::new(0);
    static PXI_RUNTIME_CALLBACK_TAG: AtomicU32 = AtomicU32::new(0);
    static PXI_RUNTIME_CALLBACK_DATA: AtomicU32 = AtomicU32::new(0);
    static PXI_RUNTIME_CALLBACK_ERROR: AtomicU32 = AtomicU32::new(0);

    fn record_runtime_pxi_callback(tag: u8, data: u32, error: bool) {
        PXI_RUNTIME_CALLBACK_CALLS.fetch_add(1, Ordering::AcqRel);
        PXI_RUNTIME_CALLBACK_TAG.store(u32::from(tag), Ordering::Release);
        PXI_RUNTIME_CALLBACK_DATA.store(data, Ordering::Release);
        PXI_RUNTIME_CALLBACK_ERROR.store(u32::from(error), Ordering::Release);
    }

    #[test]
    fn game_runtime_dispatches_pxi_receive_at_irq18_safe_point() {
        use super::{
            OS_EnableIrq, OS_GetIrqFunction, OS_IE_FIFO_RECV, OS_RestoreIrq, OS_SetIrqFunction,
            OS_SetIrqMask, clear_host_irq_requests, pending_host_irq_requests,
        };
        use crate::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};
        use arkeon_ds_services::{IrqMask, PxiMessage};

        let _guard = IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let mask = IrqMask::new(OS_IE_FIFO_RECV);
        let previous_handler = OS_GetIrqFunction(OS_IE_FIFO_RECV);
        let previous_ie = OS_SetIrqMask(OS_IE_FIFO_RECV);
        let previous_ime = OS_EnableIrq();
        OS_SetIrqFunction(OS_IE_FIFO_RECV, Some(super::host_empty_irq_handler));
        clear_host_irq_requests(mask);

        PXI_RUNTIME_CALLBACK_CALLS.store(0, Ordering::Release);
        PXI_RUNTIME_CALLBACK_TAG.store(0, Ordering::Release);
        PXI_RUNTIME_CALLBACK_DATA.store(0, Ordering::Release);
        PXI_RUNTIME_CALLBACK_ERROR.store(0, Ordering::Release);

        let mut session = GuestMemorySession::new(32, 16);
        let control = GuestAddress::new(arkeon_ds_services::PXI_IPCFIFOCNT_GUEST_ADDRESS);
        let send = GuestAddress::new(arkeon_ds_services::PXI_SEND_FIFO_GUEST_ADDRESS);
        session
            .write_u16_le(GuestMemoryDomain::Arm9, control, 0xC408)
            .expect("habilitar recepção ARM9 e IRQ18");
        session
            .write_u16_le(GuestMemoryDomain::Arm7, control, 0x8008)
            .expect("habilitar FIFO ARM7");
        session
            .set_pxi_receive_callback(
                GuestMemoryDomain::Arm9,
                13,
                Some(record_runtime_pxi_callback),
            )
            .expect("registrar callback PXI ARM9");
        let message = PxiMessage::new(13, 0x0012_3456, false).unwrap();
        session
            .write_u32_le(GuestMemoryDomain::Arm7, send, message.encode())
            .expect("ARM7 envia uma mensagem e solicita IRQ18");

        assert_eq!(
            pending_host_irq_requests().bits() & OS_IE_FIFO_RECV,
            OS_IE_FIFO_RECV
        );
        let runtime = crate::GameRuntime::new();
        assert!(
            runtime
                .install_pxi_receive_service(session.pxi_receive_service())
                .is_none()
        );

        assert_eq!(runtime.dispatch_pending_platform_irqs(), mask);
        assert_eq!(PXI_RUNTIME_CALLBACK_CALLS.load(Ordering::Acquire), 1);
        assert_eq!(PXI_RUNTIME_CALLBACK_TAG.load(Ordering::Acquire), 13);
        assert_eq!(
            PXI_RUNTIME_CALLBACK_DATA.load(Ordering::Acquire),
            0x0012_3456
        );
        assert_eq!(PXI_RUNTIME_CALLBACK_ERROR.load(Ordering::Acquire), 0);
        assert_eq!(runtime.pxi_irq_service_error_count(), 0);
        assert_eq!(pending_host_irq_requests().bits() & OS_IE_FIFO_RECV, 0);

        OS_SetIrqFunction(OS_IE_FIFO_RECV, previous_handler);
        OS_SetIrqMask(previous_ie);
        OS_RestoreIrq(previous_ime);
        clear_host_irq_requests(mask);
    }

    #[test]
    fn registered_c_irq18_handler_takes_precedence_over_host_pxi_fallback() {
        use super::{
            OS_EnableIrq, OS_GetIrqFunction, OS_IE_FIFO_RECV, OS_RestoreIrq, OS_SetIrqFunction,
            OS_SetIrqMask, clear_host_irq_requests, pending_host_irq_requests,
        };
        use crate::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};
        use arkeon_ds_services::{IrqMask, PxiMessage};

        let _guard = IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let mask = IrqMask::new(OS_IE_FIFO_RECV);
        let previous_handler = OS_GetIrqFunction(OS_IE_FIFO_RECV);
        let previous_ie = OS_SetIrqMask(OS_IE_FIFO_RECV);
        let previous_ime = OS_EnableIrq();
        OS_SetIrqFunction(OS_IE_FIFO_RECV, Some(pending_irq_test_handler));
        clear_host_irq_requests(mask);
        PENDING_IRQ_TEST_CALLS.store(0, Ordering::Release);
        PXI_RUNTIME_CALLBACK_CALLS.store(0, Ordering::Release);

        let mut session = GuestMemorySession::new(32, 16);
        let control = GuestAddress::new(arkeon_ds_services::PXI_IPCFIFOCNT_GUEST_ADDRESS);
        let send = GuestAddress::new(arkeon_ds_services::PXI_SEND_FIFO_GUEST_ADDRESS);
        let receive = GuestAddress::new(arkeon_ds_services::PXI_RECV_FIFO_GUEST_ADDRESS);
        session
            .write_u16_le(GuestMemoryDomain::Arm9, control, 0xC408)
            .expect("habilitar receive-not-empty IRQ18");
        session
            .write_u16_le(GuestMemoryDomain::Arm7, control, 0x8008)
            .expect("habilitar FIFO ARM7");
        session
            .set_pxi_receive_callback(
                GuestMemoryDomain::Arm9,
                14,
                Some(record_runtime_pxi_callback),
            )
            .expect("registrar callback ARM9");
        let message = PxiMessage::new(14, 0x1234, false).unwrap();
        session
            .write_u32_le(GuestMemoryDomain::Arm7, send, message.encode())
            .expect("ARM7 solicita IRQ18");

        let runtime = crate::GameRuntime::new();
        runtime.install_pxi_receive_service(session.pxi_receive_service());
        assert_eq!(runtime.dispatch_pending_platform_irqs(), mask);
        assert_eq!(PENDING_IRQ_TEST_CALLS.load(Ordering::Acquire), 1);
        assert_eq!(PXI_RUNTIME_CALLBACK_CALLS.load(Ordering::Acquire), 0);
        assert_eq!(
            session.read_u32_le(GuestMemoryDomain::Arm9, receive),
            Ok(message.encode()),
            "o fallback não deve retirar a mensagem depois que o handler C assumiu IRQ18"
        );
        assert_eq!(runtime.pxi_irq_service_error_count(), 0);
        assert_eq!(pending_host_irq_requests().bits() & OS_IE_FIFO_RECV, 0);

        OS_SetIrqFunction(OS_IE_FIFO_RECV, previous_handler);
        OS_SetIrqMask(previous_ie);
        OS_RestoreIrq(previous_ime);
        clear_host_irq_requests(mask);
    }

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
    fn get_and_clear_expose_only_the_requested_pending_bits() {
        let first = IrqMask::new(1 << 25);
        let second = IrqMask::new(1 << 24);
        let _ = clear_host_irq_check_flags(first | second);

        signal_host_irq_check_flag(first | second).unwrap();
        assert_eq!(
            get_host_irq_check_flags().intersection(first | second),
            first | second
        );
        assert_eq!(clear_host_irq_check_flags(first), Ok(first));
        assert_eq!(
            get_host_irq_check_flags().intersection(first | second),
            second
        );

        clear_host_irq_check_flags(second).unwrap();
    }

    static TIMER_IRQ_CALLS: AtomicU32 = AtomicU32::new(0);

    #[test]
    fn irq_mask_exports_return_previous_values_and_update_selected_bits() {
        let _guard = IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let marker = 1 << 31;
        let initial = super::OS_GetIrqMask();

        assert_eq!(super::OS_DisableIrqMask(marker), initial);
        let after_disable = initial & !marker;
        assert_eq!(super::OS_GetIrqMask(), after_disable);

        assert_eq!(super::OS_EnableIrqMask(marker), after_disable);
        let after_enable = after_disable | marker;
        assert_eq!(super::OS_GetIrqMask(), after_enable);

        assert_eq!(super::OS_SetIrqMask(initial), after_enable);
        assert_eq!(super::OS_GetIrqMask(), initial);
    }

    #[test]
    fn irq_master_exports_restore_the_previous_ime_state() {
        let _guard = IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let initial = super::OS_DisableIrq();

        assert_eq!(super::OS_EnableIrq(), 0);
        assert_eq!(super::OS_DisableIrq(), 1);
        assert_eq!(super::OS_RestoreIrq(initial), 0);
    }

    extern "C" fn test_irq_handler() {}

    #[test]
    fn os_init_irq_table_preserves_the_pxi_handler_registered_before_it() {
        let _guard = IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        super::reset_host_irq_state_for_tests();

        let pxi_handler: super::OsIrqFunction = test_irq_handler;
        super::OS_SetIrqFunction(super::OS_IE_FIFO_RECV, Some(pxi_handler));
        super::OS_InitIrqTable();

        assert!(std::ptr::fn_addr_eq(
            super::OS_GetIrqFunction(super::OS_IE_FIFO_RECV).unwrap(),
            pxi_handler
        ));

        super::reset_host_irq_state_for_tests();
    }

    #[test]
    fn irq_handler_table_stores_each_selected_source_and_supports_clear() {
        let _guard = IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        super::reset_host_irq_state_for_tests();

        let first = 1 << 20;
        let second = 1 << 21;
        let expected_handler: super::OsIrqFunction = test_irq_handler;
        super::OS_SetIrqFunction(first | second, Some(expected_handler));
        assert!(std::ptr::fn_addr_eq(
            super::OS_GetIrqFunction(first).unwrap(),
            expected_handler
        ));
        assert!(std::ptr::fn_addr_eq(
            super::OS_GetIrqFunction(second).unwrap(),
            expected_handler
        ));
        assert!(super::OS_GetIrqFunction(first | second).is_none());

        super::OS_SetIrqFunction(first, None);
        assert!(super::OS_GetIrqFunction(first).is_none());
        assert!(std::ptr::fn_addr_eq(
            super::OS_GetIrqFunction(second).unwrap(),
            expected_handler
        ));
        super::reset_host_irq_state_for_tests();
    }

    extern "C" fn test_timer_irq_handler() {
        TIMER_IRQ_CALLS.fetch_add(1, Ordering::Relaxed);
    }

    #[test]
    fn timer_irq_handler_is_gated_by_ie_ime_and_released_after_first_dispatch() {
        let _guard = IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        const TIMER3_MASK: u32 = 1 << 6;
        let timer3 = IrqMask::new(TIMER3_MASK);
        let previous_mask = super::OS_SetIrqMask(0);
        let previous_ime = super::OS_DisableIrq();

        super::reset_host_irq_state_for_tests();
        TIMER_IRQ_CALLS.store(0, Ordering::Relaxed);
        super::OS_SetIrqFunction(TIMER3_MASK, Some(test_timer_irq_handler));

        assert_eq!(super::dispatch_host_irq(timer3), IrqMask::new(0));
        assert_eq!(TIMER_IRQ_CALLS.load(Ordering::Relaxed), 0);

        super::OS_SetIrqMask(TIMER3_MASK);
        assert_eq!(super::dispatch_host_irq(timer3), IrqMask::new(0));
        assert_eq!(TIMER_IRQ_CALLS.load(Ordering::Relaxed), 0);

        super::OS_EnableIrq();
        assert_eq!(super::dispatch_host_irq(timer3), timer3);
        assert_eq!(TIMER_IRQ_CALLS.load(Ordering::Relaxed), 1);
        let expected_empty_handler: super::OsIrqFunction = super::host_empty_irq_handler;
        assert!(std::ptr::fn_addr_eq(
            super::OS_GetIrqFunction(TIMER3_MASK).unwrap(),
            expected_empty_handler
        ));

        assert_eq!(super::dispatch_host_irq(timer3), timer3);
        assert_eq!(TIMER_IRQ_CALLS.load(Ordering::Relaxed), 1);

        super::OS_SetIrqFunction(TIMER3_MASK, Some(test_timer_irq_handler));
        assert_eq!(super::dispatch_host_irq(timer3), timer3);
        assert_eq!(TIMER_IRQ_CALLS.load(Ordering::Relaxed), 2);

        super::OS_RestoreIrq(previous_ime);
        super::OS_SetIrqMask(previous_mask);
        super::reset_host_irq_state_for_tests();
    }

    #[test]
    fn runtime_delivers_platform_timer3_overflow_and_rearms_the_c_handler() {
        let _guard = IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let timer3 = IrqMask::new(super::OS_IE_TIMER3);
        let previous_mask = super::OS_SetIrqMask(0);
        let previous_ime = super::OS_DisableIrq();
        let runtime = crate::GameRuntime::new();

        super::reset_host_irq_state_for_tests();
        super::OS_ClearIrqCheckFlag(super::OS_IE_TIMER3);
        crate::timer3_ffi::Timer_Start();

        assert!(super::OS_GetIrqMask() & super::OS_IE_TIMER3 != 0);
        assert!(super::OS_GetIrqFunction(super::OS_IE_TIMER3).is_some());
        assert_eq!(runtime.deliver_timer3_overflow(), Ok(false));
        assert!(!runtime.pending_irq_check_flags().intersects(timer3));

        super::OS_EnableIrq();
        assert_eq!(runtime.deliver_timer3_overflow(), Ok(true));
        assert!(runtime.pending_irq_check_flags().intersects(timer3));
        assert!(super::get_host_irq_check_flags().intersects(timer3));
        assert!(super::OS_GetIrqFunction(super::OS_IE_TIMER3).is_some());

        runtime.clear_irq_check_flags(timer3).unwrap();
        assert_eq!(runtime.deliver_timer3_overflow(), Ok(true));
        assert!(runtime.pending_irq_check_flags().intersects(timer3));
        assert!(super::get_host_irq_check_flags().intersects(timer3));
        assert!(super::OS_GetIrqFunction(super::OS_IE_TIMER3).is_some());

        super::OS_DisableIrqMask(super::OS_IE_TIMER3);
        runtime.clear_irq_check_flags(timer3).unwrap();
        assert_eq!(runtime.deliver_timer3_overflow(), Ok(false));
        assert!(!runtime.pending_irq_check_flags().intersects(timer3));

        super::OS_RestoreIrq(previous_ime);
        super::OS_SetIrqMask(previous_mask);
        super::reset_host_irq_state_for_tests();
    }

    #[test]
    fn runtime_polls_timer3_overflows_and_retries_masked_pending_irq() {
        let _guard = IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let timer3 = IrqMask::new(super::OS_IE_TIMER3);
        let previous_mask = super::OS_SetIrqMask(0);
        let previous_ime = super::OS_DisableIrq();
        let runtime = crate::GameRuntime::new();

        super::reset_host_irq_state_for_tests();
        super::OS_ClearIrqCheckFlag(super::OS_IE_TIMER3);
        crate::timer3_ffi::Timer_Start();

        assert_eq!(runtime.poll_host_timer3_irq(), Ok(false));
        std::thread::sleep(Duration::from_millis(140));

        // The elapsed overflow remains latched while IME is disabled.
        assert_eq!(runtime.poll_host_timer3_irq(), Ok(false));
        assert!(!runtime.pending_irq_check_flags().intersects(timer3));
        assert!(!super::get_host_irq_check_flags().intersects(timer3));

        super::OS_EnableIrq();
        assert_eq!(runtime.poll_host_timer3_irq(), Ok(true));
        assert!(runtime.pending_irq_check_flags().intersects(timer3));
        assert!(super::get_host_irq_check_flags().intersects(timer3));

        // A repeated poll does not manufacture a duplicate interrupt.
        assert_eq!(runtime.poll_host_timer3_irq(), Ok(false));
        runtime.clear_irq_check_flags(timer3).unwrap();

        // A later 16-bit overflow uses the handler re-registered by the first one.
        std::thread::sleep(Duration::from_millis(140));
        assert_eq!(runtime.poll_host_timer3_irq(), Ok(true));
        assert!(runtime.pending_irq_check_flags().intersects(timer3));
        assert!(super::get_host_irq_check_flags().intersects(timer3));
        assert!(super::OS_GetIrqFunction(super::OS_IE_TIMER3).is_some());

        runtime.clear_irq_check_flags(timer3).unwrap();
        super::OS_RestoreIrq(previous_ime);
        super::OS_SetIrqMask(previous_mask);
        super::reset_host_irq_state_for_tests();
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

    #[test]
    fn idle_dispatch_publishes_c_wait_flag_and_returns_run_token_to_launcher() {
        use super::{
            OS_EnableIrq, OS_IE_V_BLANK, OS_RestoreIrq, OS_SetIrqMask, clear_host_irq_check_flags,
            clear_host_irq_requests,
        };
        use crate::guest_memory::GuestMemorySession;
        use std::sync::Arc;

        let _guard = IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let mask = IrqMask::new(OS_IE_V_BLANK);
        clear_host_irq_check_flags(mask).unwrap();
        clear_host_irq_requests(mask);

        let previous_ie = OS_SetIrqMask(mask.bits());
        let previous_ime = OS_EnableIrq();
        let mut session = GuestMemorySession::new(64, 32);
        {
            let _binding = crate::os_thread_ffi::bind_os_thread_api(&mut session);
            crate::os_thread_ffi::os_init_thread();
        }

        let thread_runtime = session.os_thread_host_runtime().unwrap();
        let (launcher, _) = thread_runtime.system_threads().unwrap();
        let wait_queue = session.os_irq_wait_queue().unwrap();
        let game = Arc::new(crate::GameRuntime::new());

        let hook_game = Arc::clone(&game);
        let return_game = Arc::clone(&game);
        let pump = thread_runtime
            .spawn_idle_halt_hook_with_return(
                wait_queue,
                move || {
                    hook_game
                        .prepare_vblank_after_render(mask, |_| {}, |_| {})
                        .expect("o idle deve preparar o primeiro VBlank");
                },
                move || {
                    return_game.dispatch_pending_platform_irqs();
                },
            )
            .expect("iniciar o idle pump");

        let launcher_binding = session
            .bind_os_thread_execution(launcher)
            .expect("vincular launcher à fila IRQ da sessão");
        let waited = wait_host_irq(mask, true);
        let completed_frames = game.completed_frame_count();
        let token_owner = thread_runtime.current_thread();
        let published_flags = pending_host_irq_check_flags();
        let c_signal_errors = game.c_irq_check_flag_error_count();

        drop(pump);
        drop(launcher_binding);
        clear_host_irq_check_flags(mask).unwrap();
        clear_host_irq_requests(mask);
        OS_SetIrqMask(previous_ie);
        OS_RestoreIrq(previous_ime);

        assert_eq!(waited, Ok(mask));
        assert_eq!(completed_frames, 1);
        assert_eq!(token_owner, Some(launcher));
        assert!(published_flags.intersects(mask));
        assert_eq!(c_signal_errors, 0);
    }
}
