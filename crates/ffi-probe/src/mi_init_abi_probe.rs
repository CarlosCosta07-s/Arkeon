//! Prova que código C pode chamar o símbolo NitroSDK MI_Init do host.

#[cfg(test)]
#[allow(unsafe_code)]
mod ffi {
    unsafe extern "C" {
        fn arkeon_mi_init_abi_probe_run() -> i32;
    }

    pub(super) fn run() -> i32 {
        // SAFETY: a fixture C não recebe nem retém ponteiros; chama somente
        // as APIs MI com assinaturas e argumentos de largura fixa do NitroSDK.
        unsafe { arkeon_mi_init_abi_probe_run() }
    }
}

#[cfg(test)]
mod tests {
    use super::ffi;
    use arkeon_ds_services::{
        DMA_STOP_CLEAR_MASK_HIGH, DMA0_CONTROL_HIGH_ADDRESS, VRAMCNT_REGISTER_BASE,
    };
    use arkeon_engine::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};
    use crate::HOST_IRQ_ABI_TEST_LOCK;

    #[test]
    fn c_calls_exported_mi_init_and_updates_the_bound_guest_registers() {
        let _irq_guard = HOST_IRQ_ABI_TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(64, 32);
        let wram = GuestAddress::new(VRAMCNT_REGISTER_BASE + 7);
        let dma0 = GuestAddress::new(DMA0_CONTROL_HIGH_ADDRESS);
        session
            .write(GuestMemoryDomain::Arm9, wram, &[0x01])
            .expect("preparar WRAMCNT");
        session
            .write_u16_le(GuestMemoryDomain::Arm9, dma0, 0xFFFF)
            .expect("preparar DMA0CNT");

        session.with_mi_c_api(|| assert_eq!(ffi::run(), 0));

        let mut wram_after = [0_u8; 1];
        session
            .read(GuestMemoryDomain::Arm9, wram, &mut wram_after)
            .expect("ler WRAMCNT");
        let dma0_after = session
            .read_u16_le(GuestMemoryDomain::Arm9, dma0)
            .expect("ler DMA0CNT");
        assert_eq!(wram_after, [0x03]);
        assert_eq!(dma0_after, 0xFFFF & !DMA_STOP_CLEAR_MASK_HIGH);
    }
}
