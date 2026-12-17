//! C ABI for Platinum's logical heap system, backed by the host Main arena.
//!
//! The public entry points follow Platinum's heap API ordering. Handles are
//! supplied by the Arkeon NNS ExpHeap layer and point into arena-owned blocks.
//! This is an original Rust compatibility implementation, not upstream heap.c.

use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use crate::platinum_heap_init::PlatinumHeapInitLayout;
use crate::platinum_heap_profile::{
    PLATINUM_APPLICATION_HEAP_SIZE, PLATINUM_DEBUG_HEAP_SIZE, PLATINUM_SAVE_HEAP_SIZE,
    PLATINUM_SYSTEM_HEAP_SIZE, PLATINUM_TOTAL_LOGICAL_HEAPS,
};

const OS_ARENA_MAIN: u32 = 0;
const OS_ARENA_MAINEX: u32 = 2;
const MEMORY_BLOCK_HEADER_SIZE: usize = 16;

/// Observer notified immediately before a valid Platinum heap payload is freed.
pub type PlatinumHeapFreeObserver = unsafe extern "C" fn(*mut c_void);

static HEAP_FREE_OBSERVER: OnceLock<Mutex<Option<PlatinumHeapFreeObserver>>> = OnceLock::new();

/// Installs the process-wide observer used by native resource sidecars.
///
/// Reinstalling the same function is idempotent. A different observer is
/// rejected so resource lifetime ownership cannot be silently replaced.
pub fn register_heap_free_observer(observer: PlatinumHeapFreeObserver) -> bool {
    let state = HEAP_FREE_OBSERVER.get_or_init(|| Mutex::new(None));
    let mut slot = state.lock().unwrap_or_else(PoisonError::into_inner);
    match *slot {
        Some(current) => current as usize == observer as usize,
        None => {
            *slot = Some(observer);
            true
        }
    }
}

fn notify_heap_free_observer(memory: *mut c_void) {
    let observer = HEAP_FREE_OBSERVER
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .to_owned();
    if let Some(observer) = observer {
        // SAFETY: observers are registered by the owning runtime and receive
        // only payloads whose private heap header and allocation count passed
        // validation immediately before the deallocation below.
        unsafe { observer(memory) };
    }
}

/// C-compatible root heap template passed to Platinum's Heap_InitSystem.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PlatinumHeapParamWire {
    /// Number of bytes reserved for this root heap backing.
    pub size: u32,
    /// Nitro OS arena identifier (Main=0, MainEx=2).
    pub arena: u32,
}

#[derive(Debug, Clone, Copy)]
struct HeapInfo {
    heap_handles: usize,
    parent_heap_handles: usize,
    subheap_raw_pointers: usize,
    allocation_counts: usize,
    heap_indices: usize,
    total_num_heaps: u16,
    n_templates: u16,
    max_heaps: u16,
    unallocated_heap_id: u16,
}

static HEAP_INFO: OnceLock<Mutex<Option<HeapInfo>>> = OnceLock::new();
static HEAP_ERRORS: AtomicU64 = AtomicU64::new(0);

fn lock_heap_info() -> MutexGuard<'static, Option<HeapInfo>> {
    HEAP_INFO
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

fn record_heap_error() {
    let _ = HEAP_ERRORS.try_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
        Some(value.saturating_add(1))
    });
}

unsafe extern "C" {
    fn OS_GetArenaLo(arena_id: u32) -> *mut c_void;
    fn OS_GetArenaHi(arena_id: u32) -> *mut c_void;
    fn OS_SetArenaLo(arena_id: u32, new_low: *mut c_void);
    fn OS_SetArenaHi(arena_id: u32, new_high: *mut c_void);
    fn OS_AllocFromMainArenaLo(size: u32, alignment: u32) -> *mut c_void;
    fn OS_AllocFromMainExArenaHi(size: u32, alignment: u32) -> *mut c_void;
    fn NNS_FndCreateExpHeapEx(start_address: *mut c_void, size: u32, opt_flag: u16) -> *mut c_void;
    fn NNS_FndDestroyExpHeap(heap: *mut c_void);
    fn NNS_FndAllocFromExpHeapEx(heap: *mut c_void, size: u32, alignment: i32) -> *mut c_void;
    fn NNS_FndFreeToExpHeap(heap: *mut c_void, memory: *mut c_void);
    fn NNS_FndGetTotalFreeSizeForExpHeap(heap: *mut c_void) -> u32;
    fn NNS_FndResizeForMBlockExpHeap(heap: *mut c_void, memory: *mut c_void, new_size: u32) -> u32;
    fn NNS_FndFindContainHeap(memory: *const c_void) -> *mut c_void;
    fn NNS_FndCheckForMBlockExpHeap(memory: *const c_void, heap: *mut c_void, opt_flag: u32)
    -> i32;
    fn Arkeon_NnsExpHeapCanDestroy(heap: *mut c_void) -> i32;
    fn NNS_FndInitAllocatorForExpHeap(allocator: *mut c_void, heap: *mut c_void, alignment: i32);
}

unsafe fn heap_handle_at(info: &HeapInfo, index: usize) -> *mut c_void {
    unsafe { *((info.heap_handles as *mut *mut c_void).add(index)) }
}

unsafe fn set_heap_handle(info: &HeapInfo, index: usize, heap: *mut c_void) {
    unsafe { *((info.heap_handles as *mut *mut c_void).add(index)) = heap };
}

unsafe fn parent_handle_at(info: &HeapInfo, index: usize) -> *mut c_void {
    unsafe { *((info.parent_heap_handles as *mut *mut c_void).add(index)) }
}

unsafe fn set_parent_handle(info: &HeapInfo, index: usize, heap: *mut c_void) {
    unsafe { *((info.parent_heap_handles as *mut *mut c_void).add(index)) = heap };
}

unsafe fn raw_backing_at(info: &HeapInfo, index: usize) -> *mut c_void {
    unsafe { *((info.subheap_raw_pointers as *mut *mut c_void).add(index)) }
}

unsafe fn set_raw_backing(info: &HeapInfo, index: usize, backing: *mut c_void) {
    unsafe { *((info.subheap_raw_pointers as *mut *mut c_void).add(index)) = backing };
}

unsafe fn heap_index_at(info: &HeapInfo, heap_id: usize) -> Option<usize> {
    if heap_id >= usize::from(info.total_num_heaps) {
        return None;
    }
    Some(unsafe { *((info.heap_indices as *const u8).add(heap_id)) as usize })
}

unsafe fn set_heap_index(info: &HeapInfo, heap_id: usize, index: u8) -> bool {
    if heap_id >= usize::from(info.total_num_heaps) {
        return false;
    }
    unsafe { *((info.heap_indices as *mut u8).add(heap_id)) = index };
    true
}

unsafe fn allocation_count_at(info: &HeapInfo, heap_id: usize) -> Option<u16> {
    if heap_id >= usize::from(info.total_num_heaps) {
        return None;
    }
    Some(unsafe { *((info.allocation_counts as *const u16).add(heap_id)) })
}

unsafe fn set_allocation_count(info: &HeapInfo, heap_id: usize, count: u16) -> bool {
    if heap_id >= usize::from(info.total_num_heaps) {
        return false;
    }
    unsafe { *((info.allocation_counts as *mut u16).add(heap_id)) = count };
    true
}

unsafe fn resolve_heap(info: &HeapInfo, heap_id: usize) -> Option<(*mut c_void, usize)> {
    let index = unsafe { heap_index_at(info, heap_id) }?;
    if index > usize::from(info.max_heaps) {
        return None;
    }
    let handle = unsafe { heap_handle_at(info, index) };
    (!handle.is_null()).then_some((handle, index))
}

fn rollback_arena_cursors(main_low: *mut c_void, main_ex_high: *mut c_void) {
    unsafe {
        if !main_low.is_null() {
            OS_SetArenaLo(OS_ARENA_MAIN, main_low);
        }
        if !main_ex_high.is_null() {
            OS_SetArenaHi(OS_ARENA_MAINEX, main_ex_high);
        }
    }
}

fn initialize_heap_system(
    templates: &[PlatinumHeapParamWire],
    total_num_heaps: u32,
    pre_size: u32,
) -> Result<HeapInfo, i32> {
    let template_count = u32::try_from(templates.len()).map_err(|_| -1)?;
    let layout = PlatinumHeapInitLayout::calculate(template_count, total_num_heaps, pre_size)
        .map_err(|_| -2)?;

    let main_low_before = unsafe { OS_GetArenaLo(OS_ARENA_MAIN) };
    let main_ex_high_before = unsafe { OS_GetArenaHi(OS_ARENA_MAINEX) };
    if main_low_before.is_null() {
        return Err(-3);
    }

    if layout.pre_size_aligned() != 0 {
        let pre = unsafe { OS_AllocFromMainArenaLo(layout.pre_size_aligned(), 4) };
        if pre.is_null() {
            rollback_arena_cursors(main_low_before, main_ex_high_before);
            return Err(-4);
        }
    }

    let metadata = unsafe {
        OS_AllocFromMainArenaLo(
            layout.metadata_size(),
            u32::from(layout.required_base_alignment()),
        )
    };
    if metadata.is_null()
        || !(metadata as usize).is_multiple_of(usize::from(layout.required_base_alignment()))
    {
        rollback_arena_cursors(main_low_before, main_ex_high_before);
        return Err(-5);
    }

    unsafe { ptr::write_bytes(metadata.cast::<u8>(), 0, layout.metadata_size() as usize) };

    let base = metadata as usize;
    let info = HeapInfo {
        heap_handles: base + layout.heap_handles().offset() as usize,
        parent_heap_handles: base + layout.parent_heap_handles().offset() as usize,
        subheap_raw_pointers: base + layout.subheap_raw_pointers().offset() as usize,
        allocation_counts: base + layout.allocation_counts().offset() as usize,
        heap_indices: base + layout.heap_indices().offset() as usize,
        total_num_heaps: layout.logical_heap_count(),
        n_templates: layout.template_count(),
        max_heaps: u16::from(layout.usable_heap_slots()),
        unallocated_heap_id: u16::from(layout.unallocated_heap_index()),
    };

    let usable = usize::from(layout.usable_heap_slots());
    let sentinel = layout.unallocated_heap_index();
    for heap_id in 0..usize::from(info.total_num_heaps) {
        unsafe {
            set_heap_index(&info, heap_id, sentinel);
            set_allocation_count(&info, heap_id, 0);
        }
    }
    for index in 0..=usable {
        unsafe { set_heap_handle(&info, index, ptr::null_mut()) };
    }
    for index in 0..usable {
        unsafe {
            set_parent_handle(&info, index, ptr::null_mut());
            set_raw_backing(&info, index, ptr::null_mut());
        }
    }

    let mut created_handles: Vec<*mut c_void> = Vec::with_capacity(templates.len());
    for (index, template) in templates.iter().enumerate() {
        let backing = if template.arena == OS_ARENA_MAINEX {
            unsafe { OS_AllocFromMainExArenaHi(template.size, 4) }
        } else {
            unsafe { OS_AllocFromMainArenaLo(template.size, 4) }
        };
        if backing.is_null() {
            for handle in created_handles
                .into_iter()
                .filter(|handle| !handle.is_null())
            {
                unsafe { NNS_FndDestroyExpHeap(handle) };
            }
            rollback_arena_cursors(main_low_before, main_ex_high_before);
            return Err(-6);
        }
        let handle = unsafe { NNS_FndCreateExpHeapEx(backing, template.size, 0) };
        unsafe {
            set_heap_handle(&info, index, handle);
            set_heap_index(&info, index, index as u8);
        }
        // A small backing is allowed to produce a null handle, as in the
        // upstream callsite. Platinum's 16-byte Debug root is such a case.
        created_handles.push(handle);
    }

    if usize::from(info.n_templates) > usable || usize::from(info.unallocated_heap_id) != usable {
        for handle in created_handles
            .into_iter()
            .filter(|handle| !handle.is_null())
        {
            unsafe { NNS_FndDestroyExpHeap(handle) };
        }
        rollback_arena_cursors(main_low_before, main_ex_high_before);
        return Err(-7);
    }

    Ok(info)
}

/// Initializes Platinum's heap tables and root backings with this host's pointer ABI.
///
/// # Safety
///
/// If template_count is nonzero, templates must point to at least that many
/// readable PlatinumHeapParamWire values.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Heap_InitSystem(
    templates: *const PlatinumHeapParamWire,
    template_count: u32,
    total_num_heaps: u32,
    pre_size: u32,
) {
    if template_count != 0 && templates.is_null() {
        record_heap_error();
        return;
    }
    let mut state = lock_heap_info();
    if state.is_some() {
        record_heap_error();
        return;
    }
    let mut copied = Vec::with_capacity(template_count as usize);
    for index in 0..template_count as usize {
        copied.push(unsafe { *templates.add(index) });
    }
    match initialize_heap_system(&copied, total_num_heaps, pre_size) {
        Ok(info) => *state = Some(info),
        Err(_) => record_heap_error(),
    }
}

/// Initializes the exact four root heaps declared by Platinum's startup profile.
///
/// This uses the same Main-arena backing already configured by the cartridge
/// loader. `pre_size` is the aligned value derived from Platinum's MD5
/// low-entropy digest rule and must be in the upstream 0..=256 range.
///
/// Returns 1 on success and 0 if the heap tables are already initialized or
/// any reservation/root-heap creation fails.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Arkeon_InitializePlatinumHeapSystem(pre_size: u32) -> i32 {
    if pre_size > 256 {
        record_heap_error();
        return 0;
    }

    let templates = [
        PlatinumHeapParamWire {
            size: PLATINUM_SYSTEM_HEAP_SIZE as u32,
            arena: OS_ARENA_MAIN,
        },
        PlatinumHeapParamWire {
            size: PLATINUM_SAVE_HEAP_SIZE as u32,
            arena: OS_ARENA_MAIN,
        },
        PlatinumHeapParamWire {
            size: PLATINUM_DEBUG_HEAP_SIZE as u32,
            arena: OS_ARENA_MAIN,
        },
        PlatinumHeapParamWire {
            size: PLATINUM_APPLICATION_HEAP_SIZE as u32,
            arena: OS_ARENA_MAIN,
        },
    ];

    let mut state = lock_heap_info();
    if state.is_some() {
        record_heap_error();
        return 0;
    }
    match initialize_heap_system(&templates, PLATINUM_TOTAL_LOGICAL_HEAPS, pre_size) {
        Ok(info) => {
            *state = Some(info);
            1
        }
        Err(_) => {
            record_heap_error();
            0
        }
    }
}

/// Reports whether Platinum's heap tables are initialized.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Arkeon_PlatinumHeapIsInitialized() -> i32 {
    if lock_heap_info().is_some() { 1 } else { 0 }
}

/// Returns the cumulative count of rejected Platinum heap API calls.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Arkeon_PlatinumHeapErrorCount() -> u64 {
    HEAP_ERRORS.load(Ordering::Relaxed)
}

/// Returns a current logical heap handle for C/Rust integration tests.
///
/// # Safety
///
/// The returned handle is borrowed from the active host arena. It must not be
/// dereferenced after arena teardown or after the corresponding child heap is
/// destroyed. The caller must not retain it across an arena reset.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Arkeon_PlatinumHeapHandle(heap_id: u32) -> *mut c_void {
    let state = lock_heap_info();
    let Some(info) = state.as_ref() else {
        return ptr::null_mut();
    };
    let Some((handle, _)) = (unsafe { resolve_heap(info, heap_id as usize) }) else {
        return ptr::null_mut();
    };
    handle
}

/// Invalidates the logical heap tables before an OS arena backing is released.
pub(crate) fn reset_for_host_arena_teardown() {
    *lock_heap_info() = None;
    HEAP_ERRORS.store(0, Ordering::Relaxed);
}

fn initialize_child(
    info: &HeapInfo,
    parent_id: u32,
    child_id: u32,
    size: u32,
    alignment: i32,
) -> bool {
    let parent_id = parent_id as usize;
    let child_id = child_id as usize;
    if child_id >= usize::from(info.total_num_heaps)
        || unsafe { heap_index_at(info, child_id) } != Some(usize::from(info.unallocated_heap_id))
    {
        return false;
    }
    let Some((parent_handle, _)) = (unsafe { resolve_heap(info, parent_id) }) else {
        return false;
    };

    let backing = unsafe { NNS_FndAllocFromExpHeapEx(parent_handle, size, alignment) };
    if backing.is_null() {
        return false;
    }
    let child_handle = unsafe { NNS_FndCreateExpHeapEx(backing, size, 0) };
    if child_handle.is_null() {
        unsafe { NNS_FndFreeToExpHeap(parent_handle, backing) };
        return false;
    }

    let start = usize::from(info.n_templates);
    let end = usize::from(info.max_heaps);
    let free_slot = (start..end).find(|index| unsafe { heap_handle_at(info, *index).is_null() });
    let Some(slot) = free_slot else {
        unsafe {
            NNS_FndDestroyExpHeap(child_handle);
            NNS_FndFreeToExpHeap(parent_handle, backing);
        }
        return false;
    };

    unsafe {
        set_heap_handle(info, slot, child_handle);
        set_parent_handle(info, slot, parent_handle);
        set_raw_backing(info, slot, backing);
        set_heap_index(info, child_id, slot as u8);
    }
    true
}

/// Creates a logical child heap from the low side of its parent.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Heap_Create(parent: u32, child: u32, size: u32) -> i32 {
    let state = lock_heap_info();
    let Some(info) = state.as_ref() else {
        record_heap_error();
        return 0;
    };
    if initialize_child(info, parent, child, size, 4) {
        1
    } else {
        record_heap_error();
        0
    }
}

/// Creates a logical child heap from the high side of its parent.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Heap_CreateAtEnd(parent: u32, child: u32, size: u32) -> i32 {
    let state = lock_heap_info();
    let Some(info) = state.as_ref() else {
        record_heap_error();
        return 0;
    };
    if initialize_child(info, parent, child, size, -4) {
        1
    } else {
        record_heap_error();
        0
    }
}

unsafe fn allocate_for_heap(
    info: &HeapInfo,
    heap_id: usize,
    size: u32,
    alignment: i32,
) -> *mut c_void {
    let Some((handle, _)) = (unsafe { resolve_heap(info, heap_id) }) else {
        return ptr::null_mut();
    };
    let Some(total_size) = (size as usize).checked_add(MEMORY_BLOCK_HEADER_SIZE) else {
        return ptr::null_mut();
    };
    let Ok(total_size) = u32::try_from(total_size) else {
        return ptr::null_mut();
    };
    let header = unsafe { NNS_FndAllocFromExpHeapEx(handle, total_size, alignment) };
    if header.is_null() {
        return ptr::null_mut();
    }
    let count = unsafe { allocation_count_at(info, heap_id) }.unwrap_or(u16::MAX);
    let Some(next_count) = count.checked_add(1) else {
        unsafe { NNS_FndFreeToExpHeap(handle, header) };
        return ptr::null_mut();
    };
    unsafe {
        ptr::write_bytes(header.cast::<u8>(), 0, MEMORY_BLOCK_HEADER_SIZE);
        *((header.cast::<u8>()).add(12)) = heap_id as u8;
        set_allocation_count(info, heap_id, next_count);
        header
            .cast::<u8>()
            .add(MEMORY_BLOCK_HEADER_SIZE)
            .cast::<c_void>()
    }
}

/// Allocates a logical Platinum heap payload from its low side.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Heap_Alloc(heap_id: u32, size: u32) -> *mut c_void {
    let state = lock_heap_info();
    let Some(info) = state.as_ref() else {
        record_heap_error();
        return ptr::null_mut();
    };
    let result = unsafe { allocate_for_heap(info, heap_id as usize, size, 4) };
    if result.is_null() {
        record_heap_error();
    }
    result
}

/// Allocates a logical Platinum heap payload from its high side.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Heap_AllocAtEnd(heap_id: u32, size: u32) -> *mut c_void {
    let state = lock_heap_info();
    let Some(info) = state.as_ref() else {
        record_heap_error();
        return ptr::null_mut();
    };
    let result = unsafe { allocate_for_heap(info, heap_id as usize, size, -4) };
    if result.is_null() {
        record_heap_error();
    }
    result
}

unsafe fn free_from_heap(info: &HeapInfo, heap_id: usize, memory: *mut c_void) -> bool {
    if memory.is_null() || heap_id >= usize::from(info.total_num_heaps) {
        return false;
    }
    let Some((handle, _)) = (unsafe { resolve_heap(info, heap_id) }) else {
        return false;
    };
    let Some(header_address) = (memory as usize).checked_sub(MEMORY_BLOCK_HEADER_SIZE) else {
        return false;
    };
    let header = header_address as *mut c_void;
    if unsafe { NNS_FndCheckForMBlockExpHeap(header, handle, 0) } == 0 {
        return false;
    }
    if unsafe { *((header.cast::<u8>()).add(12)) } as usize != heap_id {
        return false;
    }
    let count = unsafe { allocation_count_at(info, heap_id) }.unwrap_or_default();
    if count == 0 {
        return false;
    }
    notify_heap_free_observer(memory);
    unsafe {
        NNS_FndFreeToExpHeap(handle, header);
        set_allocation_count(info, heap_id, count - 1);
    }
    true
}

/// Frees a payload using the logical ID stored in its private MemoryBlock.
///
/// # Safety
///
/// memory must be a live payload pointer previously returned by Heap_Alloc or
/// Heap_AllocAtEnd and must not have been freed already.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Heap_Free(memory: *mut c_void) {
    if memory.is_null() {
        record_heap_error();
        return;
    }
    let Some(header_address) = (memory as usize).checked_sub(MEMORY_BLOCK_HEADER_SIZE) else {
        record_heap_error();
        return;
    };
    let header = header_address as *const c_void;
    let containing_heap = unsafe { NNS_FndFindContainHeap(header) };
    if containing_heap.is_null()
        || unsafe { NNS_FndCheckForMBlockExpHeap(header, containing_heap, 0) } == 0
    {
        record_heap_error();
        return;
    }
    let heap_id = unsafe { *((header.cast::<u8>()).add(12)) } as usize;
    let state = lock_heap_info();
    let Some(info) = state.as_ref() else {
        record_heap_error();
        return;
    };
    if !unsafe { free_from_heap(info, heap_id, memory) } {
        record_heap_error();
    }
}

/// Frees a payload after verifying the supplied logical ID.
///
/// # Safety
///
/// memory must be a live payload pointer allocated from heap_id and must not
/// have been freed already.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Heap_FreeExplicit(heap_id: u32, memory: *mut c_void) {
    let state = lock_heap_info();
    let Some(info) = state.as_ref() else {
        record_heap_error();
        return;
    };
    if !unsafe { free_from_heap(info, heap_id as usize, memory) } {
        record_heap_error();
    }
}

/// Destroys a logical child heap and returns its raw backing to the parent.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Heap_Destroy(heap_id: u32) {
    let state = lock_heap_info();
    let Some(info) = state.as_ref() else {
        record_heap_error();
        return;
    };
    let Some(index) = (unsafe { heap_index_at(info, heap_id as usize) }) else {
        record_heap_error();
        return;
    };
    if index < usize::from(info.n_templates) || index >= usize::from(info.max_heaps) {
        record_heap_error();
        return;
    }
    let handle = unsafe { heap_handle_at(info, index) };
    let parent = unsafe { parent_handle_at(info, index) };
    let backing = unsafe { raw_backing_at(info, index) };
    if handle.is_null()
        || parent.is_null()
        || backing.is_null()
        || unsafe { Arkeon_NnsExpHeapCanDestroy(handle) } == 0
    {
        record_heap_error();
        return;
    }
    unsafe {
        NNS_FndDestroyExpHeap(handle);
        NNS_FndFreeToExpHeap(parent, backing);
        set_heap_handle(info, index, ptr::null_mut());
        set_parent_handle(info, index, ptr::null_mut());
        set_raw_backing(info, index, ptr::null_mut());
        set_heap_index(info, heap_id as usize, info.unallocated_heap_id as u8);
    }
}

/// Returns total free bytes in a logical Platinum heap.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn HeapExp_FndGetTotalFreeSize(heap_id: u32) -> u32 {
    let state = lock_heap_info();
    let Some(info) = state.as_ref() else {
        record_heap_error();
        return 0;
    };
    let Some((handle, _)) = (unsafe { resolve_heap(info, heap_id as usize) }) else {
        record_heap_error();
        return 0;
    };
    unsafe { NNS_FndGetTotalFreeSizeForExpHeap(handle) }
}

/// Initializes an NNS ExpHeap allocator from a logical Platinum heap ID.
///
/// # Safety
///
/// allocator must point to writable, properly aligned NNSFndAllocator storage.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn HeapExp_FndInitAllocator(
    allocator: *mut c_void,
    heap_id: u32,
    alignment: i32,
) {
    let state = lock_heap_info();
    let Some(info) = state.as_ref() else {
        record_heap_error();
        return;
    };
    let Some((handle, _)) = (unsafe { resolve_heap(info, heap_id as usize) }) else {
        record_heap_error();
        return;
    };
    unsafe { NNS_FndInitAllocatorForExpHeap(allocator, handle, alignment) };
}

/// Shrinks an existing payload while preserving its returned pointer.
///
/// # Safety
///
/// memory must be a live payload pointer previously returned by a Platinum
/// heap allocator. This function only supports shrinking or preserving size.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Heap_Realloc(memory: *mut c_void, new_size: u32) {
    if memory.is_null() {
        record_heap_error();
        return;
    }
    let Some(header_address) = (memory as usize).checked_sub(MEMORY_BLOCK_HEADER_SIZE) else {
        record_heap_error();
        return;
    };
    let header = header_address as *mut c_void;
    let containing_heap = unsafe { NNS_FndFindContainHeap(header) };
    if containing_heap.is_null()
        || unsafe { NNS_FndCheckForMBlockExpHeap(header, containing_heap, 0) } == 0
    {
        record_heap_error();
        return;
    }
    let heap_id = unsafe { *((header.cast::<u8>()).add(12)) } as usize;
    let Some(requested_size) = (new_size as usize)
        .checked_add(MEMORY_BLOCK_HEADER_SIZE)
        .and_then(|size| u32::try_from(size).ok())
    else {
        record_heap_error();
        return;
    };
    let current_size = unsafe { crate::nns_exp_heap::NNS_FndGetSizeForMBlockExpHeap(header) };
    if requested_size > current_size {
        record_heap_error();
        return;
    }
    let state = lock_heap_info();
    let Some(info) = state.as_ref() else {
        record_heap_error();
        return;
    };
    if unsafe { resolve_heap(info, heap_id) }.is_none()
        || unsafe { NNS_FndResizeForMBlockExpHeap(containing_heap, header, requested_size) } == 0
    {
        record_heap_error();
    }
}

/// Compatibility dummy used by Platinum's zero-count diagnostic path.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn GF_heap_c_dummy_return_true(_heap_id: u32) -> i32 {
    1
}
