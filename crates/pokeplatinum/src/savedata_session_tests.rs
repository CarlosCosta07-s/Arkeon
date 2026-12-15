use std::ffi::c_int;

unsafe extern "C" {
    fn Arkeon_SaveData_FullSaveRequiredSessionProbe() -> c_int;
    fn Arkeon_SaveData_InitThreadProbe() -> c_int;
}

#[test]
#[allow(unsafe_code)]
fn nitromain_savedata_init_returns_the_runtime_bound_original_object() {
    // NitroMain's SaveData_Init entry is a hand-off to the original object
    // already initialized and owned by GameRuntime, never a second allocation.
    assert_eq!(
        unsafe { Arkeon_SaveData_InitThreadProbe() },
        1,
        "SaveData_Init must return the SaveData object bound to this thread"
    );
}

#[test]
fn original_save_full_flag_uses_a_restorable_thread_bound_context() {
    // The C fixture binds a measured upstream SaveData object, calls the
    // original SaveData_FullSaveRequired/SetFullSaveRequired bodies, then
    // restores the previous thread context before returning.
    let result = unsafe { Arkeon_SaveData_FullSaveRequiredSessionProbe() };
    assert_eq!(
        result, 1,
        "original SaveData full-save flag did not follow the bound session"
    );
}

unsafe extern "C" {
    fn Arkeon_SaveData_SizeOf() -> u32;
    fn Arkeon_SaveData_InitializeProbe(storage: *mut std::ffi::c_void, capacity: u32) -> i32;
    fn Arkeon_SaveData_SetFullSaveRequiredProbe(save_data: *mut std::ffi::c_void) -> i32;
}

#[test]
fn rust_scope_binds_original_save_data_and_restores_on_drop() {
    use crate::savedata_session::{SaveDataThreadBinding, is_current_thread_bound};
    use core::ffi::c_void;
    use core::ptr::NonNull;

    let size = unsafe { Arkeon_SaveData_SizeOf() } as usize;
    let words = size.div_ceil(core::mem::size_of::<u64>());
    let mut storage = vec![0_u64; words];
    let save_data =
        NonNull::new(storage.as_mut_ptr().cast::<c_void>()).expect("aligned SaveData test storage");

    assert_eq!(
        unsafe {
            Arkeon_SaveData_InitializeProbe(
                save_data.as_ptr(),
                u32::try_from(size).expect("SaveData size fits u32"),
            )
        },
        1,
        "the C fixture must initialize a measured and aligned SaveData object"
    );
    assert!(!is_current_thread_bound());

    {
        // SAFETY: the buffer was sized by sizeof(SaveData), aligned by Vec<u64>
        // and remains alive until after the guard drops.
        let _binding = unsafe { SaveDataThreadBinding::bind(save_data) };
        assert!(is_current_thread_bound());
        assert_eq!(
            unsafe { Arkeon_SaveData_SetFullSaveRequiredProbe(save_data.as_ptr()) },
            1,
            "the original setter must mutate the same SaveData passed to Rust"
        );
    }

    assert!(
        !is_current_thread_bound(),
        "dropping the Rust scope must restore the previous null thread context"
    );
}

#[test]
#[allow(unsafe_code)]
fn original_save_accessors_resolve_table_entries_and_the_bound_context() {
    unsafe extern "C" {
        fn Arkeon_SaveData_AccessorsProbe() -> i32;
    }
    // SAFETY: a fixture C aloca, usa e libera o próprio SaveData sintético.
    assert_eq!(unsafe { Arkeon_SaveData_AccessorsProbe() }, 1);
}
