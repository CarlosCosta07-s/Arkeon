//! Lookups de seno/cosseno fx16 do SDK Nintendo DS.
//!
//! O ângulo é binário de 16 bits: 65536 unidades formam uma volta completa.
//! O resultado é fx16 em 4.12, com um valor de 4096 representando 1.0.

/// Retorna seno em fx16 para um ângulo binário de 16 bits.
#[must_use]
pub fn fx_sin_idx(angle: u16) -> i16 {
    ffi::sin_idx(angle)
}

/// Retorna cosseno em fx16 para um ângulo binário de 16 bits.
#[must_use]
pub fn fx_cos_idx(angle: u16) -> i16 {
    ffi::cos_idx(angle)
}

#[allow(unsafe_code)]
mod ffi {
    unsafe extern "C" {
        fn FX_SinIdx(angle: i32) -> i16;
        fn FX_CosIdx(angle: i32) -> i16;
    }

    pub(super) fn sin_idx(angle: u16) -> i16 {
        // SAFETY: u16 sempre satisfaz o intervalo aceito pelo SDK, 0..=65535.
        unsafe { FX_SinIdx(i32::from(angle)) }
    }

    pub(super) fn cos_idx(angle: u16) -> i16 {
        // SAFETY: u16 sempre satisfaz o intervalo aceito pelo SDK, 0..=65535.
        unsafe { FX_CosIdx(i32::from(angle)) }
    }
}

#[cfg(test)]
mod tests {
    use super::{fx_cos_idx, fx_sin_idx};

    #[test]
    fn sine_matches_sdk_quarter_turn_checkpoints() {
        assert_eq!(fx_sin_idx(0x0000), 0);
        assert_eq!(fx_sin_idx(0x2000), 2896);
        assert_eq!(fx_sin_idx(0x4000), 4096);
        assert_eq!(fx_sin_idx(0x8000), 0);
        assert_eq!(fx_sin_idx(0xC000), -4096);
    }

    #[test]
    fn cosine_matches_sdk_quarter_turn_checkpoints() {
        assert_eq!(fx_cos_idx(0x0000), 4096);
        assert_eq!(fx_cos_idx(0x4000), 0);
        assert_eq!(fx_cos_idx(0x8000), -4096);
        assert_eq!(fx_cos_idx(0xC000), 0);
    }

    #[test]
    fn low_four_angle_bits_select_the_same_table_entry() {
        for angle in [0x0000, 0x0120, 0x2000, 0x7FFF, 0xFFFF] {
            let base = angle & 0xFFF0;
            assert_eq!(fx_sin_idx(angle), fx_sin_idx(base));
            assert_eq!(fx_cos_idx(angle), fx_cos_idx(base));
        }
    }
}
