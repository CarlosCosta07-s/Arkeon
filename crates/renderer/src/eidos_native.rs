//! Adaptadores entre as primitivas nativas do Eidos e os tipos Rust do renderer.
//!
//! A camada não substitui ainda o renderer Rust: fornece uma referência executável
//! para conferir contratos de matriz e formatos de textura lado a lado.

use crate::g3d::G3dMatrix4;

pub use arkeon_eidos_native::{
    EidosClipVertex, EidosGxFrame, EidosModelShape, EidosNativeError, EidosNsbmdModel,
    EidosRgbaImage, decode_texture_rgba,
    rasterize_solid_triangle, render_gx_display_list,
};

/// Constrói a identidade 4x4 do Eidos como uma matriz do renderer Rust.
#[must_use]
pub fn identity_matrix() -> G3dMatrix4 {
    let elements = arkeon_eidos_native::matrix_identity().elements;
    G3dMatrix4::from_rows([
        [elements[0], elements[1], elements[2], elements[3]],
        [elements[4], elements[5], elements[6], elements[7]],
        [elements[8], elements[9], elements[10], elements[11]],
        [elements[12], elements[13], elements[14], elements[15]],
    ])
}

#[cfg(test)]
mod tests {
    use crate::g3d::G3dMatrix4;
    use crate::g3d_texture::GxTextureFormat;

    use super::identity_matrix;

    #[test]
    fn eidos_matrix_identity_matches_rust_renderer_layout() {
        assert_eq!(identity_matrix(), G3dMatrix4::identity());
    }

    #[test]
    fn eidos_and_rust_texture_layouts_match_for_ds_formats() {
        for raw_format in 1_u8..=7 {
            let format = GxTextureFormat::from_raw(raw_format).expect("valid DS format");
            let native = arkeon_eidos_native::texture_byte_size(u32::from(raw_format), 8, 8)
                .expect("Eidos accepts 8x8 texture");
            assert_eq!(format.data_size(8, 8), Some(native));
        }
    }
}
