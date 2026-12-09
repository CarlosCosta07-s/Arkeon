//! C ABI for the host-owned Nitro Main/MainEx arena cursors.
//!
//! The loader configures the backing capacities before OS_Init. The game sees
//! stable native pointers into those backing regions; the host must keep this
//! arena state alive and single-thread its use with the Nitro run token.

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use crate::os_arena::{OsArenaAllocation, OsArenaId, OsArenaManager, OsArenaSide};
use crate::platinum_arm9_memory::{
    PLATINUM_ARM9_MAIN_ARENA_ALIGNMENT, PlatinumArm9MainArenaBounds,
};
use crate::shared_memory::SharedMemoryBacking;

const OS_ARENA_MAIN_ID: u32 = 0;
const OS_ARENA_MAINEX_ID: u32 = 2;

#[derive(Debug, Default)]
struct OsArenaHostState {
    manager: OsArenaManager,
    low_allocations: BTreeMap<OsArenaId, Vec<OsArenaAllocation>>,
    high_allocations: BTreeMap<OsArenaId, Vec<OsArenaAllocation>>,
    initialized: bool,
    main_ex_enabled: bool,
    main_ex_initialized: bool,
    main_ex_active: bool,
    invalid_calls: u64,
}

impl OsArenaHostState {
    fn arena_id(id: u32) -> Option<OsArenaId> {
        match id {
            OS_ARENA_MAIN_ID => Some(OsArenaId::Main),
            OS_ARENA_MAINEX_ID => Some(OsArenaId::MainEx),
            _ => None,
        }
    }

    fn record_invalid_call(&mut self) {
        self.invalid_calls = self.invalid_calls.saturating_add(1);
    }

    fn pointer_at(&self, id: u32, high: bool) -> *mut u8 {
        let Some(arena_id) = Self::arena_id(id) else {
            return std::ptr::null_mut();
        };
        if arena_id == OsArenaId::MainEx && !self.main_ex_active {
            return std::ptr::null_mut();
        }
        let Ok(stats) = self.manager.stats(arena_id) else {
            return std::ptr::null_mut();
        };
        let Ok(base) = self.manager.base_pointer(arena_id) else {
            return std::ptr::null_mut();
        };
        let offset = if high {
            stats.high_cursor()
        } else {
            stats.low_cursor()
        };
        // SAFETY: cursor offsets are maintained within the registered region.
        unsafe { base.add(offset) }
    }

    fn allocation_pointer(
        &mut self,
        arena_id: OsArenaId,
        side: OsArenaSide,
        size: usize,
        alignment: usize,
    ) -> *mut u8 {
        if !self.initialized || size == 0 || !alignment.is_power_of_two() {
            self.record_invalid_call();
            return std::ptr::null_mut();
        }
        if arena_id == OsArenaId::MainEx && !self.main_ex_active {
            return std::ptr::null_mut();
        }

        // Host-native C structs can contain pointer fields wider than the
        // original 32-bit DS ABI. Keep every exposed allocation aligned for
        // the host pointer ABI even when Platinum asks NitroSDK for 4 bytes.
        let alignment = alignment.max(std::mem::align_of::<usize>());

        // Nitro's low-side allocator rounds the next low boundary up to the
        // requested alignment after reserving the requested payload.
        let reserved_size = match side {
            OsArenaSide::Low => match align_up(size, alignment) {
                Some(size) => size,
                None => {
                    self.record_invalid_call();
                    return std::ptr::null_mut();
                }
            },
            OsArenaSide::High => size,
        };

        let allocation = match side {
            OsArenaSide::Low => self
                .manager
                .allocate_low(arena_id, reserved_size, alignment),
            OsArenaSide::High => self
                .manager
                .allocate_high(arena_id, reserved_size, alignment),
        };
        let allocation = match allocation {
            Ok(allocation) => allocation,
            Err(_) => {
                self.record_invalid_call();
                return std::ptr::null_mut();
            }
        };

        let pointer = match self.manager.memory_view(allocation) {
            Ok(view) => view
                .with_bytes_mut(|bytes| bytes.as_mut_ptr())
                .unwrap_or(std::ptr::null_mut()),
            Err(_) => std::ptr::null_mut(),
        };
        if pointer.is_null() {
            let _ = self.manager.release(allocation);
            self.record_invalid_call();
            return std::ptr::null_mut();
        }

        match side {
            OsArenaSide::Low => self
                .low_allocations
                .entry(arena_id)
                .or_default()
                .push(allocation),
            OsArenaSide::High => self
                .high_allocations
                .entry(arena_id)
                .or_default()
                .push(allocation),
        }
        pointer
    }

    fn set_cursor(
        &mut self,
        arena_id: OsArenaId,
        side: OsArenaSide,
        target_offset: usize,
    ) -> Result<(), ()> {
        let stats = self.manager.stats(arena_id).map_err(|_| ())?;
        if target_offset > stats.capacity() {
            return Err(());
        }

        match side {
            OsArenaSide::Low => {
                if target_offset > stats.high_cursor() {
                    return Err(());
                }
                let allocations = self.low_allocations.entry(arena_id).or_default();
                let mut cursor = stats.low_cursor();
                while cursor > target_offset {
                    let allocation = allocations.pop().ok_or(())?;
                    self.manager.release(allocation).map_err(|_| ())?;
                    cursor = self.manager.stats(arena_id).map_err(|_| ())?.low_cursor();
                }
                if cursor < target_offset {
                    let allocation = self
                        .manager
                        .allocate_low(arena_id, target_offset - cursor, 1)
                        .map_err(|_| ())?;
                    allocations.push(allocation);
                }
            }
            OsArenaSide::High => {
                if target_offset < stats.low_cursor() {
                    return Err(());
                }
                let allocations = self.high_allocations.entry(arena_id).or_default();
                let mut cursor = stats.high_cursor();
                while cursor < target_offset {
                    let allocation = allocations.pop().ok_or(())?;
                    self.manager.release(allocation).map_err(|_| ())?;
                    cursor = self.manager.stats(arena_id).map_err(|_| ())?.high_cursor();
                }
                if cursor > target_offset {
                    let allocation = self
                        .manager
                        .allocate_high(arena_id, cursor - target_offset, 1)
                        .map_err(|_| ())?;
                    allocations.push(allocation);
                }
            }
        }
        Ok(())
    }

    fn set_pointer(&mut self, id: u32, side: OsArenaSide, pointer: *mut u8) {
        let Some(arena_id) = Self::arena_id(id) else {
            self.record_invalid_call();
            return;
        };
        if !self.initialized {
            self.record_invalid_call();
            return;
        }
        if arena_id == OsArenaId::MainEx && !self.main_ex_active {
            if pointer.is_null() {
                return;
            }
            self.record_invalid_call();
            return;
        }
        if pointer.is_null() {
            self.record_invalid_call();
            return;
        }

        let Ok(base) = self.manager.base_pointer(arena_id) else {
            self.record_invalid_call();
            return;
        };
        let target = (pointer as usize).checked_sub(base as usize);
        let Some(target) = target else {
            self.record_invalid_call();
            return;
        };
        if self.set_cursor(arena_id, side, target).is_err() {
            self.record_invalid_call();
        }
    }
}

fn align_up(value: usize, alignment: usize) -> Option<usize> {
    value
        .checked_add(alignment - 1)
        .map(|aligned| aligned & !(alignment - 1))
}

static HOST_ARENAS: OnceLock<Mutex<OsArenaHostState>> = OnceLock::new();

fn lock_host_arenas() -> MutexGuard<'static, OsArenaHostState> {
    HOST_ARENAS
        .get_or_init(|| Mutex::new(OsArenaHostState::default()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// Configures a native backing region before OS_InitArena/OS_Init.
///
/// The runtime loader supplies the size computed from the current Platinum
/// image's memory layout. Only ARM9 Main (0) and MainEx (2) are represented by
/// this host service at present; a missing MainEx arena remains unavailable.
///
/// Returns 1 on success and 0 for an invalid ID, size, alignment, duplicate,
/// or a configuration attempt after OS_InitArena.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Arkeon_ConfigureHostArena(
    arena_id: u32,
    capacity: u32,
    base_alignment: u32,
) -> i32 {
    let Some(id) = OsArenaHostState::arena_id(arena_id) else {
        return 0;
    };
    let mut state = lock_host_arenas();
    if state.initialized || capacity == 0 || base_alignment == 0 {
        return 0;
    }
    if state
        .manager
        .add_arena(id, capacity as usize, base_alignment as usize)
        .is_err()
    {
        return 0;
    }
    1
}

/// Configures the host Main arena from Platinum's resolved linker symbol.
///
/// `main_arena_low` must be the generated `SDK_MAIN_ARENA_LO` /
/// `SDK_SECTION_ARENA_START` value from the pinned Platinum link map, or a
/// reconstruction from final ARM9/overlay metadata using the same linker rules.
/// The high boundary is fixed at `0x023E0000` by SDK_4M + SDK_TS.
/// The capacity must hold the worst-case digest-derived preSize and the
/// known early InitSystem allocations before OS_InitArena is entered.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Arkeon_ConfigurePlatinumMainArena(
    main_arena_low: u32,
    main_arena_high: u32,
    base_alignment: u32,
) -> i32 {
    let Ok(bounds) = PlatinumArm9MainArenaBounds::new(main_arena_low, main_arena_high) else {
        return 0;
    };
    if base_alignment < PLATINUM_ARM9_MAIN_ARENA_ALIGNMENT
        || !base_alignment.is_power_of_two()
        || bounds.validate_known_bootstrap(256).is_err()
    {
        return 0;
    }
    Arkeon_ConfigureHostArena(OS_ARENA_MAIN_ID, bounds.capacity(), base_alignment)
}

/// Rebinds the configured Main arena to the exact backing mapped by GuestMemorySession.
///
/// Must run after the loader maps Main RAM and before OS_InitArena or any
/// arena allocation. This replaces the temporary capacity-only backing with
/// a subrange of the guest's real 4 MiB Main RAM storage.
pub fn bind_platinum_main_arena_backing(backing: SharedMemoryBacking) -> bool {
    let mut state = lock_host_arenas();
    if state.initialized {
        return false;
    }
    state
        .manager
        .replace_arena_backing(OsArenaId::Main, backing)
        .is_ok()
}

/// Initializes the configured Main/MainEx arena cursor table once.
///
/// A native bootstrap must configure Main from the current game's actual
/// ARM9 memory layout before OS_Init calls this function. This implementation
/// intentionally does not borrow Eidos/Black's linker addresses for Platinum.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_InitArena() {
    let mut state = lock_host_arenas();
    if state.initialized {
        return;
    }
    if !state.manager.contains_arena(OsArenaId::Main) {
        state.record_invalid_call();
        return;
    }
    state.main_ex_active = false;
    state.main_ex_initialized = false;
    state.initialized = true;
}

/// Initializes the ARM9 MainEx arena after OS_InitArena and OS_InitLock.
///
/// NitroSDK starts with MainEx disabled in the SDK_4M build. The region only
/// becomes visible when OS_EnableMainExArena was called before OS_InitArena
/// and the host supplied a corresponding backing. Platinum does not enable it.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_InitArenaEx() {
    let mut state = lock_host_arenas();
    if !state.initialized {
        state.record_invalid_call();
        return;
    }
    if state.main_ex_initialized {
        return;
    }

    state.main_ex_initialized = true;
    state.main_ex_active = state.main_ex_enabled && state.manager.contains_arena(OsArenaId::MainEx);
}

/// Enables the MainEx arena before OS_InitArena, matching NitroSDK's API.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_EnableMainExArena() {
    let mut state = lock_host_arenas();
    if state.initialized {
        state.record_invalid_call();
        return;
    }
    state.main_ex_enabled = true;
}

/// Disables the MainEx arena before OS_InitArena, matching NitroSDK's API.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_DisableMainExArena() {
    let mut state = lock_host_arenas();
    if state.initialized {
        state.record_invalid_call();
        return;
    }
    state.main_ex_enabled = false;
}

/// Reports whether a supported arena has a stable host backing region.
///
/// This is a read-only loader diagnostic; it does not initialize the arena.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Arkeon_HostArenaIsConfigured(arena_id: u32) -> i32 {
    let Some(id) = OsArenaHostState::arena_id(arena_id) else {
        return 0;
    };
    if lock_host_arenas().manager.contains_arena(id) {
        1
    } else {
        0
    }
}

/// Reports whether OS_InitArena accepted the configured Main arena.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Arkeon_HostArenaIsInitialized() -> i32 {
    if lock_host_arenas().initialized { 1 } else { 0 }
}

/// Returns the configured capacity in bytes, or zero for an unsupported or absent arena.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Arkeon_HostArenaCapacity(arena_id: u32) -> u32 {
    let Some(id) = OsArenaHostState::arena_id(arena_id) else {
        return 0;
    };
    let state = lock_host_arenas();
    let Ok(stats) = state.manager.stats(id) else {
        return 0;
    };
    u32::try_from(stats.capacity()).unwrap_or(u32::MAX)
}

/// Returns the number of invalid operations recorded by the host arena service.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Arkeon_HostArenaInvalidCallCount() -> u64 {
    lock_host_arenas().invalid_calls
}

/// Returns the lower boundary pointer for a supported arena ID.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_GetArenaLo(arena_id: u32) -> *mut c_void {
    lock_host_arenas()
        .pointer_at(arena_id, false)
        .cast::<c_void>()
}

/// Returns the upper boundary pointer for a supported arena ID.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_GetArenaHi(arena_id: u32) -> *mut c_void {
    lock_host_arenas()
        .pointer_at(arena_id, true)
        .cast::<c_void>()
}

/// Repositions the low cursor, releasing tracked top reservations when moved back.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_SetArenaLo(arena_id: u32, new_low: *mut c_void) {
    lock_host_arenas().set_pointer(arena_id, OsArenaSide::Low, new_low.cast());
}

/// Repositions the high cursor, releasing tracked top reservations when moved back.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_SetArenaHi(arena_id: u32, new_high: *mut c_void) {
    lock_host_arenas().set_pointer(arena_id, OsArenaSide::High, new_high.cast());
}

/// Reserves a region from the low end of a configured arena.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_AllocFromArenaLo(arena_id: u32, size: u32, alignment: u32) -> *mut c_void {
    let Some(id) = OsArenaHostState::arena_id(arena_id) else {
        return std::ptr::null_mut();
    };
    lock_host_arenas()
        .allocation_pointer(id, OsArenaSide::Low, size as usize, alignment as usize)
        .cast::<c_void>()
}

/// Reserves a region from the high end of a configured arena.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_AllocFromArenaHi(arena_id: u32, size: u32, alignment: u32) -> *mut c_void {
    let Some(id) = OsArenaHostState::arena_id(arena_id) else {
        return std::ptr::null_mut();
    };
    lock_host_arenas()
        .allocation_pointer(id, OsArenaSide::High, size as usize, alignment as usize)
        .cast::<c_void>()
}

/// C convenience wrapper for OS_ARENA_MAIN.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_AllocFromMainArenaLo(size: u32, alignment: u32) -> *mut c_void {
    OS_AllocFromArenaLo(OS_ARENA_MAIN_ID, size, alignment)
}

/// C convenience wrapper for OS_ARENA_MAIN.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_AllocFromMainArenaHi(size: u32, alignment: u32) -> *mut c_void {
    OS_AllocFromArenaHi(OS_ARENA_MAIN_ID, size, alignment)
}

/// C convenience wrapper for OS_ARENA_MAINEX.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_AllocFromMainExArenaLo(size: u32, alignment: u32) -> *mut c_void {
    OS_AllocFromArenaLo(OS_ARENA_MAINEX_ID, size, alignment)
}

/// C convenience wrapper for OS_ARENA_MAINEX.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_AllocFromMainExArenaHi(size: u32, alignment: u32) -> *mut c_void {
    OS_AllocFromArenaHi(OS_ARENA_MAINEX_ID, size, alignment)
}

/// C convenience wrapper for OS_ARENA_MAIN.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_GetMainArenaLo() -> *mut c_void {
    OS_GetArenaLo(OS_ARENA_MAIN_ID)
}

/// C convenience wrapper for OS_ARENA_MAIN.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_GetMainArenaHi() -> *mut c_void {
    OS_GetArenaHi(OS_ARENA_MAIN_ID)
}

/// C convenience wrapper for OS_ARENA_MAINEX.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_GetMainExArenaLo() -> *mut c_void {
    OS_GetArenaLo(OS_ARENA_MAINEX_ID)
}

/// C convenience wrapper for OS_ARENA_MAINEX.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_GetMainExArenaHi() -> *mut c_void {
    OS_GetArenaHi(OS_ARENA_MAINEX_ID)
}

/// Returns the number of invalid host arena calls for diagnostics.
#[must_use]
pub fn invalid_host_arena_call_count() -> u64 {
    lock_host_arenas().invalid_calls
}

/// Resets the host arena service and invalidates every pointer it returned.
///
/// # Safety
///
/// The caller must ensure that no C/game code, task, heap, callback, or host
/// thread retains or accesses any pointer returned by this service. If a
/// Platinum System prefix was bound, that object must also remain alive until
/// this function unbinds and clears its four task-manager fields. It is a
/// test/teardown hook, not part of the NitroSDK API.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Arkeon_ResetHostArenas() {
    crate::sys_task_ffi::Arkeon_UnbindSysTaskManagers();
    *lock_host_arenas() = OsArenaHostState::default();
    crate::platinum_heap_ffi::reset_for_host_arena_teardown();
    crate::nns_exp_heap::reset_for_host_arena_teardown();
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::{OS_ARENA_MAINEX_ID, OsArenaHostState};
    use crate::os_arena::{OsArenaId, OsArenaSide};
    use crate::shared_memory::SharedMemoryBacking;

    static HOST_ARENA_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn platinum_linker_bounds_configure_and_initialize_main_arena() {
        use super::{
            Arkeon_ConfigurePlatinumMainArena, Arkeon_HostArenaCapacity,
            Arkeon_HostArenaIsInitialized, Arkeon_ResetHostArenas, OS_ARENA_MAIN_ID,
            OS_AllocFromMainArenaLo, OS_InitArena,
        };
        let _guard = HOST_ARENA_TEST_LOCK.lock().unwrap();
        use crate::platinum_arm9_memory::PLATINUM_ARM9_MAIN_ARENA_HI;

        // SAFETY: this test exclusively resets and owns the process-global host arena.
        unsafe { Arkeon_ResetHostArenas() };
        assert_eq!(
            Arkeon_ConfigurePlatinumMainArena(0x0210_0000, 0x0240_0000, 32),
            0
        );
        assert_eq!(
            Arkeon_ConfigurePlatinumMainArena(0x0210_0000, PLATINUM_ARM9_MAIN_ARENA_HI, 16),
            0
        );
        assert_eq!(
            Arkeon_ConfigurePlatinumMainArena(0x0210_0000, PLATINUM_ARM9_MAIN_ARENA_HI, 32),
            1
        );
        assert_eq!(Arkeon_HostArenaCapacity(OS_ARENA_MAIN_ID), 0x002E_0000);
        assert_eq!(Arkeon_HostArenaIsInitialized(), 0);

        OS_InitArena();
        assert_eq!(Arkeon_HostArenaIsInitialized(), 1);
        assert!(!OS_AllocFromMainArenaLo(32, 4).is_null());

        // SAFETY: all test allocations are complete and no views are retained.
        unsafe { Arkeon_ResetHostArenas() };
    }

    #[test]
    fn nitro_main_arena_pointer_aliases_the_guest_memory_backing() {
        use super::{
            Arkeon_ConfigurePlatinumMainArena, Arkeon_ResetHostArenas, OS_AllocFromMainArenaLo,
            OS_InitArena, bind_platinum_main_arena_backing,
        };
        use crate::platinum_arm9_memory::PLATINUM_ARM9_MAIN_ARENA_HI;

        let _guard = HOST_ARENA_TEST_LOCK.lock().unwrap();
        // SAFETY: this test exclusively owns the process-global arena service.
        unsafe { Arkeon_ResetHostArenas() };
        let main_low = 0x0210_0000;
        let capacity = (PLATINUM_ARM9_MAIN_ARENA_HI - main_low) as usize;
        assert_eq!(
            Arkeon_ConfigurePlatinumMainArena(main_low, PLATINUM_ARM9_MAIN_ARENA_HI, 32,),
            1
        );

        let guest_ram = SharedMemoryBacking::try_new(capacity + 0x1000, 64)
            .expect("backing Main RAM sintético");
        let arena_view = guest_ram
            .subrange(0x1000, capacity)
            .expect("subfaixa Main Arena");
        assert!(bind_platinum_main_arena_backing(arena_view));
        OS_InitArena();

        let allocation = OS_AllocFromMainArenaLo(32, 4);
        assert!(!allocation.is_null());
        // SAFETY: the allocator returned 32 live bytes from the just-bound
        // shared backing; this test owns the global arena until reset below.
        unsafe { allocation.cast::<u8>().write(0x7B) };
        guest_ram
            .with_bytes(|bytes| assert_eq!(bytes[0x1000], 0x7B))
            .expect("guest Main RAM observes Nitro arena write");

        // SAFETY: no allocations or pointers escape this test.
        unsafe { Arkeon_ResetHostArenas() };
    }

    #[test]
    fn platinum_heap_and_system_managers_share_the_guest_main_ram_backing() {
        use std::ffi::c_void;

        use super::{
            Arkeon_ConfigurePlatinumMainArena, Arkeon_ResetHostArenas, OS_InitArena,
            bind_platinum_main_arena_backing,
        };
        use crate::platinum_arm9_memory::PLATINUM_ARM9_MAIN_ARENA_HI;
        use crate::platinum_heap_ffi::{
            Arkeon_InitializePlatinumHeapSystem, Arkeon_PlatinumHeapHandle,
            Arkeon_PlatinumHeapIsInitialized,
        };
        use crate::shared_memory::SharedMemoryBacking;
        use crate::sys_task_ffi::{
            Arkeon_InitializePlatinumSystemTaskManagers, SysTaskWire, SysTask_Done, SysTask_Start,
        };

        #[repr(C)]
        struct TestSystemPrefix {
            vblank_callback: Option<extern "C" fn(*mut c_void)>,
            vblank_callback_data: *mut c_void,
            hblank_callback: Option<extern "C" fn(*mut c_void)>,
            hblank_callback_data: *mut c_void,
            dummy_callback_10: Option<extern "C" fn()>,
            dummy_callback_14: Option<extern "C" fn()>,
            main: *mut crate::sys_task_ffi::SysTaskManagerWire,
            vblank: *mut crate::sys_task_ffi::SysTaskManagerWire,
            post_vblank: *mut crate::sys_task_ffi::SysTaskManagerWire,
            print: *mut crate::sys_task_ffi::SysTaskManagerWire,
        }

        extern "C" fn no_op_task(_task: *mut SysTaskWire, _parameter: *mut c_void) {}

        let _guard = HOST_ARENA_TEST_LOCK.lock().unwrap();
        // SAFETY: this test exclusively owns the process-global services.
        unsafe { Arkeon_ResetHostArenas() };

        let main_low = 0x0210_0000;
        let capacity = (PLATINUM_ARM9_MAIN_ARENA_HI - main_low) as usize;
        assert_eq!(
            Arkeon_ConfigurePlatinumMainArena(main_low, PLATINUM_ARM9_MAIN_ARENA_HI, 32,),
            1
        );

        let guest_ram = SharedMemoryBacking::try_new(capacity + 0x1000, 64)
            .expect("backing guest Main RAM");
        let arena_view = guest_ram
            .subrange(0x1000, capacity)
            .expect("subrange for Main Arena");
        assert!(bind_platinum_main_arena_backing(arena_view));
        OS_InitArena();

        assert_eq!(Arkeon_InitializePlatinumHeapSystem(0), 1);
        assert_eq!(Arkeon_PlatinumHeapIsInitialized(), 1);

        let mut system = TestSystemPrefix {
            vblank_callback: None,
            vblank_callback_data: std::ptr::null_mut(),
            hblank_callback: None,
            hblank_callback_data: std::ptr::null_mut(),
            dummy_callback_10: None,
            dummy_callback_14: None,
            main: std::ptr::null_mut(),
            vblank: std::ptr::null_mut(),
            post_vblank: std::ptr::null_mut(),
            print: std::ptr::null_mut(),
        };
        // SAFETY: the test prefix follows the first ten fields of the pinned
        // Platinum System struct and remains alive until reset/unbind below.
        assert_eq!(
            unsafe {
                Arkeon_InitializePlatinumSystemTaskManagers(
                    std::ptr::from_mut(&mut system).cast(),
                )
            },
            1
        );

        assert!(!system.main.is_null());
        assert!(!system.vblank.is_null());
        assert!(!system.post_vblank.is_null());
        assert!(!system.print.is_null());
        assert_eq!(unsafe { (*system.main).max_tasks }, 160);
        assert_eq!(unsafe { (*system.vblank).max_tasks }, 32);
        assert_eq!(unsafe { (*system.post_vblank).max_tasks }, 32);
        assert_eq!(unsafe { (*system.print).max_tasks }, 4);

        // The root ExpHeap headers and all four task manager blocks must live
        // inside the very same host allocation exposed as guest Main RAM.
        let guest_base = guest_ram
            .with_bytes(|bytes| bytes.as_ptr() as usize)
            .expect("get guest backing address")
            + 0x1000;
        let arena_end = guest_base + capacity;
        for pointer in [
            unsafe { Arkeon_PlatinumHeapHandle(0) },
            unsafe { Arkeon_PlatinumHeapHandle(1) },
            unsafe { Arkeon_PlatinumHeapHandle(3) },
            system.main.cast(),
            system.vblank.cast(),
            system.post_vblank.cast(),
            system.print.cast(),
        ] {
            assert!(!pointer.is_null());
            assert!((pointer as usize) >= guest_base);
            assert!((pointer as usize) < arena_end);
        }

        let task = unsafe { SysTask_Start(Some(no_op_task), std::ptr::null_mut(), 1) };
        assert!(!task.is_null());
        unsafe { SysTask_Done(task) };

        // SAFETY: no C task, heap allocation, callback or host worker survives
        // this reset; it unbinds System and invalidates all arena-backed tables.
        unsafe { Arkeon_ResetHostArenas() };
        assert!(system.main.is_null());
        assert!(system.vblank.is_null());
        assert!(system.post_vblank.is_null());
        assert!(system.print.is_null());

        // The guest owner still retains the same allocation, proving teardown
        // invalidated services without freeing RAM out from under the map.
        guest_ram
            .with_bytes(|bytes| assert_eq!(bytes.len(), capacity + 0x1000))
            .expect("guest backing remains owned by session");
    }

    #[test]
    fn low_cursor_alignment_rounds_the_reserved_end_and_supports_rewind() {
        let mut state = OsArenaHostState::default();
        state.manager.add_arena(OsArenaId::Main, 1024, 64).unwrap();
        state.initialized = true;
        let base = state.manager.base_pointer(OsArenaId::Main).unwrap();

        let first = state.allocation_pointer(OsArenaId::Main, OsArenaSide::Low, 33, 32);
        assert_eq!(first, base);
        assert_eq!(state.pointer_at(0, false), unsafe { base.add(64) });

        let second = state.allocation_pointer(OsArenaId::Main, OsArenaSide::Low, 17, 16);
        assert_eq!(second, unsafe { base.add(64) });
        assert_eq!(state.pointer_at(0, false), unsafe { base.add(96) });

        state
            .set_cursor(OsArenaId::Main, OsArenaSide::Low, 64)
            .unwrap();
        assert_eq!(state.pointer_at(0, false), unsafe { base.add(64) });
    }

    #[test]
    fn high_cursor_alignment_and_unavailable_mainex_are_explicit() {
        let mut state = OsArenaHostState::default();
        state.manager.add_arena(OsArenaId::Main, 1024, 64).unwrap();
        state.initialized = true;
        let base = state.manager.base_pointer(OsArenaId::Main).unwrap();

        let pointer = state.allocation_pointer(OsArenaId::Main, OsArenaSide::High, 33, 32);
        assert_eq!(pointer, unsafe { base.add(960) });
        assert_eq!(state.pointer_at(0, true), unsafe { base.add(960) });
        assert!(
            state
                .allocation_pointer(OsArenaId::MainEx, OsArenaSide::High, 32, 16)
                .is_null()
        );
        assert_eq!(OS_ARENA_MAINEX_ID, 2);
    }
}
