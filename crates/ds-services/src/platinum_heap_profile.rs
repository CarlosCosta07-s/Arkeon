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
