use std::ffi::{c_int, c_void};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const TEST_HEAP_ID: u32 = 7;

#[repr(C, align(8))]
struct TestHeapStorage([u8; 64]);

static mut TEST_HEAP_STORAGE: TestHeapStorage = TestHeapStorage([0; 64]);
static HEAP_TEST_ENABLED: AtomicBool = AtomicBool::new(false);
static HEAP_ALLOCATION_ACTIVE: AtomicBool = AtomicBool::new(false);
static HEAP_FREE_MATCHED: AtomicBool = AtomicBool::new(false);
static HEAP_REQUESTED_SIZE: AtomicU32 = AtomicU32::new(0);

unsafe extern "C" {
    fn Arkeon_Pokeplatinum_StringStorageProbe() -> c_int;
}

// Test-only allocator for the original String_* ABI. Production code links
// Heap_Alloc/Heap_Free from arkeon-ds-services; this bounded buffer lets this
// crate test execute the unmodified upstream String_Init/String_Free bodies.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Heap_Alloc(heap_id: u32, size: u32) -> *mut c_void {
    if !HEAP_TEST_ENABLED.load(Ordering::SeqCst)
        || heap_id != TEST_HEAP_ID
        || usize::try_from(size).map_or(true, |size| size > 64)
        || HEAP_ALLOCATION_ACTIVE
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
    {
        return ptr::null_mut();
    }

    HEAP_REQUESTED_SIZE.store(size, Ordering::SeqCst);
    ptr::addr_of_mut!(TEST_HEAP_STORAGE).cast::<c_void>()
}

#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Heap_Free(memory: *mut c_void) {
    let expected = ptr::addr_of_mut!(TEST_HEAP_STORAGE).cast::<c_void>();
    if memory == expected
        && HEAP_ALLOCATION_ACTIVE
            .compare_exchange(true, false, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    {
        HEAP_FREE_MATCHED.store(true, Ordering::SeqCst);
    }
}

#[test]
fn original_managed_string_allocation_copy_clear_and_free_use_heap_abi() {
    HEAP_ALLOCATION_ACTIVE.store(false, Ordering::SeqCst);
    HEAP_FREE_MATCHED.store(false, Ordering::SeqCst);
    HEAP_REQUESTED_SIZE.store(0, Ordering::SeqCst);
    HEAP_TEST_ENABLED.store(true, Ordering::SeqCst);

    // The C probe calls the original String_Init, String_CopyNumChars,
    // String_Clear and String_Free bodies extracted from the pinned source.
    let result = unsafe { Arkeon_Pokeplatinum_StringStorageProbe() };

    HEAP_TEST_ENABLED.store(false, Ordering::SeqCst);
    assert_eq!(
        result, 1,
        "original String_* routines diverged from the upstream contract"
    );
    assert_eq!(
        HEAP_REQUESTED_SIZE.load(Ordering::SeqCst),
        16,
        "String_Init must request the eight-byte header plus four charcodes"
    );
    assert!(
        HEAP_FREE_MATCHED.load(Ordering::SeqCst),
        "String_Free must release the allocation returned by Heap_Alloc"
    );
    assert!(
        !HEAP_ALLOCATION_ACTIVE.load(Ordering::SeqCst),
        "the test heap allocation must not leak"
    );
}
