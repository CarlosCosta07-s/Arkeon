use super::application_manager_native_tests::{TEST_LOCK, heap_probe_snapshot, reset_heap_probe};

unsafe extern "C" {
    fn Arkeon_Pokeplatinum_StringStorageProbe() -> i32;
}

#[test]
fn original_managed_string_allocation_copy_clear_and_free_use_heap_abi() {
    // ApplicationManager and String_* share the same process-global C heap
    // entry points in this crate's test binary, so serialize the fixtures.
    let _guard = TEST_LOCK
        .lock()
        .expect("lock the original managed-string heap probe");
    reset_heap_probe();

    // The C probe calls the original String_Init, String_CopyNumChars,
    // String_Clear and String_Free bodies extracted from the pinned source.
    let result = unsafe { Arkeon_Pokeplatinum_StringStorageProbe() };

    assert_eq!(
        result, 1,
        "original String_* routines diverged from the upstream contract"
    );
    assert_eq!(
        heap_probe_snapshot(),
        (1, 1, 18, 7),
        "String_Init must allocate the measured padded header+payload on heap 7 and String_Free must release it"
    );
}
