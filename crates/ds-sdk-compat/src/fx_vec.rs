//! Pure NitroSDK-compatible fixed-point vector helpers.

/// Nitro 20.12 three-dimensional vector.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct VecFx32 {
    /// X component in signed 20.12 fixed point.
    pub x: i32,
    /// Y component in signed 20.12 fixed point.
    pub y: i32,
    /// Z component in signed 20.12 fixed point.
    pub z: i32,
}

#[allow(unsafe_code)]
mod ffi {
    use super::VecFx32;

    unsafe extern "C" {
        fn VEC_Add(a: *const VecFx32, b: *const VecFx32, out: *mut VecFx32);
        fn VEC_Subtract(a: *const VecFx32, b: *const VecFx32, out: *mut VecFx32);
        fn VEC_Mag(vector: *const VecFx32) -> i32;
        fn VEC_Normalize(source: *const VecFx32, destination: *mut VecFx32);
        fn VEC_AngleBetween(a: *const VecFx32, b: *const VecFx32) -> i32;
    }

    pub(super) fn add(a: &VecFx32, b: &VecFx32) -> VecFx32 {
        let mut out = VecFx32::default();
        // SAFETY: all pointers refer to valid repr(C) VecFx32 values.
        unsafe { VEC_Add(a, b, &mut out) };
        out
    }

    pub(super) fn subtract(a: &VecFx32, b: &VecFx32) -> VecFx32 {
        let mut out = VecFx32::default();
        // SAFETY: all pointers refer to valid repr(C) VecFx32 values.
        unsafe { VEC_Subtract(a, b, &mut out) };
        out
    }

    pub(super) fn magnitude(vector: &VecFx32) -> i32 {
        // SAFETY: vector is a valid repr(C) value.
        unsafe { VEC_Mag(vector) }
    }

    pub(super) fn normalize(vector: &VecFx32) -> VecFx32 {
        let mut out = VecFx32::default();
        // SAFETY: both pointers refer to valid repr(C) VecFx32 values.
        unsafe { VEC_Normalize(vector, &mut out) };
        out
    }

    pub(super) fn angle_between(a: &VecFx32, b: &VecFx32) -> u16 {
        // SAFETY: both pointers refer to valid repr(C) VecFx32 values.
        unsafe { VEC_AngleBetween(a, b) as u16 }
    }
}

/// Adds two vectors using wrapping 32-bit component arithmetic.
#[must_use]
pub fn vec_add(a: VecFx32, b: VecFx32) -> VecFx32 {
    ffi::add(&a, &b)
}

/// Subtracts vector b from vector a using wrapping 32-bit component arithmetic.
#[must_use]
pub fn vec_subtract(a: VecFx32, b: VecFx32) -> VecFx32 {
    ffi::subtract(&a, &b)
}

/// Returns the Euclidean magnitude in fx32, saturating only if it exceeds i32.
#[must_use]
pub fn vec_magnitude(vector: VecFx32) -> i32 {
    ffi::magnitude(&vector)
}

/// Returns a unit vector in fx32. The zero vector remains zero.
#[must_use]
pub fn vec_normalize(vector: VecFx32) -> VecFx32 {
    ffi::normalize(&vector)
}

/// Returns the directed X/Z-plane angle as a 16-bit binary angle.
#[must_use]
pub fn vec_angle_between(a: VecFx32, b: VecFx32) -> u16 {
    ffi::angle_between(&a, &b)
}

#[cfg(test)]
mod tests {
    use super::{VecFx32, vec_add, vec_angle_between, vec_magnitude, vec_normalize, vec_subtract};

    const ONE: i32 = 1 << 12;

    #[test]
    fn add_and_subtract_wrap_on_overflow() {
        let a = VecFx32 {
            x: i32::MAX,
            y: 20,
            z: -30,
        };
        let b = VecFx32 {
            x: 1,
            y: -10,
            z: 40,
        };
        assert_eq!(
            vec_add(a, b),
            VecFx32 {
                x: i32::MIN,
                y: 10,
                z: 10
            }
        );
        assert_eq!(
            vec_subtract(a, b),
            VecFx32 {
                x: i32::MAX - 1,
                y: 30,
                z: -70
            }
        );
    }

    #[test]
    fn magnitude_and_normalize_match_fixed_point_3_4_5_vector() {
        let vector = VecFx32 {
            x: 3 * ONE,
            y: 4 * ONE,
            z: 0,
        };
        assert_eq!(vec_magnitude(vector), 5 * ONE);
        assert_eq!(
            vec_normalize(vector),
            VecFx32 {
                x: 2457,
                y: 3276,
                z: 0
            }
        );
    }

    #[test]
    fn zero_vector_normalizes_to_zero_without_division() {
        assert_eq!(vec_magnitude(VecFx32::default()), 0);
        assert_eq!(vec_normalize(VecFx32::default()), VecFx32::default());
    }

    #[test]
    fn angle_between_returns_cardinal_binary_angles() {
        let forward = VecFx32 {
            x: 0,
            y: 0,
            z: ONE,
        };
        assert_eq!(
            vec_angle_between(forward, VecFx32 { x: ONE, y: 0, z: 0 }),
            0x4000
        );
        assert_eq!(
            vec_angle_between(
                forward,
                VecFx32 {
                    x: 0,
                    y: 0,
                    z: -ONE
                }
            ),
            0x8000
        );
        assert_eq!(
            vec_angle_between(
                forward,
                VecFx32 {
                    x: -ONE,
                    y: 0,
                    z: 0
                }
            ),
            0xC000
        );
    }

    #[test]
    fn angle_between_uses_zero_safe_vertical_fallback() {
        assert_eq!(
            vec_angle_between(VecFx32::default(), VecFx32::default()),
            0xC000
        );
    }
}
