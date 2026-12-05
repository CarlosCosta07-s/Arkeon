//! Owned host-native instances of Platinum's four original SysTaskManagers.
//!
//! Each manager receives one contiguous block from the caller's Main arena,
//! in the same allocation order as InitSystem. Memory views are retained for
//! the complete lifetime of this owner so their C pointers remain valid.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::mem::align_of;
use std::ptr;

use crate::os_arena::{OsArenaAllocation, OsArenaError, OsArenaId, OsArenaManager, OsArenaMemory};
use crate::sys_task::{
    PLATINUM_MAIN_TASK_CAPACITY, PLATINUM_POST_VBLANK_TASK_CAPACITY, PLATINUM_PRINT_TASK_CAPACITY,
    PLATINUM_VBLANK_TASK_CAPACITY,
};
use crate::sys_task_ffi::{
    Arkeon_BindSysTaskManagers, Arkeon_InstallPlatinumSystemTaskManagers,
    Arkeon_UnbindSysTaskManagers, SysTaskManager_GetRequiredSize, SysTaskManager_Init,
    SysTaskManagerWire,
};

/// Identifies one of Platinum's four global task managers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatinumTaskManagerKind {
    /// Main game-loop tasks (160 slots).
    Main,
    /// VBlank interrupt tasks (32 slots).
    VBlank,
    /// Post-VBlank tasks (32 slots).
    PostVBlank,
    /// Print queue tasks (4 slots).
    Print,
}

impl PlatinumTaskManagerKind {
    fn capacity(self) -> u32 {
        match self {
            Self::Main => u32::from(PLATINUM_MAIN_TASK_CAPACITY),
            Self::VBlank => u32::from(PLATINUM_VBLANK_TASK_CAPACITY),
            Self::PostVBlank => u32::from(PLATINUM_POST_VBLANK_TASK_CAPACITY),
            Self::Print => u32::from(PLATINUM_PRINT_TASK_CAPACITY),
        }
    }
}

/// Errors while reserving or initializing the four managers in an OS arena.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatinumTaskManagerArenaError {
    /// The backing arena could not satisfy a reservation or memory view.
    Arena(OsArenaError),
    /// The C-compatible size calculation returned zero for a known capacity.
    InvalidRequiredSize(PlatinumTaskManagerKind),
    /// The C ABI rejected a block reserved with its required size/alignment.
    InitializationFailed(PlatinumTaskManagerKind),
    /// Another set of global task managers is already bound.
    GlobalBindingAlreadyActive,
    /// System already has manager pointers or rejected the session installation.
    SystemBindingFailed,
}

impl Display for PlatinumTaskManagerArenaError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Arena(error) => write!(formatter, "arena dos SysTaskManagers: {error}"),
            Self::InvalidRequiredSize(kind) => {
                write!(formatter, "tamanho SysTaskManager inválido: {kind:?}")
            }
            Self::InitializationFailed(kind) => {
                write!(formatter, "falha ao inicializar SysTaskManager: {kind:?}")
            }
            Self::GlobalBindingAlreadyActive => {
                formatter.write_str("os wrappers globais SysTask já estão vinculados")
            }
            Self::SystemBindingFailed => {
                formatter.write_str("não foi possível instalar os SysTaskManagers em System")
            }
        }
    }
}

impl Error for PlatinumTaskManagerArenaError {}

impl From<OsArenaError> for PlatinumTaskManagerArenaError {
    fn from(value: OsArenaError) -> Self {
        Self::Arena(value)
    }
}

/// Owns the four managers and the arena reservations backing them.
///
/// Pointers are process-native pointers for this host build, not 32-bit DS
/// guest addresses. Callers must not release/reuse the reservations while C
/// task callbacks or the global wrappers can still reference these managers.
pub struct PlatinumTaskManagerArena {
    allocations: Vec<OsArenaAllocation>,
    views: Vec<OsArenaMemory>,
    managers: [*mut SysTaskManagerWire; 4],
    arena_id: OsArenaId,
}

impl std::fmt::Debug for PlatinumTaskManagerArena {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PlatinumTaskManagerArena")
            .field("arena_id", &self.arena_id)
            .field("allocation_count", &self.allocations.len())
            .field(
                "manager_addresses",
                &self.managers.map(|manager| manager as usize),
            )
            .finish()
    }
}

impl PlatinumTaskManagerArena {
    /// Reserves and initializes managers in InitSystem order:
    /// Main, VBlank, PostVBlank, Print.
    ///
    /// The host requests align_of(SysTaskManagerWire), stronger than the
    /// four-byte alignment used by Platinum on DS, because native pointers
    /// may be wider and more strictly aligned.
    pub fn initialize(
        arena: &mut OsArenaManager,
        arena_id: OsArenaId,
    ) -> Result<Self, PlatinumTaskManagerArenaError> {
        let kinds = [
            PlatinumTaskManagerKind::Main,
            PlatinumTaskManagerKind::VBlank,
            PlatinumTaskManagerKind::PostVBlank,
            PlatinumTaskManagerKind::Print,
        ];
        let mut allocations = Vec::with_capacity(kinds.len());
        let mut views = Vec::with_capacity(kinds.len());
        let mut managers = [ptr::null_mut(); 4];

        for (index, kind) in kinds.into_iter().enumerate() {
            let capacity = kind.capacity();
            let required_size = SysTaskManager_GetRequiredSize(capacity);
            if required_size == 0 {
                rollback(arena, allocations, views);
                return Err(PlatinumTaskManagerArenaError::InvalidRequiredSize(kind));
            }

            let allocation = match arena.allocate_low(
                arena_id,
                required_size as usize,
                align_of::<SysTaskManagerWire>(),
            ) {
                Ok(allocation) => allocation,
                Err(error) => {
                    rollback(arena, allocations, views);
                    return Err(error.into());
                }
            };
            allocations.push(allocation);

            let view = match arena.memory_view(allocation) {
                Ok(view) => view,
                Err(error) => {
                    rollback(arena, allocations, views);
                    return Err(error.into());
                }
            };

            // SysTaskManager stores pointers into the caller-owned reservation.
            // The view is retained after initialization; the backing allocation
            // itself never moves.
            let initialized = view.with_bytes_mut(|bytes| unsafe {
                SysTaskManager_Init(capacity, bytes.as_mut_ptr().cast())
            });
            let manager = match initialized {
                Ok(manager) if !manager.is_null() => manager,
                Ok(_) => {
                    views.push(view);
                    rollback(arena, allocations, views);
                    return Err(PlatinumTaskManagerArenaError::InitializationFailed(kind));
                }
                Err(error) => {
                    views.push(view);
                    rollback(arena, allocations, views);
                    return Err(error.into());
                }
            };

            managers[index] = manager;
            views.push(view);
        }

        Ok(Self {
            allocations,
            views,
            managers,
            arena_id,
        })
    }

    /// Returns pointers in original Main/VBlank/PostVBlank/Print order.
    #[must_use]
    pub const fn manager_pointers(&self) -> [*mut SysTaskManagerWire; 4] {
        self.managers
    }

    /// Returns the Main manager pointer.
    #[must_use]
    pub const fn main(&self) -> *mut SysTaskManagerWire {
        self.managers[0]
    }

    /// Returns the VBlank manager pointer.
    #[must_use]
    pub const fn vblank(&self) -> *mut SysTaskManagerWire {
        self.managers[1]
    }

    /// Returns the post-VBlank manager pointer.
    #[must_use]
    pub const fn post_vblank(&self) -> *mut SysTaskManagerWire {
        self.managers[2]
    }

    /// Returns the print manager pointer.
    #[must_use]
    pub const fn print(&self) -> *mut SysTaskManagerWire {
        self.managers[3]
    }

    /// Returns the arena that owns the four reservations.
    #[must_use]
    pub const fn arena_id(&self) -> OsArenaId {
        self.arena_id
    }

    /// Number of retained memory views; exactly four after successful initialization.
    #[must_use]
    pub fn retained_view_count(&self) -> usize {
        self.views.len()
    }

    /// Binds the four C convenience wrappers for as long as the returned guard lives.
    ///
    /// The guard borrows this owner, so the Rust API prevents releasing the
    /// arena blocks while the C wrappers still point at them. Drop the guard
    /// only after the game execution stream has stopped creating/running tasks.
    pub fn bind_global_wrappers(
        &self,
    ) -> Result<PlatinumTaskManagerBinding<'_>, PlatinumTaskManagerArenaError> {
        let [main, vblank, post_vblank, print] = self.managers;
        // SAFETY: all four pointers refer to retained arena views owned by self.
        // The guard below keeps self borrowed until it unbinds the global wrappers.
        let bound = unsafe { Arkeon_BindSysTaskManagers(main, vblank, post_vblank, print) };
        if bound == 0 {
            return Err(PlatinumTaskManagerArenaError::GlobalBindingAlreadyActive);
        }
        Ok(PlatinumTaskManagerBinding { _owner: self })
    }

    /// Installs this arena's four managers into the original Platinum `System`
    /// prefix and keeps the global wrappers bound for this owner's lifetime.
    ///
    /// The method is intended for a host-owned bootstrap path. When the
    /// original C `InitSystem` has already populated the four fields, call
    /// `Arkeon_BindPlatinumSystemTaskManagers` directly instead.
    ///
    /// # Safety
    ///
    /// `system` must point to a writable, correctly aligned host `System`
    /// prefix matching the pinned Platinum ABI. Its four task-manager fields
    /// must be null. The object must remain alive and exclusively accessible
    /// until the returned guard is dropped. The caller must stop game tasks
    /// and interrupt callbacks before dropping the guard.
    pub unsafe fn bind_to_system(
        &self,
        system: *mut std::ffi::c_void,
    ) -> Result<PlatinumTaskManagerBinding<'_>, PlatinumTaskManagerArenaError> {
        let [main, vblank, post_vblank, print] = self.managers;
        // SAFETY: the caller supplies the valid System prefix; manager memory
        // is retained by self and the returned guard borrows self.
        let bound = unsafe {
            Arkeon_InstallPlatinumSystemTaskManagers(system, main, vblank, post_vblank, print)
        };
        if bound == 0 {
            return Err(PlatinumTaskManagerArenaError::SystemBindingFailed);
        }
        Ok(PlatinumTaskManagerBinding { _owner: self })
    }

    /// Releases the four blocks in reverse LIFO order after the caller has
    /// stopped task execution and unbound all global C wrappers.
    ///
    /// # Safety
    ///
    /// The caller must guarantee that no C callback, task pointer, host thread,
    /// or global SysTask wrapper can access these managers after this call.
    /// If Arkeon_BindSysTaskManagers was used, Arkeon_UnbindSysTaskManagers
    /// must have completed and the game execution stream must be quiescent.
    pub unsafe fn release(
        self,
        arena: &mut OsArenaManager,
    ) -> Result<(), PlatinumTaskManagerArenaError> {
        let Self {
            allocations,
            views,
            managers: _,
            arena_id: _,
        } = self;
        drop(views);
        for allocation in allocations.into_iter().rev() {
            arena.release(allocation)?;
        }
        Ok(())
    }
}

/// Keeps the four global SysTask wrappers bound to one arena owner.
///
/// Dropping this guard unbinds future wrapper calls. The caller must first stop
/// task execution and ensure no callback is currently using a task or manager.
pub struct PlatinumTaskManagerBinding<'a> {
    _owner: &'a PlatinumTaskManagerArena,
}

impl Drop for PlatinumTaskManagerBinding<'_> {
    fn drop(&mut self) {
        Arkeon_UnbindSysTaskManagers();
    }
}

fn rollback(
    arena: &mut OsArenaManager,
    allocations: Vec<OsArenaAllocation>,
    views: Vec<OsArenaMemory>,
) {
    drop(views);
    for allocation in allocations.into_iter().rev() {
        let _ = arena.release(allocation);
    }
}

#[cfg(test)]
mod tests {
    use super::{PlatinumTaskManagerArena, PlatinumTaskManagerKind};
    use crate::os_arena::{OsArenaId, OsArenaManager};
    use crate::sys_task_ffi::{SysTaskManager_AddTask, SysTaskManager_ExecuteTasks, SysTaskWire};
    use std::ffi::c_void;
    use std::ptr;

    extern "C" fn no_op_task(_task: *mut SysTaskWire, _param: *mut c_void) {}

    #[test]
    fn initializes_four_original_managers_in_main_arena_order_and_releases_lifo() {
        let mut arenas = OsArenaManager::new();
        arenas.add_arena(OsArenaId::Main, 64 * 1024, 64).unwrap();
        let initial_free = arenas.stats(OsArenaId::Main).unwrap().free_bytes();

        let managers = PlatinumTaskManagerArena::initialize(&mut arenas, OsArenaId::Main)
            .expect("quatro managers Platinum");
        assert_eq!(managers.retained_view_count(), 4);
        assert_eq!(managers.arena_id(), OsArenaId::Main);

        let pointers = managers.manager_pointers();
        assert!(pointers.iter().all(|pointer| !pointer.is_null()));
        let capacities = pointers.map(|pointer| unsafe { (*pointer).max_tasks });
        assert_eq!(capacities, [160, 32, 32, 4]);
        assert_eq!(
            PlatinumTaskManagerKind::Main.capacity(),
            u32::from(capacities[0])
        );

        for pointer in pointers {
            let task =
                unsafe { SysTaskManager_AddTask(pointer, Some(no_op_task), ptr::null_mut(), 1) };
            assert!(!task.is_null());
            unsafe { SysTaskManager_ExecuteTasks(pointer) };
        }

        unsafe { managers.release(&mut arenas) }.expect("libera reservas");
        assert_eq!(
            arenas.stats(OsArenaId::Main).unwrap().free_bytes(),
            initial_free
        );
        assert_eq!(
            arenas
                .stats(OsArenaId::Main)
                .unwrap()
                .low_allocation_count(),
            0
        );
    }

    #[test]
    fn global_wrappers_are_bound_for_the_guard_lifetime_only() {
        use crate::sys_task_ffi::SysTask_Start;

        let mut arenas = OsArenaManager::new();
        arenas.add_arena(OsArenaId::Main, 64 * 1024, 64).unwrap();
        let managers = PlatinumTaskManagerArena::initialize(&mut arenas, OsArenaId::Main).unwrap();

        let binding = managers.bind_global_wrappers().expect("binding global");
        let task = unsafe { SysTask_Start(Some(no_op_task), ptr::null_mut(), 3) };
        assert!(!task.is_null());
        assert!(matches!(
            managers.bind_global_wrappers(),
            Err(super::PlatinumTaskManagerArenaError::GlobalBindingAlreadyActive)
        ));

        drop(binding);
        assert!(unsafe { SysTask_Start(Some(no_op_task), ptr::null_mut(), 3) }.is_null());

        #[repr(C)]
        struct TestSystemPrefix {
            leading_callbacks_and_data: [*mut c_void; 6],
            main: *mut crate::sys_task_ffi::SysTaskManagerWire,
            vblank: *mut crate::sys_task_ffi::SysTaskManagerWire,
            post_vblank: *mut crate::sys_task_ffi::SysTaskManagerWire,
            print: *mut crate::sys_task_ffi::SysTaskManagerWire,
        }

        let mut system = TestSystemPrefix {
            leading_callbacks_and_data: [ptr::null_mut(); 6],
            main: ptr::null_mut(),
            vblank: ptr::null_mut(),
            post_vblank: ptr::null_mut(),
            print: ptr::null_mut(),
        };
        let system_binding = unsafe {
            managers.bind_to_system(std::ptr::from_mut(&mut system).cast())
        }
        .expect("instala os managers no prefixo System");
        assert_eq!(system.main, managers.main());
        assert_eq!(system.vblank, managers.vblank());
        assert_eq!(system.post_vblank, managers.post_vblank());
        assert_eq!(system.print, managers.print());

        let system_task = unsafe { SysTask_Start(Some(no_op_task), ptr::null_mut(), 4) };
        assert!(!system_task.is_null());
        assert_eq!(unsafe { (*system_task).manager }, managers.main());
        unsafe { crate::sys_task_ffi::SysTask_Done(system_task) };

        assert!(matches!(
            unsafe { managers.bind_to_system(std::ptr::from_mut(&mut system).cast()) },
            Err(super::PlatinumTaskManagerArenaError::SystemBindingFailed)
        ));
        assert_eq!(system.main, managers.main());

        drop(system_binding);
        assert!(system.main.is_null());
        assert!(system.vblank.is_null());
        assert!(system.post_vblank.is_null());
        assert!(system.print.is_null());
        assert!(unsafe { SysTask_Start(Some(no_op_task), ptr::null_mut(), 3) }.is_null());

        unsafe { managers.release(&mut arenas) }.expect("libera depois de unbind");
    }

    #[test]
    fn manager_initialization_rolls_back_when_main_arena_is_too_small() {
        let mut arenas = OsArenaManager::new();
        arenas.add_arena(OsArenaId::Main, 32, 8).unwrap();

        assert!(PlatinumTaskManagerArena::initialize(&mut arenas, OsArenaId::Main).is_err());
        let stats = arenas.stats(OsArenaId::Main).unwrap();
        assert_eq!(stats.low_allocation_count(), 0);
        assert_eq!(stats.free_bytes(), 32);
    }
}
