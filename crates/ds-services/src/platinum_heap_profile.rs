//! Canonical root-heap profile from the pinned Pokémon Platinum startup code.
//!
//! The values below mirror the `sHeapInitParams` and `HEAP_ID_MAX` declarations
//! in pret/pokeplatinum revision
//! `79f40c44924565dc1e88a498db9728f633dabe01` (`src/system.c` and
//! `include/constants/heap.h`). This is configuration data, not copied game code.

use crate::os_arena::{OsArenaId, OsArenaManager};
use crate::platinum_heap_runtime::{
    PlatinumHeapRootTemplate, PlatinumHeapRuntime, PlatinumHeapRuntimeError,
};

/// Number of logical heap slots requested by Platinum's `HEAP_ID_MAX`.
pub const PLATINUM_TOTAL_LOGICAL_HEAPS: u32 = 128;

/// Number of root heaps initialized by Platinum's `sHeapInitParams`.
pub const PLATINUM_ROOT_HEAP_COUNT: usize = 4;

/// Logical IDs assigned to Platinum's four startup root heaps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PlatinumRootHeapKind {
    /// System services and long-lived runtime allocations (logical heap 0).
    System = 0,
    /// Save-data work (logical heap 1).
    Save = 1,
    /// Debug allocations (logical heap 2).
    Debug = 2,
    /// Main application allocations (logical heap 3).
    Application = 3,
}

impl PlatinumRootHeapKind {
    /// Root heaps in the exact order used by Platinum's startup template array.
    pub const ALL: [Self; PLATINUM_ROOT_HEAP_COUNT] =
        [Self::System, Self::Save, Self::Debug, Self::Application];

    /// Returns the logical heap ID assigned by the template's array position.
    #[must_use]
    pub const fn logical_heap_id(self) -> u16 {
        match self {
            Self::System => 0,
            Self::Save => 1,
            Self::Debug => 2,
            Self::Application => 3,
        }
    }

    /// Returns the exact size of this root heap's upstream template.
    #[must_use]
    pub const fn size(self) -> usize {
        match self {
            Self::System => PLATINUM_SYSTEM_HEAP_SIZE,
            Self::Save => PLATINUM_SAVE_HEAP_SIZE,
            Self::Debug => PLATINUM_DEBUG_HEAP_SIZE,
            Self::Application => PLATINUM_APPLICATION_HEAP_SIZE,
        }
    }
}

/// Upstream `HEAP_SIZE_SYSTEM`: 0xD200 bytes.
pub const PLATINUM_SYSTEM_HEAP_SIZE: usize = 0xD200;
/// Upstream `HEAP_SIZE_SAVE`: 0x20E00 bytes.
pub const PLATINUM_SAVE_HEAP_SIZE: usize = 0x20E00;
/// Upstream `HEAP_SIZE_DEBUG`: 0x10 bytes.
pub const PLATINUM_DEBUG_HEAP_SIZE: usize = 0x10;
/// Upstream `HEAP_SIZE_APPLICATION`: 0x10D800 bytes.
pub const PLATINUM_APPLICATION_HEAP_SIZE: usize = 0x10D800;

/// Canonical startup templates, in logical heap ID order.
///
/// All four templates allocate from OS arena Main, exactly as in
/// `src/system.c::sHeapInitParams`. The source template sizes are retained
/// without padding; the OS arena allocator applies the required four-byte
/// backing alignment.
pub const ORIGINAL_PLATINUM_ROOT_HEAP_TEMPLATES: [PlatinumHeapRootTemplate;
    PLATINUM_ROOT_HEAP_COUNT] = [
    PlatinumHeapRootTemplate::new(OsArenaId::Main, PLATINUM_SYSTEM_HEAP_SIZE),
    PlatinumHeapRootTemplate::new(OsArenaId::Main, PLATINUM_SAVE_HEAP_SIZE),
    PlatinumHeapRootTemplate::new(OsArenaId::Main, PLATINUM_DEBUG_HEAP_SIZE),
    PlatinumHeapRootTemplate::new(OsArenaId::Main, PLATINUM_APPLICATION_HEAP_SIZE),
];

/// Derives Platinum's aligned `preSize` from the 16-byte MD5 digest.
///
/// Platinum sums the digest bytes, reduces the sum modulo 256 and rounds the
/// result up to a multiple of four. The caller remains responsible for obtaining
/// the low-entropy input and computing its MD5 digest through a verified host
/// implementation of those separate services.
#[must_use]
pub fn calculate_original_platinum_pre_size(md5_digest: &[u8; 16]) -> u32 {
    let mut sum = 0_u32;
    let mut index = 0;
    while index < md5_digest.len() {
        sum += u32::from(md5_digest[index]);
        index += 1;
    }

    let offset = sum % 256;
    (offset + 3) & !3
}

/// Computes the real digest-derived Platinum preSize from OS_GetLowEntropyData's words.
///
/// NitroSDK passes eight u32 words to MATH_CalcMD5. The DS is little-endian,
/// so this serializes each word explicitly in little-endian order instead of
/// depending on the host's native byte order. The caller must still obtain
/// those eight words from the correct guest/hardware sources; this function
/// only owns the deterministic hash and preSize calculation.
#[must_use]
pub fn calculate_original_platinum_pre_size_from_entropy_words(entropy_words: &[u32; 8]) -> u32 {
    let mut input = [0_u8; 32];
    for (index, word) in entropy_words.iter().enumerate() {
        let offset = index * 4;
        input[offset..offset + 4].copy_from_slice(&word.to_le_bytes());
    }

    calculate_original_platinum_pre_size(&md5_32(&input))
}

/// MD5 compression for the fixed 32-byte OS_GetLowEntropyData payload.
///
/// That payload plus MD5's 0x80 byte, zero padding and 256-bit length fits
/// exactly one 64-byte block.
fn md5_32(input: &[u8; 32]) -> [u8; 16] {
    const SHIFTS: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const CONSTANTS: [u32; 64] = [
        0xd76a_a478,
        0xe8c7_b756,
        0x2420_70db,
        0xc1bd_ceee,
        0xf57c_0faf,
        0x4787_c62a,
        0xa830_4613,
        0xfd46_9501,
        0x6980_98d8,
        0x8b44_f7af,
        0xffff_5bb1,
        0x895c_d7be,
        0x6b90_1122,
        0xfd98_7193,
        0xa679_438e,
        0x49b4_0821,
        0xf61e_2562,
        0xc040_b340,
        0x265e_5a51,
        0xe9b6_c7aa,
        0xd62f_105d,
        0x0244_1453,
        0xd8a1_e681,
        0xe7d3_fbc8,
        0x21e1_cde6,
        0xc337_07d6,
        0xf4d5_0d87,
        0x455a_14ed,
        0xa9e3_e905,
        0xfcefa3f8,
        0x676f_02d9,
        0x8d2a_4c8a,
        0xfffa_3942,
        0x8771_f681,
        0x6d9d_6122,
        0xfde5_380c,
        0xa4be_ea44,
        0x4bde_cfa9,
        0xf6bb_4b60,
        0xbebf_bc70,
        0x289b_7ec6,
        0xeaa1_27fa,
        0xd4ef_3085,
        0x0488_1d05,
        0xd9d4_d039,
        0xe6db_99e5,
        0x1fa2_7cf8,
        0xc4ac_5665,
        0xf429_2244,
        0x432a_ff97,
        0xab94_23a7,
        0xfc93_a039,
        0x655b_59c3,
        0x8f0c_cc92,
        0xffef_f47d,
        0x8584_5dd1,
        0x6fa8_7e4f,
        0xfe2c_e6e0,
        0xa301_4314,
        0x4e08_11a1,
        0xf753_7e82,
        0xbd3a_f235,
        0x2ad7_d2bb,
        0xeb86_d391,
    ];

    let mut block = [0_u8; 64];
    block[..input.len()].copy_from_slice(input);
    block[32] = 0x80;
    block[56..64].copy_from_slice(&256_u64.to_le_bytes());

    let mut words = [0_u32; 16];
    for (index, word) in words.iter_mut().enumerate() {
        let offset = index * 4;
        *word = u32::from_le_bytes([
            block[offset],
            block[offset + 1],
            block[offset + 2],
            block[offset + 3],
        ]);
    }

    let mut a0 = 0x6745_2301_u32;
    let mut b0 = 0xefcd_ab89_u32;
    let mut c0 = 0x98ba_dcfe_u32;
    let mut d0 = 0x1032_5476_u32;
    let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);

    for (index, (&shift, &constant)) in SHIFTS.iter().zip(CONSTANTS.iter()).enumerate() {
        let (function, word_index) = match index {
            0..=15 => ((b & c) | (!b & d), index),
            16..=31 => ((d & b) | (!d & c), (5 * index + 1) % 16),
            32..=47 => (b ^ c ^ d, (3 * index + 5) % 16),
            _ => (c ^ (b | !d), (7 * index) % 16),
        };
        let rotated = a
            .wrapping_add(function)
            .wrapping_add(constant)
            .wrapping_add(words[word_index])
            .rotate_left(shift);
        (a, b, c, d) = (d, b.wrapping_add(rotated), b, c);
    }

    a0 = a0.wrapping_add(a);
    b0 = b0.wrapping_add(b);
    c0 = c0.wrapping_add(c);
    d0 = d0.wrapping_add(d);

    let mut digest = [0_u8; 16];
    for (index, word) in [a0, b0, c0, d0].into_iter().enumerate() {
        digest[index * 4..index * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    digest
}

/// Initializes the canonical Platinum root heaps over an owned OS arena manager.
///
/// The caller must register a Main arena large enough for `preSize`, the
/// metadata tables, the four root heaps and any later Main-arena allocations.
/// `pre_size` is rounded using the same four-byte rule as Platinum.
pub fn initialize_original_platinum_runtime(
    os_arenas: OsArenaManager,
    pre_size: u32,
) -> Result<PlatinumHeapRuntime, PlatinumHeapRuntimeError> {
    PlatinumHeapRuntime::initialize_from_templates(
        os_arenas,
        &ORIGINAL_PLATINUM_ROOT_HEAP_TEMPLATES,
        PLATINUM_TOTAL_LOGICAL_HEAPS,
        pre_size,
    )
}

#[cfg(test)]
mod tests {
    use super::{
        ORIGINAL_PLATINUM_ROOT_HEAP_TEMPLATES, PLATINUM_APPLICATION_HEAP_SIZE,
        PLATINUM_DEBUG_HEAP_SIZE, PLATINUM_ROOT_HEAP_COUNT, PLATINUM_SAVE_HEAP_SIZE,
        PLATINUM_SYSTEM_HEAP_SIZE, PlatinumRootHeapKind, calculate_original_platinum_pre_size,
        initialize_original_platinum_runtime,
    };
    use crate::memory::HeapId;
    use crate::os_arena::{OsArenaId, OsArenaManager};

    #[test]
    fn root_templates_match_the_pinned_platinum_startup_order_and_sizes() {
        assert_eq!(PlatinumRootHeapKind::ALL.len(), PLATINUM_ROOT_HEAP_COUNT);
        assert_eq!(PlatinumRootHeapKind::System.logical_heap_id(), 0);
        assert_eq!(PlatinumRootHeapKind::Save.logical_heap_id(), 1);
        assert_eq!(PlatinumRootHeapKind::Debug.logical_heap_id(), 2);
        assert_eq!(PlatinumRootHeapKind::Application.logical_heap_id(), 3);

        let expected = [
            PLATINUM_SYSTEM_HEAP_SIZE,
            PLATINUM_SAVE_HEAP_SIZE,
            PLATINUM_DEBUG_HEAP_SIZE,
            PLATINUM_APPLICATION_HEAP_SIZE,
        ];
        for (kind, (template, size)) in PlatinumRootHeapKind::ALL.into_iter().zip(
            ORIGINAL_PLATINUM_ROOT_HEAP_TEMPLATES
                .into_iter()
                .zip(expected),
        ) {
            assert_eq!(template.arena(), OsArenaId::Main);
            assert_eq!(template.size(), size);
            assert_eq!(kind.size(), size);
        }
        assert_eq!(PLATINUM_DEBUG_HEAP_SIZE, 0x10);
    }

    #[test]
    fn pre_size_digest_sum_is_reduced_then_rounded_to_four_bytes() {
        let mut digest = [0_u8; 16];
        assert_eq!(calculate_original_platinum_pre_size(&digest), 0);

        digest[0] = 252;
        assert_eq!(calculate_original_platinum_pre_size(&digest), 252);

        digest[0] = 255;
        assert_eq!(calculate_original_platinum_pre_size(&digest), 256);

        digest[0] = 255;
        digest[1] = 1;
        assert_eq!(calculate_original_platinum_pre_size(&digest), 0);
    }

    #[test]
    fn md5_32_matches_known_digest_and_entropy_pre_size() {
        let input: [u8; 32] = core::array::from_fn(|index| index as u8);
        assert_eq!(
            super::md5_32(&input),
            [
                0xB4, 0xFF, 0xCB, 0x23, 0x73, 0x7C, 0xEC, 0x31, 0x5A, 0x4A, 0x4D, 0x1A, 0xA2, 0xA6,
                0x20, 0xCE,
            ]
        );

        let entropy_words: [u32; 8] = core::array::from_fn(|index| {
            let start = index * 4;
            u32::from_le_bytes([
                input[start],
                input[start + 1],
                input[start + 2],
                input[start + 3],
            ])
        });
        assert_eq!(
            super::calculate_original_platinum_pre_size_from_entropy_words(&entropy_words),
            240
        );
    }

    #[test]
    fn original_runtime_materializes_all_four_main_root_heaps() {
        let mut os_arenas = OsArenaManager::new();
        os_arenas
            .add_arena(OsArenaId::Main, 1_500_000, 256)
            .expect("Main arena");

        let runtime =
            initialize_original_platinum_runtime(os_arenas, 5).expect("original Platinum profile");

        let pre_size = runtime.pre_size_reservation().expect("preSize reservation");
        assert_eq!(pre_size.arena(), OsArenaId::Main);
        assert_eq!(pre_size.offset(), 0);
        assert_eq!(pre_size.size(), 8);

        let metadata = runtime
            .metadata_reservation()
            .expect("metadata reservation");
        assert_eq!(metadata.arena(), OsArenaId::Main);
        assert_eq!(metadata.offset(), 8);

        let reservations = runtime.root_heap_reservations();
        assert_eq!(reservations.len(), PLATINUM_ROOT_HEAP_COUNT);
        for (kind, reservation) in PlatinumRootHeapKind::ALL.into_iter().zip(reservations) {
            assert_eq!(reservation.logical_heap_id(), kind.logical_heap_id());
            assert_eq!(reservation.reservation().arena(), OsArenaId::Main);
            assert_eq!(reservation.reservation().size(), kind.size());
            assert_eq!(
                runtime.tables().resolve(kind.logical_heap_id()),
                Ok(reservation.backend_heap_id())
            );
        }

        assert_eq!(runtime.tables().resolve(0), Ok(HeapId::new(252)));
        assert_eq!(runtime.tables().resolve(1), Ok(HeapId::new(253)));
        assert_eq!(runtime.tables().resolve(2), Ok(HeapId::new(254)));
        assert_eq!(runtime.tables().resolve(3), Ok(HeapId::new(255)));
        runtime
            .verify_init_block()
            .expect("C verifier confirms the canonical profile tables");
    }
}
