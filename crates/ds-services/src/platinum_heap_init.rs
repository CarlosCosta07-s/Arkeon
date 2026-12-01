//! Checked layout model for Platinum's Heap_InitSystem bookkeeping block.
//!
//! This module calculates the five contiguous arrays described by the pinned
//! source. It does not allocate the block or create NitroSystem ExpHeap handles.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Number of extra heap slots reserved for dynamically created child heaps.
pub const PLATINUM_DYNAMIC_HEAP_RESERVE: u32 = 24;

/// Layout of one contiguous array inside the Heap_InitSystem bookkeeping block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumHeapArrayLayout {
    offset: u32,
    element_count: u32,
    element_size: u8,
    byte_len: u32,
}

impl PlatinumHeapArrayLayout {
    /// Returns the byte offset relative to the beginning of the bookkeeping block.
    #[must_use]
    pub const fn offset(self) -> u32 {
        self.offset
    }

    /// Returns the number of elements in the array.
    #[must_use]
    pub const fn element_count(self) -> u32 {
        self.element_count
    }

    /// Returns the size of each element in bytes.
    #[must_use]
    pub const fn element_size(self) -> u8 {
        self.element_size
    }

    /// Returns the complete array size in bytes.
    #[must_use]
    pub const fn byte_len(self) -> u32 {
        self.byte_len
    }
}

/// Checked description of the array block calculated by Platinum's Heap_InitSystem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumHeapInitLayout {
    template_count: u16,
    logical_heap_count: u16,
    usable_heap_slots: u8,
    unallocated_heap_index: u8,
    pre_size_requested: u32,
    pre_size_aligned: u32,
    pointer_size: u8,
    required_base_alignment: u8,
    heap_handles: PlatinumHeapArrayLayout,
    parent_heap_handles: PlatinumHeapArrayLayout,
    subheap_raw_pointers: PlatinumHeapArrayLayout,
    allocation_counts: PlatinumHeapArrayLayout,
    heap_indices: PlatinumHeapArrayLayout,
    metadata_size: u32,
}

impl PlatinumHeapInitLayout {
    /// Calculates the table layout using the native pointer width of this host.
    pub fn calculate(
        template_count: u32,
        total_heap_count: u32,
        pre_size: u32,
    ) -> Result<Self, PlatinumHeapInitError> {
        Self::calculate_for_pointer_size(
            template_count,
            total_heap_count,
            pre_size,
            std::mem::size_of::<usize>(),
        )
    }

    /// Calculates the table layout for a 32-bit or 64-bit pointer ABI.
    ///
    /// The source writes the unallocated sentinel into heap_indices at index
    /// usable_heap_slots. A valid index array must therefore contain at least
    /// usable_heap_slots + 1 elements; smaller configurations are rejected.
    pub fn calculate_for_pointer_size(
        template_count: u32,
        total_heap_count: u32,
        pre_size: u32,
        pointer_size: usize,
    ) -> Result<Self, PlatinumHeapInitError> {
        if pointer_size != 4 && pointer_size != 8 {
            return Err(PlatinumHeapInitError::InvalidPointerSize(pointer_size));
        }

        let usable_heap_slots = template_count
            .checked_add(PLATINUM_DYNAMIC_HEAP_RESERVE)
            .ok_or(PlatinumHeapInitError::ArithmeticOverflow)?;
        if usable_heap_slots > u32::from(u8::MAX) {
            return Err(PlatinumHeapInitError::HeapSlotIndexOutOfRange {
                usable_heap_slots,
            });
        }

        let logical_heap_count = total_heap_count.max(usable_heap_slots);
        if logical_heap_count > u32::from(u16::MAX) {
            return Err(PlatinumHeapInitError::LogicalHeapCountOutOfRange {
                logical_heap_count,
            });
        }
        if logical_heap_count <= usable_heap_slots {
            return Err(PlatinumHeapInitError::HeapIndexTableTooSmall {
                minimum: usable_heap_slots + 1,
                configured: logical_heap_count,
            });
        }

        let template_count = u16::try_from(template_count)
            .map_err(|_| PlatinumHeapInitError::ArithmeticOverflow)?;
        let logical_heap_count = u16::try_from(logical_heap_count)
            .map_err(|_| PlatinumHeapInitError::ArithmeticOverflow)?;
        let usable_heap_slots = u8::try_from(usable_heap_slots)
            .map_err(|_| PlatinumHeapInitError::ArithmeticOverflow)?;
        let pointer_width = u8::try_from(pointer_size)
            .map_err(|_| PlatinumHeapInitError::ArithmeticOverflow)?;
        let pre_size_aligned = align_pre_size(pre_size)?;

        let mut cursor = 0_u32;
        let heap_handles = append_array(
            &mut cursor,
            u32::from(usable_heap_slots) + 1,
            pointer_width,
        )?;
        let parent_heap_handles = append_array(
            &mut cursor,
            u32::from(usable_heap_slots),
            pointer_width,
        )?;
        let subheap_raw_pointers = append_array(
            &mut cursor,
            u32::from(usable_heap_slots),
            pointer_width,
        )?;
        let allocation_counts =
            append_array(&mut cursor, u32::from(logical_heap_count), 2)?;
        let heap_indices =
            append_array(&mut cursor, u32::from(logical_heap_count), 1)?;

        Ok(Self {
            template_count,
            logical_heap_count,
            usable_heap_slots,
            unallocated_heap_index: usable_heap_slots,
            pre_size_requested: pre_size,
            pre_size_aligned,
            pointer_size: pointer_width,
            required_base_alignment: pointer_width.max(4),
            heap_handles,
            parent_heap_handles,
            subheap_raw_pointers,
            allocation_counts,
            heap_indices,
            metadata_size: cursor,
        })
    }

    /// Returns the number of root heap templates supplied by the game.
    #[must_use]
    pub const fn template_count(self) -> u16 {
        self.template_count
    }

    /// Returns the number of logical heap IDs represented by the tables.
    #[must_use]
    pub const fn logical_heap_count(self) -> u16 {
        self.logical_heap_count
    }

    /// Returns the number of usable heap-handle slots.
    #[must_use]
    pub const fn usable_heap_slots(self) -> u8 {
        self.usable_heap_slots
    }

    /// Returns the sentinel index assigned to logical IDs without a heap.
    #[must_use]
    pub const fn unallocated_heap_index(self) -> u8 {
        self.unallocated_heap_index
    }

    /// Returns the pre-allocation size requested by the caller.
    #[must_use]
    pub const fn pre_size_requested(self) -> u32 {
        self.pre_size_requested
    }

    /// Returns the pre-allocation size rounded up to a multiple of four.
    #[must_use]
    pub const fn pre_size_aligned(self) -> u32 {
        self.pre_size_aligned
    }

    /// Returns the native pointer width used for handle and pointer arrays.
    #[must_use]
    pub const fn pointer_size(self) -> u8 {
        self.pointer_size
    }

    /// Returns the minimum physical base alignment required by these arrays.
    #[must_use]
    pub const fn required_base_alignment(self) -> u8 {
        self.required_base_alignment
    }

    /// Returns the heap-handle array layout, including its sentinel slot.
    #[must_use]
    pub const fn heap_handles(self) -> PlatinumHeapArrayLayout {
        self.heap_handles
    }

    /// Returns the parent-heap-handle array layout.
    #[must_use]
    pub const fn parent_heap_handles(self) -> PlatinumHeapArrayLayout {
        self.parent_heap_handles
    }

    /// Returns the raw child-heap-pointer array layout.
    #[must_use]
    pub const fn subheap_raw_pointers(self) -> PlatinumHeapArrayLayout {
        self.subheap_raw_pointers
    }

    /// Returns the live-allocation counter array layout.
    #[must_use]
    pub const fn allocation_counts(self) -> PlatinumHeapArrayLayout {
        self.allocation_counts
    }

    /// Returns the logical-ID to heap-slot index array layout.
    #[must_use]
    pub const fn heap_indices(self) -> PlatinumHeapArrayLayout {
        self.heap_indices
    }

    /// Returns the number of bytes reserved for all bookkeeping arrays.
    #[must_use]
    pub const fn metadata_size(self) -> u32 {
        self.metadata_size
    }
}

/// Errors produced when the source Heap_InitSystem layout cannot be represented safely.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatinumHeapInitError {
    /// Only 32-bit and 64-bit native pointer layouts are supported.
    InvalidPointerSize(usize),
    /// Usable heap slot IDs do not fit the source's 8-bit index table.
    HeapSlotIndexOutOfRange {
        /// Number of usable slots required by the template/reserve rule.
        usable_heap_slots: u32,
    },
    /// The source stores the logical heap count in a 16-bit field.
    LogicalHeapCountOutOfRange {
        /// Number of logical IDs requested after applying the source minimum.
        logical_heap_count: u32,
    },
    /// The logical index array cannot hold its unallocated sentinel entry.
    HeapIndexTableTooSmall {
        /// Minimum number of logical entries needed by the initialization loop.
        minimum: u32,
        /// Number of logical entries configured by the caller/source rule.
        configured: u32,
    },
    /// A size or offset calculation overflowed its source-width integer.
    ArithmeticOverflow,
    /// Rounding the pre-allocation size to four bytes overflowed u32.
    PreSizeAlignmentOverflow,
}

impl Display for PlatinumHeapInitError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPointerSize(size) => {
                write!(formatter, "unsupported native pointer size: {size}")
            }
            Self::HeapSlotIndexOutOfRange { usable_heap_slots } => write!(
                formatter,
                "{usable_heap_slots} heap slots do not fit Platinum's 8-bit heap index"
            ),
            Self::LogicalHeapCountOutOfRange {
                logical_heap_count,
            } => write!(
                formatter,
                "logical heap count {logical_heap_count} does not fit Platinum's 16-bit field"
            ),
            Self::HeapIndexTableTooSmall {
                minimum,
                configured,
            } => write!(
                formatter,
                "heap index table needs at least {minimum} entries, got {configured}"
            ),
            Self::ArithmeticOverflow => {
                formatter.write_str("Heap_InitSystem metadata size calculation overflowed")
            }
            Self::PreSizeAlignmentOverflow => {
                formatter.write_str("pre-allocation size overflows while aligning to four bytes")
            }
        }
    }
}

impl Error for PlatinumHeapInitError {}

fn align_pre_size(size: u32) -> Result<u32, PlatinumHeapInitError> {
    let remainder = size % 4;
    if remainder == 0 {
        Ok(size)
    } else {
        size.checked_add(4 - remainder)
            .ok_or(PlatinumHeapInitError::PreSizeAlignmentOverflow)
    }
}

fn append_array(
    cursor: &mut u32,
    element_count: u32,
    element_size: u8,
) -> Result<PlatinumHeapArrayLayout, PlatinumHeapInitError> {
    let byte_len = element_count
        .checked_mul(u32::from(element_size))
        .ok_or(PlatinumHeapInitError::ArithmeticOverflow)?;
    let offset = *cursor;
    *cursor = cursor
        .checked_add(byte_len)
        .ok_or(PlatinumHeapInitError::ArithmeticOverflow)?;
    Ok(PlatinumHeapArrayLayout {
        offset,
        element_count,
        element_size,
        byte_len,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        PLATINUM_DYNAMIC_HEAP_RESERVE, PlatinumHeapInitError, PlatinumHeapInitLayout,
    };

    #[test]
    fn reproduces_the_32_bit_heap_init_array_order_and_sizes() {
        let layout =
            PlatinumHeapInitLayout::calculate_for_pointer_size(4, 64, 257, 4).expect("layout");

        assert_eq!(layout.template_count(), 4);
        assert_eq!(layout.logical_heap_count(), 64);
        assert_eq!(
            layout.usable_heap_slots(),
            (4 + PLATINUM_DYNAMIC_HEAP_RESERVE) as u8
        );
        assert_eq!(layout.unallocated_heap_index(), 28);
        assert_eq!(layout.pre_size_requested(), 257);
        assert_eq!(layout.pre_size_aligned(), 260);
        assert_eq!(layout.required_base_alignment(), 4);

        assert_eq!(layout.heap_handles().offset(), 0);
        assert_eq!(layout.heap_handles().element_count(), 29);
        assert_eq!(layout.heap_handles().element_size(), 4);
        assert_eq!(layout.heap_handles().byte_len(), 116);
        assert_eq!(layout.parent_heap_handles().offset(), 116);
        assert_eq!(layout.parent_heap_handles().byte_len(), 112);
        assert_eq!(layout.subheap_raw_pointers().offset(), 228);
        assert_eq!(layout.subheap_raw_pointers().byte_len(), 112);
        assert_eq!(layout.allocation_counts().offset(), 340);
        assert_eq!(layout.allocation_counts().byte_len(), 128);
        assert_eq!(layout.heap_indices().offset(), 468);
        assert_eq!(layout.heap_indices().byte_len(), 64);
        assert_eq!(layout.metadata_size(), 532);
    }

    #[test]
    fn follows_the_64_bit_native_pointer_width_when_requested() {
        let layout =
            PlatinumHeapInitLayout::calculate_for_pointer_size(4, 64, 0, 8).expect("layout");

        assert_eq!(layout.pointer_size(), 8);
        assert_eq!(layout.required_base_alignment(), 8);
        assert_eq!(layout.heap_handles().byte_len(), 232);
        assert_eq!(layout.parent_heap_handles().offset(), 232);
        assert_eq!(layout.subheap_raw_pointers().offset(), 456);
        assert_eq!(layout.allocation_counts().offset(), 680);
        assert_eq!(layout.heap_indices().offset(), 808);
        assert_eq!(layout.metadata_size(), 872);
    }

    #[test]
    fn rejects_a_logical_table_that_cannot_hold_the_sentinel_slot() {
        assert_eq!(
            PlatinumHeapInitLayout::calculate_for_pointer_size(4, 0, 0, 4),
            Err(PlatinumHeapInitError::HeapIndexTableTooSmall {
                minimum: 29,
                configured: 28,
            })
        );
    }

    #[test]
    fn rejects_heap_slot_ids_that_do_not_fit_in_u8() {
        assert_eq!(
            PlatinumHeapInitLayout::calculate_for_pointer_size(232, 300, 0, 4),
            Err(PlatinumHeapInitError::HeapSlotIndexOutOfRange {
                usable_heap_slots: 256,
            })
        );
    }

    #[test]
    fn rejects_logical_heap_counts_that_do_not_fit_in_u16() {
        assert_eq!(
            PlatinumHeapInitLayout::calculate_for_pointer_size(4, 65_536, 0, 4),
            Err(PlatinumHeapInitError::LogicalHeapCountOutOfRange {
                logical_heap_count: 65_536,
            })
        );
    }

    #[test]
    fn rejects_unknown_pointer_widths() {
        assert_eq!(
            PlatinumHeapInitLayout::calculate_for_pointer_size(4, 64, 0, 16),
            Err(PlatinumHeapInitError::InvalidPointerSize(16))
        );
    }

    #[test]
    fn detects_overflow_while_rounding_pre_size() {
        assert_eq!(
            PlatinumHeapInitLayout::calculate_for_pointer_size(4, 64, u32::MAX, 4),
            Err(PlatinumHeapInitError::PreSizeAlignmentOverflow)
        );
    }

    #[test]
    fn current_host_calculation_matches_explicit_pointer_width() {
        let expected = PlatinumHeapInitLayout::calculate_for_pointer_size(
            4,
            64,
            12,
            std::mem::size_of::<usize>(),
        )
        .expect("explicit host layout");
        let actual = PlatinumHeapInitLayout::calculate(4, 64, 12).expect("host layout");
        assert_eq!(actual, expected);
    }
}
