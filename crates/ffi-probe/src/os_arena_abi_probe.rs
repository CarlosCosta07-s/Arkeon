//! C/Rust behavior probe for the native OS arena boundary.

#[allow(unsafe_code)]
mod ffi {
    unsafe extern "C" {
        fn arkeon_os_arena_abi_probe() -> i32;
    }

    pub(super) fn run() -> i32 {
        // SAFETY: the C fixture configures and owns the arena test lifecycle.
        // It does not retain any pointer after calling Arkeon_ResetHostArenas.
        unsafe { arkeon_os_arena_abi_probe() }
    }
}

/// Executes the C fixture against the exported Rust OS arena symbols.
pub fn run_os_arena_abi_probe() -> Result<(), i32> {
    let status = ffi::run();
    if status == 0 { Ok(()) } else { Err(status) }
}

#[cfg(test)]
mod tests {
    use super::run_os_arena_abi_probe;

    #[test]
    fn c_calls_rust_os_arena_symbols_for_cursor_alignment_and_rewind() {
        run_os_arena_abi_probe().expect("C/Rust OS arena");
    }
}
