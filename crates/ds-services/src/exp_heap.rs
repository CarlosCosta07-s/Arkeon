//! Host-side model of the expandable NNS heap allocation surface.
//!
//! This module deliberately models ownership, aligned low/high allocation,
//! arbitrary frees, free-range coalescing, and free-space queries. It does not
//! claim binary or behavioral equivalence with NitroSystem NNS FndExpHeap.

use std::collections::{BTreeMap, HashMap};
use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::aligned_storage::AlignedStorage;

/// Default physical base alignment for host-side expandable heaps.
pub const DEFAULT_EXP_HEAP_ALIGNMENT: usize = 64;

/// Default allocation group for newly created expandable heaps.
pub const DEFAULT_EXP_HEAP_GROUP_ID: ExpHeapGroupId = ExpHeapGroupId(0);

/// Identifier used to group allocations for inspection and bulk release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ExpHeapGroupId(u32);

impl ExpHeapGroupId {
    /// Creates a group identifier.
    #[must_use]
    pub const fn new(value: u32) -> Self {
        Self(value)
    }

    /// Returns the numeric group identifier.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Opaque identity assigned to one expandable heap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ExpHeapId(u32);

impl ExpHeapId {
    /// Returns the numeric identity for diagnostics and table integration.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Direction from which an expandable heap allocation is selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpHeapSide {
    /// Select a fitting free range from its low-address side.
    Low,
    /// Select a fitting free range from its high-address side.
    High,
}

/// Opaque handle for a live allocation inside an expandable heap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExpHeapAllocation {
    id: u64,
    heap: ExpHeapId,
    side: ExpHeapSide,
    offset: usize,
    size: usize,
    alignment: usize,
    group_id: ExpHeapGroupId,
}

impl ExpHeapAllocation {
    /// Returns the heap that owns this allocation.
    #[must_use]
    pub const fn heap(self) -> ExpHeapId {
        self.heap
    }

    /// Returns the allocation direction selected by the caller.
    #[must_use]
    pub const fn side(self) -> ExpHeapSide {
        self.side
    }

    /// Returns the byte offset from the heap's stable backing address.
    #[must_use]
    pub const fn offset(self) -> usize {
        self.offset
    }

    /// Returns the number of payload bytes in the allocation.
    #[must_use]
    pub const fn size(self) -> usize {
        self.size
    }

    /// Returns the requested power-of-two alignment.
    #[must_use]
    pub const fn alignment(self) -> usize {
        self.alignment
    }

    /// Returns the allocation group captured when this block was allocated.
    #[must_use]
    pub const fn group_id(self) -> ExpHeapGroupId {
        self.group_id
    }
}

/// Snapshot of one expandable heap's capacity and free-range state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExpHeapStats {
    capacity: usize,
    total_free_size: usize,
    largest_free_block: usize,
    allocation_count: usize,
    free_block_count: usize,
}

impl ExpHeapStats {
    /// Returns the heap's total capacity.
    #[must_use]
    pub const fn capacity(self) -> usize {
        self.capacity
    }

    /// Returns the sum of all currently free ranges.
    #[must_use]
    pub const fn total_free_size(self) -> usize {
        self.total_free_size
    }

    /// Returns the largest contiguous free range.
    #[must_use]
    pub const fn largest_free_block(self) -> usize {
        self.largest_free_block
    }

    /// Returns the number of live allocations.
    #[must_use]
    pub const fn allocation_count(self) -> usize {
        self.allocation_count
    }

    /// Returns the number of disjoint free ranges.
    #[must_use]
    pub const fn free_block_count(self) -> usize {
        self.free_block_count
    }
}

/// Errors returned by the host-side expandable heap model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExpHeapError {
    /// Heap capacity must be greater than zero.
    ZeroCapacity,
    /// Allocation size must be greater than zero.
    ZeroSize,
    /// Alignment must be a non-zero power of two.
    InvalidAlignment(usize),
    /// Stable aligned storage could not be allocated.
    StorageAllocationFailed {
        /// Number of bytes requested for the heap backing.
        size: usize,
    },
    /// Requested alignment exceeds the backing's physical guarantee.
    AlignmentTooLarge {
        /// Heap whose backing cannot provide the requested alignment.
        heap: ExpHeapId,
        /// Alignment requested by the caller.
        requested: usize,
        /// Physical base alignment guaranteed by the backing.
        guaranteed: usize,
    },
    /// The selected heap does not exist.
    UnknownHeap(ExpHeapId),
    /// The heap cannot be destroyed while allocations remain live.
    HeapInUse {
        /// Heap that still contains live allocations.
        heap: ExpHeapId,
        /// Number of outstanding allocations.
        allocations: usize,
    },
    /// No free range can satisfy the request.
    OutOfMemory {
        /// Heap that could not satisfy the request.
        heap: ExpHeapId,
        /// Number of payload bytes requested.
        requested: usize,
        /// Requested alignment.
        alignment: usize,
        /// Largest current contiguous free range.
        largest_free_block: usize,
        /// Sum of all current free ranges.
        total_free_size: usize,
    },
    /// An allocation handle is stale, forged, or belongs to another heap.
    InvalidAllocationHandle,
    /// The requested size is larger than the current allocation; growth is not modeled.
    CannotGrowAllocation {
        /// Current size of the live allocation.
        current_size: usize,
        /// Requested replacement size.
        requested_size: usize,
    },
    /// The monotonically increasing heap identity space was exhausted.
    HeapIdExhausted,
    /// The monotonically increasing allocation identity space was exhausted.
    AllocationIdExhausted,
    /// Internal free-range metadata failed an invariant check.
    HeapMetadataCorrupt(ExpHeapId),
}

impl Display for ExpHeapError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroCapacity => formatter.write_str("expandable heap capacity must be non-zero"),
            Self::ZeroSize => {
                formatter.write_str("expandable heap allocation size must be non-zero")
            }
            Self::InvalidAlignment(alignment) => {
                write!(formatter, "invalid expandable heap alignment {alignment}")
            }
            Self::StorageAllocationFailed { size } => {
                write!(
                    formatter,
                    "could not allocate {size} bytes for expandable heap"
                )
            }
            Self::AlignmentTooLarge {
                heap,
                requested,
                guaranteed,
            } => write!(
                formatter,
                "{heap:?} guarantees {guaranteed}-byte base alignment, below requested {requested}"
            ),
            Self::UnknownHeap(heap) => write!(formatter, "{heap:?} expandable heap does not exist"),
            Self::HeapInUse { heap, allocations } => write!(
                formatter,
                "cannot destroy {heap:?} expandable heap with {allocations} live allocations"
            ),
            Self::OutOfMemory {
                heap,
                requested,
                alignment,
                largest_free_block,
                total_free_size,
            } => write!(
                formatter,
                "{heap:?} cannot allocate {requested} bytes at alignment {alignment}; largest block is {largest_free_block} bytes and total free space is {total_free_size} bytes"
            ),
            Self::InvalidAllocationHandle => {
                formatter.write_str("expandable heap allocation handle is invalid or already freed")
            }
            Self::CannotGrowAllocation {
                current_size,
                requested_size,
            } => write!(
                formatter,
                "cannot grow expandable heap allocation from {current_size} to {requested_size} bytes"
            ),
            Self::HeapIdExhausted => formatter.write_str("expandable heap identifiers exhausted"),
            Self::AllocationIdExhausted => {
                formatter.write_str("expandable heap allocation identifiers exhausted")
            }
            Self::HeapMetadataCorrupt(heap) => {
                write!(
                    formatter,
                    "{heap:?} expandable heap free-range metadata is inconsistent"
                )
            }
        }
    }
}

impl Error for ExpHeapError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AllocationRecord {
    side: ExpHeapSide,
    offset: usize,
    size: usize,
    alignment: usize,
    group_id: ExpHeapGroupId,
}

#[derive(Debug)]
struct ExpHeap {
    storage: AlignedStorage,
    free_ranges: BTreeMap<usize, usize>,
    active: HashMap<u64, AllocationRecord>,
    current_group_id: ExpHeapGroupId,
}

impl ExpHeap {
    fn new(capacity: usize, base_alignment: usize) -> Result<Self, ExpHeapError> {
        if capacity == 0 {
            return Err(ExpHeapError::ZeroCapacity);
        }
        if !base_alignment.is_power_of_two() {
            return Err(ExpHeapError::InvalidAlignment(base_alignment));
        }
        let storage = AlignedStorage::try_new(capacity, base_alignment)
            .ok_or(ExpHeapError::StorageAllocationFailed { size: capacity })?;
        let mut free_ranges = BTreeMap::new();
        free_ranges.insert(0, capacity);
        Ok(Self {
            storage,
            free_ranges,
            active: HashMap::new(),
            current_group_id: DEFAULT_EXP_HEAP_GROUP_ID,
        })
    }

    fn stats(&self) -> ExpHeapStats {
        ExpHeapStats {
            capacity: self.storage.capacity(),
            total_free_size: self.free_ranges.values().copied().sum(),
            largest_free_block: self.free_ranges.values().copied().max().unwrap_or_default(),
            allocation_count: self.active.len(),
            free_block_count: self.free_ranges.len(),
        }
    }

    fn plan(
        &self,
        heap: ExpHeapId,
        side: ExpHeapSide,
        size: usize,
        alignment: usize,
    ) -> Result<(usize, usize), ExpHeapError> {
        if size == 0 {
            return Err(ExpHeapError::ZeroSize);
        }
        if !alignment.is_power_of_two() {
            return Err(ExpHeapError::InvalidAlignment(alignment));
        }
        let guaranteed = self.storage.alignment();
        if alignment > guaranteed {
            return Err(ExpHeapError::AlignmentTooLarge {
                heap,
                requested: alignment,
                guaranteed,
            });
        }

        let candidate = match side {
            ExpHeapSide::Low => self.free_ranges.iter().find_map(|(&start, &length)| {
                let end = start.checked_add(length)?;
                let offset = align_up(start, alignment)?;
                let allocation_end = offset.checked_add(size)?;
                (allocation_end <= end).then_some((start, offset))
            }),
            ExpHeapSide::High => self.free_ranges.iter().rev().find_map(|(&start, &length)| {
                let end = start.checked_add(length)?;
                let raw_offset = end.checked_sub(size)?;
                let offset = align_down(raw_offset, alignment);
                (offset >= start).then_some((start, offset))
            }),
        };

        candidate.ok_or_else(|| {
            let stats = self.stats();
            ExpHeapError::OutOfMemory {
                heap,
                requested: size,
                alignment,
                largest_free_block: stats.largest_free_block,
                total_free_size: stats.total_free_size,
            }
        })
    }

    fn reserve(
        &mut self,
        allocation: ExpHeapAllocation,
        range_start: usize,
    ) -> Result<ExpHeapAllocation, ExpHeapError> {
        let heap = allocation.heap;
        if self.active.contains_key(&allocation.id) {
            return Err(ExpHeapError::HeapMetadataCorrupt(heap));
        }
        let Some(range_size) = self.free_ranges.remove(&range_start) else {
            return Err(ExpHeapError::HeapMetadataCorrupt(heap));
        };
        let Some(range_end) = range_start.checked_add(range_size) else {
            return Err(ExpHeapError::HeapMetadataCorrupt(heap));
        };
        let Some(allocation_end) = allocation.offset.checked_add(allocation.size) else {
            return Err(ExpHeapError::HeapMetadataCorrupt(heap));
        };
        if allocation.offset < range_start || allocation_end > range_end {
            self.free_ranges.insert(range_start, range_size);
            return Err(ExpHeapError::HeapMetadataCorrupt(heap));
        }

        if allocation.offset > range_start {
            self.free_ranges
                .insert(range_start, allocation.offset - range_start);
        }
        if allocation_end < range_end {
            self.free_ranges
                .insert(allocation_end, range_end - allocation_end);
        }

        self.active.insert(
            allocation.id,
            AllocationRecord {
                side: allocation.side,
                offset: allocation.offset,
                size: allocation.size,
                alignment: allocation.alignment,
                group_id: allocation.group_id,
            },
        );
        Ok(allocation)
    }

    fn release_range(
        &mut self,
        heap: ExpHeapId,
        offset: usize,
        size: usize,
    ) -> Result<(), ExpHeapError> {
        Self::release_range_in(heap, &mut self.free_ranges, offset, size)
    }

    fn release_range_in(
        heap: ExpHeapId,
        free_ranges: &mut BTreeMap<usize, usize>,
        offset: usize,
        size: usize,
    ) -> Result<(), ExpHeapError> {
        let mut start = offset;
        let mut end = offset
            .checked_add(size)
            .ok_or(ExpHeapError::HeapMetadataCorrupt(heap))?;

        if let Some((&previous_start, &previous_size)) = free_ranges.range(..start).next_back() {
            let previous_end = previous_start
                .checked_add(previous_size)
                .ok_or(ExpHeapError::HeapMetadataCorrupt(heap))?;
            if previous_end > start {
                return Err(ExpHeapError::HeapMetadataCorrupt(heap));
            }
            if previous_end == start {
                free_ranges.remove(&previous_start);
                start = previous_start;
            }
        }

        if let Some((&next_start, &next_size)) = free_ranges.range(start..).next() {
            if next_start < end {
                return Err(ExpHeapError::HeapMetadataCorrupt(heap));
            }
            if next_start == end {
                end = next_start
                    .checked_add(next_size)
                    .ok_or(ExpHeapError::HeapMetadataCorrupt(heap))?;
                free_ranges.remove(&next_start);
            }
        }

        if free_ranges.insert(start, end - start).is_some() {
            return Err(ExpHeapError::HeapMetadataCorrupt(heap));
        }
        Ok(())
    }
}

/// Single-owner manager for independent expandable heap instances.
///
/// The manager requires exclusive mutable access for mutations. Allocation
/// handles expose offsets, not raw pointers, and remain valid only while their
/// exact allocation record is active in this manager.
#[derive(Debug)]
pub struct ExpHeapManager {
    heaps: BTreeMap<ExpHeapId, ExpHeap>,
    next_heap_id: u32,
    next_allocation_id: u64,
}

impl ExpHeapManager {
    /// Creates an empty expandable heap manager.
    #[must_use]
    pub fn new() -> Self {
        Self {
            heaps: BTreeMap::new(),
            next_heap_id: 1,
            next_allocation_id: 1,
        }
    }

    /// Creates a heap with stable backing storage and explicit base alignment.
    pub fn create_heap(
        &mut self,
        capacity: usize,
        base_alignment: usize,
    ) -> Result<ExpHeapId, ExpHeapError> {
        let heap = ExpHeap::new(capacity, base_alignment)?;
        let id = self.next_heap_id;
        let next_id = id.checked_add(1).ok_or(ExpHeapError::HeapIdExhausted)?;
        let heap_id = ExpHeapId(id);
        self.heaps.insert(heap_id, heap);
        self.next_heap_id = next_id;
        Ok(heap_id)
    }

    /// Replaces the group inherited by subsequent allocations and returns the previous group.
    ///
    /// Existing allocations retain the group they received when they were created.
    pub fn set_group_id(
        &mut self,
        heap: ExpHeapId,
        group_id: ExpHeapGroupId,
    ) -> Result<ExpHeapGroupId, ExpHeapError> {
        let state = self
            .heaps
            .get_mut(&heap)
            .ok_or(ExpHeapError::UnknownHeap(heap))?;
        let previous = state.current_group_id;
        state.current_group_id = group_id;
        Ok(previous)
    }

    /// Returns the group inherited by subsequent allocations.
    pub fn current_group_id(&self, heap: ExpHeapId) -> Result<ExpHeapGroupId, ExpHeapError> {
        self.heaps
            .get(&heap)
            .map(|state| state.current_group_id)
            .ok_or(ExpHeapError::UnknownHeap(heap))
    }

    /// Counts live allocations tagged with one group identifier.
    pub fn group_allocation_count(
        &self,
        heap: ExpHeapId,
        group_id: ExpHeapGroupId,
    ) -> Result<usize, ExpHeapError> {
        let state = self
            .heaps
            .get(&heap)
            .ok_or(ExpHeapError::UnknownHeap(heap))?;
        Ok(state
            .active
            .values()
            .filter(|record| record.group_id == group_id)
            .count())
    }

    /// Releases every allocation in a group and returns the number of released blocks.
    ///
    /// The new free-range map is built and validated before any allocation record
    /// is removed, so metadata errors leave the heap's active allocations unchanged.
    pub fn free_group(
        &mut self,
        heap: ExpHeapId,
        group_id: ExpHeapGroupId,
    ) -> Result<usize, ExpHeapError> {
        let state = self
            .heaps
            .get_mut(&heap)
            .ok_or(ExpHeapError::UnknownHeap(heap))?;
        let selected: Vec<(u64, AllocationRecord)> = state
            .active
            .iter()
            .filter_map(|(&id, &record)| (record.group_id == group_id).then_some((id, record)))
            .collect();
        if selected.is_empty() {
            return Ok(0);
        }

        let mut next_free_ranges = state.free_ranges.clone();
        for (_, record) in &selected {
            ExpHeap::release_range_in(heap, &mut next_free_ranges, record.offset, record.size)?;
        }

        state.free_ranges = next_free_ranges;
        for (id, _) in &selected {
            state.active.remove(id);
        }
        Ok(selected.len())
    }

    /// Visits allocations in ascending offset order with an immutable payload view.
    pub fn visit_allocations(
        &self,
        heap: ExpHeapId,
        mut visitor: impl FnMut(ExpHeapAllocation, &[u8]),
    ) -> Result<(), ExpHeapError> {
        let state = self
            .heaps
            .get(&heap)
            .ok_or(ExpHeapError::UnknownHeap(heap))?;
        let mut allocations: Vec<(u64, AllocationRecord)> = state
            .active
            .iter()
            .map(|(&id, &record)| (id, record))
            .collect();
        allocations.sort_unstable_by_key(|(_, record)| record.offset);

        for (id, record) in allocations {
            let end = record
                .offset
                .checked_add(record.size)
                .ok_or(ExpHeapError::HeapMetadataCorrupt(heap))?;
            let bytes = state
                .storage
                .as_slice()
                .get(record.offset..end)
                .ok_or(ExpHeapError::HeapMetadataCorrupt(heap))?;
            visitor(
                ExpHeapAllocation {
                    id,
                    heap,
                    side: record.side,
                    offset: record.offset,
                    size: record.size,
                    alignment: record.alignment,
                    group_id: record.group_id,
                },
                bytes,
            );
        }
        Ok(())
    }

    /// Visits allocations in ascending offset order with exclusive payload access.
    ///
    /// The callback cannot mutate manager metadata or free allocations while the
    /// visit is active; it can inspect or update the bytes of each payload.
    pub fn visit_allocations_mut(
        &mut self,
        heap: ExpHeapId,
        mut visitor: impl FnMut(ExpHeapAllocation, &mut [u8]),
    ) -> Result<(), ExpHeapError> {
        let state = self
            .heaps
            .get_mut(&heap)
            .ok_or(ExpHeapError::UnknownHeap(heap))?;
        let mut allocations: Vec<(u64, AllocationRecord)> = state
            .active
            .iter()
            .map(|(&id, &record)| (id, record))
            .collect();
        allocations.sort_unstable_by_key(|(_, record)| record.offset);

        for (id, record) in allocations {
            let end = record
                .offset
                .checked_add(record.size)
                .ok_or(ExpHeapError::HeapMetadataCorrupt(heap))?;
            let bytes = state
                .storage
                .as_mut_slice()
                .get_mut(record.offset..end)
                .ok_or(ExpHeapError::HeapMetadataCorrupt(heap))?;
            visitor(
                ExpHeapAllocation {
                    id,
                    heap,
                    side: record.side,
                    offset: record.offset,
                    size: record.size,
                    alignment: record.alignment,
                    group_id: record.group_id,
                },
                bytes,
            );
        }
        Ok(())
    }

    /// Destroys an empty heap; live allocations prevent destruction.
    pub fn destroy_heap(&mut self, heap: ExpHeapId) -> Result<(), ExpHeapError> {
        let state = self
            .heaps
            .get(&heap)
            .ok_or(ExpHeapError::UnknownHeap(heap))?;
        if !state.active.is_empty() {
            return Err(ExpHeapError::HeapInUse {
                heap,
                allocations: state.active.len(),
            });
        }
        self.heaps.remove(&heap);
        Ok(())
    }

    /// Allocates from the low-address side of a heap.
    pub fn allocate_low(
        &mut self,
        heap: ExpHeapId,
        size: usize,
        alignment: usize,
    ) -> Result<ExpHeapAllocation, ExpHeapError> {
        self.allocate(heap, ExpHeapSide::Low, size, alignment)
    }

    /// Allocates from the high-address side of a heap.
    pub fn allocate_high(
        &mut self,
        heap: ExpHeapId,
        size: usize,
        alignment: usize,
    ) -> Result<ExpHeapAllocation, ExpHeapError> {
        self.allocate(heap, ExpHeapSide::High, size, alignment)
    }

    /// Maps the signed alignment convention used by Platinum's NNS heap calls.
    ///
    /// A positive value selects the low-address side; a negative value selects
    /// the high-address side. The absolute value is the requested alignment.
    /// Zero and non-power-of-two magnitudes are rejected.
    pub fn allocate_with_nns_alignment(
        &mut self,
        heap: ExpHeapId,
        size: usize,
        signed_alignment: i32,
    ) -> Result<ExpHeapAllocation, ExpHeapError> {
        let side = if signed_alignment.is_negative() {
            ExpHeapSide::High
        } else {
            ExpHeapSide::Low
        };
        self.allocate(heap, side, size, signed_alignment.unsigned_abs() as usize)
    }

    /// Shrinks a live allocation without moving its start address.
    ///
    /// This intentionally models the shrinking-only use observed in
    /// Platinum's heap wrapper. Growing allocations is not implemented.
    /// The returned handle replaces the old handle.
    pub fn shrink(
        &mut self,
        allocation: ExpHeapAllocation,
        new_size: usize,
    ) -> Result<ExpHeapAllocation, ExpHeapError> {
        if new_size == 0 {
            return Err(ExpHeapError::ZeroSize);
        }
        let state = self
            .heaps
            .get_mut(&allocation.heap)
            .ok_or(ExpHeapError::InvalidAllocationHandle)?;
        let expected = AllocationRecord {
            side: allocation.side,
            offset: allocation.offset,
            size: allocation.size,
            alignment: allocation.alignment,
            group_id: allocation.group_id,
        };
        if state.active.get(&allocation.id).copied() != Some(expected) {
            return Err(ExpHeapError::InvalidAllocationHandle);
        }
        if new_size > allocation.size {
            return Err(ExpHeapError::CannotGrowAllocation {
                current_size: allocation.size,
                requested_size: new_size,
            });
        }
        if new_size == allocation.size {
            return Ok(allocation);
        }

        let released_offset = allocation
            .offset
            .checked_add(new_size)
            .ok_or(ExpHeapError::HeapMetadataCorrupt(allocation.heap))?;
        let released_size = allocation.size - new_size;
        state.release_range(allocation.heap, released_offset, released_size)?;

        let resized = ExpHeapAllocation {
            size: new_size,
            ..allocation
        };
        state.active.insert(
            allocation.id,
            AllocationRecord {
                side: allocation.side,
                offset: allocation.offset,
                size: new_size,
                alignment: allocation.alignment,
                group_id: allocation.group_id,
            },
        );
        Ok(resized)
    }

    /// Frees a live allocation and coalesces adjacent free ranges.
    pub fn free(&mut self, allocation: ExpHeapAllocation) -> Result<(), ExpHeapError> {
        let state = self
            .heaps
            .get_mut(&allocation.heap)
            .ok_or(ExpHeapError::InvalidAllocationHandle)?;
        let expected = AllocationRecord {
            side: allocation.side,
            offset: allocation.offset,
            size: allocation.size,
            alignment: allocation.alignment,
            group_id: allocation.group_id,
        };
        if state.active.get(&allocation.id).copied() != Some(expected) {
            return Err(ExpHeapError::InvalidAllocationHandle);
        }

        state.release_range(allocation.heap, allocation.offset, allocation.size)?;
        state.active.remove(&allocation.id);
        Ok(())
    }

    /// Returns a shared byte view of a live allocation's payload.
    pub fn allocation_bytes(&self, allocation: ExpHeapAllocation) -> Result<&[u8], ExpHeapError> {
        let (heap, start, end) = self.validate_allocation(allocation)?;
        let state = self
            .heaps
            .get(&heap)
            .ok_or(ExpHeapError::InvalidAllocationHandle)?;
        Ok(&state.storage.as_slice()[start..end])
    }

    /// Returns a mutable byte view of a live allocation's payload.
    pub fn allocation_bytes_mut(
        &mut self,
        allocation: ExpHeapAllocation,
    ) -> Result<&mut [u8], ExpHeapError> {
        let (heap, start, end) = self.validate_allocation(allocation)?;
        let state = self
            .heaps
            .get_mut(&heap)
            .ok_or(ExpHeapError::InvalidAllocationHandle)?;
        Ok(&mut state.storage.as_mut_slice()[start..end])
    }

    /// Clears the payload bytes of one live allocation.
    pub fn clear(&mut self, allocation: ExpHeapAllocation) -> Result<(), ExpHeapError> {
        self.allocation_bytes_mut(allocation)?.fill(0);
        Ok(())
    }

    /// Returns capacity and free-range metrics for a heap.
    pub fn stats(&self, heap: ExpHeapId) -> Result<ExpHeapStats, ExpHeapError> {
        self.heaps
            .get(&heap)
            .map(ExpHeap::stats)
            .ok_or(ExpHeapError::UnknownHeap(heap))
    }

    /// Returns the total number of free bytes in a heap.
    pub fn total_free_size(&self, heap: ExpHeapId) -> Result<usize, ExpHeapError> {
        Ok(self.stats(heap)?.total_free_size())
    }

    /// Returns the largest contiguous free block in a heap.
    pub fn largest_free_block(&self, heap: ExpHeapId) -> Result<usize, ExpHeapError> {
        Ok(self.stats(heap)?.largest_free_block())
    }

    /// Returns the capacity of a heap.
    pub fn capacity(&self, heap: ExpHeapId) -> Result<usize, ExpHeapError> {
        Ok(self.stats(heap)?.capacity())
    }

    /// Returns the number of live allocations in a heap.
    pub fn allocation_count(&self, heap: ExpHeapId) -> Result<usize, ExpHeapError> {
        Ok(self.stats(heap)?.allocation_count())
    }

    fn allocate(
        &mut self,
        heap_id: ExpHeapId,
        side: ExpHeapSide,
        size: usize,
        alignment: usize,
    ) -> Result<ExpHeapAllocation, ExpHeapError> {
        let (range_start, offset, group_id) = {
            let state = self
                .heaps
                .get(&heap_id)
                .ok_or(ExpHeapError::UnknownHeap(heap_id))?;
            let (range_start, offset) = state.plan(heap_id, side, size, alignment)?;
            (range_start, offset, state.current_group_id)
        };

        let id = self.next_allocation_id;
        let next_id = id
            .checked_add(1)
            .ok_or(ExpHeapError::AllocationIdExhausted)?;
        let allocation = ExpHeapAllocation {
            id,
            heap: heap_id,
            side,
            offset,
            size,
            alignment,
            group_id,
        };
        let allocation = self
            .heaps
            .get_mut(&heap_id)
            .ok_or(ExpHeapError::UnknownHeap(heap_id))?
            .reserve(allocation, range_start)?;
        self.next_allocation_id = next_id;
        Ok(allocation)
    }

    fn validate_allocation(
        &self,
        allocation: ExpHeapAllocation,
    ) -> Result<(ExpHeapId, usize, usize), ExpHeapError> {
        let state = self
            .heaps
            .get(&allocation.heap)
            .ok_or(ExpHeapError::InvalidAllocationHandle)?;
        let expected = AllocationRecord {
            side: allocation.side,
            offset: allocation.offset,
            size: allocation.size,
            alignment: allocation.alignment,
            group_id: allocation.group_id,
        };
        if state.active.get(&allocation.id).copied() != Some(expected) {
            return Err(ExpHeapError::InvalidAllocationHandle);
        }
        let end = allocation
            .offset
            .checked_add(allocation.size)
            .ok_or(ExpHeapError::InvalidAllocationHandle)?;
        Ok((allocation.heap, allocation.offset, end))
    }
}

impl Default for ExpHeapManager {
    fn default() -> Self {
        Self::new()
    }
}

fn align_up(value: usize, alignment: usize) -> Option<usize> {
    value
        .checked_add(alignment - 1)
        .map(|value| value & !(alignment - 1))
}

fn align_down(value: usize, alignment: usize) -> usize {
    value & !(alignment - 1)
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_EXP_HEAP_ALIGNMENT, ExpHeapError, ExpHeapManager, ExpHeapSide};

    fn manager_with_heap(capacity: usize) -> (ExpHeapManager, super::ExpHeapId) {
        let mut manager = ExpHeapManager::new();
        let heap = manager
            .create_heap(capacity, DEFAULT_EXP_HEAP_ALIGNMENT)
            .expect("heap created");
        (manager, heap)
    }

    #[test]
    fn group_ids_are_captured_and_group_free_releases_only_matching_blocks() {
        use super::ExpHeapGroupId;

        let (mut manager, heap) = manager_with_heap(1024);
        let group_a = ExpHeapGroupId::new(7);
        let group_b = ExpHeapGroupId::new(12);

        assert_eq!(
            manager.current_group_id(heap),
            Ok(super::DEFAULT_EXP_HEAP_GROUP_ID)
        );
        assert_eq!(
            manager.set_group_id(heap, group_a),
            Ok(super::DEFAULT_EXP_HEAP_GROUP_ID)
        );
        let first = manager
            .allocate_low(heap, 80, 4)
            .expect("group A low allocation");
        let second = manager
            .allocate_high(heap, 96, 8)
            .expect("group A high allocation");
        assert_eq!(first.group_id(), group_a);
        assert_eq!(second.group_id(), group_a);

        assert_eq!(manager.set_group_id(heap, group_b), Ok(group_a));
        let retained = manager
            .allocate_low(heap, 128, 16)
            .expect("group B allocation");
        assert_eq!(retained.group_id(), group_b);
        assert_eq!(manager.group_allocation_count(heap, group_a), Ok(2));
        assert_eq!(manager.group_allocation_count(heap, group_b), Ok(1));

        assert_eq!(manager.free_group(heap, group_a), Ok(2));
        assert_eq!(manager.group_allocation_count(heap, group_a), Ok(0));
        assert_eq!(manager.group_allocation_count(heap, group_b), Ok(1));
        assert_eq!(
            manager
                .allocation_bytes(retained)
                .expect("group B survives"),
            &[0; 128]
        );
        assert_eq!(
            manager.free(first),
            Err(ExpHeapError::InvalidAllocationHandle)
        );
        assert_eq!(manager.stats(heap).unwrap().allocation_count(), 1);

        manager
            .free(retained)
            .expect("free remaining group B allocation");
        assert_eq!(manager.free_group(heap, group_b), Ok(0));
        assert_eq!(manager.total_free_size(heap), Ok(1024));
    }

    #[test]
    fn allocation_visitors_are_ordered_and_mutable_visitors_touch_only_payloads() {
        use super::ExpHeapGroupId;

        let (mut manager, heap) = manager_with_heap(512);
        let group = ExpHeapGroupId::new(42);
        manager.set_group_id(heap, group).unwrap();
        let high = manager.allocate_high(heap, 32, 4).unwrap();
        let low = manager.allocate_low(heap, 16, 4).unwrap();

        manager.allocation_bytes_mut(high).unwrap().fill(0xBB);
        manager.allocation_bytes_mut(low).unwrap().fill(0xAA);

        let mut visited = Vec::new();
        manager
            .visit_allocations(heap, |allocation, bytes| {
                visited.push((allocation.offset(), allocation.group_id(), bytes[0]));
            })
            .unwrap();
        assert_eq!(
            visited,
            vec![(low.offset(), group, 0xAA), (high.offset(), group, 0xBB)]
        );

        manager
            .visit_allocations_mut(heap, |_, bytes| bytes[0] = 0x5A)
            .unwrap();
        assert_eq!(manager.allocation_bytes(low).unwrap()[0], 0x5A);
        assert_eq!(manager.allocation_bytes(high).unwrap()[0], 0x5A);
    }

    #[test]
    fn allocates_from_both_ends_with_requested_alignment() {
        let (mut manager, heap) = manager_with_heap(1024);
        let low = manager.allocate_low(heap, 73, 16).expect("low allocation");
        let high = manager
            .allocate_high(heap, 91, 32)
            .expect("high allocation");

        assert_eq!(low.offset() % 16, 0);
        assert_eq!(high.offset() % 32, 0);
        let base = manager.heaps.get(&heap).unwrap().storage.address();
        assert_eq!((base + low.offset()) % 16, 0);
        assert_eq!((base + high.offset()) % 32, 0);
        assert!(low.offset() + low.size() <= high.offset());
        assert_eq!(low.side(), ExpHeapSide::Low);
        assert_eq!(high.side(), ExpHeapSide::High);
    }

    #[test]
    fn high_allocation_leaves_alignment_padding_free() {
        let (mut manager, heap) = manager_with_heap(1024);
        let allocation = manager
            .allocate_high(heap, 33, 16)
            .expect("high allocation");

        assert_eq!(allocation.offset(), 976);
        assert_eq!(manager.total_free_size(heap).unwrap(), 991);
        assert_eq!(manager.largest_free_block(heap).unwrap(), 976);
    }

    #[test]
    fn distinguishes_total_free_space_from_largest_free_block() {
        let (mut manager, heap) = manager_with_heap(512);
        let first = manager.allocate_low(heap, 128, 4).unwrap();
        let second = manager.allocate_low(heap, 128, 4).unwrap();
        let third = manager.allocate_low(heap, 128, 4).unwrap();
        let fourth = manager.allocate_low(heap, 128, 4).unwrap();

        manager.free(first).unwrap();
        manager.free(third).unwrap();

        let stats = manager.stats(heap).unwrap();
        assert_eq!(stats.total_free_size(), 256);
        assert_eq!(stats.largest_free_block(), 128);
        assert_eq!(stats.free_block_count(), 2);

        manager.free(second).unwrap();
        manager.free(fourth).unwrap();
        assert_eq!(manager.total_free_size(heap).unwrap(), 512);
        assert_eq!(manager.largest_free_block(heap).unwrap(), 512);
    }

    #[test]
    fn coalesces_adjacent_ranges_after_arbitrary_free_order() {
        let (mut manager, heap) = manager_with_heap(512);
        let first = manager.allocate_low(heap, 64, 4).unwrap();
        let second = manager.allocate_low(heap, 64, 4).unwrap();
        let third = manager.allocate_low(heap, 64, 4).unwrap();
        let fourth = manager.allocate_low(heap, 64, 4).unwrap();

        manager.free(second).unwrap();
        manager.free(fourth).unwrap();
        manager.free(third).unwrap();

        assert_eq!(manager.largest_free_block(heap).unwrap(), 448);
        manager.free(first).unwrap();
        assert_eq!(manager.largest_free_block(heap).unwrap(), 512);
        assert_eq!(manager.stats(heap).unwrap().free_block_count(), 1);
    }

    #[test]
    fn signed_nns_alignment_selects_the_correct_heap_end() {
        let (mut manager, heap) = manager_with_heap(1024);
        let low = manager
            .allocate_with_nns_alignment(heap, 33, 16)
            .expect("positive alignment allocates from the low end");
        let high = manager
            .allocate_with_nns_alignment(heap, 33, -16)
            .expect("negative alignment allocates from the high end");

        assert_eq!(low.side(), ExpHeapSide::Low);
        assert_eq!(high.side(), ExpHeapSide::High);
        assert_eq!(low.offset(), 0);
        assert_eq!(high.offset(), 976);
        assert_eq!(
            manager.allocate_with_nns_alignment(heap, 16, 0),
            Err(ExpHeapError::InvalidAlignment(0))
        );
    }

    #[test]
    fn shrink_releases_the_tail_and_invalidates_the_previous_handle() {
        let (mut manager, heap) = manager_with_heap(512);
        let original = manager.allocate_low(heap, 128, 4).unwrap();
        let next = manager.allocate_low(heap, 128, 4).unwrap();

        let resized = manager.shrink(original, 64).unwrap();
        assert_eq!(resized.size(), 64);
        assert_eq!(manager.total_free_size(heap).unwrap(), 320);
        assert_eq!(manager.largest_free_block(heap).unwrap(), 256);
        assert_eq!(
            manager.allocation_bytes(original),
            Err(ExpHeapError::InvalidAllocationHandle)
        );
        assert_eq!(manager.allocation_bytes(resized).unwrap().len(), 64);

        manager.free(next).unwrap();
        manager.free(resized).unwrap();
        assert_eq!(manager.total_free_size(heap).unwrap(), 512);
        assert_eq!(manager.largest_free_block(heap).unwrap(), 512);
    }

    #[test]
    fn shrink_rejects_growth_and_zero_size_without_mutating_heap() {
        let (mut manager, heap) = manager_with_heap(256);
        let allocation = manager.allocate_low(heap, 64, 4).unwrap();

        assert_eq!(
            manager.shrink(allocation, 96),
            Err(ExpHeapError::CannotGrowAllocation {
                current_size: 64,
                requested_size: 96,
            })
        );
        assert_eq!(manager.shrink(allocation, 0), Err(ExpHeapError::ZeroSize));
        assert_eq!(manager.total_free_size(heap).unwrap(), 192);
        assert_eq!(manager.allocation_bytes(allocation).unwrap().len(), 64);
    }

    #[test]
    fn rejects_double_free_and_stale_payload_access() {
        let (mut manager, heap) = manager_with_heap(256);
        let allocation = manager.allocate_low(heap, 32, 8).unwrap();
        manager.free(allocation).unwrap();

        assert_eq!(
            manager.free(allocation),
            Err(ExpHeapError::InvalidAllocationHandle)
        );
        assert_eq!(
            manager.allocation_bytes(allocation),
            Err(ExpHeapError::InvalidAllocationHandle)
        );
    }

    #[test]
    fn rejects_forged_heap_ownership() {
        let (mut manager, first_heap) = manager_with_heap(256);
        let second_heap = manager
            .create_heap(256, DEFAULT_EXP_HEAP_ALIGNMENT)
            .unwrap();
        let allocation = manager.allocate_low(first_heap, 32, 4).unwrap();
        let forged = super::ExpHeapAllocation {
            heap: second_heap,
            ..allocation
        };

        assert_eq!(
            manager.free(forged),
            Err(ExpHeapError::InvalidAllocationHandle)
        );
        assert_eq!(manager.allocation_count(first_heap).unwrap(), 1);
        assert_eq!(manager.allocation_count(second_heap).unwrap(), 0);
    }

    #[test]
    fn reports_out_of_memory_without_mutating_free_ranges() {
        let (mut manager, heap) = manager_with_heap(128);
        let allocation = manager.allocate_low(heap, 96, 4).unwrap();

        assert!(matches!(
            manager.allocate_low(heap, 64, 4),
            Err(ExpHeapError::OutOfMemory {
                heap: failed_heap,
                requested: 64,
                largest_free_block: 32,
                total_free_size: 32,
                ..
            }) if failed_heap == heap
        ));
        assert_eq!(manager.total_free_size(heap).unwrap(), 32);
        manager.free(allocation).unwrap();
        assert_eq!(manager.total_free_size(heap).unwrap(), 128);
    }

    #[test]
    fn validates_size_alignment_and_physical_alignment_guarantee() {
        let (mut manager, heap) = manager_with_heap(256);
        assert_eq!(
            manager.allocate_low(heap, 0, 4),
            Err(ExpHeapError::ZeroSize)
        );
        assert_eq!(
            manager.allocate_low(heap, 8, 3),
            Err(ExpHeapError::InvalidAlignment(3))
        );
        assert_eq!(
            manager.allocate_low(heap, 8, 128),
            Err(ExpHeapError::AlignmentTooLarge {
                heap,
                requested: 128,
                guaranteed: DEFAULT_EXP_HEAP_ALIGNMENT,
            })
        );
    }

    #[test]
    fn requires_live_allocations_to_be_freed_before_heap_destruction() {
        let (mut manager, heap) = manager_with_heap(256);
        let allocation = manager.allocate_low(heap, 32, 4).unwrap();

        assert_eq!(
            manager.destroy_heap(heap),
            Err(ExpHeapError::HeapInUse {
                heap,
                allocations: 1
            })
        );
        manager.free(allocation).unwrap();
        manager.destroy_heap(heap).unwrap();
        assert_eq!(manager.stats(heap), Err(ExpHeapError::UnknownHeap(heap)));
    }

    #[test]
    fn writes_and_clears_only_the_selected_payload() {
        let (mut manager, heap) = manager_with_heap(256);
        let first = manager.allocate_low(heap, 16, 4).unwrap();
        let second = manager.allocate_low(heap, 16, 4).unwrap();

        manager
            .allocation_bytes_mut(first)
            .unwrap()
            .copy_from_slice(b"Arkeon ExpHeap!!");
        manager.allocation_bytes_mut(second).unwrap().fill(0xA5);
        manager.clear(first).unwrap();

        assert_eq!(manager.allocation_bytes(first).unwrap(), &[0; 16]);
        assert_eq!(manager.allocation_bytes(second).unwrap(), &[0xA5; 16]);
    }

    #[test]
    fn heap_ids_are_not_reused_after_destruction() {
        let (mut manager, first) = manager_with_heap(128);
        manager.destroy_heap(first).unwrap();
        let second = manager
            .create_heap(128, DEFAULT_EXP_HEAP_ALIGNMENT)
            .unwrap();
        assert_ne!(first, second);
        assert!(second.get() > first.get());
    }

    #[test]
    fn rejects_unknown_heap_and_invalid_backing_configuration() {
        let mut manager = ExpHeapManager::new();
        assert_eq!(
            manager.create_heap(0, DEFAULT_EXP_HEAP_ALIGNMENT),
            Err(ExpHeapError::ZeroCapacity)
        );
        assert_eq!(
            manager.create_heap(128, 3),
            Err(ExpHeapError::InvalidAlignment(3))
        );
        assert_eq!(
            manager.capacity(super::ExpHeapId(99)),
            Err(ExpHeapError::UnknownHeap(super::ExpHeapId(99)))
        );
    }
}
