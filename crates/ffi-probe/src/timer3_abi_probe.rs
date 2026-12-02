//! C/Rust ABI probe for the Timer 3 timestamp representation.
//!
//! This is a synthetic fixture derived from the timestamp composition in the
//! pinned Platinum source. It validates fixed-width calls and bit layout, not
//! NitroSDK function availability or hardware interrupt behavior.

use std::mem::size_of;

/// Returns the C-composed Timer 3 timestamp from its overflow count and low word.
///
/// The C fixture applies the same 48-bit high-part mask and 16-bit shift used
/// by Platinum's timestamp calculation.
#[must_use]
pub fn c_compose_timestamp(overflow_count: u64, counter_low: u16) -> u64 {
    ffi::compose_timestamp(overflow_count, counter_low)
}

/// Composes the timestamp with the same pending-overflow correction as Platinum.
///
/// The condition increments the high part when the Timer 3 IRQ flag is pending
/// and bit 15 of the low counter is clear. A nonzero value means IRQ pending.
#[must_use]
pub fn c_compose_timestamp_with_pending_irq(
    overflow_count: u64,
    counter_low: u16,
    irq_pending: u32,
) -> u64 {
    ffi::compose_timestamp_with_pending_irq(overflow_count, counter_low, irq_pending)
}

/// Extracts the overflow count from a 64-bit timestamp using C arithmetic.
#[must_use]
pub fn c_overflow_count(timestamp: u64) -> u64 {
    ffi::overflow_count(timestamp)
}

/// Extracts the low 16-bit counter word using C arithmetic.
#[must_use]
pub fn c_counter_low(timestamp: u64) -> u16 {
    ffi::counter_low(timestamp)
}

/// Returns the Rust width of u64, for comparison with C's uint64_t.
#[must_use]
pub const fn rust_u64_size() -> usize {
    size_of::<u64>()
}

#[allow(unsafe_code)]
mod ffi {
    unsafe extern "C" {
        fn arkeon_timer3_probe_compose_timestamp(
            overflow_count: u64,
            counter_low: u16,
        ) -> u64;
        fn arkeon_timer3_probe_compose_timestamp_with_pending_irq(
            overflow_count: u64,
            counter_low: u16,
            irq_pending: u32,
        ) -> u64;
        fn arkeon_timer3_probe_overflow_count(timestamp: u64) -> u64;
        fn arkeon_timer3_probe_counter_low(timestamp: u64) -> u16;
    }

    pub(super) fn compose_timestamp(overflow_count: u64, counter_low: u16) -> u64 {
        // SAFETY: the fixture accepts only fixed-width integer values and
        // returns uint64_t by value; it does not access pointers or retain state.
        unsafe { arkeon_timer3_probe_compose_timestamp(overflow_count, counter_low) }
    }

    pub(super) fn compose_timestamp_with_pending_irq(
        overflow_count: u64,
        counter_low: u16,
        irq_pending: u32,
    ) -> u64 {
        // SAFETY: the fixture accepts and returns fixed-width integer values.
        unsafe {
            arkeon_timer3_probe_compose_timestamp_with_pending_irq(
                overflow_count,
                counter_low,
                irq_pending,
            )
        }
    }

    pub(super) fn overflow_count(timestamp: u64) -> u64 {
        // SAFETY: the fixture accepts and returns fixed-width integer values.
        unsafe { arkeon_timer3_probe_overflow_count(timestamp) }
    }

    pub(super) fn counter_low(timestamp: u64) -> u16 {
        // SAFETY: the fixture accepts and returns fixed-width integer values.
        unsafe { arkeon_timer3_probe_counter_low(timestamp) }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        c_compose_timestamp, c_compose_timestamp_with_pending_irq, c_counter_low,
        c_overflow_count, rust_u64_size,
    };
    use arkeon_engine::timer3::Timer3Clock;

    #[test]
    fn c_and_rust_agree_on_fixed_width_integer_sizes() {
        assert_eq!(rust_u64_size(), 8);
        assert_eq!(std::mem::size_of::<u16>(), 2);
    }

    #[test]
    fn c_composes_the_same_64_bit_high_low_timestamp_as_platinum() {
        let high = 0x0123_4567_89AB_u64;
        let low = 0xCDEF_u16;
        let timestamp = 0x0123_4567_89AB_CDEF_u64;

        assert_eq!(c_compose_timestamp(high, low), timestamp);
        assert_eq!(c_overflow_count(timestamp), high);
        assert_eq!(c_counter_low(timestamp), low);
    }

    #[test]
    fn c_composition_masks_the_high_part_to_48_bits() {
        assert_eq!(
            c_compose_timestamp(u64::MAX, 0xABCD),
            0xFFFF_FFFF_FFFF_ABCD
        );
    }

    #[test]
    fn pending_irq_correction_matches_the_platinum_low_counter_condition() {
        let overflow_count = 7_u64;

        assert_eq!(
            c_compose_timestamp_with_pending_irq(overflow_count, 0x0001, 1),
            c_compose_timestamp(overflow_count + 1, 0x0001)
        );
        assert_eq!(
            c_compose_timestamp_with_pending_irq(overflow_count, 0x7FFF, 1),
            c_compose_timestamp(overflow_count + 1, 0x7FFF)
        );
        assert_eq!(
            c_compose_timestamp_with_pending_irq(overflow_count, 0x8000, 1),
            c_compose_timestamp(overflow_count, 0x8000)
        );
        assert_eq!(
            c_compose_timestamp_with_pending_irq(overflow_count, 0x0001, 0),
            c_compose_timestamp(overflow_count, 0x0001)
        );
    }

    #[test]
    fn rust_timer3_timestamp_matches_the_c_composition_across_low_word_wrap() {
        let mut timer = Timer3Clock::new();
        timer.start(0);

        for elapsed_nanos in [0, 125_200_000, 250_400_000, 1_000_000_000] {
            let timestamp = timer.sample(elapsed_nanos).expect("amostra monotônica");
            let high = timer.overflow_count().expect("timer iniciado");
            let low = timer.counter_low().expect("timer iniciado");

            assert_eq!(c_compose_timestamp(high, low), timestamp);
            assert_eq!(c_overflow_count(timestamp), high);
            assert_eq!(c_counter_low(timestamp), low);
        }
    }
}
