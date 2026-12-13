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
pub unsafe extern "C" fn Arkeon_Pokeplatinum_BindSystemTaskManagers(system: *mut c_void) -> i32 {
    // SAFETY: the C caller supplies gSystem immediately after InitSystem has
    // created and published the four valid manager pointers.
    unsafe { arkeon_ds_services::sys_task_ffi::Arkeon_BindPlatinumSystemTaskManagers(system) }
}

#[cfg(test)]
#[allow(unsafe_code)]
mod tests {
    use super::Arkeon_Pokeplatinum_BindSystemTaskManagers;
    use arkeon_ds_services::sys_task_ffi::{
        SysTaskManager_GetRequiredSize, SysTaskManager_Init, SysTaskManagerWire,
    };
    use core::ffi::c_void;
    use std::alloc::{Layout, alloc_zeroed, dealloc};
    use std::mem::align_of;
    use std::ptr;

    #[repr(C)]
    struct SystemTaskBindingFixture {
        callback_fields: [*mut c_void; 6],
        manager_fields: [*mut SysTaskManagerWire; 4],
    }

    struct ManagerBlocks(Vec<(*mut u8, Layout)>);

    impl Drop for ManagerBlocks {
        fn drop(&mut self) {
            for (block, layout) in self.0.drain(..) {
                // SAFETY: each block was allocated with this exact layout and
                // all global task-manager bindings have been torn down first.
                unsafe { dealloc(block, layout) };
            }
        }
    }

    struct UnbindOnDrop;

    impl Drop for UnbindOnDrop {
        fn drop(&mut self) {
            arkeon_ds_services::sys_task_ffi::Arkeon_UnbindSysTaskManagers();
        }
    }

    #[test]
    fn system_init_bridge_binds_the_four_original_task_managers() {
        let capacities = [160_u32, 32, 32, 4];
        let mut blocks = ManagerBlocks(Vec::with_capacity(capacities.len()));
        let mut managers = [ptr::null_mut(); 4];

        for (index, capacity) in capacities.into_iter().enumerate() {
            let required_size = SysTaskManager_GetRequiredSize(capacity);
            assert_ne!(required_size, 0);
            let layout =
                Layout::from_size_align(required_size as usize, align_of::<SysTaskManagerWire>())
                    .expect("layout do SysTaskManager original");
            let block = unsafe { alloc_zeroed(layout) };
            assert!(!block.is_null());
            blocks.0.push((block, layout));

            managers[index] = unsafe { SysTaskManager_Init(capacity, block.cast()) };
            assert!(!managers[index].is_null());
        }

        let mut system = SystemTaskBindingFixture {
            callback_fields: [ptr::null_mut(); 6],
            manager_fields: managers,
        };
        let _unbind = UnbindOnDrop;

        let result = unsafe {
            Arkeon_Pokeplatinum_BindSystemTaskManagers(
                (&mut system as *mut SystemTaskBindingFixture).cast(),
            )
        };

        assert_eq!(result, 1);
        assert_eq!(system.manager_fields, managers);
        assert!(system.callback_fields.iter().all(|field| field.is_null()));

        arkeon_ds_services::sys_task_ffi::Arkeon_UnbindSysTaskManagers();
        assert!(
            system
                .manager_fields
                .iter()
                .all(|manager| manager.is_null())
        );
    }
}
