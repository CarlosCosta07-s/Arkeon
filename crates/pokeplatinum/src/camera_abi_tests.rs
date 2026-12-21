//! ABI checks for the original Platinum camera data API.

use std::sync::Mutex;

static CAMERA_NNS_TEST_LOCK: Mutex<()> = Mutex::new(());

#[allow(unsafe_code)]
unsafe extern "C" {
    fn Arkeon_Pokeplatinum_CameraAbiProbe() -> i32;
    fn Arkeon_Pokeplatinum_CameraResetProbe() -> i32;
    fn Arkeon_Pokeplatinum_NnsG3dAbiProbe() -> i32;
    fn Arkeon_Pokeplatinum_NnsG3dMatrixSendDlProbe() -> i32;
    fn Arkeon_Pokeplatinum_NnsG3dModelRejectProbe() -> i32;
    fn Arkeon_Pokeplatinum_NnsG3dTextureMetadataProbe() -> i32;
    fn Arkeon_Pokeplatinum_NnsG3dStandaloneTextureProbe() -> i32;
    fn Arkeon_Pokeplatinum_NnsG3dBillboardProbe() -> i32;
    fn Arkeon_NNS_G3dInitProbe() -> i32;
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

#[test]
fn original_nns_g3d_lighting_and_material_apis_preserve_parameters() {
    let _guard = CAMERA_NNS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // SAFETY: the test probe writes only NNS process-global scene state and
    // reads it back through fixed-size stack buffers.
    let status = unsafe { Arkeon_Pokeplatinum_NnsG3dAbiProbe() };
    assert_eq!(
        status, 0,
        "NNS G3D lighting ABI probe failed at stage {status}"
    );

    let lighting = crate::nns_g3d_global::global_lighting_state();
    assert_eq!(lighting.light_vectors[1], [0x0100, -0x0200, 0x0300]);
    assert_eq!(lighting.light_colors[1], 1 | (2 << 5) | (3 << 10));
    assert_eq!(lighting.material_flags, [true, true]);
    assert_eq!(lighting.polygon_state, [0x0B, 0, 2, 13, 31, 1 << 15]);
}

#[test]
fn original_nns_g3d_model_matrices_and_send_dl_preserve_gx_order() {
    let _guard = CAMERA_NNS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // SAFETY: the C probe uses synthetic stack data, an in-process capture sink,
    // and only the NNS host adapter. It does not dereference guest addresses.
    let status = unsafe { Arkeon_Pokeplatinum_NnsG3dMatrixSendDlProbe() };
    assert_eq!(
        status, 0,
        "NNS G3D model-matrix/SendDL probe failed at stage {status}"
    );

    // The C probe must leave its temporary base transform reset to identity.
    let state = crate::nns_g3d_global::global_state();
    assert_eq!(
        state.base_rotation,
        [1 << 12, 0, 0, 0, 1 << 12, 0, 0, 0, 1 << 12]
    );
    assert_eq!(state.base_translation, [0; 3]);
    assert_eq!(state.base_scale, [1 << 12; 3]);
}

#[test]
fn original_nns_g3d_model_adapter_rejects_invalid_resources_safely() {
    let _guard = CAMERA_NNS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // SAFETY: the C probe uses an aligned stack-owned invalid resource blob,
    // verifies null/invalid model handles, and resets its process sidecar list.
    // The adapter must reject the header before registering a live model.
    let status = unsafe { Arkeon_Pokeplatinum_NnsG3dModelRejectProbe() };
    assert_eq!(
        status, 0,
        "NNS G3D model rejection probe failed at stage {status}"
    );
}

#[test]
fn nns_tex0_required_sizes_and_key_setters_match_nitro_layout() {
    let _guard = CAMERA_NNS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // SAFETY: the C probe uses one zero-initialized stack TEX0 structure and
    // only calls bounded scalar getters/setters on that live structure.
    let status = unsafe { Arkeon_Pokeplatinum_NnsG3dTextureMetadataProbe() };
    assert_eq!(
        status, 0,
        "NNS TEX0 metadata probe failed at stage {status}"
    );
}

#[test]
fn nns_g3d_get_tex_accepts_standalone_btx0_resources() {
    let _guard = CAMERA_NNS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // SAFETY: the probe creates a bounded stack-owned BTX0/TEX0 blob and
    // exercises the standalone resource path without registering model state.
    let status = unsafe { Arkeon_Pokeplatinum_NnsG3dStandaloneTextureProbe() };
    assert_eq!(
        status, 0,
        "NNS standalone BTX0 texture probe failed at stage {status}"
    );
}

#[test]
fn nns_g3d_billboards_follow_camera_and_global_base_transform() {
    let _guard = CAMERA_NNS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // SAFETY: this probe uses only synthetic stack matrices and fixed-point math.
    let status = unsafe { Arkeon_Pokeplatinum_NnsG3dBillboardProbe() };
    assert_eq!(
        status, 0,
        "NNS G3D billboard probe failed at stage {status}"
    );
}

#[test]
fn nns_g3d_init_restores_global_camera_and_base_state() {
    let _guard = CAMERA_NNS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // SAFETY: the C probe mutates only process-local NNS G3D camera/projection
    // state and verifies the resulting default snapshot; it uses no guest pointers.
    let status = unsafe { Arkeon_NNS_G3dInitProbe() };
    assert_eq!(status, 0, "NNS G3D init probe failed at stage {status}");
}
