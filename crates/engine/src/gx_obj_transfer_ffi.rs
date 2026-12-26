//! Session-bound Nitro OBJ character, OBJ palette and OAM transfers.
//!
//! These are the destination primitives behind `GX_LoadOBJ`, `GX_LoadOBJPltt`
//! and `GX_LoadOAM` (and their `GXS_` sub-engine twins). Like the BG transfers
//! in [`crate::gx_bg_transfer_ffi`], every write goes through the active ARM9
//! session so VRAM bank mapping is honoured. As on hardware, a write to a
//! window whose bank is not mapped is discarded by the memory map (it is not
//! an error and is not stored in a substitute host buffer); only invalid
//! arguments, out-of-window ranges and a missing ARM9 binding are counted as
//! failures.
//!
//! Address windows (engine 0 = main, engine 1 = sub):
//!
//! | Destination  | Main                         | Sub                          |
//! |--------------|------------------------------|------------------------------|
//! | OBJ VRAM     | `0x0640_0000`, 256 KiB       | `0x0660_0000`, 128 KiB       |
//! | OBJ palette  | `0x0500_0200`, 512 bytes     | `0x0500_0600`, 512 bytes     |
//! | OAM          | `0x0700_0000`, 1 KiB         | `0x0700_0400`, 1 KiB         |
//!
//! The windows are public hardware layout facts (GBATEK / libnds register
//! documentation); the implementation is Arkeon's own.

use core::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::ds_address_ffi::with_active_session_mut;
use crate::guest_memory::{GuestAddress, GuestMemoryDomain};
use crate::gx_bg_transfer_ffi::read_source_buffer;

const MAIN_OBJ_VRAM: u32 = 0x0640_0000;
const SUB_OBJ_VRAM: u32 = 0x0660_0000;
const MAIN_OBJ_VRAM_BYTES: u32 = 0x0004_0000;
const SUB_OBJ_VRAM_BYTES: u32 = 0x0002_0000;
const MAIN_OBJ_PALETTE: u32 = 0x0500_0200;
const SUB_OBJ_PALETTE: u32 = 0x0500_0600;
const OBJ_PALETTE_BYTES: u32 = 0x0200;
const MAIN_OAM: u32 = 0x0700_0000;
const SUB_OAM: u32 = 0x0700_0400;
const OAM_BYTES: u32 = 0x0400;

static OBJ_TRANSFER_FAILURES: AtomicU64 = AtomicU64::new(0);

fn record_failure() {
    OBJ_TRANSFER_FAILURES.fetch_add(1, Ordering::Relaxed);
}

/// Cumulative number of OBJ/OAM transfers refused for binding, address or bounds.
#[must_use]
pub fn gx_obj_transfer_failure_count() -> u64 {
    OBJ_TRANSFER_FAILURES.load(Ordering::Acquire)
}

/// Clears the OBJ transfer failure counter before preparing a new session.
pub fn reset_gx_obj_transfer_state_for_session() {
    OBJ_TRANSFER_FAILURES.store(0, Ordering::Release);
}

/// Validates a window-relative transfer and writes it through the active session.
fn copy_to_window(
    engine: i32,
    window: [u32; 2],
    capacity: [u32; 2],
    alignment: u32,
    offset: u32,
    source: *const c_void,
    size: u32,
) -> bool {
    if !(0..=1).contains(&engine)
        || source.is_null()
        || size == 0
        || !offset.is_multiple_of(alignment)
        || !size.is_multiple_of(alignment)
    {
        return false;
    }
    let index = engine as usize;
    let Some(end) = offset.checked_add(size) else {
        return false;
    };
    if end > capacity[index] {
        return false;
    }
    let address = window[index] + offset;

    with_active_session_mut(|session, domain| {
        if domain != GuestMemoryDomain::Arm9 {
            return false;
        }
        let Some(input) = read_source_buffer(session, domain, source.cast::<u8>(), size) else {
            return false;
        };
        session
            .write(GuestMemoryDomain::Arm9, GuestAddress::new(address), &input)
            .is_ok()
    }) == Some(true)
}

/// `GX_LoadOBJ` / `GXS_LoadOBJ`: copies character data into OBJ VRAM.
#[allow(non_snake_case)]
#[unsafe(export_name = "Arkeon_Engine_GX_CopyOBJData")]
pub extern "C" fn arkeon_gx_copy_obj_data(
    engine: i32,
    offset: u32,
    source: *const c_void,
    size: u32,
) {
    if !copy_to_window(
        engine,
        [MAIN_OBJ_VRAM, SUB_OBJ_VRAM],
        [MAIN_OBJ_VRAM_BYTES, SUB_OBJ_VRAM_BYTES],
        4,
        offset,
        source,
        size,
    ) {
        record_failure();
    }
}

/// `GX_LoadOBJPltt` / `GXS_LoadOBJPltt`: copies colours into OBJ palette RAM.
#[allow(non_snake_case)]
#[unsafe(export_name = "Arkeon_Engine_GX_CopyOBJPalette")]
pub extern "C" fn arkeon_gx_copy_obj_palette(
    engine: i32,
    source: *const c_void,
    offset: u32,
    size: u32,
) {
    if !copy_to_window(
        engine,
        [MAIN_OBJ_PALETTE, SUB_OBJ_PALETTE],
        [OBJ_PALETTE_BYTES, OBJ_PALETTE_BYTES],
        2,
        offset,
        source,
        size,
    ) {
        record_failure();
    }
}

/// `GX_LoadOAM` / `GXS_LoadOAM`: copies attribute entries into OAM. Halfword
/// granularity (alignment 2) lets the g2d OAM manager write single affine words.
#[allow(non_snake_case)]
#[unsafe(export_name = "Arkeon_Engine_GX_CopyOAM")]
pub extern "C" fn arkeon_gx_copy_oam(engine: i32, source: *const c_void, offset: u32, size: u32) {
    if !copy_to_window(
        engine,
        [MAIN_OAM, SUB_OAM],
        [OAM_BYTES, OAM_BYTES],
        2,
        offset,
        source,
        size,
    ) {
        record_failure();
    }
}

/// Registers the session-bound OBJ/OAM transfers behind the host NNS G2D ABI.
/// The callbacks remain valid for the process lifetime; each call resolves the
/// current thread's GuestMemorySession binding.
pub(crate) fn install_nns_g2d_obj_transfer_callbacks() {
    unsafe extern "C" {
        fn Arkeon_NNS_G2dSetObjTransferCallbacks(
            copy_data: Option<extern "C" fn(i32, u32, *const c_void, u32)>,
            copy_palette: Option<extern "C" fn(i32, *const c_void, u32, u32)>,
            copy_oam: Option<extern "C" fn(i32, *const c_void, u32, u32)>,
        );
    }

    // SAFETY: the C bridge stores only static Rust function pointers.
    unsafe {
        Arkeon_NNS_G2dSetObjTransferCallbacks(
            Some(arkeon_gx_copy_obj_data),
            Some(arkeon_gx_copy_obj_palette),
            Some(arkeon_gx_copy_oam),
        );
    }
}

#[cfg(test)]
mod tests {
    use core::ffi::c_void;
    use std::sync::Mutex;

    use super::{
        arkeon_gx_copy_oam, arkeon_gx_copy_obj_data, arkeon_gx_copy_obj_palette,
        gx_obj_transfer_failure_count,
    };
    use crate::ds_address_ffi::{bind_ds_address_api, with_active_session_mut};
    use crate::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn lock() -> std::sync::MutexGuard<'static, ()> {
        TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn read_guest(address: u32, output: &mut [u8]) {
        with_active_session_mut(|session, domain| {
            assert_eq!(domain, GuestMemoryDomain::Arm9);
            session
                .read(GuestMemoryDomain::Arm9, GuestAddress::new(address), output)
                .unwrap();
        })
        .expect("active ARM9 session");
    }

    fn map_bank(session: &mut GuestMemorySession, vramcnt_address: u32, value: u8) {
        session
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(vramcnt_address),
                &[value],
            )
            .unwrap();
    }

    #[test]
    fn main_obj_data_lands_in_the_mapped_obj_window() {
        let _guard = lock();
        let mut session = GuestMemorySession::new(4096, 4096);
        map_bank(&mut session, 0x0400_0240, 0x82); // VRAM A: main OBJ, enabled.
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let before = gx_obj_transfer_failure_count();
        let tiles = [0x10_u8, 0x20, 0x30, 0x40, 0x50, 0x60, 0x70, 0x80];

        arkeon_gx_copy_obj_data(0, 0x40, tiles.as_ptr().cast::<c_void>(), 8);

        let mut actual = [0_u8; 8];
        read_guest(0x0640_0040, &mut actual);
        assert_eq!(actual, tiles);
        assert_eq!(gx_obj_transfer_failure_count(), before);
    }

    #[test]
    fn sub_obj_data_uses_the_sub_window_and_its_bank() {
        let _guard = lock();
        let mut session = GuestMemorySession::new(4096, 4096);
        map_bank(&mut session, 0x0400_0243, 0x84); // VRAM D: sub OBJ, enabled.
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let tiles = [0xA1_u8, 0xA2, 0xA3, 0xA4];

        arkeon_gx_copy_obj_data(1, 0, tiles.as_ptr().cast::<c_void>(), 4);

        let mut actual = [0_u8; 4];
        read_guest(0x0660_0000, &mut actual);
        assert_eq!(actual, tiles);
    }

    #[test]
    fn obj_data_to_an_unmapped_window_is_discarded_like_hardware() {
        let _guard = lock();
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let before = gx_obj_transfer_failure_count();
        let tiles = [1_u8, 2, 3, 4];

        arkeon_gx_copy_obj_data(0, 0, tiles.as_ptr().cast::<c_void>(), 4);

        let mut actual = [0xFF_u8; 4];
        read_guest(0x0640_0000, &mut actual);
        assert_eq!(actual, [0; 4], "no bank is mapped, so nothing is stored");
        assert_eq!(gx_obj_transfer_failure_count(), before);
    }

    #[test]
    fn obj_palette_and_oam_use_engine_specific_windows() {
        let _guard = lock();
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let before = gx_obj_transfer_failure_count();
        let main_palette = [0x01_u8, 0x02, 0x03, 0x04];
        let sub_palette = [0x11_u8, 0x12];
        let main_oam = [0xA0_u8, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7];
        let sub_oam = [0xB0_u8, 0xB1, 0xB2, 0xB3];

        arkeon_gx_copy_obj_palette(0, main_palette.as_ptr().cast(), 0x20, 4);
        arkeon_gx_copy_obj_palette(1, sub_palette.as_ptr().cast(), 0, 2);
        arkeon_gx_copy_oam(0, main_oam.as_ptr().cast(), 0x10, 8);
        arkeon_gx_copy_oam(1, sub_oam.as_ptr().cast(), 0x3FC, 4);

        let mut a = [0_u8; 4];
        let mut b = [0_u8; 2];
        let mut c = [0_u8; 8];
        let mut d = [0_u8; 4];
        read_guest(0x0500_0220, &mut a);
        read_guest(0x0500_0600, &mut b);
        read_guest(0x0700_0010, &mut c);
        read_guest(0x0700_07FC, &mut d);
        assert_eq!(a, main_palette);
        assert_eq!(b, sub_palette);
        assert_eq!(c, main_oam);
        assert_eq!(d, sub_oam);
        assert_eq!(gx_obj_transfer_failure_count(), before);
    }

    #[test]
    fn nns_compressed_palette_upload_writes_indexed_slots_to_both_obj_engines() {
        unsafe extern "C" {
            fn Arkeon_NNS_G2dPaletteExProbe() -> i32;
        }

        let _guard = lock();
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let before_failures = gx_obj_transfer_failure_count();

        // SAFETY: the C probe owns its palette bytes, index table and proxy on
        // its stack. Both OBJ engines write synchronously into this bound ARM9
        // session; no pointer survives the call.
        let status = unsafe { Arkeon_NNS_G2dPaletteExProbe() };
        assert_eq!(status, 0, "NNS compressed palette probe stage {status}");

        let expected_first: [u8; 32] = core::array::from_fn(|index| 0x10 + index as u8);
        let expected_second: [u8; 32] = core::array::from_fn(|index| 0x80 + index as u8);

        let mut main_slot_three = [0_u8; 32];
        let mut main_slot_seven = [0_u8; 32];
        let mut sub_slot_three = [0_u8; 32];
        let mut sub_slot_seven = [0_u8; 32];
        read_guest(0x0500_0260, &mut main_slot_three);
        read_guest(0x0500_02E0, &mut main_slot_seven);
        read_guest(0x0500_0660, &mut sub_slot_three);
        read_guest(0x0500_06E0, &mut sub_slot_seven);

        assert_eq!(main_slot_three, expected_first);
        assert_eq!(main_slot_seven, expected_second);
        assert_eq!(sub_slot_three, expected_first);
        assert_eq!(sub_slot_seven, expected_second);
        assert_eq!(
            gx_obj_transfer_failure_count(),
            before_failures,
            "both indexed palette writes must reach their OBJ windows"
        );
    }

    #[test]
    fn out_of_window_misaligned_and_null_transfers_are_rejected() {
        let _guard = lock();
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let before = gx_obj_transfer_failure_count();
        let data = [0_u8; 8];

        arkeon_gx_copy_obj_palette(0, data.as_ptr().cast(), 0x1FC, 8); // past 512 bytes
        arkeon_gx_copy_oam(0, data.as_ptr().cast(), 0x3FC, 8); // past 1 KiB
        arkeon_gx_copy_obj_palette(0, data.as_ptr().cast(), 1, 2); // odd offset
        arkeon_gx_copy_oam(1, core::ptr::null(), 0, 4); // null source
        arkeon_gx_copy_obj_data(2, 0, data.as_ptr().cast(), 4); // bad engine

        assert_eq!(gx_obj_transfer_failure_count(), before + 5);
    }

    #[test]
    fn gfd_transfer_queue_applies_tasks_in_order_to_session_memory() {
        unsafe extern "C" {
            fn Arkeon_Pokeplatinum_GfdVramTransferProbe() -> i32;
        }

        let _guard = lock();
        let mut session = GuestMemorySession::new(4096, 4096);
        map_bank(&mut session, 0x0400_0240, 0x82); // VRAM A: main OBJ.
        map_bank(&mut session, 0x0400_0243, 0x84); // VRAM D: sub OBJ.
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let before = gx_obj_transfer_failure_count();

        // SAFETY: the probe owns its task array and source buffers on its own
        // stack, runs synchronously under this bound session and resets the
        // queue before returning, so no stack pointer outlives the call.
        let status = unsafe { Arkeon_Pokeplatinum_GfdVramTransferProbe() };
        assert_eq!(
            status, 0,
            "Gfd VRAM transfer probe failed at stage {status}"
        );

        let mut main_obj = [0_u8; 8];
        let mut main_obj_head = [0_u8; 4];
        let mut palette = [0_u8; 4];
        let mut sub_oam = [0_u8; 8];
        let mut sub_obj = [0_u8; 4];
        read_guest(0x0640_0040, &mut main_obj);
        read_guest(0x0640_0000, &mut main_obj_head);
        read_guest(0x0500_0220, &mut palette);
        read_guest(0x0700_0410, &mut sub_oam);
        read_guest(0x0660_0000, &mut sub_obj);
        assert_eq!(main_obj, [0x10, 0x20, 0x30, 0x40, 0x50, 0x60, 0x70, 0x80]);
        assert_eq!(main_obj_head, [0x10, 0x20, 0x30, 0x40]); // second frame
        assert_eq!(palette, [0x00, 0x7C, 0xE0, 0x03]);
        assert_eq!(sub_oam, [0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7]);
        assert_eq!(sub_obj, [0x10, 0x20, 0x30, 0x40]);
        assert_eq!(gx_obj_transfer_failure_count(), before);
    }

    #[test]
    fn transfers_fail_closed_without_an_arm9_binding() {
        let _guard = lock();
        let before = gx_obj_transfer_failure_count();
        let data = [0_u8; 4];

        arkeon_gx_copy_obj_data(0, 0, data.as_ptr().cast(), 4);

        assert_eq!(gx_obj_transfer_failure_count(), before + 1);
    }
}

// End of G2D OBJ/OAM transfer FFI tests.
