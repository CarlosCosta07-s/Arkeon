use std::ffi::c_int;

unsafe extern "C" {
    fn Arkeon_Pokeplatinum_StringStorageProbe() -> c_int;
}

#[test]
fn original_managed_string_copy_and_clear_execute_with_bounded_storage() {
    // The C probe uses a correctly aligned host buffer with the exact upstream
    // String header followed by four charcode_t slots. It executes the original
    // String_CopyNumChars and String_Clear bodies extracted by build.rs.
    let result = unsafe { Arkeon_Pokeplatinum_StringStorageProbe() };
    assert_eq!(
        result,
        1,
        "String_CopyNumChars/String_Clear diverged from the upstream contract"
    );
}
