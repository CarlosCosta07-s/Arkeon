//! Matrizes de ponto fixo compatíveis com as primitivas genéricas MTX do NitroSDK.
//!
//! Os símbolos C vieram de funções genéricas de construção de matrizes do
//! Eidos, licenciadas sob MIT. Os tipos correspondem ao layout contíguo
//! utilizado pelo SDK Nintendo DS: 2x2, 3x3 e 4x3 valores fx32 (20.12).

/// Matriz 2x2 em ponto fixo 20.12, armazenada em ordem de linhas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct MtxFx22 {
    /// Valores contíguos na ordem dos elementos da matriz.
    pub elements: [i32; 4],
}

/// Matriz 3x3 em ponto fixo 20.12, armazenada em ordem de linhas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct MtxFx33 {
    /// Nove valores contíguos na ordem das linhas do SDK.
    pub elements: [i32; 9],
}

/// Matriz afim 4x3 em ponto fixo 20.12, armazenada em ordem de linhas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct MtxFx43 {
    /// Doze valores contíguos na ordem das linhas do SDK.
    pub elements: [i32; 12],
}

/// Constrói uma matriz de rotação 2x2 a partir de seno e cosseno fx32.
#[must_use]
pub fn mtx_rot22(sin_value: i32, cos_value: i32) -> MtxFx22 {
    let mut matrix = MtxFx22 { elements: [0; 4] };
    ffi::rot22(&mut matrix, sin_value, cos_value);
    matrix
}

/// Constrói uma matriz de rotação ao redor do eixo X (3x3).
#[must_use]
pub fn mtx_rot_x33(sin_value: i32, cos_value: i32) -> MtxFx33 {
    let mut matrix = MtxFx33 { elements: [0; 9] };
    ffi::rot_x33(&mut matrix, sin_value, cos_value);
    matrix
}

/// Constrói uma matriz de rotação ao redor do eixo Y (3x3).
#[must_use]
pub fn mtx_rot_y33(sin_value: i32, cos_value: i32) -> MtxFx33 {
    let mut matrix = MtxFx33 { elements: [0; 9] };
    ffi::rot_y33(&mut matrix, sin_value, cos_value);
    matrix
}

/// Constrói uma matriz de rotação ao redor do eixo Z (3x3).
#[must_use]
pub fn mtx_rot_z33(sin_value: i32, cos_value: i32) -> MtxFx33 {
    let mut matrix = MtxFx33 { elements: [0; 9] };
    ffi::rot_z33(&mut matrix, sin_value, cos_value);
    matrix
}

/// Constrói uma matriz afim 4x3 de rotação ao redor do eixo Y.
#[must_use]
pub fn mtx_rot_y43(sin_value: i32, cos_value: i32) -> MtxFx43 {
    let mut matrix = MtxFx43 { elements: [0; 12] };
    ffi::rot_y43(&mut matrix, sin_value, cos_value);
    matrix
}

/// Constrói uma matriz afim 4x3 de escala nos eixos X, Y e Z.
#[must_use]
pub fn mtx_scale43(x: i32, y: i32, z: i32) -> MtxFx43 {
    let mut matrix = MtxFx43 { elements: [0; 12] };
    ffi::scale43(&mut matrix, x, y, z);
    matrix
}

#[allow(unsafe_code)]
mod ffi {
    use super::{MtxFx22, MtxFx33, MtxFx43};

    unsafe extern "C" {
        fn MTX_Rot22_(destination: *mut MtxFx22, sin_value: i32, cos_value: i32);
        fn MTX_RotX33_(destination: *mut MtxFx33, sin_value: i32, cos_value: i32);
        fn MTX_RotY33_(destination: *mut MtxFx33, sin_value: i32, cos_value: i32);
        fn MTX_RotZ33_(destination: *mut MtxFx33, sin_value: i32, cos_value: i32);
        fn MTX_RotY43_(destination: *mut MtxFx43, sin_value: i32, cos_value: i32);
        fn MTX_Scale43_(destination: *mut MtxFx43, x: i32, y: i32, z: i32);
    }

    pub(super) fn rot22(destination: &mut MtxFx22, sin_value: i32, cos_value: i32) {
        // SAFETY: destination possui layout repr(C) com quatro fx32 contíguos.
        unsafe { MTX_Rot22_(destination, sin_value, cos_value) }
    }

    pub(super) fn rot_x33(destination: &mut MtxFx33, sin_value: i32, cos_value: i32) {
        // SAFETY: destination possui layout repr(C) com nove fx32 contíguos.
        unsafe { MTX_RotX33_(destination, sin_value, cos_value) }
    }

    pub(super) fn rot_y33(destination: &mut MtxFx33, sin_value: i32, cos_value: i32) {
        // SAFETY: destination possui layout repr(C) com nove fx32 contíguos.
        unsafe { MTX_RotY33_(destination, sin_value, cos_value) }
    }

    pub(super) fn rot_z33(destination: &mut MtxFx33, sin_value: i32, cos_value: i32) {
        // SAFETY: destination possui layout repr(C) com nove fx32 contíguos.
        unsafe { MTX_RotZ33_(destination, sin_value, cos_value) }
    }

    pub(super) fn rot_y43(destination: &mut MtxFx43, sin_value: i32, cos_value: i32) {
        // SAFETY: destination possui layout repr(C) com doze fx32 contíguos.
        unsafe { MTX_RotY43_(destination, sin_value, cos_value) }
    }

    pub(super) fn scale43(destination: &mut MtxFx43, x: i32, y: i32, z: i32) {
        // SAFETY: destination possui layout repr(C) com doze fx32 contíguos.
        unsafe { MTX_Scale43_(destination, x, y, z) }
    }
}

#[cfg(test)]
mod tests {
    use super::{mtx_rot22, mtx_rot_x33, mtx_rot_y33, mtx_rot_y43, mtx_rot_z33, mtx_scale43};

    const ONE: i32 = 0x1000;

    #[test]
    fn rotation_22_writes_the_sdk_row_order() {
        assert_eq!(mtx_rot22(ONE, 0).elements, [0, ONE, -ONE, 0]);
    }

    #[test]
    fn rotation_22_preserves_wrapping_negation() {
        let matrix = mtx_rot22(i32::MIN, 123);
        assert_eq!(matrix.elements, [123, i32::MIN, i32::MIN, 123]);
    }

    #[test]
    fn rotation_x33_has_expected_fixed_point_layout() {
        assert_eq!(
            mtx_rot_x33(0x200, 0x300).elements,
            [ONE, 0, 0, 0, 0x300, 0x200, 0, -0x200, 0x300]
        );
    }

    #[test]
    fn rotation_y33_has_expected_fixed_point_layout() {
        assert_eq!(
            mtx_rot_y33(0x200, 0x300).elements,
            [0x300, 0, -0x200, 0, ONE, 0, 0x200, 0, 0x300]
        );
    }

    #[test]
    fn rotation_z33_has_expected_fixed_point_layout() {
        assert_eq!(
            mtx_rot_z33(0x200, 0x300).elements,
            [0x300, 0x200, 0, -0x200, 0x300, 0, 0, 0, ONE]
        );
    }

    #[test]
    fn rotation_y43_has_zero_translation() {
        assert_eq!(
            mtx_rot_y43(0x200, 0x300).elements,
            [0x300, 0, -0x200, 0, ONE, 0, 0x200, 0, 0x300, 0, 0, 0]
        );
    }

    #[test]
    fn scale43_changes_only_the_diagonal() {
        assert_eq!(
            mtx_scale43(0x1000, 0x2000, 0x3000).elements,
            [0x1000, 0, 0, 0, 0x2000, 0, 0, 0, 0x3000, 0, 0, 0]
        );
    }
}
