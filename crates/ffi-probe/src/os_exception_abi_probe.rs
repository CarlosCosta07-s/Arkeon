//! Fixture C que chama os símbolos NitroSDK de exceção exportados por Rust.

#[cfg(test)]
#[allow(unsafe_code)]
mod ffi {
    unsafe extern "C" {
        fn arkeon_os_exception_abi_probe_init() -> i32;
        fn arkeon_os_exception_abi_probe_register_user_handler() -> i32;
    }

    pub(super) fn initialize() -> i32 {
        // SAFETY: a fixture recebe somente chamadas escalares e usa uma
        // assinatura C verificada para os símbolos NitroSDK exportados.
        unsafe { arkeon_os_exception_abi_probe_init() }
    }

    pub(super) fn register_user_handler() -> i32 {
        // SAFETY: a fixture não retém ponteiros de sessão; o handler é uma
        // função estática C e o argumento é um valor opaco de teste.
        unsafe { arkeon_os_exception_abi_probe_register_user_handler() }
    }
}

#[cfg(test)]
mod tests {
    use super::ffi;
    use crate::HOST_IRQ_ABI_TEST_LOCK;
    use arkeon_cartridge::{PLATINUM_SDK_TS_DTCM_BASE, PLATINUM_SDK_TS_DTCM_SIZE};
    use arkeon_ds_services::{
        PLATINUM_ARM9_MAIN_RAM_BASE, PLATINUM_ARM9_MAIN_RAM_END,
    };
    use arkeon_engine::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};
    use arkeon_engine::os_exception_ffi::OS_EXCEPTION_DEBUGGER_VECTOR_PHYSICAL_ADDRESS;

    #[test]
    fn c_calls_os_exception_symbols_with_the_nitro_callback_signature() {
        let _guard = HOST_IRQ_ABI_TEST_LOCK.lock().unwrap();
        let main_size = (PLATINUM_ARM9_MAIN_RAM_END - PLATINUM_ARM9_MAIN_RAM_BASE) as usize;
        let dtcm_size = PLATINUM_SDK_TS_DTCM_SIZE as usize;
        let mut session = GuestMemorySession::new(main_size + dtcm_size, main_size);
        session
            .allocate_arm9_main_ram()
            .expect("mapear Main RAM ARM9");
        session
            .allocate_region(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(PLATINUM_SDK_TS_DTCM_BASE),
                dtcm_size,
            )
            .expect("mapear DTCM ARM9");

        let debugger_vector =
            GuestAddress::new(OS_EXCEPTION_DEBUGGER_VECTOR_PHYSICAL_ADDRESS);
        session
            .write_u32_le(GuestMemoryDomain::Arm9, debugger_vector, 0x0260_1000)
            .expect("preparar handler debugger Nitro válido");

        session.with_os_exception_c_api(|| assert_eq!(ffi::initialize(), 0));

        assert!(session.os_exception_is_initialized());
        assert_eq!(session.os_exception_debugger_handler(), Some(0x0260_1000));
        assert!(
            !session.os_user_exception_handler_registered(),
            "OS_InitException deve limpar o handler registrado anteriormente"
        );
        assert_eq!(session.os_user_exception_handler_argument(), 0);

        session.with_os_exception_c_api(|| assert_eq!(ffi::register_user_handler(), 0));

        assert!(session.os_user_exception_handler_registered());
        assert_eq!(session.os_user_exception_handler_argument(), 0x5678);
        assert!(session.os_exception_debugger_hook_requested());
    }
}
