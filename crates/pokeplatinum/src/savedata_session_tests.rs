use std::ffi::c_int;

unsafe extern "C" {
    fn Arkeon_SaveData_FullSaveRequiredSessionProbe() -> c_int;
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
