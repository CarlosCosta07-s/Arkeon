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

/// Retorna o endereço guest base dos caracteres BGx (não um ponteiro host).
///
/// O endereço é um token DS de 32 bits. As primitivas MI traduzem esse token
/// através da sessão ativa e respeitam os bancos VRAM habilitados.
#[allow(non_snake_case)]
#[unsafe(export_name = "Arkeon_GX_GetBGCharAddress")]
pub extern "C" fn arkeon_gx_get_bg_char_address(engine: i32, bg: i32) -> u32 {
    let result = with_active_session_mut(|session, domain| {
        if domain != GuestMemoryDomain::Arm9 {
            return None;
        }
        bg_data_base(session, engine, bg, true)
    })
    .flatten();

    match result {
        Some(address) => address,
        None => {
            record_failure();
            0
        }
    }
}

pub(crate) fn read_source_buffer(
    session: &GuestMemorySession,
    domain: GuestMemoryDomain,
    source: *const u8,
    size: u32,
) -> Option<Vec<u8>> {
    if source.is_null() || size == 0 {
        return None;
    }

    let mut bytes = Vec::new();
    bytes.try_reserve_exact(size as usize).ok()?;
    bytes.resize(size as usize, 0);

    let pointer_value = source as usize;
    let is_guest_address = pointer_value <= u32::MAX as usize
        && (0x0200_0000..0x0800_0000).contains(&(pointer_value as u32));

    if is_guest_address {
        // A 32-bit address in a DS guest window is never dereferenced as a
        // host pointer. Read it through the active ARM9 memory map instead.
        session
            .read(domain, GuestAddress::new(pointer_value as u32), &mut bytes)
            .ok()?;
    } else {
        // SAFETY: for non-guest pointers, the Nitro C caller must provide a
        // readable host buffer of the requested length for the duration.
        let host_bytes = unsafe { slice::from_raw_parts(source, size as usize) };
        bytes.copy_from_slice(host_bytes);
    }

    Some(bytes)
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

    let result = with_active_session_mut(|session, domain| {
        if domain != GuestMemoryDomain::Arm9 {
            return false;
        }
        let Some(input) = read_source_buffer(session, domain, source, size) else {
            return false;
        };
        let Some(base) = bg_data_base(session, engine, bg, character_data) else {
            return false;
        };
        let Some(address) = base.checked_add(offset) else {
            return false;
        };
        let window_base = if engine == 0 {
            MAIN_BG_VRAM
        } else {
            SUB_BG_VRAM
        };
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
            .write(GuestMemoryDomain::Arm9, GuestAddress::new(address), &input)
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
        || offset
            .checked_add(size)
            .is_none_or(|end| end > BG_PALETTE_BYTES)
    {
        record_failure();
        return;
    }

    let base = if engine == 0 {
        MAIN_BG_PALETTE
    } else {
        SUB_BG_PALETTE
    };
    let result = with_active_session_mut(|session, domain| {
        if domain != GuestMemoryDomain::Arm9 {
            return false;
        }
        let Some(input) = read_source_buffer(session, domain, source.cast::<u8>(), size) else {
            return false;
        };
        session
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(base + offset),
                &input,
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

#[cfg(test)]
mod tests {
    use core::ffi::c_void;
    use std::sync::Mutex;

    use super::{
        MAIN_BG_CNT_BASE, MAIN_DISPCNT, SUB_BG_CNT_BASE, arkeon_gx_copy_bg_data,
        arkeon_gx_copy_bg_palette, arkeon_gx_get_bg_char_address, gx_bg_transfer_failure_count,
    };
    use crate::ds_address_ffi::{bind_ds_address_api, with_active_session_mut};
    use crate::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn read_guest(address: u32, output: &mut [u8]) {
        with_active_session_mut(|session, domain| {
            assert_eq!(domain, GuestMemoryDomain::Arm9);
            session
                .read(GuestMemoryDomain::Arm9, GuestAddress::new(address), output)
                .unwrap();
        })
        .expect("active ARM9 session");
    }

    #[test]
    fn bg_char_pointer_getters_return_nitro_guest_addresses_for_both_engines() {
        let _guard = TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        session
            .write_u32_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(MAIN_DISPCNT),
                2 << 24,
            )
            .unwrap();
        session
            .write_u16_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(MAIN_BG_CNT_BASE),
                1 << 2,
            )
            .unwrap();
        session
            .write_u16_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(SUB_BG_CNT_BASE + 2),
                3 << 2,
            )
            .unwrap();
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);

        assert_eq!(arkeon_gx_get_bg_char_address(0, 0), 0x0602_4000);
        assert_eq!(arkeon_gx_get_bg_char_address(1, 1), 0x0620_C000);
        assert_eq!(arkeon_gx_get_bg_char_address(2, 0), 0);
    }

    #[test]
    fn main_bg_char_and_screen_transfers_use_bgcnt_bases() {
        let _guard = TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        // Bank A is assigned to main BG VRAM (MST=1, enabled).
        session
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0400_0240),
                &[0x81],
            )
            .unwrap();
        let bg0cnt = (1_u16 << 2) | (2_u16 << 8);
        session
            .write_u16_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0400_0008),
                bg0cnt,
            )
            .unwrap();
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let chars = [0x11_u8, 0x22, 0x33, 0x44];
        let map = [0xA1_u8, 0xB2];

        arkeon_gx_copy_bg_data(0, 0, 0, 0x20, chars.as_ptr().cast(), chars.len() as u32);
        arkeon_gx_copy_bg_data(0, 0, 1, 0x10, map.as_ptr().cast(), map.len() as u32);

        let mut actual_chars = [0; 4];
        let mut actual_map = [0; 2];
        read_guest(0x0600_4020, &mut actual_chars);
        read_guest(0x0600_1010, &mut actual_map);
        assert_eq!(actual_chars, chars);
        assert_eq!(actual_map, map);
    }

    #[test]
    fn sub_bg_screen_transfer_uses_sub_engine_and_c_bank_mapping() {
        let _guard = TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        // Bank C is assigned to sub BG VRAM (MST=4, enabled).
        session
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0400_0242),
                &[0x84],
            )
            .unwrap();
        session
            .write_u16_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0400_1008),
                1_u16 << 8,
            )
            .unwrap();
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let map = [0x12_u8, 0x34];

        arkeon_gx_copy_bg_data(1, 0, 1, 0, map.as_ptr().cast(), map.len() as u32);

        let mut actual = [0; 2];
        read_guest(0x0620_0800, &mut actual);
        assert_eq!(actual, map);
    }

    #[test]
    fn bg_transfer_reads_guest_source_pointers_through_the_session() {
        let _guard = TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        session
            .allocate_region(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0200_0000),
                0x1000,
            )
            .unwrap();
        session
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0400_0240),
                &[0x81],
            )
            .unwrap();
        session
            .write_u16_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0400_0008),
                (1_u16 << 2) | (2_u16 << 8),
            )
            .unwrap();
        let source_bytes = [0x91_u8, 0x82, 0x73, 0x64];
        session
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0200_0100),
                &source_bytes,
            )
            .unwrap();
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);

        arkeon_gx_copy_bg_data(
            0,
            0,
            0,
            0x20,
            0x0200_0100usize as *const c_void,
            source_bytes.len() as u32,
        );

        let mut actual = [0; 4];
        read_guest(0x0600_4020, &mut actual);
        assert_eq!(actual, source_bytes);
    }

    #[test]
    fn bg_palette_transfer_selects_the_requested_engine() {
        let _guard = TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let main = [0x11_u8, 0x22];
        let sub = [0x33_u8, 0x44];

        arkeon_gx_copy_bg_palette(0, main.as_ptr().cast(), 0x10, 2);
        arkeon_gx_copy_bg_palette(1, sub.as_ptr().cast(), 0x10, 2);

        let mut actual_main = [0; 2];
        let mut actual_sub = [0; 2];
        read_guest(0x0500_0010, &mut actual_main);
        read_guest(0x0500_0410, &mut actual_sub);
        assert_eq!(actual_main, main);
        assert_eq!(actual_sub, sub);
    }

    #[test]
    fn invalid_engine_or_unaligned_transfer_fails_without_a_memory_write() {
        let _guard = TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let bytes = [0xCC_u8; 4];
        let failures_before = gx_bg_transfer_failure_count();

        arkeon_gx_copy_bg_data(2, 0, 0, 0, bytes.as_ptr().cast(), 4);
        arkeon_gx_copy_bg_palette(0, bytes.as_ptr().cast(), 1, 2);

        assert_eq!(gx_bg_transfer_failure_count(), failures_before + 2);
        let mut palette = [0; 2];
        read_guest(0x0500_0000, &mut palette);
        assert_eq!(palette, [0; 2]);
    }
}
