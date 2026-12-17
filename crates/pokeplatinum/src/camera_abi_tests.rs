//! ABI checks for the original Platinum camera data API.

use std::sync::Mutex;

static CAMERA_NNS_TEST_LOCK: Mutex<()> = Mutex::new(());

#[allow(unsafe_code)]
unsafe extern "C" {
    fn Arkeon_Pokeplatinum_CameraAbiProbe() -> i32;
    fn Arkeon_Pokeplatinum_CameraResetProbe() -> i32;
    fn Arkeon_Pokeplatinum_NnsG3dAbiProbe() -> i32;
}

#[test]
fn original_camera_data_api_obeys_host_c_abi() {
    // SAFETY: the probe uses stack-owned Camera/VecFx32 values and calls only
    // original data/accessor operations; it does not bind a guest or renderer.
    let status = unsafe { Arkeon_Pokeplatinum_CameraAbiProbe() };
    assert_eq!(status, 0, "camera C ABI probe failed at stage {status}");
}

#[test]
fn original_camera_globals_return_to_power_on_state() {
    let _guard = CAMERA_NNS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // SAFETY: the C probe uses a stack-owned Camera and resets only camera
    // module globals. It does not access guest memory or an active renderer.
    let status = unsafe { Arkeon_Pokeplatinum_CameraResetProbe() };
    assert_eq!(status, 0, "camera reset probe failed at stage {status}");
}


#[test]
fn original_nns_g3d_camera_and_projection_apis_update_global_state() {
    let _guard = CAMERA_NNS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // SAFETY: the C probe uses stack-owned vectors and the NNS host global-state
    // API; it does not access guest pointers or hardware MMIO.
    let status = unsafe { Arkeon_Pokeplatinum_NnsG3dAbiProbe() };
    assert_eq!(status, 0, "NNS G3D ABI probe failed at stage {status}");

    let state = crate::nns_g3d_global::global_state();
    assert_eq!(
        state.projection_kind,
        crate::nns_g3d_global::NnsG3dProjection::Orthographic
    );
    assert_eq!(state.projection_matrix[0], 1 << 12);
    assert_eq!(state.projection_matrix[5], 1 << 12);
    assert_eq!(state.view_matrix[14], -2 * (1 << 12));
}
