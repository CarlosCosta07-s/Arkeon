//! Typed host-side materialization of Platinum's Heap_InitSystem tables.
//!
//! These are Rust-side logical arrays, not the contiguous C metadata block.
//! Child backing pointers are represented by opaque tokens, never native addresses.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::memory::HeapId;
use crate::platinum_heap_init::PlatinumHeapInitLayout;

/// Opaque host token corresponding to a dynamic child's parent reservation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumSubheapBacking {
    token_id: u64,
    parent_handle: HeapId,
    child_handle: HeapId,
    size: usize,
}

impl PlatinumSubheapBacking {
    /// Returns the unique opaque identity of this backing token.
    #[must_use]
    pub const fn token_id(self) -> u64 {
        self.token_id
    }
    /// Returns the parent heap handle that owns the backing reservation.
    #[must_use]
    pub const fn parent_handle(self) -> HeapId {
        self.parent_handle
    }
    /// Returns the child heap handle backed by this reservation.
    #[must_use]
    pub const fn child_handle(self) -> HeapId {
        self.child_handle
    }
    /// Returns the reserved backing size in bytes.
    #[must_use]
    pub const fn size(self) -> usize {
        self.size
    }
}

/// Errors returned by the typed heap-table state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatinumHeapTableError {
    /// Root handle count differs from the root-template count in the layout.
    RootHandleCountMismatch {
        /// Number of root handles required by the layout.
        expected: usize,
        /// Number of root handles supplied by the caller.
        actual: usize,
    },
    /// A backend heap handle cannot be represented by the 8-bit game heap-ID field.
    HeapHandleOutOfRange(HeapId),
    /// A backend heap handle is already installed in another slot.
    DuplicateHeapHandle(HeapId),
    /// A logical heap ID is outside the configured logical table.
    InvalidLogicalHeapId(u16),
    /// The logical heap ID is valid but currently maps to the unallocated sentinel.
    HeapNotAllocated(u16),
    /// The logical heap ID already resolves to an allocated slot.
    HeapAlreadyAllocated(u16),
    /// Every usable dynamic slot is occupied.
    DynamicHeapTableFull,
    /// A dynamic heap was registered with a zero-sized backing reservation.
    ZeroBackingSize,
    /// A logical heap ID was supplied as both child and parent.
    HeapCannotParentItself(u16),
    /// A removal request targets a root slot or the sentinel instead of a dynamic slot.
    NotDynamicHeap(u16),
    /// The handle supplied for a dynamic child differs from the recorded handle.
    HeapHandleMismatch {
        /// Handle stored in the slot.
        expected: HeapId,
        /// Handle supplied by the caller.
        actual: HeapId,
    },
    /// Another registered dynamic heap still names this heap as its parent.
    HeapHasChildren(HeapId),
    /// A dynamic heap still has outstanding tracked allocations.
    HeapHasAllocations {
        /// Logical heap ID being removed.
        heap_id: u16,
        /// Number of outstanding allocations tracked for the heap.
        allocations: u16,
    },
    /// Incrementing the allocation count would exceed u16.
    AllocationCountOverflow(u16),
    /// Decrementing an already-zero allocation count would underflow.
    AllocationCountUnderflow(u16),
    /// The monotonically increasing opaque backing-token identity space is exhausted.
    BackingTokenExhausted,
    /// Parallel table arrays no longer agree about a slot's contents.
    TableStateCorrupt,
}

impl Display for PlatinumHeapTableError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::RootHandleCountMismatch { expected, actual } => {
                write!(f, "expected {expected} root heap handles, got {actual}")
            }
            Self::HeapHandleOutOfRange(id) => write!(
                f,
                "heap handle {} exceeds Platinum's 8-bit heap-ID range",
                id.get()
            ),
            Self::DuplicateHeapHandle(id) => {
                write!(f, "heap handle {} is already registered", id.get())
            }
            Self::InvalidLogicalHeapId(id) => write!(f, "logical heap ID {id} is out of range"),
            Self::HeapNotAllocated(id) => write!(f, "logical heap ID {id} is unallocated"),
            Self::HeapAlreadyAllocated(id) => {
                write!(f, "logical heap ID {id} is already allocated")
            }
            Self::DynamicHeapTableFull => f.write_str("no dynamic heap slots remain"),
            Self::ZeroBackingSize => f.write_str("dynamic heap backing size must be non-zero"),
            Self::HeapCannotParentItself(id) => write!(f, "heap {id} cannot parent itself"),
            Self::NotDynamicHeap(id) => write!(f, "logical heap ID {id} is not a dynamic heap"),
            Self::HeapHandleMismatch { expected, actual } => write!(
                f,
                "expected child handle {}, got {}",
                expected.get(),
                actual.get()
            ),
            Self::HeapHasChildren(id) => write!(f, "heap handle {} still has children", id.get()),
            Self::HeapHasAllocations {
                heap_id,
                allocations,
            } => write!(
                f,
                "logical heap ID {heap_id} still has {allocations} allocations"
            ),
            Self::AllocationCountOverflow(id) => {
                write!(f, "allocation counter for heap {id} would overflow")
            }
            Self::AllocationCountUnderflow(id) => {
                write!(f, "allocation counter for heap {id} is already zero")
            }
            Self::BackingTokenExhausted => f.write_str("subheap backing token IDs exhausted"),
            Self::TableStateCorrupt => {
                f.write_str("heap table arrays violate their slot invariants")
            }
        }
    }
}
impl Error for PlatinumHeapTableError {}

/// Materialized logical state for the five arrays initialized by Platinum.
///
/// The handle array has one extra terminal sentinel slot. The parent and
/// backing arrays have only usable slots. Counters and indices use logical IDs.
#[derive(Debug)]
pub struct PlatinumHeapTableState {
    layout: PlatinumHeapInitLayout,
    heap_handles: Vec<Option<HeapId>>,
    parent_heap_handles: Vec<Option<HeapId>>,
    subheap_backings: Vec<Option<PlatinumSubheapBacking>>,
    allocation_counts: Vec<u16>,
    heap_indices: Vec<u8>,
    next_backing_token: u64,
}

impl PlatinumHeapTableState {
    /// Initializes tables from root heap handles already created by the backend.
    pub fn initialize(
        layout: PlatinumHeapInitLayout,
        root_handles: &[HeapId],
    ) -> Result<Self, PlatinumHeapTableError> {
        let expected = usize::from(layout.template_count());
        if root_handles.len() != expected {
            return Err(PlatinumHeapTableError::RootHandleCountMismatch {
                expected,
                actual: root_handles.len(),
            });
        }
        for (i, handle) in root_handles.iter().copied().enumerate() {
            validate_handle(handle)?;
            if root_handles[..i].contains(&handle) {
                return Err(PlatinumHeapTableError::DuplicateHeapHandle(handle));
            }
        }

        let usable = usize::from(layout.usable_heap_slots());
        let logical = usize::from(layout.logical_heap_count());
        let sentinel = layout.unallocated_heap_index();
        let mut heap_handles = vec![None; usable + 1];
        let mut heap_indices = vec![sentinel; logical];

        for (slot, handle) in root_handles.iter().copied().enumerate() {
            heap_handles[slot] = Some(handle);
            heap_indices[slot] =
                u8::try_from(slot).map_err(|_| PlatinumHeapTableError::TableStateCorrupt)?;
        }

        Ok(Self {
            layout,
            heap_handles,
            parent_heap_handles: vec![None; usable],
            subheap_backings: vec![None; usable],
            allocation_counts: vec![0; logical],
            heap_indices,
            next_backing_token: 1,
        })
    }

    /// Returns the checked layout used to initialize this table state.
    #[must_use]
    pub const fn layout(&self) -> PlatinumHeapInitLayout {
        self.layout
    }
    /// Returns slot handles, including the extra terminal sentinel slot.
    #[must_use]
    pub fn heap_handles(&self) -> &[Option<HeapId>] {
        &self.heap_handles
    }
    /// Returns the parent-handle entry for each usable slot.
    #[must_use]
    pub fn parent_heap_handles(&self) -> &[Option<HeapId>] {
        &self.parent_heap_handles
    }
    /// Returns opaque child-backing tokens for each usable slot.
    #[must_use]
    pub fn subheap_backings(&self) -> &[Option<PlatinumSubheapBacking>] {
        &self.subheap_backings
    }
    /// Returns outstanding-allocation counters indexed by logical heap ID.
    #[must_use]
    pub fn allocation_counts(&self) -> &[u16] {
        &self.allocation_counts
    }
    /// Returns logical-ID to slot indices, including unallocated sentinels.
    #[must_use]
    pub fn heap_indices(&self) -> &[u8] {
        &self.heap_indices
    }

    /// Resolves a logical game heap ID to its registered backend handle.
    pub fn resolve(&self, logical_id: u16) -> Result<HeapId, PlatinumHeapTableError> {
        let index = self.logical_index(logical_id)?;
        let slot = self.heap_indices[index];
        if slot == self.layout.unallocated_heap_index() {
            return Err(PlatinumHeapTableError::HeapNotAllocated(logical_id));
        }
        self.heap_handles
            .get(usize::from(slot))
            .copied()
            .flatten()
            .ok_or(PlatinumHeapTableError::TableStateCorrupt)
    }

    /// Returns the tracked allocation count for an allocated logical heap.
    pub fn allocation_count(&self, logical_id: u16) -> Result<u16, PlatinumHeapTableError> {
        let index = self.logical_index(logical_id)?;
        self.resolve(logical_id)?;
        Ok(self.allocation_counts[index])
    }

    /// Increments the count used by Heap_Alloc and Heap_AllocAtEnd.
    pub fn record_allocation(&mut self, logical_id: u16) -> Result<u16, PlatinumHeapTableError> {
        let index = self.logical_index(logical_id)?;
        self.resolve(logical_id)?;
        let next = self.allocation_counts[index]
            .checked_add(1)
            .ok_or(PlatinumHeapTableError::AllocationCountOverflow(logical_id))?;
        self.allocation_counts[index] = next;
        Ok(next)
    }

    /// Decrements the count used by Heap_Free and Heap_FreeExplicit.
    pub fn record_free(&mut self, logical_id: u16) -> Result<u16, PlatinumHeapTableError> {
        let index = self.logical_index(logical_id)?;
        self.resolve(logical_id)?;
        let next = self.allocation_counts[index]
            .checked_sub(1)
            .ok_or(PlatinumHeapTableError::AllocationCountUnderflow(logical_id))?;
        self.allocation_counts[index] = next;
        Ok(next)
    }

    /// Registers an already-created child heap in the first free dynamic slot.
    ///
    /// The caller must create the backend reservation and child heap first.
    /// This method only materializes the corresponding logical table entries.
    pub fn register_dynamic_heap(
        &mut self,
        logical_child: u16,
        logical_parent: u16,
        child_handle: HeapId,
        backing_size: usize,
    ) -> Result<PlatinumSubheapBacking, PlatinumHeapTableError> {
        let child_index = self.logical_index(logical_child)?;
        if self.heap_indices[child_index] != self.layout.unallocated_heap_index() {
            return Err(PlatinumHeapTableError::HeapAlreadyAllocated(logical_child));
        }
        if logical_child == logical_parent {
            return Err(PlatinumHeapTableError::HeapCannotParentItself(
                logical_child,
            ));
        }
        let parent_handle = self.resolve(logical_parent)?;
        validate_handle(child_handle)?;
        if backing_size == 0 {
            return Err(PlatinumHeapTableError::ZeroBackingSize);
        }
        if self
            .heap_handles
            .iter()
            .flatten()
            .any(|id| *id == child_handle)
        {
            return Err(PlatinumHeapTableError::DuplicateHeapHandle(child_handle));
        }

        let first = usize::from(self.layout.template_count());
        let usable = usize::from(self.layout.usable_heap_slots());
        let slot = (first..usable)
            .find(|&candidate| self.heap_handles[candidate].is_none())
            .ok_or(PlatinumHeapTableError::DynamicHeapTableFull)?;
        if self.parent_heap_handles[slot].is_some() || self.subheap_backings[slot].is_some() {
            return Err(PlatinumHeapTableError::TableStateCorrupt);
        }

        let token_id = self.next_backing_token;
        let next_token = token_id
            .checked_add(1)
            .ok_or(PlatinumHeapTableError::BackingTokenExhausted)?;
        let backing = PlatinumSubheapBacking {
            token_id,
            parent_handle,
            child_handle,
            size: backing_size,
        };

        self.heap_handles[slot] = Some(child_handle);
        self.parent_heap_handles[slot] = Some(parent_handle);
        self.subheap_backings[slot] = Some(backing);
        self.heap_indices[child_index] =
            u8::try_from(slot).map_err(|_| PlatinumHeapTableError::TableStateCorrupt)?;
        self.next_backing_token = next_token;
        Ok(backing)
    }

    /// Validates that a dynamic heap can be destroyed without changing table state.
    ///
    /// Call this before destroying the backend heap. It checks the recorded handle,
    /// outstanding allocation count and dependent child heaps, returning the opaque
    /// backing token that will be removed after backend destruction succeeds.
    pub fn validate_dynamic_heap_destroy(
        &self,
        logical_id: u16,
        child_handle: HeapId,
    ) -> Result<PlatinumSubheapBacking, PlatinumHeapTableError> {
        let logical_index = self.logical_index(logical_id)?;
        let slot = usize::from(self.heap_indices[logical_index]);
        if slot == usize::from(self.layout.unallocated_heap_index()) {
            return Err(PlatinumHeapTableError::HeapNotAllocated(logical_id));
        }
        let first = usize::from(self.layout.template_count());
        let usable = usize::from(self.layout.usable_heap_slots());
        if slot < first || slot >= usable {
            return Err(PlatinumHeapTableError::NotDynamicHeap(logical_id));
        }

        let expected = self.heap_handles[slot]
            .ok_or(PlatinumHeapTableError::TableStateCorrupt)?;
        if expected != child_handle {
            return Err(PlatinumHeapTableError::HeapHandleMismatch {
                expected,
                actual: child_handle,
            });
        }
        let count = self.allocation_counts[logical_index];
        if count != 0 {
            return Err(PlatinumHeapTableError::HeapHasAllocations {
                heap_id: logical_id,
                allocations: count,
            });
        }
        if self
            .parent_heap_handles
            .iter()
            .flatten()
            .any(|parent| *parent == child_handle)
        {
            return Err(PlatinumHeapTableError::HeapHasChildren(child_handle));
        }

        let backing = self.subheap_backings[slot]
            .ok_or(PlatinumHeapTableError::TableStateCorrupt)?;
        if backing.child_handle != child_handle
            || self.parent_heap_handles[slot] != Some(backing.parent_handle)
        {
            return Err(PlatinumHeapTableError::TableStateCorrupt);
        }
        Ok(backing)
    }

    /// Clears a dynamic mapping after its backend heap was successfully destroyed.
    ///
    /// The backend must release the child reservation before this method runs.
    /// A heap with outstanding allocations or children cannot be unregistered.
    pub fn unregister_destroyed_dynamic_heap(
        &mut self,
        logical_id: u16,
        child_handle: HeapId,
    ) -> Result<PlatinumSubheapBacking, PlatinumHeapTableError> {
        let logical_index = self.logical_index(logical_id)?;
        let slot = usize::from(self.heap_indices[logical_index]);
        if slot == usize::from(self.layout.unallocated_heap_index()) {
            return Err(PlatinumHeapTableError::HeapNotAllocated(logical_id));
        }
        let first = usize::from(self.layout.template_count());
        let usable = usize::from(self.layout.usable_heap_slots());
        if slot < first || slot >= usable {
            return Err(PlatinumHeapTableError::NotDynamicHeap(logical_id));
        }

        let expected = self.heap_handles[slot].ok_or(PlatinumHeapTableError::TableStateCorrupt)?;
        if expected != child_handle {
            return Err(PlatinumHeapTableError::HeapHandleMismatch {
                expected,
                actual: child_handle,
            });
        }
        let count = self.allocation_counts[logical_index];
        if count != 0 {
            return Err(PlatinumHeapTableError::HeapHasAllocations {
                heap_id: logical_id,
                allocations: count,
            });
        }
        if self
            .parent_heap_handles
            .iter()
            .flatten()
            .any(|parent| *parent == child_handle)
        {
            return Err(PlatinumHeapTableError::HeapHasChildren(child_handle));
        }

        let backing =
            self.subheap_backings[slot].ok_or(PlatinumHeapTableError::TableStateCorrupt)?;
        if backing.child_handle != child_handle
            || self.parent_heap_handles[slot] != Some(backing.parent_handle)
        {
            return Err(PlatinumHeapTableError::TableStateCorrupt);
        }

        self.heap_handles[slot] = None;
        self.parent_heap_handles[slot] = None;
        self.subheap_backings[slot] = None;
        self.heap_indices[logical_index] = self.layout.unallocated_heap_index();
        Ok(backing)
    }

    fn logical_index(&self, logical_id: u16) -> Result<usize, PlatinumHeapTableError> {
        let index = usize::from(logical_id);
        if index >= self.heap_indices.len() {
            return Err(PlatinumHeapTableError::InvalidLogicalHeapId(logical_id));
        }
        Ok(index)
    }
}

fn validate_handle(handle: HeapId) -> Result<(), PlatinumHeapTableError> {
    if handle.get() > u16::from(u8::MAX) {
        return Err(PlatinumHeapTableError::HeapHandleOutOfRange(handle));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{PlatinumHeapTableError, PlatinumHeapTableState};
    use crate::memory::HeapId;
    use crate::platinum_heap_init::PlatinumHeapInitLayout;

    fn layout() -> PlatinumHeapInitLayout {
        PlatinumHeapInitLayout::calculate_for_pointer_size(2, 30, 0, 4).expect("valid layout")
    }

    fn table() -> PlatinumHeapTableState {
        PlatinumHeapTableState::initialize(layout(), &[HeapId::new(10), HeapId::new(11)])
            .expect("root table")
    }

    #[test]
    fn materializes_all_five_arrays_and_terminal_handle_sentinel() {
        let state = table();
        let usable = usize::from(state.layout().usable_heap_slots());
        let logical = usize::from(state.layout().logical_heap_count());
        assert_eq!(state.heap_handles().len(), usable + 1);
        assert_eq!(state.parent_heap_handles().len(), usable);
        assert_eq!(state.subheap_backings().len(), usable);
        assert_eq!(state.allocation_counts().len(), logical);
        assert_eq!(state.heap_indices().len(), logical);
        assert_eq!(state.heap_handles()[0], Some(HeapId::new(10)));
        assert_eq!(state.heap_handles()[1], Some(HeapId::new(11)));
        assert_eq!(state.heap_handles()[usable], None);
        assert_eq!(state.heap_indices()[0], 0);
        assert_eq!(state.heap_indices()[1], 1);
        assert!(
            state.heap_indices()[2..]
                .iter()
                .all(|slot| *slot == state.layout().unallocated_heap_index())
        );
        assert!(state.allocation_counts().iter().all(|count| *count == 0));
    }

    #[test]
    fn validates_root_handle_count_and_uniqueness() {
        assert_eq!(
            PlatinumHeapTableState::initialize(layout(), &[HeapId::new(1)]).unwrap_err(),
            PlatinumHeapTableError::RootHandleCountMismatch {
                expected: 2,
                actual: 1
            }
        );
        assert_eq!(
            PlatinumHeapTableState::initialize(layout(), &[HeapId::new(1), HeapId::new(1)])
                .unwrap_err(),
            PlatinumHeapTableError::DuplicateHeapHandle(HeapId::new(1))
        );
    }

    #[test]
    fn resolves_roots_and_rejects_unallocated_or_out_of_range_ids() {
        let state = table();
        assert_eq!(state.resolve(0), Ok(HeapId::new(10)));
        assert_eq!(state.resolve(1), Ok(HeapId::new(11)));
        assert_eq!(
            state.resolve(2),
            Err(PlatinumHeapTableError::HeapNotAllocated(2))
        );
        assert_eq!(
            state.resolve(30),
            Err(PlatinumHeapTableError::InvalidLogicalHeapId(30))
        );
    }

    #[test]
    fn registers_dynamic_children_in_first_available_slots() {
        let mut state = table();
        let first = state
            .register_dynamic_heap(7, 0, HeapId::new(20), 0x400)
            .unwrap();
        let second = state
            .register_dynamic_heap(8, 7, HeapId::new(21), 0x200)
            .unwrap();
        assert_eq!(state.heap_indices()[7], 2);
        assert_eq!(state.heap_indices()[8], 3);
        assert_eq!(state.heap_handles()[2], Some(HeapId::new(20)));
        assert_eq!(state.parent_heap_handles()[2], Some(HeapId::new(10)));
        assert_eq!(state.parent_heap_handles()[3], Some(HeapId::new(20)));
        assert_eq!(state.subheap_backings()[2], Some(first));
        assert_eq!(state.subheap_backings()[3], Some(second));
        assert_ne!(first.token_id(), second.token_id());
    }

    #[test]
    fn prevents_removal_until_dynamic_children_are_unregistered() {
        let mut state = table();
        let parent = state
            .register_dynamic_heap(7, 0, HeapId::new(20), 0x400)
            .unwrap();
        state
            .register_dynamic_heap(8, 7, HeapId::new(21), 0x200)
            .unwrap();
        assert_eq!(
            state.unregister_destroyed_dynamic_heap(7, HeapId::new(20)),
            Err(PlatinumHeapTableError::HeapHasChildren(HeapId::new(20)))
        );
        state
            .unregister_destroyed_dynamic_heap(8, HeapId::new(21))
            .unwrap();
        assert_eq!(
            state.unregister_destroyed_dynamic_heap(7, HeapId::new(20)),
            Ok(parent)
        );
        assert_eq!(
            state.resolve(7),
            Err(PlatinumHeapTableError::HeapNotAllocated(7))
        );
    }

    #[test]
    fn tracks_allocation_counts_per_logical_heap() {
        let mut state = table();
        assert_eq!(state.record_allocation(0), Ok(1));
        assert_eq!(state.record_allocation(0), Ok(2));
        assert_eq!(state.record_allocation(1), Ok(1));
        assert_eq!(state.record_free(0), Ok(1));
        assert_eq!(state.allocation_count(0), Ok(1));
        assert_eq!(state.record_free(1), Ok(0));
        assert_eq!(
            state.record_free(1),
            Err(PlatinumHeapTableError::AllocationCountUnderflow(1))
        );
    }

    #[test]
    fn refuses_to_unregister_a_heap_with_live_allocations() {
        let mut state = table();
        state
            .register_dynamic_heap(7, 0, HeapId::new(20), 64)
            .unwrap();
        state.record_allocation(7).unwrap();
        assert_eq!(
            state.unregister_destroyed_dynamic_heap(7, HeapId::new(20)),
            Err(PlatinumHeapTableError::HeapHasAllocations {
                heap_id: 7,
                allocations: 1
            })
        );
    }

    #[test]
    fn rejects_invalid_dynamic_inputs_and_root_removal() {
        let mut state = table();
        assert_eq!(
            state.unregister_destroyed_dynamic_heap(0, HeapId::new(10)),
            Err(PlatinumHeapTableError::NotDynamicHeap(0))
        );
        assert_eq!(
            state.register_dynamic_heap(7, 0, HeapId::new(20), 0),
            Err(PlatinumHeapTableError::ZeroBackingSize)
        );
        assert_eq!(
            state.register_dynamic_heap(7, 7, HeapId::new(20), 64),
            Err(PlatinumHeapTableError::HeapCannotParentItself(7))
        );
        assert_eq!(
            state.register_dynamic_heap(7, 99, HeapId::new(20), 64),
            Err(PlatinumHeapTableError::InvalidLogicalHeapId(99))
        );
    }

    #[test]
    fn enforces_eight_bit_handles_and_dynamic_slot_capacity() {
        let mut state = table();
        assert_eq!(
            state.register_dynamic_heap(7, 0, HeapId::new(256), 64),
            Err(PlatinumHeapTableError::HeapHandleOutOfRange(HeapId::new(
                256
            )))
        );

        for logical_id in 2..26_u16 {
            state
                .register_dynamic_heap(logical_id, 0, HeapId::new(logical_id + 30), 64)
                .unwrap();
        }
        assert_eq!(
            state.register_dynamic_heap(26, 0, HeapId::new(60), 64),
            Err(PlatinumHeapTableError::DynamicHeapTableFull)
        );
    }
}
