//! ABI host para as duas chamadas SoundSystem usadas diretamente por NitroMain.
//!
//! O binding é TLS, exclusivo e RAII. Ele não implementa a ABI NitroSystem/NNS;
//! encaminha somente SoundSystem_Init/Tick para a sessão host explícita e mantém
//! um status consultável pelo bootstrap quando a ABI original não retorna erro.

use core::cell::{Cell, RefCell};
use core::marker::PhantomData;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::platinum_audio_runtime::PlatinumAudioRuntime;

/// Chamada host concluída sem erro.
pub const SOUND_SYSTEM_HOST_STATUS_OK: i32 = 0;
/// Nenhuma sessão PlatinumAudioRuntime está vinculada nesta thread.
pub const SOUND_SYSTEM_HOST_STATUS_NO_BINDING: i32 = -1;
/// A preparação de GROUP_GLOBAL ou a inicialização host falhou.
pub const SOUND_SYSTEM_HOST_STATUS_INIT_FAILED: i32 = -2;
/// O tick foi chamado antes da inicialização ou o serviço host falhou.
pub const SOUND_SYSTEM_HOST_STATUS_TICK_FAILED: i32 = -3;

type RuntimeCall = unsafe fn(NonNull<()>) -> i32;

#[derive(Clone, Copy)]
struct ActiveBinding {
    runtime: NonNull<()>,
    initialize: RuntimeCall,
    tick: RuntimeCall,
}

thread_local! {
    static ACTIVE_BINDINGS: RefCell<Vec<(u64, ActiveBinding)>> =
        const { RefCell::new(Vec::new()) };
    static NEXT_BINDING_ID: Cell<u64> = const { Cell::new(1) };
    static LAST_STATUS: Cell<i32> = const { Cell::new(SOUND_SYSTEM_HOST_STATUS_NO_BINDING) };
}

static API_FAILURES: AtomicU64 = AtomicU64::new(0);

/// Guarda exclusivo que vincula os símbolos SoundSystem à sessão atual.
///
/// Não pode ser enviado a outra thread. Mantenha-o vivo durante toda a chamada
/// nativa que puder executar NitroMain ou SoundSystem_*.
#[must_use = "mantenha o binding vivo durante a execução nativa de Platinum"]
pub struct PlatinumAudioNativeBindingGuard<'runtime> {
    id: u64,
    _runtime: PhantomData<&'runtime mut ()>,
    _not_send_or_sync: PhantomData<Rc<()>>,
}

/// Instala a sessão host que receberá as chamadas SoundSystem_Init/Tick.
///
/// O guarda restaura corretamente o binding externo quando há chamadas aninhadas.
pub fn bind_platinum_audio_runtime<'binding, 'archive>(
    runtime: &'binding mut PlatinumAudioRuntime<'archive>,
) -> PlatinumAudioNativeBindingGuard<'binding> {
    let id = NEXT_BINDING_ID.with(|next| {
        let current = next.get();
        next.set(current.checked_add(1).unwrap_or(1));
        current
    });
    let binding = ActiveBinding {
        runtime: NonNull::from(&mut *runtime).cast::<()>(),
        initialize: initialize_runtime,
        tick: tick_runtime,
    };
    ACTIVE_BINDINGS.with(|bindings| bindings.borrow_mut().push((id, binding)));

    PlatinumAudioNativeBindingGuard {
        id,
        _runtime: PhantomData,
        _not_send_or_sync: PhantomData,
    }
}

impl Drop for PlatinumAudioNativeBindingGuard<'_> {
    fn drop(&mut self) {
        ACTIVE_BINDINGS.with(|bindings| {
            let mut bindings = bindings.borrow_mut();
            if let Some(index) = bindings.iter().rposition(|(id, _)| *id == self.id) {
                bindings.remove(index);
            }
        });
    }
}

// The archive lifetime is deliberately erased in ActiveBinding's NonNull and
// restored only for this immediate callback cast; it cannot appear in this
// erased function-pointer signature.
#[allow(clippy::extra_unused_lifetimes)]
unsafe fn initialize_runtime<'archive>(context: NonNull<()>) -> i32 {
    // SAFETY: bind_platinum_audio_runtime holds the exclusive mutable borrow for
    // the guard lifetime, stores a !Send/!Sync binding in this thread, and removes
    // it when the guard is dropped.
    let runtime = unsafe { context.cast::<PlatinumAudioRuntime<'archive>>().as_mut() };
    match runtime.initialize_sound_system() {
        Ok(_) => SOUND_SYSTEM_HOST_STATUS_OK,
        Err(_) => SOUND_SYSTEM_HOST_STATUS_INIT_FAILED,
    }
}

// Keep the same erased-lifetime contract as initialize_runtime.
#[allow(clippy::extra_unused_lifetimes)]
unsafe fn tick_runtime<'archive>(context: NonNull<()>) -> i32 {
    // SAFETY: the active guard preserves the same exclusive runtime borrow as
    // initialize_runtime; this function is called only on its binding thread.
    let runtime = unsafe { context.cast::<PlatinumAudioRuntime<'archive>>().as_mut() };
    match runtime.tick_sound_system() {
        Ok(_) => SOUND_SYSTEM_HOST_STATUS_OK,
        Err(_) => SOUND_SYSTEM_HOST_STATUS_TICK_FAILED,
    }
}

fn record_status(status: i32) -> i32 {
    LAST_STATUS.with(|last| last.set(status));
    if status != SOUND_SYSTEM_HOST_STATUS_OK {
        API_FAILURES.fetch_add(1, Ordering::Relaxed);
    }
    status
}

fn active_binding() -> Option<ActiveBinding> {
    ACTIVE_BINDINGS.with(|bindings| bindings.borrow().last().map(|(_, binding)| *binding))
}

/// Entrada C utilizada pela adaptação host de SoundSystem_Init.
///
/// Retorna um status inteiro para o shim; o símbolo original chamado pelo jogo
/// permanece void. O bootstrap pode consultar Arkeon_SoundSystem_HostStatus.
#[allow(non_snake_case)]
#[unsafe(export_name = "arkeon_platinum_audio_sound_system_init")]
pub extern "C" fn arkeon_platinum_audio_sound_system_init() -> i32 {
    let Some(binding) = active_binding() else {
        return record_status(SOUND_SYSTEM_HOST_STATUS_NO_BINDING);
    };
    // SAFETY: the copy came from the active TLS binding whose guard owns runtime.
    let status = unsafe { (binding.initialize)(binding.runtime) };
    record_status(status)
}

/// Entrada C utilizada pela adaptação host de SoundSystem_Tick.
#[allow(non_snake_case)]
#[unsafe(export_name = "arkeon_platinum_audio_sound_system_tick")]
pub extern "C" fn arkeon_platinum_audio_sound_system_tick() -> i32 {
    let Some(binding) = active_binding() else {
        return record_status(SOUND_SYSTEM_HOST_STATUS_NO_BINDING);
    };
    // SAFETY: the copy came from the active TLS binding whose guard owns runtime.
    let status = unsafe { (binding.tick)(binding.runtime) };
    record_status(status)
}

/// Status da última chamada SoundSystem host nesta thread.
#[allow(non_snake_case)]
#[unsafe(export_name = "Arkeon_SoundSystem_HostStatus")]
pub extern "C" fn arkeon_sound_system_host_status() -> i32 {
    LAST_STATUS.with(Cell::get)
}

/// Número acumulado de chamadas C sem binding ou com falha de inicialização/tick.
#[must_use]
pub fn platinum_audio_native_api_failure_count() -> u64 {
    API_FAILURES.load(Ordering::Acquire)
}

/// Invoca o símbolo C host de SoundSystem_Init com argumentos opcionais nulos.
///
/// O shim preserva a assinatura C original e encaminha para a sessão vinculada.
/// Esta chamada é destinada ao diagnóstico local; não cria heap NNS nem driver ARM7.
pub fn invoke_sound_system_init_through_c_shim() -> i32 {
    unsafe extern "C" {
        fn arkeon_host_invoke_platinum_sound_system_init() -> i32;
    }
    // SAFETY: the helper calls the C SoundSystem_Init shim with null optional
    // pointers, then reads the status recorded by the bound Rust entrypoint.
    unsafe { arkeon_host_invoke_platinum_sound_system_init() }
}

/// Invoca o símbolo C host de SoundSystem_Tick e retorna o status da sessão vinculada.
pub fn invoke_sound_system_tick_through_c_shim() -> i32 {
    unsafe extern "C" {
        fn arkeon_host_invoke_platinum_sound_system_tick() -> i32;
    }
    // SAFETY: the helper calls the no-argument C SoundSystem_Tick shim and
    // reads the status recorded by the bound Rust entrypoint.
    unsafe { arkeon_host_invoke_platinum_sound_system_tick() }
}

#[cfg(test)]
mod tests {
    use super::{
        SOUND_SYSTEM_HOST_STATUS_NO_BINDING, arkeon_platinum_audio_sound_system_init,
        arkeon_platinum_audio_sound_system_tick, arkeon_sound_system_host_status,
        platinum_audio_native_api_failure_count,
    };

    #[test]
    fn sound_system_c_entries_fail_closed_without_a_bound_runtime() {
        let before = platinum_audio_native_api_failure_count();
        assert_eq!(
            arkeon_platinum_audio_sound_system_init(),
            SOUND_SYSTEM_HOST_STATUS_NO_BINDING
        );
        assert_eq!(
            arkeon_platinum_audio_sound_system_tick(),
            SOUND_SYSTEM_HOST_STATUS_NO_BINDING
        );
        assert_eq!(
            arkeon_sound_system_host_status(),
            SOUND_SYSTEM_HOST_STATUS_NO_BINDING
        );
        assert!(platinum_audio_native_api_failure_count() >= before + 2);
    }
}
