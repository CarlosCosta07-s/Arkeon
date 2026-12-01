//! Multiplicação fx32 20.12 compatível com o fallback host do NitroSDK.

/// Multiplica dois valores fx32 usando arredondamento e redução de 32 bits do SDK.
///
/// O cálculo usa um intermediário de 64 bits, soma 0x800 antes do deslocamento
/// de 12 bits e mantém os 32 bits inferiores do resultado, como FX32_CAST.
#[must_use]
pub fn fx_mul(left: i32, right: i32) -> i32 {
    ffi::mul(left, right)
}

#[allow(unsafe_code)]
mod ffi {
    unsafe extern "C" {
        fn FX_MulFunc(left: i32, right: i32) -> i32;
    }

    pub(super) fn mul(left: i32, right: i32) -> i32 {
        // SAFETY: a função recebe dois inteiros de largura fixa e não retém ponteiros.
        unsafe { FX_MulFunc(left, right) }
    }
}

#[cfg(test)]
mod tests {
    use super::fx_mul;

    fn reference(left: i32, right: i32) -> i32 {
        let rounded = i64::from(left) * i64::from(right) + 0x800;
        let shifted = if rounded >= 0 {
            rounded / 4096
        } else {
            -(((-rounded) + 4095) / 4096)
        };
        shifted as i32
    }

    #[test]
    fn fixed_point_multiply_preserves_one_and_fractional_values() {
        assert_eq!(fx_mul(0x1000, 0x1000), 0x1000);
        assert_eq!(fx_mul(0x0800, 0x0800), 0x0400);
        assert_eq!(fx_mul(0x1800, 0x0800), 0x0C00);
    }

    #[test]
    fn rounding_matches_sdk_bias_for_negative_products() {
        assert_eq!(fx_mul(-1, 2048), 0);
        assert_eq!(fx_mul(-1, 2049), -1);
        assert_eq!(fx_mul(-0x0800, 0x1000), -0x0800);
        assert_eq!(fx_mul(-0x1000, 0x1000), -0x1000);
    }

    #[test]
    fn overflow_keeps_the_low_32_result_bits() {
        for (left, right) in [
            (i32::MAX, i32::MAX),
            (i32::MIN, i32::MAX),
            (i32::MIN, i32::MIN),
            (i32::MAX, -0x1000),
        ] {
            assert_eq!(fx_mul(left, right), reference(left, right));
        }
    }

    #[test]
    fn multiplication_matches_reference_over_edge_values() {
        let values = [
            i32::MIN,
            i32::MIN + 1,
            -0x2001,
            -0x1800,
            -0x1000,
            -0x0801,
            -1,
            0,
            1,
            0x07FF,
            0x0800,
            0x1000,
            0x1800,
            0x2001,
            i32::MAX,
        ];
        for left in values {
            for right in values {
                assert_eq!(fx_mul(left, right), reference(left, right));
            }
        }
    }
}
