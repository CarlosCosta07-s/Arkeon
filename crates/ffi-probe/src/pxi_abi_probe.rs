//! Fixture que chama diretamente os símbolos C públicos de PXI do NitroSDK.

#[cfg(test)]
mod tests {
    use core::ffi::c_int;
    use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};

    use arkeon_ds_services::pxi::PxiDispatchOutcome;
    use arkeon_ds_services::{
        HW_MAIN_MEM_SYSTEM_ADDRESS, HW_PXI_HANDLE_CHECKER_MAIN_ADDRESS, IrqMask,
        PXI_IPCFIFOCNT_GUEST_ADDRESS, PXI_SEND_FIFO_GUEST_ADDRESS, PxiMessage, RtcDateTime,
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
        let _host_irq_guard = crate::HOST_IRQ_ABI_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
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
        assert_eq!(
            super::super::ffi::pxi_abi_probe_is_callback_ready(12, 1),
            1,
            "o peer ARM7 anuncia o responder OS do tag 12"
        );

        assert_eq!(
            super::super::ffi::pxi_abi_probe_is_callback_ready(8, 1),
            1,
            "o peer ARM7 anuncia o responder PM do tag 8"
        );

        assert_eq!(
            super::super::ffi::pxi_abi_probe_is_callback_ready(14, 1),
            1,
            "o peer ARM7 anuncia o responder CARD do tag 14"
        );

        super::super::ffi::pxi_abi_probe_set_callback(13, Some(receive_callback));
        assert_eq!(super::super::ffi::pxi_abi_probe_is_callback_ready(13, 0), 1);
        assert_eq!(
            super::super::ffi::pxi_abi_probe_is_callback_ready(13, 1),
            1,
            "o peer ARM7 anuncia também o responder CTRDG do tag 13"
        );
        assert_eq!(
            session.read_u32_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(HW_PXI_HANDLE_CHECKER_MAIN_ADDRESS),
            ),
            Ok(1 << 13)
        );

        // PXI_InitFifo é one-shot: uma chamada posterior não pode apagar a
        // inscrição que ocorreu depois da primeira inicialização.
        super::super::ffi::pxi_abi_probe_init_fifo();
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

    #[test]
    fn session_scope_runs_pxi_init_and_releases_the_thread_binding() {
        let _host_irq_guard = crate::HOST_IRQ_ABI_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let session = GuestMemorySession::new(16 * 1024, 16 * 1024);

        session.with_pxi_c_api(GuestMemoryDomain::Arm9, || {
            super::super::ffi::pxi_abi_probe_init();
        });

        let service = session.pxi_receive_service();
        assert!(service.is_endpoint_initialized(GuestMemoryDomain::Arm9));
        assert!(service.is_endpoint_initialized(GuestMemoryDomain::Arm7));
        let sync = service.ipc_sync_link();
        assert_eq!(sync.arm7_sync_nibble(), 0);
        assert_eq!(sync.arm9_echo_nibble(), 0);

        assert_eq!(
            session.pxi_callback_ready_mask(GuestMemoryDomain::Arm7),
            (1 << 12) | (1 << 8) | (1 << 6) | (1 << 14) | (1 << 13),
            "o estado de callbacks pertence à sessão após o binding temporário"
        );
        assert_eq!(
            super::super::ffi::pxi_abi_probe_is_callback_ready(12, 1),
            0,
            "a API C não deve reter um binding depois de a closure terminar"
        );
    }

    #[test]
    fn c_pxi_init_without_a_session_binding_is_reported_to_the_host() {
        let before = arkeon_engine::pxi_ffi::pxi_init_binding_failure_count();

        // PXI_Init tem retorno void no contrato Nitro; o host não pode
        // confundir a ausência de sessão com uma inicialização concluída.
        super::super::ffi::pxi_abi_probe_init();

        assert_eq!(
            arkeon_engine::pxi_ffi::pxi_init_binding_failure_count(),
            before + 1
        );
    }

    #[test]
    fn c_pxi_send_word_obeys_nitro_status_codes_and_transfers_the_packed_message() {
        let _host_irq_guard = crate::HOST_IRQ_ABI_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        CALLBACK_TAG.store(-1, Ordering::Release);
        CALLBACK_DATA.store(0, Ordering::Release);
        CALLBACK_ERROR.store(-1, Ordering::Release);

        let mut session = GuestMemorySession::new(16 * 1024, 16 * 1024);
        let _binding = session.bind_pxi_c_api(GuestMemoryDomain::Arm9);

        // Antes de PXI_InitFifo, o endpoint ainda não aceita transferências.
        assert_eq!(
            super::super::ffi::pxi_abi_probe_send_word(7, 0x0012_3456, 0),
            -1
        );

        super::super::ffi::pxi_abi_probe_init();
        let service = session.pxi_receive_service();
        service
            .set_c_callback(GuestMemoryDomain::Arm7, 7, Some(receive_callback))
            .expect("registrar callback sintético no peer ARM7");

        assert_eq!(
            super::super::ffi::pxi_abi_probe_send_word(7, 0x0012_3456, 1),
            0
        );
        assert_eq!(
            service.dispatch_one(GuestMemoryDomain::Arm7),
            Ok(PxiDispatchOutcome::CallbackInvoked { tag: 7 })
        );
        assert_eq!(CALLBACK_TAG.load(Ordering::Acquire), 7);
        assert_eq!(CALLBACK_DATA.load(Ordering::Acquire), 0x0012_3456);
        assert_eq!(CALLBACK_ERROR.load(Ordering::Acquire), 1);

        // O SDK retorna SEND_FULL (-2) antes de escrever no FIFO. Repetir a
        // tentativa continua retornando -2: a API não cria ERR sticky ao
        // simplesmente encontrar a fila cheia.
        for data in 0..16 {
            assert_eq!(super::super::ffi::pxi_abi_probe_send_word(8, data, 0), 0);
        }
        assert_eq!(super::super::ffi::pxi_abi_probe_send_word(8, 0, 0), -2);
        assert_eq!(super::super::ffi::pxi_abi_probe_send_word(8, 1, 0), -2);

        // Uma escrita bruta ao registrador enquanto cheio gera ERR no modelo
        // de hardware. A próxima chamada Nitro reconhece ERR (-1) e a seguinte
        // volta a relatar apenas SEND_FULL (-2).
        let raw = PxiMessage::new(8, 2, false).expect("mensagem raw válida");
        assert!(
            session
                .write_u32_le(
                    GuestMemoryDomain::Arm9,
                    GuestAddress::new(PXI_SEND_FIFO_GUEST_ADDRESS),
                    raw.encode(),
                )
                .is_err()
        );
        assert_eq!(super::super::ffi::pxi_abi_probe_send_word(8, 2, 0), -1);
        assert_eq!(super::super::ffi::pxi_abi_probe_send_word(8, 3, 0), -2);
    }

    #[test]
    fn arm7_os_tag_confirms_reset_and_interrupts_arm9() {
        let _host_irq_guard = crate::HOST_IRQ_ABI_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        CALLBACK_TAG.store(-1, Ordering::Release);
        CALLBACK_DATA.store(0, Ordering::Release);
        CALLBACK_ERROR.store(-1, Ordering::Release);

        let session = GuestMemorySession::new(16 * 1024, 16 * 1024);
        let _binding = session.bind_pxi_c_api(GuestMemoryDomain::Arm9);
        super::super::ffi::pxi_abi_probe_init();

        assert_eq!(super::super::ffi::pxi_abi_probe_is_callback_ready(12, 1), 1);
        super::super::ffi::pxi_abi_probe_set_callback(12, Some(receive_callback));
        assert_eq!(super::super::ffi::pxi_abi_probe_is_callback_ready(12, 0), 1);

        let runtime = GameRuntime::new();
        assert!(
            runtime
                .install_pxi_receive_service(session.pxi_receive_service())
                .is_none()
        );
        let _ = OS_EnableIrq();

        // OS_ResetSystem envia command 0x10 no tag OS. O ARM7 confirma com
        // a mesma mensagem; a entrega ARM7->ARM9 solicita IRQ18.
        assert_eq!(super::super::ffi::pxi_abi_probe_send_word(12, 0x1000, 0), 0);
        let service = session.pxi_receive_service();
        assert_eq!(
            service.dispatch_one(GuestMemoryDomain::Arm7),
            Ok(PxiDispatchOutcome::CallbackInvoked { tag: 12 })
        );
        assert_eq!(
            runtime.dispatch_pending_platform_irqs(),
            IrqMask::new(OS_IE_FIFO_RECV)
        );
        assert_eq!(CALLBACK_TAG.load(Ordering::Acquire), 12);
        assert_eq!(CALLBACK_DATA.load(Ordering::Acquire), 0x1000);
        assert_eq!(CALLBACK_ERROR.load(Ordering::Acquire), 0);
    }
    #[test]
    fn arm7_card_tag_consumes_commands_without_fabricating_replies() {
        let _host_irq_guard = crate::HOST_IRQ_ABI_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let session = GuestMemorySession::new(16 * 1024, 16 * 1024);
        let _binding = session.bind_pxi_c_api(GuestMemoryDomain::Arm9);
        super::super::ffi::pxi_abi_probe_init();

        assert_eq!(super::super::ffi::pxi_abi_probe_is_callback_ready(14, 1), 1);
        assert_eq!(
            super::super::ffi::pxi_abi_probe_send_word(14, 0x0000_0002, 0),
            0
        );

        let service = session.pxi_receive_service();
        assert_eq!(
            service.dispatch_one(GuestMemoryDomain::Arm7),
            Ok(PxiDispatchOutcome::CallbackInvoked { tag: 14 })
        );
        assert!(
            service
                .dispatch_pending(GuestMemoryDomain::Arm9)
                .expect("consultar a fila de retorno ARM7")
                .is_empty(),
            "o responder CARD não deve inventar uma confirmação ou remoção"
        );
    }
    #[test]
    fn arm7_rtc_tag_reads_date_time_and_replies_through_the_c_pxi_path() {
        let _host_irq_guard = crate::HOST_IRQ_ABI_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        CALLBACK_TAG.store(-1, Ordering::Release);
        CALLBACK_DATA.store(0, Ordering::Release);
        CALLBACK_ERROR.store(-1, Ordering::Release);

        let session = GuestMemorySession::new(16 * 1024, 16 * 1024);
        let service = session.pxi_receive_service();
        let mut runtime = GameRuntime::new();
        runtime.configure_host_rtc(0).expect("offset UTC válido");
        runtime
            .host_rtc_clock_mut()
            .expect("RTC host configurado")
            .set_fixed_time(RtcDateTime::new(2024, 2, 29, 23, 5, 9).expect("data RTC válida"));
        assert!(
            runtime
                .install_pxi_receive_service(service.clone())
                .is_none()
        );
        // Atualizações posteriores de fuso também devem alcançar o RTC ARM7 já instalado.
        runtime.configure_host_rtc(0).expect("atualizar offset UTC");
        assert!(service.has_rtc_device());

        let _binding = session.bind_pxi_c_api(GuestMemoryDomain::Arm9);
        super::super::ffi::pxi_abi_probe_init();

        assert_eq!(super::super::ffi::pxi_abi_probe_is_callback_ready(5, 1), 1);
        super::super::ffi::pxi_abi_probe_set_callback(5, Some(receive_callback));
        assert_eq!(
            super::super::ffi::pxi_abi_probe_send_word(5, 0x0000_1000, 0),
            0
        );

        assert_eq!(
            service.dispatch_one(GuestMemoryDomain::Arm7),
            Ok(PxiDispatchOutcome::RtcCommandProcessed {
                tag: 5,
                command: 0x10,
                result: 0,
            })
        );
        assert_eq!(
            service.dispatch_one(GuestMemoryDomain::Arm9),
            Ok(PxiDispatchOutcome::CallbackInvoked { tag: 5 })
        );
        assert_eq!(CALLBACK_TAG.load(Ordering::Acquire), 5);
        assert_eq!(CALLBACK_DATA.load(Ordering::Acquire), 0x0000_1000);
        assert_eq!(CALLBACK_ERROR.load(Ordering::Acquire), 0);

        let mut raw_rtc = [0_u8; 8];
        assert!(
            session
                .os_system_work()
                .read_guest_memory(HW_MAIN_MEM_SYSTEM_ADDRESS + 0x1E8, &mut raw_rtc)
        );
        assert_eq!(
            u32::from_le_bytes(raw_rtc[0..4].try_into().unwrap()),
            0x0429_0224
        );
        assert_eq!(
            u32::from_le_bytes(raw_rtc[4..8].try_into().unwrap()),
            0x0009_0563
        );
    }
    #[test]
    fn arm7_pm_tag_reassembles_utility_packets_and_reports_sleep_wake() {
        let _host_irq_guard = crate::HOST_IRQ_ABI_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        CALLBACK_TAG.store(-1, Ordering::Release);
        CALLBACK_DATA.store(0, Ordering::Release);
        CALLBACK_ERROR.store(-1, Ordering::Release);

        let session = GuestMemorySession::new(16 * 1024, 16 * 1024);
        let _binding = session.bind_pxi_c_api(GuestMemoryDomain::Arm9);
        super::super::ffi::pxi_abi_probe_init();

        assert_eq!(super::super::ffi::pxi_abi_probe_is_callback_ready(8, 1), 1);
        super::super::ffi::pxi_abi_probe_set_callback(8, Some(receive_callback));

        // PM_SetBackLight(ALL, OFF): utility 7, uma palavra FIRST|LAST.
        assert_eq!(
            super::super::ffi::pxi_abi_probe_send_word(8, 0x0300_6107, 0),
            0
        );
        let service = session.pxi_receive_service();
        assert_eq!(
            service.dispatch_one(GuestMemoryDomain::Arm7),
            Ok(PxiDispatchOutcome::CallbackInvoked { tag: 8 })
        );
        assert_eq!(
            service.dispatch_one(GuestMemoryDomain::Arm9),
            Ok(PxiDispatchOutcome::CallbackInvoked { tag: 8 })
        );
        assert_eq!(CALLBACK_TAG.load(Ordering::Acquire), 8);
        assert_eq!(CALLBACK_DATA.load(Ordering::Acquire), 0x6100);
        assert_eq!(CALLBACK_ERROR.load(Ordering::Acquire), 0);

        // PM_GetBackLight consulta o utilitário 0x0F/param 3 em duas palavras.
        assert_eq!(
            super::super::ffi::pxi_abi_probe_send_word(8, 0x0200_610F, 0),
            0
        );
        assert_eq!(
            service.dispatch_one(GuestMemoryDomain::Arm7),
            Ok(PxiDispatchOutcome::CallbackInvoked { tag: 8 })
        );
        assert!(
            service
                .dispatch_pending(GuestMemoryDomain::Arm9)
                .expect("consultar resposta antes do último word")
                .is_empty()
        );

        assert_eq!(
            super::super::ffi::pxi_abi_probe_send_word(8, 0x0101_0003, 0),
            0
        );
        assert_eq!(
            service.dispatch_one(GuestMemoryDomain::Arm7),
            Ok(PxiDispatchOutcome::CallbackInvoked { tag: 8 })
        );
        assert_eq!(
            service.dispatch_one(GuestMemoryDomain::Arm9),
            Ok(PxiDispatchOutcome::CallbackInvoked { tag: 8 })
        );
        assert_eq!(CALLBACK_DATA.load(Ordering::Acquire), 0x6104);

        // Suspensão retorna primeiro 0x62 e, após o despertar host, 0x63.
        CALLBACK_DATA.store(0, Ordering::Release);
        assert_eq!(
            super::super::ffi::pxi_abi_probe_send_word(8, 0x0300_6200, 0),
            0
        );
        assert_eq!(
            service.dispatch_one(GuestMemoryDomain::Arm7),
            Ok(PxiDispatchOutcome::CallbackInvoked { tag: 8 })
        );
        assert_eq!(
            service.dispatch_one(GuestMemoryDomain::Arm9),
            Ok(PxiDispatchOutcome::CallbackInvoked { tag: 8 })
        );
        assert_eq!(CALLBACK_DATA.load(Ordering::Acquire), 0x6200);
        assert_eq!(
            service.dispatch_one(GuestMemoryDomain::Arm9),
            Ok(PxiDispatchOutcome::CallbackInvoked { tag: 8 })
        );
        assert_eq!(CALLBACK_DATA.load(Ordering::Acquire), 0x6300);
    }
}
