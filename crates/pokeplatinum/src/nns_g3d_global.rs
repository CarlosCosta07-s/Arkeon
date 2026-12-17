//! Estado global NitroSystem G3D mantido pelas APIs NNS usadas pela câmera Platinum.

/// Tipo de projeção atualmente armazenado pelo NNS G3D global state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum NnsG3dProjection {
    /// Nenhuma projeção foi definida nesta sessão.
    None = 0,
    /// Projeção perspectiva.
    Perspective = 1,
    /// Projeção ortográfica.
    Orthographic = 2,
}

/// Snapshot das matrizes e dos vetores de câmera geridos pelo NitroSystem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NnsG3dGlobalState {
    /// Matriz de view 4×4 fx32, armazenada em row-major.
    pub view_matrix: [i32; 16],
    /// Matriz de projeção 4×4 fx32, armazenada em row-major.
    pub projection_matrix: [i32; 16],
    /// Posição de câmera em fx32 20.12.
    pub camera_position: [i32; 3],
    /// Vetor up de câmera em fx32 20.12.
    pub camera_up: [i32; 3],
    /// Alvo da câmera em fx32 20.12.
    pub camera_target: [i32; 3],
    /// Tipo de projeção salvo pela última chamada NNS.
    pub projection_kind: NnsG3dProjection,
    /// Geração que aumenta a cada atualização/reset do estado.
    pub generation: u32,
}

#[allow(unsafe_code)]
mod ffi {
    unsafe extern "C" {
        fn Arkeon_NNS_G3dGlbReset();
        fn Arkeon_NNS_G3dGlbGetState(
            view_matrix: *mut i32,
            projection_matrix: *mut i32,
            camera_position: *mut i32,
            camera_up: *mut i32,
            camera_target: *mut i32,
            projection_kind: *mut u32,
            generation: *mut u32,
        ) -> i32;
    }

    pub(super) fn reset() {
        // SAFETY: o reset modifica apenas o estado global do adaptador NNS G3D.
        unsafe { Arkeon_NNS_G3dGlbReset() };
    }

    pub(super) fn read() -> super::NnsG3dGlobalState {
        let mut view_matrix = [0_i32; 16];
        let mut projection_matrix = [0_i32; 16];
        let mut camera_position = [0_i32; 3];
        let mut camera_up = [0_i32; 3];
        let mut camera_target = [0_i32; 3];
        let mut projection_kind = 0_u32;
        let mut generation = 0_u32;

        // SAFETY: todos os buffers são arrays válidos com os comprimentos do ABI C.
        let status = unsafe {
            Arkeon_NNS_G3dGlbGetState(
                view_matrix.as_mut_ptr(),
                projection_matrix.as_mut_ptr(),
                camera_position.as_mut_ptr(),
                camera_up.as_mut_ptr(),
                camera_target.as_mut_ptr(),
                &mut projection_kind,
                &mut generation,
            )
        };
        assert_eq!(status, 0, "NNS G3D global-state read failed");
        let projection_kind = match projection_kind {
            1 => super::NnsG3dProjection::Perspective,
            2 => super::NnsG3dProjection::Orthographic,
            _ => super::NnsG3dProjection::None,
        };

        super::NnsG3dGlobalState {
            view_matrix,
            projection_matrix,
            camera_position,
            camera_up,
            camera_target,
            projection_kind,
            generation,
        }
    }
}

/// Restaura as matrizes de view/projeção para identidade no reset da sessão.
pub fn reset_global_state() {
    ffi::reset();
}

/// Lê um snapshot coerente do estado global de câmera e projeção mantido pela NNS.
#[must_use]
pub fn global_state() -> NnsG3dGlobalState {
    ffi::read()
}
