//! Prova C/Rust do prefixo Nitro OS_InitVAlarm.

#[cfg(test)]
#[allow(unsafe_code)]
mod ffi {
    unsafe extern "C" {
        fn arkeon_v_alarm_abi_probe() -> i32;
    }

    pub(super) fn run() -> i32 {
        // SAFETY: a fixture C não recebe nem retém ponteiros; chama os
        // símbolos Nitro de VAlarm/IRQ usando apenas inteiros de largura fixa.
        unsafe { arkeon_v_alarm_abi_probe() }
    }
}

#[cfg(test)]
mod tests {
    use super::ffi;
    use arkeon_engine::guest_memory::GuestMemorySession;
    use arkeon_engine::os_irq_ffi::IRQ_CONTROL_TEST_LOCK;

    #[test]
    fn c_calls_os_init_v_alarm_and_checks_vcount_mask_order() {
        let _irq_guard = IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(64, 32);
        session.with_v_alarm_c_api(|| assert_eq!(ffi::run(), 0));
        assert!(session.v_alarm_is_available());
        let state = session.v_alarm_state();
        assert_eq!(state.frame_count(), 0);
        assert_eq!(state.previous_v_count(), 0);
    }
}
