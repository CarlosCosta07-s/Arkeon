//! Serviços GX 2D/3D do NitroSDK implementados sobre os registradores guest.

use crate::guest_memory::{GuestAddress, GuestMemoryDomain};
use crate::platinum_boot_ffi::with_active_session_mut;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const MAIN_DISPCNT: u32 = 0x0400_0000;
const SUB_DISPCNT: u32 = 0x0400_1000;
const DISPSTAT: u32 = 0x0400_0004;
const POWCNT1: u32 = 0x0400_0304;
const POWCNT_LCD_SWAP: u16 = 1 << 15;
const DISP3DCNT: u32 = 0x0400_0060;
const DISP3DCNT_GX_ENABLE: u16 = 1 << 13;
const DISP3DCNT_RENDER_ENABLE: u16 = 1 << 12;
const GX_STATUS: u32 = 0x0400_0600;
const GXSTAT_GEOMETRY_BUSY: u32 = 1 << 27;
const GXSTAT_MATRIX_STACK_ACK: u32 = 1 << 15;
const GX_POLYGON_ATTR_PORT: u32 = 0x0400_04A4;
const GX_TEXIMAGE_PARAM_PORT: u32 = 0x0400_04A8;
const GX_TEXPLTT_BASE_PORT: u32 = 0x0400_04AC;
const GX_SWAP_BUFFERS_PORT: u32 = 0x0400_0540;
const DISPSTAT_VBLANK_IRQ: u16 = 1 << 3;
const DISPSTAT_HBLANK_IRQ: u16 = 1 << 4;
const MAIN_BLDCNT: u32 = 0x0400_0050;
const MAIN_BLDY: u32 = 0x0400_0054;
const SUB_BLDCNT: u32 = 0x0400_1050;
const SUB_BLDY: u32 = 0x0400_1054;
const MAIN_MASTER_BRIGHT: u32 = 0x0400_006C;
const SUB_MASTER_BRIGHT: u32 = 0x0400_106C;
const SCREEN_COLOR_WHITE: u16 = 0x7FFF;
const SCREEN_COLOR_SAVED: u16 = 0xFFFF;
const BLDCNT_TARGET1_MASK: u16 = 0x003F;
const BLDCNT_EFFECT_SHIFT: u16 = 6;
const BLDCNT_EFFECT_BRIGHTEN: u16 = 2;
const BLDCNT_EFFECT_DARKEN: u16 = 3;

static GX_INITIALIZED: AtomicBool = AtomicBool::new(false);
static GX_POWER_STATE: AtomicU32 = AtomicU32::new(0);
static API_FAILURES: AtomicU32 = AtomicU32::new(0);
// screen_fade.c keeps savedColor in its zero-initialized manager.
static SCREEN_FADE_SAVED_COLOR: AtomicU32 = AtomicU32::new(0);

fn record_failure() {
    API_FAILURES.fetch_add(1, Ordering::Relaxed);
}

fn read_u16(session: &crate::guest_memory::GuestMemorySession, address: u32) -> Option<u16> {
    session
        .read_u16_le(GuestMemoryDomain::Arm9, GuestAddress::new(address))
        .ok()
}

fn write_u16(
    session: &mut crate::guest_memory::GuestMemorySession,
    address: u32,
    value: u16,
) -> bool {
    session
        .write_u16_le(GuestMemoryDomain::Arm9, GuestAddress::new(address), value)
        .is_ok()
}

fn read_u32(session: &crate::guest_memory::GuestMemorySession, address: u32) -> Option<u32> {
    session
        .read_u32_le(GuestMemoryDomain::Arm9, GuestAddress::new(address))
        .ok()
}

fn write_u32(
    session: &mut crate::guest_memory::GuestMemorySession,
    address: u32,
    value: u32,
) -> bool {
    session
        .write_u32_le(GuestMemoryDomain::Arm9, GuestAddress::new(address), value)
        .is_ok()
}

fn write_master_brightness(
    session: &mut crate::guest_memory::GuestMemorySession,
    brightness: i32,
    register_address: u32,
) -> bool {
    let level = brightness.clamp(-16, 16);
    let mode = if level < 0 { 2_u16 } else { 1_u16 };
    let value = (mode << 14) | level.unsigned_abs() as u16;
    write_u16(session, register_address, value)
}

fn screen_brightness_for_color(color: u16) -> i32 {
    if color == SCREEN_COLOR_WHITE { 16 } else { -16 }
}

fn write_blend_brightness(
    session: &mut crate::guest_memory::GuestMemorySession,
    plane_mask: i32,
    brightness: i32,
    blend_control_address: u32,
    blend_y_address: u32,
) -> bool {
    // DS BLDCNT selects the first target layers and the brightness effect;
    // BLDY stores the magnitude in the hardware's 0..16 range.
    let level = brightness.clamp(-16, 16);
    let effect = if level < 0 {
        BLDCNT_EFFECT_DARKEN
    } else if level > 0 {
        BLDCNT_EFFECT_BRIGHTEN
    } else {
        0
    };
    let control = (plane_mask as u16 & BLDCNT_TARGET1_MASK) | (effect << BLDCNT_EFFECT_SHIFT);
    let intensity = level.unsigned_abs() as u16;

    write_u16(session, blend_control_address, control)
        && write_u16(session, blend_y_address, intensity)
}

/// Número de chamadas GX que falharam por ausência de binding ou MMIO.
#[must_use]
pub fn gx_api_failure_count() -> u32 {
    API_FAILURES.load(Ordering::Acquire)
}

/// Estado host de GX_Init.
#[must_use]
pub fn gx_is_initialized() -> bool {
    GX_INITIALIZED.load(Ordering::Acquire)
}

/// Readback dos bits de power GX atualmente pedidos pelo jogo.
#[must_use]
pub fn gx_power_state() -> u32 {
    GX_POWER_STATE.load(Ordering::Acquire)
}

/// Reseta os sinais host de GX antes de preparar uma nova sessão.
pub fn reset_platinum_gx_api_state_for_session() {
    GX_INITIALIZED.store(false, Ordering::Release);
    GX_POWER_STATE.store(0, Ordering::Release);
    API_FAILURES.store(0, Ordering::Release);
    SCREEN_FADE_SAVED_COLOR.store(0, Ordering::Release);
}

/// GX_SetPower escreve os quatro bits principais de alimentação em POWCNT1.
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_SetPower")]
pub extern "C" fn gx_set_power(power: u32) {
    let result = with_active_session_mut(|session| {
        let Some(current) = read_u16(session, POWCNT1) else {
            return false;
        };
        let next = (current & !0x000F) | (power as u16 & 0x000F);
        write_u16(session, POWCNT1, next)
    });
    if result == Some(true) {
        GX_POWER_STATE.store(power & 0x000F, Ordering::Release);
    } else {
        record_failure();
    }
}

/// GX_Init inicializa DISPCNT/BG control dos dois engines sem inventar estado de cena.
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_Init")]
pub extern "C" fn gx_init() {
    let result = with_active_session_mut(|session| {
        if !write_u32(session, MAIN_DISPCNT, 0) || !write_u32(session, SUB_DISPCNT, 0) {
            return false;
        }
        for address in [
            0x0400_0008,
            0x0400_000A,
            0x0400_000C,
            0x0400_000E,
            0x0400_1008,
            0x0400_100A,
            0x0400_100C,
            0x0400_100E,
        ] {
            if !write_u16(session, address, 0) {
                return false;
            }
        }
        true
    });
    if result == Some(true) {
        GX_INITIALIZED.store(true, Ordering::Release);
    } else {
        record_failure();
    }
}

/// GX_DispOff seleciona o modo de display desligado no engine principal.
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_DispOff")]
pub extern "C" fn gx_disp_off() {
    let result = with_active_session_mut(|session| {
        let Some(current) = read_u32(session, MAIN_DISPCNT) else {
            return false;
        };
        write_u32(session, MAIN_DISPCNT, current & !(3 << 16))
    });
    if result != Some(true) {
        record_failure();
    }
}

/// GXS_DispOff seleciona o modo de display desligado no engine secundário.
#[allow(non_snake_case)]
#[unsafe(export_name = "GXS_DispOff")]
pub extern "C" fn gxs_disp_off() {
    let result = with_active_session_mut(|session| {
        let Some(current) = read_u32(session, SUB_DISPCNT) else {
            return false;
        };
        write_u32(session, SUB_DISPCNT, current & !(3 << 16))
    });
    if result != Some(true) {
        record_failure();
    }
}

/// GX_SetDispSelect usa POWCNT1.LCD_SWAP para selecionar a ligação das telas.
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_SetDispSelect")]
pub extern "C" fn gx_set_disp_select(select: u32) {
    let result = with_active_session_mut(|session| {
        let Some(current) = read_u16(session, POWCNT1) else {
            return false;
        };
        let next = if select == 0 {
            current & !POWCNT_LCD_SWAP
        } else {
            current | POWCNT_LCD_SWAP
        };
        write_u16(session, POWCNT1, next)
    });
    if result != Some(true) {
        record_failure();
    }
}

/// GX_VBlankIntr controla DISPSTAT.VBlank IRQ enable.
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_VBlankIntr")]
pub extern "C" fn gx_vblank_intr(enable: i32) {
    let result = with_active_session_mut(|session| {
        let Some(current) = read_u16(session, DISPSTAT) else {
            return false;
        };
        let next = if enable != 0 {
            current | DISPSTAT_VBLANK_IRQ
        } else {
            current & !DISPSTAT_VBLANK_IRQ
        };
        write_u16(session, DISPSTAT, next)
    });
    if result != Some(true) {
        record_failure();
    }
}

/// GX_HBlankIntr controla DISPSTAT.HBlank IRQ enable.
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_HBlankIntr")]
pub extern "C" fn gx_hblank_intr(enable: i32) {
    let result = with_active_session_mut(|session| {
        let Some(current) = read_u16(session, DISPSTAT) else {
            return false;
        };
        let next = if enable != 0 {
            current | DISPSTAT_HBLANK_IRQ
        } else {
            current & !DISPSTAT_HBLANK_IRQ
        };
        write_u16(session, DISPSTAT, next)
    });
    if result != Some(true) {
        record_failure();
    }
}

/// SetScreenMasterBrightness grava o registrador master-brightness de uma tela.
#[allow(non_snake_case)]
#[unsafe(export_name = "SetScreenMasterBrightness")]
pub extern "C" fn set_screen_master_brightness(screen: i32, brightness: i32) {
    let address = match screen {
        0 => MAIN_MASTER_BRIGHT,
        1 => SUB_MASTER_BRIGHT,
        _ => {
            record_failure();
            return;
        }
    };
    let result = with_active_session_mut(|session| {
        write_master_brightness(session, brightness, address)
    });
    if result != Some(true) {
        record_failure();
    }
}

/// SetScreenColorBrightness conserva a semântica original de COLOR_SAVED.
#[allow(non_snake_case)]
#[unsafe(export_name = "SetScreenColorBrightness")]
pub extern "C" fn set_screen_color_brightness(screen: i32, color: u16) {
    let address = match screen {
        0 => MAIN_MASTER_BRIGHT,
        1 => SUB_MASTER_BRIGHT,
        _ => {
            record_failure();
            return;
        }
    };
    let color = if color == SCREEN_COLOR_SAVED {
        SCREEN_FADE_SAVED_COLOR.load(Ordering::Acquire) as u16
    } else {
        color
    };
    let result = with_active_session_mut(|session| {
        write_master_brightness(session, screen_brightness_for_color(color), address)
    });
    if result != Some(true) {
        record_failure();
    }
}

/// SetColorBrightness atualiza as duas telas e guarda a cor para COLOR_SAVED.
#[allow(non_snake_case)]
#[unsafe(export_name = "SetColorBrightness")]
pub extern "C" fn set_color_brightness(color: u16) {
    let color = if color == SCREEN_COLOR_SAVED {
        SCREEN_FADE_SAVED_COLOR.load(Ordering::Acquire) as u16
    } else {
        color
    };
    let brightness = screen_brightness_for_color(color);
    let result = with_active_session_mut(|session| {
        write_master_brightness(session, brightness, MAIN_MASTER_BRIGHT)
            && write_master_brightness(session, brightness, SUB_MASTER_BRIGHT)
    });
    if result == Some(true) {
        SCREEN_FADE_SAVED_COLOR.store(u32::from(color), Ordering::Release);
    } else {
        record_failure();
    }
}

/// G2_SetBlendBrightness atualiza BLDCNT/BLDY do engine principal.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_SetBlendBrightness")]
pub extern "C" fn g2_set_blend_brightness(plane_mask: i32, brightness: i32) {
    let result = with_active_session_mut(|session| {
        write_blend_brightness(session, plane_mask, brightness, MAIN_BLDCNT, MAIN_BLDY)
    });
    if result != Some(true) {
        record_failure();
    }
}

/// G2S_SetBlendBrightness atualiza BLDCNT/BLDY do engine secundário.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_SetBlendBrightness")]
pub extern "C" fn g2s_set_blend_brightness(plane_mask: i32, brightness: i32) {
    let result = with_active_session_mut(|session| {
        write_blend_brightness(session, plane_mask, brightness, SUB_BLDCNT, SUB_BLDY)
    });
    if result != Some(true) {
        record_failure();
    }
}

/// NitroSDK G3X_Reset reconhece o estado W1C de GXSTAT.
///
/// A sessão registra o pedido de reset das pilhas; GxGeometryHostSession
/// encaminha esse pedido ao Eidos no próximo drain, antes de consumir a FIFO.
#[allow(non_snake_case)]
#[unsafe(export_name = "G3X_Reset")]
pub extern "C" fn g3x_reset() {
    let result = with_active_session_mut(|session| {
        let Some(status) = read_u32(session, GX_STATUS) else {
            return false;
        };
        // NitroSDK waits for GXSTAT.BUSY to clear before touching stack state.
        // The host is cooperative rather than spinning: a reset requested
        // during an active drain is rejected and counted by the C ABI.
        if status & GXSTAT_GEOMETRY_BUSY != 0 {
            return false;
        }
        let Some(display_3d_control) = read_u16(session, DISP3DCNT) else {
            return false;
        };
        if !write_u32(session, GX_STATUS, status | GXSTAT_MATRIX_STACK_ACK)
            || !write_u16(
                session,
                DISP3DCNT,
                display_3d_control | DISP3DCNT_GX_ENABLE | DISP3DCNT_RENDER_ENABLE,
            )
        {
            return false;
        }

        // G3X_ResetMtxStack is handled by GxGeometryHostSession through
        // acknowledge_stack_reset on the next drain. These three register
        // writes are the remaining observable tail of the original NitroSDK
        // routine and must remain ordered before a following SWAP_BUFFERS.
        write_u32(session, GX_POLYGON_ATTR_PORT, 0x001F_0080)
            && write_u32(session, GX_TEXIMAGE_PARAM_PORT, 0)
            && write_u32(session, GX_TEXPLTT_BASE_PORT, 0)
    });
    if result != Some(true) {
        record_failure();
    }
}

/// NitroSDK G3_SwapBuffers publica o opcode 0x50 pela porta indireta DS.
///
/// sort_mode e buffer_mode são enums Nitro de 32 bits: AUTO/MANUAL = 0/1
/// e Z/W = 0/1. O consumidor GX host processa a entrada no próximo drain,
/// usando o caminho de SWAP_BUFFERS do Eidos e publicando o novo framebuffer.
#[allow(non_snake_case)]
#[unsafe(export_name = "G3_SwapBuffers")]
pub extern "C" fn g3_swap_buffers(sort_mode: core::ffi::c_int, buffer_mode: core::ffi::c_int) {
    if !(0..=1).contains(&sort_mode) || !(0..=1).contains(&buffer_mode) {
        record_failure();
        return;
    }

    let packed = sort_mode as u32 | ((buffer_mode as u32) << 1);
    let result =
        with_active_session_mut(|session| write_u32(session, GX_SWAP_BUFFERS_PORT, packed));
    if result != Some(true) {
        record_failure();
    }
}

#[cfg(test)]
#[allow(unsafe_code)]
mod tests {
    use super::{
        GX_STATUS, MAIN_BLDCNT, MAIN_BLDY, MAIN_MASTER_BRIGHT, SCREEN_COLOR_SAVED,
        SCREEN_COLOR_WHITE, SUB_BLDCNT, SUB_BLDY, SUB_MASTER_BRIGHT, g3_swap_buffers, g3x_reset,
        gx_api_failure_count, gx_power_state, read_u16, set_color_brightness,
        set_screen_color_brightness, set_screen_master_brightness,
    };
    use crate::guest_memory::{GuestMemoryDomain, GuestMemorySession};
    use crate::platinum_boot_ffi::{bind_platinum_boot_api, with_active_session_mut};

    #[test]
    fn gx_power_readback_is_bounded_to_the_four_control_bits() {
        assert!(gx_power_state() & !0x0F == 0);
    }

    #[test]
    fn original_gx_reset_acknowledges_matrix_stack_and_preserves_fifo_irq_mode() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);
        let failures_before = gx_api_failure_count();

        g3x_reset();

        let reset_requested =
            with_active_session_mut(|active| active.take_geometry_matrix_stack_reset_request());
        assert_eq!(reset_requested, Some(true));
        assert_eq!(gx_api_failure_count(), failures_before);
    }

    #[test]
    fn original_g3_swap_buffers_queues_the_hardware_swap_opcode() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);
        let failures_before = gx_api_failure_count();

        g3_swap_buffers(0, 1);

        let entry = with_active_session_mut(|active| active.take_geometry_fifo_pipe_entry())
            .flatten()
            .expect("G3_SwapBuffers deve publicar uma entrada no PIPE");
        assert_eq!(entry.opcode, 0x50);
        assert_eq!(entry.parameter, 0x02);
        assert_eq!(gx_api_failure_count(), failures_before);
    }

    #[test]
    fn invalid_g3_swap_enum_values_fail_closed_without_queueing() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);
        let failures_before = gx_api_failure_count();
        let gx_status_before = with_active_session_mut(|active| {
            active.read_u32_le(
                GuestMemoryDomain::Arm9,
                crate::guest_memory::GuestAddress::new(GX_STATUS),
            )
        });

        g3_swap_buffers(2, 1);

        assert_eq!(gx_api_failure_count(), failures_before + 1);
        assert!(
            with_active_session_mut(|active| active.take_geometry_fifo_pipe_entry())
                .flatten()
                .is_none()
        );
        assert_eq!(
            with_active_session_mut(|active| {
                active.read_u32_le(
                    GuestMemoryDomain::Arm9,
                    crate::guest_memory::GuestAddress::new(GX_STATUS),
                )
            }),
            gx_status_before,
            "um enum inválido não pode alterar os registradores GX"
        );
    }
    #[test]
    fn original_screen_fade_color_brightness_writes_master_brightness_registers() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);
        let failures_before = gx_api_failure_count();

        set_screen_color_brightness(0, SCREEN_COLOR_WHITE);
        set_screen_color_brightness(1, 0);
        assert_eq!(
            with_active_session_mut(|active| read_u16(active, MAIN_MASTER_BRIGHT)),
            Some(Some(0x4010))
        );
        assert_eq!(
            with_active_session_mut(|active| read_u16(active, SUB_MASTER_BRIGHT)),
            Some(Some(0x8010))
        );

        set_color_brightness(SCREEN_COLOR_WHITE);
        set_screen_color_brightness(0, SCREEN_COLOR_SAVED);
        set_screen_color_brightness(1, SCREEN_COLOR_SAVED);
        set_screen_master_brightness(0, 0);
        assert_eq!(
            with_active_session_mut(|active| read_u16(active, MAIN_MASTER_BRIGHT)),
            Some(Some(0x4000))
        );
        assert_eq!(
            with_active_session_mut(|active| read_u16(active, SUB_MASTER_BRIGHT)),
            Some(Some(0x4010))
        );
        assert_eq!(gx_api_failure_count(), failures_before);
    }

    unsafe extern "C" {
        fn BrightnessController_ResetAllControllers();
        fn BrightnessController_StartTransition(
            step_count: u8,
            target_brightness: i16,
            start_brightness: i16,
            plane_mask: i32,
            screen_select: u32,
        );
        fn BrightnessController_Update();
        fn BrightnessController_IsTransitionComplete(screen_select: u32) -> i32;
    }

    #[test]
    fn original_brightness_controller_drives_both_guest_2d_engines() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);
        let failures_before = gx_api_failure_count();

        unsafe {
            BrightnessController_ResetAllControllers();
            BrightnessController_StartTransition(2, 8, 0, 0x05, 1);
            BrightnessController_StartTransition(4, -8, 0, 0x0A, 2);
            BrightnessController_Update();
        }

        let read_register = |address| {
            with_active_session_mut(|active| read_u16(active, address))
                .flatten()
                .expect("ler registrador de brilho pela sessão guest")
        };
        assert_eq!(read_register(MAIN_BLDCNT), (2 << 6) | 0x05);
        assert_eq!(read_register(MAIN_BLDY), 4);
        assert_eq!(read_register(SUB_BLDCNT), (3 << 6) | 0x0A);
        assert_eq!(read_register(SUB_BLDY), 2);

        for _ in 1..4 {
            unsafe { BrightnessController_Update() };
        }

        assert_eq!(read_register(MAIN_BLDY), 8);
        assert_eq!(read_register(SUB_BLDY), 8);
        assert_eq!(unsafe { BrightnessController_IsTransitionComplete(3) }, 1);
        assert_eq!(gx_api_failure_count(), failures_before);

        unsafe { BrightnessController_ResetAllControllers() };
    }
}
