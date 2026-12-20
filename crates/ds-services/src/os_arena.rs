//! Host-side cursor model for the Nintendo DS Main and MainEx arenas.
//!
//! This module models independent low/high reservations over stable, aligned
//! backing regions. It deliberately does not export C pointers or claim to be
//! the NitroSDK OS arena implementation.

use std::collections::{BTreeMap, HashMap};
use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::shared_memory::SharedMemoryBacking;

/// Logical identity of one system arena used by Platinum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OsArenaId {
    /// Main memory arena.
    Main,
    /// Extended main memory arena.
    MainEx,
}

/// Which end of an OS arena a reservation consumes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsArenaSide {
    /// Reserve from the low cursor, moving toward higher addresses.
    Low,
    /// Reserve from the high cursor, moving toward lower addresses.
    High,
}

/// Opaque reservation handle for one system arena region.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OsArenaAllocation {
    id: u64,
    arena: OsArenaId,
    side: OsArenaSide,
    offset: usize,
    size: usize,
    previous_cursor: usize,
    next_cursor: usize,
}

impl OsArenaAllocation {
    /// Returns the system arena that owns this reservation.
    #[must_use]
    pub const fn arena(self) -> OsArenaId {
        self.arena
    }

    /// Returns the side from which this reservation was made.
    #[must_use]
    pub const fn side(self) -> OsArenaSide {
        self.side
    }

    /// Returns the byte offset relative to the arena's stable base address.
    #[must_use]
    pub const fn offset(self) -> usize {
        self.offset
    }

    /// Returns the exact number of bytes reserved.
    #[must_use]
    pub const fn size(self) -> usize {
        self.size
    }
}

/// Snapshot of one arena's low/high cursors and outstanding reservations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OsArenaStats {
    capacity: usize,
    low_cursor: usize,
    high_cursor: usize,
    low_allocations: usize,
    high_allocations: usize,
}

impl OsArenaStats {
    /// Returns the arena's total capacity.
    #[must_use]
    pub const fn capacity(self) -> usize {
        self.capacity
    }

    /// Returns the current low cursor offset.
    #[must_use]
    pub const fn low_cursor(self) -> usize {
        self.low_cursor
    }

    /// Returns the current high cursor offset.
    #[must_use]
    pub const fn high_cursor(self) -> usize {
        self.high_cursor
    }

    /// Returns the bytes between the two cursors.
    #[must_use]
    pub const fn free_bytes(self) -> usize {
        self.high_cursor - self.low_cursor
    }

    /// Returns the number of outstanding low-side reservations.
    #[must_use]
    pub const fn low_allocation_count(self) -> usize {
        self.low_allocations
    }

    /// Returns the number of outstanding high-side reservations.
    #[must_use]
    pub const fn high_allocation_count(self) -> usize {
        self.high_allocations
    }
}

/// Errors returned by the host-side OS arena model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OsArenaError {
    /// Arena capacity must be greater than zero.
    ZeroCapacity,
    /// A reservation cannot request zero bytes.
    ZeroSize,
    /// Alignment must be a non-zero power of two.
    InvalidAlignment(usize),
    /// Stable arena storage could not be allocated.
    ArenaAllocationFailed {
        /// Number of bytes requested for the backing region.
        size: usize,
    },
    /// Requested alignment exceeds the arena's physical base alignment.
    AlignmentTooLarge {
        /// Arena being reserved from.
        arena: OsArenaId,
        /// Alignment requested by the caller.
        requested: usize,
        /// Physical base alignment guaranteed by the arena.
        guaranteed: usize,
    },
    /// The selected arena has already been registered.
    ArenaAlreadyExists(OsArenaId),
    /// The selected arena has not been registered.
    UnknownArena(OsArenaId),
    /// A reservation cannot fit between the two active cursors.
    OutOfMemory {
        /// Arena that could not satisfy the reservation.
        arena: OsArenaId,
        /// Side from which the reservation was requested.
        side: OsArenaSide,
        /// Number of bytes requested, excluding alignment padding.
        requested: usize,
        /// Current number of bytes between the arena cursors.
        free_bytes: usize,
    },
    /// A reservation handle does not name an active reservation.
    InvalidAllocationHandle,
    /// Only the latest reservation on its own side may be released.
    ReleaseOutOfOrder {
        /// Arena containing the reservation.
        arena: OsArenaId,
        /// Side whose reservation stack is not in LIFO order.
        side: OsArenaSide,
    },
    /// An arena cannot be removed while reservations remain active.
    ArenaInUse {
        /// Arena that still owns reservations.
        arena: OsArenaId,
        /// Active low-side reservations.
        low_allocations: usize,
        /// Active high-side reservations.
        high_allocations: usize,
    },
    /// The monotonic reservation identifier space was exhausted.
    AllocationIdExhausted,
    /// A reservation cannot be released while a memory view still owns it.
    AllocationHasActiveViews {
        /// Arena containing the reservation.
        arena: OsArenaId,
        /// Reservation identifier whose memory view is still active.
        allocation_id: u64,
    },
    /// The arena backing mutex was poisoned by a panicking memory-view callback.
    BackingStoragePoisoned,
    /// The shared backing length does not match the registered arena capacity.
    BackingLengthMismatch {
        /// Arena that is being rebound.
        arena: OsArenaId,
        /// Required arena capacity.
        expected: usize,
        /// Actual supplied backing length.
        actual: usize,
    },
    /// The shared backing does not satisfy the arena's required alignment.
    BackingAlignmentTooSmall {
        /// Arena that is being rebound.
        arena: OsArenaId,
        /// Required alignment.
        requested: usize,
        /// Alignment guaranteed by the supplied backing.
        guaranteed: usize,
    },
}

impl Display for OsArenaError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroCapacity => formatter.write_str("OS arena capacity must be non-zero"),
            Self::ZeroSize => formatter.write_str("OS arena reservation size must be non-zero"),
            Self::InvalidAlignment(alignment) => {
                write!(formatter, "invalid OS arena alignment {alignment}")
            }
            Self::ArenaAllocationFailed { size } => {
                write!(formatter, "could not allocate {size} bytes for OS arena")
            }
            Self::AlignmentTooLarge {
                arena,
                requested,
                guaranteed,
            } => write!(
                formatter,
                "{arena:?} guarantees {guaranteed}-byte base alignment, below requested {requested}"
            ),
            Self::ArenaAlreadyExists(arena) => {
                write!(formatter, "{arena:?} arena is already registered")
            }
            Self::UnknownArena(arena) => write!(formatter, "{arena:?} arena is not registered"),
            Self::OutOfMemory {
                arena,
                side,
                requested,
                free_bytes,
            } => write!(
                formatter,
                "{arena:?} arena cannot reserve {requested} bytes from {side:?}; {free_bytes} bytes remain between cursors"
            ),
            Self::InvalidAllocationHandle => {
                formatter.write_str("OS arena reservation is invalid or already released")
            }
            Self::ReleaseOutOfOrder { arena, side } => write!(
                formatter,
                "cannot release a {side:?}-side reservation from {arena:?} out of LIFO order"
            ),
            Self::ArenaInUse {
                arena,
                low_allocations,
                high_allocations,
            } => write!(
                formatter,
                "cannot remove {arena:?} arena with {low_allocations} low and {high_allocations} high reservations"
            ),
            Self::AllocationIdExhausted => {
                formatter.write_str("OS arena reservation identifiers exhausted")
            }
            Self::AllocationHasActiveViews {
                arena,
                allocation_id,
            } => write!(
                formatter,
                "cannot release reservation {allocation_id} from {arena:?} while a memory view is active"
            ),
            Self::BackingStoragePoisoned => {
                formatter.write_str("OS arena backing storage lock is poisoned")
            }
            Self::BackingLengthMismatch {
                arena,
                expected,
                actual,
            } => write!(
                formatter,
                "{arena:?} arena requires {expected} backing bytes, received {actual}"
            ),
            Self::BackingAlignmentTooSmall {
                arena,
                requested,
                guaranteed,
            } => write!(
                formatter,
                "{arena:?} arena requires {requested}-byte alignment, backing guarantees {guaranteed}"
            ),
        }
    }
}

impl Error for OsArenaError {}

#[derive(Debug)]
struct OsArena {
    storage: SharedMemoryBacking,
    capacity: usize,
    base_alignment: usize,
    low_cursor: usize,
    high_cursor: usize,
    low_allocations: Vec<OsArenaAllocation>,
    high_allocations: Vec<OsArenaAllocation>,
    allocation_view_counts: HashMap<u64, Arc<AtomicUsize>>,
}

/// Scoped safe access to the bytes of one live OS arena reservation.
///
/// The view keeps the backing region alive and prevents its reservation from
/// being released until the view is dropped. The internal C adapter consumes
/// addresses only within the scoped callback and never retains them.
#[derive(Debug)]
pub(crate) struct OsArenaMemory {
    storage: SharedMemoryBacking,
    offset: usize,
    size: usize,
    alignment: usize,
    view_count: Arc<AtomicUsize>,
}

impl OsArenaMemory {
    /// Returns the reservation's size in bytes.
    #[must_use]
    pub(crate) const fn size(&self) -> usize {
        self.size
    }

    /// Returns the alignment guaranteed for the reservation's base address.
    #[must_use]
    pub(crate) const fn alignment(&self) -> usize {
        self.alignment
    }

    /// Runs a read-only operation over the entire reserved byte range.
    pub(crate) fn with_bytes<R>(
        &self,
        operation: impl FnOnce(&[u8]) -> R,
    ) -> Result<R, OsArenaError> {
        self.with_range_bytes(0, self.size, operation)
    }

    /// Runs an exclusive operation over the entire reserved byte range.
    pub(crate) fn with_bytes_mut<R>(
        &self,
        operation: impl FnOnce(&mut [u8]) -> R,
    ) -> Result<R, OsArenaError> {
        self.with_range_bytes_mut(0, self.size, operation)
    }

    /// Runs a read-only operation over a checked subrange of this reservation.
    pub(crate) fn with_range_bytes<R>(
        &self,
        offset: usize,
        size: usize,
        operation: impl FnOnce(&[u8]) -> R,
    ) -> Result<R, OsArenaError> {
        let relative_end = offset
            .checked_add(size)
            .filter(|end| *end <= self.size)
            .ok_or(OsArenaError::InvalidAllocationHandle)?;
        let start = self
            .offset
            .checked_add(offset)
            .ok_or(OsArenaError::InvalidAllocationHandle)?;
        let end = self
            .offset
            .checked_add(relative_end)
            .ok_or(OsArenaError::InvalidAllocationHandle)?;
        self.storage
            .with_bytes(|bytes| operation(&bytes[start..end]))
            .map_err(|_| OsArenaError::BackingStoragePoisoned)
    }

    /// Runs an exclusive operation over a checked subrange of this reservation.
    pub(crate) fn with_range_bytes_mut<R>(
        &self,
        offset: usize,
        size: usize,
        operation: impl FnOnce(&mut [u8]) -> R,
    ) -> Result<R, OsArenaError> {
        let relative_end = offset
            .checked_add(size)
            .filter(|end| *end <= self.size)
            .ok_or(OsArenaError::InvalidAllocationHandle)?;
        let start = self
            .offset
            .checked_add(offset)
            .ok_or(OsArenaError::InvalidAllocationHandle)?;
        let end = self
            .offset
            .checked_add(relative_end)
            .ok_or(OsArenaError::InvalidAllocationHandle)?;
        self.storage
            .with_bytes_mut(|bytes| operation(&mut bytes[start..end]))
            .map_err(|_| OsArenaError::BackingStoragePoisoned)
    }
}

impl Drop for OsArenaMemory {
    fn drop(&mut self) {
        self.view_count.fetch_sub(1, Ordering::AcqRel);
    }
}

impl OsArena {
    fn new(capacity: usize, base_alignment: usize) -> Result<Self, OsArenaError> {
        if capacity == 0 {
            return Err(OsArenaError::ZeroCapacity);
        }
        if !base_alignment.is_power_of_two() {
            return Err(OsArenaError::InvalidAlignment(base_alignment));
        }
        let storage = SharedMemoryBacking::try_new(capacity, base_alignment)
            .ok_or(OsArenaError::ArenaAllocationFailed { size: capacity })?;
        Ok(Self {
            storage,
            capacity,
            base_alignment,
            low_cursor: 0,
            high_cursor: capacity,
            low_allocations: Vec::new(),
            high_allocations: Vec::new(),
            allocation_view_counts: HashMap::new(),
        })
    }

    fn stats(&self) -> OsArenaStats {
        OsArenaStats {
            capacity: self.capacity,
            low_cursor: self.low_cursor,
            high_cursor: self.high_cursor,
            low_allocations: self.low_allocations.len(),
            high_allocations: self.high_allocations.len(),
        }
    }

    fn plan(
        &self,
        arena: OsArenaId,
        side: OsArenaSide,
        size: usize,
        alignment: usize,
    ) -> Result<(usize, usize, usize), OsArenaError> {
        if size == 0 {
            return Err(OsArenaError::ZeroSize);
        }
        if !alignment.is_power_of_two() {
            return Err(OsArenaError::InvalidAlignment(alignment));
        }
        let guaranteed = self.base_alignment;
        if alignment > guaranteed {
            return Err(OsArenaError::AlignmentTooLarge {
                arena,
                requested: alignment,
                guaranteed,
            });
        }

        let free_bytes = self.high_cursor - self.low_cursor;
        let candidate = match side {
            OsArenaSide::Low => {
                let start = align_up(self.low_cursor, alignment);
                start.and_then(|offset| {
                    let end = offset.checked_add(size)?;
                    (end <= self.high_cursor).then_some((offset, self.low_cursor, end))
                })
            }
            OsArenaSide::High => self
                .high_cursor
                .checked_sub(size)
                .map(|raw_start| {
                    let offset = align_down(raw_start, alignment);
                    (offset, self.high_cursor, offset)
                })
                .filter(|(offset, _, _)| *offset >= self.low_cursor),
        };

        candidate.ok_or(OsArenaError::OutOfMemory {
            arena,
            side,
            requested: size,
            free_bytes,
        })
    }
}

/// Single-owner manager for independent Main and MainEx arena cursor models.
///
/// Reservations are returned as opaque offsets. Each side can only release its
/// own latest reservation, which makes cursor rollback deterministic and safe.
#[derive(Debug, Default)]
pub struct OsArenaManager {
    arenas: BTreeMap<OsArenaId, OsArena>,
    next_allocation_id: u64,
}

impl OsArenaManager {
    /// Creates an empty manager for system arenas.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            arenas: BTreeMap::new(),
            next_allocation_id: 1,
        }
    }

    /// Registers a stable arena with an explicit physical base alignment.
    pub fn add_arena(
        &mut self,
        arena: OsArenaId,
        capacity: usize,
        base_alignment: usize,
    ) -> Result<(), OsArenaError> {
        if self.arenas.contains_key(&arena) {
            return Err(OsArenaError::ArenaAlreadyExists(arena));
        }
        self.arenas
            .insert(arena, OsArena::new(capacity, base_alignment)?);
        Ok(())
    }

    /// Rebinds an unused arena to a shared guest-memory allocation.
    ///
    /// This is intended for the loader-to-runtime handoff: the cursor model is
    /// configured first, then its backing is replaced with the exact storage
    /// already mapped at the guest Main RAM address. No active reservations or
    /// memory views are allowed during the handoff.
    pub fn replace_arena_backing(
        &mut self,
        arena: OsArenaId,
        backing: SharedMemoryBacking,
    ) -> Result<(), OsArenaError> {
        let state = self
            .arenas
            .get_mut(&arena)
            .ok_or(OsArenaError::UnknownArena(arena))?;
        if !state.low_allocations.is_empty() || !state.high_allocations.is_empty() {
            return Err(OsArenaError::ArenaInUse {
                arena,
                low_allocations: state.low_allocations.len(),
                high_allocations: state.high_allocations.len(),
            });
        }
        if backing.len() != state.capacity {
            return Err(OsArenaError::BackingLengthMismatch {
                arena,
                expected: state.capacity,
                actual: backing.len(),
            });
        }
        if backing.alignment() < state.base_alignment {
            return Err(OsArenaError::BackingAlignmentTooSmall {
                arena,
                requested: state.base_alignment,
                guaranteed: backing.alignment(),
            });
        }
        state.storage = backing;
        Ok(())
    }

    /// Removes an arena after every low/high reservation has been released.
    pub fn remove_arena(&mut self, arena: OsArenaId) -> Result<(), OsArenaError> {
        let state = self
            .arenas
            .get(&arena)
            .ok_or(OsArenaError::UnknownArena(arena))?;
        if !state.low_allocations.is_empty() || !state.high_allocations.is_empty() {
            return Err(OsArenaError::ArenaInUse {
                arena,
                low_allocations: state.low_allocations.len(),
                high_allocations: state.high_allocations.len(),
            });
        }
        self.arenas.remove(&arena);
        Ok(())
    }

    /// Reserves bytes from the low cursor, moving toward higher addresses.
    pub fn allocate_low(
        &mut self,
        arena: OsArenaId,
        size: usize,
        alignment: usize,
    ) -> Result<OsArenaAllocation, OsArenaError> {
        self.allocate(arena, OsArenaSide::Low, size, alignment)
    }

    /// Reserves bytes from the high cursor, moving toward lower addresses.
    pub fn allocate_high(
        &mut self,
        arena: OsArenaId,
        size: usize,
        alignment: usize,
    ) -> Result<OsArenaAllocation, OsArenaError> {
        self.allocate(arena, OsArenaSide::High, size, alignment)
    }

    /// Releases a reservation only when it is the latest on its own side.
    pub fn release(&mut self, allocation: OsArenaAllocation) -> Result<(), OsArenaError> {
        let arena = self
            .arenas
            .get_mut(&allocation.arena)
            .ok_or(OsArenaError::InvalidAllocationHandle)?;
        let active_views = arena
            .allocation_view_counts
            .get(&allocation.id)
            .ok_or(OsArenaError::InvalidAllocationHandle)?;
        if active_views.load(Ordering::Acquire) != 0 {
            return Err(OsArenaError::AllocationHasActiveViews {
                arena: allocation.arena,
                allocation_id: allocation.id,
            });
        }

        let stack = match allocation.side {
            OsArenaSide::Low => &mut arena.low_allocations,
            OsArenaSide::High => &mut arena.high_allocations,
        };
        let Some(active) = stack.last().copied() else {
            return Err(OsArenaError::InvalidAllocationHandle);
        };
        if active != allocation {
            if stack.iter().any(|candidate| candidate.id == allocation.id) {
                return Err(OsArenaError::ReleaseOutOfOrder {
                    arena: allocation.arena,
                    side: allocation.side,
                });
            }
            return Err(OsArenaError::InvalidAllocationHandle);
        }

        stack.pop();
        match allocation.side {
            OsArenaSide::Low => arena.low_cursor = allocation.previous_cursor,
            OsArenaSide::High => arena.high_cursor = allocation.previous_cursor,
        }
        arena.allocation_view_counts.remove(&allocation.id);
        Ok(())
    }

    /// Returns the stable base pointer of a registered arena.
    ///
    /// The backing allocation does not move while the arena exists. The
    /// returned pointer must not be dereferenced after this manager removes
    /// the arena or is dropped; callers that expose it to C must keep this
    /// manager alive and serialize all access to the region.
    pub(crate) fn base_pointer(&self, arena: OsArenaId) -> Result<*mut u8, OsArenaError> {
        let arena = self
            .arenas
            .get(&arena)
            .ok_or(OsArenaError::UnknownArena(arena))?;
        arena
            .storage
            .base_pointer()
            .map(|pointer| pointer.as_ptr())
            .map_err(|_| OsArenaError::BackingStoragePoisoned)
    }

    /// Returns whether the selected arena is registered.
    #[must_use]
    pub fn contains_arena(&self, arena: OsArenaId) -> bool {
        self.arenas.contains_key(&arena)
    }

    /// Creates a scoped view of the exact bytes covered by a live reservation.
    ///
    /// Releasing the reservation is rejected until the returned view is dropped.
    pub(crate) fn memory_view(
        &self,
        allocation: OsArenaAllocation,
    ) -> Result<OsArenaMemory, OsArenaError> {
        let arena = self
            .arenas
            .get(&allocation.arena)
            .ok_or(OsArenaError::InvalidAllocationHandle)?;
        let stack = match allocation.side {
            OsArenaSide::Low => &arena.low_allocations,
            OsArenaSide::High => &arena.high_allocations,
        };
        if !stack.contains(&allocation) {
            return Err(OsArenaError::InvalidAllocationHandle);
        }
        let view_count = arena
            .allocation_view_counts
            .get(&allocation.id)
            .cloned()
            .ok_or(OsArenaError::InvalidAllocationHandle)?;
        view_count.fetch_add(1, Ordering::AcqRel);

        let offset_alignment = if allocation.offset == 0 {
            arena.base_alignment
        } else {
            1_usize << allocation.offset.trailing_zeros()
        };
        Ok(OsArenaMemory {
            storage: arena.storage.clone(),
            offset: allocation.offset,
            size: allocation.size,
            alignment: arena.base_alignment.min(offset_alignment),
            view_count,
        })
    }

    /// Returns a snapshot of the selected arena's cursors and free space.
    pub fn stats(&self, arena: OsArenaId) -> Result<OsArenaStats, OsArenaError> {
        self.arenas
            .get(&arena)
            .map(OsArena::stats)
            .ok_or(OsArenaError::UnknownArena(arena))
    }

    fn allocate(
        &mut self,
        arena_id: OsArenaId,
        side: OsArenaSide,
        size: usize,
        alignment: usize,
    ) -> Result<OsArenaAllocation, OsArenaError> {
        let (offset, previous_cursor, next_cursor) = self
            .arenas
            .get(&arena_id)
            .ok_or(OsArenaError::UnknownArena(arena_id))?
            .plan(arena_id, side, size, alignment)?;

        let id = self.next_allocation_id;
        self.next_allocation_id = id
            .checked_add(1)
            .ok_or(OsArenaError::AllocationIdExhausted)?;
        let allocation = OsArenaAllocation {
            id,
            arena: arena_id,
            side,
            offset,
            size,
            previous_cursor,
            next_cursor,
        };

        let arena = self
            .arenas
            .get_mut(&arena_id)
            .ok_or(OsArenaError::UnknownArena(arena_id))?;
        match side {
            OsArenaSide::Low => {
                arena.low_cursor = next_cursor;
                arena.low_allocations.push(allocation);
            }
            OsArenaSide::High => {
                arena.high_cursor = next_cursor;
                arena.high_allocations.push(allocation);
            }
        }
        arena
            .allocation_view_counts
            .insert(id, Arc::new(AtomicUsize::new(0)));
        Ok(allocation)
    }
}

fn align_up(value: usize, alignment: usize) -> Option<usize> {
    value
        .checked_add(alignment - 1)
        .map(|aligned| aligned & !(alignment - 1))
}

fn align_down(value: usize, alignment: usize) -> usize {
    value & !(alignment - 1)
}

#[cfg(test)]
mod tests {
    use super::{OsArenaError, OsArenaId, OsArenaManager, OsArenaSide};

    fn manager_with_both_arenas() -> OsArenaManager {
        let mut manager = OsArenaManager::new();
        manager
            .add_arena(OsArenaId::Main, 1024, 256)
            .expect("Main arena");
        manager
            .add_arena(OsArenaId::MainEx, 2048, 256)
            .expect("MainEx arena");
        manager
    }

    #[test]
    fn main_and_mainex_have_independent_capacity_and_cursors() {
        let mut manager = manager_with_both_arenas();
        manager.allocate_low(OsArenaId::Main, 128, 16).unwrap();
        manager.allocate_high(OsArenaId::MainEx, 512, 32).unwrap();

        let main = manager.stats(OsArenaId::Main).unwrap();
        let main_ex = manager.stats(OsArenaId::MainEx).unwrap();
        assert_eq!(main.free_bytes(), 896);
        assert_eq!(main_ex.free_bytes(), 1536);
        assert_eq!(main.low_allocations, 1);
        assert_eq!(main_ex.high_allocations, 1);
    }

    #[test]
    fn low_side_reservations_advance_and_release_in_lifo_order() {
        let mut manager = manager_with_both_arenas();
        let first = manager.allocate_low(OsArenaId::Main, 33, 16).unwrap();
        let second = manager.allocate_low(OsArenaId::Main, 64, 16).unwrap();

        assert_eq!(first.offset(), 0);
        assert_eq!(second.offset(), 48);
        assert_eq!(manager.stats(OsArenaId::Main).unwrap().low_cursor(), 112);
        assert_eq!(
            manager.release(first),
            Err(OsArenaError::ReleaseOutOfOrder {
                arena: OsArenaId::Main,
                side: OsArenaSide::Low,
            })
        );

        manager.release(second).unwrap();
        manager.release(first).unwrap();
        assert_eq!(manager.stats(OsArenaId::Main).unwrap().low_cursor(), 0);
    }

    #[test]
    fn high_side_reservations_advance_and_release_in_lifo_order() {
        let mut manager = manager_with_both_arenas();
        let first = manager.allocate_high(OsArenaId::Main, 33, 16).unwrap();
        let second = manager.allocate_high(OsArenaId::Main, 64, 16).unwrap();

        assert_eq!(first.offset(), 976);
        assert_eq!(second.offset(), 912);
        assert_eq!(manager.stats(OsArenaId::Main).unwrap().high_cursor(), 912);
        manager.release(second).unwrap();
        manager.release(first).unwrap();
        assert_eq!(manager.stats(OsArenaId::Main).unwrap().high_cursor(), 1024);
    }

    #[test]
    fn allocations_from_both_ends_never_overlap() {
        let mut manager = manager_with_both_arenas();
        let low = manager.allocate_low(OsArenaId::Main, 480, 16).unwrap();
        let high = manager.allocate_high(OsArenaId::Main, 480, 16).unwrap();

        assert!(low.offset() + low.size() <= high.offset());
        assert_eq!(manager.stats(OsArenaId::Main).unwrap().free_bytes(), 64);
        assert_eq!(
            manager.allocate_low(OsArenaId::Main, 65, 16),
            Err(OsArenaError::OutOfMemory {
                arena: OsArenaId::Main,
                side: OsArenaSide::Low,
                requested: 65,
                free_bytes: 64,
            })
        );
    }

    #[test]
    fn alignment_is_checked_against_the_physical_base() {
        let mut manager = manager_with_both_arenas();
        let allocation = manager.allocate_low(OsArenaId::Main, 24, 128).unwrap();

        assert_eq!(allocation.offset() % 128, 0);
        assert_eq!(
            manager.allocate_low(OsArenaId::Main, 8, 512),
            Err(OsArenaError::AlignmentTooLarge {
                arena: OsArenaId::Main,
                requested: 512,
                guaranteed: 256,
            })
        );
    }

    #[test]
    fn a_released_handle_cannot_be_released_twice() {
        let mut manager = manager_with_both_arenas();
        let allocation = manager.allocate_low(OsArenaId::Main, 64, 4).unwrap();
        manager.release(allocation).unwrap();

        assert_eq!(
            manager.release(allocation),
            Err(OsArenaError::InvalidAllocationHandle)
        );
    }

    #[test]
    fn an_arena_cannot_be_removed_while_reservations_are_live() {
        let mut manager = manager_with_both_arenas();
        manager.allocate_low(OsArenaId::MainEx, 64, 4).unwrap();
        assert_eq!(
            manager.remove_arena(OsArenaId::MainEx),
            Err(OsArenaError::ArenaInUse {
                arena: OsArenaId::MainEx,
                low_allocations: 1,
                high_allocations: 0,
            })
        );
    }

    #[test]
    fn invalid_requests_are_rejected_without_moving_cursors() {
        let mut manager = manager_with_both_arenas();
        assert_eq!(
            manager.allocate_low(OsArenaId::Main, 0, 4),
            Err(OsArenaError::ZeroSize)
        );
        assert_eq!(
            manager.allocate_high(OsArenaId::Main, 8, 3),
            Err(OsArenaError::InvalidAlignment(3))
        );
        assert_eq!(
            manager.allocate_low(OsArenaId::Main, 2000, 4),
            Err(OsArenaError::OutOfMemory {
                arena: OsArenaId::Main,
                side: OsArenaSide::Low,
                requested: 2000,
                free_bytes: 1024,
            })
        );
        let stats = manager.stats(OsArenaId::Main).unwrap();
        assert_eq!(stats.low_cursor(), 0);
        assert_eq!(stats.high_cursor(), 1024);
    }

    #[test]
    fn memory_view_reads_and_writes_only_its_reserved_region() {
        let mut manager = manager_with_both_arenas();
        let allocation = manager.allocate_low(OsArenaId::Main, 32, 8).unwrap();
        let view = manager.memory_view(allocation).expect("reservation view");

        view.with_bytes_mut(|bytes| {
            bytes[4..8].copy_from_slice(&[1, 2, 3, 4]);
        })
        .unwrap();
        let copied = view
            .with_bytes(|bytes| bytes[4..8].to_vec())
            .expect("read reservation");
        assert_eq!(copied, [1, 2, 3, 4]);
        assert_eq!(view.size(), 32);
        assert!(view.alignment() >= 8);
    }

    #[test]
    fn reservation_cannot_be_released_while_a_memory_view_is_alive() {
        let mut manager = manager_with_both_arenas();
        let allocation = manager.allocate_low(OsArenaId::Main, 32, 8).unwrap();
        let view = manager.memory_view(allocation).expect("reservation view");

        assert_eq!(
            manager.release(allocation),
            Err(OsArenaError::AllocationHasActiveViews {
                arena: OsArenaId::Main,
                allocation_id: allocation.id,
            })
        );
        drop(view);
        manager
            .release(allocation)
            .expect("release after view drop");
    }

    #[test]
    fn memory_view_rejects_a_released_or_forged_reservation() {
        let mut manager = manager_with_both_arenas();
        let allocation = manager.allocate_low(OsArenaId::Main, 32, 8).unwrap();
        manager.release(allocation).unwrap();

        assert_eq!(
            manager.memory_view(allocation).err(),
            Some(OsArenaError::InvalidAllocationHandle)
        );
    }

    #[test]
    fn removing_an_empty_arena_allows_registration_again() {
        let mut manager = manager_with_both_arenas();
        manager.remove_arena(OsArenaId::Main).unwrap();
        manager
            .add_arena(OsArenaId::Main, 512, 64)
            .expect("re-register Main arena");
        assert_eq!(manager.stats(OsArenaId::Main).unwrap().capacity(), 512);
    }
}
