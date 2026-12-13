//! Layout and link probes for the original Platinum System object.

use core::ffi::c_void;

#[allow(unsafe_code)]
unsafe extern "C" {
    fn Arkeon_Pokeplatinum_InitSystemEntryAddress() -> usize;
    fn Arkeon_Pokeplatinum_InitVramEntryAddress() -> usize;
    fn Arkeon_Pokeplatinum_InitKeypadAndTouchpadEntryAddress() -> usize;
    fn Arkeon_Pokeplatinum_SystemAddress() -> usize;
    fn Arkeon_Pokeplatinum_SystemPrefixLayout(values: *mut usize);
    fn Arkeon_Pokeplatinum_SystemTaskManagerAddresses(values: *mut usize);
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


/// C ABI hook called from the original `InitSystem` after its four task
/// managers have been allocated and initialized, before VBlank IRQ is enabled.
///
/// # Safety
///
/// `system` must point to the live host-native Platinum `System` object whose
/// four task-manager fields contain initialized, distinct managers backed by
/// stable memory. The call must be serialized with machine initialization.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn Arkeon_Pokeplatinum_BindSystemTaskManagers(
    system: *mut c_void,
) -> i32 {
    // SAFETY: the C caller supplies gSystem immediately after InitSystem has
    // created and published the four valid manager pointers.
    unsafe {
        arkeon_ds_services::sys_task_ffi::Arkeon_BindPlatinumSystemTaskManagers(system)
    }
}
