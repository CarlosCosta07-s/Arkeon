//! Coordinates Platinum logical heap IDs with backend heap handles.
//!
//! This host-side runtime mirrors the ordering of Platinum heap operations.
//! It does not expose native C pointers, IRQ masking or NitroSystem ABI.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::memory::{ArenaId, HeapId};
use crate::os_arena::{OsArenaAllocation, OsArenaError, OsArenaId, OsArenaManager, OsArenaStats};
use crate::platinum_heap::{PlatinumHeapAllocation, PlatinumHeapError, PlatinumHeapSystem};
use crate::platinum_heap_init::PlatinumHeapInitLayout;
use crate::platinum_heap_init_block::{PlatinumHeapInitBlock, PlatinumHeapInitBlockError};
use crate::platinum_heap_table::{
    PlatinumHeapTableError, PlatinumHeapTableState, PlatinumSubheapBacking,
};

/// Errors from the coordinated heap runtime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatinumHeapRuntimeError {
    /// The host backend rejected an operation.
    Backend(PlatinumHeapError),
    /// The logical heap tables rejected an operation.
    Table(PlatinumHeapTableError),
    /// The game-visible logical heap ID does not fit its 8-bit allocation header.
    LogicalHeapIdOutOfRange(u16),
    /// The native-layout physical table block could not be synchronized.
    InitBlock(PlatinumHeapInitBlockError),
    /// A host-side OS arena reservation failed.
    OsArena(OsArenaError),
    /// Metadata initialization failed and an arena reservation could not be rolled back.
    InitBlockRollbackFailed {
        /// Original block initialization failure.
        block_error: PlatinumHeapInitBlockError,
        /// Reservation whose rollback failed.
        reservation: OsArenaAllocation,
        /// Error returned while releasing the arena reservation.
        rollback_error: OsArenaError,
    },
    /// A table update failed and rolling back the backend operation also failed.
    RollbackFailed {
        /// Original table error.
        table_error: PlatinumHeapTableError,
        /// Error returned by the backend rollback.
        rollback_error: PlatinumHeapError,
    },
}

impl Display for PlatinumHeapRuntimeError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Backend(error) => Display::fmt(error, f),
            Self::Table(error) => Display::fmt(error, f),
            Self::LogicalHeapIdOutOfRange(id) => write!(
                f,
                "logical heap ID {id} cannot fit Platinum's 8-bit allocation header"
            ),
            Self::InitBlock(error) => Display::fmt(error, f),
            Self::OsArena(error) => Display::fmt(error, f),
            Self::InitBlockRollbackFailed {
                block_error,
                reservation,
                rollback_error,
            } => write!(
                f,
                "metadata block initialization failed ({block_error}) and rollback of the {:?} reservation at offset {} ({} bytes) failed ({rollback_error})",
                reservation.arena(),
                reservation.offset(),
                reservation.size()
            ),
            Self::RollbackFailed {
                table_error,
                rollback_error,
            } => write!(
                f,
                "table update failed ({table_error}) and backend rollback failed ({rollback_error})"
            ),
        }
    }
}

impl Error for PlatinumHeapRuntimeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Backend(error) => Some(error),
            Self::Table(error) => Some(error),
            Self::LogicalHeapIdOutOfRange(_) => None,
            Self::InitBlock(error) => Some(error),
            Self::OsArena(error) => Some(error),
            Self::InitBlockRollbackFailed { block_error, .. } => Some(block_error),
            Self::RollbackFailed { table_error, .. } => Some(table_error),
        }
    }
}

impl From<PlatinumHeapError> for PlatinumHeapRuntimeError {
    fn from(value: PlatinumHeapError) -> Self {
        Self::Backend(value)
    }
}
impl From<PlatinumHeapTableError> for PlatinumHeapRuntimeError {
    fn from(value: PlatinumHeapTableError) -> Self {
        Self::Table(value)
    }
}
impl From<PlatinumHeapInitBlockError> for PlatinumHeapRuntimeError {
    fn from(value: PlatinumHeapInitBlockError) -> Self {
        Self::InitBlock(value)
    }
}
impl From<OsArenaError> for PlatinumHeapRuntimeError {
    fn from(value: OsArenaError) -> Self {
        Self::OsArena(value)
    }
}

/// Opaque runtime allocation retaining the logical ID separately from its backend owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumHeapRuntimeAllocation {
    logical_heap_id: u16,
    backing: PlatinumHeapAllocation,
}

impl PlatinumHeapRuntimeAllocation {
    /// Returns the logical game heap ID stored in the allocation header.
    #[must_use]
    pub const fn logical_heap_id(self) -> u16 {
        self.logical_heap_id
    }

    /// Returns the payload size, excluding the private 16-byte header.
    #[must_use]
    pub const fn size(self) -> usize {
        self.backing.size()
    }

    /// Returns the payload offset in its containing arena.
    #[must_use]
    pub const fn payload_offset_in_arena(self) -> usize {
        self.backing.payload_offset_in_arena()
    }
}

/// One root-heap template corresponding to an entry passed to Platinum's Heap_InitSystem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumHeapRootTemplate {
    arena: OsArenaId,
    size: usize,
}

impl PlatinumHeapRootTemplate {
    /// Creates a root-heap template with a fixed byte size and source OS arena.
    #[must_use]
    pub const fn new(arena: OsArenaId, size: usize) -> Self {
        Self { arena, size }
    }

    /// Returns the source OS arena selected by this template.
    #[must_use]
    pub const fn arena(self) -> OsArenaId {
        self.arena
    }

    /// Returns the exact root-heap backing size.
    #[must_use]
    pub const fn size(self) -> usize {
        self.size
    }
}

/// Physical OS-arena reservation associated with one initialized root heap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumHeapRootReservation {
    logical_heap_id: u16,
    backend_heap_id: HeapId,
    reservation: OsArenaAllocation,
}

impl PlatinumHeapRootReservation {
    /// Returns the logical ID assigned by the template's position.
    #[must_use]
    pub const fn logical_heap_id(self) -> u16 {
        self.logical_heap_id
    }

    /// Returns the opaque host backend handle for this root heap.
    #[must_use]
    pub const fn backend_heap_id(self) -> HeapId {
        self.backend_heap_id
    }

    /// Returns the physical OS arena reservation backing this root heap.
    #[must_use]
    pub const fn reservation(self) -> OsArenaAllocation {
        self.reservation
    }
}

/// Transactional coordinator for Platinum's logical heap tables and host backend.
///
/// Root heaps may be supplied in a preconfigured backend/table pair or initialized
/// from templates by `initialize_from_templates`. Mutating backend access stays private.
#[derive(Debug)]
pub struct PlatinumHeapRuntime {
    backend: PlatinumHeapSystem,
    tables: PlatinumHeapTableState,
    init_block: PlatinumHeapInitBlock,
    os_arenas: OsArenaManager,
    pre_size_reservation: Option<OsArenaAllocation>,
    metadata_reservation: Option<OsArenaAllocation>,
    root_heap_reservations: Vec<PlatinumHeapRootReservation>,
}

impl PlatinumHeapRuntime {
    /// Creates a runtime with no configured OS arenas.
    ///
    /// This is sufficient only when Platinum's aligned preSize request is zero.
    /// Use new_with_os_arenas when the table layout requests a preSize reservation.
    pub fn new(
        backend: PlatinumHeapSystem,
        tables: PlatinumHeapTableState,
    ) -> Result<Self, PlatinumHeapRuntimeError> {
        Self::new_with_os_arenas(backend, tables, OsArenaManager::new())
    }

    /// Creates a runtime and takes ownership of the host OS arena manager.
    ///
    /// When Main is registered, both the aligned preSize range and the five-array
    /// metadata block are reserved from the same stable backing storage, in upstream
    /// order. Without Main, a zero-preSize runtime retains an owned metadata block.
    /// Root heap backing still belongs to the separate host memory backend.
    pub fn new_with_os_arenas(
        backend: PlatinumHeapSystem,
        tables: PlatinumHeapTableState,
        mut os_arenas: OsArenaManager,
    ) -> Result<Self, PlatinumHeapRuntimeError> {
        for handle in tables.heap_handles().iter().flatten().copied() {
            backend.total_free_size(handle)?;
        }

        let pre_size = tables.layout().pre_size_aligned() as usize;
        let pre_size_reservation = if pre_size == 0 {
            None
        } else {
            Some(os_arenas.allocate_low(OsArenaId::Main, pre_size, 4)?)
        };

        let (metadata_reservation, init_block) = if os_arenas.contains_arena(OsArenaId::Main) {
            let native_layout = PlatinumHeapInitBlock::native_layout_for_tables(&tables)?;
            let reservation = os_arenas.allocate_low(
                OsArenaId::Main,
                native_layout.metadata_size() as usize,
                usize::from(native_layout.required_base_alignment()),
            )?;
            let memory = os_arenas.memory_view(reservation)?;
            match PlatinumHeapInitBlock::from_tables_in_os_arena(&tables, memory) {
                Ok(block) => (Some(reservation), block),
                Err(block_error) => {
                    if let Err(rollback_error) = os_arenas.release(reservation) {
                        return Err(PlatinumHeapRuntimeError::InitBlockRollbackFailed {
                            block_error,
                            reservation,
                            rollback_error,
                        });
                    }
                    if let Some(pre_size_reservation) = pre_size_reservation {
                        match os_arenas.release(pre_size_reservation) {
                            Ok(()) => {}
                            Err(rollback_error) => {
                                return Err(PlatinumHeapRuntimeError::InitBlockRollbackFailed {
                                    block_error,
                                    reservation: pre_size_reservation,
                                    rollback_error,
                                });
                            }
                        }
                    }
                    return Err(block_error.into());
                }
            }
        } else {
            (None, PlatinumHeapInitBlock::from_tables(&tables)?)
        };

        Ok(Self {
            backend,
            tables,
            init_block,
            os_arenas,
            pre_size_reservation,
            metadata_reservation,
            root_heap_reservations: Vec::new(),
        })
    }

    /// Initializes the OS arena, metadata block and root heaps from Platinum templates.
    ///
    /// The allocation order follows Heap_InitSystem: aligned preSize from Main low,
    /// metadata from Main low, then each template from Main low or MainEx high.
    /// Root heap backings and the metadata block share the owned OS arena storage;
    /// heap handles remain opaque host IDs until a verified NNS handle ABI exists.
    pub fn initialize_from_templates(
        mut os_arenas: OsArenaManager,
        templates: &[PlatinumHeapRootTemplate],
        total_logical_heaps: u32,
        pre_size: u32,
    ) -> Result<Self, PlatinumHeapRuntimeError> {
        let template_count = u32::try_from(templates.len()).map_err(|_| {
            PlatinumHeapRuntimeError::InitBlock(PlatinumHeapInitBlockError::Layout(
                crate::platinum_heap_init::PlatinumHeapInitError::ArithmeticOverflow,
            ))
        })?;
        let layout =
            PlatinumHeapInitLayout::calculate(template_count, total_logical_heaps, pre_size)
                .map_err(PlatinumHeapInitBlockError::Layout)?;

        let pre_size_reservation = if layout.pre_size_aligned() == 0 {
            None
        } else {
            Some(os_arenas.allocate_low(OsArenaId::Main, layout.pre_size_aligned() as usize, 4)?)
        };

        let metadata_reservation = os_arenas.allocate_low(
            OsArenaId::Main,
            layout.metadata_size() as usize,
            usize::from(layout.required_base_alignment()),
        )?;

        let maximum_heaps = usize::from(layout.usable_heap_slots());
        let mut backend = PlatinumHeapSystem::new(maximum_heaps)?;
        let last_root_offset = u16::try_from(template_count.saturating_sub(1)).map_err(|_| {
            PlatinumHeapRuntimeError::InitBlock(PlatinumHeapInitBlockError::Layout(
                crate::platinum_heap_init::PlatinumHeapInitError::ArithmeticOverflow,
            ))
        })?;
        let root_backend_id_base = u16::from(u8::MAX).checked_sub(last_root_offset).ok_or(
            PlatinumHeapRuntimeError::InitBlock(PlatinumHeapInitBlockError::Layout(
                crate::platinum_heap_init::PlatinumHeapInitError::ArithmeticOverflow,
            )),
        )?;
        let mut root_handles = Vec::with_capacity(templates.len());
        let mut root_heap_reservations = Vec::with_capacity(templates.len());

        for (slot, template) in templates.iter().copied().enumerate() {
            let logical_heap_id = u16::try_from(slot).map_err(|_| {
                PlatinumHeapRuntimeError::InitBlock(PlatinumHeapInitBlockError::Layout(
                    crate::platinum_heap_init::PlatinumHeapInitError::ArithmeticOverflow,
                ))
            })?;
            let arena_id = ArenaId::new(u8::try_from(logical_heap_id).map_err(|_| {
                PlatinumHeapRuntimeError::InitBlock(PlatinumHeapInitBlockError::Layout(
                    crate::platinum_heap_init::PlatinumHeapInitError::ArithmeticOverflow,
                ))
            })?);
            // Keep host handles within Platinum's 8-bit allocation-header range.
            // Assigning from the top of that range keeps them away from low logical IDs.
            let backend_heap_id = HeapId::new(root_backend_id_base + logical_heap_id);
            let reservation = match template.arena {
                OsArenaId::Main => os_arenas.allocate_low(OsArenaId::Main, template.size, 4)?,
                OsArenaId::MainEx => {
                    os_arenas.allocate_high(OsArenaId::MainEx, template.size, 4)?
                }
            };

            backend.add_arena_from_os_reservation(arena_id, &os_arenas, reservation)?;
            backend.create_root_heap(backend_heap_id, arena_id, template.size)?;
            root_handles.push(backend_heap_id);
            root_heap_reservations.push(PlatinumHeapRootReservation {
                logical_heap_id,
                backend_heap_id,
                reservation,
            });
        }

        let tables = PlatinumHeapTableState::initialize(layout, &root_handles)?;
        let metadata_memory = os_arenas.memory_view(metadata_reservation)?;
        let init_block = PlatinumHeapInitBlock::from_tables_in_os_arena(&tables, metadata_memory)?;

        Ok(Self {
            backend,
            tables,
            init_block,
            os_arenas,
            pre_size_reservation,
            metadata_reservation: Some(metadata_reservation),
            root_heap_reservations,
        })
    }

    /// Returns the preSize reservation, when the table requested one.
    #[must_use]
    pub const fn pre_size_reservation(&self) -> Option<OsArenaAllocation> {
        self.pre_size_reservation
    }

    /// Returns the physical metadata reservation when it lives inside Main.
    #[must_use]
    pub const fn metadata_reservation(&self) -> Option<OsArenaAllocation> {
        self.metadata_reservation
    }

    /// Returns the root-heap reservations created from the original templates.
    #[must_use]
    pub fn root_heap_reservations(&self) -> &[PlatinumHeapRootReservation] {
        &self.root_heap_reservations
    }

    /// Reserves a range directly from an OS arena's low cursor.
    ///
    /// This is the host-side counterpart of `OS_AllocFromMainArenaLo` and
    /// preserves the same backing region used by root heaps and init metadata.
    pub fn reserve_os_arena_low(
        &mut self,
        arena: OsArenaId,
        size: usize,
        alignment: usize,
    ) -> Result<OsArenaAllocation, PlatinumHeapRuntimeError> {
        Ok(self.os_arenas.allocate_low(arena, size, alignment)?)
    }

    /// Reserves a range directly from an OS arena's high cursor.
    pub fn reserve_os_arena_high(
        &mut self,
        arena: OsArenaId,
        size: usize,
        alignment: usize,
    ) -> Result<OsArenaAllocation, PlatinumHeapRuntimeError> {
        Ok(self.os_arenas.allocate_high(arena, size, alignment)?)
    }

    /// Releases a direct OS-arena reservation when it is the latest on its side.
    ///
    /// Active scoped memory views prevent release. The reservation must belong
    /// to this runtime's arena manager.
    pub fn release_os_arena_reservation(
        &mut self,
        reservation: OsArenaAllocation,
    ) -> Result<(), PlatinumHeapRuntimeError> {
        self.os_arenas.release(reservation)?;
        Ok(())
    }

    /// Runs a read-only operation over a direct OS-arena reservation.
    ///
    /// The view is scoped to the callback and does not expose or retain a host
    /// pointer. The reservation stays active after the callback returns.
    pub fn with_os_arena_reservation<R>(
        &self,
        reservation: OsArenaAllocation,
        operation: impl FnOnce(&[u8]) -> R,
    ) -> Result<R, PlatinumHeapRuntimeError> {
        let view = self.os_arenas.memory_view(reservation)?;
        Ok(view.with_bytes(operation)?)
    }

    /// Runs an exclusive operation over a direct OS-arena reservation.
    ///
    /// The mutable slice is valid only during the callback. FAT/FNT can be
    /// copied into this region without transferring ownership of the arena.
    pub fn with_os_arena_reservation_mut<R>(
        &self,
        reservation: OsArenaAllocation,
        operation: impl FnOnce(&mut [u8]) -> R,
    ) -> Result<R, PlatinumHeapRuntimeError> {
        let view = self.os_arenas.memory_view(reservation)?;
        Ok(view.with_bytes_mut(operation)?)
    }

    /// Returns a snapshot of one owned OS arena's cursors and free space.
    pub fn os_arena_stats(&self, arena: OsArenaId) -> Result<OsArenaStats, OsArenaError> {
        self.os_arenas.stats(arena)
    }

    /// Returns the read-only physical block using the current process pointer ABI.
    ///
    /// Its logical counters and indices are synchronized after each successful
    /// allocation, free, or dynamic-heap registration/removal.
    #[must_use]
    pub const fn init_block(&self) -> &PlatinumHeapInitBlock {
        &self.init_block
    }

    /// Runs the C-side verifier against the current logical table state.
    pub fn verify_init_block(&self) -> Result<(), PlatinumHeapRuntimeError> {
        self.init_block.verify_against_tables(&self.tables)?;
        Ok(())
    }

    /// Returns a read-only view of the five logical heap tables.
    #[must_use]
    pub const fn tables(&self) -> &PlatinumHeapTableState {
        &self.tables
    }

    /// Creates a low-end dynamic child heap and registers its logical ID.
    ///
    /// If logical registration fails, the newly created empty backend heap is
    /// destroyed. If rollback also fails, both errors are preserved.
    pub fn create_dynamic_heap(
        &mut self,
        logical_child: u16,
        logical_parent: u16,
        child_backend_handle: HeapId,
        size: usize,
    ) -> Result<PlatinumSubheapBacking, PlatinumHeapRuntimeError> {
        self.create_dynamic_heap_inner(
            logical_child,
            logical_parent,
            child_backend_handle,
            size,
            false,
        )
    }

    /// Creates a high-end dynamic child heap and registers its logical ID.
    pub fn create_dynamic_heap_at_end(
        &mut self,
        logical_child: u16,
        logical_parent: u16,
        child_backend_handle: HeapId,
        size: usize,
    ) -> Result<PlatinumSubheapBacking, PlatinumHeapRuntimeError> {
        self.create_dynamic_heap_inner(
            logical_child,
            logical_parent,
            child_backend_handle,
            size,
            true,
        )
    }

    /// Destroys a dynamic heap after validating table-side allocation and child counts.
    pub fn destroy_dynamic_heap(
        &mut self,
        logical_heap_id: u16,
    ) -> Result<PlatinumSubheapBacking, PlatinumHeapRuntimeError> {
        let backend_handle = self.tables.resolve(logical_heap_id)?;
        self.tables
            .validate_dynamic_heap_destroy(logical_heap_id, backend_handle)?;
        self.backend.destroy_heap(backend_handle)?;
        let backing = self
            .tables
            .unregister_destroyed_dynamic_heap(logical_heap_id, backend_handle)?;
        self.sync_init_block()?;
        Ok(backing)
    }

    /// Allocates a payload from the low end of a logical game heap.
    pub fn allocate(
        &mut self,
        logical_heap_id: u16,
        payload_size: usize,
    ) -> Result<PlatinumHeapRuntimeAllocation, PlatinumHeapRuntimeError> {
        self.allocate_inner(logical_heap_id, payload_size, false)
    }

    /// Allocates a payload from the high end of a logical game heap.
    pub fn allocate_at_end(
        &mut self,
        logical_heap_id: u16,
        payload_size: usize,
    ) -> Result<PlatinumHeapRuntimeAllocation, PlatinumHeapRuntimeError> {
        self.allocate_inner(logical_heap_id, payload_size, true)
    }

    /// Frees a runtime allocation using its logical ID and current backend mapping.
    pub fn free(
        &mut self,
        allocation: PlatinumHeapRuntimeAllocation,
    ) -> Result<(), PlatinumHeapRuntimeError> {
        let logical = allocation.logical_heap_id;
        let header_id = logical_heap_id_to_header(logical)?;
        let backend_handle = self.tables.resolve(logical)?;

        if allocation.backing.heap_id() != backend_handle {
            return Err(PlatinumHeapError::WrongHeap {
                owner: allocation.backing.heap_id(),
                supplied: backend_handle,
            }
            .into());
        }
        if allocation.backing.logical_heap_id() != header_id {
            return Err(PlatinumHeapError::InvalidAllocationHeader {
                expected: HeapId::new(u16::from(header_id)),
                stored: allocation.backing.logical_heap_id(),
            }
            .into());
        }
        if self.tables.allocation_count(logical)? == 0 {
            return Err(PlatinumHeapTableError::AllocationCountUnderflow(logical).into());
        }

        self.backend
            .free_for_logical_heap(header_id, backend_handle, allocation.backing)?;
        self.tables.record_free(logical)?;
        self.sync_init_block()?;
        Ok(())
    }

    /// Borrows payload bytes in an internally owned host arena.
    ///
    /// For an OS-backed arena, use with_payload_bytes to keep the backing lock scoped.
    pub fn payload_bytes(
        &self,
        allocation: PlatinumHeapRuntimeAllocation,
    ) -> Result<&[u8], PlatinumHeapRuntimeError> {
        self.validate_allocation_mapping(allocation)?;
        Ok(self.backend.payload_bytes(allocation.backing)?)
    }

    /// Mutably borrows payload bytes in an internally owned host arena.
    ///
    /// For an OS-backed arena, use with_payload_bytes_mut to keep the backing lock scoped.
    pub fn payload_bytes_mut(
        &mut self,
        allocation: PlatinumHeapRuntimeAllocation,
    ) -> Result<&mut [u8], PlatinumHeapRuntimeError> {
        self.validate_allocation_mapping(allocation)?;
        Ok(self.backend.payload_bytes_mut(allocation.backing)?)
    }

    /// Runs a read-only operation over payload bytes, including shared OS-backed heaps.
    pub fn with_payload_bytes<R>(
        &self,
        allocation: PlatinumHeapRuntimeAllocation,
        operation: impl FnOnce(&[u8]) -> R,
    ) -> Result<R, PlatinumHeapRuntimeError> {
        self.validate_allocation_mapping(allocation)?;
        Ok(self
            .backend
            .with_payload_bytes(allocation.backing, operation)?)
    }

    /// Runs an exclusive operation over payload bytes, including shared OS-backed heaps.
    pub fn with_payload_bytes_mut<R>(
        &mut self,
        allocation: PlatinumHeapRuntimeAllocation,
        operation: impl FnOnce(&mut [u8]) -> R,
    ) -> Result<R, PlatinumHeapRuntimeError> {
        self.validate_allocation_mapping(allocation)?;
        Ok(self
            .backend
            .with_payload_bytes_mut(allocation.backing, operation)?)
    }

    /// Clears only the payload bytes, preserving the private ownership header.
    pub fn clear(
        &mut self,
        allocation: PlatinumHeapRuntimeAllocation,
    ) -> Result<(), PlatinumHeapRuntimeError> {
        self.with_payload_bytes_mut(allocation, |bytes| bytes.fill(0))?;
        Ok(())
    }

    /// Returns backend free bytes for an allocated logical heap.
    pub fn total_free_size(&self, logical_heap_id: u16) -> Result<usize, PlatinumHeapRuntimeError> {
        logical_heap_id_to_header(logical_heap_id)?;
        let backend_handle = self.tables.resolve(logical_heap_id)?;
        Ok(self.backend.total_free_size(backend_handle)?)
    }

    /// Returns the outstanding-allocation counter for a logical heap.
    pub fn allocation_count(&self, logical_heap_id: u16) -> Result<u16, PlatinumHeapRuntimeError> {
        logical_heap_id_to_header(logical_heap_id)?;
        Ok(self.tables.allocation_count(logical_heap_id)?)
    }

    fn create_dynamic_heap_inner(
        &mut self,
        logical_child: u16,
        logical_parent: u16,
        child_backend_handle: HeapId,
        size: usize,
        at_end: bool,
    ) -> Result<PlatinumSubheapBacking, PlatinumHeapRuntimeError> {
        logical_heap_id_to_header(logical_child)?;
        if logical_child == logical_parent {
            return Err(PlatinumHeapTableError::HeapCannotParentItself(logical_child).into());
        }
        match self.tables.resolve(logical_child) {
            Err(PlatinumHeapTableError::HeapNotAllocated(_)) => {}
            Err(error) => return Err(error.into()),
            Ok(_) => {
                return Err(PlatinumHeapTableError::HeapAlreadyAllocated(logical_child).into());
            }
        }
        let parent_backend_handle = self.tables.resolve(logical_parent)?;

        if at_end {
            self.backend
                .create_heap_at_end(parent_backend_handle, child_backend_handle, size)?;
        } else {
            self.backend
                .create_heap(parent_backend_handle, child_backend_handle, size)?;
        }

        match self.tables.register_dynamic_heap(
            logical_child,
            logical_parent,
            child_backend_handle,
            size,
        ) {
            Ok(backing) => {
                self.sync_init_block()?;
                Ok(backing)
            }
            Err(table_error) => match self.backend.destroy_heap(child_backend_handle) {
                Ok(()) => Err(table_error.into()),
                Err(rollback_error) => Err(PlatinumHeapRuntimeError::RollbackFailed {
                    table_error,
                    rollback_error,
                }),
            },
        }
    }

    fn allocate_inner(
        &mut self,
        logical_heap_id: u16,
        payload_size: usize,
        at_end: bool,
    ) -> Result<PlatinumHeapRuntimeAllocation, PlatinumHeapRuntimeError> {
        let header_id = logical_heap_id_to_header(logical_heap_id)?;
        let backend_handle = self.tables.resolve(logical_heap_id)?;
        let backing = if at_end {
            self.backend.allocate_at_end_for_logical_heap(
                backend_handle,
                header_id,
                payload_size,
            )?
        } else {
            self.backend
                .allocate_for_logical_heap(backend_handle, header_id, payload_size)?
        };

        match self.tables.record_allocation(logical_heap_id) {
            Ok(_) => {
                self.sync_init_block()?;
                Ok(PlatinumHeapRuntimeAllocation {
                    logical_heap_id,
                    backing,
                })
            }
            Err(table_error) => {
                match self
                    .backend
                    .free_for_logical_heap(header_id, backend_handle, backing)
                {
                    Ok(()) => Err(table_error.into()),
                    Err(rollback_error) => Err(PlatinumHeapRuntimeError::RollbackFailed {
                        table_error,
                        rollback_error,
                    }),
                }
            }
        }
    }

    fn sync_init_block(&mut self) -> Result<(), PlatinumHeapRuntimeError> {
        self.init_block.sync_from_tables(&self.tables)?;
        Ok(())
    }

    fn validate_allocation_mapping(
        &self,
        allocation: PlatinumHeapRuntimeAllocation,
    ) -> Result<(), PlatinumHeapRuntimeError> {
        let header_id = logical_heap_id_to_header(allocation.logical_heap_id)?;
        let backend_handle = self.tables.resolve(allocation.logical_heap_id)?;
        if allocation.backing.heap_id() != backend_handle {
            return Err(PlatinumHeapError::WrongHeap {
                owner: allocation.backing.heap_id(),
                supplied: backend_handle,
            }
            .into());
        }
        if allocation.backing.logical_heap_id() != header_id {
            return Err(PlatinumHeapError::InvalidAllocationHeader {
                expected: HeapId::new(u16::from(header_id)),
                stored: allocation.backing.logical_heap_id(),
            }
            .into());
        }
        Ok(())
    }
}

fn logical_heap_id_to_header(logical_heap_id: u16) -> Result<u8, PlatinumHeapRuntimeError> {
    u8::try_from(logical_heap_id)
        .map_err(|_| PlatinumHeapRuntimeError::LogicalHeapIdOutOfRange(logical_heap_id))
}

#[cfg(test)]
mod tests {
    use super::{PlatinumHeapRootTemplate, PlatinumHeapRuntime, PlatinumHeapRuntimeError};
    use crate::memory::{ArenaId, HeapId};
    use crate::os_arena::{OsArenaError, OsArenaId, OsArenaManager};
    use crate::platinum_heap::PlatinumHeapSystem;
    use crate::platinum_heap_init::PlatinumHeapInitLayout;
    use crate::platinum_heap_table::{PlatinumHeapTableError, PlatinumHeapTableState};

    fn runtime_with_root(logical_count: u32) -> PlatinumHeapRuntime {
        let mut backend = PlatinumHeapSystem::new(64).expect("backend");
        backend
            .add_arena(ArenaId::new(0), 16 * 1024)
            .expect("arena");
        backend
            .create_root_heap(HeapId::new(1), ArenaId::new(0), 16 * 1024)
            .expect("root heap");
        let layout = PlatinumHeapInitLayout::calculate_for_pointer_size(1, logical_count, 0, 4)
            .expect("table layout");
        let tables =
            PlatinumHeapTableState::initialize(layout, &[HeapId::new(1)]).expect("root tables");
        PlatinumHeapRuntime::new(backend, tables).expect("backend and table handles match")
    }

    fn runtime_with_pre_size(pre_size: u32) -> PlatinumHeapRuntime {
        let mut backend = PlatinumHeapSystem::new(64).expect("backend");
        backend
            .add_arena(ArenaId::new(0), 16 * 1024)
            .expect("backend arena");
        backend
            .create_root_heap(HeapId::new(1), ArenaId::new(0), 16 * 1024)
            .expect("root heap");
        let layout = PlatinumHeapInitLayout::calculate_for_pointer_size(1, 30, pre_size, 4)
            .expect("table layout");
        let tables =
            PlatinumHeapTableState::initialize(layout, &[HeapId::new(1)]).expect("root tables");

        let mut os_arenas = OsArenaManager::new();
        os_arenas
            .add_arena(OsArenaId::Main, 4096, 256)
            .expect("Main arena");
        PlatinumHeapRuntime::new_with_os_arenas(backend, tables, os_arenas)
            .expect("runtime with OS arena")
    }

    #[test]
    fn reserves_aligned_presize_from_the_main_low_cursor() {
        let runtime = runtime_with_pre_size(257);
        let reservation = runtime.pre_size_reservation().expect("preSize reservation");

        assert_eq!(reservation.arena(), OsArenaId::Main);
        assert_eq!(reservation.side(), crate::os_arena::OsArenaSide::Low);
        assert_eq!(reservation.offset(), 0);
        assert_eq!(reservation.size(), 260);

        let metadata = runtime
            .metadata_reservation()
            .expect("metadata reservation");
        assert_eq!(metadata.arena(), OsArenaId::Main);
        assert_eq!(metadata.side(), crate::os_arena::OsArenaSide::Low);
        assert_eq!(metadata.offset(), 264);
        assert_eq!(metadata.size(), runtime.init_block().metadata_size());
        assert!(runtime.init_block().is_os_arena_backed());
        assert_eq!(
            runtime.init_block().base_alignment(),
            usize::from(runtime.init_block().layout().required_base_alignment())
        );
        runtime
            .verify_init_block()
            .expect("C verifier reads metadata from the Main arena backing");

        let stats = runtime.os_arena_stats(OsArenaId::Main).expect("Main stats");
        assert_eq!(stats.low_cursor(), metadata.offset() + metadata.size());
        assert_eq!(stats.free_bytes(), 4096 - stats.low_cursor());
        assert_eq!(stats.low_allocation_count(), 2);
    }

    #[test]
    fn direct_main_arena_reservations_share_the_platinum_heap_backing() {
        let mut runtime = runtime_with_pre_size(0);
        let reservation = runtime
            .reserve_os_arena_low(OsArenaId::Main, 96, 32)
            .expect("reserva MainArena para FAT/FNT");

        assert_eq!(reservation.arena(), OsArenaId::Main);
        assert_eq!(reservation.size(), 96);
        assert_eq!(reservation.offset() % 32, 0);

        runtime
            .with_os_arena_reservation_mut(reservation, |bytes| {
                bytes[..8].copy_from_slice(b"FAT-FNT!");
            })
            .expect("escrever no backing Main");
        let copied = runtime
            .with_os_arena_reservation(reservation, |bytes| bytes[..8].to_vec())
            .expect("ler do backing Main");
        assert_eq!(copied, b"FAT-FNT!");

        runtime
            .release_os_arena_reservation(reservation)
            .expect("liberar a reserva mais recente");
        assert_eq!(
            runtime
                .os_arena_stats(OsArenaId::Main)
                .unwrap()
                .low_allocation_count(),
            1
        );
    }

    #[test]
    fn direct_main_arena_reservations_preserve_low_side_lifo_release() {
        let mut runtime = runtime_with_pre_size(0);
        let first = runtime
            .reserve_os_arena_low(OsArenaId::Main, 64, 32)
            .unwrap();
        let second = runtime
            .reserve_os_arena_low(OsArenaId::Main, 32, 16)
            .unwrap();

        assert!(matches!(
            runtime.release_os_arena_reservation(first),
            Err(PlatinumHeapRuntimeError::OsArena(
                OsArenaError::ReleaseOutOfOrder {
                    arena: OsArenaId::Main,
                    side: crate::os_arena::OsArenaSide::Low,
                }
            ))
        ));

        runtime.release_os_arena_reservation(second).unwrap();
        runtime.release_os_arena_reservation(first).unwrap();
    }

    #[test]
    fn zero_presize_does_not_require_an_os_arena() {
        let runtime = runtime_with_root(30);
        assert_eq!(runtime.pre_size_reservation(), None);
    }

    #[test]
    fn metadata_uses_the_main_arena_when_presize_is_zero_but_main_exists() {
        let runtime = runtime_with_pre_size(0);
        let metadata = runtime
            .metadata_reservation()
            .expect("metadata reservation in Main");

        assert_eq!(runtime.pre_size_reservation(), None);
        assert_eq!(metadata.offset(), 0);
        assert!(runtime.init_block().is_os_arena_backed());
        assert_eq!(
            runtime
                .os_arena_stats(OsArenaId::Main)
                .unwrap()
                .low_allocation_count(),
            1
        );
        runtime.verify_init_block().unwrap();
    }

    #[test]
    fn rejects_nonzero_presize_when_main_arena_is_not_registered() {
        let mut backend = PlatinumHeapSystem::new(64).expect("backend");
        backend
            .add_arena(ArenaId::new(0), 16 * 1024)
            .expect("backend arena");
        backend
            .create_root_heap(HeapId::new(1), ArenaId::new(0), 16 * 1024)
            .expect("root heap");
        let layout =
            PlatinumHeapInitLayout::calculate_for_pointer_size(1, 30, 8, 4).expect("table layout");
        let tables =
            PlatinumHeapTableState::initialize(layout, &[HeapId::new(1)]).expect("root tables");

        assert_eq!(
            PlatinumHeapRuntime::new(backend, tables).unwrap_err(),
            PlatinumHeapRuntimeError::OsArena(OsArenaError::UnknownArena(OsArenaId::Main))
        );
    }

    #[test]
    fn reports_main_arena_exhaustion_for_presize_without_creating_a_runtime() {
        let mut backend = PlatinumHeapSystem::new(64).expect("backend");
        backend
            .add_arena(ArenaId::new(0), 16 * 1024)
            .expect("backend arena");
        backend
            .create_root_heap(HeapId::new(1), ArenaId::new(0), 16 * 1024)
            .expect("root heap");
        let layout = PlatinumHeapInitLayout::calculate_for_pointer_size(1, 30, 257, 4)
            .expect("table layout");
        let tables =
            PlatinumHeapTableState::initialize(layout, &[HeapId::new(1)]).expect("root tables");

        let mut os_arenas = OsArenaManager::new();
        os_arenas
            .add_arena(OsArenaId::Main, 256, 256)
            .expect("Main arena");
        assert_eq!(
            PlatinumHeapRuntime::new_with_os_arenas(backend, tables, os_arenas).unwrap_err(),
            PlatinumHeapRuntimeError::OsArena(OsArenaError::OutOfMemory {
                arena: OsArenaId::Main,
                side: crate::os_arena::OsArenaSide::Low,
                requested: 260,
                free_bytes: 256,
            })
        );
    }

    #[test]
    fn runtime_uses_a_mainex_backed_root_heap_and_main_metadata_region() {
        let mut os_arenas = OsArenaManager::new();
        os_arenas
            .add_arena(OsArenaId::Main, 8192, 256)
            .expect("Main arena");
        os_arenas
            .add_arena(OsArenaId::MainEx, 2048, 256)
            .expect("MainEx arena");
        let root_reservation = os_arenas
            .allocate_high(OsArenaId::MainEx, 1024, 64)
            .expect("MainEx root heap storage");
        let observer = os_arenas
            .memory_view(root_reservation)
            .expect("observe root heap backing");

        let mut backend = PlatinumHeapSystem::new(16).expect("backend");
        backend
            .add_arena_from_os_reservation(ArenaId::new(0), &os_arenas, root_reservation)
            .expect("register shared MainEx backing");
        backend
            .create_root_heap(HeapId::new(10), ArenaId::new(0), 1024)
            .expect("root heap on MainEx");
        let layout = PlatinumHeapInitLayout::calculate_for_pointer_size(1, 30, 257, 4)
            .expect("table layout");
        let tables =
            PlatinumHeapTableState::initialize(layout, &[HeapId::new(10)]).expect("root tables");

        let mut runtime = PlatinumHeapRuntime::new_with_os_arenas(backend, tables, os_arenas)
            .expect("runtime with external root heap");
        let pre_size = runtime.pre_size_reservation().expect("preSize reservation");
        let metadata = runtime
            .metadata_reservation()
            .expect("metadata reservation");
        assert_eq!(pre_size.arena(), OsArenaId::Main);
        assert_eq!(pre_size.size(), 260);
        assert_eq!(metadata.arena(), OsArenaId::Main);
        assert_eq!(
            runtime
                .os_arena_stats(OsArenaId::MainEx)
                .expect("MainEx stats")
                .high_allocation_count(),
            1
        );

        let allocation = runtime.allocate(0, 32).expect("root payload");
        runtime
            .with_payload_bytes_mut(allocation, |bytes| {
                bytes.copy_from_slice(b"Runtime and OS share these bytes");
            })
            .expect("write through runtime");
        let copied = observer
            .with_bytes(|bytes| {
                bytes[allocation.payload_offset_in_arena()
                    ..allocation.payload_offset_in_arena() + allocation.size()]
                    .to_vec()
            })
            .expect("inspect MainEx backing");
        assert_eq!(copied, b"Runtime and OS share these bytes");
        let round_trip = runtime
            .with_payload_bytes(allocation, <[u8]>::to_vec)
            .expect("read through runtime");
        assert_eq!(round_trip, copied);
        runtime
            .clear(allocation)
            .expect("clear payload in OS-backed root heap");
        let cleared = runtime
            .with_payload_bytes(allocation, <[u8]>::to_vec)
            .expect("read cleared payload");
        assert_eq!(cleared, [0; 32]);
        runtime
            .verify_init_block()
            .expect("Main metadata still valid");
        runtime.free(allocation).expect("free root payload");
    }

    #[test]
    fn initializes_root_templates_in_heap_init_system_order() {
        let mut os_arenas = OsArenaManager::new();
        os_arenas
            .add_arena(OsArenaId::Main, 8192, 256)
            .expect("Main arena");
        os_arenas
            .add_arena(OsArenaId::MainEx, 2048, 256)
            .expect("MainEx arena");

        let templates = [
            PlatinumHeapRootTemplate::new(OsArenaId::Main, 256),
            PlatinumHeapRootTemplate::new(OsArenaId::MainEx, 512),
            PlatinumHeapRootTemplate::new(OsArenaId::Main, 128),
        ];
        let mut runtime =
            PlatinumHeapRuntime::initialize_from_templates(os_arenas, &templates, 40, 257)
                .expect("initialize from root templates");

        let pre_size = runtime.pre_size_reservation().expect("preSize");
        let metadata = runtime.metadata_reservation().expect("metadata");
        let roots = runtime.root_heap_reservations();
        assert_eq!(pre_size.arena(), OsArenaId::Main);
        assert_eq!(pre_size.offset(), 0);
        assert_eq!(pre_size.size(), 260);
        assert_eq!(metadata.arena(), OsArenaId::Main);
        assert_eq!(metadata.side(), crate::os_arena::OsArenaSide::Low);
        assert!(metadata.offset() >= pre_size.offset() + pre_size.size());
        assert_eq!(roots.len(), 3);

        assert_eq!(roots[0].logical_heap_id(), 0);
        assert_eq!(roots[0].backend_heap_id(), HeapId::new(253));
        assert_eq!(roots[0].reservation().arena(), OsArenaId::Main);
        assert_eq!(
            roots[0].reservation().side(),
            crate::os_arena::OsArenaSide::Low
        );
        assert!(roots[0].reservation().offset() >= metadata.offset() + metadata.size());

        assert_eq!(roots[1].logical_heap_id(), 1);
        assert_eq!(roots[1].backend_heap_id(), HeapId::new(254));
        assert_eq!(roots[1].reservation().arena(), OsArenaId::MainEx);
        assert_eq!(
            roots[1].reservation().side(),
            crate::os_arena::OsArenaSide::High
        );
        assert_eq!(
            roots[1].reservation().offset() + roots[1].reservation().size(),
            2048
        );

        assert_eq!(roots[2].logical_heap_id(), 2);
        assert_eq!(roots[2].reservation().arena(), OsArenaId::Main);
        assert_eq!(
            roots[2].reservation().offset(),
            roots[0].reservation().offset() + roots[0].reservation().size()
        );

        assert_eq!(runtime.tables().resolve(0).unwrap(), HeapId::new(253));
        assert_eq!(runtime.tables().resolve(1).unwrap(), HeapId::new(254));
        assert_eq!(runtime.tables().resolve(2).unwrap(), HeapId::new(255));
        assert_eq!(runtime.init_block().heap_index(0).unwrap(), 0);
        assert_eq!(runtime.init_block().heap_index(1).unwrap(), 1);
        runtime.verify_init_block().expect("C verifier");

        let expected_payload = b"MainEx root heap is live here";
        let allocation = runtime
            .allocate(1, expected_payload.len())
            .expect("allocate in MainEx root");
        runtime
            .with_payload_bytes_mut(allocation, |bytes| {
                bytes.copy_from_slice(expected_payload);
            })
            .expect("write MainEx root payload");
        assert_eq!(
            runtime
                .with_payload_bytes(allocation, <[u8]>::to_vec)
                .expect("read MainEx root payload")
                .as_slice(),
            expected_payload
        );
        runtime.free(allocation).expect("free root allocation");
    }

    #[test]
    fn template_bootstrap_rejects_a_missing_mainex_arena() {
        let mut os_arenas = OsArenaManager::new();
        os_arenas
            .add_arena(OsArenaId::Main, 4096, 256)
            .expect("Main arena");
        let templates = [PlatinumHeapRootTemplate::new(OsArenaId::MainEx, 128)];

        assert_eq!(
            PlatinumHeapRuntime::initialize_from_templates(os_arenas, &templates, 32, 0)
                .unwrap_err(),
            PlatinumHeapRuntimeError::OsArena(OsArenaError::UnknownArena(OsArenaId::MainEx))
        );
    }

    #[test]
    fn separates_logical_heap_ids_from_backend_handles() {
        let mut runtime = runtime_with_root(30);
        runtime
            .create_dynamic_heap(7, 0, HeapId::new(2), 512)
            .unwrap();
        let allocation = runtime.allocate(7, 24).unwrap();

        assert_eq!(allocation.logical_heap_id(), 7);
        assert_eq!(runtime.allocation_count(7), Ok(1));
        assert_eq!(runtime.init_block().heap_index(7), Ok(1));
        assert_eq!(runtime.init_block().allocation_count(7), Ok(1));
        runtime
            .verify_init_block()
            .expect("C verifier sees synchronized block");
        runtime
            .with_payload_bytes_mut(allocation, |bytes| {
                bytes.copy_from_slice(b"Arkeon Runtime Heap!!!!!");
            })
            .unwrap();
        let payload = runtime
            .with_payload_bytes(allocation, <[u8]>::to_vec)
            .unwrap();
        assert_eq!(payload, b"Arkeon Runtime Heap!!!!!");
        assert_eq!(
            runtime.destroy_dynamic_heap(7),
            Err(PlatinumHeapTableError::HeapHasAllocations {
                heap_id: 7,
                allocations: 1
            }
            .into())
        );

        runtime.free(allocation).unwrap();
        assert_eq!(runtime.allocation_count(7), Ok(0));
        assert_eq!(runtime.init_block().allocation_count(7), Ok(0));
        assert_eq!(runtime.total_free_size(7), Ok(512));
        runtime.destroy_dynamic_heap(7).unwrap();
        assert_eq!(
            runtime.init_block().heap_index(7),
            Ok(runtime.init_block().layout().unallocated_heap_index())
        );
        runtime
            .verify_init_block()
            .expect("C verifier sees final state");
        assert_eq!(
            runtime.tables().resolve(7),
            Err(PlatinumHeapTableError::HeapNotAllocated(7))
        );
    }

    #[test]
    fn rejects_free_with_a_forged_logical_id() {
        let mut runtime = runtime_with_root(30);
        runtime
            .create_dynamic_heap(7, 0, HeapId::new(2), 512)
            .unwrap();
        let allocation = runtime.allocate(7, 16).unwrap();
        let forged = super::PlatinumHeapRuntimeAllocation {
            logical_heap_id: 8,
            ..allocation
        };

        assert!(matches!(
            runtime.free(forged),
            Err(PlatinumHeapRuntimeError::Table(
                PlatinumHeapTableError::HeapNotAllocated(8)
            ))
        ));
        assert_eq!(runtime.allocation_count(7), Ok(1));
        runtime.free(allocation).unwrap();
    }

    #[test]
    fn removes_nested_dynamic_heaps_from_leaf_to_root() {
        let mut runtime = runtime_with_root(30);
        runtime
            .create_dynamic_heap(7, 0, HeapId::new(2), 1024)
            .unwrap();
        runtime
            .create_dynamic_heap(8, 7, HeapId::new(3), 256)
            .unwrap();
        assert_eq!(
            runtime.destroy_dynamic_heap(7),
            Err(PlatinumHeapTableError::HeapHasChildren(HeapId::new(2)).into())
        );
        runtime.destroy_dynamic_heap(8).unwrap();
        runtime.destroy_dynamic_heap(7).unwrap();
    }

    #[test]
    fn failed_table_registration_rolls_back_backend_child_heap() {
        let mut runtime = runtime_with_root(30);
        for logical_id in 1..=24_u16 {
            runtime
                .create_dynamic_heap(logical_id, 0, HeapId::new(logical_id + 1), 64)
                .unwrap();
        }

        assert_eq!(
            runtime.create_dynamic_heap(25, 0, HeapId::new(26), 64),
            Err(PlatinumHeapTableError::DynamicHeapTableFull.into())
        );
        runtime.destroy_dynamic_heap(1).unwrap();
        runtime
            .create_dynamic_heap(25, 0, HeapId::new(26), 64)
            .unwrap();
    }

    #[test]
    fn rejects_logical_ids_that_do_not_fit_the_game_header() {
        let mut runtime = runtime_with_root(300);
        assert_eq!(
            runtime.allocate(299, 16),
            Err(PlatinumHeapRuntimeError::LogicalHeapIdOutOfRange(299))
        );
        assert_eq!(
            runtime.total_free_size(299),
            Err(PlatinumHeapRuntimeError::LogicalHeapIdOutOfRange(299))
        );
    }

    #[test]
    fn high_end_allocation_keeps_the_logical_id_in_the_header() {
        let mut runtime = runtime_with_root(30);
        let allocation = runtime.allocate_at_end(0, 32).unwrap();
        assert_eq!(allocation.logical_heap_id(), 0);
        assert_eq!(
            allocation.payload_offset_in_arena() + allocation.size(),
            16 * 1024
        );
        runtime.free(allocation).unwrap();
    }
}
