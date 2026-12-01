//! Physical, aligned representation of the five contiguous Platinum heap-init arrays.
//!
//! The block uses the current process pointer ABI, independently of the pointer width
//! used by the logical planning table. Its pointer arrays are initialized to C null
//! pointers; opaque host heap IDs are never written into native pointer slots. It is
//! still a bookkeeping image, not a set of live NitroSystem heap handles.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::mem::size_of;

use crate::aligned_storage::AlignedStorage;
use crate::os_arena::{OsArenaError, OsArenaMemory};
use crate::platinum_heap_init::{PlatinumHeapInitError, PlatinumHeapInitLayout};
use crate::platinum_heap_table::PlatinumHeapTableState;

/// Errors raised while reserving or accessing the physical heap-init block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatinumHeapInitBlockError {
    /// Layout planning failed.
    Layout(PlatinumHeapInitError),
    /// The layout was calculated for a different native pointer width.
    NativePointerWidthMismatch {
        /// Pointer width recorded in the supplied layout.
        layout_pointer_size: usize,
        /// Pointer width of the current process.
        native_pointer_size: usize,
    },
    /// Aligned storage could not be reserved.
    StorageAllocationFailed {
        /// Number of bytes requested.
        size: usize,
        /// Required base alignment.
        alignment: usize,
    },
    /// The provided OS arena reservation has the wrong size.
    StorageSizeMismatch {
        /// Number of bytes supplied by the reservation.
        actual: usize,
        /// Number of bytes required by the planned layout.
        expected: usize,
    },
    /// The provided OS arena reservation is not aligned for the native pointer ABI.
    StorageAlignmentMismatch {
        /// Alignment guaranteed by the reservation.
        actual: usize,
        /// Required alignment for the physical block.
        required: usize,
    },
    /// The OS arena backing could not be accessed.
    OsArena(OsArenaError),
    /// The C initializer rejected dimensions or storage.
    CInitializationFailed(i32),
    /// The C initializer produced a size different from the Rust planner.
    CLayoutSizeMismatch {
        /// Size measured by C.
        c_size: usize,
        /// Size calculated by Rust.
        rust_size: usize,
    },
    /// Table dimensions do not match this block.
    TableLayoutMismatch,
    /// A logical heap ID is outside the table.
    InvalidLogicalHeapId(u16),
    /// An allocation counter would overflow.
    AllocationCountOverflow(u16),
    /// An allocation counter would underflow.
    AllocationCountUnderflow(u16),
    /// The C verifier found pointer or logical-array contents inconsistent.
    CVerificationFailed(i32),
}

impl Display for PlatinumHeapInitBlockError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Layout(error) => Display::fmt(error, formatter),
            Self::NativePointerWidthMismatch {
                layout_pointer_size,
                native_pointer_size,
            } => write!(
                formatter,
                "layout uses {layout_pointer_size}-byte pointers; process uses {native_pointer_size}"
            ),
            Self::StorageAllocationFailed { size, alignment } => write!(
                formatter,
                "could not allocate {size} bytes aligned to {alignment}"
            ),
            Self::StorageSizeMismatch { actual, expected } => {
                write!(
                    formatter,
                    "OS arena reservation has {actual} bytes; metadata block requires {expected}"
                )
            }
            Self::StorageAlignmentMismatch { actual, required } => {
                write!(
                    formatter,
                    "OS arena reservation guarantees {actual}-byte alignment; metadata block requires {required}"
                )
            }
            Self::OsArena(error) => Display::fmt(error, formatter),
            Self::CInitializationFailed(status) => {
                write!(formatter, "C heap-init block initializer returned {status}")
            }
            Self::CLayoutSizeMismatch { c_size, rust_size } => {
                write!(
                    formatter,
                    "C measured {c_size} bytes, Rust planned {rust_size}"
                )
            }
            Self::TableLayoutMismatch => {
                formatter.write_str("heap table dimensions do not match the physical block")
            }
            Self::InvalidLogicalHeapId(id) => {
                write!(
                    formatter,
                    "logical heap ID {id} is outside the physical block"
                )
            }
            Self::AllocationCountOverflow(id) => {
                write!(formatter, "allocation counter for heap {id} would overflow")
            }
            Self::AllocationCountUnderflow(id) => {
                write!(
                    formatter,
                    "allocation counter for heap {id} is already zero"
                )
            }
            Self::CVerificationFailed(status) => {
                write!(formatter, "C heap-init block verifier returned {status}")
            }
        }
    }
}

impl Error for PlatinumHeapInitBlockError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Layout(error) => Some(error),
            Self::OsArena(error) => Some(error),
            _ => None,
        }
    }
}

impl From<PlatinumHeapInitError> for PlatinumHeapInitBlockError {
    fn from(value: PlatinumHeapInitError) -> Self {
        Self::Layout(value)
    }
}
impl From<OsArenaError> for PlatinumHeapInitBlockError {
    fn from(value: OsArenaError) -> Self {
        Self::OsArena(value)
    }
}

#[derive(Debug)]
enum PlatinumHeapInitBlockStorage {
    Owned(AlignedStorage),
    OsArena(OsArenaMemory),
}

impl PlatinumHeapInitBlockStorage {
    fn with_bytes<R>(&self, operation: impl FnOnce(&[u8]) -> R) -> Result<R, OsArenaError> {
        match self {
            Self::Owned(storage) => Ok(operation(storage.as_slice())),
            Self::OsArena(memory) => memory.with_bytes(operation),
        }
    }

    fn with_bytes_mut<R>(
        &mut self,
        operation: impl FnOnce(&mut [u8]) -> R,
    ) -> Result<R, OsArenaError> {
        match self {
            Self::Owned(storage) => Ok(operation(storage.as_mut_slice())),
            Self::OsArena(memory) => memory.with_bytes_mut(operation),
        }
    }
}

/// Owns one contiguous, pointer-aligned block containing the five heap-init arrays.
#[derive(Debug)]
pub struct PlatinumHeapInitBlock {
    layout: PlatinumHeapInitLayout,
    storage: PlatinumHeapInitBlockStorage,
    metadata_size: usize,
    base_alignment: usize,
}

impl PlatinumHeapInitBlock {
    /// Plans and initializes a block for the current process pointer ABI.
    ///
    /// The separate pre-size reservation used by Platinum is recorded in the
    /// layout but is not included in this five-array block.
    pub fn new(
        template_count: u32,
        total_heap_count: u32,
        pre_size: u32,
    ) -> Result<Self, PlatinumHeapInitBlockError> {
        let layout = PlatinumHeapInitLayout::calculate(template_count, total_heap_count, pre_size)?;
        Self::from_layout(layout)
    }

    /// Builds a block using this process's pointer ABI and copies logical fields.
    ///
    /// The table may have been planned for a 32-bit or 64-bit ABI. Only dimensions,
    /// indices and counts cross this boundary; pointer slots remain null because
    /// host HeapId values are not NNS heap handles or native addresses.
    pub fn from_tables(
        tables: &PlatinumHeapTableState,
    ) -> Result<Self, PlatinumHeapInitBlockError> {
        let native_layout = Self::native_layout_for_tables(tables)?;
        let mut block = Self::from_layout(native_layout)?;
        block.sync_from_tables(tables)?;
        Ok(block)
    }

    /// Calculates the physical layout for the current process pointer ABI.
    pub fn native_layout_for_tables(
        tables: &PlatinumHeapTableState,
    ) -> Result<PlatinumHeapInitLayout, PlatinumHeapInitBlockError> {
        let table_layout = tables.layout();
        Ok(PlatinumHeapInitLayout::calculate(
            u32::from(table_layout.template_count()),
            u32::from(table_layout.logical_heap_count()),
            table_layout.pre_size_requested(),
        )?)
    }

    /// Builds the five-array block directly inside a live OS arena reservation.
    ///
    /// The reservation remains leased by this block until it is dropped, so the
    /// OS arena cannot release or reuse these bytes while the C verifier accesses them.
    pub(crate) fn from_tables_in_os_arena(
        tables: &PlatinumHeapTableState,
        memory: OsArenaMemory,
    ) -> Result<Self, PlatinumHeapInitBlockError> {
        let layout = Self::native_layout_for_tables(tables)?;
        let mut block = Self::from_os_arena_memory(layout, memory)?;
        block.sync_from_tables(tables)?;
        Ok(block)
    }

    /// Returns the checked layout represented by this block.
    #[must_use]
    pub const fn layout(&self) -> PlatinumHeapInitLayout {
        self.layout
    }

    /// Returns the number of bytes in the contiguous metadata block.
    #[must_use]
    pub const fn metadata_size(&self) -> usize {
        self.metadata_size
    }

    /// Returns the physical base alignment of the block.
    #[must_use]
    pub const fn base_alignment(&self) -> usize {
        self.base_alignment
    }

    /// Returns whether the five arrays live inside an OS arena reservation.
    #[must_use]
    pub const fn is_os_arena_backed(&self) -> bool {
        matches!(&self.storage, PlatinumHeapInitBlockStorage::OsArena(_))
    }

    /// Returns the allocation counter for one logical heap ID.
    pub fn allocation_count(
        &self,
        logical_heap_id: u16,
    ) -> Result<u16, PlatinumHeapInitBlockError> {
        let index = self.logical_index(logical_heap_id)?;
        let offset = self.layout.allocation_counts().offset() as usize + index * size_of::<u16>();
        Ok(self.storage.with_bytes(|storage| {
            let bytes = &storage[offset..offset + size_of::<u16>()];
            u16::from_ne_bytes([bytes[0], bytes[1]])
        })?)
    }

    /// Returns the mapped slot or the unallocated sentinel for one logical ID.
    pub fn heap_index(&self, logical_heap_id: u16) -> Result<u8, PlatinumHeapInitBlockError> {
        let index = self.logical_index(logical_heap_id)?;
        let offset = self.layout.heap_indices().offset() as usize + index;
        Ok(self.storage.with_bytes(|storage| storage[offset])?)
    }

    /// Increments the physical allocation counter for a logical heap ID.
    pub fn record_allocation(
        &mut self,
        logical_heap_id: u16,
    ) -> Result<u16, PlatinumHeapInitBlockError> {
        let count = self.allocation_count(logical_heap_id)?;
        let next =
            count
                .checked_add(1)
                .ok_or(PlatinumHeapInitBlockError::AllocationCountOverflow(
                    logical_heap_id,
                ))?;
        self.write_allocation_count(logical_heap_id, next)?;
        Ok(next)
    }

    /// Decrements the physical allocation counter for a logical heap ID.
    pub fn record_free(&mut self, logical_heap_id: u16) -> Result<u16, PlatinumHeapInitBlockError> {
        let count = self.allocation_count(logical_heap_id)?;
        let next =
            count
                .checked_sub(1)
                .ok_or(PlatinumHeapInitBlockError::AllocationCountUnderflow(
                    logical_heap_id,
                ))?;
        self.write_allocation_count(logical_heap_id, next)?;
        Ok(next)
    }

    /// Copies logical indices and live-allocation counts from the typed table state.
    ///
    /// A 32-bit logical planning layout may feed a 64-bit host block (or vice versa),
    /// provided the logical dimensions and pre-size contract are identical.
    pub fn sync_from_tables(
        &mut self,
        tables: &PlatinumHeapTableState,
    ) -> Result<(), PlatinumHeapInitBlockError> {
        if !self.matches_table_dimensions(tables) {
            return Err(PlatinumHeapInitBlockError::TableLayoutMismatch);
        }

        for logical_id in 0..self.layout.logical_heap_count() {
            self.write_allocation_count(
                logical_id,
                tables.allocation_counts()[usize::from(logical_id)],
            )?;
            self.write_heap_index(logical_id, tables.heap_indices()[usize::from(logical_id)])?;
        }
        Ok(())
    }

    /// Asks the C side to inspect this exact block against the supplied logical tables.
    ///
    /// The C verifier also confirms that all native pointer slots are still null.
    pub fn verify_against_tables(
        &self,
        tables: &PlatinumHeapTableState,
    ) -> Result<(), PlatinumHeapInitBlockError> {
        if !self.matches_table_dimensions(tables) {
            return Err(PlatinumHeapInitBlockError::TableLayoutMismatch);
        }

        let status = self.storage.with_bytes(|storage| {
            ffi::verify(
                storage.as_ptr(),
                storage.len(),
                u32::from(self.layout.template_count()),
                u32::from(self.layout.logical_heap_count()),
                tables.allocation_counts(),
                tables.heap_indices(),
            )
        })?;
        if status == 0 {
            Ok(())
        } else {
            Err(PlatinumHeapInitBlockError::CVerificationFailed(status))
        }
    }

    fn from_layout(layout: PlatinumHeapInitLayout) -> Result<Self, PlatinumHeapInitBlockError> {
        let native_pointer_size = size_of::<*const ()>();
        if usize::from(layout.pointer_size()) != native_pointer_size {
            return Err(PlatinumHeapInitBlockError::NativePointerWidthMismatch {
                layout_pointer_size: usize::from(layout.pointer_size()),
                native_pointer_size,
            });
        }

        let size = layout.metadata_size() as usize;
        let alignment = usize::from(layout.required_base_alignment());
        let mut storage = AlignedStorage::try_new(size, alignment)
            .ok_or(PlatinumHeapInitBlockError::StorageAllocationFailed { size, alignment })?;
        let mut c_size = 0_usize;
        let status = ffi::initialize(
            storage.as_mut_ptr(),
            storage.capacity(),
            u32::from(layout.template_count()),
            u32::from(layout.logical_heap_count()),
            &mut c_size,
        );
        if status != 0 {
            return Err(PlatinumHeapInitBlockError::CInitializationFailed(status));
        }
        if c_size != size {
            return Err(PlatinumHeapInitBlockError::CLayoutSizeMismatch {
                c_size,
                rust_size: size,
            });
        }

        Ok(Self {
            layout,
            storage: PlatinumHeapInitBlockStorage::Owned(storage),
            metadata_size: size,
            base_alignment: alignment,
        })
    }

    fn from_os_arena_memory(
        layout: PlatinumHeapInitLayout,
        memory: OsArenaMemory,
    ) -> Result<Self, PlatinumHeapInitBlockError> {
        let native_pointer_size = size_of::<*const ()>();
        if usize::from(layout.pointer_size()) != native_pointer_size {
            return Err(PlatinumHeapInitBlockError::NativePointerWidthMismatch {
                layout_pointer_size: usize::from(layout.pointer_size()),
                native_pointer_size,
            });
        }

        let size = layout.metadata_size() as usize;
        let alignment = usize::from(layout.required_base_alignment());
        if memory.size() != size {
            return Err(PlatinumHeapInitBlockError::StorageSizeMismatch {
                actual: memory.size(),
                expected: size,
            });
        }
        if memory.alignment() < alignment {
            return Err(PlatinumHeapInitBlockError::StorageAlignmentMismatch {
                actual: memory.alignment(),
                required: alignment,
            });
        }

        let (status, c_size) = memory.with_bytes_mut(|bytes| {
            let mut measured = 0_usize;
            let status = ffi::initialize(
                bytes.as_mut_ptr(),
                bytes.len(),
                u32::from(layout.template_count()),
                u32::from(layout.logical_heap_count()),
                &mut measured,
            );
            (status, measured)
        })?;
        if status != 0 {
            return Err(PlatinumHeapInitBlockError::CInitializationFailed(status));
        }
        if c_size != size {
            return Err(PlatinumHeapInitBlockError::CLayoutSizeMismatch {
                c_size,
                rust_size: size,
            });
        }

        Ok(Self {
            layout,
            storage: PlatinumHeapInitBlockStorage::OsArena(memory),
            metadata_size: size,
            base_alignment: alignment,
        })
    }

    fn matches_table_dimensions(&self, tables: &PlatinumHeapTableState) -> bool {
        let table_layout = tables.layout();
        table_layout.template_count() == self.layout.template_count()
            && table_layout.logical_heap_count() == self.layout.logical_heap_count()
            && table_layout.usable_heap_slots() == self.layout.usable_heap_slots()
            && table_layout.unallocated_heap_index() == self.layout.unallocated_heap_index()
            && table_layout.pre_size_requested() == self.layout.pre_size_requested()
            && tables.heap_indices().len() == usize::from(self.layout.logical_heap_count())
            && tables.allocation_counts().len() == usize::from(self.layout.logical_heap_count())
    }

    fn logical_index(&self, logical_heap_id: u16) -> Result<usize, PlatinumHeapInitBlockError> {
        let index = usize::from(logical_heap_id);
        if index >= usize::from(self.layout.logical_heap_count()) {
            return Err(PlatinumHeapInitBlockError::InvalidLogicalHeapId(
                logical_heap_id,
            ));
        }
        Ok(index)
    }

    fn write_allocation_count(
        &mut self,
        logical_heap_id: u16,
        count: u16,
    ) -> Result<(), PlatinumHeapInitBlockError> {
        let index = self.logical_index(logical_heap_id)?;
        let offset = self.layout.allocation_counts().offset() as usize + index * size_of::<u16>();
        self.storage.with_bytes_mut(|storage| {
            storage[offset..offset + size_of::<u16>()]
                .copy_from_slice(&count.to_ne_bytes());
        })?;
        Ok(())
    }

    fn write_heap_index(
        &mut self,
        logical_heap_id: u16,
        heap_index: u8,
    ) -> Result<(), PlatinumHeapInitBlockError> {
        let index = self.logical_index(logical_heap_id)?;
        if heap_index > self.layout.unallocated_heap_index() {
            return Err(PlatinumHeapInitBlockError::TableLayoutMismatch);
        }
        let offset = self.layout.heap_indices().offset() as usize + index;
        self.storage.with_bytes_mut(|storage| {
            storage[offset] = heap_index;
        })?;
        Ok(())
    }
}

#[allow(unsafe_code)]
mod ffi {
    unsafe extern "C" {
        fn arkeon_platinum_heap_init_block_initialize(
            base: *mut u8,
            capacity: usize,
            template_count: u32,
            total_heap_count: u32,
            metadata_size_out: *mut usize,
        ) -> i32;
        fn arkeon_platinum_heap_init_block_verify(
            base: *const u8,
            capacity: usize,
            template_count: u32,
            total_heap_count: u32,
            expected_counts: *const u16,
            expected_indices: *const u8,
        ) -> i32;
    }

    pub(super) fn initialize(
        base: *mut u8,
        capacity: usize,
        template_count: u32,
        total_heap_count: u32,
        metadata_size: &mut usize,
    ) -> i32 {
        // SAFETY: base addresses an exclusively borrowed aligned allocation of
        // capacity bytes. C validates dimensions before writing; metadata_size
        // is a valid exclusive output pointer.
        unsafe {
            arkeon_platinum_heap_init_block_initialize(
                base,
                capacity,
                template_count,
                total_heap_count,
                std::ptr::from_mut(metadata_size),
            )
        }
    }

    pub(super) fn verify(
        base: *const u8,
        capacity: usize,
        template_count: u32,
        total_heap_count: u32,
        expected_counts: &[u16],
        expected_indices: &[u8],
    ) -> i32 {
        // SAFETY: base references the live block during the call and the
        // expected slices have the exact logical-table length passed to C.
        unsafe {
            arkeon_platinum_heap_init_block_verify(
                base,
                capacity,
                template_count,
                total_heap_count,
                expected_counts.as_ptr(),
                expected_indices.as_ptr(),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use std::mem::size_of;

    use super::{PlatinumHeapInitBlock, PlatinumHeapInitBlockError};
    use crate::memory::HeapId;
    use crate::platinum_heap_init::PlatinumHeapInitLayout;
    use crate::platinum_heap_table::PlatinumHeapTableState;

    fn table() -> PlatinumHeapTableState {
        let layout = PlatinumHeapInitLayout::calculate(2, 30, 0).expect("layout");
        PlatinumHeapTableState::initialize(layout, &[HeapId::new(1), HeapId::new(2)])
            .expect("root table")
    }

    #[test]
    fn allocates_one_aligned_contiguous_block_and_c_initializes_all_arrays() {
        let state = table();
        let block = PlatinumHeapInitBlock::from_tables(&state).expect("physical block");
        let layout = block.layout();

        assert_eq!(block.metadata_size(), layout.metadata_size() as usize);
        assert!(block.base_alignment() >= usize::from(layout.required_base_alignment()));
        assert_eq!(block.heap_index(0), Ok(0));
        assert_eq!(block.heap_index(1), Ok(1));
        assert_eq!(
            block.heap_index(u16::from(layout.usable_heap_slots())),
            Ok(layout.unallocated_heap_index())
        );
        assert_eq!(block.allocation_count(0), Ok(0));
        block
            .verify_against_tables(&state)
            .expect("C sees same block");
    }

    #[test]
    fn synchronizes_dynamic_heap_indices_and_counters_without_serializing_fake_pointers() {
        let mut state = table();
        state.record_allocation(0).unwrap();
        state.record_allocation(0).unwrap();
        state
            .register_dynamic_heap(7, 0, HeapId::new(40), 512)
            .unwrap();
        state.record_allocation(7).unwrap();

        let block = PlatinumHeapInitBlock::from_tables(&state).expect("block");
        assert_eq!(block.heap_index(7), Ok(2));
        assert_eq!(block.allocation_count(0), Ok(2));
        assert_eq!(block.allocation_count(7), Ok(1));
        block
            .verify_against_tables(&state)
            .expect("C confirms pointer slots null");
    }

    #[test]
    fn converts_a_32_bit_logical_plan_to_the_native_physical_pointer_layout() {
        let layout =
            PlatinumHeapInitLayout::calculate_for_pointer_size(2, 30, 0, 4).expect("32-bit plan");
        let state = PlatinumHeapTableState::initialize(layout, &[HeapId::new(1), HeapId::new(2)])
            .expect("logical table");

        let block = PlatinumHeapInitBlock::from_tables(&state).expect("native physical block");
        assert_eq!(
            block.layout().pointer_size(),
            u8::try_from(size_of::<*const ()>()).expect("native pointer size")
        );
        assert_eq!(block.heap_index(0), Ok(0));
        assert_eq!(block.heap_index(1), Ok(1));
        block
            .verify_against_tables(&state)
            .expect("C verifier accepts host-width block");
    }

    #[test]
    fn physical_counter_operations_are_checked() {
        let mut block = PlatinumHeapInitBlock::new(2, 30, 0).expect("block");
        assert_eq!(
            block.record_free(0),
            Err(PlatinumHeapInitBlockError::AllocationCountUnderflow(0))
        );
        assert_eq!(block.record_allocation(0), Ok(1));
        assert_eq!(block.record_free(0), Ok(0));
        assert_eq!(
            block.allocation_count(30),
            Err(PlatinumHeapInitBlockError::InvalidLogicalHeapId(30))
        );
    }

    #[test]
    fn rejects_a_layout_for_a_different_process_pointer_width() {
        let layout =
            PlatinumHeapInitLayout::calculate_for_pointer_size(2, 30, 0, 4).expect("32-bit layout");
        if size_of::<*const ()>() == 8 {
            assert!(matches!(
                PlatinumHeapInitBlock::from_layout(layout),
                Err(PlatinumHeapInitBlockError::NativePointerWidthMismatch {
                    layout_pointer_size: 4,
                    native_pointer_size: 8
                })
            ));
        }
    }
}
