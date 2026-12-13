//! Reset de máquina: devolve o processo ao estado de power-on do DS para que
//! uma nova sessão de Platinum possa executar `InitSystem` outra vez.
//!
//! Referência Eidos consultada: `Project-Holon/eidos` main
//! `279f67100a5cc5f2bccd255cd6f02e6a8a8ac4ce` (08/12/2026), `docs/boot.md`
//! ("Restarting a running game") e `sdk/os_interrupt.c` (reset de IE/IF/IME,
//! check flag e hooks). No Eidos, `bw_port_reset` limpa a Main RAM, o registro
//! de traduções e todos os hooks de I/O, e só roda depois de parar todas as
//! threads do jogo; o jogo reiniciado parte de uma máquina nova.
//!
//! Adaptação Arkeon (código próprio): a Main RAM guest pertence a
//! `PlatinumArm9GuestSession` e é descartada com ela. O que sobrevive no
//! processo — globais C das unidades originais compiladas para o host e
//! serviços Nitro implementados em Rust com estado global — é devolvido aqui ao
//! estado de power-on, na ordem que impede ponteiros pendentes: primeiro
//! desvincula task managers/heaps/arenas que apontam para a memória da sessão,
//! depois zera as globais C e por fim os serviços host.

/// Devolve todo o estado global de boot ao power-on.
///
/// # Safety
///
/// Nenhuma thread do jogo, callback de IRQ/VBlank, task manager, worker de
/// frame ou binding (`with_platinum_system_bindings`) pode estar ativo. A
/// memória guest, o `System` e o NitroFS da sessão anterior devem continuar
/// vivos até o retorno desta função e só então ser liberados.
#[allow(unsafe_code)]
pub(crate) unsafe fn reset_platinum_machine_globals() {
    // SAFETY: o contrato acima garante que nenhum código usa os ponteiros
    // desvinculados; as memórias de suporte ainda estão vivas.
    unsafe {
        arkeon_ds_services::os_arena_ffi::Arkeon_ResetHostArenas();
        arkeon_pokeplatinum::machine_reset::reset_unit_globals_for_machine_reset();
        arkeon_pokeplatinum::nitro_overlay::reset_arm9_overlay_table();
    }
    crate::os_irq_ffi::reset_host_irq_state_for_machine_reset();
    crate::timer3_ffi::reset_timer3_for_machine_reset();
    crate::os_tick_ffi::reset_os_tick_for_machine_reset();
    crate::os_alarm_ffi::reset_os_alarm_for_machine_reset();
    crate::platinum_rtc_ffi::reset_rtc_for_machine_reset();
    crate::pxi_ffi::reset_pxi_counters_for_machine_reset();
    crate::platinum_boot_ffi::reset_platinum_boot_api_state_for_session();
    crate::platinum_gx_ffi::reset_platinum_gx_api_state_for_session();
}

#[cfg(test)]
mod tests {
    use super::reset_platinum_machine_globals;
    use crate::os_irq_ffi::{
        IRQ_CONTROL_TEST_LOCK, OS_EnableIrq, OS_EnableIrqMask, OS_GetIrqCheckFlag,
        OS_GetVBlankCount, OS_IE_V_BLANK, OS_SetIrqCheckFlag, OS_SetIrqFunction,
        host_irq_has_default_handler, pending_host_irq_requests, raise_host_irq_request,
    };
    use crate::os_tick_ffi::{OS_InitTick, OS_IsTickAvailable};
    use arkeon_ds_services::IrqMask;

    #[allow(unsafe_code)]
    unsafe extern "C" {
        fn Arkeon_Pokeplatinum_ScreenFadeResetProbeSeed();
        fn Arkeon_Pokeplatinum_ScreenFadeResetProbeIsZero() -> i32;
    }

    extern "C" fn vblank_handler() {}

    #[test]
    #[allow(unsafe_code)]
    fn machine_reset_returns_irq_tick_alarm_and_system_to_power_on() {
        let _guard = IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        // Estado deixado por uma sessão anterior.
        OS_InitTick();
        crate::os_alarm_ffi::os_init_alarm();
        OS_SetIrqFunction(OS_IE_V_BLANK, Some(vblank_handler));
        OS_EnableIrqMask(OS_IE_V_BLANK);
        OS_EnableIrq();
        OS_SetIrqCheckFlag(OS_IE_V_BLANK);
        raise_host_irq_request(IrqMask::new(OS_IE_V_BLANK));
        assert_eq!(OS_IsTickAvailable(), 1);
        assert_eq!(crate::os_alarm_ffi::os_is_alarm_available(), 1);
        assert!(!host_irq_has_default_handler(OS_IE_V_BLANK));
        // Simula estado residual de uma transição de tela da sessão anterior.
        unsafe { Arkeon_Pokeplatinum_ScreenFadeResetProbeSeed() };
        assert_eq!(
            unsafe { Arkeon_Pokeplatinum_ScreenFadeResetProbeIsZero() },
            0
        );

        // SAFETY: nenhum código C de Platinum executa neste teste e o lock
        // serializa os testes que usam os serviços globais de boot.
        unsafe { reset_platinum_machine_globals() };

        assert_eq!(
            unsafe { Arkeon_Pokeplatinum_ScreenFadeResetProbeIsZero() },
            1,
            "screen fade deve voltar integralmente ao estado de power-on"
        );
        assert_eq!(OS_IsTickAvailable(), 0, "OS_InitTick precisa valer de novo");
        assert_eq!(crate::os_alarm_ffi::os_is_alarm_available(), 0);
        assert!(host_irq_has_default_handler(OS_IE_V_BLANK));
        assert_eq!(OS_GetIrqCheckFlag(), 0);
        assert!(pending_host_irq_requests().is_empty());
        assert_eq!(OS_GetVBlankCount(), 0);
        assert_eq!(OS_EnableIrq(), 0, "IME volta desligado no power-on");
        assert_eq!(
            arkeon_pokeplatinum::system_abi::system_task_manager_addresses(),
            [0; 4]
        );
        assert_eq!(
            arkeon_ds_services::platinum_heap_ffi::Arkeon_PlatinumHeapIsInitialized(),
            0
        );

        // A nova sessão volta a poder inicializar o tick (one-shot por sessão).
        OS_InitTick();
        assert_eq!(OS_IsTickAvailable(), 1);
        unsafe { reset_platinum_machine_globals() };
    }
}
