//! Deterministic host arenas and nested heaps.
//!
//! Handles remain opaque: this layer deliberately does not expose C pointers.
//! Arena storage has an explicit physical alignment guarantee, but the exact
//! SDK ABI must be implemented before native game units may call these services.

use std::collections::{BTreeMap, HashMap};
use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::aligned_storage::AlignedStorage;
use crate::os_arena::{OsArenaError, OsArenaMemory};

/// Default physical base alignment for newly created host arenas.
pub const DEFAULT_ARENA_ALIGNMENT: usize = 64;

/// Stable identifier for one host memory arena.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ArenaId(u8);

impl ArenaId {
    /// Creates an arena identifier.
    #[must_use]
    pub const fn new(value: u8) -> Self {
        Self(value)
    }

    /// Returns the numeric identifier.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

/// Stable identifier for one heap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HeapId(u16);

impl HeapId {
    /// Creates a heap identifier.
    #[must_use]
    pub const fn new(value: u16) -> Self {
        Self(value)
    }

    /// Returns the numeric identifier.
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

/// Selects the end of a free interval from which memory is reserved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllocationDirection {
    /// Allocate from the lowest available address.
    Low,
    /// Allocate from the highest available address.
    High,
}

/// Opaque handle to a live allocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeapAllocation {
    id: u64,
    heap: HeapId,
    arena: ArenaId,
    local_offset: usize,
    arena_offset: usize,
    size: usize,
}

impl HeapAllocation {
    /// Returns the owning heap.
    #[must_use]
    pub const fn heap_id(self) -> HeapId {
        self.heap
    }

    /// Returns the containing arena.
    #[must_use]
    pub const fn arena_id(self) -> ArenaId {
        self.arena
    }

    /// Returns the byte offset inside the arena.
    ///
    /// This is an offset, not a native pointer. The containing arena exposes
    /// an explicit physical alignment guarantee, and requests are checked
    /// against it before offsets are assigned.
    #[must_use]
    pub const fn offset_in_arena(self) -> usize {
        self.arena_offset
    }

    /// Returns the requested payload size.
    #[must_use]
    pub const fn size(self) -> usize {
        self.size
    }
}

/// Errors reported by arena and heap operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemoryError {
    /// A capacity or heap-table limit cannot be zero.
    ZeroCapacity,
    /// A user allocation cannot have zero size.
    ZeroSize,
    /// Alignment must be a non-zero power of two.
    InvalidAlignment(usize),
    /// The arena backing store could not be reserved.
    ArenaAllocationFailed {
        /// Number of bytes requested for the arena backing store.
        size: usize,
    },
    /// A requested allocation alignment exceeds the arena's physical guarantee.
    ArenaAlignmentTooSmall {
        /// Arena whose backing storage has insufficient alignment.
        arena: ArenaId,
        /// Alignment requested by the heap or allocation operation.
        requested: usize,
        /// Physical alignment guaranteed by the arena backing storage.
        guaranteed: usize,
    },
    /// An arena identifier is already registered.
    ArenaAlreadyExists(ArenaId),
    /// An arena identifier is not registered.
    UnknownArena(ArenaId),
    /// An arena still owns one or more heaps.
    ArenaInUse(ArenaId),
    /// A heap identifier is already registered.
    HeapAlreadyExists(HeapId),
    /// A heap identifier is not registered.
    UnknownHeap(HeapId),
    /// The configured maximum number of heaps has been reached.
    HeapTableFull {
        /// Configured maximum number of simultaneous heaps.
        maximum: usize,
    },
    /// No free interval can satisfy the request.
    OutOfMemory {
        /// Heap that could not satisfy the request; none means direct arena reservation.
        heap: Option<HeapId>,
        /// Arena containing the exhausted region.
        arena: ArenaId,
        /// Number of bytes requested by the caller.
        requested: usize,
        /// Largest contiguous free interval at the time of failure.
        largest_free_block: usize,
    },
    /// A handle is stale, forged, or belongs to another heap.
    InvalidAllocationHandle,
    /// A heap cannot be destroyed while allocations remain.
    HeapHasAllocations {
        /// Heap that still owns live user allocations.
        heap: HeapId,
        /// Number of live allocations preventing destruction.
        allocations: usize,
    },
    /// A heap cannot be destroyed while children remain.
    HeapHasChildren(HeapId),
    /// The monotonic allocation identifier space was exhausted.
    AllocationIdExhausted,
    /// A shared OS arena backing requires scoped access instead of a borrowed slice.
    ExternalBackingRequiresScopedAccess,
    /// An operation on a shared OS arena backing failed.
    OsArena(OsArenaError),
}

impl Display for MemoryError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroCapacity => f.write_str("capacity must be greater than zero"),
            Self::ZeroSize => f.write_str("allocation size must be greater than zero"),
            Self::InvalidAlignment(a) => {
                write!(f, "invalid alignment {a}; expected a power of two")
            }
            Self::ArenaAllocationFailed { size } => {
                write!(f, "could not reserve {size} bytes for arena")
            }
            Self::ArenaAlignmentTooSmall {
                arena,
                requested,
                guaranteed,
            } => write!(
                f,
                "arena {} guarantees {guaranteed}-byte base alignment, below requested {requested}",
                arena.get()
            ),
            Self::ArenaAlreadyExists(id) => write!(f, "arena {} already exists", id.get()),
            Self::UnknownArena(id) => write!(f, "arena {} does not exist", id.get()),
            Self::ArenaInUse(id) => write!(f, "arena {} still owns heaps", id.get()),
            Self::HeapAlreadyExists(id) => write!(f, "heap {} already exists", id.get()),
            Self::UnknownHeap(id) => write!(f, "heap {} does not exist", id.get()),
            Self::HeapTableFull { maximum } => write!(f, "heap table limit {maximum} reached"),
            Self::OutOfMemory {
                heap,
                arena,
                requested,
                largest_free_block,
            } => {
                if let Some(heap) = heap {
                    write!(
                        f,
                        "heap {} in arena {} cannot allocate {requested} bytes; largest free block is {largest_free_block}",
                        heap.get(),
                        arena.get()
                    )
                } else {
                    write!(
                        f,
                        "arena {} cannot reserve {requested} bytes; largest free block is {largest_free_block}",
                        arena.get()
                    )
                }
            }
            Self::InvalidAllocationHandle => {
                f.write_str("allocation handle is invalid or no longer active")
            }
            Self::HeapHasAllocations { heap, allocations } => {
                write!(f, "heap {} still has {allocations} allocations", heap.get())
            }
            Self::HeapHasChildren(id) => write!(f, "heap {} still has child heaps", id.get()),
            Self::AllocationIdExhausted => f.write_str("allocation identifiers exhausted"),
            Self::ExternalBackingRequiresScopedAccess => {
                f.write_str("shared OS arena bytes require scoped access")
            }
            Self::OsArena(error) => Display::fmt(error, f),
        }
    }
}
impl Error for MemoryError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::OsArena(error) => Some(error),
            _ => None,
        }
    }
}

impl From<OsArenaError> for MemoryError {
    fn from(value: OsArenaError) -> Self {
        Self::OsArena(value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RangeToken {
    id: u64,
    offset: usize,
    size: usize,
}

#[derive(Debug)]
struct RangeAllocator {
    capacity: usize,
    free: BTreeMap<usize, usize>,
    active: HashMap<u64, RangeToken>,
}

impl RangeAllocator {
    fn new(capacity: usize) -> Self {
        let mut free = BTreeMap::new();
        free.insert(0, capacity);
        Self {
            capacity,
            free,
            active: HashMap::new(),
        }
    }

    fn allocate(
        &mut self,
        id: u64,
        size: usize,
        alignment: usize,
        direction: AllocationDirection,
    ) -> Option<RangeToken> {
        if size == 0 || !alignment.is_power_of_two() || self.active.contains_key(&id) {
            return None;
        }

        let candidate = match direction {
            AllocationDirection::Low => self.free.iter().find_map(|(&start, &length)| {
                let aligned = align_up(start, alignment)?;
                let end = aligned.checked_add(size)?;
                let free_end = start.checked_add(length)?;
                (end <= free_end).then_some((start, length, aligned))
            }),
            AllocationDirection::High => self.free.iter().rev().find_map(|(&start, &length)| {
                let free_end = start.checked_add(length)?;
                let raw_start = free_end.checked_sub(size)?;
                let aligned = align_down(raw_start, alignment);
                (aligned >= start).then_some((start, length, aligned))
            }),
        }?;

        let (free_start, free_length, allocated_start) = candidate;
        let free_end = free_start.checked_add(free_length)?;
        let allocated_end = allocated_start.checked_add(size)?;
        self.free.remove(&free_start);
        if allocated_start > free_start {
            self.free.insert(free_start, allocated_start - free_start);
        }
        if allocated_end < free_end {
            self.free.insert(allocated_end, free_end - allocated_end);
        }

        let token = RangeToken {
            id,
            offset: allocated_start,
            size,
        };
        self.active.insert(id, token);
        Some(token)
    }

    fn release(&mut self, token: RangeToken) -> bool {
        if self.active.get(&token.id) != Some(&token) {
            return false;
        }
        self.active.remove(&token.id);
        self.insert_free(token.offset, token.size);
        true
    }

    fn insert_free(&mut self, mut start: usize, mut size: usize) {
        if let Some((&previous_start, &previous_size)) = self.free.range(..start).next_back()
            && previous_start + previous_size == start
        {
            self.free.remove(&previous_start);
            start = previous_start;
            size += previous_size;
        }
        let end = start + size;
        if let Some((&next_start, &next_size)) = self.free.range(start..).next()
            && end == next_start
        {
            self.free.remove(&next_start);
            size += next_size;
        }
        self.free.insert(start, size);
    }

    fn total_free(&self) -> usize {
        self.free.values().copied().sum()
    }
    fn largest_free(&self) -> usize {
        self.free.values().copied().max().unwrap_or(0)
    }
    fn active_count(&self) -> usize {
        self.active.len()
    }
    fn active_token(&self, id: u64) -> Option<RangeToken> {
        self.active.get(&id).copied()
    }
    fn capacity(&self) -> usize {
        self.capacity
    }
}

fn align_up(value: usize, alignment: usize) -> Option<usize> {
    value
        .checked_add(alignment - 1)
        .map(|v| v & !(alignment - 1))
}
fn align_down(value: usize, alignment: usize) -> usize {
    value & !(alignment - 1)
}

#[derive(Debug)]
enum ArenaStorage {
    Owned(AlignedStorage),
    OsArena(OsArenaMemory),
}

impl ArenaStorage {
    fn capacity(&self) -> usize {
        match self {
            Self::Owned(storage) => storage.capacity(),
            Self::OsArena(memory) => memory.size(),
        }
    }

    fn alignment(&self) -> usize {
        match self {
            Self::Owned(storage) => storage.alignment(),
            Self::OsArena(memory) => memory.alignment(),
        }
    }

    #[cfg(test)]
    fn address(&self) -> Option<usize> {
        match self {
            Self::Owned(storage) => Some(storage.address()),
            Self::OsArena(_) => None,
        }
    }
}

#[derive(Debug)]
struct Arena {
    storage: ArenaStorage,
    ranges: RangeAllocator,
}

impl Arena {
    fn new(capacity: usize, alignment: usize) -> Result<Self, MemoryError> {
        if capacity == 0 {
            return Err(MemoryError::ZeroCapacity);
        }
        if !alignment.is_power_of_two() {
            return Err(MemoryError::InvalidAlignment(alignment));
        }
        let storage = AlignedStorage::try_new(capacity, alignment)
            .ok_or(MemoryError::ArenaAllocationFailed { size: capacity })?;
        Ok(Self {
            storage: ArenaStorage::Owned(storage),
            ranges: RangeAllocator::new(capacity),
        })
    }

    fn from_os_memory(memory: OsArenaMemory) -> Result<Self, MemoryError> {
        let capacity = memory.size();
        if capacity == 0 {
            return Err(MemoryError::ZeroCapacity);
        }
        let alignment = memory.alignment();
        if !alignment.is_power_of_two() {
            return Err(MemoryError::InvalidAlignment(alignment));
        }
        Ok(Self {
            storage: ArenaStorage::OsArena(memory),
            ranges: RangeAllocator::new(capacity),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HeapParent {
    Arena {
        arena: ArenaId,
        reservation: RangeToken,
    },
    Heap {
        heap: HeapId,
        reservation: RangeToken,
    },
}

#[derive(Debug)]
struct Heap {
    arena: ArenaId,
    base_offset: usize,
    ranges: RangeAllocator,
    parent: HeapParent,
}
impl Heap {
    fn new(arena: ArenaId, base_offset: usize, capacity: usize, parent: HeapParent) -> Self {
        Self {
            arena,
            base_offset,
            ranges: RangeAllocator::new(capacity),
            parent,
        }
    }
}

/// Single-owner manager for arenas, nested heaps, and byte allocations.
///
/// All mutations require exclusive access through `&mut self`. Thread and
/// interrupt synchronization belongs to the future scheduler/FFI integration.
#[derive(Debug)]
pub struct MemoryManager {
    arenas: BTreeMap<ArenaId, Arena>,
    heaps: BTreeMap<HeapId, Heap>,
    maximum_heaps: usize,
    next_allocation_id: u64,
}

impl MemoryManager {
    /// Creates a manager with an explicit maximum number of simultaneous heaps.
    pub fn new(maximum_heaps: usize) -> Result<Self, MemoryError> {
        if maximum_heaps == 0 {
            return Err(MemoryError::ZeroCapacity);
        }
        Ok(Self {
            arenas: BTreeMap::new(),
            heaps: BTreeMap::new(),
            maximum_heaps,
            next_allocation_id: 1,
        })
    }

    /// Adds a private fixed-capacity arena with the default physical alignment.
    pub fn add_arena(&mut self, id: ArenaId, capacity: usize) -> Result<(), MemoryError> {
        self.add_arena_with_alignment(id, capacity, DEFAULT_ARENA_ALIGNMENT)
    }

    /// Adds a private fixed-capacity arena with an explicit physical base alignment.
    ///
    /// Allocation offsets are aligned relative to this base. Requests that need
    /// a stricter alignment than this guarantee are rejected instead of relying
    /// on incidental allocator alignment.
    pub fn add_arena_with_alignment(
        &mut self,
        id: ArenaId,
        capacity: usize,
        alignment: usize,
    ) -> Result<(), MemoryError> {
        if self.arenas.contains_key(&id) {
            return Err(MemoryError::ArenaAlreadyExists(id));
        }
        if !alignment.is_power_of_two() {
            return Err(MemoryError::InvalidAlignment(alignment));
        }
        self.arenas.insert(id, Arena::new(capacity, alignment)?);
        Ok(())
    }

    /// Registers a live OS arena reservation as the backing store for a root-heap arena.
    ///
    /// The manager takes ownership of the reservation memory view. Remove this
    /// arena from the manager before releasing the original OS reservation.
    pub(crate) fn add_arena_from_os_memory(
        &mut self,
        id: ArenaId,
        memory: OsArenaMemory,
    ) -> Result<(), MemoryError> {
        if self.arenas.contains_key(&id) {
            return Err(MemoryError::ArenaAlreadyExists(id));
        }
        self.arenas.insert(id, Arena::from_os_memory(memory)?);
        Ok(())
    }

    /// Removes an arena only after all heaps carved from it have been destroyed.
    pub fn remove_arena(&mut self, id: ArenaId) -> Result<(), MemoryError> {
        if !self.arenas.contains_key(&id) {
            return Err(MemoryError::UnknownArena(id));
        }
        if self.heaps.values().any(|heap| heap.arena == id) {
            return Err(MemoryError::ArenaInUse(id));
        }
        self.arenas.remove(&id);
        Ok(())
    }

    /// Creates a root heap by reserving a region directly from an arena.
    pub fn create_root_heap(
        &mut self,
        heap_id: HeapId,
        arena_id: ArenaId,
        size: usize,
        alignment: usize,
        direction: AllocationDirection,
    ) -> Result<(), MemoryError> {
        self.validate_new_heap(heap_id)?;
        validate_size_alignment(size, alignment)?;
        self.validate_arena_alignment(arena_id, alignment)?;
        let id = self.next_id()?;
        let arena = self
            .arenas
            .get_mut(&arena_id)
            .ok_or(MemoryError::UnknownArena(arena_id))?;
        let reservation = arena
            .ranges
            .allocate(id, size, alignment, direction)
            .ok_or(MemoryError::OutOfMemory {
                heap: None,
                arena: arena_id,
                requested: size,
                largest_free_block: arena.ranges.largest_free(),
            })?;
        self.heaps.insert(
            heap_id,
            Heap::new(
                arena_id,
                reservation.offset,
                size,
                HeapParent::Arena {
                    arena: arena_id,
                    reservation,
                },
            ),
        );
        Ok(())
    }

    /// Creates a child heap by reserving a region from its parent heap.
    pub fn create_subheap(
        &mut self,
        parent_id: HeapId,
        child_id: HeapId,
        size: usize,
        alignment: usize,
        direction: AllocationDirection,
    ) -> Result<(), MemoryError> {
        self.validate_new_heap(child_id)?;
        validate_size_alignment(size, alignment)?;
        let arena_id = self
            .heaps
            .get(&parent_id)
            .map(|parent| parent.arena)
            .ok_or(MemoryError::UnknownHeap(parent_id))?;
        self.validate_arena_alignment(arena_id, alignment)?;
        let id = self.next_id()?;
        let (arena_id, base_offset, reservation) = {
            let parent = self
                .heaps
                .get_mut(&parent_id)
                .ok_or(MemoryError::UnknownHeap(parent_id))?;
            let reservation = parent
                .ranges
                .allocate(id, size, alignment, direction)
                .ok_or(MemoryError::OutOfMemory {
                    heap: Some(parent_id),
                    arena: parent.arena,
                    requested: size,
                    largest_free_block: parent.ranges.largest_free(),
                })?;
            (
                parent.arena,
                parent.base_offset + reservation.offset,
                reservation,
            )
        };
        self.heaps.insert(
            child_id,
            Heap::new(
                arena_id,
                base_offset,
                size,
                HeapParent::Heap {
                    heap: parent_id,
                    reservation,
                },
            ),
        );
        Ok(())
    }

    /// Destroys an empty heap and returns its region to its parent.
    pub fn destroy_heap(&mut self, heap_id: HeapId) -> Result<(), MemoryError> {
        let heap = self
            .heaps
            .get(&heap_id)
            .ok_or(MemoryError::UnknownHeap(heap_id))?;
        if self.heaps.values().any(|candidate| matches!(candidate.parent, HeapParent::Heap { heap, .. } if heap == heap_id)) {
            return Err(MemoryError::HeapHasChildren(heap_id));
        }
        let active = heap.ranges.active_count();
        if active != 0 {
            return Err(MemoryError::HeapHasAllocations {
                heap: heap_id,
                allocations: active,
            });
        }
        let removed = self
            .heaps
            .remove(&heap_id)
            .expect("heap validated before removal");
        match removed.parent {
            HeapParent::Arena { arena, reservation } => {
                let owner = self
                    .arenas
                    .get_mut(&arena)
                    .ok_or(MemoryError::UnknownArena(arena))?;
                if !owner.ranges.release(reservation) {
                    return Err(MemoryError::InvalidAllocationHandle);
                }
            }
            HeapParent::Heap { heap, reservation } => {
                let owner = self
                    .heaps
                    .get_mut(&heap)
                    .ok_or(MemoryError::UnknownHeap(heap))?;
                if !owner.ranges.release(reservation) {
                    return Err(MemoryError::InvalidAllocationHandle);
                }
            }
        }
        Ok(())
    }

    /// Allocates bytes from a heap with explicit alignment and direction.
    pub fn allocate(
        &mut self,
        heap_id: HeapId,
        size: usize,
        alignment: usize,
        direction: AllocationDirection,
    ) -> Result<HeapAllocation, MemoryError> {
        validate_size_alignment(size, alignment)?;
        let arena_id = self
            .heaps
            .get(&heap_id)
            .map(|heap| heap.arena)
            .ok_or(MemoryError::UnknownHeap(heap_id))?;
        self.validate_arena_alignment(arena_id, alignment)?;
        let id = self.next_id()?;
        let heap = self
            .heaps
            .get_mut(&heap_id)
            .ok_or(MemoryError::UnknownHeap(heap_id))?;
        let token = heap.ranges.allocate(id, size, alignment, direction).ok_or(
            MemoryError::OutOfMemory {
                heap: Some(heap_id),
                arena: heap.arena,
                requested: size,
                largest_free_block: heap.ranges.largest_free(),
            },
        )?;
        Ok(HeapAllocation {
            id: token.id,
            heap: heap_id,
            arena: heap.arena,
            local_offset: token.offset,
            arena_offset: heap.base_offset + token.offset,
            size,
        })
    }

    /// Frees an allocation only through its original owning heap and live handle.
    pub fn free(&mut self, allocation: HeapAllocation) -> Result<(), MemoryError> {
        let heap = self
            .heaps
            .get_mut(&allocation.heap)
            .ok_or(MemoryError::InvalidAllocationHandle)?;
        let token = RangeToken {
            id: allocation.id,
            offset: allocation.local_offset,
            size: allocation.size,
        };
        if heap.arena != allocation.arena
            || heap.base_offset + token.offset != allocation.arena_offset
            || !heap.ranges.release(token)
        {
            return Err(MemoryError::InvalidAllocationHandle);
        }
        Ok(())
    }

    /// Borrows the payload bytes of a live allocation in an internally owned arena.
    ///
    /// Shared OS arena backings must be accessed with the scoped closure methods below.
    pub fn allocation_bytes(&self, allocation: HeapAllocation) -> Result<&[u8], MemoryError> {
        let (arena_id, start, end) = self.validate_allocation(allocation)?;
        let arena = self
            .arenas
            .get(&arena_id)
            .ok_or(MemoryError::UnknownArena(arena_id))?;
        match &arena.storage {
            ArenaStorage::Owned(storage) => Ok(&storage.as_slice()[start..end]),
            ArenaStorage::OsArena(_) => Err(MemoryError::ExternalBackingRequiresScopedAccess),
        }
    }

    /// Mutably borrows bytes in an internally owned arena.
    pub fn allocation_bytes_mut(
        &mut self,
        allocation: HeapAllocation,
    ) -> Result<&mut [u8], MemoryError> {
        let (arena_id, start, end) = self.validate_allocation(allocation)?;
        let arena = self
            .arenas
            .get_mut(&arena_id)
            .ok_or(MemoryError::UnknownArena(arena_id))?;
        match &mut arena.storage {
            ArenaStorage::Owned(storage) => Ok(&mut storage.as_mut_slice()[start..end]),
            ArenaStorage::OsArena(_) => Err(MemoryError::ExternalBackingRequiresScopedAccess),
        }
    }

    /// Runs a read-only operation over an allocation in owned or OS-backed memory.
    pub fn with_allocation_bytes<R>(
        &self,
        allocation: HeapAllocation,
        operation: impl FnOnce(&[u8]) -> R,
    ) -> Result<R, MemoryError> {
        let (arena_id, start, end) = self.validate_allocation(allocation)?;
        let arena = self
            .arenas
            .get(&arena_id)
            .ok_or(MemoryError::UnknownArena(arena_id))?;
        match &arena.storage {
            ArenaStorage::Owned(storage) => Ok(operation(&storage.as_slice()[start..end])),
            ArenaStorage::OsArena(memory) => {
                Ok(memory.with_range_bytes(start, end - start, operation)?)
            }
        }
    }

    /// Runs an exclusive operation over an allocation in owned or OS-backed memory.
    pub fn with_allocation_bytes_mut<R>(
        &mut self,
        allocation: HeapAllocation,
        operation: impl FnOnce(&mut [u8]) -> R,
    ) -> Result<R, MemoryError> {
        let (arena_id, start, end) = self.validate_allocation(allocation)?;
        let arena = self
            .arenas
            .get_mut(&arena_id)
            .ok_or(MemoryError::UnknownArena(arena_id))?;
        match &mut arena.storage {
            ArenaStorage::Owned(storage) => Ok(operation(&mut storage.as_mut_slice()[start..end])),
            ArenaStorage::OsArena(memory) => {
                Ok(memory.with_range_bytes_mut(start, end - start, operation)?)
            }
        }
    }

    /// Clears all payload bytes of a live allocation.
    pub fn clear(&mut self, allocation: HeapAllocation) -> Result<(), MemoryError> {
        self.with_allocation_bytes_mut(allocation, |bytes| bytes.fill(0))?;
        Ok(())
    }

    /// Returns the total free bytes inside a heap.
    pub fn heap_free_bytes(&self, id: HeapId) -> Result<usize, MemoryError> {
        self.heaps
            .get(&id)
            .map(|heap| heap.ranges.total_free())
            .ok_or(MemoryError::UnknownHeap(id))
    }

    /// Returns the largest contiguous free block inside a heap.
    pub fn heap_largest_free_block(&self, id: HeapId) -> Result<usize, MemoryError> {
        self.heaps
            .get(&id)
            .map(|heap| heap.ranges.largest_free())
            .ok_or(MemoryError::UnknownHeap(id))
    }

    /// Returns the total capacity of a heap.
    pub fn heap_capacity(&self, id: HeapId) -> Result<usize, MemoryError> {
        self.heaps
            .get(&id)
            .map(|heap| heap.ranges.capacity())
            .ok_or(MemoryError::UnknownHeap(id))
    }

    /// Returns the number of live user allocations in a heap.
    pub fn heap_allocation_count(&self, id: HeapId) -> Result<usize, MemoryError> {
        self.heaps
            .get(&id)
            .map(|heap| heap.ranges.active_count())
            .ok_or(MemoryError::UnknownHeap(id))
    }

    /// Returns the total capacity of an arena.
    pub fn arena_capacity(&self, id: ArenaId) -> Result<usize, MemoryError> {
        self.arenas
            .get(&id)
            .map(|arena| arena.storage.capacity())
            .ok_or(MemoryError::UnknownArena(id))
    }

    /// Returns the physical base alignment guaranteed by an arena.
    pub fn arena_alignment(&self, id: ArenaId) -> Result<usize, MemoryError> {
        self.arenas
            .get(&id)
            .map(|arena| arena.storage.alignment())
            .ok_or(MemoryError::UnknownArena(id))
    }

    /// Returns the bytes not currently reserved by root heaps.
    pub fn arena_free_bytes(&self, id: ArenaId) -> Result<usize, MemoryError> {
        self.arenas
            .get(&id)
            .map(|arena| arena.ranges.total_free())
            .ok_or(MemoryError::UnknownArena(id))
    }

    fn validate_arena_alignment(
        &self,
        arena_id: ArenaId,
        requested: usize,
    ) -> Result<(), MemoryError> {
        let arena = self
            .arenas
            .get(&arena_id)
            .ok_or(MemoryError::UnknownArena(arena_id))?;
        let guaranteed = arena.storage.alignment();
        if requested > guaranteed {
            return Err(MemoryError::ArenaAlignmentTooSmall {
                arena: arena_id,
                requested,
                guaranteed,
            });
        }
        Ok(())
    }

    fn validate_new_heap(&self, id: HeapId) -> Result<(), MemoryError> {
        if self.heaps.contains_key(&id) {
            return Err(MemoryError::HeapAlreadyExists(id));
        }
        if self.heaps.len() >= self.maximum_heaps {
            return Err(MemoryError::HeapTableFull {
                maximum: self.maximum_heaps,
            });
        }
        Ok(())
    }

    fn next_id(&mut self) -> Result<u64, MemoryError> {
        let id = self.next_allocation_id;
        self.next_allocation_id = id
            .checked_add(1)
            .ok_or(MemoryError::AllocationIdExhausted)?;
        Ok(id)
    }

    fn validate_allocation(
        &self,
        allocation: HeapAllocation,
    ) -> Result<(ArenaId, usize, usize), MemoryError> {
        let heap = self
            .heaps
            .get(&allocation.heap)
            .ok_or(MemoryError::InvalidAllocationHandle)?;
        let token = heap
            .ranges
            .active_token(allocation.id)
            .ok_or(MemoryError::InvalidAllocationHandle)?;
        if heap.arena != allocation.arena
            || token.offset != allocation.local_offset
            || token.size != allocation.size
            || heap.base_offset + token.offset != allocation.arena_offset
        {
            return Err(MemoryError::InvalidAllocationHandle);
        }
        let start = allocation.arena_offset;
        let end = start
            .checked_add(allocation.size)
            .ok_or(MemoryError::InvalidAllocationHandle)?;
        Ok((allocation.arena, start, end))
    }
}

fn validate_size_alignment(size: usize, alignment: usize) -> Result<(), MemoryError> {
    if size == 0 {
        return Err(MemoryError::ZeroSize);
    }
    if !alignment.is_power_of_two() {
        return Err(MemoryError::InvalidAlignment(alignment));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        AllocationDirection, ArenaId, DEFAULT_ARENA_ALIGNMENT, HeapId, MemoryError, MemoryManager,
    };

    fn manager_with_root_heap(capacity: usize) -> MemoryManager {
        let mut manager = MemoryManager::new(16).expect("valid heap limit");
        manager
            .add_arena(ArenaId::new(0), capacity)
            .expect("arena created");
        manager
            .create_root_heap(
                HeapId::new(1),
                ArenaId::new(0),
                capacity,
                4,
                AllocationDirection::Low,
            )
            .expect("root heap created");
        manager
    }

    #[test]
    fn arena_backing_has_the_requested_physical_alignment() {
        let mut manager = MemoryManager::new(16).expect("valid heap limit");
        manager
            .add_arena_with_alignment(ArenaId::new(4), 4096, 256)
            .expect("aligned arena");

        let arena = manager.arenas.get(&ArenaId::new(4)).expect("arena");
        assert_eq!(arena.storage.address().unwrap() % 256, 0);
        assert_eq!(manager.arena_alignment(ArenaId::new(4)).unwrap(), 256);

        manager
            .add_arena(ArenaId::new(5), 512)
            .expect("second arena");
        let arena = manager.arenas.get(&ArenaId::new(4)).expect("stable arena");
        assert_eq!(arena.storage.address().unwrap() % 256, 0);
    }

    #[test]
    fn rejects_alignment_that_exceeds_the_arena_guarantee() {
        let mut manager = manager_with_root_heap(1024);

        assert_eq!(
            manager.allocate(HeapId::new(1), 8, 128, AllocationDirection::Low),
            Err(MemoryError::ArenaAlignmentTooSmall {
                arena: ArenaId::new(0),
                requested: 128,
                guaranteed: DEFAULT_ARENA_ALIGNMENT,
            })
        );
    }

    #[test]
    fn allocation_address_obeys_the_physical_alignment_contract() {
        let mut manager = MemoryManager::new(16).expect("valid heap limit");
        manager
            .add_arena_with_alignment(ArenaId::new(0), 4096, 256)
            .expect("aligned arena");
        manager
            .create_root_heap(
                HeapId::new(1),
                ArenaId::new(0),
                4096,
                256,
                AllocationDirection::Low,
            )
            .expect("root heap");
        let allocation = manager
            .allocate(HeapId::new(1), 73, 256, AllocationDirection::High)
            .expect("256-byte aligned allocation");
        let base = manager
            .arenas
            .get(&ArenaId::new(0))
            .unwrap()
            .storage
            .address()
            .unwrap();
        assert_eq!((base + allocation.offset_in_arena()) % 256, 0);
    }

    #[test]
    fn allocates_aligned_bytes_and_round_trips_contents() {
        let mut manager = manager_with_root_heap(4096);
        let allocation = manager
            .allocate(HeapId::new(1), 37, 32, AllocationDirection::Low)
            .expect("aligned allocation");
        assert_eq!(allocation.offset_in_arena() % 32, 0);
        assert_eq!(allocation.size(), 37);
        let payload = b"Arkeon host heap contract test bytes!";
        assert_eq!(payload.len(), 37);
        manager
            .allocation_bytes_mut(allocation)
            .expect("live handle")
            .copy_from_slice(payload);
        assert_eq!(
            manager.allocation_bytes(allocation).expect("live payload"),
            payload
        );
    }

    #[test]
    fn allocates_from_both_ends_without_overlap() {
        let mut manager = manager_with_root_heap(1024);
        let low = manager
            .allocate(HeapId::new(1), 128, 16, AllocationDirection::Low)
            .expect("low allocation");
        let high = manager
            .allocate(HeapId::new(1), 128, 16, AllocationDirection::High)
            .expect("high allocation");
        assert!(low.offset_in_arena() + low.size() <= high.offset_in_arena());
        assert_eq!(high.offset_in_arena() + high.size(), 1024);
    }

    #[test]
    fn coalesces_adjacent_free_ranges() {
        let mut manager = manager_with_root_heap(1024);
        let first = manager
            .allocate(HeapId::new(1), 128, 4, AllocationDirection::Low)
            .unwrap();
        let second = manager
            .allocate(HeapId::new(1), 256, 4, AllocationDirection::Low)
            .unwrap();
        let third = manager
            .allocate(HeapId::new(1), 128, 4, AllocationDirection::Low)
            .unwrap();
        manager.free(second).unwrap();
        assert_eq!(
            manager.heap_largest_free_block(HeapId::new(1)).unwrap(),
            512
        );
        manager.free(first).unwrap();
        manager.free(third).unwrap();
        assert_eq!(manager.heap_free_bytes(HeapId::new(1)).unwrap(), 1024);
        assert_eq!(
            manager.heap_largest_free_block(HeapId::new(1)).unwrap(),
            1024
        );
    }

    #[test]
    fn creates_and_destroys_nested_heaps() {
        let mut manager = manager_with_root_heap(4096);
        manager
            .create_subheap(
                HeapId::new(1),
                HeapId::new(2),
                1024,
                32,
                AllocationDirection::High,
            )
            .unwrap();
        assert_eq!(manager.heap_free_bytes(HeapId::new(1)).unwrap(), 3072);
        let allocation = manager
            .allocate(HeapId::new(2), 256, 16, AllocationDirection::Low)
            .unwrap();
        assert_eq!(allocation.offset_in_arena() % 16, 0);
        manager.free(allocation).unwrap();
        manager.destroy_heap(HeapId::new(2)).unwrap();
        assert_eq!(manager.heap_free_bytes(HeapId::new(1)).unwrap(), 4096);
    }

    #[test]
    fn refuses_to_destroy_a_heap_with_allocations_or_children() {
        let mut manager = manager_with_root_heap(2048);
        manager
            .create_subheap(
                HeapId::new(1),
                HeapId::new(2),
                512,
                4,
                AllocationDirection::Low,
            )
            .unwrap();
        assert_eq!(
            manager.destroy_heap(HeapId::new(1)),
            Err(MemoryError::HeapHasChildren(HeapId::new(1)))
        );
        let allocation = manager
            .allocate(HeapId::new(2), 64, 4, AllocationDirection::Low)
            .unwrap();
        assert_eq!(
            manager.destroy_heap(HeapId::new(2)),
            Err(MemoryError::HeapHasAllocations {
                heap: HeapId::new(2),
                allocations: 1
            })
        );
        manager.free(allocation).unwrap();
        manager.destroy_heap(HeapId::new(2)).unwrap();
        manager.destroy_heap(HeapId::new(1)).unwrap();
    }

    #[test]
    fn rejects_double_free_and_access_after_free() {
        let mut manager = manager_with_root_heap(512);
        let allocation = manager
            .allocate(HeapId::new(1), 64, 4, AllocationDirection::Low)
            .unwrap();
        manager.free(allocation).unwrap();
        assert_eq!(
            manager.free(allocation),
            Err(MemoryError::InvalidAllocationHandle)
        );
        assert_eq!(
            manager.allocation_bytes(allocation),
            Err(MemoryError::InvalidAllocationHandle)
        );
    }

    #[test]
    fn rejects_handles_from_another_heap() {
        let mut manager = manager_with_root_heap(2048);
        manager
            .create_subheap(
                HeapId::new(1),
                HeapId::new(2),
                512,
                4,
                AllocationDirection::Low,
            )
            .unwrap();
        let allocation = manager
            .allocate(HeapId::new(2), 64, 4, AllocationDirection::Low)
            .unwrap();
        let forged = super::HeapAllocation {
            heap: HeapId::new(1),
            ..allocation
        };
        assert_eq!(
            manager.free(forged),
            Err(MemoryError::InvalidAllocationHandle)
        );
        assert_eq!(manager.heap_allocation_count(HeapId::new(2)).unwrap(), 1);
    }

    #[test]
    fn rejects_invalid_sizes_alignments_and_duplicate_ids() {
        let mut manager = manager_with_root_heap(1024);
        assert_eq!(
            manager.allocate(HeapId::new(1), 0, 4, AllocationDirection::Low),
            Err(MemoryError::ZeroSize)
        );
        assert_eq!(
            manager.allocate(HeapId::new(1), 16, 3, AllocationDirection::Low),
            Err(MemoryError::InvalidAlignment(3))
        );
        assert_eq!(
            manager.create_root_heap(
                HeapId::new(1),
                ArenaId::new(0),
                128,
                4,
                AllocationDirection::Low
            ),
            Err(MemoryError::HeapAlreadyExists(HeapId::new(1)))
        );
    }

    #[test]
    fn reports_out_of_memory_without_corrupting_free_ranges() {
        let mut manager = manager_with_root_heap(256);
        assert_eq!(
            manager.allocate(HeapId::new(1), 512, 4, AllocationDirection::Low),
            Err(MemoryError::OutOfMemory {
                heap: Some(HeapId::new(1)),
                arena: ArenaId::new(0),
                requested: 512,
                largest_free_block: 256
            })
        );
        assert_eq!(manager.heap_free_bytes(HeapId::new(1)).unwrap(), 256);
    }

    #[test]
    fn arena_cannot_be_removed_while_a_root_heap_exists() {
        let mut manager = manager_with_root_heap(512);
        assert_eq!(
            manager.remove_arena(ArenaId::new(0)),
            Err(MemoryError::ArenaInUse(ArenaId::new(0)))
        );
        manager.destroy_heap(HeapId::new(1)).unwrap();
        manager.remove_arena(ArenaId::new(0)).unwrap();
    }

    #[test]
    fn memory_manager_can_build_root_heaps_over_an_os_arena_reservation() {
        use crate::os_arena::{OsArenaError, OsArenaId, OsArenaManager};

        let mut os_arenas = OsArenaManager::new();
        os_arenas
            .add_arena(OsArenaId::Main, 4096, 256)
            .expect("Main arena");
        let reservation = os_arenas
            .allocate_low(OsArenaId::Main, 1024, 64)
            .expect("shared root-heap backing");
        let observer = os_arenas
            .memory_view(reservation)
            .expect("independent observation view");
        let root_view = os_arenas
            .memory_view(reservation)
            .expect("memory manager view");

        let mut manager = MemoryManager::new(8).expect("heap manager");
        manager
            .add_arena_from_os_memory(ArenaId::new(9), root_view)
            .expect("register shared root arena");
        manager
            .create_root_heap(
                HeapId::new(9),
                ArenaId::new(9),
                1024,
                4,
                AllocationDirection::Low,
            )
            .expect("create root heap on OS bytes");
        let allocation = manager
            .allocate(HeapId::new(9), 26, 4, AllocationDirection::Low)
            .expect("allocate from shared root heap");

        manager
            .with_allocation_bytes_mut(allocation, |bytes| {
                bytes.copy_from_slice(b"OS arena shared heap data!");
            })
            .expect("write shared bytes");
        let copied = observer
            .with_bytes(|bytes| {
                bytes
                    [allocation.offset_in_arena()..allocation.offset_in_arena() + allocation.size()]
                    .to_vec()
            })
            .expect("read the same physical region");
        assert_eq!(copied, b"OS arena shared heap data!");
        assert_eq!(
            manager.allocation_bytes(allocation),
            Err(MemoryError::ExternalBackingRequiresScopedAccess)
        );

        manager.free(allocation).unwrap();
        manager.destroy_heap(HeapId::new(9)).unwrap();
        manager.remove_arena(ArenaId::new(9)).unwrap();
        assert!(matches!(
            os_arenas.release(reservation),
            Err(OsArenaError::AllocationHasActiveViews { .. })
        ));
        drop(observer);
        os_arenas
            .release(reservation)
            .expect("OS reservation released after manager and observer drop");
    }

    #[test]
    fn clears_only_the_requested_allocation() {
        let mut manager = manager_with_root_heap(512);
        let allocation = manager
            .allocate(HeapId::new(1), 32, 4, AllocationDirection::Low)
            .unwrap();
        manager.allocation_bytes_mut(allocation).unwrap().fill(0xA5);
        manager.clear(allocation).unwrap();
        assert_eq!(manager.allocation_bytes(allocation).unwrap(), &[0; 32]);
    }
}
