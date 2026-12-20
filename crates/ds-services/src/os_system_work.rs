//! Nitro OSSystemWork wire layout and shared-lock storage.
//!
//! This models the fixed 0x400-byte SystemWork block at HW_MAIN_MEM_SYSTEM.
//! Processor pointers remain 32-bit guest addresses; they are never host
//! pointers. Lock words and lock-ID masks use atomics over this same block so
//! ARM9 and ARM7 services can share one backing allocation when it is mapped.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::sync::atomic::{AtomicU8, AtomicU16, AtomicU32, Ordering};

use crate::os_lock::{
    OS_MAINP_SYSTEM_LOCK_ID, OS_SUBP_SYSTEM_LOCK_ID, OsLockError, OsLockIdPool, OsLockProcessor,
    OsLockWord,
};

/// Base of the Nintendo DS main memory physical window.
pub const HW_MAIN_MEM_BASE: u32 = 0x0200_0000;
/// Exclusive end of the 8 MiB extended main-memory address window.
pub const HW_MAIN_MEM_EXT_END: u32 = HW_MAIN_MEM_BASE + 0x0080_0000;
/// Start of the Nitro system-work block in extended main memory.
pub const HW_MAIN_MEM_SYSTEM_ADDRESS: u32 = HW_MAIN_MEM_EXT_END - 0x400;
/// Size of the Nitro OSSystemWork structure.
pub const OS_SYSTEM_WORK_SIZE: usize = 0x400;

/// Address of OSSystemWork.pxiSignalParam[0] for ARM9.
pub const HW_PXI_SIGNAL_PARAM_MAIN_ADDRESS: u32 = HW_MAIN_MEM_BASE + 0x007F_FF80;
/// Address of OSSystemWork.pxiSignalParam[1] for ARM7.
pub const HW_PXI_SIGNAL_PARAM_SUB_ADDRESS: u32 = HW_MAIN_MEM_BASE + 0x007F_FF84;
/// Address of OSSystemWork.pxiHandleChecker[0] for ARM9.
pub const HW_PXI_HANDLE_CHECKER_MAIN_ADDRESS: u32 = HW_MAIN_MEM_BASE + 0x007F_FF88;
/// Address of OSSystemWork.pxiHandleChecker[1] for ARM7.
pub const HW_PXI_HANDLE_CHECKER_SUB_ADDRESS: u32 = HW_MAIN_MEM_BASE + 0x007F_FF8C;

/// Address of the ARM9 lock-ID allocation bitmap in OSSystemWork.
pub const HW_LOCK_ID_FLAG_MAIN_ADDRESS: u32 = HW_MAIN_MEM_BASE + 0x007F_FFB0;
/// Address of the ARM7 lock-ID allocation bitmap in OSSystemWork.
pub const HW_LOCK_ID_FLAG_SUB_ADDRESS: u32 = HW_MAIN_MEM_BASE + 0x007F_FFB8;
/// Address of the shared hardware lock-word region.
pub const HW_SHARED_LOCK_BUFFER_ADDRESS: u32 = HW_MAIN_MEM_BASE + 0x007F_FFC0;
/// Exclusive end of shared lock words, including the initialization lock.
pub const HW_SHARED_LOCK_BUFFER_END: u32 = HW_MAIN_MEM_BASE + 0x007F_FFF8;
/// Address of the shared ARM9/ARM7 OS_InitLock handshake word.
pub const HW_INIT_LOCK_BUFFER_ADDRESS: u32 = HW_MAIN_MEM_BASE + 0x007F_FFF0;

/// Processor endpoint whose callback-presence mask lives in OSSystemWork.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsPxiEndpoint {
    /// ARM9/main processor callback mask.
    Arm9,
    /// ARM7/sub processor callback mask.
    Arm7,
}

impl From<OsLockProcessor> for OsPxiEndpoint {
    fn from(value: OsLockProcessor) -> Self {
        match value {
            OsLockProcessor::Arm9 => Self::Arm9,
            OsLockProcessor::Arm7 => Self::Arm7,
        }
    }
}

/// Key size, alignment and offsets in the Nitro OSSystemWork wire structure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OsSystemWorkLayout {
    /// Total size in bytes.
    pub size: usize,
    /// Required structure alignment in bytes.
    pub alignment: usize,
    /// Offset of PXI signal parameters.
    pub pxi_signal_parameters_offset: usize,
    /// Offset of PXI callback-presence masks.
    pub pxi_handle_checker_offset: usize,
    /// Offset of the ARM9 lock-ID masks.
    pub lock_id_flags_mainp_offset: usize,
    /// Offset of the ARM7 lock-ID masks.
    pub lock_id_flags_subp_offset: usize,
    /// Offset of the first shared lock word (VRAM C).
    pub lock_vram_c_offset: usize,
    /// Offset of the card bus lock word.
    pub lock_card_offset: usize,
    /// Offset of the cartridge bus lock word.
    pub lock_cartridge_offset: usize,
    /// Offset of the ARM9/ARM7 initialization lock word.
    pub lock_init_offset: usize,
    /// Offset of the command area.
    pub command_area_offset: usize,
}

/// The Nitro OSSystemWork structure, preserving its exact ARM9/ARM7 wire layout.
///
/// All pointer-like fields are u32 guest addresses. The object itself must be
/// placed at guest address HW_MAIN_MEM_SYSTEM by the eventual DS memory map.
/// A normal Box or Rust reference is not a substitute for that mapping.
#[repr(C)]
pub struct OsSystemWork {
    boot_check_info: [AtomicU8; 0x20],
    reset_parameter: AtomicU32,
    padding_after_reset: [AtomicU8; 8],
    rom_base_offset: AtomicU32,
    cartridge_module_info: [AtomicU8; 12],
    vblank_count: AtomicU32,
    wireless_boot_buffer: [AtomicU8; 0x40],
    nvram_user_info: [AtomicU8; 0x100],
    isd_reserved_1: [AtomicU8; 0x20],
    arena_info: [AtomicU8; 0x48],
    real_time_clock: [AtomicU8; 8],
    dma_clear_buffer: [AtomicU32; 4],
    rom_header: [AtomicU8; 0x160],
    isd_reserved_2: [AtomicU8; 0x20],
    pxi_signal_parameters: [AtomicU32; 2],
    pxi_handle_checker: [AtomicU32; 2],
    mic_last_address: AtomicU32,
    mic_sampling_data: AtomicU16,
    wireless_callback_control: AtomicU16,
    wireless_rssi_pool: AtomicU16,
    cartridge_module_info_set_once: AtomicU8,
    cartridge_exists: AtomicU8,
    component_parameter: AtomicU32,
    thread_info_mainp: AtomicU32,
    thread_info_subp: AtomicU32,
    button_xy: AtomicU16,
    touch_panel: [AtomicU8; 4],
    autoload_sync: AtomicU16,
    lock_id_flags_mainp: [AtomicU32; 2],
    lock_id_flags_subp: [AtomicU32; 2],
    lock_vram_c: OsLockWord,
    lock_vram_d: OsLockWord,
    lock_wram_block_0: OsLockWord,
    lock_wram_block_1: OsLockWord,
    lock_card: OsLockWord,
    lock_cartridge: OsLockWord,
    lock_init: OsLockWord,
    memory_checker_mainp: AtomicU16,
    memory_checker_subp: AtomicU16,
    padding_before_command: [AtomicU8; 2],
    command_area: AtomicU16,
}

impl Default for OsSystemWork {
    fn default() -> Self {
        Self::new()
    }
}

/// Hardware operations required by the ARM9 half of Nitro OS_InitLock.
///
/// The NitroSDK calls MIi_SetCardProcessor(ARM7) and
/// MIi_SetCartridgeProcessor(ARM7) after clearing shared locks and before
/// releasing the temporary lock. The host adapter must provide those writes;
/// the lock state machine deliberately does not silently skip them.
pub trait OsInitLockHardware {
    /// Transfers card bus ownership to ARM7.
    fn set_card_processor_arm7(&mut self) -> Result<(), OsInitLockHardwareError>;

    /// Transfers cartridge bus ownership to ARM7.
    fn set_cartridge_processor_arm7(&mut self) -> Result<(), OsInitLockHardwareError>;
}

/// Hardware operation required by the ARM9 half of OS_InitLock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsInitLockHardwareOperation {
    /// MIi_SetCardProcessor(ARM7).
    CardProcessor,
    /// MIi_SetCartridgeProcessor(ARM7).
    CartridgeProcessor,
}

/// A required Nitro bus-ownership transfer could not be completed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsInitLockHardwareError {
    /// The current host platform has no implementation for this DS operation.
    Unsupported(OsInitLockHardwareOperation),
    /// The platform adapter attempted the operation but its backing rejected it.
    Failed(OsInitLockHardwareOperation),
}

impl Display for OsInitLockHardwareError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported(operation) => {
                write!(
                    formatter,
                    "operação de hardware OS_InitLock não suportada: {operation:?}"
                )
            }
            Self::Failed(operation) => {
                write!(
                    formatter,
                    "falha na operação de hardware OS_InitLock: {operation:?}"
                )
            }
        }
    }
}

impl Error for OsInitLockHardwareError {}

/// Errors returned by the cooperative ARM9 half of OS_InitLock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsInitLockError {
    /// Shared lock acquisition or release failed.
    Lock(OsLockError),
    /// A required hardware ownership transfer failed.
    Hardware(OsInitLockHardwareError),
}

impl Display for OsInitLockError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Lock(error) => Display::fmt(error, formatter),
            Self::Hardware(error) => Display::fmt(error, formatter),
        }
    }
}

impl Error for OsInitLockError {}

impl From<OsLockError> for OsInitLockError {
    fn from(value: OsLockError) -> Self {
        Self::Lock(value)
    }
}

impl From<OsInitLockHardwareError> for OsInitLockError {
    fn from(value: OsInitLockHardwareError) -> Self {
        Self::Hardware(value)
    }
}

/// One cooperative step result from the two-processor OS_InitLock handshake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsInitLockProgress {
    /// The other processor or a later scheduler step must run before completion.
    Pending,
    /// This processor completed its half of the OS_InitLock protocol.
    Complete,
}

/// ARM9 half of NitroSDK OS_InitLock, advanced one scheduler step at a time.
///
/// The ARM9 holds the shared temporary lock (0x7E), waits for the ARM7 to clear
/// extension, initializes its lock-ID bitmap and the first five shared locks,
/// releases 0x7E and finally holds the system lock (0x7F).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Arm9InitLockPhase {
    Start,
    AcquireTemporaryLock,
    WaitForArm7Extension,
    InitializeMainResources,
    TransferCardBusToArm7,
    TransferCartridgeBusToArm7,
    ReleaseTemporaryLock,
    AcquireSystemLock,
    Complete,
}

/// Cooperative state machine for the ARM9 half of OS_InitLock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OsArm9LockInit {
    phase: Arm9InitLockPhase,
}

impl Default for OsArm9LockInit {
    fn default() -> Self {
        Self::new()
    }
}

impl OsArm9LockInit {
    /// Creates the ARM9 initializer before it touches the shared lock word.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            phase: Arm9InitLockPhase::Start,
        }
    }

    /// Executes one bounded step against the shared OSSystemWork backing.
    pub fn step(
        &mut self,
        system_work: &OsSystemWork,
        hardware: &mut impl OsInitLockHardware,
    ) -> Result<OsInitLockProgress, OsInitLockError> {
        match self.phase {
            Arm9InitLockPhase::Start => {
                system_work.lock_init.prepare_arm9_init_lock();
                self.phase = Arm9InitLockPhase::AcquireTemporaryLock;
                Ok(OsInitLockProgress::Pending)
            }
            Arm9InitLockPhase::AcquireTemporaryLock => {
                let previous = system_work
                    .lock_init
                    .try_lock_by_word(OS_MAINP_SYSTEM_LOCK_ID - 1, || {})?;
                if previous == 0 {
                    self.phase = Arm9InitLockPhase::WaitForArm7Extension;
                }
                Ok(OsInitLockProgress::Pending)
            }
            Arm9InitLockPhase::WaitForArm7Extension => {
                if system_work.lock_init.extension() != 0 {
                    return Ok(OsInitLockProgress::Pending);
                }
                self.phase = Arm9InitLockPhase::InitializeMainResources;
                Ok(OsInitLockProgress::Pending)
            }
            Arm9InitLockPhase::InitializeMainResources => {
                OsLockIdPool::initialize_mask_words(&system_work.lock_id_flags_mainp);
                system_work.clear_main_shared_lock_words_for_init();
                self.phase = Arm9InitLockPhase::TransferCardBusToArm7;
                Ok(OsInitLockProgress::Pending)
            }
            Arm9InitLockPhase::TransferCardBusToArm7 => {
                hardware.set_card_processor_arm7()?;
                self.phase = Arm9InitLockPhase::TransferCartridgeBusToArm7;
                Ok(OsInitLockProgress::Pending)
            }
            Arm9InitLockPhase::TransferCartridgeBusToArm7 => {
                hardware.set_cartridge_processor_arm7()?;
                self.phase = Arm9InitLockPhase::ReleaseTemporaryLock;
                Ok(OsInitLockProgress::Pending)
            }
            Arm9InitLockPhase::ReleaseTemporaryLock => {
                system_work
                    .lock_init
                    .unlock_by_word(OS_MAINP_SYSTEM_LOCK_ID - 1, || {})?;
                self.phase = Arm9InitLockPhase::AcquireSystemLock;
                Ok(OsInitLockProgress::Pending)
            }
            Arm9InitLockPhase::AcquireSystemLock => {
                let previous = system_work
                    .lock_init
                    .try_lock_by_word(OS_MAINP_SYSTEM_LOCK_ID, || {})?;
                if previous == 0 {
                    self.phase = Arm9InitLockPhase::Complete;
                    Ok(OsInitLockProgress::Complete)
                } else {
                    Ok(OsInitLockProgress::Pending)
                }
            }
            Arm9InitLockPhase::Complete => Ok(OsInitLockProgress::Complete),
        }
    }
}

/// ARM7 half of NitroSDK OS_InitLock.
///
/// ARM7 clears extension first, waits until the ARM9 owns lock ID 0x7F,
/// initializes the ARM7 lock-ID bitmap, then publishes OS_SUBP_SYSTEM_LOCK_ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Arm7InitLockPhase {
    Start,
    WaitForArm9SystemLock,
    Complete,
}

/// Cooperative state machine for the ARM7 half of OS_InitLock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OsArm7LockInit {
    phase: Arm7InitLockPhase,
}

impl Default for OsArm7LockInit {
    fn default() -> Self {
        Self::new()
    }
}

impl OsArm7LockInit {
    /// Creates the ARM7 initializer before it clears the extension field.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            phase: Arm7InitLockPhase::Start,
        }
    }

    /// Executes one bounded step against the same shared OSSystemWork backing.
    pub fn step(&mut self, system_work: &OsSystemWork) -> OsInitLockProgress {
        match self.phase {
            Arm7InitLockPhase::Start => {
                system_work.lock_init.set_extension_from_peer(0);
                self.phase = Arm7InitLockPhase::WaitForArm9SystemLock;
                OsInitLockProgress::Pending
            }
            Arm7InitLockPhase::WaitForArm9SystemLock => {
                if system_work.lock_init.read_owner() != OS_MAINP_SYSTEM_LOCK_ID {
                    return OsInitLockProgress::Pending;
                }
                OsLockIdPool::initialize_mask_words(&system_work.lock_id_flags_subp);
                system_work
                    .lock_init
                    .set_extension_from_peer(OS_SUBP_SYSTEM_LOCK_ID);
                self.phase = Arm7InitLockPhase::Complete;
                OsInitLockProgress::Complete
            }
            Arm7InitLockPhase::Complete => OsInitLockProgress::Complete,
        }
    }
}

/// Falha ao concluir o handshake host dos dois processadores para OS_InitLock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsInitLockPairError {
    /// A sessão já tentou executar a inicialização uma vez.
    AlreadyAttempted,
    /// O limite cooperativo terminou antes de ARM9 e ARM7 concluírem.
    StepLimitExceeded {
        /// Quantidade máxima de passos permitida.
        limit: u32,
    },
    /// A metade ARM9 encontrou erro ao atualizar o hardware/lock.
    Arm9(OsInitLockError),
}

impl Display for OsInitLockPairError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyAttempted => {
                formatter.write_str("OS_InitLock já foi tentado nesta sessão")
            }
            Self::StepLimitExceeded { limit } => write!(
                formatter,
                "handshake OS_InitLock não terminou em {limit} passos cooperativos"
            ),
            Self::Arm9(error) => Display::fmt(error, formatter),
        }
    }
}

impl Error for OsInitLockPairError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Arm9(error) => Some(error),
            Self::AlreadyAttempted | Self::StepLimitExceeded { .. } => None,
        }
    }
}

/// Resultado observável do handshake cooperativo de ARM9 e do peer ARM7 host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OsInitLockPairReport {
    /// Passos alternados executados até ambos os lados concluírem.
    pub scheduler_steps: u32,
}

/// Executa o protocolo OS_InitLock intercalando ARM9 com o peer host ARM7.
///
/// O peer executa somente as fases Nitro de handshake e publicação dos lock
/// IDs. Ele não executa firmware ARM7 nem substitui o código original do jogo.
/// Cada iteração avança um passo limitado de cada processador; o orçamento
/// evita transformar uma espera de inicialização em loop infinito do host.
pub fn run_host_os_init_lock_peer_pair(
    system_work: &OsSystemWork,
    hardware: &mut impl OsInitLockHardware,
    step_limit: u32,
) -> Result<OsInitLockPairReport, OsInitLockPairError> {
    let mut arm9 = OsArm9LockInit::new();
    let mut arm7 = OsArm7LockInit::new();

    for scheduler_steps in 1..=step_limit {
        let arm7_progress = arm7.step(system_work);
        let arm9_progress = arm9
            .step(system_work, hardware)
            .map_err(OsInitLockPairError::Arm9)?;
        if arm7_progress == OsInitLockProgress::Complete
            && arm9_progress == OsInitLockProgress::Complete
        {
            return Ok(OsInitLockPairReport { scheduler_steps });
        }
    }

    Err(OsInitLockPairError::StepLimitExceeded { limit: step_limit })
}

impl OsSystemWork {
    /// Creates a zeroed OSSystemWork block.
    ///
    /// Nitro's OS_InitLock writes the lock-ID masks only after its ARM9/ARM7
    /// initialization handshake. This constructor deliberately does not
    /// perform that handshake or pre-initialize the masks.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            boot_check_info: [const { AtomicU8::new(0) }; 0x20],
            reset_parameter: AtomicU32::new(0),
            padding_after_reset: [const { AtomicU8::new(0) }; 8],
            rom_base_offset: AtomicU32::new(0),
            cartridge_module_info: [const { AtomicU8::new(0) }; 12],
            vblank_count: AtomicU32::new(0),
            wireless_boot_buffer: [const { AtomicU8::new(0) }; 0x40],
            nvram_user_info: [const { AtomicU8::new(0) }; 0x100],
            isd_reserved_1: [const { AtomicU8::new(0) }; 0x20],
            arena_info: [const { AtomicU8::new(0) }; 0x48],
            real_time_clock: [const { AtomicU8::new(0) }; 8],
            dma_clear_buffer: [
                AtomicU32::new(0),
                AtomicU32::new(0),
                AtomicU32::new(0),
                AtomicU32::new(0),
            ],
            rom_header: [const { AtomicU8::new(0) }; 0x160],
            isd_reserved_2: [const { AtomicU8::new(0) }; 0x20],
            pxi_signal_parameters: [AtomicU32::new(0), AtomicU32::new(0)],
            pxi_handle_checker: [AtomicU32::new(0), AtomicU32::new(0)],
            mic_last_address: AtomicU32::new(0),
            mic_sampling_data: AtomicU16::new(0),
            wireless_callback_control: AtomicU16::new(0),
            wireless_rssi_pool: AtomicU16::new(0),
            cartridge_module_info_set_once: AtomicU8::new(0),
            cartridge_exists: AtomicU8::new(0),
            component_parameter: AtomicU32::new(0),
            thread_info_mainp: AtomicU32::new(0),
            thread_info_subp: AtomicU32::new(0),
            button_xy: AtomicU16::new(0),
            touch_panel: [const { AtomicU8::new(0) }; 4],
            autoload_sync: AtomicU16::new(0),
            lock_id_flags_mainp: [AtomicU32::new(0), AtomicU32::new(0)],
            lock_id_flags_subp: [AtomicU32::new(0), AtomicU32::new(0)],
            lock_vram_c: OsLockWord::new(),
            lock_vram_d: OsLockWord::new(),
            lock_wram_block_0: OsLockWord::new(),
            lock_wram_block_1: OsLockWord::new(),
            lock_card: OsLockWord::new(),
            lock_cartridge: OsLockWord::new(),
            lock_init: OsLockWord::new(),
            memory_checker_mainp: AtomicU16::new(0),
            memory_checker_subp: AtomicU16::new(0),
            padding_before_command: [const { AtomicU8::new(0) }; 2],
            command_area: AtomicU16::new(0),
        }
    }

    /// Returns the exact C wire layout used by NitroSDK.
    #[must_use]
    pub const fn layout() -> OsSystemWorkLayout {
        OsSystemWorkLayout {
            size: std::mem::size_of::<Self>(),
            alignment: std::mem::align_of::<Self>(),
            pxi_signal_parameters_offset: std::mem::offset_of!(Self, pxi_signal_parameters),
            pxi_handle_checker_offset: std::mem::offset_of!(Self, pxi_handle_checker),
            lock_id_flags_mainp_offset: std::mem::offset_of!(Self, lock_id_flags_mainp),
            lock_id_flags_subp_offset: std::mem::offset_of!(Self, lock_id_flags_subp),
            lock_vram_c_offset: std::mem::offset_of!(Self, lock_vram_c),
            lock_card_offset: std::mem::offset_of!(Self, lock_card),
            lock_cartridge_offset: std::mem::offset_of!(Self, lock_cartridge),
            lock_init_offset: std::mem::offset_of!(Self, lock_init),
            command_area_offset: std::mem::offset_of!(Self, command_area),
        }
    }

    /// Returns the Nitro OSSystemWork guest address.
    #[must_use]
    pub const fn guest_address() -> u32 {
        HW_MAIN_MEM_SYSTEM_ADDRESS
    }

    /// Reads a byte range from the eight-byte RTC register window.
    /// Offsets 0..4 contain date/status/pulse; offsets 4..8 contain time/alarm data.
    pub fn read_rtc_register_bytes(&self, offset: usize, destination: &mut [u8]) -> bool {
        if offset > self.real_time_clock.len()
            || destination.len() > self.real_time_clock.len().saturating_sub(offset)
        {
            return false;
        }
        for (index, byte) in destination.iter_mut().enumerate() {
            *byte = self.real_time_clock[offset + index].load(Ordering::Acquire);
        }
        true
    }

    /// Writes a byte range into the eight-byte RTC register window.
    pub fn write_rtc_register_bytes(&self, offset: usize, source: &[u8]) -> bool {
        if offset > self.real_time_clock.len()
            || source.len() > self.real_time_clock.len().saturating_sub(offset)
        {
            return false;
        }
        for (index, byte) in source.iter().copied().enumerate() {
            self.real_time_clock[offset + index].store(byte, Ordering::Release);
        }
        true
    }

    /// Reads a byte range from the complete 0x400-byte guest OSSystemWork block.
    pub fn read_guest_memory(&self, guest_address: u32, destination: &mut [u8]) -> bool {
        let Some(offset) = guest_address.checked_sub(HW_MAIN_MEM_SYSTEM_ADDRESS) else {
            return false;
        };
        let start = offset as usize;
        if start > OS_SYSTEM_WORK_SIZE
            || destination.len() > OS_SYSTEM_WORK_SIZE.saturating_sub(start)
        {
            return false;
        }
        let image = self.snapshot_guest_image();
        destination.copy_from_slice(&image[start..start + destination.len()]);
        true
    }

    /// Writes a byte range into the complete guest OSSystemWork backing.
    ///
    /// The DS runtime serializes guest execution with its run token. Every
    /// field remains atomic so host services and guest memory observe the same
    /// values; reserved bytes are retained instead of living in a side copy.
    pub fn write_guest_memory(&self, guest_address: u32, source: &[u8]) -> bool {
        let Some(offset) = guest_address.checked_sub(HW_MAIN_MEM_SYSTEM_ADDRESS) else {
            return false;
        };
        let start = offset as usize;
        if start > OS_SYSTEM_WORK_SIZE || source.len() > OS_SYSTEM_WORK_SIZE.saturating_sub(start) {
            return false;
        }
        let mut image = self.snapshot_guest_image();
        image[start..start + source.len()].copy_from_slice(source);
        self.restore_guest_image(&image);
        true
    }

    fn snapshot_guest_image(&self) -> [u8; OS_SYSTEM_WORK_SIZE] {
        let mut image = [0_u8; OS_SYSTEM_WORK_SIZE];
        load_atomic_bytes(&self.boot_check_info, &mut image[0x000..0x020]);
        put_u32(
            &mut image,
            0x020,
            self.reset_parameter.load(Ordering::Acquire),
        );
        load_atomic_bytes(&self.padding_after_reset, &mut image[0x024..0x02C]);
        put_u32(
            &mut image,
            0x02C,
            self.rom_base_offset.load(Ordering::Acquire),
        );
        load_atomic_bytes(&self.cartridge_module_info, &mut image[0x030..0x03C]);
        put_u32(&mut image, 0x03C, self.vblank_count.load(Ordering::Acquire));
        load_atomic_bytes(&self.wireless_boot_buffer, &mut image[0x040..0x080]);
        load_atomic_bytes(&self.nvram_user_info, &mut image[0x080..0x180]);
        load_atomic_bytes(&self.isd_reserved_1, &mut image[0x180..0x1A0]);
        load_atomic_bytes(&self.arena_info, &mut image[0x1A0..0x1E8]);
        load_atomic_bytes(&self.real_time_clock, &mut image[0x1E8..0x1F0]);
        for (index, word) in self.dma_clear_buffer.iter().enumerate() {
            put_u32(&mut image, 0x1F0 + index * 4, word.load(Ordering::Acquire));
        }
        load_atomic_bytes(&self.rom_header, &mut image[0x200..0x360]);
        load_atomic_bytes(&self.isd_reserved_2, &mut image[0x360..0x380]);
        for (index, word) in self.pxi_signal_parameters.iter().enumerate() {
            put_u32(&mut image, 0x380 + index * 4, word.load(Ordering::Acquire));
        }
        for (index, word) in self.pxi_handle_checker.iter().enumerate() {
            put_u32(&mut image, 0x388 + index * 4, word.load(Ordering::Acquire));
        }
        put_u32(
            &mut image,
            0x390,
            self.mic_last_address.load(Ordering::Acquire),
        );
        put_u16(
            &mut image,
            0x394,
            self.mic_sampling_data.load(Ordering::Acquire),
        );
        put_u16(
            &mut image,
            0x396,
            self.wireless_callback_control.load(Ordering::Acquire),
        );
        put_u16(
            &mut image,
            0x398,
            self.wireless_rssi_pool.load(Ordering::Acquire),
        );
        image[0x39A] = self.cartridge_module_info_set_once.load(Ordering::Acquire);
        image[0x39B] = self.cartridge_exists.load(Ordering::Acquire);
        put_u32(
            &mut image,
            0x39C,
            self.component_parameter.load(Ordering::Acquire),
        );
        put_u32(
            &mut image,
            0x3A0,
            self.thread_info_mainp.load(Ordering::Acquire),
        );
        put_u32(
            &mut image,
            0x3A4,
            self.thread_info_subp.load(Ordering::Acquire),
        );
        put_u16(&mut image, 0x3A8, self.button_xy.load(Ordering::Acquire));
        load_atomic_bytes(&self.touch_panel, &mut image[0x3AA..0x3AE]);
        put_u16(
            &mut image,
            0x3AE,
            self.autoload_sync.load(Ordering::Acquire),
        );
        for (index, word) in self.lock_id_flags_mainp.iter().enumerate() {
            put_u32(&mut image, 0x3B0 + index * 4, word.load(Ordering::Acquire));
        }
        for (index, word) in self.lock_id_flags_subp.iter().enumerate() {
            put_u32(&mut image, 0x3B8 + index * 4, word.load(Ordering::Acquire));
        }
        for (index, snapshot) in self.lock_word_snapshots().into_iter().enumerate() {
            let offset = 0x3C0 + index * 8;
            put_u32(&mut image, offset, snapshot.lock_flag);
            put_u16(&mut image, offset + 4, snapshot.owner_id);
            put_u16(&mut image, offset + 6, snapshot.extension);
        }
        put_u16(
            &mut image,
            0x3F8,
            self.memory_checker_mainp.load(Ordering::Acquire),
        );
        put_u16(
            &mut image,
            0x3FA,
            self.memory_checker_subp.load(Ordering::Acquire),
        );
        load_atomic_bytes(&self.padding_before_command, &mut image[0x3FC..0x3FE]);
        put_u16(&mut image, 0x3FE, self.command_area.load(Ordering::Acquire));
        image
    }

    fn restore_guest_image(&self, image: &[u8; OS_SYSTEM_WORK_SIZE]) {
        store_atomic_bytes(&self.boot_check_info, &image[0x000..0x020]);
        self.reset_parameter
            .store(read_u32(image, 0x020), Ordering::Release);
        store_atomic_bytes(&self.padding_after_reset, &image[0x024..0x02C]);
        self.rom_base_offset
            .store(read_u32(image, 0x02C), Ordering::Release);
        store_atomic_bytes(&self.cartridge_module_info, &image[0x030..0x03C]);
        self.vblank_count
            .store(read_u32(image, 0x03C), Ordering::Release);
        store_atomic_bytes(&self.wireless_boot_buffer, &image[0x040..0x080]);
        store_atomic_bytes(&self.nvram_user_info, &image[0x080..0x180]);
        store_atomic_bytes(&self.isd_reserved_1, &image[0x180..0x1A0]);
        store_atomic_bytes(&self.arena_info, &image[0x1A0..0x1E8]);
        store_atomic_bytes(&self.real_time_clock, &image[0x1E8..0x1F0]);
        for (index, word) in self.dma_clear_buffer.iter().enumerate() {
            word.store(read_u32(image, 0x1F0 + index * 4), Ordering::Release);
        }
        store_atomic_bytes(&self.rom_header, &image[0x200..0x360]);
        store_atomic_bytes(&self.isd_reserved_2, &image[0x360..0x380]);
        for (index, word) in self.pxi_signal_parameters.iter().enumerate() {
            word.store(read_u32(image, 0x380 + index * 4), Ordering::Release);
        }
        for (index, word) in self.pxi_handle_checker.iter().enumerate() {
            word.store(read_u32(image, 0x388 + index * 4), Ordering::Release);
        }
        self.mic_last_address
            .store(read_u32(image, 0x390), Ordering::Release);
        self.mic_sampling_data
            .store(read_u16(image, 0x394), Ordering::Release);
        self.wireless_callback_control
            .store(read_u16(image, 0x396), Ordering::Release);
        self.wireless_rssi_pool
            .store(read_u16(image, 0x398), Ordering::Release);
        self.cartridge_module_info_set_once
            .store(image[0x39A], Ordering::Release);
        self.cartridge_exists.store(image[0x39B], Ordering::Release);
        self.component_parameter
            .store(read_u32(image, 0x39C), Ordering::Release);
        self.thread_info_mainp
            .store(read_u32(image, 0x3A0), Ordering::Release);
        self.thread_info_subp
            .store(read_u32(image, 0x3A4), Ordering::Release);
        self.button_xy
            .store(read_u16(image, 0x3A8), Ordering::Release);
        store_atomic_bytes(&self.touch_panel, &image[0x3AA..0x3AE]);
        self.autoload_sync
            .store(read_u16(image, 0x3AE), Ordering::Release);
        for (index, word) in self.lock_id_flags_mainp.iter().enumerate() {
            word.store(read_u32(image, 0x3B0 + index * 4), Ordering::Release);
        }
        for (index, word) in self.lock_id_flags_subp.iter().enumerate() {
            word.store(read_u32(image, 0x3B8 + index * 4), Ordering::Release);
        }
        let lock_words = [
            &self.lock_vram_c,
            &self.lock_vram_d,
            &self.lock_wram_block_0,
            &self.lock_wram_block_1,
            &self.lock_card,
            &self.lock_cartridge,
            &self.lock_init,
        ];
        for (index, word) in lock_words.into_iter().enumerate() {
            let offset = 0x3C0 + index * 8;
            let _ = word.write_guest_bytes(0, &image[offset..offset + 4]);
            let _ = word.write_guest_bytes(4, &image[offset + 4..offset + 8]);
        }
        self.memory_checker_mainp
            .store(read_u16(image, 0x3F8), Ordering::Release);
        self.memory_checker_subp
            .store(read_u16(image, 0x3FA), Ordering::Release);
        store_atomic_bytes(&self.padding_before_command, &image[0x3FC..0x3FE]);
        self.command_area
            .store(read_u16(image, 0x3FE), Ordering::Release);
    }

    /// Clears the first five shared lock words as Nitro OS_InitLock does.
    ///
    /// The Nitro clear spans [HW_SHARED_LOCK_BUF, HW_CTRDG_LOCK_BUF), which
    /// includes VRAM C/D, WRAM block 0/1 and CARD, but not CARTRIDGE or INIT.
    fn clear_main_shared_lock_words_for_init(&self) {
        self.lock_vram_c.clear_for_os_init();
        self.lock_vram_d.clear_for_os_init();
        self.lock_wram_block_0.clear_for_os_init();
        self.lock_wram_block_1.clear_for_os_init();
        self.lock_card.clear_for_os_init();
    }

    /// Initializes both lock-ID bitmaps after OS_InitLock's peer handshake.
    ///
    /// This is intentionally separate from construction: ARM9 must wait for
    /// the ARM7 extension/owner exchange before resetting shared allocation
    /// masks, exactly as the Nitro startup sequence does.
    pub fn initialize_lock_id_flags_after_handshake(&self) {
        OsLockIdPool::initialize_mask_words(&self.lock_id_flags_mainp);
        OsLockIdPool::initialize_mask_words(&self.lock_id_flags_subp);
    }

    /// Allocates one ARM9 dynamic lock ID directly from shared SystemWork memory.
    pub fn get_main_lock_id(&self) -> Result<u16, OsLockError> {
        OsLockIdPool::get_lock_id_from_masks(OsLockProcessor::Arm9, &self.lock_id_flags_mainp)
    }

    /// Returns one ARM9 dynamic lock ID to shared SystemWork memory.
    pub fn release_main_lock_id(&self, lock_id: u16) -> Result<(), OsLockError> {
        OsLockIdPool::release_lock_id_in_masks(
            OsLockProcessor::Arm9,
            &self.lock_id_flags_mainp,
            lock_id,
        )
    }

    /// Allocates one ARM7 dynamic lock ID directly from shared SystemWork memory.
    pub fn get_sub_lock_id(&self) -> Result<u16, OsLockError> {
        OsLockIdPool::get_lock_id_from_masks(OsLockProcessor::Arm7, &self.lock_id_flags_subp)
    }

    /// Returns one ARM7 dynamic lock ID to shared SystemWork memory.
    pub fn release_sub_lock_id(&self, lock_id: u16) -> Result<(), OsLockError> {
        OsLockIdPool::release_lock_id_in_masks(
            OsLockProcessor::Arm7,
            &self.lock_id_flags_subp,
            lock_id,
        )
    }

    /// Reads one processor's PXI callback-presence checker mask.
    #[must_use]
    pub fn pxi_callback_checker(&self, endpoint: OsPxiEndpoint) -> u32 {
        self.pxi_handle_checker[match endpoint {
            OsPxiEndpoint::Arm9 => 0,
            OsPxiEndpoint::Arm7 => 1,
        }]
        .load(Ordering::Acquire)
    }

    /// Publishes one processor's PXI callback-presence checker mask.
    pub fn set_pxi_callback_checker(&self, endpoint: OsPxiEndpoint, mask: u32) {
        self.pxi_handle_checker[match endpoint {
            OsPxiEndpoint::Arm9 => 0,
            OsPxiEndpoint::Arm7 => 1,
        }]
        .store(mask, Ordering::Release);
    }

    /// Returns the shared initialization lock word at HW_INIT_LOCK_BUF.
    #[must_use]
    pub const fn init_lock_word(&self) -> &OsLockWord {
        &self.lock_init
    }

    /// Returns the shared card bus lock word.
    #[must_use]
    pub const fn card_lock_word(&self) -> &OsLockWord {
        &self.lock_card
    }

    /// Returns the shared cartridge bus lock word.
    #[must_use]
    pub const fn cartridge_lock_word(&self) -> &OsLockWord {
        &self.lock_cartridge
    }

    /// Reads the PXI signal parameter for the selected processor.
    #[must_use]
    pub fn pxi_signal_parameter(&self, endpoint: OsPxiEndpoint) -> u32 {
        self.pxi_signal_parameters[match endpoint {
            OsPxiEndpoint::Arm9 => 0,
            OsPxiEndpoint::Arm7 => 1,
        }]
        .load(Ordering::Acquire)
    }

    /// Publishes the PXI signal parameter for the selected processor.
    pub fn set_pxi_signal_parameter(&self, endpoint: OsPxiEndpoint, value: u32) {
        self.pxi_signal_parameters[match endpoint {
            OsPxiEndpoint::Arm9 => 0,
            OsPxiEndpoint::Arm7 => 1,
        }]
        .store(value, Ordering::Release);
    }

    /// Reads all seven shared lock words in Nitro OSSystemWork order.
    #[must_use]
    pub fn lock_word_snapshots(&self) -> [crate::os_lock::OsLockWordSnapshot; 7] {
        [
            self.lock_vram_c.snapshot(),
            self.lock_vram_d.snapshot(),
            self.lock_wram_block_0.snapshot(),
            self.lock_wram_block_1.snapshot(),
            self.lock_card.snapshot(),
            self.lock_cartridge.snapshot(),
            self.lock_init.snapshot(),
        ]
    }

    /// Returns the ID masks as observed by both processors.
    #[must_use]
    pub fn lock_id_masks(&self) -> ([u32; 2], [u32; 2]) {
        (
            OsLockIdPool::read_masks(&self.lock_id_flags_mainp),
            OsLockIdPool::read_masks(&self.lock_id_flags_subp),
        )
    }

    /// Reads aligned ARM9/ARM7 lock masks and shared lock words by guest address.
    ///
    /// The exposed interval is the contiguous Nitro SystemWork lock area from
    /// HW_LOCK_ID_FLAG_MAIN_ADDRESS through HW_SHARED_LOCK_BUFFER_END.
    pub fn read_guest_lock_storage(&self, guest_address: u32, destination: &mut [u8]) -> bool {
        let Some(offset) = guest_address.checked_sub(HW_LOCK_ID_FLAG_MAIN_ADDRESS) else {
            return false;
        };
        if !valid_lock_storage_access(guest_address, offset, destination.len()) {
            return false;
        }

        let mut bytes = [0_u8; 0x48];
        for (index, word) in self
            .lock_id_flags_mainp
            .iter()
            .chain(self.lock_id_flags_subp.iter())
            .enumerate()
        {
            let start = index * 4;
            bytes[start..start + 4].copy_from_slice(&word.load(Ordering::Acquire).to_le_bytes());
        }
        for (index, snapshot) in self.lock_word_snapshots().into_iter().enumerate() {
            let start = 0x10 + index * 8;
            bytes[start..start + 4].copy_from_slice(&snapshot.lock_flag.to_le_bytes());
            bytes[start + 4..start + 6].copy_from_slice(&snapshot.owner_id.to_le_bytes());
            bytes[start + 6..start + 8].copy_from_slice(&snapshot.extension.to_le_bytes());
        }

        let start = offset as usize;
        destination.copy_from_slice(&bytes[start..start + destination.len()]);
        true
    }

    /// Writes aligned ARM9/ARM7 lock masks and shared lock words by guest address.
    ///
    /// Guest and host lock operations are serialized by the DS run token. The
    /// write updates the existing atomics, so OS_InitLock and lock services
    /// observe one shared backing.
    pub fn write_guest_lock_storage(&self, guest_address: u32, source: &[u8]) -> bool {
        let Some(offset) = guest_address.checked_sub(HW_LOCK_ID_FLAG_MAIN_ADDRESS) else {
            return false;
        };
        if !valid_lock_storage_access(guest_address, offset, source.len()) {
            return false;
        }

        let mut bytes = [0_u8; 0x48];
        for (index, word) in self
            .lock_id_flags_mainp
            .iter()
            .chain(self.lock_id_flags_subp.iter())
            .enumerate()
        {
            let start = index * 4;
            bytes[start..start + 4].copy_from_slice(&word.load(Ordering::Acquire).to_le_bytes());
        }
        for (index, snapshot) in self.lock_word_snapshots().into_iter().enumerate() {
            let start = 0x10 + index * 8;
            bytes[start..start + 4].copy_from_slice(&snapshot.lock_flag.to_le_bytes());
            bytes[start + 4..start + 6].copy_from_slice(&snapshot.owner_id.to_le_bytes());
            bytes[start + 6..start + 8].copy_from_slice(&snapshot.extension.to_le_bytes());
        }

        let start = offset as usize;
        bytes[start..start + source.len()].copy_from_slice(source);
        for (index, word) in self
            .lock_id_flags_mainp
            .iter()
            .chain(self.lock_id_flags_subp.iter())
            .enumerate()
        {
            let field_start = index * 4;
            word.store(
                u32::from_le_bytes([
                    bytes[field_start],
                    bytes[field_start + 1],
                    bytes[field_start + 2],
                    bytes[field_start + 3],
                ]),
                Ordering::Release,
            );
        }

        let lock_words = [
            &self.lock_vram_c,
            &self.lock_vram_d,
            &self.lock_wram_block_0,
            &self.lock_wram_block_1,
            &self.lock_card,
            &self.lock_cartridge,
            &self.lock_init,
        ];
        for (index, lock_word) in lock_words.into_iter().enumerate() {
            let field_start = 0x10 + index * 8;
            if !lock_word.write_guest_bytes(0, &bytes[field_start..field_start + 4])
                || !lock_word.write_guest_bytes(4, &bytes[field_start + 4..field_start + 8])
            {
                return false;
            }
        }
        true
    }
}

fn load_atomic_bytes<const N: usize>(source: &[AtomicU8; N], destination: &mut [u8]) {
    for (byte, value) in destination.iter_mut().zip(source.iter()) {
        *byte = value.load(Ordering::Acquire);
    }
}

fn store_atomic_bytes<const N: usize>(destination: &[AtomicU8; N], source: &[u8]) {
    for (value, byte) in destination.iter().zip(source.iter()) {
        value.store(*byte, Ordering::Release);
    }
}

fn read_u16(image: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([image[offset], image[offset + 1]])
}

fn read_u32(image: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        image[offset],
        image[offset + 1],
        image[offset + 2],
        image[offset + 3],
    ])
}

fn put_u16(image: &mut [u8], offset: usize, value: u16) {
    image[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn put_u32(image: &mut [u8], offset: usize, value: u32) {
    image[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn valid_lock_storage_access(guest_address: u32, offset: u32, length: usize) -> bool {
    let Ok(width) = u32::try_from(length) else {
        return false;
    };
    matches!(width, 1 | 2 | 4)
        && guest_address.is_multiple_of(width)
        && offset
            .checked_add(width)
            .is_some_and(|end| end <= (HW_SHARED_LOCK_BUFFER_END - HW_LOCK_ID_FLAG_MAIN_ADDRESS))
}

#[cfg(test)]
mod tests {
    use std::mem::{align_of, offset_of, size_of};

    use super::{
        HW_INIT_LOCK_BUFFER_ADDRESS, HW_MAIN_MEM_SYSTEM_ADDRESS,
        HW_PXI_HANDLE_CHECKER_MAIN_ADDRESS, HW_PXI_HANDLE_CHECKER_SUB_ADDRESS,
        HW_PXI_SIGNAL_PARAM_MAIN_ADDRESS, HW_PXI_SIGNAL_PARAM_SUB_ADDRESS,
        HW_SHARED_LOCK_BUFFER_ADDRESS, HW_SHARED_LOCK_BUFFER_END, OS_SYSTEM_WORK_SIZE,
        OsArm7LockInit, OsArm9LockInit, OsInitLockError, OsInitLockHardware,
        OsInitLockHardwareError, OsInitLockHardwareOperation, OsInitLockProgress, OsPxiEndpoint,
        OsSystemWork,
    };
    use crate::os_lock::{OS_MAINP_LOCK_ID_START, OS_MAINP_SYSTEM_LOCK_ID, OS_SUBP_LOCK_ID_START};

    #[test]
    fn system_work_matches_the_nitro_0x400_byte_wire_layout() {
        assert_eq!(size_of::<OsSystemWork>(), OS_SYSTEM_WORK_SIZE);
        assert_eq!(align_of::<OsSystemWork>(), 4);
        assert_eq!(offset_of!(OsSystemWork, pxi_signal_parameters), 0x380);
        assert_eq!(offset_of!(OsSystemWork, pxi_handle_checker), 0x388);
        assert_eq!(offset_of!(OsSystemWork, lock_id_flags_mainp), 0x3B0);
        assert_eq!(offset_of!(OsSystemWork, lock_id_flags_subp), 0x3B8);
        assert_eq!(offset_of!(OsSystemWork, lock_vram_c), 0x3C0);
        assert_eq!(offset_of!(OsSystemWork, lock_card), 0x3E0);
        assert_eq!(offset_of!(OsSystemWork, lock_cartridge), 0x3E8);
        assert_eq!(offset_of!(OsSystemWork, lock_init), 0x3F0);
        assert_eq!(offset_of!(OsSystemWork, command_area), 0x3FE);
    }

    #[test]
    fn system_work_guest_addresses_match_the_pinned_shared_memory_map() {
        assert_eq!(HW_MAIN_MEM_SYSTEM_ADDRESS, 0x027F_FC00);
        assert_eq!(
            HW_PXI_SIGNAL_PARAM_MAIN_ADDRESS,
            HW_MAIN_MEM_SYSTEM_ADDRESS + 0x380
        );
        assert_eq!(
            HW_PXI_SIGNAL_PARAM_SUB_ADDRESS,
            HW_MAIN_MEM_SYSTEM_ADDRESS + 0x384
        );
        assert_eq!(
            HW_PXI_HANDLE_CHECKER_MAIN_ADDRESS,
            HW_MAIN_MEM_SYSTEM_ADDRESS + 0x388
        );
        assert_eq!(
            HW_PXI_HANDLE_CHECKER_SUB_ADDRESS,
            HW_MAIN_MEM_SYSTEM_ADDRESS + 0x38C
        );
        assert_eq!(HW_PXI_HANDLE_CHECKER_MAIN_ADDRESS, 0x027F_FF88);
        assert_eq!(HW_PXI_HANDLE_CHECKER_SUB_ADDRESS, 0x027F_FF8C);
        assert_eq!(HW_SHARED_LOCK_BUFFER_ADDRESS, 0x027F_FFC0);
        assert_eq!(HW_SHARED_LOCK_BUFFER_END, 0x027F_FFF8);
        assert_eq!(HW_INIT_LOCK_BUFFER_ADDRESS, 0x027F_FFF0);
        assert_eq!(
            OsSystemWork::guest_address() + offset_of!(OsSystemWork, lock_init) as u32,
            HW_INIT_LOCK_BUFFER_ADDRESS
        );
    }

    #[test]
    fn lock_id_pools_allocate_from_shared_system_work_words() {
        let system_work = OsSystemWork::new();
        system_work.initialize_lock_id_flags_after_handshake();
        assert_eq!(
            system_work.lock_id_masks(),
            ([0xFFFF_FFFF, 0xFFFF_0000], [0xFFFF_FFFF, 0xFFFF_0000])
        );

        let main_id = system_work.get_main_lock_id().unwrap();
        let sub_id = system_work.get_sub_lock_id().unwrap();
        assert_eq!(main_id, OS_MAINP_LOCK_ID_START);
        assert_eq!(sub_id, OS_SUBP_LOCK_ID_START);

        system_work.release_main_lock_id(main_id).unwrap();
        system_work.release_sub_lock_id(sub_id).unwrap();
        assert_eq!(system_work.get_main_lock_id().unwrap(), main_id);
        assert_eq!(system_work.get_sub_lock_id().unwrap(), sub_id);
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum HardwareOperation {
        CardToArm7,
        CartridgeToArm7,
    }

    #[derive(Debug, Default)]
    struct LockHardwareFixture {
        operations: Vec<HardwareOperation>,
        fail_operation: Option<HardwareOperation>,
    }

    impl LockHardwareFixture {
        fn record(&mut self, operation: HardwareOperation) -> Result<(), OsInitLockHardwareError> {
            self.operations.push(operation);
            if self.fail_operation == Some(operation) {
                self.fail_operation = None;
                return Err(OsInitLockHardwareError::Failed(operation.into()));
            }
            Ok(())
        }
    }

    impl From<HardwareOperation> for OsInitLockHardwareOperation {
        fn from(value: HardwareOperation) -> Self {
            match value {
                HardwareOperation::CardToArm7 => Self::CardProcessor,
                HardwareOperation::CartridgeToArm7 => Self::CartridgeProcessor,
            }
        }
    }

    impl OsInitLockHardware for LockHardwareFixture {
        fn set_card_processor_arm7(&mut self) -> Result<(), OsInitLockHardwareError> {
            self.record(HardwareOperation::CardToArm7)
        }

        fn set_cartridge_processor_arm7(&mut self) -> Result<(), OsInitLockHardwareError> {
            self.record(HardwareOperation::CartridgeToArm7)
        }
    }

    fn assert_arm9_pending(
        arm9: &mut OsArm9LockInit,
        system_work: &OsSystemWork,
        hardware: &mut impl OsInitLockHardware,
    ) {
        assert_eq!(
            arm9.step(system_work, hardware).unwrap(),
            OsInitLockProgress::Pending
        );
    }

    fn assert_arm9_complete(
        arm9: &mut OsArm9LockInit,
        system_work: &OsSystemWork,
        hardware: &mut impl OsInitLockHardware,
    ) {
        assert_eq!(
            arm9.step(system_work, hardware).unwrap(),
            OsInitLockProgress::Complete
        );
    }

    fn is_clear_lock_word(word: &crate::os_lock::OsLockWordSnapshot) -> bool {
        word.lock_flag == 0 && word.owner_id == 0 && word.extension == 0
    }

    #[test]
    fn arm9_and_arm7_init_lock_halves_complete_cooperatively_on_one_shared_word() {
        let system_work = OsSystemWork::new();
        let mut arm9 = OsArm9LockInit::new();
        let mut arm7 = OsArm7LockInit::new();
        let mut hardware = LockHardwareFixture::default();
        let temporary_id = OS_MAINP_SYSTEM_LOCK_ID - 1;

        assert_arm9_pending(&mut arm9, &system_work, &mut hardware);
        assert_arm9_pending(&mut arm9, &system_work, &mut hardware);
        assert_eq!(system_work.init_lock_word().read_owner(), temporary_id);

        assert_eq!(arm7.step(&system_work), OsInitLockProgress::Pending);
        assert_eq!(system_work.init_lock_word().extension(), 0);

        assert_arm9_pending(&mut arm9, &system_work, &mut hardware);
        assert_arm9_pending(&mut arm9, &system_work, &mut hardware);
        assert_eq!(system_work.init_lock_word().read_owner(), temporary_id);
        assert_eq!(system_work.lock_id_masks().0, [0xFFFF_FFFF, 0xFFFF_0000]);

        assert_arm9_pending(&mut arm9, &system_work, &mut hardware);
        assert_eq!(hardware.operations, [HardwareOperation::CardToArm7]);
        assert_arm9_pending(&mut arm9, &system_work, &mut hardware);
        assert_eq!(
            hardware.operations,
            [
                HardwareOperation::CardToArm7,
                HardwareOperation::CartridgeToArm7,
            ]
        );
        assert_arm9_pending(&mut arm9, &system_work, &mut hardware);
        assert_eq!(system_work.init_lock_word().read_owner(), 0);
        assert_arm9_complete(&mut arm9, &system_work, &mut hardware);
        assert_eq!(
            system_work.init_lock_word().read_owner(),
            OS_MAINP_SYSTEM_LOCK_ID
        );
        assert_eq!(arm7.step(&system_work), OsInitLockProgress::Complete);
        assert_eq!(
            system_work.init_lock_word().extension(),
            crate::os_lock::OS_SUBP_SYSTEM_LOCK_ID
        );
        assert_eq!(
            hardware.operations,
            [
                HardwareOperation::CardToArm7,
                HardwareOperation::CartridgeToArm7,
            ]
        );

        let masks = system_work.lock_id_masks();
        assert_eq!(masks.0, [0xFFFF_FFFF, 0xFFFF_0000]);
        assert_eq!(masks.1, [0xFFFF_FFFF, 0xFFFF_0000]);

        let locks = system_work.lock_word_snapshots();
        assert!(locks[..5].iter().all(is_clear_lock_word));
        assert_eq!(locks[5].lock_flag, 0);
        assert_eq!(locks[6].owner_id, OS_MAINP_SYSTEM_LOCK_ID);
        assert_arm9_complete(&mut arm9, &system_work, &mut hardware);
        assert_eq!(arm7.step(&system_work), OsInitLockProgress::Complete);
    }

    #[test]
    fn failed_cartridge_transfer_keeps_temporary_lock_and_resumes_without_repeating_card_transfer()
    {
        let system_work = OsSystemWork::new();
        let mut arm9 = OsArm9LockInit::new();
        let mut hardware = LockHardwareFixture {
            fail_operation: Some(HardwareOperation::CartridgeToArm7),
            ..LockHardwareFixture::default()
        };
        let temporary_id = OS_MAINP_SYSTEM_LOCK_ID - 1;

        assert_arm9_pending(&mut arm9, &system_work, &mut hardware);
        assert_arm9_pending(&mut arm9, &system_work, &mut hardware);
        assert_arm9_pending(&mut arm9, &system_work, &mut hardware);
        assert_arm9_pending(&mut arm9, &system_work, &mut hardware);
        assert_arm9_pending(&mut arm9, &system_work, &mut hardware);

        assert_eq!(
            arm9.step(&system_work, &mut hardware),
            Err(OsInitLockError::Hardware(OsInitLockHardwareError::Failed(
                OsInitLockHardwareOperation::CartridgeProcessor
            )))
        );
        assert_eq!(system_work.init_lock_word().read_owner(), temporary_id);
        assert_eq!(
            hardware.operations,
            [
                HardwareOperation::CardToArm7,
                HardwareOperation::CartridgeToArm7,
            ]
        );

        assert_arm9_pending(&mut arm9, &system_work, &mut hardware);
        assert_eq!(system_work.init_lock_word().read_owner(), temporary_id);
        assert_eq!(
            hardware.operations,
            [
                HardwareOperation::CardToArm7,
                HardwareOperation::CartridgeToArm7,
                HardwareOperation::CartridgeToArm7,
            ]
        );

        assert_arm9_pending(&mut arm9, &system_work, &mut hardware);
        assert_eq!(system_work.init_lock_word().read_owner(), 0);
        assert_eq!(
            hardware.operations,
            [
                HardwareOperation::CardToArm7,
                HardwareOperation::CartridgeToArm7,
                HardwareOperation::CartridgeToArm7,
            ]
        );
    }

    #[test]
    fn arm9_init_lock_waits_for_arm7_to_clear_nonzero_extension() {
        let system_work = OsSystemWork::new();
        system_work.init_lock_word().set_extension_from_peer(0x1234);
        let mut arm9 = OsArm9LockInit::new();
        let mut hardware = LockHardwareFixture::default();
        let temporary_id = OS_MAINP_SYSTEM_LOCK_ID - 1;

        assert_arm9_pending(&mut arm9, &system_work, &mut hardware);
        assert_arm9_pending(&mut arm9, &system_work, &mut hardware);
        assert_arm9_pending(&mut arm9, &system_work, &mut hardware);
        assert_eq!(system_work.init_lock_word().read_owner(), temporary_id);
        assert!(hardware.operations.is_empty());

        system_work.init_lock_word().set_extension_from_peer(0);
        assert_arm9_pending(&mut arm9, &system_work, &mut hardware);
        assert_arm9_pending(&mut arm9, &system_work, &mut hardware);
        assert_eq!(system_work.init_lock_word().read_owner(), temporary_id);
        assert_arm9_pending(&mut arm9, &system_work, &mut hardware);
        assert_arm9_pending(&mut arm9, &system_work, &mut hardware);
        assert_eq!(
            hardware.operations,
            [
                HardwareOperation::CardToArm7,
                HardwareOperation::CartridgeToArm7,
            ]
        );
        assert_arm9_pending(&mut arm9, &system_work, &mut hardware);
        assert_eq!(system_work.init_lock_word().read_owner(), 0);
        assert_arm9_complete(&mut arm9, &system_work, &mut hardware);
        assert_eq!(
            hardware.operations,
            [
                HardwareOperation::CardToArm7,
                HardwareOperation::CartridgeToArm7,
            ]
        );
    }

    #[test]
    fn pxi_callback_checker_and_signal_parameter_are_per_endpoint() {
        let system_work = OsSystemWork::new();
        system_work.set_pxi_callback_checker(OsPxiEndpoint::Arm9, 0x0000_0100);
        system_work.set_pxi_callback_checker(OsPxiEndpoint::Arm7, 0x8000_0000);
        system_work.set_pxi_signal_parameter(OsPxiEndpoint::Arm9, 0x1234);
        system_work.set_pxi_signal_parameter(OsPxiEndpoint::Arm7, 0x5678);

        assert_eq!(
            system_work.pxi_callback_checker(OsPxiEndpoint::Arm9),
            0x0000_0100
        );
        assert_eq!(
            system_work.pxi_callback_checker(OsPxiEndpoint::Arm7),
            0x8000_0000
        );
        assert_eq!(
            system_work.pxi_signal_parameter(OsPxiEndpoint::Arm9),
            0x1234
        );
        assert_eq!(
            system_work.pxi_signal_parameter(OsPxiEndpoint::Arm7),
            0x5678
        );
    }
}
