//! C-compiler measurement of Platinum's five Heap_InitSystem arrays.
//!
//! The C fixture independently evaluates the pointer-width-dependent layout
//! equations from the pinned game source. It does not allocate native heaps or
//! claim that opaque Rust heap IDs are NNS heap handles.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use arkeon_ds_services::PlatinumHeapInitLayout;

/// Layout measurements produced by the C compiler for the current target ABI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumHeapInitAbiLayout {
    /// Number of usable handle slots, excluding the terminal sentinel handle.
    pub usable_heap_slots: u32,
    /// Number of logical heap IDs represented by the tables.
    pub logical_heap_count: u32,
    /// Width of a native C object pointer in bytes.
    pub pointer_size: usize,
    /// Base alignment needed to safely access every native pointer entry.
    pub required_base_alignment: usize,
    /// Offset of the heap-handle array.
    pub heap_handles_offset: usize,
    /// Byte size of the heap-handle array, including its terminal slot.
    pub heap_handles_bytes: usize,
    /// Offset of the parent-handle array.
    pub parent_heap_handles_offset: usize,
    /// Byte size of the parent-handle array.
    pub parent_heap_handles_bytes: usize,
    /// Offset of the child raw-pointer array.
    pub subheap_raw_pointers_offset: usize,
    /// Byte size of the child raw-pointer array.
    pub subheap_raw_pointers_bytes: usize,
    /// Offset of the live-allocation counter array.
    pub allocation_counts_offset: usize,
    /// Byte size of the live-allocation counter array.
    pub allocation_counts_bytes: usize,
    /// Offset of the logical-ID-to-slot index array.
    pub heap_indices_offset: usize,
    /// Byte size of the logical-ID-to-slot index array.
    pub heap_indices_bytes: usize,
    /// Total size of the five contiguous arrays, excluding the separate pre-size reservation.
    pub metadata_size: usize,
}

/// Errors returned by the C layout fixture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatinumHeapInitAbiError {
    /// The supplied dimensions cannot represent a safe sentinel-bearing table.
    InvalidDimensions,
    /// A C-side size calculation exceeded size_t.
    ArithmeticOverflow,
    /// The C fixture returned an undocumented status.
    UnexpectedStatus(i32),
}

impl Display for PlatinumHeapInitAbiError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDimensions => {
                formatter.write_str("Heap_InitSystem dimensions cannot hold the sentinel slot")
            }
            Self::ArithmeticOverflow => {
                formatter.write_str("C Heap_InitSystem layout calculation overflowed size_t")
            }
            Self::UnexpectedStatus(status) => {
                write!(
                    formatter,
                    "C Heap_InitSystem layout returned status {status}"
                )
            }
        }
    }
}

impl Error for PlatinumHeapInitAbiError {}

/// Calculates the five-array layout using the C compiler's native pointer ABI.
pub fn c_heap_init_abi_layout(
    template_count: u32,
    total_heap_count: u32,
) -> Result<PlatinumHeapInitAbiLayout, PlatinumHeapInitAbiError> {
    match ffi::layout(template_count, total_heap_count) {
        (0, layout) => Ok(layout),
        (-1, _) => Err(PlatinumHeapInitAbiError::InvalidDimensions),
        (-2, _) => Err(PlatinumHeapInitAbiError::ArithmeticOverflow),
        (status, _) => Err(PlatinumHeapInitAbiError::UnexpectedStatus(status)),
    }
}

/// Compares the C-measured arrays with the Rust planner for the same target width.
pub fn verify_rust_heap_init_layout(
    c_layout: PlatinumHeapInitAbiLayout,
    rust_layout: PlatinumHeapInitLayout,
) -> bool {
    c_layout.usable_heap_slots == u32::from(rust_layout.usable_heap_slots())
        && c_layout.logical_heap_count == u32::from(rust_layout.logical_heap_count())
        && c_layout.pointer_size == usize::from(rust_layout.pointer_size())
        && c_layout.required_base_alignment == usize::from(rust_layout.required_base_alignment())
        && c_layout.heap_handles_offset == rust_layout.heap_handles().offset() as usize
        && c_layout.heap_handles_bytes == rust_layout.heap_handles().byte_len() as usize
        && c_layout.parent_heap_handles_offset
            == rust_layout.parent_heap_handles().offset() as usize
        && c_layout.parent_heap_handles_bytes
            == rust_layout.parent_heap_handles().byte_len() as usize
        && c_layout.subheap_raw_pointers_offset
            == rust_layout.subheap_raw_pointers().offset() as usize
        && c_layout.subheap_raw_pointers_bytes
            == rust_layout.subheap_raw_pointers().byte_len() as usize
        && c_layout.allocation_counts_offset == rust_layout.allocation_counts().offset() as usize
        && c_layout.allocation_counts_bytes == rust_layout.allocation_counts().byte_len() as usize
        && c_layout.heap_indices_offset == rust_layout.heap_indices().offset() as usize
        && c_layout.heap_indices_bytes == rust_layout.heap_indices().byte_len() as usize
        && c_layout.metadata_size == rust_layout.metadata_size() as usize
}

#[repr(C)]
#[derive(Debug, Default)]
struct RawPlatinumHeapInitAbiLayout {
    usable_heap_slots: u32,
    logical_heap_count: u32,
    pointer_size: usize,
    required_base_alignment: usize,
    heap_handles_offset: usize,
    heap_handles_bytes: usize,
    parent_heap_handles_offset: usize,
    parent_heap_handles_bytes: usize,
    subheap_raw_pointers_offset: usize,
    subheap_raw_pointers_bytes: usize,
    allocation_counts_offset: usize,
    allocation_counts_bytes: usize,
    heap_indices_offset: usize,
    heap_indices_bytes: usize,
    metadata_size: usize,
}

impl From<RawPlatinumHeapInitAbiLayout> for PlatinumHeapInitAbiLayout {
    fn from(raw: RawPlatinumHeapInitAbiLayout) -> Self {
        Self {
            usable_heap_slots: raw.usable_heap_slots,
            logical_heap_count: raw.logical_heap_count,
            pointer_size: raw.pointer_size,
            required_base_alignment: raw.required_base_alignment,
            heap_handles_offset: raw.heap_handles_offset,
            heap_handles_bytes: raw.heap_handles_bytes,
            parent_heap_handles_offset: raw.parent_heap_handles_offset,
            parent_heap_handles_bytes: raw.parent_heap_handles_bytes,
            subheap_raw_pointers_offset: raw.subheap_raw_pointers_offset,
            subheap_raw_pointers_bytes: raw.subheap_raw_pointers_bytes,
            allocation_counts_offset: raw.allocation_counts_offset,
            allocation_counts_bytes: raw.allocation_counts_bytes,
            heap_indices_offset: raw.heap_indices_offset,
            heap_indices_bytes: raw.heap_indices_bytes,
            metadata_size: raw.metadata_size,
        }
    }
}

#[allow(unsafe_code)]
mod ffi {
    use super::RawPlatinumHeapInitAbiLayout;

    unsafe extern "C" {
        fn arkeon_platinum_heap_init_abi_layout(
            template_count: u32,
            total_heap_count: u32,
            layout: *mut RawPlatinumHeapInitAbiLayout,
        ) -> i32;
    }

    pub(super) fn layout(
        template_count: u32,
        total_heap_count: u32,
    ) -> (i32, super::PlatinumHeapInitAbiLayout) {
        let mut raw = RawPlatinumHeapInitAbiLayout::default();
        // SAFETY: the C fixture writes only the repr(C) output structure passed
        // here and does not retain the pointer. Inputs are plain u32 values.
        let status = unsafe {
            arkeon_platinum_heap_init_abi_layout(
                template_count,
                total_heap_count,
                std::ptr::from_mut(&mut raw),
            )
        };
        (status, raw.into())
    }
}

#[cfg(test)]
mod tests {
    use super::{PlatinumHeapInitAbiError, c_heap_init_abi_layout, verify_rust_heap_init_layout};
    use arkeon_ds_services::PlatinumHeapInitLayout;

    #[test]
    fn c_pointer_abi_matches_rust_heap_init_layout_on_this_target() {
        let c = c_heap_init_abi_layout(4, 64).expect("valid C layout");
        let rust = PlatinumHeapInitLayout::calculate_for_pointer_size(
            4,
            64,
            0,
            std::mem::size_of::<usize>(),
        )
        .expect("valid Rust layout");

        assert!(verify_rust_heap_init_layout(c, rust));
        assert_eq!(c.heap_handles_offset, 0);
        assert_eq!(
            c.heap_indices_offset + c.heap_indices_bytes,
            c.metadata_size
        );
    }

    #[test]
    fn c_layout_reports_current_pointer_size_and_alignment() {
        let layout = c_heap_init_abi_layout(4, 64).unwrap();
        assert_eq!(layout.pointer_size, std::mem::size_of::<*const ()>());
        assert_eq!(
            layout.required_base_alignment,
            std::mem::align_of::<*const ()>().max(4)
        );
    }

    #[test]
    fn c_layout_rejects_a_table_without_room_for_the_sentinel() {
        assert_eq!(
            c_heap_init_abi_layout(4, 0),
            Err(PlatinumHeapInitAbiError::InvalidDimensions)
        );
    }

    #[test]
    fn c_layout_rejects_heap_slot_indices_outside_u8() {
        assert_eq!(
            c_heap_init_abi_layout(232, 300),
            Err(PlatinumHeapInitAbiError::InvalidDimensions)
        );
    }

    #[test]
    fn c_layout_rejects_logical_count_outside_u16() {
        assert_eq!(
            c_heap_init_abi_layout(4, 65_536),
            Err(PlatinumHeapInitAbiError::InvalidDimensions)
        );
    }

    #[test]
    fn c_layout_detects_template_count_addition_overflow() {
        assert_eq!(
            c_heap_init_abi_layout(u32::MAX, 65_536),
            Err(PlatinumHeapInitAbiError::ArithmeticOverflow)
        );
    }
}
