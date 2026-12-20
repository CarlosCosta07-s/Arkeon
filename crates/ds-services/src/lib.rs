//! Serviços hospedeiros fundamentais para o runtime nativo de Platinum.
//!
//! Este crate não emula uma CPU nem implementa registradores do DS. Ele
//! concentra primitivas determinísticas que podem ser cobertas por testes
//! antes de serem conectadas à ABI C do NitroSDK/NitroSystem.

#[allow(unsafe_code)]
mod aligned_storage;

pub mod backup_flash;
pub mod display_memory;
pub mod dma;
pub mod exp_heap;
pub mod geometry_fifo;
pub mod input;
pub mod irq;
pub mod memory;
pub mod mi_exmemcnt;
#[allow(unsafe_code)]
pub mod nns_exp_heap;
pub mod os_arena;
#[allow(unsafe_code)]
pub mod os_arena_ffi;
pub mod os_lock;
pub mod os_system_work;
pub mod os_thread;
pub mod platinum_arm9_memory;
pub mod platinum_audio;
pub mod platinum_bootstrap_budget;
pub mod platinum_heap;
#[allow(unsafe_code)]
pub mod platinum_heap_ffi;
pub mod platinum_heap_init;
pub mod platinum_heap_init_block;
pub mod platinum_heap_profile;
pub mod platinum_heap_runtime;
pub mod platinum_heap_table;
#[allow(unsafe_code)]
pub mod platinum_sys_task_managers;
pub mod pm;
pub mod pxi;
pub mod rng;
pub mod rtc;
#[allow(unsafe_code)]
pub mod shared_memory;
pub mod sys_task;
#[allow(unsafe_code)]
pub mod sys_task_ffi;
pub mod touch_panel;
pub mod v_alarm;
pub mod vblank;
pub mod vram_control;
pub mod vram_exclusive;
pub mod vram_memory;
pub mod wram_memory;

pub use backup_flash::{
    BACKUP_FLASH_2MBIT_BYTES, BACKUP_FLASH_4MBIT_BYTES, BACKUP_FLASH_ERASED_VALUE,
    BackupFlashDevice, BackupFlashError, BackupFlashType,
};

pub use dma::{
    DMA_REGISTER_BASE, DMA_REGISTER_BYTES, DMA_STOP_CLEAR_MASK_HIGH, DMA0_CONTROL_HIGH_ADDRESS,
    DsDmaRegisterFile,
};

pub use display_memory::{
    DISPLAY_MAIN_REGISTERS_BASE, DISPLAY_POWER_CONTROL_ADDRESS, DISPLAY_REGISTER_WINDOW_BYTES,
    DISPLAY_SUB_REGISTERS_BASE, DISPSTAT_HBLANK_IRQ_ENABLE, DISPSTAT_HBLANK_STATUS,
    DISPSTAT_VBLANK_IRQ_ENABLE, DISPSTAT_VBLANK_STATUS, DISPSTAT_VCOUNT_IRQ_ENABLE,
    DISPSTAT_VCOUNT_MATCH_STATUS, DS_CYCLES_PER_SCANLINE, DS_HBLANK_STATUS_START_CYCLE,
    DS_OAM_BASE, DS_OAM_BYTES, DS_OAM_MIRROR_WINDOW_BYTES, DS_PALETTE_MIRROR_WINDOW_BYTES,
    DS_PALETTE_RAM_BASE, DS_PALETTE_RAM_BYTES, DS_SCANLINES_PER_FRAME, DS_VCOUNT_MASK,
    DsDisplayMemory, DsDisplayMemorySnapshot, DsDisplayTimingError, DsDisplayTimingEvents,
};

pub use rng::{Lcrng, PlatinumRng, RngError, SplRandom};
pub use v_alarm::VAlarmInitState;
pub use vblank::{VBlankService, VBlankSnapshot};
pub use vram_exclusive::{DsVramExclusiveLocks, OS_VRAM_BANK_ID_ALL, OS_VRAM_BANK_KINDS};
pub use wram_memory::{
    DsSharedWram, SHARED_WRAM_GUEST_BASE, SHARED_WRAM_PHYSICAL_BYTES, SHARED_WRAM_WINDOW_BYTES,
    WRAMCNT_ARM7_ALL, WRAMCNT_ARM9_ALL, WRAMCNT_SPLIT_ARM9_LOWER, WRAMCNT_SPLIT_ARM9_UPPER,
};

pub use exp_heap::{
    DEFAULT_EXP_HEAP_ALIGNMENT, DEFAULT_EXP_HEAP_GROUP_ID, ExpHeapAllocation, ExpHeapError,
    ExpHeapGroupId, ExpHeapId, ExpHeapManager, ExpHeapSide, ExpHeapStats,
};

pub use input::{
    DS_KEY_A, DS_KEY_B, DS_KEY_DEBUG, DS_KEY_DOWN, DS_KEY_FOLD_MASK, DS_KEY_KEYINPUT_MASK,
    DS_KEY_L, DS_KEY_LEFT, DS_KEY_R, DS_KEY_RIGHT, DS_KEY_SELECT, DS_KEY_START, DS_KEY_UP,
    DS_KEY_VALID_MASK, DS_KEY_X, DS_KEY_XY_MASK, DS_KEY_Y, DS_TOUCH_HEIGHT, DS_TOUCH_WIDTH,
    DsInputDevice, DsInputError, DsInputSnapshot, DsInputState, DsTouchCalibration, DsTouchPoint,
    HW_BUTTON_XY_BUFFER_ADDRESS, HW_KEYINPUT_REGISTER_ADDRESS, HW_TOUCHPANEL_BUFFER_ADDRESS,
};

pub use irq::{IrqMask, IrqWaitError, IrqWaitQueue};

pub use platinum_arm9_memory::{
    PLATINUM_ARM9_MAIN_ARENA_ALIGNMENT, PLATINUM_ARM9_MAIN_ARENA_HI, PLATINUM_ARM9_MAIN_RAM_BASE,
    PLATINUM_ARM9_MAIN_RAM_END, PLATINUM_ARM9_MAIN_REGION_SIZE, PlatinumArm9MainArenaBounds,
    PlatinumArm9MemoryError,
};

pub use platinum_bootstrap_budget::{PlatinumMainArenaBudget, PlatinumMainArenaBudgetError};

pub use sys_task::{
    PLATINUM_MAIN_TASK_CAPACITY, PLATINUM_POST_VBLANK_TASK_CAPACITY, PLATINUM_PRINT_TASK_CAPACITY,
    PLATINUM_VBLANK_TASK_CAPACITY, PlatinumTaskManagers, SysTaskCallback, SysTaskExecutionReport,
    SysTaskId, SysTaskManager, SysTaskManagerError, SysTaskSnapshot, SysTaskState,
};

pub use pxi::{
    PXI_FIFO_DEPTH, PXI_INTF_GUEST_ADDRESS, PXI_INTF_SYNC_INPUT_MASK, PXI_INTF_SYNC_OUTPUT_MASK,
    PXI_IPCFIFOCNT_GUEST_ADDRESS, PXI_IPCFIFOCNT_SEND_CLEAR, PXI_MAX_FIFO_TAGS,
    PXI_MAX_MESSAGE_DATA, PXI_RECV_FIFO_GUEST_ADDRESS, PXI_SEND_FIFO_GUEST_ADDRESS,
    PXI_SYNC_NIBBLE_CYCLE, PXI_SYNC_WAIT_POLLS, PxiArm7StartupPeer, PxiCReceiveCallback,
    PxiCallbackEntry, PxiCallbackTable, PxiDispatchOutcome, PxiFifoStatus, PxiHandshakeError,
    PxiHandshakePeer, PxiHandshakeReport, PxiIpcSyncLink, PxiMessage, PxiMessageError,
    PxiProcessor, PxiReceiveCallback, PxiTransport, PxiTransportError, run_pxi_startup_handshake,
};

pub use pm::{PM_PXI_FIFO_TAG, PmArm7Device, PmArm7Response, PmArm7State};

pub use vram_control::{
    DsVramBank, VRAM_CONTROL_REGISTER_BYTES, VRAMCNT_REGISTER_BASE, VramControlRegisters,
};
pub use vram_memory::{
    DsVramMemory, DsVramMemorySnapshot, DsVramView, VRAM_CPU_ADDRESS_BASE, VRAM_CPU_ADDRESS_END,
    VRAM_CPU_PAGE_SIZE, VRAM_CPU_WINDOW_BYTES, VRAM_LCDC_ADDRESS_BASE, VRAM_PHYSICAL_BYTES,
    VRAM_VIEW_PAGE_SIZE,
};

pub use touch_panel::{
    TOUCH_PANEL_COMMAND_AUTO_OFF, TOUCH_PANEL_COMMAND_AUTO_ON, TOUCH_PANEL_COMMAND_AUTO_SAMPLING,
    TOUCH_PANEL_COMMAND_SAMPLING, TOUCH_PANEL_COMMAND_SETUP_STABILITY, TOUCH_PANEL_LCD_LINES,
    TOUCH_PANEL_MAX_SAMPLES_PER_FRAME, TOUCH_PANEL_PACKET_CAPACITY, TOUCH_PANEL_PACKET_FIRST,
    TOUCH_PANEL_PACKET_LAST, TOUCH_PANEL_PXI_FIFO_TAG, TOUCH_PANEL_RESULT_EXCLUSIVE,
    TOUCH_PANEL_RESULT_ILLEGAL_STATUS, TOUCH_PANEL_RESULT_INVALID_COMMAND,
    TOUCH_PANEL_RESULT_INVALID_PARAMETER, TOUCH_PANEL_RESULT_SUCCESS, TouchPanelArm7Device,
    TouchPanelState,
};

pub use rtc::{
    HostRtcClock, RTC_MAX_UTC_OFFSET_MINUTES, RTC_MAX_YEAR, RTC_MIN_YEAR, RTC_PXI_FIFO_TAG,
    RTC_PXI_RESULT_FATAL_ERROR, RTC_PXI_RESULT_INVALID_COMMAND, RTC_PXI_RESULT_SUCCESS,
    RtcArm7Device, RtcDateTime, RtcError,
};

pub use mi_exmemcnt::{
    MI_EXMEMCNT_CARD_PROCESSOR_MASK, MI_EXMEMCNT_CARD_PROCESSOR_SHIFT,
    MI_EXMEMCNT_CARTRIDGE_PROCESSOR_MASK, MI_EXMEMCNT_CARTRIDGE_PROCESSOR_SHIFT,
    MI_EXMEMCNT_GUEST_ADDRESS, MiExMemcntRegister, MiProcessor,
};

pub use memory::{
    AllocationDirection, ArenaId, DEFAULT_ARENA_ALIGNMENT, HeapAllocation, HeapId, MemoryError,
    MemoryManager,
};

pub use os_thread::{
    NITRO_OS_THREAD_STATE_READY, NITRO_OS_THREAD_STATE_TERMINATED, NITRO_OS_THREAD_STATE_WAITING,
    OsContextWire, OsCpContextWire, OsMutexQueueWire, OsThreadBindingGuard, OsThreadHostRuntime,
    OsThreadId, OsThreadIdlePump, OsThreadInfoWire, OsThreadKind, OsThreadLinkWire,
    OsThreadPriority, OsThreadQueueId, OsThreadQueueWire, OsThreadScheduler,
    OsThreadSchedulerError, OsThreadSnapshot, OsThreadState, OsThreadWire,
};

pub use os_arena::{
    OsArenaAllocation, OsArenaError, OsArenaId, OsArenaManager, OsArenaSide, OsArenaStats,
};
pub use shared_memory::{SharedMemoryBacking, SharedMemoryBackingError};

pub use os_lock::{
    OS_LOCK_ID_ERROR, OS_LOCK_SUCCESS, OS_MAINP_DBG_LOCK_ID, OS_MAINP_LOCK_ID_END,
    OS_MAINP_LOCK_ID_START, OS_MAINP_SYSTEM_LOCK_ID, OS_SUBP_DBG_LOCK_ID, OS_SUBP_LOCK_ID_END,
    OS_SUBP_LOCK_ID_START, OS_SUBP_SYSTEM_LOCK_ID, OS_UNLOCK_ERROR, OsLockError, OsLockIdPool,
    OsLockProcessor, OsLockWord, OsLockWordLayout, OsLockWordSnapshot,
};
pub use os_system_work::{
    HW_INIT_LOCK_BUFFER_ADDRESS, HW_LOCK_ID_FLAG_MAIN_ADDRESS, HW_LOCK_ID_FLAG_SUB_ADDRESS,
    HW_MAIN_MEM_BASE, HW_MAIN_MEM_EXT_END, HW_MAIN_MEM_SYSTEM_ADDRESS,
    HW_PXI_HANDLE_CHECKER_MAIN_ADDRESS, HW_PXI_HANDLE_CHECKER_SUB_ADDRESS,
    HW_PXI_SIGNAL_PARAM_MAIN_ADDRESS, HW_PXI_SIGNAL_PARAM_SUB_ADDRESS,
    HW_SHARED_LOCK_BUFFER_ADDRESS, HW_SHARED_LOCK_BUFFER_END, OS_SYSTEM_WORK_SIZE, OsArm7LockInit,
    OsArm9LockInit, OsInitLockHardware, OsInitLockPairError, OsInitLockPairReport,
    OsInitLockProgress, OsPxiEndpoint, OsSystemWork, OsSystemWorkLayout,
    run_host_os_init_lock_peer_pair,
};

pub use platinum_audio::{
    PLATINUM_AUDIO_HANDLE_CAPACITY, PLATINUM_AUDIO_PLAYER_COUNT, PlatinumAudioError,
    PlatinumAudioHandle, PlatinumAudioMuteMode, PlatinumAudioPlayerState, PlatinumAudioSequence,
    PlatinumAudioService,
};

pub use platinum_heap::{
    PLATINUM_HEAP_BLOCK_HEADER_SIZE, PlatinumHeapAllocation, PlatinumHeapError, PlatinumHeapSystem,
};

pub use platinum_heap_init::{
    PLATINUM_DYNAMIC_HEAP_RESERVE, PlatinumHeapArrayLayout, PlatinumHeapInitError,
    PlatinumHeapInitLayout,
};
pub use platinum_heap_init_block::{PlatinumHeapInitBlock, PlatinumHeapInitBlockError};

pub use platinum_heap_profile::{
    ORIGINAL_PLATINUM_ROOT_HEAP_TEMPLATES, PLATINUM_APPLICATION_HEAP_SIZE,
    PLATINUM_DEBUG_HEAP_SIZE, PLATINUM_ROOT_HEAP_COUNT, PLATINUM_SAVE_HEAP_SIZE,
    PLATINUM_SYSTEM_HEAP_SIZE, PLATINUM_TOTAL_LOGICAL_HEAPS, PlatinumRootHeapKind,
    calculate_original_platinum_pre_size, calculate_original_platinum_pre_size_from_entropy_words,
    initialize_original_platinum_runtime,
};

pub use platinum_heap_runtime::{
    PlatinumHeapRootReservation, PlatinumHeapRootTemplate, PlatinumHeapRuntime,
    PlatinumHeapRuntimeAllocation, PlatinumHeapRuntimeError,
};
pub use platinum_heap_table::{
    PlatinumHeapTableError, PlatinumHeapTableState, PlatinumSubheapBacking,
};

pub use platinum_sys_task_managers::{
    PlatinumTaskManagerArena, PlatinumTaskManagerArenaError, PlatinumTaskManagerBinding,
    PlatinumTaskManagerKind,
};
