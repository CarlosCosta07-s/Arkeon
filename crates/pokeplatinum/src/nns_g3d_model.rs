//! Lifetime bridge for Eidos-backed NNS model resources.

use core::ffi::c_void;

/// Installs the cleanup callback used by the Nitro heap before freeing a
/// resource allocation that owns an Eidos model sidecar.
#[allow(unsafe_code)]
unsafe extern "C" fn nns_model_heap_free_observer(resource: *mut c_void) {
    unsafe extern "C" {
        fn Arkeon_NNS_G3dResourceFreed(resource: *mut c_void);
    }
    // SAFETY: PlatinumHeap invokes this observer only after validating that
    // the resource is live and immediately before its backing is freed.
    unsafe { Arkeon_NNS_G3dResourceFreed(resource) };
}

/// Registers the Eidos resource cleanup observer with the shared Nitro heap.
#[unsafe(no_mangle)]
pub extern "C" fn Arkeon_NNS_G3dEnsureHeapFreeObserver() -> i32 {
    // Keep the eidos-native C archive in the link closure of the C NNS adapter.
    if !arkeon_eidos_native::ensure_native_linked() {
        return -1;
    }
    if arkeon_ds_services::platinum_heap_ffi::register_heap_free_observer(
        nns_model_heap_free_observer,
    ) {
        0
    } else {
        -1
    }
}
