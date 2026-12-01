//! Safe host-side model of the game-specific Platinum heap wrapper.
//!
//! This module models the 16-byte ownership header and the normal/at-end
//! allocation entry points observed in Platinum's heap.c. It still uses opaque
//! Rust handles; it is not yet the C ABI or the NitroSystem ExpHeap allocator.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::memory::{
    AllocationDirection, ArenaId, HeapAllocation, HeapId, MemoryError, MemoryManager,
};
use crate::os_arena::{OsArenaAllocation, OsArenaManager};

/// Size of Platinum's private allocation header before each returned payload.
pub const PLATINUM_HEAP_BLOCK_HEADER_SIZE: usize = 16;
const HEAP_ID_HEADER_OFFSET: usize = 12;

/// Errors from the game-specific heap wrapper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatinumHeapError {
    /// The underlying arena/heap manager rejected the operation.
    Memory(#[doc = "Erro detalhado retornado pelo gerenciador genérico de memória."] MemoryError),
    /// The game stores heap identifiers in an 8-bit field in the block header.
    HeapIdOutOfRange {
        /// Heap identifier which cannot be stored in the header.
        heap_id: HeapId,
    },
    /// Payload size plus the private header overflowed usize.
    AllocationSizeOverflow,
    /// The heap id in the allocation header did not match its expected owner.
    InvalidAllocationHeader {
        /// Heap identifier expected by the allocation handle or caller.
        expected: HeapId,
        /// 8-bit heap identifier stored in the allocation header.
        stored: u8,
    },
    /// An explicit free attempted to use an identifier other than the handle owner.
    WrongHeap {
        /// Heap identifier stored in the allocation handle.
        owner: HeapId,
        /// Heap identifier passed to the explicit free operation.
        supplied: HeapId,
    },
}

impl Display for PlatinumHeapError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Memory(error) => Display::fmt(error, f),
            Self::HeapIdOutOfRange { heap_id } => {
                write!(
                    f,
                    "heap ID {} cannot be represented in Platinum's 8-bit block header",
                    heap_id.get()
                )
            }
            Self::AllocationSizeOverflow => {
                f.write_str("payload size plus heap header overflows usize")
            }
            Self::InvalidAllocationHeader { expected, stored } => {
                write!(
                    f,
                    "allocation header records heap {stored}, expected heap {}",
                    expected.get()
                )
            }
            Self::WrongHeap { owner, supplied } => {
                write!(
                    f,
                    "allocation belongs to heap {}, not heap {}",
                    owner.get(),
                    supplied.get()
                )
            }
        }
    }
}

impl Error for PlatinumHeapError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Memory(error) => Some(error),
            _ => None,
        }
    }
}

impl From<MemoryError> for PlatinumHeapError {
    fn from(value: MemoryError) -> Self {
        Self::Memory(value)
    }
}

/// Opaque game allocation whose exposed bytes begin after Platinum's header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumHeapAllocation {
    owner: HeapId,
    logical_heap_id: u8,
    backing: HeapAllocation,
    payload_size: usize,
}

impl PlatinumHeapAllocation {
    /// Returns the backend heap handle that owns the physical allocation.
    #[must_use]
    pub const fn heap_id(self) -> HeapId {
        self.owner
    }

    /// Returns the logical game heap ID stored in the 16-byte header.
    #[must_use]
    pub const fn logical_heap_id(self) -> u8 {
        self.logical_heap_id
    }

    /// Returns the usable payload length, excluding the 16-byte header.
    #[must_use]
    pub const fn size(self) -> usize {
        self.payload_size
    }

    /// Returns the payload's byte offset within its arena.
    #[must_use]
    pub const fn payload_offset_in_arena(self) -> usize {
        self.backing.offset_in_arena() + PLATINUM_HEAP_BLOCK_HEADER_SIZE
    }
}

/// Host-side implementation of the allocation conventions used by Platinum's heap.c.
///
/// Arena backing storage and heap regions are owned by an internal
/// MemoryManager. Public allocations expose only their payload, never the
/// private header or a native pointer.
#[derive(Debug)]
pub struct PlatinumHeapSystem {
    memory: MemoryManager,
}

impl PlatinumHeapSystem {
    /// Creates the heap service with a maximum number of active heaps.
    pub fn new(maximum_heaps: usize) -> Result<Self, PlatinumHeapError> {
        Ok(Self {
            memory: MemoryManager::new(maximum_heaps)?,
        })
    }

    /// Adds a fixed-capacity host arena.
    pub fn add_arena(&mut self, id: ArenaId, capacity: usize) -> Result<(), PlatinumHeapError> {
        self.memory.add_arena(id, capacity)?;
        Ok(())
    }

    /// Adds a root-heap arena that directly views an existing OS arena reservation.
    ///
    /// The MemoryManager takes a scoped lease on the exact reserved bytes. The OS
    /// reservation cannot be released until the root arena is removed from this system.
    pub fn add_arena_from_os_reservation(
        &mut self,
        id: ArenaId,
        os_arenas: &OsArenaManager,
        reservation: OsArenaAllocation,
    ) -> Result<(), PlatinumHeapError> {
        let memory = os_arenas
            .memory_view(reservation)
            .map_err(MemoryError::from)?;
        self.memory.add_arena_from_os_memory(id, memory)?;
        Ok(())
    }

    /// Removes an arena when all heaps carved from it have been destroyed.
    pub fn remove_arena(&mut self, id: ArenaId) -> Result<(), PlatinumHeapError> {
        self.memory.remove_arena(id)?;
        Ok(())
    }

    /// Creates a root heap from an arena, using a positive/low allocation direction.
    pub fn create_root_heap(
        &mut self,
        heap_id: HeapId,
        arena_id: ArenaId,
        size: usize,
    ) -> Result<(), PlatinumHeapError> {
        validate_heap_id(heap_id)?;
        self.memory
            .create_root_heap(heap_id, arena_id, size, 4, AllocationDirection::Low)?;
        Ok(())
    }

    /// Creates a child heap using the normal low-address placement.
    pub fn create_heap(
        &mut self,
        parent: HeapId,
        child: HeapId,
        size: usize,
    ) -> Result<(), PlatinumHeapError> {
        validate_heap_id(child)?;
        self.memory
            .create_subheap(parent, child, size, 4, AllocationDirection::Low)?;
        Ok(())
    }

    /// Creates a child heap using high-address placement.
    pub fn create_heap_at_end(
        &mut self,
        parent: HeapId,
        child: HeapId,
        size: usize,
    ) -> Result<(), PlatinumHeapError> {
        validate_heap_id(child)?;
        self.memory
            .create_subheap(parent, child, size, 4, AllocationDirection::High)?;
        Ok(())
    }

    /// Destroys an empty heap and returns its reserved region to its parent.
    pub fn destroy_heap(&mut self, heap_id: HeapId) -> Result<(), PlatinumHeapError> {
        self.memory.destroy_heap(heap_id)?;
        Ok(())
    }

    /// Allocates a payload with a 16-byte ownership header and 4-byte alignment.
    pub fn allocate(
        &mut self,
        heap_id: HeapId,
        payload_size: usize,
    ) -> Result<PlatinumHeapAllocation, PlatinumHeapError> {
        self.allocate_in_direction(heap_id, payload_size, AllocationDirection::Low)
    }

    /// Allocates a payload from the high end of the heap with 4-byte alignment.
    pub fn allocate_at_end(
        &mut self,
        heap_id: HeapId,
        payload_size: usize,
    ) -> Result<PlatinumHeapAllocation, PlatinumHeapError> {
        self.allocate_in_direction(heap_id, payload_size, AllocationDirection::High)
    }

    /// Allocates for a logical game heap ID using a separately resolved backend handle.
    ///
    /// The physical backend handle owns the memory region; the logical ID is
    /// the 8-bit game ID written into the allocation header.
    pub fn allocate_for_logical_heap(
        &mut self,
        backend_heap: HeapId,
        logical_heap_id: u8,
        payload_size: usize,
    ) -> Result<PlatinumHeapAllocation, PlatinumHeapError> {
        self.allocate_with_header(
            backend_heap,
            logical_heap_id,
            payload_size,
            AllocationDirection::Low,
        )
    }

    /// Allocates for a logical game heap ID from the high end.
    pub fn allocate_at_end_for_logical_heap(
        &mut self,
        backend_heap: HeapId,
        logical_heap_id: u8,
        payload_size: usize,
    ) -> Result<PlatinumHeapAllocation, PlatinumHeapError> {
        self.allocate_with_header(
            backend_heap,
            logical_heap_id,
            payload_size,
            AllocationDirection::High,
        )
    }

    /// Frees an allocation using its logical game ID and resolved backend handle.
    pub fn free_for_logical_heap(
        &mut self,
        logical_heap_id: u8,
        backend_heap: HeapId,
        allocation: PlatinumHeapAllocation,
    ) -> Result<(), PlatinumHeapError> {
        if logical_heap_id != allocation.logical_heap_id {
            return Err(PlatinumHeapError::InvalidAllocationHeader {
                expected: HeapId::new(u16::from(logical_heap_id)),
                stored: allocation.logical_heap_id,
            });
        }
        self.free_checked(backend_heap, logical_heap_id, allocation)
    }

    /// Frees an allocation using the owner recorded in its private header.
    pub fn free(&mut self, allocation: PlatinumHeapAllocation) -> Result<(), PlatinumHeapError> {
        self.free_checked(allocation.owner, allocation.logical_heap_id, allocation)
    }

    /// Frees an allocation only when the supplied heap matches both its handle and header.
    pub fn free_explicit(
        &mut self,
        heap_id: HeapId,
        allocation: PlatinumHeapAllocation,
    ) -> Result<(), PlatinumHeapError> {
        validate_heap_id(heap_id)?;
        self.free_checked(heap_id, heap_id.get() as u8, allocation)
    }

    /// Borrows payload bytes from an internally owned host arena.
    ///
    /// For an OS-backed arena, use with_payload_bytes so the shared backing lock
    /// remains held for the duration of the operation.
    pub fn payload_bytes(
        &self,
        allocation: PlatinumHeapAllocation,
    ) -> Result<&[u8], PlatinumHeapError> {
        let backing = self.memory.allocation_bytes(allocation.backing)?;
        let end = PLATINUM_HEAP_BLOCK_HEADER_SIZE
            .checked_add(allocation.payload_size)
            .ok_or(PlatinumHeapError::AllocationSizeOverflow)?;
        Ok(backing
            .get(PLATINUM_HEAP_BLOCK_HEADER_SIZE..end)
            .ok_or(MemoryError::InvalidAllocationHandle)?)
    }

    /// Mutably borrows payload bytes from an internally owned host arena.
    ///
    /// For an OS-backed arena, use with_payload_bytes_mut so the shared backing lock
    /// remains held for the duration of the operation.
    pub fn payload_bytes_mut(
        &mut self,
        allocation: PlatinumHeapAllocation,
    ) -> Result<&mut [u8], PlatinumHeapError> {
        let backing = self.memory.allocation_bytes_mut(allocation.backing)?;
        let end = PLATINUM_HEAP_BLOCK_HEADER_SIZE
            .checked_add(allocation.payload_size)
            .ok_or(PlatinumHeapError::AllocationSizeOverflow)?;
        Ok(backing
            .get_mut(PLATINUM_HEAP_BLOCK_HEADER_SIZE..end)
            .ok_or(MemoryError::InvalidAllocationHandle)?)
    }

    /// Runs a read-only operation over payload bytes in owned or OS-backed memory.
    pub fn with_payload_bytes<R>(
        &self,
        allocation: PlatinumHeapAllocation,
        operation: impl FnOnce(&[u8]) -> R,
    ) -> Result<R, PlatinumHeapError> {
        let end = PLATINUM_HEAP_BLOCK_HEADER_SIZE
            .checked_add(allocation.payload_size)
            .ok_or(PlatinumHeapError::AllocationSizeOverflow)?;
        Ok(self
            .memory
            .with_allocation_bytes(allocation.backing, |backing| {
                let payload = backing
                    .get(PLATINUM_HEAP_BLOCK_HEADER_SIZE..end)
                    .ok_or(MemoryError::InvalidAllocationHandle)?;
                Ok::<R, MemoryError>(operation(payload))
            })??)
    }

    /// Runs an exclusive operation over payload bytes in owned or OS-backed memory.
    pub fn with_payload_bytes_mut<R>(
        &mut self,
        allocation: PlatinumHeapAllocation,
        operation: impl FnOnce(&mut [u8]) -> R,
    ) -> Result<R, PlatinumHeapError> {
        let end = PLATINUM_HEAP_BLOCK_HEADER_SIZE
            .checked_add(allocation.payload_size)
            .ok_or(PlatinumHeapError::AllocationSizeOverflow)?;
        Ok(self
            .memory
            .with_allocation_bytes_mut(allocation.backing, |backing| {
                let payload = backing
                    .get_mut(PLATINUM_HEAP_BLOCK_HEADER_SIZE..end)
                    .ok_or(MemoryError::InvalidAllocationHandle)?;
                Ok::<R, MemoryError>(operation(payload))
            })??)
    }

    /// Returns the total free payload-region bytes in a heap.
    pub fn total_free_size(&self, heap_id: HeapId) -> Result<usize, PlatinumHeapError> {
        Ok(self.memory.heap_free_bytes(heap_id)?)
    }

    /// Returns the number of currently active allocations in a heap.
    pub fn allocation_count(&self, heap_id: HeapId) -> Result<usize, PlatinumHeapError> {
        Ok(self.memory.heap_allocation_count(heap_id)?)
    }

    fn allocate_in_direction(
        &mut self,
        heap_id: HeapId,
        payload_size: usize,
        direction: AllocationDirection,
    ) -> Result<PlatinumHeapAllocation, PlatinumHeapError> {
        validate_heap_id(heap_id)?;
        self.allocate_with_header(heap_id, heap_id.get() as u8, payload_size, direction)
    }

    fn allocate_with_header(
        &mut self,
        backend_heap: HeapId,
        logical_heap_id: u8,
        payload_size: usize,
        direction: AllocationDirection,
    ) -> Result<PlatinumHeapAllocation, PlatinumHeapError> {
        validate_heap_id(backend_heap)?;
        if payload_size == 0 {
            return Err(MemoryError::ZeroSize.into());
        }
        let backing_size = payload_size
            .checked_add(PLATINUM_HEAP_BLOCK_HEADER_SIZE)
            .ok_or(PlatinumHeapError::AllocationSizeOverflow)?;
        let backing = self
            .memory
            .allocate(backend_heap, backing_size, 4, direction)?;
        self.memory.with_allocation_bytes_mut(backing, |bytes| {
            bytes[..PLATINUM_HEAP_BLOCK_HEADER_SIZE].fill(0);
            bytes[HEAP_ID_HEADER_OFFSET] = logical_heap_id;
        })?;
        Ok(PlatinumHeapAllocation {
            owner: backend_heap,
            logical_heap_id,
            backing,
            payload_size,
        })
    }

    fn free_checked(
        &mut self,
        backend_heap: HeapId,
        logical_heap_id: u8,
        allocation: PlatinumHeapAllocation,
    ) -> Result<(), PlatinumHeapError> {
        if backend_heap != allocation.owner || backend_heap != allocation.backing.heap_id() {
            return Err(PlatinumHeapError::WrongHeap {
                owner: allocation.owner,
                supplied: backend_heap,
            });
        }
        if logical_heap_id != allocation.logical_heap_id {
            return Err(PlatinumHeapError::InvalidAllocationHeader {
                expected: HeapId::new(u16::from(logical_heap_id)),
                stored: allocation.logical_heap_id,
            });
        }

        let stored = self
            .memory
            .with_allocation_bytes(allocation.backing, |backing| backing[HEAP_ID_HEADER_OFFSET])?;
        if stored != logical_heap_id {
            return Err(PlatinumHeapError::InvalidAllocationHeader {
                expected: HeapId::new(u16::from(logical_heap_id)),
                stored,
            });
        }

        self.memory.free(allocation.backing)?;
        Ok(())
    }
}

fn validate_heap_id(heap_id: HeapId) -> Result<(), PlatinumHeapError> {
    if heap_id.get() > u16::from(u8::MAX) {
        return Err(PlatinumHeapError::HeapIdOutOfRange { heap_id });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        HEAP_ID_HEADER_OFFSET, PLATINUM_HEAP_BLOCK_HEADER_SIZE, PlatinumHeapError,
        PlatinumHeapSystem,
    };
    use crate::memory::{ArenaId, HeapId, MemoryError};

    fn system_with_root(capacity: usize) -> PlatinumHeapSystem {
        let mut system = PlatinumHeapSystem::new(16).expect("heap table");
        system.add_arena(ArenaId::new(0), capacity).expect("arena");
        system
            .create_root_heap(HeapId::new(1), ArenaId::new(0), capacity)
            .expect("root heap");
        system
    }

    #[test]
    fn user_allocation_keeps_the_private_header_out_of_the_payload() {
        let mut system = system_with_root(1024);
        let allocation = system
            .allocate(HeapId::new(1), 24)
            .expect("payload allocation");
        assert_eq!(allocation.size(), 24);
        assert_eq!(
            allocation.payload_offset_in_arena(),
            PLATINUM_HEAP_BLOCK_HEADER_SIZE
        );
        assert_eq!(system.payload_bytes(allocation).expect("payload"), &[0; 24]);
        assert_eq!(system.allocation_count(HeapId::new(1)).unwrap(), 1);
        system.free(allocation).expect("free via recorded owner");
        assert_eq!(system.allocation_count(HeapId::new(1)).unwrap(), 0);
        assert_eq!(system.total_free_size(HeapId::new(1)).unwrap(), 1024);
    }

    #[test]
    fn payload_operations_do_not_expose_or_overwrite_the_header() {
        let mut system = system_with_root(1024);
        system
            .create_heap(HeapId::new(1), HeapId::new(3), 128)
            .unwrap();
        let allocation = system.allocate(HeapId::new(3), 8).unwrap();
        system
            .payload_bytes_mut(allocation)
            .unwrap()
            .copy_from_slice(b"Arkeon!!");
        assert_eq!(system.payload_bytes(allocation).unwrap(), b"Arkeon!!");
        let header = system.memory.allocation_bytes(allocation.backing).unwrap();
        assert_eq!(header.len(), 8 + PLATINUM_HEAP_BLOCK_HEADER_SIZE);
        assert_eq!(header[HEAP_ID_HEADER_OFFSET], 3);
    }

    #[test]
    fn explicit_free_checks_the_heap_owner() {
        let mut system = system_with_root(1024);
        let allocation = system.allocate(HeapId::new(1), 16).unwrap();
        assert_eq!(
            system.free_explicit(HeapId::new(2), allocation),
            Err(PlatinumHeapError::WrongHeap {
                owner: HeapId::new(1),
                supplied: HeapId::new(2),
            })
        );
        system.free_explicit(HeapId::new(1), allocation).unwrap();
    }

    #[test]
    fn free_rejects_a_corrupted_owner_header() {
        let mut system = system_with_root(1024);
        let allocation = system.allocate(HeapId::new(1), 16).unwrap();
        system
            .memory
            .allocation_bytes_mut(allocation.backing)
            .unwrap()[HEAP_ID_HEADER_OFFSET] = 2;
        assert_eq!(
            system.free(allocation),
            Err(PlatinumHeapError::InvalidAllocationHeader {
                expected: HeapId::new(1),
                stored: 2,
            })
        );
        system
            .memory
            .allocation_bytes_mut(allocation.backing)
            .unwrap()[HEAP_ID_HEADER_OFFSET] = 1;
        system.free(allocation).unwrap();
    }

    #[test]
    fn create_at_end_allocates_from_the_high_region() {
        let mut system = system_with_root(1024);
        let allocation = system.allocate_at_end(HeapId::new(1), 16).unwrap();
        assert_eq!(
            allocation.payload_offset_in_arena() + allocation.size(),
            1024
        );
    }

    #[test]
    fn platinum_root_heap_uses_the_os_reservation_backing() {
        use crate::os_arena::{OsArenaId, OsArenaManager};

        let mut os_arenas = OsArenaManager::new();
        os_arenas
            .add_arena(OsArenaId::Main, 4096, 256)
            .expect("Main arena");
        let reservation = os_arenas
            .allocate_low(OsArenaId::Main, 1024, 64)
            .expect("root heap storage");
        let observer = os_arenas.memory_view(reservation).expect("observer view");

        let mut system = PlatinumHeapSystem::new(16).expect("heap table");
        system
            .add_arena_from_os_reservation(ArenaId::new(7), &os_arenas, reservation)
            .expect("shared OS backing");
        system
            .create_root_heap(HeapId::new(10), ArenaId::new(7), 1024)
            .expect("root heap");

        let allocation = system
            .allocate_for_logical_heap(HeapId::new(10), 7, 27)
            .expect("game allocation");
        system
            .with_payload_bytes_mut(allocation, |bytes| {
                bytes.copy_from_slice(b"Shared Main OS arena bytes!");
            })
            .expect("write through the root heap backend");
        let copied = observer
            .with_bytes(|bytes| {
                bytes[allocation.payload_offset_in_arena()
                    ..allocation.payload_offset_in_arena() + allocation.size()]
                    .to_vec()
            })
            .expect("observe same physical bytes");
        assert_eq!(copied, b"Shared Main OS arena bytes!");

        assert_eq!(
            system.payload_bytes(allocation),
            Err(PlatinumHeapError::Memory(
                MemoryError::ExternalBackingRequiresScopedAccess
            ))
        );
        system.free(allocation).expect("free scoped allocation");
        system
            .destroy_heap(HeapId::new(10))
            .expect("destroy root heap");
        system
            .remove_arena(ArenaId::new(7))
            .expect("drop OS backing lease");
        assert!(matches!(
            os_arenas.release(reservation),
            Err(crate::os_arena::OsArenaError::AllocationHasActiveViews { .. })
        ));
        drop(observer);
        os_arenas
            .release(reservation)
            .expect("release after view drop");
    }

    #[test]
    fn rejects_heap_ids_that_do_not_fit_the_upstream_header() {
        let mut system = system_with_root(1024);
        assert_eq!(
            system.allocate(HeapId::new(256), 8),
            Err(PlatinumHeapError::HeapIdOutOfRange {
                heap_id: HeapId::new(256),
            })
        );
    }

    #[test]
    fn distinguishes_backend_handle_from_logical_header_heap_id() {
        let mut system = system_with_root(1024);
        let allocation = system
            .allocate_for_logical_heap(HeapId::new(1), 7, 32)
            .expect("allocate through logical heap seven");

        assert_eq!(allocation.heap_id(), HeapId::new(1));
        assert_eq!(allocation.logical_heap_id(), 7);
        let header = system.memory.allocation_bytes(allocation.backing).unwrap();
        assert_eq!(header[HEAP_ID_HEADER_OFFSET], 7);

        assert_eq!(
            system.free_for_logical_heap(8, HeapId::new(1), allocation),
            Err(PlatinumHeapError::InvalidAllocationHeader {
                expected: HeapId::new(8),
                stored: 7,
            })
        );
        system
            .free_for_logical_heap(7, HeapId::new(1), allocation)
            .expect("free by logical ID and backend handle");
    }

    #[test]
    fn rejects_backend_owner_mismatch_for_logical_free() {
        let mut system = system_with_root(1024);
        let allocation = system
            .allocate_for_logical_heap(HeapId::new(1), 7, 32)
            .unwrap();

        assert_eq!(
            system.free_for_logical_heap(7, HeapId::new(2), allocation),
            Err(PlatinumHeapError::WrongHeap {
                owner: HeapId::new(1),
                supplied: HeapId::new(2),
            })
        );
        system
            .free_for_logical_heap(7, HeapId::new(1), allocation)
            .unwrap();
    }

    #[test]
    fn rejects_size_overflow_before_touching_the_heap() {
        let mut system = system_with_root(1024);
        assert_eq!(
            system.allocate(HeapId::new(1), usize::MAX),
            Err(PlatinumHeapError::AllocationSizeOverflow)
        );
        assert_eq!(system.allocation_count(HeapId::new(1)).unwrap(), 0);
    }
}
