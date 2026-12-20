//! Verifica do lado C os símbolos NitroSDK do checker da pilha IRQ.

#[cfg(test)]
#[allow(unsafe_code)]
mod ffi {
    unsafe extern "C" {
        fn arkeon_irq_stack_probe_initialize() -> i32;
        fn arkeon_irq_stack_probe_set_warning(offset: u32);
        fn arkeon_irq_stack_probe_status() -> i32;
    }

    pub(super) fn initialize() -> i32 {
        // SAFETY: a fixture C não recebe nem retém ponteiros; chama somente
        // os três símbolos NitroSDK com argumentos e retornos de largura fixa.
        unsafe { arkeon_irq_stack_probe_initialize() }
    }

    pub(super) fn set_warning(offset: u32) {
        // SAFETY: o argumento corresponde ao u32 do protótipo NitroSDK.
        unsafe { arkeon_irq_stack_probe_set_warning(offset) }
    }

    pub(super) fn status() -> i32 {
        // SAFETY: o wrapper C retorna o OSStackStatus como inteiro de 32 bits.
        unsafe { arkeon_irq_stack_probe_status() }
    }
}

#[cfg(test)]
mod tests {
    use super::ffi;
    use arkeon_engine::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};
    use arkeon_engine::platinum_irq_stack::{
        PLATINUM_IRQ_STACK_BOTTOM_MAGIC, PLATINUM_IRQ_STACK_TOP_MAGIC,
        PLATINUM_IRQ_STACK_WARNING_MAGIC,
    };

    fn session_with_dtcm() -> GuestMemorySession {
        let size = arkeon_cartridge::PLATINUM_SDK_TS_DTCM_SIZE as usize;
        let mut session = GuestMemorySession::new(size, size);
        session
            .allocate_region(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_DTCM_BASE),
                size,
            )
            .expect("mapear DTCM guest");
        session
    }

    #[test]
    fn c_calls_exported_nitro_irq_stack_symbols_against_the_bound_session() {
        let mut session = session_with_dtcm();
        {
            let _binding = session.bind_platinum_irq_stack_c_api();
            assert_eq!(ffi::initialize(), 0);
            ffi::set_warning(0x100);
            assert_eq!(ffi::status(), 0);
        }

        assert_eq!(
            session.read_u32_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_START),
            ),
            Ok(PLATINUM_IRQ_STACK_TOP_MAGIC)
        );
        assert_eq!(
            session.read_u32_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_START + 0x100),
            ),
            Ok(PLATINUM_IRQ_STACK_WARNING_MAGIC)
        );
        assert_eq!(
            session.read_u32_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_END - 4),
            ),
            Ok(PLATINUM_IRQ_STACK_BOTTOM_MAGIC)
        );

        session
            .write_u32_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_START + 0x100),
                0,
            )
            .expect("corromper marcador intermediário");
        {
            let _binding = session.bind_platinum_irq_stack_c_api();
            assert_eq!(ffi::status(), 2);
        }

        session
            .write_u32_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_START),
                0,
            )
            .expect("corromper marcador superior");
        {
            let _binding = session.bind_platinum_irq_stack_c_api();
            assert_eq!(ffi::status(), 1);
        }
    }

    #[test]
    fn c_status_symbol_does_not_report_no_error_without_a_session_binding() {
        assert_eq!(ffi::status(), -1);
    }
}
