//! Executa as unidades originais brightness_controller.c, play_time.c e
//! play_time_manager.c sobre os serviços host do engine.
#![allow(unsafe_code)]

use std::sync::PoisonError;
use std::thread::sleep;
use std::time::Duration;

use crate::ds_address_ffi::{bind_ds_address_api, with_active_session_mut};
use crate::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};
use crate::os_irq_ffi::{IRQ_CONTROL_TEST_LOCK, reset_host_irq_state_for_machine_reset};
use crate::timer3_ffi::{Timer_Start, reset_timer3_for_machine_reset};

const BRIGHTNESS_MAIN_SCREEN: u32 = 1;
const BRIGHTNESS_SUB_SCREEN: u32 = 2;
const BRIGHTNESS_BOTH_SCREENS: u32 = 3;
const ALL_PLANES: i32 = 0x3F;
const BRIGHTEN: u16 = 0x0080;
const DARKEN: u16 = 0x00C0;

/// Layout de `PlayTime` em include/play_time.h.
#[repr(C)]
#[derive(Debug, Default, PartialEq, Eq)]
struct PlayTime {
    hours: u16,
    minutes: u8,
    seconds: u8,
}

unsafe extern "C" {
    fn BrightnessController_StartTransition(
        step_count: u8,
        target: i16,
        start: i16,
        plane_mask: i32,
        screen_select: u32,
    );
    fn BrightnessController_Update();
    fn BrightnessController_IsTransitionComplete(screen_select: u32) -> i32;
    fn BrightnessController_ResetAllControllers();
    fn PlayTime_Start(play_time: *mut PlayTime);
    fn PlayTime_IncrementTimer();
    fn PlayTime_FlagNotStarted();
}

fn blend_registers(base: u32) -> (u16, u16) {
    with_active_session_mut(|session, _| {
        let read = |address| {
            session
                .read_u16_le(GuestMemoryDomain::Arm9, GuestAddress::new(address))
                .unwrap()
        };
        (read(base), read(base + 4))
    })
    .expect("sessão ARM9 ativa")
}

#[test]
fn original_brightness_controller_drives_bldcnt_and_bldy() {
    let _guard = IRQ_CONTROL_TEST_LOCK
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let mut session = GuestMemorySession::new(4096, 4096);
    let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
    let main = 0x0400_0050;
    let sub = 0x0400_1050;

    // Escurecimento divisível nas duas telas: 0 -> -16 em quatro passos.
    // SAFETY: a sessão está vinculada e o lock serializa os globais da unidade.
    unsafe {
        BrightnessController_ResetAllControllers();
        BrightnessController_StartTransition(4, -16, 0, ALL_PLANES, BRIGHTNESS_BOTH_SCREENS);
    }
    for level in [4, 8, 12, 16] {
        unsafe { BrightnessController_Update() };
        assert_eq!(blend_registers(main), (DARKEN | 0x3F, level));
        assert_eq!(blend_registers(sub), (DARKEN | 0x3F, level));
    }
    assert_eq!(
        unsafe { BrightnessController_IsTransitionComplete(BRIGHTNESS_BOTH_SCREENS) },
        1
    );

    // Resto distribuído pelo acumulador original: 0 -> 16 em três passos,
    // somente na tela principal.
    unsafe {
        BrightnessController_StartTransition(3, 16, 0, ALL_PLANES, BRIGHTNESS_MAIN_SCREEN);
    }
    for level in [5, 10, 16] {
        unsafe { BrightnessController_Update() };
        assert_eq!(blend_registers(main), (BRIGHTEN | 0x3F, level));
        assert_eq!(blend_registers(sub), (DARKEN | 0x3F, 16));
    }
    assert_eq!(
        unsafe { BrightnessController_IsTransitionComplete(BRIGHTNESS_SUB_SCREEN) },
        1
    );
    unsafe { BrightnessController_ResetAllControllers() };
}

#[test]
fn original_play_time_manager_accumulates_timer3_seconds() {
    let _guard = IRQ_CONTROL_TEST_LOCK
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let mut play_time = PlayTime {
        hours: 0,
        minutes: 0,
        seconds: 59,
    };

    Timer_Start();
    // SAFETY: `play_time` sobrevive até PlayTime_FlagNotStarted.
    unsafe { PlayTime_Start(&raw mut play_time) };
    sleep(Duration::from_millis(1100));
    unsafe { PlayTime_IncrementTimer() };
    let rolled_over = PlayTime {
        hours: 0,
        minutes: 1,
        seconds: 0,
    };
    assert_eq!(play_time, rolled_over);

    unsafe { PlayTime_FlagNotStarted() };
    sleep(Duration::from_millis(1100));
    unsafe { PlayTime_IncrementTimer() };
    assert_eq!(play_time, rolled_over);

    reset_timer3_for_machine_reset();
    reset_host_irq_state_for_machine_reset();
}
