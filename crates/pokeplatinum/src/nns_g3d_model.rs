//! Lifetime bridge for Eidos-backed NNS model resources.

use core::ffi::c_void;

/// Installs the cleanup callback used by the Nitro heap before freeing a
/// resource allocation that owns an Eidos model sidecar.
#[allow(unsafe_code)]
unsafe extern "C" fn nns_model_heap_free_observer(resource: *mut c_void) {
    unsafe extern "C" {
        fn Arkeon_NNS_G3dResourceFreed(resource: *mut c_void);
        fn Arkeon_NNS_G2dResourceFreed(resource: *mut c_void);
    }
    // SAFETY: PlatinumHeap invokes this observer only after validating that
    // the resource is live and immediately before its backing is freed.
    unsafe {
        Arkeon_NNS_G3dResourceFreed(resource);
        Arkeon_NNS_G2dResourceFreed(resource);
    }
}

/// Registers the Eidos resource cleanup observer with the shared Nitro heap.
#[unsafe(no_mangle)]
pub extern "C" fn Arkeon_NNS_G3dEnsureHeapFreeObserver() -> i32 {
    // Keep the eidos-native C archive in the link closure of the C NNS adapter.
    if !arkeon_eidos_native::ensure_native_linked() {
        return -1;
    }
    if arkeon_heap_observer::register_heap_free_observer(nns_model_heap_free_observer) {
        0
    } else {
        -1
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn easy3d_texture_and_palette_keys_release_cleanly() {
        unsafe extern "C" {
            fn Arkeon_NNS_G3dTextureKeyReleaseProbe() -> i32;
        }
        // SAFETY: the C probe uses only a stack-local synthetic TEX0 record.
        let result = unsafe { Arkeon_NNS_G3dTextureKeyReleaseProbe() };
        assert_eq!(result, 0, "Easy3D texture-key release probe stage {result}");
    }

    #[test]
    fn bta_fixed_point_texture_matrix_supports_maya_and_max_modes() {
        unsafe extern "C" {
            fn Arkeon_NNS_G3dMaterialTextureMatrixProbe() -> i32;
        }
        // SAFETY: the probe uses only stack-local synthetic material/sample data.
        let result = unsafe { Arkeon_NNS_G3dMaterialTextureMatrixProbe() };
        assert_eq!(result, 0, "BTA texture-matrix probe stage {result}");
    }
}
