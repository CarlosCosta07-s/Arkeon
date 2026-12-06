//! Fixture que chama diretamente os símbolos C públicos de PXI do NitroSDK.

#[cfg(test)]
mod tests {
    use core::ffi::c_int;
    use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};

    use arkeon_ds_services::{
        HW_PXI_HANDLE_CHECKER_MAIN_ADDRESS, IrqMask, PXI_IPCFIFOCNT_GUEST_ADDRESS,
        PXI_SEND_FIFO_GUEST_ADDRESS, PxiMessage,
    };
    use arkeon_engine::GameRuntime;
    use arkeon_engine::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};
    use arkeon_engine::os_irq_ffi::{OS_EnableIrq, OS_IE_FIFO_RECV};

    static CALLBACK_TAG: AtomicI32 = AtomicI32::new(-1);
    static CALLBACK_DATA: AtomicU32 = AtomicU32::new(0);
    static CALLBACK_ERROR: AtomicI32 = AtomicI32::new(-1);

    extern "C" fn receive_callback(tag: c_int, data: u32, error: c_int) {
        CALLBACK_TAG.store(tag, Ordering::Release);
        CALLBACK_DATA.store(data, Ordering::Release);
        CALLBACK_ERROR.store(error, Ordering::Release);
    }

    #[test]
    fn c_pxi_init_register_and_irq_handler_use_the_bound_guest_session() {
        CALLBACK_TAG.store(-1, Ordering::Release);
        CALLBACK_DATA.store(0, Ordering::Release);
        CALLBACK_ERROR.store(-1, Ordering::Release);

        let mut session = GuestMemorySession::new(16 * 1024, 16 * 1024);
        let _binding = session.bind_pxi_c_api(GuestMemoryDomain::Arm9);

        // Chamada C compilada contra os protótipos e tipos wire Nitro.
        super::super::ffi::pxi_abi_probe_init();

        let control = session
            .read_u16_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(PXI_IPCFIFOCNT_GUEST_ADDRESS),
            )
            .expect("ler IPCFIFOCNT após PXI_InitFifo");
        assert_eq!(control & 0x8400, 0x8400, "FIFO e receive IRQ habilitados");
        assert_eq!(
            session.pxi_callback_ready_mask(GuestMemoryDomain::Arm9),
            0,
            "PXI_InitFifo limpa somente o checker ARM9"
        );

        super::super::ffi::pxi_abi_probe_set_callback(13, Some(receive_callback));
        assert_eq!(super::super::ffi::pxi_abi_probe_is_callback_ready(13, 0), 1);
        assert_eq!(super::super::ffi::pxi_abi_probe_is_callback_ready(13, 1), 0);
        assert_eq!(
            session.read_u32_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(HW_PXI_HANDLE_CHECKER_MAIN_ADDRESS),
            ),
            Ok(1 << 13)
        );

        // PXI_InitFifo é one-shot: uma chamada posterior não pode apagar a
        // inscrição que ocorreu depois da primeira inicialização.
        super::super::ffi::pxi_abi_probe_init();
        assert_eq!(super::super::ffi::pxi_abi_probe_is_callback_ready(13, 0), 1);

        let runtime = GameRuntime::new();
        assert!(
            runtime
                .install_pxi_receive_service(session.pxi_receive_service())
                .is_none()
        );
        let _ = OS_EnableIrq();

        let message = PxiMessage::new(13, 0x0012_3456, false).expect("mensagem PXI válida");
        session
            .write_u32_le(
                GuestMemoryDomain::Arm7,
                GuestAddress::new(PXI_SEND_FIFO_GUEST_ADDRESS),
                message.encode(),
            )
            .expect("ARM7 publica uma mensagem na FIFO");

        assert_eq!(
            runtime.dispatch_pending_platform_irqs(),
            IrqMask::new(OS_IE_FIFO_RECV)
        );
        assert_eq!(CALLBACK_TAG.load(Ordering::Acquire), 13);
        assert_eq!(CALLBACK_DATA.load(Ordering::Acquire), 0x0012_3456);
        assert_eq!(CALLBACK_ERROR.load(Ordering::Acquire), 0);
    }
}
