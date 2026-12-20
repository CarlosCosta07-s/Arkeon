//! Platinum ARM9 memory-map contract derived from its pinned NitroSDK build.
//!
//! Platinum's pinned NitroSDK build explicitly enables SDK_4M and SDK_TS, fixing Main arena high. The low boundary
//! is the generated SDK_MAIN_ARENA_LO linker symbol, after the static image
//! and all MAIN-resident overlays; the loader must supply that resolved value.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::platinum_bootstrap_budget::{PlatinumMainArenaBudget, PlatinumMainArenaBudgetError};

/// ARM9 main-memory base from NitroSDK mmap_global.h.
pub const PLATINUM_ARM9_MAIN_RAM_BASE: u32 = 0x0200_0000;
/// Four-megabyte ARM9 main-memory window end.
pub const PLATINUM_ARM9_MAIN_RAM_END: u32 = 0x0240_0000;
/// Main RAM size selected by Platinum's pinned SDK_4M/SDK_TS build.
pub const PLATINUM_ARM9_MAIN_REGION_SIZE: u32 = 0x003E_0000;
/// Main arena high selected by NitroSDK's OS_InitArena for Platinum's SDK_4M/SDK_TS profile.
pub const PLATINUM_ARM9_MAIN_ARENA_HI: u32 =
    PLATINUM_ARM9_MAIN_RAM_BASE + PLATINUM_ARM9_MAIN_REGION_SIZE;
/// Alignment of SDK_SECTION_ARENA_START in ARM9-TS.lcf.template.
pub const PLATINUM_ARM9_MAIN_ARENA_ALIGNMENT: u32 = 32;

/// Invalid or insufficient Platinum ARM9 Main-arena bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatinumArm9MemoryError {
    /// The linker-resolved low boundary is outside the supported main region.
    InvalidMainArenaLow(u32),
    /// The high boundary does not match Platinum's pinned SDK_4M/SDK_TS profile.
    InvalidMainArenaHigh(u32),
    /// The linker-resolved low boundary is not aligned as the SDK linker requires.
    MisalignedMainArenaLow(u32),
    /// The resolved interval cannot be represented as a non-empty capacity.
    InvalidMainArenaRange {
        /// Resolved linker low address.
        low: u32,
        /// Required NitroSDK Main-arena high address.
        high: u32,
    },
    /// The actual capacity cannot satisfy the known early-boot allocations.
    InsufficientMainArena {
        /// Available Main-arena bytes.
        available: u32,
        /// Minimum bytes required by the known startup budget.
        required: usize,
    },
    /// Budget calculation failed.
    Budget(PlatinumMainArenaBudgetError),
}

impl Display for PlatinumArm9MemoryError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidMainArenaLow(low) => {
                write!(
                    f,
                    "Platinum SDK_MAIN_ARENA_LO {low:#010x} is outside ARM9 Main RAM"
                )
            }
            Self::InvalidMainArenaHigh(high) => {
                write!(
                    f,
                    "Platinum Main-arena high {high:#010x} does not match the SDK_4M/SDK_TS profile"
                )
            }
            Self::MisalignedMainArenaLow(low) => {
                write!(
                    f,
                    "Platinum SDK_MAIN_ARENA_LO {low:#010x} is not 32-byte aligned"
                )
            }
            Self::InvalidMainArenaRange { low, high } => {
                write!(
                    f,
                    "invalid Platinum Main-arena interval {low:#010x}..{high:#010x}"
                )
            }
            Self::InsufficientMainArena {
                available,
                required,
            } => write!(
                f,
                "Platinum Main arena has {available} bytes; known early boot needs at least {required}"
            ),
            Self::Budget(error) => Display::fmt(error, f),
        }
    }
}

impl Error for PlatinumArm9MemoryError {}

impl From<PlatinumMainArenaBudgetError> for PlatinumArm9MemoryError {
    fn from(value: PlatinumMainArenaBudgetError) -> Self {
        Self::Budget(value)
    }
}

/// Resolved Main-arena interval for the pinned Platinum SDK_4M/SDK_TS build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumArm9MainArenaBounds {
    low: u32,
    high: u32,
    capacity: u32,
}

impl PlatinumArm9MainArenaBounds {
    /// Validates the linker-resolved SDK_MAIN_ARENA_LO and SDK Main-arena high.
    ///
    /// The high boundary is fixed by NitroSDK's HW_MAIN_MEM_MAIN_END. The low
    /// boundary must be resolved from final ARM9/overlay image metadata using
    /// the generated linker's placement rules, or read from its link map; it
    /// must not be guessed from the NDS header's ARM9 load address.
    pub fn new(low: u32, high: u32) -> Result<Self, PlatinumArm9MemoryError> {
        if high != PLATINUM_ARM9_MAIN_ARENA_HI {
            return Err(PlatinumArm9MemoryError::InvalidMainArenaHigh(high));
        }
        if !(PLATINUM_ARM9_MAIN_RAM_BASE..high).contains(&low) {
            return Err(PlatinumArm9MemoryError::InvalidMainArenaLow(low));
        }
        if !low.is_multiple_of(PLATINUM_ARM9_MAIN_ARENA_ALIGNMENT) {
            return Err(PlatinumArm9MemoryError::MisalignedMainArenaLow(low));
        }
        let capacity = high
            .checked_sub(low)
            .ok_or(PlatinumArm9MemoryError::InvalidMainArenaRange { low, high })?;
        if capacity == 0 {
            return Err(PlatinumArm9MemoryError::InvalidMainArenaRange { low, high });
        }
        Ok(Self {
            low,
            high,
            capacity,
        })
    }

    /// Linker-resolved SDK_MAIN_ARENA_LO.
    #[must_use]
    pub const fn low(self) -> u32 {
        self.low
    }

    /// NitroSDK HW_MAIN_MEM_MAIN_END for Platinum's SDK_4M/SDK_TS build.
    #[must_use]
    pub const fn high(self) -> u32 {
        self.high
    }

    /// Byte capacity of the interval [low, high).
    #[must_use]
    pub const fn capacity(self) -> u32 {
        self.capacity
    }

    /// Ensures the interval can at least hold the known early InitSystem allocations.
    ///
    /// This is not a promise that the remaining space is sufficient for FS,
    /// overlays, dynamic heaps or the full game.
    pub fn validate_known_bootstrap(
        self,
        pre_size: u32,
    ) -> Result<PlatinumMainArenaBudget, PlatinumArm9MemoryError> {
        let budget = PlatinumMainArenaBudget::calculate(pre_size)?;
        if (self.capacity as usize) < budget.minimum_known_bytes() {
            return Err(PlatinumArm9MemoryError::InsufficientMainArena {
                available: self.capacity,
                required: budget.minimum_known_bytes(),
            });
        }
        Ok(budget)
    }

    /// Checks the later FS table reservation after FS_GetTableSize is available.
    pub fn validate_with_fs_table(
        self,
        pre_size: u32,
        fs_table_size: usize,
    ) -> Result<usize, PlatinumArm9MemoryError> {
        let budget = self.validate_known_bootstrap(pre_size)?;
        let required = budget.minimum_with_fs_table(fs_table_size)?;
        if (self.capacity as usize) < required {
            return Err(PlatinumArm9MemoryError::InsufficientMainArena {
                available: self.capacity,
                required,
            });
        }
        Ok(required)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        PLATINUM_ARM9_MAIN_ARENA_ALIGNMENT, PLATINUM_ARM9_MAIN_ARENA_HI,
        PLATINUM_ARM9_MAIN_RAM_BASE, PlatinumArm9MainArenaBounds, PlatinumArm9MemoryError,
    };

    #[test]
    fn pinned_platinum_sdk_main_arena_high_is_0x023e0000() {
        assert_eq!(PLATINUM_ARM9_MAIN_ARENA_HI, 0x023E_0000);
        assert_eq!(PLATINUM_ARM9_MAIN_ARENA_ALIGNMENT, 32);
    }

    #[test]
    fn bounds_accept_linker_resolved_aligned_low_and_validate_budget() {
        let low = PLATINUM_ARM9_MAIN_RAM_BASE + 0x0010_0000;
        let bounds = PlatinumArm9MainArenaBounds::new(low, PLATINUM_ARM9_MAIN_ARENA_HI)
            .expect("valid linker interval");
        assert_eq!(bounds.capacity(), 0x002E_0000);
        assert!(bounds.validate_known_bootstrap(256).is_ok());
    }

    #[test]
    fn bounds_reject_wrong_high_out_of_range_and_misaligned_low() {
        assert_eq!(
            PlatinumArm9MainArenaBounds::new(PLATINUM_ARM9_MAIN_RAM_BASE, 0x0240_0000),
            Err(PlatinumArm9MemoryError::InvalidMainArenaHigh(0x0240_0000))
        );
        assert!(matches!(
            PlatinumArm9MainArenaBounds::new(
                PLATINUM_ARM9_MAIN_RAM_BASE - 32,
                PLATINUM_ARM9_MAIN_ARENA_HI,
            ),
            Err(PlatinumArm9MemoryError::InvalidMainArenaLow(_))
        ));
        assert!(matches!(
            PlatinumArm9MainArenaBounds::new(
                PLATINUM_ARM9_MAIN_RAM_BASE + 1,
                PLATINUM_ARM9_MAIN_ARENA_HI,
            ),
            Err(PlatinumArm9MemoryError::MisalignedMainArenaLow(_))
        ));
    }
}
