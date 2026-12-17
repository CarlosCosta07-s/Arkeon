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

/// Snapshot de luzes, material e atributos de polígono geridos pela NNS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NnsG3dLightingState {
    /// Quatro vetores de luz em fx16, na ordem X/Y/Z de cada luz.
    pub light_vectors: [[i16; 3]; 4],
    /// Quatro cores de luz em BGR555.
    pub light_colors: [u16; 4],
    /// Cores diffuse, ambient, specular e emission em BGR555.
    pub material_colors: [u16; 4],
    /// Flags use_vertex_color e use_shininess, respectivamente.
    pub material_flags: [bool; 2],
    /// Parâmetros originais: light mask, mode, cull, polygon ID, alpha e misc.
    pub polygon_state: [i32; 6],
    /// Geração do estado global quando o snapshot foi capturado.
    pub generation: u32,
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
        fn Arkeon_NNS_G3dGlbGetLightingState(
            light_vectors: *mut i16,
            light_colors: *mut u16,
            material_colors: *mut u16,
            material_flags: *mut u32,
            polygon_state: *mut i32,
            generation: *mut u32,
        ) -> i32;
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

    pub(super) fn read_lighting() -> super::NnsG3dLightingState {
        let mut light_vectors = [0_i16; 12];
        let mut light_colors = [0_u16; 4];
        let mut material_colors = [0_u16; 4];
        let mut material_flags = [0_u32; 2];
        let mut polygon_state = [0_i32; 6];
        let mut generation = 0_u32;

        // SAFETY: os arrays têm os comprimentos exatos do ABI do snapshot C.
        let status = unsafe {
            Arkeon_NNS_G3dGlbGetLightingState(
                light_vectors.as_mut_ptr(),
                light_colors.as_mut_ptr(),
                material_colors.as_mut_ptr(),
                material_flags.as_mut_ptr(),
                polygon_state.as_mut_ptr(),
                &mut generation,
            )
        };
        assert_eq!(status, 0, "NNS G3D lighting-state read failed");

        let mut vectors = [[0_i16; 3]; 4];
        for index in 0..4 {
            vectors[index].copy_from_slice(&light_vectors[index * 3..index * 3 + 3]);
        }

        super::NnsG3dLightingState {
            light_vectors: vectors,
            light_colors,
            material_colors,
            material_flags: [material_flags[0] != 0, material_flags[1] != 0],
            polygon_state,
            generation,
        }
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


/// Lê um snapshot das quatro luzes, material e atributos do polígono.
#[must_use]
pub fn global_lighting_state() -> NnsG3dLightingState {
    ffi::read_lighting()
}
