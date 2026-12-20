//! Minimum known Main-arena budget for Platinum's early InitSystem allocations.
//!
//! This is deliberately a lower bound, not an arena-capacity estimate. The
//! caller must provide a Main-arena interval resolved from the pinned game's
//! linker/runtime memory map, and FS_Init supplies a further table size at runtime.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::mem::align_of;

use crate::platinum_heap_init::PlatinumHeapInitLayout;
use crate::platinum_heap_profile::{
    PLATINUM_APPLICATION_HEAP_SIZE, PLATINUM_DEBUG_HEAP_SIZE, PLATINUM_ROOT_HEAP_COUNT,
    PLATINUM_SAVE_HEAP_SIZE, PLATINUM_SYSTEM_HEAP_SIZE, PLATINUM_TOTAL_LOGICAL_HEAPS,
};
use crate::sys_task::{
    PLATINUM_MAIN_TASK_CAPACITY, PLATINUM_POST_VBLANK_TASK_CAPACITY, PLATINUM_PRINT_TASK_CAPACITY,
    PLATINUM_VBLANK_TASK_CAPACITY,
};
use crate::sys_task_ffi::{SysTaskManager_GetRequiredSize, SysTaskManagerWire};

/// Errors while calculating the known early-boot memory lower bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatinumMainArenaBudgetError {
    /// Platinum's digest-derived preSize is at most 256 bytes.
    PreSizeOutOfRange(u32),
    /// A required-size function returned zero or arithmetic overflowed.
    ArithmeticOverflow,
}

impl Display for PlatinumMainArenaBudgetError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::PreSizeOutOfRange(size) => {
                write!(
                    f,
                    "Platinum preSize {size} is outside the digest-derived 0..=256 range"
                )
            }
            Self::ArithmeticOverflow => f.write_str("Platinum Main-arena budget overflowed"),
        }
    }
}

impl Error for PlatinumMainArenaBudgetError {}

/// Auditable byte budget for allocations known to occur in Platinum InitSystem.
///
/// The value excludes the runtime-sized FAT/FNT table, later services, runtime
/// allocations and free-space headroom. It must never be used as the arena size
/// or as proof that a particular ARM9 memory interval is available.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumMainArenaBudget {
    pre_size: usize,
    metadata_size: usize,
    root_heap_bytes: usize,
    task_manager_sizes: [usize; 4],
    task_manager_offsets: [usize; 4],
    task_manager_alignment: usize,
    minimum_known_bytes: usize,
}

impl PlatinumMainArenaBudget {
    /// Calculates the minimum known allocations using this host's C pointer ABI.
    pub fn calculate(pre_size: u32) -> Result<Self, PlatinumMainArenaBudgetError> {
        if pre_size > 256 {
            return Err(PlatinumMainArenaBudgetError::PreSizeOutOfRange(pre_size));
        }
        let pre_size = usize::try_from(
            pre_size
                .checked_add(3)
                .ok_or(PlatinumMainArenaBudgetError::ArithmeticOverflow)?
                & !3,
        )
        .map_err(|_| PlatinumMainArenaBudgetError::ArithmeticOverflow)?;

        let layout = PlatinumHeapInitLayout::calculate(
            PLATINUM_ROOT_HEAP_COUNT as u32,
            PLATINUM_TOTAL_LOGICAL_HEAPS,
            pre_size as u32,
        )
        .map_err(|_| PlatinumMainArenaBudgetError::ArithmeticOverflow)?;
        let metadata_size = usize::try_from(layout.metadata_size())
            .map_err(|_| PlatinumMainArenaBudgetError::ArithmeticOverflow)?;

        let root_heap_bytes = PLATINUM_SYSTEM_HEAP_SIZE
            .checked_add(PLATINUM_SAVE_HEAP_SIZE)
            .and_then(|n| n.checked_add(PLATINUM_DEBUG_HEAP_SIZE))
            .and_then(|n| n.checked_add(PLATINUM_APPLICATION_HEAP_SIZE))
            .ok_or(PlatinumMainArenaBudgetError::ArithmeticOverflow)?;

        let capacities = [
            u32::from(PLATINUM_MAIN_TASK_CAPACITY),
            u32::from(PLATINUM_VBLANK_TASK_CAPACITY),
            u32::from(PLATINUM_POST_VBLANK_TASK_CAPACITY),
            u32::from(PLATINUM_PRINT_TASK_CAPACITY),
        ];
        let mut task_manager_sizes = [0_usize; 4];
        let mut task_manager_offsets = [0_usize; 4];
        let native_pointer_alignment = align_of::<usize>().max(4);
        let task_manager_alignment = align_of::<SysTaskManagerWire>()
            .max(native_pointer_alignment)
            .max(4);
        // OS_AllocFromMainArenaLo receives 4-byte alignments in the original
        // Platinum callsites. The host service raises that minimum to native
        // pointer alignment so 64-bit C headers are never misaligned.
        let mut cursor = align_up(pre_size, native_pointer_alignment)
            .and_then(|n| {
                align_up(metadata_size, native_pointer_alignment)
                    .and_then(|metadata| n.checked_add(metadata))
            })
            .ok_or(PlatinumMainArenaBudgetError::ArithmeticOverflow)?;
        for root_size in [
            PLATINUM_SYSTEM_HEAP_SIZE,
            PLATINUM_SAVE_HEAP_SIZE,
            PLATINUM_DEBUG_HEAP_SIZE,
            PLATINUM_APPLICATION_HEAP_SIZE,
        ] {
            cursor = align_up(cursor, native_pointer_alignment)
                .and_then(|n| {
                    align_up(root_size, native_pointer_alignment)
                        .and_then(|root| n.checked_add(root))
                })
                .ok_or(PlatinumMainArenaBudgetError::ArithmeticOverflow)?;
        }

        for (index, capacity) in capacities.into_iter().enumerate() {
            let required = SysTaskManager_GetRequiredSize(capacity);
            if required == 0 {
                return Err(PlatinumMainArenaBudgetError::ArithmeticOverflow);
            }
            cursor = align_up(cursor, task_manager_alignment)
                .ok_or(PlatinumMainArenaBudgetError::ArithmeticOverflow)?;
            task_manager_offsets[index] = cursor;
            task_manager_sizes[index] = required as usize;
            cursor = cursor
                .checked_add(required as usize)
                .ok_or(PlatinumMainArenaBudgetError::ArithmeticOverflow)?;
        }

        Ok(Self {
            pre_size,
            metadata_size,
            root_heap_bytes,
            task_manager_sizes,
            task_manager_offsets,
            task_manager_alignment,
            minimum_known_bytes: cursor,
        })
    }

    /// Aligned digest-derived pre-allocation size.
    #[must_use]
    pub const fn pre_size(self) -> usize {
        self.pre_size
    }

    /// Five-array Heap_InitSystem bookkeeping size for the current host ABI.
    #[must_use]
    pub const fn metadata_size(self) -> usize {
        self.metadata_size
    }

    /// Sum of the four exact Platinum root heap templates.
    #[must_use]
    pub const fn root_heap_bytes(self) -> usize {
        self.root_heap_bytes
    }

    /// Required contiguous C block sizes in Main/VBlank/PostVBlank/Print order.
    #[must_use]
    pub const fn task_manager_sizes(self) -> [usize; 4] {
        self.task_manager_sizes
    }

    /// Minimum offsets of the four task-manager blocks from the Main-arena base.
    #[must_use]
    pub const fn task_manager_offsets(self) -> [usize; 4] {
        self.task_manager_offsets
    }

    /// Host-native alignment used for the C task-manager structures.
    #[must_use]
    pub const fn task_manager_alignment(self) -> usize {
        self.task_manager_alignment
    }

    /// Minimum known bytes before the runtime-sized FS table is allocated.
    #[must_use]
    pub const fn minimum_known_bytes(self) -> usize {
        self.minimum_known_bytes
    }

    /// Adds the runtime-reported FS table size and its four-byte alignment.
    pub fn minimum_with_fs_table(
        self,
        fs_table_size: usize,
    ) -> Result<usize, PlatinumMainArenaBudgetError> {
        let aligned_cursor = align_up(self.minimum_known_bytes, 4)
            .ok_or(PlatinumMainArenaBudgetError::ArithmeticOverflow)?;
        aligned_cursor
            .checked_add(fs_table_size)
            .ok_or(PlatinumMainArenaBudgetError::ArithmeticOverflow)
    }
}

fn align_up(value: usize, alignment: usize) -> Option<usize> {
    if !alignment.is_power_of_two() {
        return None;
    }
    value
        .checked_add(alignment - 1)
        .map(|n| n & !(alignment - 1))
}

#[cfg(test)]
mod tests {
    use super::{PlatinumMainArenaBudget, PlatinumMainArenaBudgetError};

    #[test]
    fn budget_preserves_original_heap_and_task_manager_order() {
        let budget = PlatinumMainArenaBudget::calculate(5).unwrap();
        assert_eq!(budget.pre_size(), 8);
        assert_eq!(budget.root_heap_bytes(), 0x13_B810);
        assert_eq!(
            budget.task_manager_offsets()[0] % budget.task_manager_alignment(),
            0
        );
        for pair in budget.task_manager_offsets().windows(2) {
            assert!(pair[1] > pair[0]);
        }
        assert_eq!(
            budget.minimum_with_fs_table(0x1234).unwrap(),
            budget.minimum_known_bytes().div_ceil(4) * 4 + 0x1234
        );
    }

    #[test]
    fn budget_covers_maximum_digest_derived_pre_size() {
        let budget = PlatinumMainArenaBudget::calculate(256).unwrap();
        assert_eq!(budget.pre_size(), 256);
        assert_eq!(
            budget.minimum_known_bytes()
                - PlatinumMainArenaBudget::calculate(0)
                    .unwrap()
                    .minimum_known_bytes(),
            256
        );
    }

    #[test]
    fn budget_rejects_values_not_producible_by_platinum_digest_rule() {
        assert_eq!(
            PlatinumMainArenaBudget::calculate(257),
            Err(PlatinumMainArenaBudgetError::PreSizeOutOfRange(257))
        );
    }
}
