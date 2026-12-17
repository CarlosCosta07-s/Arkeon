//! Process-wide observer for validated Nitro heap payload releases.
//!
//! This small crate is separated from the DS services implementation so
//! consumers can register resource cleanup without linking allocator symbols
//! into test-only builds that provide their own allocator fixtures.

use core::ffi::c_void;
use std::sync::{Mutex, OnceLock, PoisonError};

/// Callback invoked immediately before a validated Platinum heap payload is freed.
pub type HeapFreeObserver = unsafe extern "C" fn(*mut c_void);

static HEAP_FREE_OBSERVER: OnceLock<Mutex<Option<HeapFreeObserver>>> = OnceLock::new();

fn observer_slot() -> &'static Mutex<Option<HeapFreeObserver>> {
    HEAP_FREE_OBSERVER.get_or_init(|| Mutex::new(None))
}

/// Registers the process-wide resource cleanup callback.
///
/// Reinstalling the same function is idempotent. A different callback is
/// rejected so resource lifetime ownership cannot be silently replaced.
pub fn register_heap_free_observer(observer: HeapFreeObserver) -> bool {
    let mut slot = observer_slot()
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    match *slot {
        Some(current) => core::ptr::fn_addr_eq(current, observer),
        None => {
            *slot = Some(observer);
            true
        }
    }
}

/// Notifies the registered observer before a valid heap payload is deallocated.
///
/// # Safety
///
/// memory must be a live payload pointer whose allocator metadata was
/// validated by the caller. The caller must free that same payload immediately
/// after this function returns and must not invoke the observer for an invalid,
/// already-freed, or non-heap pointer.
#[allow(unsafe_code)]
pub unsafe fn notify_heap_free_observer(memory: *mut c_void) {
    let observer = *observer_slot()
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if let Some(observer) = observer {
        // SAFETY: guaranteed by the caller's documented allocation contract.
        unsafe { observer(memory) };
    }
}

#[cfg(test)]
#[allow(unsafe_code)]
mod tests {
    use super::{HeapFreeObserver, notify_heap_free_observer, register_heap_free_observer};
    use core::ffi::c_void;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static OBSERVED: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn observe(pointer: *mut c_void) {
        OBSERVED.store(pointer as usize, Ordering::SeqCst);
    }

    #[test]
    fn observer_registration_is_idempotent_and_receives_the_exact_payload() {
        OBSERVED.store(0, Ordering::SeqCst);
        let callback: HeapFreeObserver = observe;
        assert!(register_heap_free_observer(callback));
        assert!(register_heap_free_observer(callback));

        let mut payload = 0_u32;
        let pointer = (&mut payload as *mut u32).cast::<c_void>();
        // SAFETY: payload is live stack storage for the duration of this call.
        unsafe { notify_heap_free_observer(pointer) };
        assert_eq!(OBSERVED.load(Ordering::SeqCst), pointer as usize);
    }
}
