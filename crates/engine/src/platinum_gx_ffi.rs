//! Serviços GX 2D/3D do NitroSDK implementados sobre os registradores guest.

use crate::guest_memory::{GuestAddress, GuestMemoryDomain};
use crate::platinum_boot_ffi::with_active_session_mut;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const MAIN_DISPCNT: u32 = 0x0400_0000;
const SUB_DISPCNT: u32 = 0x0400_1000;
const DISPSTAT: u32 = 0x0400_0004;
const POWCNT1: u32 = 0x0400_0304;
const POWCNT_LCD_SWAP: u16 = 1 << 15;
const DISPSTAT_VBLANK_IRQ: u16 = 1 << 3;
const DISPSTAT_HBLANK_IRQ: u16 = 1 << 4;

static GX_INITIALIZED: AtomicBool = AtomicBool::new(false);
static GX_POWER_STATE: AtomicU32 = AtomicU32::new(0);
static API_FAILURES: AtomicU32 = AtomicU32::new(0);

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

#[cfg(test)]
mod tests {
    use super::gx_power_state;

    #[test]
    fn gx_power_readback_is_bounded_to_the_four_control_bits() {
        assert!(gx_power_state() & !0x0F == 0);
    }
}
