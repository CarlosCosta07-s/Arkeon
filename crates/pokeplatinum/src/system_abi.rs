//! Layout and link probes for the original Platinum System object.

use core::ffi::c_void;

#[allow(unsafe_code)]
unsafe extern "C" {
    fn Arkeon_Pokeplatinum_InitSystemEntryAddress() -> usize;
    fn Arkeon_Pokeplatinum_SystemAddress() -> usize;
    fn Arkeon_Pokeplatinum_SystemPrefixLayout(values: *mut usize);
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
