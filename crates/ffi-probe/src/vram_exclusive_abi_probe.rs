//! Prova C/Rust dos três símbolos de exclusividade VRAM do NitroSDK ARM9.

#[cfg(test)]
#[allow(unsafe_code)]
mod ffi {
    unsafe extern "C" {
        fn arkeon_vram_exclusive_probe() -> i32;
    }

    pub(super) fn run() -> i32 {
        // SAFETY: a fixture C não recebe nem retém ponteiros; chama somente
        // as três funções OSi_* com argumentos u16 e retorna um int32_t.
        unsafe { arkeon_vram_exclusive_probe() }
    }
}

#[cfg(test)]
mod tests {
    use super::ffi;
    use arkeon_engine::guest_memory::GuestMemorySession;

    #[test]
    fn c_calls_the_original_osi_vram_exclusive_symbols() {
        let mut session = GuestMemorySession::new(64, 32);
        session.with_vram_exclusive_c_api(|| {
            assert_eq!(ffi::run(), 0);
        });
        let locks = session.vram_exclusive_locks();
        assert_eq!(locks.occupied_mask(), 0x0001);
        assert_eq!(locks.owner(0), Some(8));
        assert_eq!(locks.owner(1), None);
    }
}
