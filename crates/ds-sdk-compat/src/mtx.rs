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

/// Matriz 4x4 em ponto fixo 20.12, armazenada em ordem de linhas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct MtxFx44 {
    /// Dezesseis valores contíguos na ordem das linhas do SDK.
    pub elements: [i32; 16],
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

/// Constrói a matriz 3×3 combinando rotações nos eixos X, Y e Z, nessa ordem.
#[must_use]
pub fn mtx_rot33_vec(angles: VecFx32) -> MtxFx33 {
    let mut matrix = MtxFx33 { elements: [0; 9] };
    ffi::rot33_vec(&mut matrix, &angles);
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

/// Constrói a matriz identidade 2x2.
#[must_use]
pub fn mtx_identity22() -> MtxFx22 {
    let mut matrix = MtxFx22 { elements: [0; 4] };
    ffi::identity22(&mut matrix);
    matrix
}

/// Constrói a matriz identidade 3x3.
#[must_use]
pub fn mtx_identity33() -> MtxFx33 {
    let mut matrix = MtxFx33 { elements: [0; 9] };
    ffi::identity33(&mut matrix);
    matrix
}

/// Constrói a matriz identidade afim 4x3.
#[must_use]
pub fn mtx_identity43() -> MtxFx43 {
    let mut matrix = MtxFx43 { elements: [0; 12] };
    ffi::identity43(&mut matrix);
    matrix
}

/// Constrói a matriz identidade 4x4.
#[must_use]
pub fn mtx_identity44() -> MtxFx44 {
    let mut matrix = MtxFx44 { elements: [0; 16] };
    ffi::identity44(&mut matrix);
    matrix
}

/// Constrói uma matriz afim 4x3 de rotação ao redor do eixo X.
#[must_use]
pub fn mtx_rot_x43(sin_value: i32, cos_value: i32) -> MtxFx43 {
    let mut matrix = MtxFx43 { elements: [0; 12] };
    ffi::rot_x43(&mut matrix, sin_value, cos_value);
    matrix
}

/// Copia os três primeiros elementos de cada linha de uma matriz 4x4 para 4x3.
#[must_use]
pub fn mtx_copy44_to43(source: &MtxFx44) -> MtxFx43 {
    let mut matrix = MtxFx43 { elements: [0; 12] };
    ffi::copy44_to43(source, &mut matrix);
    matrix
}

#[allow(unsafe_code)]
mod ffi {
    use super::{MtxFx22, MtxFx33, MtxFx43, MtxFx44, VecFx32};

    unsafe extern "C" {
        fn MTX_Rot22_(destination: *mut MtxFx22, sin_value: i32, cos_value: i32);
        fn MTX_RotX33_(destination: *mut MtxFx33, sin_value: i32, cos_value: i32);
        fn MTX_RotY33_(destination: *mut MtxFx33, sin_value: i32, cos_value: i32);
        fn MTX_RotZ33_(destination: *mut MtxFx33, sin_value: i32, cos_value: i32);
        fn MTX_Rot33Vec(destination: *mut MtxFx33, angles: *mut VecFx32);
        fn MTX_RotY43_(destination: *mut MtxFx43, sin_value: i32, cos_value: i32);
        fn MTX_Scale43_(destination: *mut MtxFx43, x: i32, y: i32, z: i32);
        fn MTX_Identity22_(destination: *mut MtxFx22);
        fn MTX_Identity33_(destination: *mut MtxFx33);
        fn MTX_Identity43_(destination: *mut MtxFx43);
        fn MTX_Identity44_(destination: *mut MtxFx44);
        fn MTX_RotX43_(destination: *mut MtxFx43, sin_value: i32, cos_value: i32);
        fn MTX_Copy44To43_(source: *const MtxFx44, destination: *mut MtxFx43);
    }

    pub(super) fn identity22(destination: &mut MtxFx22) {
        // SAFETY: destination possui layout repr(C) com quatro fx32 contíguos.
        unsafe { MTX_Identity22_(destination) }
    }

    pub(super) fn identity33(destination: &mut MtxFx33) {
        // SAFETY: destination possui layout repr(C) com nove fx32 contíguos.
        unsafe { MTX_Identity33_(destination) }
    }

    pub(super) fn identity43(destination: &mut MtxFx43) {
        // SAFETY: destination possui layout repr(C) com doze fx32 contíguos.
        unsafe { MTX_Identity43_(destination) }
    }

    pub(super) fn identity44(destination: &mut MtxFx44) {
        // SAFETY: destination possui layout repr(C) com dezesseis fx32 contíguos.
        unsafe { MTX_Identity44_(destination) }
    }

    pub(super) fn rot_x43(destination: &mut MtxFx43, sin_value: i32, cos_value: i32) {
        // SAFETY: destination possui layout repr(C) com doze fx32 contíguos.
        unsafe { MTX_RotX43_(destination, sin_value, cos_value) }
    }

    pub(super) fn copy44_to43(source: &MtxFx44, destination: &mut MtxFx43) {
        // SAFETY: os tipos possuem matrizes fx32 contíguas nos tamanhos declarados.
        unsafe { MTX_Copy44To43_(source, destination) }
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

    pub(super) fn rot33_vec(destination: &mut MtxFx33, angles: &VecFx32) {
        // SAFETY: ambos os tipos têm layout repr(C) e a função não retém os ponteiros.
        unsafe { MTX_Rot33Vec(destination, angles as *const VecFx32 as *mut VecFx32) }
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
    use super::{
        MtxFx44, mtx_copy44_to43, mtx_identity22, mtx_identity33, mtx_identity43, mtx_identity44,
        mtx_rot33_vec, mtx_rot_x33, mtx_rot_x43, mtx_rot_y33, mtx_rot_y43, mtx_rot_z33,
        mtx_rot22, mtx_scale43,
    };
    use crate::{VecFx32, fx_cos_idx, fx_mul, fx_sin_idx};

    fn multiply(left: super::MtxFx33, right: super::MtxFx33) -> super::MtxFx33 {
        let mut elements = [0_i32; 9];
        for row in 0..3 {
            for column in 0..3 {
                let p0 = fx_mul(left.elements[row * 3], right.elements[column]);
                let p1 = fx_mul(left.elements[row * 3 + 1], right.elements[3 + column]);
                let p2 = fx_mul(left.elements[row * 3 + 2], right.elements[6 + column]);
                elements[row * 3 + column] = p0.wrapping_add(p1).wrapping_add(p2);
            }
        }
        super::MtxFx33 { elements }
    }

    #[test]
    fn rotation_vector_composes_x_then_y_then_z() {
        assert_eq!(mtx_rot33_vec(VecFx32::default()), mtx_identity33());

        let angles = VecFx32 {
            x: 0x2000,
            y: 0x4000,
            z: 0x6000,
        };
        let x = mtx_rot_x33(
            i32::from(fx_sin_idx(angles.x as u16)),
            i32::from(fx_cos_idx(angles.x as u16)),
        );
        let y = mtx_rot_y33(
            i32::from(fx_sin_idx(angles.y as u16)),
            i32::from(fx_cos_idx(angles.y as u16)),
        );
        let z = mtx_rot_z33(
            i32::from(fx_sin_idx(angles.z as u16)),
            i32::from(fx_cos_idx(angles.z as u16)),
        );

        assert_eq!(mtx_rot33_vec(angles), multiply(multiply(x, y), z));
    }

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
    fn identity_matrices_use_the_sdk_diagonal_positions() {
        assert_eq!(mtx_identity22().elements, [ONE, 0, 0, ONE]);
        assert_eq!(mtx_identity33().elements, [ONE, 0, 0, 0, ONE, 0, 0, 0, ONE]);
        assert_eq!(
            mtx_identity43().elements,
            [ONE, 0, 0, 0, ONE, 0, 0, 0, ONE, 0, 0, 0]
        );
        assert_eq!(
            mtx_identity44().elements,
            [ONE, 0, 0, 0, 0, ONE, 0, 0, 0, 0, ONE, 0, 0, 0, 0, ONE]
        );
    }

    #[test]
    fn rotation_x43_has_zero_translation() {
        assert_eq!(
            mtx_rot_x43(0x200, 0x300).elements,
            [ONE, 0, 0, 0, 0x300, 0x200, 0, -0x200, 0x300, 0, 0, 0]
        );
    }

    #[test]
    fn copy44_to43_drops_the_fourth_element_of_each_row() {
        let source = MtxFx44 {
            elements: [1, 2, 3, 99, 4, 5, 6, 99, 7, 8, 9, 99, 10, 11, 12, 99],
        };
        assert_eq!(
            mtx_copy44_to43(&source).elements,
            [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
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
