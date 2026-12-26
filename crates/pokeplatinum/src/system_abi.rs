//! Layout and link probes for the original Platinum System object.

use core::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};

#[allow(unsafe_code)]
/// Host-native callback used by original InitSystem after allocating its four managers.
pub type SystemTaskManagerBindCallback = unsafe extern "C" fn(*mut c_void) -> i32;

static SYSTEM_TASK_MANAGER_BIND_CALLBACK: AtomicUsize = AtomicUsize::new(0);

#[allow(unsafe_code)]
unsafe extern "C" {
    fn Arkeon_Pokeplatinum_InitSystemEntryAddress() -> usize;
    fn Arkeon_Pokeplatinum_InitVramEntryAddress() -> usize;
    fn Arkeon_Pokeplatinum_InitKeypadAndTouchpadEntryAddress() -> usize;
    fn Arkeon_Pokeplatinum_SystemAddress() -> usize;
    fn Arkeon_Pokeplatinum_SystemPrefixLayout(values: *mut usize);
    fn Arkeon_Pokeplatinum_SystemTaskManagerAddresses(values: *mut usize);
    fn Arkeon_Pokeplatinum_OsThreadHostAbiLayout(values: *mut usize);
    fn Arkeon_Pokeplatinum_InitializeOsThreadHostState() -> i32;
    fn Arkeon_Pokeplatinum_OsThreadHostState(values: *mut usize);
    fn Arkeon_Pokeplatinum_OsThreadHostCurrentId() -> u64;
    fn Arkeon_Pokeplatinum_PublishOsThreadHostCurrent(
        thread_id: u64,
        previous_waiting: i32,
        previous_terminated: i32,
    ) -> i32;
}

#[cfg(test)]
#[allow(unsafe_code)]
unsafe extern "C" {
    fn Arkeon_Pokeplatinum_RequireSysTaskManagerBinding();
}

/// Host address of the original InitSystem function.
///
/// This accessor does not call the function. It exists so the engine can
/// ensure the upstream object is linked before enabling the runtime path.
#[must_use]
#[allow(unsafe_code)]
pub fn init_system_entry_address() -> usize {
    // SAFETY: the C probe returns the address of a function in the same image.
    unsafe { Arkeon_Pokeplatinum_InitSystemEntryAddress() }
}

/// Host address of the original Platinum InitVRAM entry point.
#[must_use]
#[allow(unsafe_code)]
pub fn init_vram_entry_address() -> usize {
    // SAFETY: the C probe returns the address of the linked original function.
    unsafe { Arkeon_Pokeplatinum_InitVramEntryAddress() }
}

/// Host address of the original Platinum InitKeypadAndTouchpad entry point.
#[must_use]
#[allow(unsafe_code)]
pub fn init_keypad_and_touchpad_entry_address() -> usize {
    // SAFETY: the C probe returns the address of the linked original function.
    unsafe { Arkeon_Pokeplatinum_InitKeypadAndTouchpadEntryAddress() }
}

/// Host address of the original static-lifetime gSystem object.
///
/// The pointer is exposed opaquely because its complete C struct contains
/// game-owned fields that are not modeled as a Rust struct.
#[must_use]
#[allow(unsafe_code)]
pub fn system_address() -> *mut c_void {
    // SAFETY: the C probe returns the address of the original global object.
    unsafe { Arkeon_Pokeplatinum_SystemAddress() as *mut c_void }
}

/// Returns sizeof(System), alignof(System), and the ten prefix field offsets.
///
/// The order matches the ABI probe used by arkeon-ds-services.
#[must_use]
#[allow(unsafe_code)]
pub fn system_prefix_layout() -> [usize; 12] {
    let mut values = [0_usize; 12];
    // SAFETY: the C helper writes exactly twelve usize values to this array.
    unsafe { Arkeon_Pokeplatinum_SystemPrefixLayout(values.as_mut_ptr()) };
    values
}

/// Returns the actual main/VBlank/post-VBlank/print manager pointers stored in gSystem.
///
/// Each value is the host pointer written by the original Platinum InitSystem.
#[must_use]
#[allow(unsafe_code)]
pub fn system_task_manager_addresses() -> [usize; 4] {
    let mut values = [0_usize; 4];
    // SAFETY: the C helper writes exactly four uintptr_t values to this array.
    unsafe { Arkeon_Pokeplatinum_SystemTaskManagerAddresses(values.as_mut_ptr()) };
    values
}
/// Initializes the native C launcher/idle OSThread records and OSi_ThreadInfo.
///
/// The records are process-global host C objects. The Rust scheduler remains
/// session-owned; user-thread registration and synchronized current-pointer
/// updates are not provided by this initializer.
#[must_use]
#[allow(unsafe_code)]
pub fn initialize_os_thread_host_state() -> bool {
    // SAFETY: this no-argument C helper initializes its own static C records.
    unsafe { Arkeon_Pokeplatinum_InitializeOsThreadHostState() == 1 }
}

/// Returns the initialized host C thread-info prefix and launcher/idle metadata.
#[must_use]
#[allow(unsafe_code)]
pub fn os_thread_host_state() -> [usize; 16] {
    let mut values = [0_usize; 16];
    // SAFETY: the C helper writes exactly sixteen scalar metadata values.
    unsafe { Arkeon_Pokeplatinum_OsThreadHostState(values.as_mut_ptr()) };
    values
}

/// Retorna o ID Nitro do registro C que ocupa OSi_ThreadInfo.current.
///
/// Somente os registros de sistema têm IDs neste adaptador; u64::MAX indica
/// que o ponteiro atual não corresponde ao launcher nem ao idle.
#[must_use]
#[allow(unsafe_code)]
pub fn os_thread_host_current_id() -> Option<u64> {
    // SAFETY: o helper retorna um ID numérico e nunca expõe ponteiros C.
    let id = unsafe { Arkeon_Pokeplatinum_OsThreadHostCurrentId() };
    (id != u64::MAX).then_some(id)
}

/// Publica o registro C host-native que corresponde à identidade Nitro ativa.
///
/// Somente launcher (0) e idle (1) têm objetos OSThread C nesta etapa. Threads
/// de usuário exigem criação/registro C e não podem ser mapeadas por este helper.
#[must_use]
#[allow(unsafe_code)]
pub fn publish_os_thread_host_current(
    thread_id: u64,
    previous_waiting: bool,
    previous_terminated: bool,
) -> bool {
    // SAFETY: os argumentos são IDs/flags escalares; o helper C aceita somente
    // os dois registros estáticos próprios e nunca converte o ID em ponteiro.
    unsafe {
        Arkeon_Pokeplatinum_PublishOsThreadHostCurrent(
            thread_id,
            i32::from(previous_waiting),
            i32::from(previous_terminated),
        ) == 1
    }
}

/// Returns the native C ABI of OSThread/OSThreadInfo as compiled for this host.
///
/// This is deliberately separate from the 32-bit guest wire layout in
/// arkeon-ds-services. The returned slots are documented by the probe test.
#[must_use]
#[allow(unsafe_code)]
pub fn os_thread_host_abi_layout() -> [usize; 39] {
    let mut values = [0_usize; 39];
    // SAFETY: the C helper writes exactly 39 sizeof/alignof/offsetof values.
    unsafe { Arkeon_Pokeplatinum_OsThreadHostAbiLayout(values.as_mut_ptr()) };
    values
}

/// Registers the engine-owned callback invoked from the original `InitSystem`.
///
/// This keeps `arkeon-pokeplatinum` independent of the service crate that
/// implements the callback; the engine supplies the C ABI function immediately
/// before invoking `InitSystem`.
pub fn set_system_task_manager_bind_callback(callback: SystemTaskManagerBindCallback) {
    SYSTEM_TASK_MANAGER_BIND_CALLBACK.store(callback as usize, Ordering::Release);
}

/// Clears the engine callback during machine reset after task managers are unbound.
pub fn reset_system_task_manager_bind_callback() {
    SYSTEM_TASK_MANAGER_BIND_CALLBACK.store(0, Ordering::Release);
}

/// Invokes the engine-provided callback from the original C InitSystem hook.
///
/// Returns zero when no callback has been registered. The C wrapper treats any
/// result other than one as a fatal boot error.
///
/// # Safety
///
/// When a callback is registered, `system` must point to the live host-native
/// Platinum `System` object after its four task managers have been initialized.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Arkeon_Pokeplatinum_InvokeSystemTaskManagerBinding(
    system: *mut c_void,
) -> i32 {
    let address = SYSTEM_TASK_MANAGER_BIND_CALLBACK.load(Ordering::Acquire);
    if address == 0 {
        return 0;
    }

    // SAFETY: the setter accepts only a function pointer with this exact C ABI.
    let callback: SystemTaskManagerBindCallback = unsafe { core::mem::transmute(address) };
    // SAFETY: the registered callback is responsible for validating the live System prefix.
    unsafe { callback(system) }
}

#[cfg(test)]
#[allow(unsafe_code)]
mod tests {
    use super::{
        Arkeon_Pokeplatinum_InvokeSystemTaskManagerBinding,
        reset_system_task_manager_bind_callback, set_system_task_manager_bind_callback,
    };
    use core::ffi::c_void;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TEST_LOCK: Mutex<()> = Mutex::new(());
    static CALLBACK_CALLS: AtomicUsize = AtomicUsize::new(0);
    static LAST_SYSTEM_ADDRESS: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn test_task_manager_binder(system: *mut c_void) -> i32 {
        CALLBACK_CALLS.fetch_add(1, Ordering::Relaxed);
        LAST_SYSTEM_ADDRESS.store(system as usize, Ordering::Relaxed);
        if system.is_null() { 0 } else { 1 }
    }

    #[test]
    fn native_osthread_host_abi_is_measured_separately_from_guest_wire() {
        use super::os_thread_host_abi_layout;

        let layout = os_thread_host_abi_layout();
        let pointer_size = layout[0];
        let pointer_alignment = layout[1];

        assert_eq!(pointer_size, core::mem::size_of::<usize>());
        assert_eq!(pointer_alignment, core::mem::align_of::<usize>());
        assert_eq!(pointer_size, 8);

        assert_eq!(layout[6], 0);
        assert_eq!(layout[7], layout[2]);
        assert_eq!(layout[8] % pointer_alignment, 0);
        assert_eq!(layout[9], layout[8] + pointer_size);
        assert_eq!(layout[10], layout[9] + 4);
        assert_eq!(layout[11] % pointer_alignment, 0);
        assert_eq!(layout[12] % pointer_alignment, 0);
        assert_eq!(layout[13] % pointer_alignment, 0);
        assert_eq!(layout[14] % pointer_alignment, 0);
        assert_eq!(layout[15] % pointer_alignment, 0);
        assert_eq!(layout[16] % 4, 0);
        assert_eq!(layout[17], layout[16] + 4);
        assert_eq!(layout[18], layout[17] + 4);
        assert_eq!(layout[19] % pointer_alignment, 0);
        assert_eq!(layout[20] % pointer_alignment, 0);
        assert_eq!(layout[21] % pointer_alignment, 0);
        assert_eq!(layout[22] % pointer_alignment, 0);
        assert_eq!(layout[23] % pointer_alignment, 0);
        assert_eq!(layout[24] % 4, 0);
        assert_eq!(layout[4] % layout[5], 0);
        assert_eq!(layout[5], pointer_alignment);
        assert_eq!(layout[25] % pointer_alignment, 0);
        assert_eq!(layout[26], pointer_alignment);
        assert_eq!(layout[27], 0);
        assert_eq!(layout[28], 2);
        assert_eq!(layout[29] % pointer_alignment, 0);
        assert_eq!(layout[30] % pointer_alignment, 0);
        assert_eq!(layout[31] % pointer_alignment, 0);
        assert_eq!(layout[32], pointer_size * 2);
        assert_eq!(layout[33], pointer_alignment);
        assert_eq!(layout[34], pointer_size * 2);
        assert_eq!(layout[35], pointer_size * 2);
        assert!(layout[4] > layout[2]);
        assert_eq!(layout[2], 104);
        assert_eq!(layout[36], 72);
        assert_eq!(layout[37], 32);
        assert_eq!(layout[38], 8);
        assert_eq!(layout[4], 272);
        assert_eq!(layout[25], 32);
    }

    #[test]
    fn original_init_system_hook_uses_engine_supplied_task_manager_binder() {
        let _guard = TEST_LOCK.lock().unwrap();
        CALLBACK_CALLS.store(0, Ordering::Relaxed);
        LAST_SYSTEM_ADDRESS.store(0, Ordering::Relaxed);
        reset_system_task_manager_bind_callback();
        set_system_task_manager_bind_callback(test_task_manager_binder);

        // SAFETY: the C hook forwards the same live global gSystem address to
        // the test callback, which only records the pointer and does not dereference it.
        // SAFETY: InitSystem's isolated C hook passes the live global gSystem.
        unsafe { super::Arkeon_Pokeplatinum_RequireSysTaskManagerBinding() };

        assert_eq!(CALLBACK_CALLS.load(Ordering::Relaxed), 1);
        assert_ne!(
            LAST_SYSTEM_ADDRESS.load(Ordering::Relaxed),
            0,
            "the C hook must forward the global gSystem address"
        );

        reset_system_task_manager_bind_callback();
        assert_eq!(
            unsafe { Arkeon_Pokeplatinum_InvokeSystemTaskManagerBinding(core::ptr::null_mut()) },
            0,
            "a missing engine callback must fail closed"
        );
    }
}
