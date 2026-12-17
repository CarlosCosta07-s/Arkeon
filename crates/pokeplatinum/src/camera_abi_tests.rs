//! ABI checks for the original Platinum camera data API.

#[allow(unsafe_code)]
unsafe extern "C" {
    fn Arkeon_Pokeplatinum_CameraAbiProbe() -> i32;
    fn Arkeon_Pokeplatinum_CameraResetProbe() -> i32;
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
    // SAFETY: the C probe uses a stack-owned Camera and resets only camera
    // module globals. It does not access guest memory or an active renderer.
    let status = unsafe { Arkeon_Pokeplatinum_CameraResetProbe() };
    assert_eq!(status, 0, "camera reset probe failed at stage {status}");
}
