//! Session-bound Nitro BG transfers to VRAM and palette devices.
//!
//! Destination addresses come from DISPCNT/BGxCNT and writes are routed
//! through the active session dispatcher. Unmapped pages remain inaccessible
//! and discontiguous guest pages are never exposed as a fake host pointer.

use core::ffi::c_void;
use core::slice;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::ds_address_ffi::with_active_session_mut;
use crate::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};

const MAIN_DISPCNT: u32 = 0x0400_0000;
const SUB_DISPCNT: u32 = 0x0400_1000;
const MAIN_BG_CNT_BASE: u32 = 0x0400_0008;
const SUB_BG_CNT_BASE: u32 = 0x0400_1008;
const MAIN_BG_VRAM: u32 = 0x0600_0000;
const SUB_BG_VRAM: u32 = 0x0620_0000;
const MAIN_BG_VRAM_BYTES: u32 = 0x0008_0000;
const SUB_BG_VRAM_BYTES: u32 = 0x0002_0000;
const MAIN_BG_PALETTE: u32 = 0x0500_0000;
const SUB_BG_PALETTE: u32 = 0x0500_0400;
const BG_PALETTE_BYTES: u32 = 0x0200;
const MAX_TRANSFER_BYTES: u32 = 0x0008_0000;

static TRANSFER_FAILURES: AtomicU64 = AtomicU64::new(0);

fn record_failure() {
    TRANSFER_FAILURES.fetch_add(1, Ordering::Relaxed);
}

/// Número acumulado de transferências BG recusadas por binding, endereço ou limites.
#[must_use]
pub fn gx_bg_transfer_failure_count() -> u64 {
    TRANSFER_FAILURES.load(Ordering::Acquire)
}

/// Reseta o contador de falhas BG antes de preparar uma nova sessão.
pub fn reset_gx_bg_transfer_state_for_session() {
    TRANSFER_FAILURES.store(0, Ordering::Release);
}

fn read_u16(session: &GuestMemorySession, address: u32) -> Option<u16> {
    session
        .read_u16_le(GuestMemoryDomain::Arm9, GuestAddress::new(address))
        .ok()
}

fn read_u32(session: &GuestMemorySession, address: u32) -> Option<u32> {
    session
        .read_u32_le(GuestMemoryDomain::Arm9, GuestAddress::new(address))
        .ok()
}

fn bg_data_base(
    session: &GuestMemorySession,
    engine: i32,
    bg: i32,
    character_data: bool,
) -> Option<u32> {
    if !(0..=1).contains(&engine) || !(0..=3).contains(&bg) {
        return None;
    }

    let (dispcnt_address, bgcnt_base, vram_base) = if engine == 0 {
        (MAIN_DISPCNT, MAIN_BG_CNT_BASE, MAIN_BG_VRAM)
    } else {
        (SUB_DISPCNT, SUB_BG_CNT_BASE, SUB_BG_VRAM)
    };
    let dispcnt = read_u32(session, dispcnt_address)?;
    let bgcnt = read_u16(session, bgcnt_base + (bg as u32) * 2)?;
    let bg_mode = dispcnt & 0x7;
    let color_mode_256 = bgcnt & (1 << 7) != 0;
    let screen_base = u32::from((bgcnt >> 8) & 0x1F);
    let char_base = u32::from((bgcnt >> 2) & 0xF);

    if character_data {
        let valid = match bg {
            0 | 1 => true,
            2 => bg_mode < 5 || !color_mode_256,
            3 => bg_mode < 3 || (bg_mode < 6 && !color_mode_256),
            _ => false,
        };
        if !valid {
            return None;
        }
        let global_char_offset = if engine == 0 {
            ((dispcnt >> 24) & 0x7) * 0x1_0000
        } else {
            0
        };
        return vram_base
            .checked_add(global_char_offset)?
            .checked_add(char_base * 0x4000);
    }

    let global_screen_offset = if engine == 0 {
        ((dispcnt >> 27) & 0x7) * 0x1_0000
    } else {
        0
    };
    let block_offset = match bg {
        0 | 1 => global_screen_offset + screen_base * 0x800,
        2 => match bg_mode {
            0..=4 => global_screen_offset + screen_base * 0x800,
            5 if color_mode_256 => screen_base * 0x4000,
            5 => global_screen_offset + screen_base * 0x800,
            6 if engine == 0 => 0,
            _ => return None,
        },
        3 => match bg_mode {
            0..=2 => global_screen_offset + screen_base * 0x800,
            3..=5 if color_mode_256 => screen_base * 0x4000,
            3..=5 => global_screen_offset + screen_base * 0x800,
            _ => return None,
        },
        _ => return None,
    };
    vram_base.checked_add(block_offset)
}

fn copy_source_to_session(
    engine: i32,
    bg: i32,
    character_data: bool,
    offset: u32,
    source: *const u8,
    size: u32,
) -> bool {
    if size == 0 || size > MAX_TRANSFER_BYTES || source.is_null() {
        return false;
    }
    let alignment = if character_data { 4 } else { 2 };
    if !offset.is_multiple_of(alignment) || !size.is_multiple_of(alignment) {
        return false;
    }

    // SAFETY: the Nitro C caller owns a readable source buffer of this bounded
    // length for the duration of the call.
    let input = unsafe { slice::from_raw_parts(source, size as usize) };
    let result = with_active_session_mut(|session, domain| {
        if domain != GuestMemoryDomain::Arm9 {
            return false;
        }
        let Some(base) = bg_data_base(session, engine, bg, character_data) else {
            return false;
        };
        let Some(address) = base.checked_add(offset) else {
            return false;
        };
        let window_base = if engine == 0 { MAIN_BG_VRAM } else { SUB_BG_VRAM };
        let window_size = if engine == 0 {
            MAIN_BG_VRAM_BYTES
        } else {
            SUB_BG_VRAM_BYTES
        };
        let Some(relative) = address.checked_sub(window_base) else {
            return false;
        };
        let Some(end) = relative.checked_add(size) else {
            return false;
        };
        if end > window_size {
            return false;
        }
        session
            .write(GuestMemoryDomain::Arm9, GuestAddress::new(address), input)
            .is_ok()
    });
    result == Some(true)
}

/// Nitro GX BG copy adapter. Engine is 0=main/1=sub; kind is 0=char/1=screen.
#[allow(non_snake_case)]
#[unsafe(export_name = "Arkeon_GX_CopyBGData")]
pub extern "C" fn arkeon_gx_copy_bg_data(
    engine: i32,
    bg: i32,
    kind: i32,
    offset: u32,
    source: *const c_void,
    size: u32,
) {
    if !(0..=1).contains(&kind)
        || !copy_source_to_session(engine, bg, kind == 0, offset, source.cast::<u8>(), size)
    {
        record_failure();
    }
}

/// Copia uma paleta BG para o espaço físico principal ou secundário.
#[allow(non_snake_case)]
#[unsafe(export_name = "Arkeon_GX_CopyBGPalette")]
pub extern "C" fn arkeon_gx_copy_bg_palette(
    engine: i32,
    source: *const c_void,
    offset: u32,
    size: u32,
) {
    if !(0..=1).contains(&engine)
        || source.is_null()
        || size == 0
        || size > BG_PALETTE_BYTES
        || !offset.is_multiple_of(2)
        || !size.is_multiple_of(2)
        || offset.checked_add(size).is_none_or(|end| end > BG_PALETTE_BYTES)
    {
        record_failure();
        return;
    }

    // SAFETY: the Nitro C caller provides a readable palette buffer for size
    // bytes. The copy is bounded to one 512-byte BG palette bank.
    let input = unsafe { slice::from_raw_parts(source.cast::<u8>(), size as usize) };
    let base = if engine == 0 { MAIN_BG_PALETTE } else { SUB_BG_PALETTE };
    let result = with_active_session_mut(|session, domain| {
        domain == GuestMemoryDomain::Arm9
            && session
                .write(
                    GuestMemoryDomain::Arm9,
                    GuestAddress::new(base + offset),
                    input,
                )
                .is_ok()
    });
    if result != Some(true) {
        record_failure();
    }
}

/// DC_FlushRange não precisa de writeback em memória host coerente.
#[allow(non_snake_case)]
#[unsafe(export_name = "DC_FlushRange")]
pub extern "C" fn dc_flush_range(_address: *const c_void, _size: u32) {}
