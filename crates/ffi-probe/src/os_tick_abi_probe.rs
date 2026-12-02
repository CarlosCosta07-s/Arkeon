//! C/Rust contract probe for OS_InitTick, OS_IsTickAvailable and OS_GetTick.
//!
//! The fixture calls the host exports by their documented C names. It verifies
//! fixed-width return values and initialization order, not DS timer registers.

/// Result captured by the C test fixture.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct OsTickAbiProbeResult {
    /// Availability before OS_InitTick; zero in a fresh process.
    pub available_before: i32,
    /// Availability immediately after OS_InitTick; expected to be one.
    pub available_after: i32,
    /// First OSTick value read from C.
    pub first_tick: u64,
    /// Second OSTick value read from C.
    pub second_tick: u64,
    /// Lower 16 bits returned by OS_GetTickLo.
    pub low_tick: u16,
}

#[allow(unsafe_code)]
mod ffi {
    use super::OsTickAbiProbeResult;

    unsafe extern "C" {
        fn arkeon_os_tick_probe_read(result: *mut OsTickAbiProbeResult) -> i32;
    }

    pub(super) fn read(result: &mut OsTickAbiProbeResult) -> i32 {
        // SAFETY: the C fixture checks the output pointer and writes only the
        // repr(C) fixed-width result structure passed by this wrapper.
        unsafe { arkeon_os_tick_probe_read(std::ptr::from_mut(result)) }
    }
}

/// Runs the C fixture and returns its captured results.
///
/// A nonzero status is propagated unchanged so a failed C precondition or
/// monotonicity assertion remains visible to the Rust caller.
pub fn run_os_tick_c_probe() -> Result<OsTickAbiProbeResult, i32> {
    let mut result = OsTickAbiProbeResult::default();
    let status = ffi::read(&mut result);
    if status == 0 { Ok(result) } else { Err(status) }
}

#[cfg(test)]
mod tests {
    use super::run_os_tick_c_probe;

    #[test]
    fn c_calls_the_host_os_tick_symbols_with_the_documented_contract() {
        let result = run_os_tick_c_probe().expect("fixture C do OS Tick");

        assert_eq!(result.available_before, 0);
        assert_eq!(result.available_after, 1);
        assert!(result.first_tick <= result.second_tick);
        assert_eq!(std::mem::size_of_val(&result.low_tick), 2);
        assert_eq!(
            std::mem::offset_of!(super::OsTickAbiProbeResult, low_tick),
            24
        );
    }
}
