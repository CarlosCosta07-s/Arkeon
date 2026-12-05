//! Native-layout NNS Foundation ExpHeap compatibility for Platinum.
//!
//! Heap handles point into the caller-owned backing region. The common heap
//! header, ExpHeap header, and memory-block headers are stored in that region
//! with C-compatible pointer fields; host bookkeeping is used only to validate
//! handles before dereferencing caller-owned memory.
//!
//! This is an original Arkeon implementation of the Platinum-used ExpHeap
//! surface, not a copy of NitroSystem source and not a claim of full NNS API
//! compatibility.

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::mem::{align_of, offset_of, size_of};
use std::ptr;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

const HEAP_SIGNATURE: u32 = u32::from_be_bytes(*b"EXPH");
const FREE_BLOCK_SIGNATURE: u16 = u16::from_be_bytes(*b"FR");
const USED_BLOCK_SIGNATURE: u16 = u16::from_be_bytes(*b"UD");
/// Alignment accepted by the original DS API.
const MIN_ALIGNMENT: usize = 4;
const MAX_ALIGNMENT: usize = 32;
/// Native pointer alignment required by host-side intrusive list headers.
const HOST_BLOCK_ALIGNMENT: usize = if align_of::<usize>() > MIN_ALIGNMENT {
    align_of::<usize>()
} else {
    MIN_ALIGNMENT
};
const MIN_FREE_BLOCK_SIZE: usize = HOST_BLOCK_ALIGNMENT;
const HEAP_OPT_CLEAR: u32 = 1;
const ALLOC_MODE_FIRST: u16 = 0;
const ALLOC_MODE_NEAR: u16 = 1;
const ALLOC_DIR_FRONT: u16 = 0;
const ALLOC_DIR_REAR: u16 = 1;
const MAX_LIST_NODES: usize = 1_000_000;

#[repr(C)]
struct NnsFndLink {
    prev_object: *mut c_void,
    next_object: *mut c_void,
}

#[repr(C)]
struct NnsFndList {
    head_object: *mut c_void,
    tail_object: *mut c_void,
    num_objects: u16,
    offset: u16,
}

#[repr(C)]
struct NnsFndHeapHead {
    signature: u32,
    link: NnsFndLink,
    child_list: NnsFndList,
    heap_start: *mut u8,
    heap_end: *mut u8,
    attribute: u32,
}

#[repr(C)]
struct NnsExpBlockList {
    head: *mut NnsExpMemBlockHead,
    tail: *mut NnsExpMemBlockHead,
}

#[repr(C)]
struct NnsExpHeapHead {
    free_list: NnsExpBlockList,
    used_list: NnsExpBlockList,
    group_id: u16,
    feature: u16,
}

#[repr(C)]
struct NnsExpMemBlockHead {
    signature: u16,
    attribute: u16,
    block_size: u32,
    prev: *mut NnsExpMemBlockHead,
    next: *mut NnsExpMemBlockHead,
}

type NnsFndAllocatorAllocFn = unsafe extern "C" fn(*mut NnsFndAllocatorWire, u32) -> *mut c_void;
type NnsFndAllocatorFreeFn = unsafe extern "C" fn(*mut NnsFndAllocatorWire, *mut c_void);

#[repr(C)]
struct NnsFndAllocatorFuncWire {
    alloc: Option<NnsFndAllocatorAllocFn>,
    free: Option<NnsFndAllocatorFreeFn>,
}

#[repr(C)]
struct NnsFndAllocatorWire {
    funcs: *const NnsFndAllocatorFuncWire,
    heap: *mut c_void,
    heap_param1: u32,
    heap_param2: u32,
}

#[derive(Debug, Clone, Copy)]
struct HeapRecord {
    start: usize,
    end: usize,
}

fn is_valid_block_header(record: HeapRecord, address: usize) -> bool {
    address >= record.start
        && address.is_multiple_of(align_of::<NnsExpMemBlockHead>())
        && address
            .checked_add(size_of::<NnsExpMemBlockHead>())
            .is_some_and(|end| end <= record.end)
}

static HEAPS: OnceLock<Mutex<BTreeMap<usize, HeapRecord>>> = OnceLock::new();
static INVALID_CALLS: OnceLock<Mutex<u64>> = OnceLock::new();

fn heap_registry() -> MutexGuard<'static, BTreeMap<usize, HeapRecord>> {
    HEAPS
        .get_or_init(|| Mutex::new(BTreeMap::new()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

fn invalid_calls() -> MutexGuard<'static, u64> {
    INVALID_CALLS
        .get_or_init(|| Mutex::new(0))
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

fn record_invalid_call() {
    let mut count = invalid_calls();
    *count = count.saturating_add(1);
}

/// Invalidates every handle before the backing arenas are torn down.
///
/// The registry is cleared without dereferencing any recorded backing pointer.
pub(crate) fn reset_for_host_arena_teardown() {
    heap_registry().clear();
    *invalid_calls() = 0;
}

fn align_up(value: usize, alignment: usize) -> Option<usize> {
    value
        .checked_add(alignment.checked_sub(1)?)
        .map(|value| value & !(alignment - 1))
}

fn align_down(value: usize, alignment: usize) -> usize {
    value & !(alignment - 1)
}

fn attribute_group(attribute: u16) -> u16 {
    attribute & 0x00FF
}

fn attribute_alignment(attribute: u16) -> usize {
    usize::from((attribute >> 8) & 0x007F)
}

fn encode_block_attribute(group: u16, alignment: usize, direction: u16) -> Option<u16> {
    if alignment > 0x7F || direction > 1 {
        return None;
    }
    Some((group & 0x00FF) | ((alignment as u16) << 8) | (direction << 15))
}

fn record_for_handle(
    registry: &BTreeMap<usize, HeapRecord>,
    handle: *mut c_void,
) -> Option<HeapRecord> {
    let record = registry.get(&(handle as usize)).copied()?;
    // SAFETY: this handle is present in the registry, which is populated only
    // after successful creation over caller-owned storage.
    let header = unsafe { &*(handle.cast::<NnsFndHeapHead>()) };
    (header.signature == HEAP_SIGNATURE
        && header.heap_start as usize == record.start
        && header.heap_end as usize == record.end)
        .then_some(record)
}

fn find_containing_record(
    registry: &BTreeMap<usize, HeapRecord>,
    address: usize,
) -> Option<(usize, HeapRecord)> {
    registry
        .iter()
        .filter(|(_, record)| record.start <= address && address < record.end)
        .min_by_key(|(_, record)| record.end - record.start)
        .map(|(&handle, &record)| (handle, record))
}

unsafe fn exp_head(handle: usize) -> *mut NnsExpHeapHead {
    (handle + size_of::<NnsFndHeapHead>()) as *mut NnsExpHeapHead
}

unsafe fn block_end(block: *mut NnsExpMemBlockHead) -> Option<usize> {
    let data = (block as usize).checked_add(size_of::<NnsExpMemBlockHead>())?;
    data.checked_add(unsafe { (*block).block_size as usize })
}

unsafe fn block_region(block: *mut NnsExpMemBlockHead) -> Option<(usize, usize)> {
    let start = (block as usize).checked_sub(attribute_alignment(unsafe { (*block).attribute }))?;
    Some((start, unsafe { block_end(block) }?))
}

unsafe fn initialize_block(
    start: usize,
    end: usize,
    signature: u16,
) -> Option<*mut NnsExpMemBlockHead> {
    let data_start = start.checked_add(size_of::<NnsExpMemBlockHead>())?;
    if data_start > end {
        return None;
    }
    let block_size = u32::try_from(end - data_start).ok()?;
    let block = start as *mut NnsExpMemBlockHead;
    // SAFETY: the caller has validated that [start,end) belongs to the heap
    // backing and is large enough for this C-layout header.
    unsafe {
        ptr::write(
            block,
            NnsExpMemBlockHead {
                signature,
                attribute: 0,
                block_size,
                prev: ptr::null_mut(),
                next: ptr::null_mut(),
            },
        );
    }
    Some(block)
}

unsafe fn list_remove(
    list: *mut NnsExpBlockList,
    block: *mut NnsExpMemBlockHead,
) -> *mut NnsExpMemBlockHead {
    let previous = unsafe { (*block).prev };
    let next = unsafe { (*block).next };
    if previous.is_null() {
        unsafe { (*list).head = next };
    } else {
        unsafe { (*previous).next = next };
    }
    if next.is_null() {
        unsafe { (*list).tail = previous };
    } else {
        unsafe { (*next).prev = previous };
    }
    unsafe {
        (*block).prev = ptr::null_mut();
        (*block).next = ptr::null_mut();
    }
    previous
}

unsafe fn list_insert_after(
    list: *mut NnsExpBlockList,
    previous: *mut NnsExpMemBlockHead,
    block: *mut NnsExpMemBlockHead,
) {
    if previous.is_null() {
        let next = unsafe { (*list).head };
        unsafe {
            (*block).prev = ptr::null_mut();
            (*block).next = next;
            (*list).head = block;
        }
        if next.is_null() {
            unsafe { (*list).tail = block };
        } else {
            unsafe { (*next).prev = block };
        }
    } else {
        let next = unsafe { (*previous).next };
        unsafe {
            (*block).prev = previous;
            (*block).next = next;
            (*previous).next = block;
        }
        if next.is_null() {
            unsafe { (*list).tail = block };
        } else {
            unsafe { (*next).prev = block };
        }
    }
}

unsafe fn list_append(list: *mut NnsExpBlockList, block: *mut NnsExpMemBlockHead) {
    let tail = unsafe { (*list).tail };
    unsafe { list_insert_after(list, tail, block) };
}

unsafe fn list_contains(
    list: *mut NnsExpBlockList,
    needle: *mut NnsExpMemBlockHead,
    record: HeapRecord,
    max_nodes: usize,
) -> bool {
    let mut block = unsafe { (*list).head };
    let mut visited = 0_usize;
    while !block.is_null() && visited < max_nodes {
        if !is_valid_block_header(record, block as usize) {
            return false;
        }
        if block == needle {
            return true;
        }
        block = unsafe { (*block).next };
        visited += 1;
    }
    false
}

unsafe fn remove_and_recycle(
    exp: *mut NnsExpHeapHead,
    record: HeapRecord,
    used_block: *mut NnsExpMemBlockHead,
) -> bool {
    let free_list = unsafe { ptr::addr_of_mut!((*exp).free_list) };
    let used_list = unsafe { ptr::addr_of_mut!((*exp).used_list) };
    let Some((region_start, region_end)) = (unsafe { block_region(used_block) }) else {
        return false;
    };
    if region_start < record.start || region_end > record.end || region_start >= region_end {
        return false;
    }

    let mut previous = ptr::null_mut();
    let mut next = unsafe { (*free_list).head };
    let mut visited = 0_usize;
    while !next.is_null() && (next as usize) < region_start && visited < MAX_LIST_NODES {
        previous = next;
        next = unsafe { (*next).next };
        visited += 1;
    }
    if visited >= MAX_LIST_NODES {
        return false;
    }

    unsafe { list_remove(used_list, used_block) };

    let mut merged_start = region_start;
    let mut merged_end = region_end;

    if !next.is_null() && next as usize == merged_end {
        let Some(next_end) = (unsafe { block_end(next) }) else {
            return false;
        };
        unsafe { list_remove(free_list, next) };
        merged_end = next_end;
    }

    if !previous.is_null() {
        let Some(previous_end) = (unsafe { block_end(previous) }) else {
            return false;
        };
        if previous_end == merged_start {
            merged_start = previous as usize;
            previous = unsafe { list_remove(free_list, previous) };
        }
    }

    if merged_end.saturating_sub(merged_start) < size_of::<NnsExpMemBlockHead>() {
        return false;
    }
    let Some(free_block) =
        (unsafe { initialize_block(merged_start, merged_end, FREE_BLOCK_SIGNATURE) })
    else {
        return false;
    };
    unsafe { list_insert_after(free_list, previous, free_block) };
    true
}

unsafe fn allocate_from_heap(
    handle: usize,
    record: HeapRecord,
    requested_size: u32,
    signed_alignment: i32,
) -> *mut c_void {
    let absolute_alignment = signed_alignment.unsigned_abs() as usize;
    if !(MIN_ALIGNMENT..=MAX_ALIGNMENT).contains(&absolute_alignment)
        || !absolute_alignment.is_multiple_of(MIN_ALIGNMENT)
        || !absolute_alignment.is_power_of_two()
    {
        return ptr::null_mut();
    }

    // The DS API accepts 4-byte alignment, but native host pointers may need
    // 8-byte alignment. Round the physical block size and payload boundary up
    // to the host ABI minimum so every intrusive header remains well aligned.
    let effective_alignment = absolute_alignment.max(HOST_BLOCK_ALIGNMENT);
    let payload_size = (requested_size as usize).max(1);
    let Some(payload_size) = align_up(payload_size, HOST_BLOCK_ALIGNMENT) else {
        return ptr::null_mut();
    };
    let Ok(_payload_size_u32) = u32::try_from(payload_size) else {
        return ptr::null_mut();
    };

    let exp = unsafe { exp_head(handle) };
    let free_list = unsafe { ptr::addr_of_mut!((*exp).free_list) };
    let from_rear = signed_alignment < 0;
    let mut block = unsafe {
        if from_rear {
            (*free_list).tail
        } else {
            (*free_list).head
        }
    };
    let mut visited = 0_usize;
    let mut selected = ptr::null_mut();
    let mut selected_mem = 0_usize;
    let mut smallest_range = usize::MAX;
    let alloc_mode = unsafe { (*exp).feature & 1 };

    while !block.is_null() && visited < MAX_LIST_NODES {
        if !is_valid_block_header(record, block as usize) {
            return ptr::null_mut();
        }
        let free_mem = (block as usize).saturating_add(size_of::<NnsExpMemBlockHead>());
        let Some(free_end) = (unsafe { block_end(block) }) else {
            return ptr::null_mut();
        };
        let candidate = if from_rear {
            free_end
                .checked_sub(payload_size)
                .map(|address| align_down(address, effective_alignment))
        } else {
            align_up(free_mem, effective_alignment)
        };
        if let Some(mem) = candidate {
            let fits = mem >= free_mem
                && mem
                    .checked_add(payload_size)
                    .is_some_and(|end| end <= free_end)
                && (!from_rear || mem >= free_mem);
            if fits {
                let range_size = free_end.saturating_sub(free_mem);
                if range_size < smallest_range {
                    selected = block;
                    selected_mem = mem;
                    smallest_range = range_size;
                    if alloc_mode == ALLOC_MODE_FIRST || range_size == payload_size {
                        break;
                    }
                }
            }
        }
        block = unsafe {
            if from_rear {
                (*block).prev
            } else {
                (*block).next
            }
        };
        visited += 1;
    }
    if visited >= MAX_LIST_NODES || selected.is_null() {
        return ptr::null_mut();
    }

    let Some((free_start, free_end)) = (unsafe { block_region(selected) }) else {
        return ptr::null_mut();
    };
    if free_start < record.start || free_end > record.end {
        return ptr::null_mut();
    }

    let Some(front_end) = selected_mem.checked_sub(size_of::<NnsExpMemBlockHead>()) else {
        return ptr::null_mut();
    };
    let Some(back_start) = selected_mem.checked_add(payload_size) else {
        return ptr::null_mut();
    };
    let old_previous = unsafe { list_remove(free_list, selected) };

    let front_has_header = front_end.saturating_sub(free_start)
        >= size_of::<NnsExpMemBlockHead>() + MIN_FREE_BLOCK_SIZE;
    let actual_front_end = if front_has_header {
        front_end
    } else {
        free_start
    };
    let back_has_header = free_end.saturating_sub(back_start)
        >= size_of::<NnsExpMemBlockHead>() + MIN_FREE_BLOCK_SIZE;
    let actual_back_start = if back_has_header {
        back_start
    } else {
        free_end
    };

    let mut insertion_anchor = old_previous;
    if front_has_header {
        let Some(front) =
            (unsafe { initialize_block(free_start, front_end, FREE_BLOCK_SIGNATURE) })
        else {
            return ptr::null_mut();
        };
        unsafe { list_insert_after(free_list, insertion_anchor, front) };
        insertion_anchor = front;
    }

    if back_has_header {
        let Some(back) = (unsafe { initialize_block(back_start, free_end, FREE_BLOCK_SIGNATURE) })
        else {
            return ptr::null_mut();
        };
        unsafe { list_insert_after(free_list, insertion_anchor, back) };
    }

    let used_header_address = selected_mem - size_of::<NnsExpMemBlockHead>();
    let alignment_prefix = used_header_address.saturating_sub(actual_front_end);
    // A valid alignment offset fits the seven-bit NNS header field.
    let group_id = unsafe { (*exp).group_id };
    let Some(attribute) = encode_block_attribute(
        group_id,
        alignment_prefix,
        if from_rear {
            ALLOC_DIR_REAR
        } else {
            ALLOC_DIR_FRONT
        },
    ) else {
        return ptr::null_mut();
    };
    let Ok(used_size) = u32::try_from(actual_back_start.saturating_sub(selected_mem)) else {
        return ptr::null_mut();
    };
    let used_header = used_header_address as *mut NnsExpMemBlockHead;
    // Match the public NNS clear-on-allocation option over the newly assigned
    // interval, then restore its used-block metadata.
    if unsafe { (*(handle as *mut NnsFndHeapHead)).attribute & HEAP_OPT_CLEAR } != 0 {
        // SAFETY: both endpoints were derived from the selected free block.
        unsafe {
            ptr::write_bytes(
                actual_front_end as *mut u8,
                0,
                actual_back_start.saturating_sub(actual_front_end),
            );
        }
    }
    // SAFETY: the selected block lies entirely inside the registered backing.
    unsafe {
        ptr::write(
            used_header,
            NnsExpMemBlockHead {
                signature: USED_BLOCK_SIGNATURE,
                attribute,
                block_size: used_size,
                prev: ptr::null_mut(),
                next: ptr::null_mut(),
            },
        );
        list_append(ptr::addr_of_mut!((*exp).used_list), used_header);
    }
    (selected_mem as *mut u8).cast::<c_void>()
}

unsafe fn validate_used_block(
    handle: usize,
    record: HeapRecord,
    memory: *const c_void,
) -> Option<*mut NnsExpMemBlockHead> {
    if memory.is_null() {
        return None;
    }
    let address = memory as usize;
    if address < record.start || address >= record.end {
        return None;
    }
    let header_address = address.checked_sub(size_of::<NnsExpMemBlockHead>())?;
    if !is_valid_block_header(record, header_address) {
        return None;
    }
    let block = header_address as *mut NnsExpMemBlockHead;
    let exp = unsafe { exp_head(handle) };
    let list = unsafe { ptr::addr_of_mut!((*exp).used_list) };
    if unsafe { (*block).signature } != USED_BLOCK_SIGNATURE
        || !unsafe { list_contains(list, block, record, MAX_LIST_NODES) }
    {
        return None;
    }
    let end = unsafe { block_end(block) }?;
    if end > record.end || attribute_alignment(unsafe { (*block).attribute }) > 0x7F {
        return None;
    }
    Some(block)
}

/// Creates an NNS-compatible ExpHeap inside caller-owned memory.
///
/// Returns the aligned heap-header address, which is the public opaque handle.
/// A backing region smaller than the native header and one minimum free block
/// returns null (Platinum's 16-byte Debug template intentionally takes this path).
///
/// # Safety
/// `start_address` must reference at least `size` writable bytes that remain
/// alive and unmoved until the returned heap has been destroyed.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn NNS_FndCreateExpHeapEx(
    start_address: *mut c_void,
    size: u32,
    opt_flag: u16,
) -> *mut c_void {
    if start_address.is_null() || size == 0 {
        record_invalid_call();
        return ptr::null_mut();
    }

    let raw_start = start_address as usize;
    let Some(raw_end) = raw_start.checked_add(size as usize) else {
        record_invalid_call();
        return ptr::null_mut();
    };
    let base_alignment = align_of::<NnsFndHeapHead>().max(HOST_BLOCK_ALIGNMENT);
    let Some(start) = align_up(raw_start, base_alignment) else {
        record_invalid_call();
        return ptr::null_mut();
    };
    let end = align_down(raw_end, HOST_BLOCK_ALIGNMENT);
    let overhead = size_of::<NnsFndHeapHead>()
        .checked_add(size_of::<NnsExpHeapHead>())
        .and_then(|bytes| bytes.checked_add(size_of::<NnsExpMemBlockHead>()))
        .and_then(|bytes| bytes.checked_add(HOST_BLOCK_ALIGNMENT));
    let Some(overhead) = overhead else {
        record_invalid_call();
        return ptr::null_mut();
    };
    if start >= end || end - start < overhead {
        return ptr::null_mut();
    }

    let mut registry = heap_registry();
    if registry.contains_key(&start) {
        record_invalid_call();
        return ptr::null_mut();
    }

    let heap_start = start + size_of::<NnsFndHeapHead>() + size_of::<NnsExpHeapHead>();
    let handle = start as *mut NnsFndHeapHead;
    let exp = (start + size_of::<NnsFndHeapHead>()) as *mut NnsExpHeapHead;
    let Some(free_block) = (unsafe { initialize_block(heap_start, end, FREE_BLOCK_SIGNATURE) })
    else {
        return ptr::null_mut();
    };

    let child_offset = u16::try_from(offset_of!(NnsFndHeapHead, link)).unwrap_or(u16::MAX);
    // SAFETY: the full [start,end) interval was validated above.
    unsafe {
        ptr::write(
            handle,
            NnsFndHeapHead {
                signature: HEAP_SIGNATURE,
                link: NnsFndLink {
                    prev_object: ptr::null_mut(),
                    next_object: ptr::null_mut(),
                },
                child_list: NnsFndList {
                    head_object: ptr::null_mut(),
                    tail_object: ptr::null_mut(),
                    num_objects: 0,
                    offset: child_offset,
                },
                heap_start: heap_start as *mut u8,
                heap_end: end as *mut u8,
                attribute: u32::from(opt_flag),
            },
        );
        ptr::write(
            exp,
            NnsExpHeapHead {
                free_list: NnsExpBlockList {
                    head: free_block,
                    tail: free_block,
                },
                used_list: NnsExpBlockList {
                    head: ptr::null_mut(),
                    tail: ptr::null_mut(),
                },
                group_id: 0,
                feature: ALLOC_MODE_FIRST,
            },
        );
    }

    registry.insert(
        start,
        HeapRecord {
            start: heap_start,
            end,
        },
    );
    handle.cast::<c_void>()
}

/// Destroys a registered ExpHeap without releasing its caller-owned backing.
///
/// # Safety
/// The handle must be a live result of `NNS_FndCreateExpHeapEx`.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn NNS_FndDestroyExpHeap(heap: *mut c_void) {
    if heap.is_null() {
        record_invalid_call();
        return;
    }
    let mut registry = heap_registry();
    let Some(record) = record_for_handle(&registry, heap) else {
        record_invalid_call();
        return;
    };
    let handle = heap as usize;
    let has_child = registry.iter().any(|(&candidate, child)| {
        candidate != handle && record.start <= child.start && child.end <= record.end
    });
    if has_child {
        record_invalid_call();
        return;
    }
    registry.remove(&handle);
    // SAFETY: the handle was found in the registry and remains valid until
    // its owning arena is reset by the caller.
    unsafe { (*(heap.cast::<NnsFndHeapHead>())).signature = 0 };
}

/// Allocates a block with the signed NNS alignment convention.
///
/// Positive alignment allocates from the front; negative alignment from the
/// rear. The implemented range is the Platinum-used 4, 8, 16 and 32-byte set.
///
/// # Safety
/// The handle and its backing must remain live for this call.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn NNS_FndAllocFromExpHeapEx(
    heap: *mut c_void,
    size: u32,
    alignment: i32,
) -> *mut c_void {
    let registry = heap_registry();
    let Some(record) = record_for_handle(&registry, heap) else {
        record_invalid_call();
        return ptr::null_mut();
    };
    let result = unsafe { allocate_from_heap(heap as usize, record, size, alignment) };
    if result.is_null() {
        record_invalid_call();
    }
    result
}

/// Returns a caller's allocation to the supplied ExpHeap.
///
/// # Safety
/// `heap` must be live and `memory` must be an allocation from that heap.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn NNS_FndFreeToExpHeap(heap: *mut c_void, memory: *mut c_void) {
    let registry = heap_registry();
    let Some(record) = record_for_handle(&registry, heap) else {
        record_invalid_call();
        return;
    };
    let Some(block) = (unsafe { validate_used_block(heap as usize, record, memory) }) else {
        record_invalid_call();
        return;
    };
    let exp = unsafe { exp_head(heap as usize) };
    if !unsafe { remove_and_recycle(exp, record, block) } {
        record_invalid_call();
    }
}

/// Returns the total free payload bytes across all free blocks.
///
/// # Safety
/// The handle must be live for this call.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn NNS_FndGetTotalFreeSizeForExpHeap(heap: *mut c_void) -> u32 {
    let registry = heap_registry();
    let Some(record) = record_for_handle(&registry, heap) else {
        record_invalid_call();
        return 0;
    };
    let exp = unsafe { exp_head(heap as usize) };
    let mut current = unsafe { (*exp).free_list.head };
    let mut total = 0_u32;
    let mut visited = 0_usize;
    while !current.is_null() && visited < MAX_LIST_NODES {
        if !is_valid_block_header(record, current as usize) {
            record_invalid_call();
            return 0;
        }
        let Some(next_total) = total.checked_add(unsafe { (*current).block_size }) else {
            return 0;
        };
        total = next_total;
        current = unsafe { (*current).next };
        visited += 1;
    }
    if visited >= MAX_LIST_NODES {
        record_invalid_call();
        0
    } else {
        total
    }
}

/// Returns the largest allocatable payload for the requested alignment.
///
/// # Safety
/// The handle must be live for this call.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn NNS_FndGetAllocatableSizeForExpHeapEx(
    heap: *mut c_void,
    alignment: i32,
) -> u32 {
    let absolute_alignment = alignment.unsigned_abs() as usize;
    if !(MIN_ALIGNMENT..=MAX_ALIGNMENT).contains(&absolute_alignment)
        || !absolute_alignment.is_multiple_of(MIN_ALIGNMENT)
        || !absolute_alignment.is_power_of_two()
    {
        record_invalid_call();
        return 0;
    }
    let registry = heap_registry();
    let Some(record) = record_for_handle(&registry, heap) else {
        record_invalid_call();
        return 0;
    };
    let effective_alignment = absolute_alignment.max(HOST_BLOCK_ALIGNMENT);
    let exp = unsafe { exp_head(heap as usize) };
    let mut current = unsafe { (*exp).free_list.head };
    let mut max_size = 0_usize;
    let mut visited = 0_usize;
    while !current.is_null() && visited < MAX_LIST_NODES {
        if !is_valid_block_header(record, current as usize) {
            record_invalid_call();
            return 0;
        }
        let free_mem = current as usize + size_of::<NnsExpMemBlockHead>();
        let Some(free_end) = (unsafe { block_end(current) }) else {
            return 0;
        };
        if let Some(aligned) = align_up(free_mem, effective_alignment)
            && aligned < free_end
        {
            let available = free_end - aligned;
            let allocatable = available & !(HOST_BLOCK_ALIGNMENT - 1);
            max_size = max_size.max(allocatable);
        }
        current = unsafe { (*current).next };
        visited += 1;
    }
    if visited >= MAX_LIST_NODES || max_size > record.end - record.start {
        record_invalid_call();
        return 0;
    }
    u32::try_from(max_size).unwrap_or(0)
}

/// Expands or shrinks an existing allocation without moving its payload pointer.
///
/// # Safety
/// `heap` and `memory` must identify a live allocation from that heap.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn NNS_FndResizeForMBlockExpHeap(
    heap: *mut c_void,
    memory: *mut c_void,
    new_size: u32,
) -> u32 {
    let registry = heap_registry();
    let Some(record) = record_for_handle(&registry, heap) else {
        record_invalid_call();
        return 0;
    };
    let Some(block) = (unsafe { validate_used_block(heap as usize, record, memory) }) else {
        record_invalid_call();
        return 0;
    };
    let Some(requested) = align_up((new_size as usize).max(1), HOST_BLOCK_ALIGNMENT) else {
        return 0;
    };
    let Ok(requested_u32) = u32::try_from(requested) else {
        return 0;
    };
    let current_size = unsafe { (*block).block_size };
    if requested_u32 == current_size {
        return current_size;
    }

    let exp = unsafe { exp_head(heap as usize) };
    if requested_u32 < current_size {
        let old_end = memory as usize + current_size as usize;
        let new_end = memory as usize + requested;
        unsafe { (*block).block_size = requested_u32 };
        if !unsafe { recycle_region(exp, record, new_end, old_end) } {
            unsafe { (*block).block_size = current_size };
            return 0;
        }
        return requested_u32;
    }

    let used_end = memory as usize + current_size as usize;
    let free_list = unsafe { ptr::addr_of_mut!((*exp).free_list) };
    let mut free = unsafe { (*free_list).head };
    let mut visited = 0_usize;
    while !free.is_null() && free as usize != used_end && visited < MAX_LIST_NODES {
        free = unsafe { (*free).next };
        visited += 1;
    }
    if free.is_null() || visited >= MAX_LIST_NODES {
        return 0;
    }
    let Some((free_start, free_end)) = (unsafe { block_region(free) }) else {
        return 0;
    };
    let requested_end = memory as usize + requested;
    if free_start > used_end || requested_end > free_end {
        return 0;
    }
    let previous = unsafe { list_remove(free_list, free) };
    let leftover = free_end.saturating_sub(requested_end);
    let new_free_start = if leftover < size_of::<NnsExpMemBlockHead>() {
        free_end
    } else {
        requested_end
    };
    unsafe { (*block).block_size = (new_free_start - memory as usize) as u32 };
    if new_free_start < free_end {
        let Some(new_free) =
            (unsafe { initialize_block(new_free_start, free_end, FREE_BLOCK_SIGNATURE) })
        else {
            unsafe { (*block).block_size = current_size };
            return 0;
        };
        unsafe { list_insert_after(free_list, previous, new_free) };
    }
    requested_u32
}

unsafe fn recycle_region(
    exp: *mut NnsExpHeapHead,
    record: HeapRecord,
    region_start: usize,
    region_end: usize,
) -> bool {
    if region_start < record.start || region_end > record.end || region_start >= region_end {
        return false;
    }
    let free_list = unsafe { ptr::addr_of_mut!((*exp).free_list) };
    let mut previous = ptr::null_mut();
    let mut next = unsafe { (*free_list).head };
    let mut visited = 0_usize;
    while !next.is_null() && (next as usize) < region_start && visited < MAX_LIST_NODES {
        previous = next;
        next = unsafe { (*next).next };
        visited += 1;
    }
    if visited >= MAX_LIST_NODES {
        return false;
    }

    let mut merged_start = region_start;
    let mut merged_end = region_end;
    if !next.is_null() && next as usize == merged_end {
        let Some(end) = (unsafe { block_end(next) }) else {
            return false;
        };
        unsafe { list_remove(free_list, next) };
        merged_end = end;
    }
    if !previous.is_null() {
        let Some(end) = (unsafe { block_end(previous) }) else {
            return false;
        };
        if end == merged_start {
            merged_start = previous as usize;
            previous = unsafe { list_remove(free_list, previous) };
        }
    }
    if merged_end.saturating_sub(merged_start) < size_of::<NnsExpMemBlockHead>() {
        return false;
    }
    let Some(block) = (unsafe { initialize_block(merged_start, merged_end, FREE_BLOCK_SIGNATURE) })
    else {
        return false;
    };
    unsafe { list_insert_after(free_list, previous, block) };
    true
}

/// Finds the smallest registered heap containing a memory address.
///
/// # Safety
/// No dereference is performed on `memory`; it is treated as an address only.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn NNS_FndFindContainHeap(memory: *const c_void) -> *mut c_void {
    if memory.is_null() {
        return ptr::null_mut();
    }
    let registry = heap_registry();
    find_containing_record(&registry, memory as usize)
        .map(|(handle, _)| handle as *mut c_void)
        .unwrap_or(ptr::null_mut())
}

/// Returns the rounded payload size stored in a live block header.
///
/// # Safety
/// `memory` must be a live payload pointer from a registered ExpHeap.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn NNS_FndGetSizeForMBlockExpHeap(memory: *const c_void) -> u32 {
    let registry = heap_registry();
    let Some((handle, record)) = find_containing_record(&registry, memory as usize) else {
        record_invalid_call();
        return 0;
    };
    let Some(block) = (unsafe { validate_used_block(handle, record, memory) }) else {
        record_invalid_call();
        return 0;
    };
    unsafe { (*block).block_size }
}

/// Returns the allocation group recorded in a block's attribute field.
///
/// # Safety
/// `memory` must be a live payload pointer from a registered ExpHeap.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn NNS_FndGetGroupIDForMBlockExpHeap(memory: *const c_void) -> u16 {
    let registry = heap_registry();
    let Some((handle, record)) = find_containing_record(&registry, memory as usize) else {
        record_invalid_call();
        return 0;
    };
    let Some(block) = (unsafe { validate_used_block(handle, record, memory) }) else {
        record_invalid_call();
        return 0;
    };
    attribute_group(unsafe { (*block).attribute })
}

/// Returns whether a block was allocated from the rear side.
///
/// # Safety
/// `memory` must be a live payload pointer from a registered ExpHeap.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn NNS_FndGetAllocDirForMBlockExpHeap(memory: *const c_void) -> u16 {
    let registry = heap_registry();
    let Some((handle, record)) = find_containing_record(&registry, memory as usize) else {
        record_invalid_call();
        return 0;
    };
    let Some(block) = (unsafe { validate_used_block(handle, record, memory) }) else {
        record_invalid_call();
        return 0;
    };
    (unsafe { (*block).attribute } >> 15) & 1
}

/// Sets the default group for later allocations and returns the previous group.
///
/// # Safety
/// `heap` must be a live ExpHeap handle.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn NNS_FndSetGroupIDForExpHeap(heap: *mut c_void, group_id: u16) -> u16 {
    let registry = heap_registry();
    if record_for_handle(&registry, heap).is_none() {
        record_invalid_call();
        return 0;
    }
    let exp = unsafe { exp_head(heap as usize) };
    let previous = unsafe { (*exp).group_id };
    unsafe { (*exp).group_id = group_id & 0x00FF };
    previous
}

/// Returns the current default group for subsequent allocations.
///
/// # Safety
/// `heap` must be a live ExpHeap handle.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn NNS_FndGetGroupIDForExpHeap(heap: *mut c_void) -> u16 {
    let registry = heap_registry();
    if record_for_handle(&registry, heap).is_none() {
        record_invalid_call();
        return 0;
    }
    unsafe { (*exp_head(heap as usize)).group_id }
}

/// Changes the first-fit/best-fit selection mode and returns the old mode.
///
/// # Safety
/// `heap` must be a live ExpHeap handle.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn NNS_FndSetAllocModeForExpHeap(heap: *mut c_void, mode: u16) -> u16 {
    if mode > ALLOC_MODE_NEAR {
        record_invalid_call();
        return ALLOC_MODE_FIRST;
    }
    let registry = heap_registry();
    if record_for_handle(&registry, heap).is_none() {
        record_invalid_call();
        return ALLOC_MODE_FIRST;
    }
    let exp = unsafe { exp_head(heap as usize) };
    let previous = unsafe { (*exp).feature & 1 };
    unsafe { (*exp).feature = ((*exp).feature & !1) | mode };
    previous
}

/// Returns the allocation-selection mode.
///
/// # Safety
/// `heap` must be a live ExpHeap handle.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn NNS_FndGetAllocModeForExpHeap(heap: *mut c_void) -> u16 {
    let registry = heap_registry();
    if record_for_handle(&registry, heap).is_none() {
        record_invalid_call();
        return ALLOC_MODE_FIRST;
    }
    unsafe { (*exp_head(heap as usize)).feature & 1 }
}

/// Visits current payload pointers without holding the registry lock in callbacks.
///
/// # Safety
/// `heap` must be live; the callback must obey the C callback contract.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn NNS_FndVisitAllocatedForExpHeap(
    heap: *mut c_void,
    visitor: Option<extern "C" fn(*mut c_void, *mut c_void, u32)>,
    user_param: u32,
) {
    let Some(visitor) = visitor else {
        record_invalid_call();
        return;
    };
    let registry = heap_registry();
    let Some(record) = record_for_handle(&registry, heap) else {
        record_invalid_call();
        return;
    };
    let exp = unsafe { exp_head(heap as usize) };
    let mut current = unsafe { (*exp).used_list.head };
    let mut blocks = Vec::new();
    let mut visited = 0_usize;
    while !current.is_null() && visited < MAX_LIST_NODES {
        if !is_valid_block_header(record, current as usize) {
            record_invalid_call();
            return;
        }
        blocks.push((current as usize + size_of::<NnsExpMemBlockHead>()) as *mut c_void);
        current = unsafe { (*current).next };
        visited += 1;
    }
    if visited >= MAX_LIST_NODES {
        record_invalid_call();
        return;
    }
    drop(registry);
    for block in blocks {
        visitor(block, heap, user_param);
    }
}

/// Checks free/used lists and their bounds for a registered heap.
///
/// # Safety
/// `heap` must either be null or a handle returned by this module.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn NNS_FndCheckExpHeap(heap: *mut c_void, _opt_flag: u32) -> i32 {
    let registry = heap_registry();
    let Some(record) = record_for_handle(&registry, heap) else {
        return 0;
    };
    let exp = unsafe { exp_head(heap as usize) };
    for list in [unsafe { ptr::addr_of_mut!((*exp).free_list) }, unsafe {
        ptr::addr_of_mut!((*exp).used_list)
    }] {
        let mut current = unsafe { (*list).head };
        let mut previous = ptr::null_mut();
        let mut visited = 0_usize;
        while !current.is_null() && visited < MAX_LIST_NODES {
            if !is_valid_block_header(record, current as usize)
                || unsafe { (*current).prev } != previous
            {
                return 0;
            }
            let Some(end) = (unsafe { block_end(current) }) else {
                return 0;
            };
            if end > record.end {
                return 0;
            }
            previous = current;
            current = unsafe { (*current).next };
            visited += 1;
        }
        if visited >= MAX_LIST_NODES || previous != unsafe { (*list).tail } {
            return 0;
        }
    }
    1
}

/// Checks that one payload pointer belongs to a live allocation in the given heap.
///
/// # Safety
/// The pointers must be either null or values from this ExpHeap implementation.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn NNS_FndCheckForMBlockExpHeap(
    memory: *const c_void,
    heap: *mut c_void,
    _opt_flag: u32,
) -> i32 {
    let registry = heap_registry();
    let Some(record) = record_for_handle(&registry, heap) else {
        return 0;
    };
    if unsafe { validate_used_block(heap as usize, record, memory) }.is_some() {
        1
    } else {
        0
    }
}

unsafe extern "C" fn allocator_alloc_for_exp_heap(
    allocator: *mut NnsFndAllocatorWire,
    size: u32,
) -> *mut c_void {
    if allocator.is_null() {
        record_invalid_call();
        return ptr::null_mut();
    }
    let heap = unsafe { (*allocator).heap };
    let alignment = unsafe { (*allocator).heap_param1 as i32 };
    unsafe { NNS_FndAllocFromExpHeapEx(heap, size, alignment) }
}

unsafe extern "C" fn allocator_free_for_exp_heap(
    allocator: *mut NnsFndAllocatorWire,
    memory: *mut c_void,
) {
    if allocator.is_null() || memory.is_null() {
        record_invalid_call();
        return;
    }
    let heap = unsafe { (*allocator).heap };
    unsafe { NNS_FndFreeToExpHeap(heap, memory) };
}

static NNS_FND_EXP_HEAP_ALLOCATOR_FUNCTIONS: NnsFndAllocatorFuncWire = NnsFndAllocatorFuncWire {
    alloc: Some(allocator_alloc_for_exp_heap),
    free: Some(allocator_free_for_exp_heap),
};

/// Initializes the public NNS allocator adapter for a registered ExpHeap.
///
/// # Safety
///
/// `allocator` must point to writable, properly aligned storage for
/// `NnsFndAllocatorWire`. `heap` must be a live handle created by this module.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn NNS_FndInitAllocatorForExpHeap(
    allocator: *mut c_void,
    heap: *mut c_void,
    alignment: i32,
) {
    if allocator.is_null() {
        record_invalid_call();
        return;
    }
    let registry = heap_registry();
    if record_for_handle(&registry, heap).is_none() {
        record_invalid_call();
        return;
    }
    let wire = NnsFndAllocatorWire {
        funcs: ptr::addr_of!(NNS_FND_EXP_HEAP_ALLOCATOR_FUNCTIONS),
        heap,
        heap_param1: alignment as u32,
        heap_param2: 0,
    };
    unsafe { allocator.cast::<NnsFndAllocatorWire>().write(wire) };
}

/// Allocates a block through a supported NNS allocator adapter.
///
/// # Safety
///
/// `allocator` must point to a live NNS allocator adapter initialized by this
/// module and remain readable for the duration of the call.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn NNS_FndAllocFromAllocator(
    allocator: *mut c_void,
    size: u32,
) -> *mut c_void {
    if allocator.is_null() {
        record_invalid_call();
        return ptr::null_mut();
    }
    let wire = unsafe { &*allocator.cast::<NnsFndAllocatorWire>() };
    if wire.funcs != ptr::addr_of!(NNS_FND_EXP_HEAP_ALLOCATOR_FUNCTIONS) {
        record_invalid_call();
        return ptr::null_mut();
    }
    unsafe { allocator_alloc_for_exp_heap(allocator.cast::<NnsFndAllocatorWire>(), size) }
}

/// Frees a block through a supported NNS allocator adapter.
///
/// # Safety
///
/// `allocator` must point to a live adapter initialized by this module, and
/// `memory` must be a live allocation returned by that adapter.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn NNS_FndFreeToAllocator(allocator: *mut c_void, memory: *mut c_void) {
    if allocator.is_null() || memory.is_null() {
        record_invalid_call();
        return;
    }
    let wire = unsafe { &*allocator.cast::<NnsFndAllocatorWire>() };
    if wire.funcs != ptr::addr_of!(NNS_FND_EXP_HEAP_ALLOCATOR_FUNCTIONS) {
        record_invalid_call();
        return;
    }
    unsafe { allocator_free_for_exp_heap(allocator.cast::<NnsFndAllocatorWire>(), memory) };
}

/// Reports whether a heap can be destroyed without invalidating live blocks or children.
///
/// # Safety
/// `heap` must be null or a current handle created by this implementation.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Arkeon_NnsExpHeapCanDestroy(heap: *mut c_void) -> i32 {
    let registry = heap_registry();
    let Some(record) = record_for_handle(&registry, heap) else {
        return 0;
    };
    let contains_child = registry.iter().any(|(&candidate, child)| {
        candidate != heap as usize
            && record.start <= child.start
            && child.end <= record.end
    });
    if contains_child {
        return 0;
    }
    let exp = unsafe { exp_head(heap as usize) };
    if unsafe { (*exp).used_list.head.is_null() } {
        1
    } else {
        0
    }
}

/// Returns the number of invalid API calls observed since process start.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Arkeon_NnsExpHeapInvalidCallCount() -> u64 {
    *invalid_calls()
}

/// Returns C layout facts for the heap header, ExpHeap header and block header.
///
/// The output order is documented in the C probe header. Returns zero on success.
///
/// # Safety
///
/// If `values` is non-null and `capacity` is at least 31, it must point to a
/// writable, properly aligned array of at least 31 `usize` elements.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Arkeon_NnsExpHeapLayout(values: *mut usize, capacity: usize) -> i32 {
    if values.is_null() || capacity < 31 {
        return -1;
    }
    let layout = [
        size_of::<NnsFndHeapHead>(),
        align_of::<NnsFndHeapHead>(),
        offset_of!(NnsFndHeapHead, signature),
        offset_of!(NnsFndHeapHead, link),
        offset_of!(NnsFndHeapHead, child_list),
        offset_of!(NnsFndHeapHead, heap_start),
        offset_of!(NnsFndHeapHead, heap_end),
        offset_of!(NnsFndHeapHead, attribute),
        size_of::<NnsExpHeapHead>(),
        align_of::<NnsExpHeapHead>(),
        offset_of!(NnsExpHeapHead, free_list),
        offset_of!(NnsExpHeapHead, used_list),
        offset_of!(NnsExpHeapHead, group_id),
        offset_of!(NnsExpHeapHead, feature),
        size_of::<NnsExpMemBlockHead>(),
        align_of::<NnsExpMemBlockHead>(),
        offset_of!(NnsExpMemBlockHead, signature),
        offset_of!(NnsExpMemBlockHead, attribute),
        offset_of!(NnsExpMemBlockHead, block_size),
        offset_of!(NnsExpMemBlockHead, prev),
        offset_of!(NnsExpMemBlockHead, next),
        size_of::<NnsFndAllocatorFuncWire>(),
        align_of::<NnsFndAllocatorFuncWire>(),
        offset_of!(NnsFndAllocatorFuncWire, alloc),
        offset_of!(NnsFndAllocatorFuncWire, free),
        size_of::<NnsFndAllocatorWire>(),
        align_of::<NnsFndAllocatorWire>(),
        offset_of!(NnsFndAllocatorWire, funcs),
        offset_of!(NnsFndAllocatorWire, heap),
        offset_of!(NnsFndAllocatorWire, heap_param1),
        offset_of!(NnsFndAllocatorWire, heap_param2),
    ];
    // SAFETY: capacity was checked and the caller supplies a writable array.
    unsafe { ptr::copy_nonoverlapping(layout.as_ptr(), values, layout.len()) };
    0
}

#[cfg(test)]
mod tests {
    use std::mem::{align_of, offset_of, size_of};

    use super::{
        Arkeon_NnsExpHeapLayout, NnsExpBlockList, NnsExpHeapHead, NnsExpMemBlockHead,
        NnsFndAllocatorFuncWire, NnsFndAllocatorWire, NnsFndHeapHead, NnsFndLink, NnsFndList,
    };

    #[test]
    fn native_pointer_abi_layout_is_self_consistent() {
        let mut values = [0_usize; 31];
        // SAFETY: values is a writable fixed-size array matching capacity.
        assert_eq!(
            unsafe { Arkeon_NnsExpHeapLayout(values.as_mut_ptr(), values.len()) },
            0
        );
        assert_eq!(values[0], size_of::<NnsFndHeapHead>());
        assert_eq!(values[1], align_of::<NnsFndHeapHead>());
        assert_eq!(values[2], offset_of!(NnsFndHeapHead, signature));
        assert_eq!(values[3], offset_of!(NnsFndHeapHead, link));
        assert_eq!(values[4], offset_of!(NnsFndHeapHead, child_list));
        assert_eq!(values[5], offset_of!(NnsFndHeapHead, heap_start));
        assert_eq!(values[6], offset_of!(NnsFndHeapHead, heap_end));
        assert_eq!(values[7], offset_of!(NnsFndHeapHead, attribute));
        assert_eq!(values[8], size_of::<NnsExpHeapHead>());
        assert_eq!(values[9], align_of::<NnsExpHeapHead>());
        assert_eq!(values[10], offset_of!(NnsExpHeapHead, free_list));
        assert_eq!(values[11], offset_of!(NnsExpHeapHead, used_list));
        assert_eq!(values[12], offset_of!(NnsExpHeapHead, group_id));
        assert_eq!(values[13], offset_of!(NnsExpHeapHead, feature));
        assert_eq!(values[14], size_of::<NnsExpMemBlockHead>());
        assert_eq!(values[15], align_of::<NnsExpMemBlockHead>());
        assert_eq!(values[16], offset_of!(NnsExpMemBlockHead, signature));
        assert_eq!(values[17], offset_of!(NnsExpMemBlockHead, attribute));
        assert_eq!(values[18], offset_of!(NnsExpMemBlockHead, block_size));
        assert_eq!(values[19], offset_of!(NnsExpMemBlockHead, prev));
        assert_eq!(values[20], offset_of!(NnsExpMemBlockHead, next));
        assert_eq!(values[21], size_of::<NnsFndAllocatorFuncWire>());
        assert_eq!(values[22], align_of::<NnsFndAllocatorFuncWire>());
        assert_eq!(values[23], offset_of!(NnsFndAllocatorFuncWire, alloc));
        assert_eq!(values[24], offset_of!(NnsFndAllocatorFuncWire, free));
        assert_eq!(values[25], size_of::<NnsFndAllocatorWire>());
        assert_eq!(values[26], align_of::<NnsFndAllocatorWire>());
        assert_eq!(values[27], offset_of!(NnsFndAllocatorWire, funcs));
        assert_eq!(values[28], offset_of!(NnsFndAllocatorWire, heap));
        assert_eq!(values[29], offset_of!(NnsFndAllocatorWire, heap_param1));
        assert_eq!(values[30], offset_of!(NnsFndAllocatorWire, heap_param2));
        let _ = (
            size_of::<NnsFndLink>(),
            size_of::<NnsFndList>(),
            size_of::<NnsExpBlockList>(),
        );
    }
}
