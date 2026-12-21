//! Coordenação de alto nível do motor Arkeon.
//!
//! A máquina de estados é independente da janela, do renderer e da plataforma.
//! Os sistemas de jogo serão adicionados em módulos próprios conforme o plano.

pub mod alarm;
pub mod audio_output;
pub mod audio_sequence;
pub mod backup_flash_session;
pub mod battle_remaster;
pub mod cartridge_install;
pub mod data_vfs;
pub mod display_layout;
#[allow(unsafe_code)]
pub mod ds_address_ffi;
pub mod fast_forward;
pub mod frame_clock;
pub mod frame_driver;
pub mod frame_pacer;
pub mod gfd_vram_allocator;
#[allow(unsafe_code)]
pub mod gfd_vram_ffi;
pub mod guest_archive;
pub mod guest_file;
pub mod guest_memory;
#[allow(unsafe_code)]
mod guest_memory_storage;
pub mod guest_nitro_fs_file;
#[allow(unsafe_code)]
pub mod gx_bg_ffi;
#[allow(unsafe_code)]
pub mod gx_bg_transfer_ffi;
#[allow(unsafe_code)]
pub mod gx_obj_transfer_ffi;
#[allow(unsafe_code)]
pub mod gx_vram_ffi;
pub mod host_fs;
pub mod host_fs_session;
pub mod idle_frame_pump;
pub mod input_router;
#[allow(unsafe_code)]
pub mod mi_ffi;
mod mod_archive;
pub mod mod_catalog;
pub mod mod_catalog_trust;
pub mod mod_manager;
pub mod nitro_fs_api;
pub mod nitro_fs_archive_registry;
pub mod nitro_fs_archive_session;
#[allow(unsafe_code)]
pub mod nitro_fs_ffi;
pub mod nitro_fs_file_registry;
pub mod nitro_fs_file_runtime;
pub mod nitro_fs_guest_context;
pub mod nitro_fs_runtime;
pub mod nitro_fs_tables;
#[allow(unsafe_code)]
pub mod os_alarm_ffi;
#[allow(unsafe_code)]
pub mod os_exception_ffi;
pub mod os_irq_ffi;
#[allow(unsafe_code)]
pub mod os_thread_ffi;
pub mod os_tick;
pub mod os_tick_ffi;
pub mod overlay_dispatch;
pub mod overlay_runtime;
pub mod platform_events;
pub mod platform_input;
#[allow(unsafe_code)]
pub mod platinum_audio_native_ffi;
pub mod platinum_audio_runtime;
pub mod platinum_audio_scene;
#[allow(unsafe_code)]
pub mod platinum_boot_ffi;
pub mod platinum_bootstrap;
#[allow(unsafe_code)]
pub mod platinum_card_ffi;
#[cfg(test)]
mod platinum_font_tests;
#[cfg(test)]
mod platinum_g2d_transfer_tests;
#[allow(unsafe_code)]
pub mod platinum_gx_ffi;
pub mod platinum_init_system;
pub mod platinum_irq_stack;
pub mod platinum_irq_stack_ffi;
mod platinum_machine_reset;
#[allow(unsafe_code)]
mod platinum_offline_ffi;
pub mod platinum_os_init;
#[cfg(test)]
#[allow(unsafe_code)]
mod platinum_pc_boxes_tests;
#[allow(unsafe_code)]
pub mod platinum_post_init;
#[allow(unsafe_code)]
pub mod platinum_power_ffi;
#[allow(unsafe_code)]
pub mod platinum_rtc_ffi;
#[allow(unsafe_code)]
pub mod platinum_save_init;
#[allow(unsafe_code)]
pub mod platinum_scene_ffi;
pub mod platinum_system_session;
#[cfg(test)]
mod platinum_timekeeping_tests;
#[cfg(test)]
mod platinum_vram_transfer_tests;
#[cfg(any(target_os = "linux", target_os = "android"))]
#[allow(unsafe_code)]
pub mod posix_frame_waiter;
pub mod pxi_ffi;
pub mod save_data_session;
pub mod save_file_store;
pub mod scanline_clock;
pub mod settings;
pub mod settings_store;
pub mod surface_lifecycle;
pub mod timer3;
pub mod timer3_ffi;
#[allow(unsafe_code)]
pub mod tv_records;
pub mod unified_view;
#[allow(unsafe_code)]
pub mod v_alarm_ffi;
pub mod virtual_keyboard;
#[allow(unsafe_code)]
pub mod vram_exclusive_ffi;
#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
pub mod windows_frame_waiter;

pub use os_exception_ffi::OsExceptionInitReport;
pub use platinum_bootstrap::{
    PlatinumArm9GuestSession, PlatinumArm9MemoryBackings, PlatinumMainArenaPreparation,
    PlatinumMainArenaPreparationError, prepare_platinum_main_arena,
};
pub use platinum_irq_stack::{
    PlatinumIrqStackError, PlatinumIrqStackStatus, initialize_platinum_irq_stack_checker,
    platinum_irq_stack_status, set_platinum_irq_stack_warning_offset,
};
pub use platinum_os_init::{
    PlatinumHeapAndTaskManagerInitError, PlatinumHeapAndTaskManagerInitReport, PlatinumMiInitError,
    PlatinumMiInitReport, PlatinumOsExceptionInitError, PlatinumOsInitFoundationError,
    PlatinumOsInitFoundationReport, PlatinumOsThreadInitError, PlatinumOsThreadInitReport,
    PlatinumPostExceptionInitError, PlatinumPostExceptionInitReport, PlatinumVAlarmError,
    PlatinumVAlarmReport, PlatinumVramExclusiveError, PlatinumVramExclusiveReport,
    initialize_platinum_mi_after_exception, initialize_platinum_os_exception,
    initialize_platinum_os_init_foundation, initialize_platinum_os_thread_host,
    initialize_platinum_post_exception_services, initialize_platinum_v_alarm,
    initialize_platinum_vram_exclusive,
};
use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use arkeon_pokeplatinum::{
    CoinCase, CoinSetError, PlayerSaveView, PlayerSaveViewError, ReconstructedSaveData,
    SAVE_TABLE_ENTRY_PLAYER, save_data_init::SaveDataInitEmptySession,
};

use arkeon_ds_services::{
    DsDisplayTimingError, DsDisplayTimingEvents, HostRtcClock, IrqMask, IrqWaitError, IrqWaitQueue,
    PlatinumAudioService, PlatinumRng, RngError, RtcError, VBlankService,
};

use crate::alarm::{AlarmError, AlarmEvent, AlarmId, AlarmQueue};
use crate::backup_flash_session::BackupFlashFileSession;
use crate::frame_clock::FrameClock;
use crate::guest_memory::{DsInputService, GuestMemoryDomain, PxiReceiveService};
use crate::input_router::{InputRouterError, InputRouterHandle};
use crate::nitro_fs_ffi::bind_nitro_fs_api;
use crate::os_tick::{HostMonotonicClock, OsTickClock, OsTickClockError};
use crate::platinum_boot_ffi::bind_platinum_boot_api;
use crate::platinum_card_ffi::bind_platinum_card_backup_api;
use crate::platinum_init_system::{PlatinumInitSystemError, run_platinum_init_system};
use crate::platinum_post_init::{PlatinumPostInitError, run_platinum_post_init};
use crate::platinum_system_session::{
    PlatinumMachineResetReport, PlatinumNitroFsRuntime, PlatinumNitroFsSlot,
    PlatinumSystemBootReport, PlatinumSystemBootState,
};
use crate::timer3::{Timer3Clock, Timer3ClockError};

/// Etapas válidas do ciclo de vida do aplicativo e do motor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnginePhase {
    /// Nenhum cartucho foi selecionado.
    AwaitingCartridge,
    /// A identidade do cartucho foi validada.
    CartridgeValidated,
    /// Os dados locais do jogo estão sendo preparados.
    LoadingGameData,
    /// O motor está pronto para iniciar uma sessão.
    Ready,
    /// Uma sessão está em execução.
    Running,
    /// A sessão está pausada.
    Paused,
    /// O motor foi encerrado.
    Stopped,
}

/// Transições não permitidas entre etapas do motor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidTransition {
    /// Etapa atual do motor.
    pub from: EnginePhase,
    /// Etapa solicitada.
    pub to: EnginePhase,
}

impl Display for InvalidTransition {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "transição não permitida: {:?} -> {:?}",
            self.from, self.to
        )
    }
}

impl Error for InvalidTransition {}

/// Estado mínimo do ciclo de vida do Arkeon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineLifecycle {
    phase: EnginePhase,
}

impl Default for EngineLifecycle {
    fn default() -> Self {
        Self::new()
    }
}

impl EngineLifecycle {
    /// Cria o motor aguardando a seleção de um cartucho.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            phase: EnginePhase::AwaitingCartridge,
        }
    }

    /// Retorna a etapa atual.
    #[must_use]
    pub const fn phase(&self) -> EnginePhase {
        self.phase
    }

    /// Solicita uma transição e rejeita sequências inválidas.
    pub fn transition_to(&mut self, next: EnginePhase) -> Result<(), InvalidTransition> {
        let allowed = matches!(
            (self.phase, next),
            (
                EnginePhase::AwaitingCartridge,
                EnginePhase::CartridgeValidated
            ) | (
                EnginePhase::CartridgeValidated,
                EnginePhase::LoadingGameData
            ) | (EnginePhase::LoadingGameData, EnginePhase::Ready)
                | (EnginePhase::Ready, EnginePhase::Running)
                | (EnginePhase::Running, EnginePhase::Paused)
                | (EnginePhase::Paused, EnginePhase::Running)
                | (EnginePhase::Running, EnginePhase::Stopped)
                | (EnginePhase::Paused, EnginePhase::Stopped)
                | (EnginePhase::Ready, EnginePhase::Stopped)
                | (EnginePhase::LoadingGameData, EnginePhase::Stopped)
                | (EnginePhase::AwaitingCartridge, EnginePhase::Stopped)
        );

        if !allowed {
            return Err(InvalidTransition {
                from: self.phase,
                to: next,
            });
        }

        self.phase = next;
        Ok(())
    }
}

/// Estado econômico mínimo do jogador restaurado a partir do campo de moedas
/// já decodificado pelo futuro leitor de SaveData.
#[derive(Debug)]
pub struct PlayerEconomy {
    coin_case: CoinCase,
}

impl PlayerEconomy {
    /// Restaura o estado econômico a partir do valor de moedas extraído do save.
    ///
    /// Este método não lê nem grava arquivos de save: recebe o campo numérico
    /// após a camada de dados fazer essa decodificação.
    pub fn from_saved_coin_field(saved_coins: u16) -> Result<Self, CoinSetError> {
        let mut coin_case = CoinCase::new();
        coin_case.set(u32::from(saved_coins))?;
        Ok(Self { coin_case })
    }

    /// Retorna o saldo atual por meio da implementação upstream de Coins.
    #[must_use]
    pub fn coin_balance(&self) -> u16 {
        self.coin_case.balance()
    }

    /// Consulta se a unidade upstream permite adicionar a quantidade informada.
    #[must_use]
    pub fn can_add_coins(&self, amount: u16) -> bool {
        self.coin_case.can_add(amount)
    }

    /// Executa a operação original de adição de moedas.
    pub fn add_coins(&mut self, amount: u16) -> bool {
        self.coin_case.add(amount)
    }

    /// Executa a operação original de subtração de moedas.
    pub fn subtract_coins(&mut self, amount: u16) -> bool {
        self.coin_case.subtract(amount)
    }
}

/// Coordenador headless da sessão e do estado mínimo de jogador.
#[derive(Debug)]
pub struct GameRuntime {
    lifecycle: EngineLifecycle,
    platinum_guest_session: Mutex<Option<PlatinumArm9GuestSession>>,
    platinum_backup_session: Mutex<Option<BackupFlashFileSession>>,
    platinum_save_data: Mutex<Option<SaveDataInitEmptySession>>,
    platinum_nitro_fs: Mutex<Option<PlatinumNitroFsSlot>>,
    platinum_system_boot: PlatinumSystemBootState,
    platinum_scene_initialized: bool,
    platinum_rtc_initialized: bool,
    player_economy: Option<PlayerEconomy>,
    os_tick_clock: OsTickClock,
    timer3_clock: Timer3Clock,
    alarm_queue: AlarmQueue,
    irq_wait_queue: IrqWaitQueue,
    pxi_receive_service: Mutex<Option<PxiReceiveService>>,
    ds_input_service: Mutex<Option<DsInputService>>,
    input_router: Mutex<Option<InputRouterHandle>>,
    input_router_errors: AtomicU64,
    pxi_irq_service_errors: AtomicU64,
    pxi_touch_panel_notification_drops: AtomicU64,
    c_irq_check_flag_errors: AtomicU64,
    platinum_audio_service: PlatinumAudioService,
    host_rtc_clock: Option<HostRtcClock>,
    rng: Mutex<PlatinumRng>,
    vblank_service: VBlankService,
    frame_clock: Mutex<FrameClock>,
}

impl Default for GameRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl GameRuntime {
    /// Cria uma sessão aguardando cartucho e sem estado econômico carregado.
    #[must_use]
    pub fn new() -> Self {
        Self {
            lifecycle: EngineLifecycle::new(),
            platinum_guest_session: Mutex::new(None),
            platinum_backup_session: Mutex::new(None),
            platinum_save_data: Mutex::new(None),
            platinum_nitro_fs: Mutex::new(None),
            platinum_system_boot: PlatinumSystemBootState::NotStarted,
            platinum_scene_initialized: false,
            platinum_rtc_initialized: false,
            player_economy: None,
            os_tick_clock: OsTickClock::new(),
            timer3_clock: Timer3Clock::new(),
            alarm_queue: AlarmQueue::new(),
            irq_wait_queue: IrqWaitQueue::new(),
            pxi_receive_service: Mutex::new(None),
            ds_input_service: Mutex::new(None),
            input_router: Mutex::new(None),
            input_router_errors: AtomicU64::new(0),
            pxi_irq_service_errors: AtomicU64::new(0),
            pxi_touch_panel_notification_drops: AtomicU64::new(0),
            c_irq_check_flag_errors: AtomicU64::new(0),
            platinum_audio_service: PlatinumAudioService::new(),
            host_rtc_clock: None,
            rng: Mutex::new(PlatinumRng::default()),
            vblank_service: VBlankService::new(),
            frame_clock: Mutex::new(FrameClock::new()),
        }
    }

    /// Acessa o plano de controle de áudio próprio desta sessão de Platinum.
    ///
    /// O serviço não implica que o dispatcher NNS ou a saída do dispositivo
    /// estejam conectados; chamadas do jogo ainda precisam de uma ponte própria.
    #[must_use]
    pub const fn platinum_audio_service(&self) -> &PlatinumAudioService {
        &self.platinum_audio_service
    }

    /// Acessa o plano de controle de áudio para inicialização e comandos host.
    pub fn platinum_audio_service_mut(&mut self) -> &mut PlatinumAudioService {
        &mut self.platinum_audio_service
    }

    /// Re-semeia o fluxo LCRNG de gameplay desta sessão.
    pub fn reseed_lcrng(&self, seed: u32) {
        self.rng
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .lcrng_mut()
            .reseed(seed);
    }

    /// Avança o fluxo LCRNG e retorna a saída original de 16 bits.
    pub fn next_lcrng_u16(&self) -> u16 {
        self.rng
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .lcrng_mut()
            .next_u16()
    }

    /// Executa a redução original de `LCRNG_RandMod`.
    pub fn lcrng_rand_mod(&self, modulus: u16) -> Result<u16, RngError> {
        self.rng
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .lcrng_mut()
            .rand_mod(modulus)
    }

    /// Re-semeia o fluxo SPL usado por efeitos do jogo.
    pub fn reseed_spl_random(&self, seed: u32) {
        self.rng
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .spl_mut()
            .reseed(seed);
    }

    /// Avança o fluxo SPL e retorna os bits mais significativos solicitados.
    pub fn next_spl_random_bits(&self, bits: u8) -> Result<u32, RngError> {
        self.rng
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .spl_mut()
            .next_bits(bits)
    }

    /// Acessa o serviço de eventos VBlank da sessão.
    ///
    /// O loop de plataforma publica cada borda observada; consumidores podem
    /// obter snapshots ou aguardar o próximo frame sem polling.
    #[must_use]
    pub const fn vblank_service(&self) -> &VBlankService {
        &self.vblank_service
    }

    /// Retorna a fase atual da sessão.
    #[must_use]
    pub const fn phase(&self) -> EnginePhase {
        self.lifecycle.phase()
    }

    /// Transfere a sessão ARM9 materializada para o proprietário do runtime.
    ///
    /// A instalação só ocorre durante LoadingGameData, depois da validação do
    /// cartucho e antes de Ready/Running. O runtime passa a manter o mesmo mapa
    /// guest que contém Main RAM e DTCM durante a vida da sessão.
    pub fn attach_platinum_guest_session(
        &mut self,
        session: PlatinumArm9GuestSession,
    ) -> Result<(), GameRuntimeError> {
        let actual = self.phase();
        if actual != EnginePhase::LoadingGameData {
            return Err(GameRuntimeError::PlatinumGuestSessionAttachOutsideLoadingPhase { actual });
        }
        let guest_session = self
            .platinum_guest_session
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        if guest_session.is_some() {
            return Err(GameRuntimeError::PlatinumGuestSessionAlreadyAttached);
        }

        // Preserve a civil RTC configured by the frontend before the guest
        // session is attached. InitSystem configures PXI before InitRTC runs.
        if let Some(clock) = self.host_rtc_clock {
            session
                .memory()
                .pxi_receive_service()
                .configure_rtc_clock(clock);
        }
        *guest_session = Some(session);
        Ok(())
    }

    /// Acessa a sessão ARM9 retida pelo runtime.
    ///
    /// Exige acesso mutável ao coordenador para que o worker de VBlank não
    /// possa compartilhar simultaneamente o mapa guest.
    pub fn platinum_guest_session(&mut self) -> Option<&PlatinumArm9GuestSession> {
        self.platinum_guest_session
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
    }

    /// Acessa mutavelmente a mesma sessão ARM9 durante bootstrap e execução.
    pub fn platinum_guest_session_mut(&mut self) -> Option<&mut PlatinumArm9GuestSession> {
        self.platinum_guest_session
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
    }

    /// Executa uma operação exclusiva sobre a memória guest ARM9 retida pelo runtime.
    ///
    /// O lock da sessão permanece adquirido durante toda a closure, impedindo
    /// concorrência com DISPSTAT/VCOUNT, bindings C ou outras rotinas que usem
    /// o mapa. A closure deve terminar antes de devolver o controle ao event loop;
    /// não retenha referências nem chame novamente métodos de GameRuntime que
    /// adquiram o mesmo lock.
    ///
    /// Este é o ponto de acesso para adaptadores de frame que precisam consumir
    /// GX e compor o framebuffer da mesma sessão Platinum sem expor o wrapper
    /// PlatinumArm9GuestSession nem seus backings internos.
    pub fn with_platinum_guest_memory_mut<R>(
        &self,
        operation: impl FnOnce(&mut crate::guest_memory::GuestMemorySession) -> R,
    ) -> Result<R, GameRuntimeError> {
        let mut guest_session = self
            .platinum_guest_session
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let session = guest_session
            .as_mut()
            .ok_or(GameRuntimeError::PlatinumGuestSessionMissing)?;
        Ok(operation(session.memory_mut()))
    }

    /// Retira a sessão ARM9 somente depois que o runtime alcança Stopped.
    ///
    /// A chamada transfere a propriedade para o responsável pelo teardown;
    /// executar este método antes de parar o jogo deixaria endereços guest e
    /// ponteiros C sem backing válido.
    pub fn take_platinum_guest_session(
        &mut self,
    ) -> Result<Option<PlatinumArm9GuestSession>, GameRuntimeError> {
        let actual = self.phase();
        if actual != EnginePhase::Stopped {
            return Err(GameRuntimeError::PlatinumGuestSessionDetachBeforeStop { actual });
        }
        Ok(self
            .platinum_guest_session
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .take())
    }

    /// Anexa o arquivo .sav/backup flash à mesma sessão de jogo.
    ///
    /// O arquivo só pode ser anexado durante LoadingGameData e permanece
    /// pertencendo ao runtime até Stopped.
    pub fn attach_platinum_backup_session(
        &mut self,
        session: BackupFlashFileSession,
    ) -> Result<(), GameRuntimeError> {
        let actual = self.phase();
        if actual != EnginePhase::LoadingGameData {
            return Err(
                GameRuntimeError::PlatinumBackupSessionAttachOutsideLoadingPhase { actual },
            );
        }
        let backup_session = self
            .platinum_backup_session
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        if backup_session.is_some() {
            return Err(GameRuntimeError::PlatinumBackupSessionAlreadyAttached);
        }
        *backup_session = Some(session);
        Ok(())
    }

    /// Acessa a sessão de backup flash retida pelo runtime.
    pub fn platinum_backup_session(&mut self) -> Option<&BackupFlashFileSession> {
        self.platinum_backup_session
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
    }

    /// Acessa mutavelmente o backup flash da sessão atual.
    pub fn platinum_backup_session_mut(&mut self) -> Option<&mut BackupFlashFileSession> {
        self.platinum_backup_session
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
    }

    /// Acessa o SaveData nativo possuído por esta sessão, quando inicializado.
    #[must_use]
    pub fn has_platinum_save_data(&self) -> bool {
        self.platinum_save_data
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// Anexa o objeto SaveData nativo durante a preparação dos dados do jogo.
    pub fn attach_platinum_save_data(
        &mut self,
        save_data: SaveDataInitEmptySession,
    ) -> Result<(), GameRuntimeError> {
        let actual = self.phase();
        if actual != EnginePhase::LoadingGameData {
            return Err(GameRuntimeError::PlatinumSaveDataAttachOutsideLoadingPhase { actual });
        }
        let slot = self
            .platinum_save_data
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        if slot.is_some() {
            return Err(GameRuntimeError::PlatinumSaveDataAlreadyAttached);
        }
        *slot = Some(save_data);
        Ok(())
    }

    /// Libera o SaveData possuído pelo runtime depois que a sessão chega a Stopped.
    ///
    /// A alocação é devolvida ao heap SAVE nesta chamada; o ponteiro cru nunca
    /// escapa para o chamador e não pode sobreviver ao reset das heaps Platinum.
    pub fn release_platinum_save_data(&mut self) -> Result<bool, GameRuntimeError> {
        let actual = self.phase();
        if actual != EnginePhase::Stopped {
            return Err(GameRuntimeError::PlatinumSaveDataDetachBeforeStop { actual });
        }
        let save_data = self
            .platinum_save_data
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let was_attached = save_data.is_some();
        drop(save_data);
        Ok(was_attached)
    }

    /// Executa uma closure com SaveData_Ptr vinculado à thread chamadora.
    pub fn with_platinum_save_data<R>(
        &mut self,
        operation: impl FnOnce(&mut SaveDataInitEmptySession) -> R,
    ) -> Result<R, GameRuntimeError> {
        let actual = self.phase();
        if !matches!(
            actual,
            EnginePhase::LoadingGameData
                | EnginePhase::Ready
                | EnginePhase::Running
                | EnginePhase::Paused
        ) {
            return Err(GameRuntimeError::PlatinumSaveBindingsOutsideActivePhase { actual });
        }
        let save_data = self
            .platinum_save_data
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
            .ok_or(GameRuntimeError::PlatinumSaveDataMissing)?;
        Ok(save_data.with_binding(operation))
    }

    /// Executa chamadas C com bindings OS, CARD, NitroFS e SaveData da sessão.
    ///
    /// A sessão ARM9 fornece o bitmap OSSystemWork; o arquivo .sav fornece o
    /// chip backup flash; NitroFS e o objeto SaveData são vinculados quando
    /// anexados. Todas as guards permanecem vivas durante operation e são
    /// restauradas em unwind. O handshake OS_InitLock precisa estar concluído
    /// antes de a closure solicitar um lock ID.
    pub fn with_platinum_save_bindings<R>(
        &mut self,
        operation: impl FnOnce() -> R,
    ) -> Result<R, GameRuntimeError> {
        let actual = self.phase();
        if !matches!(
            actual,
            EnginePhase::LoadingGameData
                | EnginePhase::Ready
                | EnginePhase::Running
                | EnginePhase::Paused
        ) {
            return Err(GameRuntimeError::PlatinumSaveBindingsOutsideActivePhase { actual });
        }

        let guest_session = self
            .platinum_guest_session
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
            .ok_or(GameRuntimeError::PlatinumGuestSessionMissing)?;
        let backup_session = self
            .platinum_backup_session
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
            .ok_or(GameRuntimeError::PlatinumBackupSessionMissing)?;

        let _boot_binding = bind_platinum_boot_api(guest_session.memory_mut());
        let _card_binding = bind_platinum_card_backup_api(backup_session);
        let nitro_fs = self
            .platinum_nitro_fs
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut();
        let _nitro_fs_binding = nitro_fs.map(|slot| bind_nitro_fs_api(&mut slot.0));

        let save_data = self
            .platinum_save_data
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        match save_data.as_mut() {
            Some(save_data) => Ok(save_data.with_binding(|_| operation())),
            None => Ok(operation()),
        }
    }

    /// Anexa o NitroFS do cartucho que o `InitSystem` original vai inicializar.
    ///
    /// Só é aceito em LoadingGameData e ainda não inicializado: `FS_Init` e
    /// `FS_LoadTable` pertencem ao código original e são chamados por ele.
    pub fn attach_platinum_nitro_fs(
        &mut self,
        nitro_fs: PlatinumNitroFsRuntime,
    ) -> Result<(), GameRuntimeError> {
        let actual = self.phase();
        if actual != EnginePhase::LoadingGameData {
            return Err(GameRuntimeError::PlatinumNitroFsAttachOutsideLoadingPhase { actual });
        }
        if nitro_fs.is_initialized() || nitro_fs.loaded_tables().is_some() {
            return Err(GameRuntimeError::PlatinumNitroFsAlreadyInitialized);
        }
        let slot = self
            .platinum_nitro_fs
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        if slot.is_some() {
            return Err(GameRuntimeError::PlatinumNitroFsAlreadyAttached);
        }

        // A tabela ARM9 foi validada ao abrir o NitroFS. Instale-a antes de
        // publicar a sessão: NitroMain/Overlay_LoadByID não podem observar uma
        // sessão anexada sem o registry correspondente.
        arkeon_pokeplatinum::nitro_overlay::install_arm9_overlay_table(
            nitro_fs.arm9_overlay_table(),
        )
        .map_err(GameRuntimeError::PlatinumNitroOverlayTable)?;

        *slot = Some(PlatinumNitroFsSlot(nitro_fs));
        Ok(())
    }

    /// Acessa o NitroFS retido pelo runtime.
    pub fn platinum_nitro_fs(&mut self) -> Option<&PlatinumNitroFsRuntime> {
        self.platinum_nitro_fs
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|slot| &slot.0)
    }

    /// Retira o NitroFS somente depois que o runtime alcança Stopped.
    pub fn take_platinum_nitro_fs(
        &mut self,
    ) -> Result<Option<PlatinumNitroFsRuntime>, GameRuntimeError> {
        let actual = self.phase();
        if actual != EnginePhase::Stopped {
            return Err(GameRuntimeError::PlatinumNitroFsDetachBeforeStop { actual });
        }
        Ok(self
            .platinum_nitro_fs
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .map(|slot| slot.0))
    }

    /// Estado do boot original `InitSystem` desta sessão.
    #[must_use]
    pub const fn platinum_system_boot_state(&self) -> &PlatinumSystemBootState {
        &self.platinum_system_boot
    }

    /// Relatório do boot original, se `InitSystem` concluiu nesta sessão.
    #[must_use]
    pub fn platinum_system_boot_report(&self) -> Option<&PlatinumSystemBootReport> {
        match &self.platinum_system_boot {
            PlatinumSystemBootState::Initialized(report) => Some(report),
            PlatinumSystemBootState::NotStarted | PlatinumSystemBootState::Failed => None,
        }
    }

    /// Executa `InitSystem`, `InitVRAM` e `InitKeypadAndTouchpad` originais
    /// sobre a sessão ARM9 e o NitroFS retidos por este runtime.
    ///
    /// Diferente do diagnóstico de curta duração, o mapa guest, heaps, `gSystem`,
    /// task managers e tabelas FAT/FNT continuam pertencendo ao runtime depois
    /// do retorno e são reutilizados por `with_platinum_system_bindings`. Só pode
    /// ocorrer uma vez por sessão; uma falha marca o boot como `Failed` e exige
    /// descartar a sessão depois de Stopped.
    pub fn run_platinum_init_system(
        &mut self,
    ) -> Result<&PlatinumSystemBootReport, GameRuntimeError> {
        let actual = self.phase();
        if actual != EnginePhase::LoadingGameData {
            return Err(GameRuntimeError::PlatinumSystemBootOutsideLoadingPhase { actual });
        }
        match self.platinum_system_boot {
            PlatinumSystemBootState::NotStarted => {}
            PlatinumSystemBootState::Initialized(_) => {
                return Err(GameRuntimeError::PlatinumSystemAlreadyBooted);
            }
            PlatinumSystemBootState::Failed => {
                return Err(GameRuntimeError::PlatinumSystemBootFailedEarlier);
            }
        }

        let guest_session = self
            .platinum_guest_session
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
            .ok_or(GameRuntimeError::PlatinumGuestSessionMissing)?;
        let nitro_fs = self
            .platinum_nitro_fs
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
            .ok_or(GameRuntimeError::PlatinumNitroFsMissing)?;

        let result = run_platinum_init_system(guest_session, &mut nitro_fs.0)
            .map_err(GameRuntimeError::PlatinumInitSystem)
            .and_then(|init_system| {
                run_platinum_post_init(guest_session)
                    .map(|post_init| PlatinumSystemBootReport {
                        init_system,
                        post_init,
                    })
                    .map_err(GameRuntimeError::PlatinumPostInit)
            });

        match result {
            Ok(report) => {
                self.platinum_system_boot = PlatinumSystemBootState::Initialized(Box::new(report));
                Ok(self
                    .platinum_system_boot_report()
                    .expect("relatório acabou de ser registrado"))
            }
            Err(error) => {
                // Pré-condições recusadas antes da chamada C não sujam a sessão.
                if !matches!(
                    error,
                    GameRuntimeError::PlatinumInitSystem(
                        PlatinumInitSystemError::EntryPointNotLinked
                            | PlatinumInitSystemError::NitroFsAlreadyInitialized
                            | PlatinumInitSystemError::PlatinumHeapAlreadyInitialized
                            | PlatinumInitSystemError::SystemAlreadyInitialized
                    )
                ) {
                    self.platinum_system_boot = PlatinumSystemBootState::Failed;
                }
                Err(error)
            }
        }
    }

    /// Reset de máquina: devolve o processo ao power-on do DS depois de Stopped.
    ///
    /// Equivale ao `bw_port_reset` do Eidos para o Arkeon: devolve task
    /// managers, heaps, arenas, globais C, IRQ, Timer 3, OS Tick, alarmes, RTC
    /// e sinais OS/GX/CARD/PM ao estado inicial. Primeiro libera o objeto
    /// SaveData enquanto o heap SAVE ainda está vivo; depois limpa os serviços
    /// e só então libera ARM9, NitroFS e o arquivo .sav. Um novo `GameRuntime`
    /// pode executar `InitSystem` outra vez no mesmo processo.
    ///
    /// Recusa se outra sessão possui a máquina: este runtime não executou
    /// InitSystem, mas heaps Platinum estão inicializados.
    pub fn reset_platinum_machine(
        &mut self,
    ) -> Result<PlatinumMachineResetReport, GameRuntimeError> {
        let actual = self.phase();
        if actual != EnginePhase::Stopped {
            return Err(GameRuntimeError::PlatinumMachineResetBeforeStop { actual });
        }
        if matches!(
            self.platinum_system_boot,
            PlatinumSystemBootState::NotStarted
        ) && arkeon_ds_services::platinum_heap_ffi::Arkeon_PlatinumHeapIsInitialized() != 0
        {
            return Err(GameRuntimeError::PlatinumMachineOwnedByAnotherSession);
        }

        let guest_session = self
            .platinum_guest_session
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let nitro_fs = self
            .platinum_nitro_fs
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let backup_session = self
            .platinum_backup_session
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let save_data = self
            .platinum_save_data
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        self.platinum_scene_initialized = false;
        self.platinum_rtc_initialized = false;
        let report = PlatinumMachineResetReport {
            previous_boot_state: std::mem::replace(
                &mut self.platinum_system_boot,
                PlatinumSystemBootState::NotStarted,
            ),
            released_guest_session: guest_session.is_some(),
            released_nitro_fs: nitro_fs.is_some(),
            released_backup_session: backup_session.is_some(),
            released_save_data: save_data.is_some(),
        };

        // SaveData deve ser devolvido ao heap SAVE enquanto os heaps e gSystem
        // ainda estão vivos. Depois disso o reset pode limpar os serviços C.
        drop(save_data);

        // SAFETY: Stopped e `&mut self` garantem que nenhuma binding desta
        // sessão está ativa e que o frame worker não executa código C. As
        // memórias referenciadas por gSystem/heaps ainda estão vivas aqui.
        #[allow(unsafe_code)]
        unsafe {
            platinum_machine_reset::reset_platinum_machine_globals();
        }

        // Só depois de desvincular todos os ponteiros C as memórias são liberadas.
        drop(nitro_fs);
        drop(backup_session);
        drop(guest_session);
        Ok(report)
    }

    /// Executa código C de Platinum com as bindings persistentes da sessão.
    ///
    /// Vincula na thread atual a memória guest/OS/MI, o NitroFS (`FS_*`), se
    /// houver `.sav` o CARD, e o SaveData se já estiver anexado. As bindings
    /// referenciam os mesmos objetos que o `InitSystem` original inicializou
    /// e são desfeitas ao sair, inclusive em unwind. Exige boot concluído e
    /// uma fase ativa.
    pub fn with_platinum_system_bindings<R>(
        &mut self,
        operation: impl FnOnce() -> R,
    ) -> Result<R, GameRuntimeError> {
        let actual = self.phase();
        if !matches!(
            actual,
            EnginePhase::LoadingGameData
                | EnginePhase::Ready
                | EnginePhase::Running
                | EnginePhase::Paused
        ) {
            return Err(GameRuntimeError::PlatinumSystemBindingsOutsideActivePhase { actual });
        }
        if self.platinum_system_boot_report().is_none() {
            return Err(GameRuntimeError::PlatinumSystemNotBooted);
        }

        let guest_session = self
            .platinum_guest_session
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
            .ok_or(GameRuntimeError::PlatinumGuestSessionMissing)?;
        let nitro_fs = self
            .platinum_nitro_fs
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
            .ok_or(GameRuntimeError::PlatinumNitroFsMissing)?;
        let backup_session = self
            .platinum_backup_session
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut();

        // OS_InitThread creates the scheduler identities, but Nitro APIs are
        // dispatched through per-host-thread TLS. Bind the current token owner
        // for this synchronous C call so OS_Sleep/Yield/Scheduler APIs route
        // to the same session and identity as the caller.
        let thread_runtime = guest_session
            .memory()
            .os_thread_host_runtime()
            .ok_or(GameRuntimeError::PlatinumOsThreadExecutionBindingFailed)?;
        let current_thread = thread_runtime
            .current_thread()
            .ok_or(GameRuntimeError::PlatinumOsThreadExecutionBindingFailed)?;
        let _thread_execution = guest_session
            .memory()
            .bind_os_thread_execution(current_thread)
            .map_err(|_| GameRuntimeError::PlatinumOsThreadExecutionBindingFailed)?;

        let _boot_binding = bind_platinum_boot_api(guest_session.memory_mut());
        let _nitro_fs_binding = bind_nitro_fs_api(&mut nitro_fs.0);
        let _card_binding = backup_session.map(bind_platinum_card_backup_api);

        let save_data = self
            .platinum_save_data
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        match save_data.as_mut() {
            Some(save_data) => Ok(save_data.with_binding(|_| operation())),
            None => Ok(operation()),
        }
    }

    /// Executa InitRTC original usando PXI e o mesmo mapa guest da sessão.
    ///
    /// Exige InitSystem concluído; o binding PXI é criado e removido junto às
    /// demais bindings de sistema. A rotina deve ocorrer antes de SaveData_Init,
    /// como na sequência original de NitroMain.
    /// Informa se InitRTC original concluiu nesta sessão.
    #[must_use]
    pub const fn is_platinum_rtc_initialized(&self) -> bool {
        self.platinum_rtc_initialized
    }

    /// Executa sub_0202419C original antes de InitRTC, como em NitroMain.
    ///
    /// A rotina prepara o estado de troca de buffers da máquina. Ela é
    /// executada sob as mesmas bindings guest/NitroFS/CARD de InitSystem e
    /// precisa limpar a flag de troca pendente antes de o RTC ser inicializado.
    pub fn initialize_platinum_scene_state(&mut self) -> Result<(), GameRuntimeError> {
        let actual = self.phase();
        if actual != EnginePhase::LoadingGameData {
            return Err(GameRuntimeError::PlatinumSceneInitOutsideLoadingPhase { actual });
        }
        if self.platinum_system_boot_report().is_none() {
            return Err(GameRuntimeError::PlatinumSceneInitBeforeSystemBoot);
        }
        if self.platinum_scene_initialized {
            return Err(GameRuntimeError::PlatinumSceneAlreadyInitialized);
        }

        self.with_platinum_system_bindings(|| {
            crate::platinum_scene_ffi::run_original_platinum_scene_state_init();
            !crate::platinum_scene_ffi::platinum_scene_swap_is_pending()
        })?
        .then_some(())
        .ok_or(GameRuntimeError::PlatinumSceneInitFailed)?;
        self.platinum_scene_initialized = true;
        Ok(())
    }

    /// Informa se o estado original de cena/swaps concluiu nesta sessão.
    #[must_use]
    pub const fn is_platinum_scene_initialized(&self) -> bool {
        self.platinum_scene_initialized
    }

    /// Executa InitRTC original uma única vez depois de InitSystem e sub_0202419C.
    pub fn initialize_platinum_rtc(
        &mut self,
    ) -> Result<crate::platinum_rtc_ffi::PlatinumRtcInitReport, GameRuntimeError> {
        if self.platinum_system_boot_report().is_none() {
            return Err(GameRuntimeError::PlatinumSystemNotBooted);
        }
        if !self.platinum_scene_initialized {
            return Err(GameRuntimeError::PlatinumSceneNotInitialized);
        }
        if self.platinum_rtc_initialized {
            return Err(GameRuntimeError::PlatinumRtcAlreadyInitialized);
        }
        let report = self
            .with_platinum_system_bindings(crate::platinum_rtc_ffi::run_original_platinum_rtc_init)?
            .map_err(GameRuntimeError::PlatinumRtcInitFailure)?;
        self.platinum_rtc_initialized = true;
        Ok(report)
    }

    /// Inicializa e retém o SaveData original de Pokémon Platinum.
    ///
    /// Exige InitSystem/NitroFS/RTC prontos, ARM9 e CARD anexados, OS tick ativo.
    /// Aceita backups vazios e saves válidos quando LoadCheck, State_Load e
    /// Extra_LoadCheck originais concluem; Corrupt/Error permanecem bloqueados.
    pub fn initialize_platinum_save_data(&mut self) -> Result<(), GameRuntimeError> {
        crate::platinum_save_init::initialize_save_data(self)
    }

    /// Compatibilidade para callers que usam o nome anterior da inicialização de jogo novo.
    pub fn initialize_platinum_empty_save(&mut self) -> Result<(), GameRuntimeError> {
        self.initialize_platinum_save_data()
    }

    /// Retira o arquivo .sav somente depois que o runtime alcança Stopped.
    pub fn take_platinum_backup_session(
        &mut self,
    ) -> Result<Option<BackupFlashFileSession>, GameRuntimeError> {
        let actual = self.phase();
        if actual != EnginePhase::Stopped {
            return Err(GameRuntimeError::PlatinumBackupSessionDetachBeforeStop { actual });
        }
        Ok(self
            .platinum_backup_session
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .take())
    }

    /// Configura ou atualiza o RTC civil a partir do offset UTC local da plataforma.
    ///
    /// O adaptador de plataforma deve fornecer o offset local atual em minutos
    /// (por exemplo, -180 para UTC-03:00) e atualizá-lo quando o fuso efetivo mudar.
    /// O RTC permanece ausente até que a plataforma configure esse valor, evitando
    /// tratar UTC como horário civil local por padrão.
    pub fn configure_host_rtc(&mut self, local_utc_offset_minutes: i16) -> Result<(), RtcError> {
        match self.host_rtc_clock.as_mut() {
            Some(clock) => clock.set_local_utc_offset_minutes(local_utc_offset_minutes)?,
            None => {
                self.host_rtc_clock = Some(HostRtcClock::new(local_utc_offset_minutes)?);
            }
        }

        let clock = self.host_rtc_clock.expect("RTC host configurado acima");

        // The guest PXI responder is owned by the ARM9 session, not by the
        // runtime's optional platform-facing receive service. Update it when
        // the timezone changes after attachment as well as before attachment.
        if let Some(session) = self
            .platinum_guest_session
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
        {
            session
                .memory()
                .pxi_receive_service()
                .configure_rtc_clock(clock);
        }

        let current_service = self
            .pxi_receive_service
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(service) = current_service.as_ref() {
            service.configure_rtc_clock(clock);
        }
        Ok(())
    }

    /// Retorna o relógio civil configurado pela plataforma, se disponível.
    #[must_use]
    pub const fn host_rtc_clock(&self) -> Option<&HostRtcClock> {
        self.host_rtc_clock.as_ref()
    }

    /// Retorna acesso mutável ao RTC para relógio fixo de testes ou ajustes de plataforma.
    pub fn host_rtc_clock_mut(&mut self) -> Option<&mut HostRtcClock> {
        self.host_rtc_clock.as_mut()
    }

    /// Atualiza o tick DS a partir de uma amostra monotônica do host.
    ///
    /// A primeira amostra estabelece o epoch do sistema. A origem é separada
    /// da origem de timers iniciados pelo jogo, como `Timer_Start`.
    pub fn sample_os_tick(&mut self, monotonic_nanos: u64) -> Result<u64, GameRuntimeError> {
        self.os_tick_clock
            .sample(monotonic_nanos)
            .map_err(GameRuntimeError::InvalidOsTickSample)
    }

    /// Inicializa o contador OS tick usando a origem monotônica do host.
    ///
    /// Representa o ponto de inicialização equivalente a `OS_InitTick`.
    pub fn initialize_os_tick_clock(&mut self, source: &HostMonotonicClock) {
        self.os_tick_clock.start(source.elapsed_nanos());
    }

    /// Amostra o contador OS tick usando a fonte monotônica nativa.
    pub fn sample_host_os_tick(
        &mut self,
        source: &HostMonotonicClock,
    ) -> Result<u64, GameRuntimeError> {
        self.sample_os_tick(source.elapsed_nanos())
    }

    /// Retorna o último tick DS aceito pelo runtime.
    #[must_use]
    pub const fn os_tick(&self) -> Option<u64> {
        self.os_tick_clock.current_tick()
    }

    /// Informa se o relógio OS Tick foi inicializado nesta sessão.
    ///
    /// Corresponde ao estado observável de OS_IsTickAvailable.
    #[must_use]
    pub const fn os_tick_available(&self) -> bool {
        self.os_tick_clock.current_tick().is_some()
    }

    /// Retorna o tick atual ou informa que OS_InitTick ainda não foi chamado.
    ///
    /// O método Rust preserva o pré-requisito do NitroSDK em vez de devolver
    /// silenciosamente um valor quando o relógio não está disponível.
    pub fn get_os_tick(&self) -> Result<u64, GameRuntimeError> {
        self.os_tick().ok_or(GameRuntimeError::OsTickNotInitialized)
    }

    /// Inicia ou reinicia o Timer 3 a partir de uma amostra monotônica.
    ///
    /// A origem é independente da origem global de `OS_GetTick`, como em
    /// `Timer_Start` no código do jogo.
    pub fn start_timer3(&mut self, monotonic_nanos: u64) {
        self.timer3_clock.start(monotonic_nanos);
    }

    /// Inicia o Timer 3 usando a fonte monotônica nativa da plataforma.
    pub fn start_timer3_from_host(&mut self, source: &HostMonotonicClock) {
        self.start_timer3(source.elapsed_nanos());
    }

    /// Atualiza e retorna o timestamp de 64 bits do Timer 3.
    pub fn sample_timer3_timestamp(
        &mut self,
        monotonic_nanos: u64,
    ) -> Result<u64, GameRuntimeError> {
        self.timer3_clock
            .sample(monotonic_nanos)
            .map_err(GameRuntimeError::InvalidTimer3Sample)
    }

    /// Atualiza o timestamp do Timer 3 usando a fonte monotônica nativa.
    pub fn sample_host_timer3_timestamp(
        &mut self,
        source: &HostMonotonicClock,
    ) -> Result<u64, GameRuntimeError> {
        self.sample_timer3_timestamp(source.elapsed_nanos())
    }

    /// Retorna o último timestamp do Timer 3, se iniciado.
    #[must_use]
    pub const fn timer3_timestamp(&self) -> Option<u64> {
        self.timer3_clock.timestamp()
    }

    /// Agenda um alarme de uso único após a quantidade informada de ticks.
    ///
    /// Requer que pelo menos uma amostra do relógio DS já tenha sido aceita.
    pub fn schedule_alarm_after(&mut self, delay_ticks: u64) -> Result<AlarmId, GameRuntimeError> {
        let now = self
            .os_tick()
            .ok_or(GameRuntimeError::OsTickNotInitialized)?;
        self.alarm_queue
            .schedule_once_after(now, delay_ticks)
            .map_err(GameRuntimeError::AlarmQueue)
    }

    /// Agenda um alarme periódico com atraso inicial e período não nulo.
    pub fn schedule_repeating_alarm_after(
        &mut self,
        first_delay_ticks: u64,
        period_ticks: NonZeroU64,
    ) -> Result<AlarmId, GameRuntimeError> {
        let now = self
            .os_tick()
            .ok_or(GameRuntimeError::OsTickNotInitialized)?;
        self.alarm_queue
            .schedule_repeating_after(now, first_delay_ticks, period_ticks)
            .map_err(GameRuntimeError::AlarmQueue)
    }

    /// Cancela um alarme pendente.
    ///
    /// Retorna false quando o ID já venceu, foi cancelado ou não pertence à fila.
    pub fn cancel_alarm(&mut self, id: AlarmId) -> bool {
        self.alarm_queue.cancel(id)
    }

    /// Atualiza o tick monotônico e retira os alarmes vencidos nessa amostra.
    ///
    /// Os eventos são devolvidos ao chamador; callbacks não são executados dentro
    /// do scheduler. Isso permite que o despachante escolha o contexto seguro.
    pub fn poll_due_alarms(
        &mut self,
        monotonic_nanos: u64,
    ) -> Result<Vec<AlarmEvent>, GameRuntimeError> {
        let now = self.sample_os_tick(monotonic_nanos)?;
        Ok(self.alarm_queue.poll_due(now))
    }

    /// Atualiza o tick pela fonte monotônica nativa e retira os alarmes vencidos.
    pub fn poll_due_alarms_from_host(
        &mut self,
        source: &HostMonotonicClock,
    ) -> Result<Vec<AlarmEvent>, GameRuntimeError> {
        self.poll_due_alarms(source.elapsed_nanos())
    }

    /// Quantidade de alarmes ativos na fila do runtime.
    #[must_use]
    pub fn pending_alarm_count(&self) -> usize {
        self.alarm_queue.len()
    }

    fn lock_frame_clock(&self) -> MutexGuard<'_, FrameClock> {
        self.frame_clock
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Número de limites de frame/VBlank concluídos pelo runtime.
    #[must_use]
    pub fn completed_frame_count(&self) -> u64 {
        self.lock_frame_clock().frame()
    }

    /// Tick nominal observado no último limite de frame concluído.
    #[must_use]
    pub fn frame_tick(&self) -> u64 {
        self.lock_frame_clock().tick()
    }

    /// Publishes a completed host frame and dispatches an enabled VBlank IRQ.
    ///
    /// The frame clock advances before any waiter or registered C handler runs.
    /// Session-local waiters receive the supplied mask; the C compatibility
    /// layer dispatches OS_IE_V_BLANK only when its logical IE and IME are enabled.
    pub fn signal_vblank(&self, mask: IrqMask) -> Result<u64, GameRuntimeError> {
        self.signal_vblank_with_commit(mask, |_| {})
    }

    /// Confirma o limite de VBlank e executa o commit visual antes de acordar waiters.
    ///
    /// A sequência é: avançar o contador nominal do frame, executar o commit
    /// fornecido pelo compositor, sinalizar a fila Rust e então despachar o
    /// handler C de VBlank. A closure deve ser curta e não bloquear; ela é o
    /// ponto para trocar buffers/sombras de estado que só podem mudar no VBlank.
    pub fn signal_vblank_with_commit(
        &self,
        mask: IrqMask,
        commit: impl FnOnce(u64),
    ) -> Result<u64, GameRuntimeError> {
        self.signal_vblank_after_render(mask, commit, |_| {})
    }

    /// Conclui um frame de hardware e só entrega a IRQ depois da renderização.
    ///
    /// Esta ordem é usada pelo halt hook do boot nativo: atualizar o contador,
    /// confirmar o estado visual em VBlank, renderizar a imagem confirmada e,
    /// por último, publicar/despachar a interrupção que pode acordar NitroMain.
    /// A lógica do jogo não é executada aqui; ela continua na thread original
    /// e avança até sua próxima chamada a OS_WaitIrq.
    pub fn signal_vblank_after_render(
        &self,
        mask: IrqMask,
        commit: impl FnOnce(u64),
        render: impl FnOnce(u64),
    ) -> Result<u64, GameRuntimeError> {
        if mask.is_empty() {
            return Err(GameRuntimeError::IrqWait(IrqWaitError::EmptyMask));
        }

        let frame = {
            let mut clock = self.lock_frame_clock();
            clock.advance_frame();
            clock.frame()
        };

        self.publish_ds_input_frame(frame);
        commit(frame);
        render(frame);
        let tick = self.frame_tick();
        self.vblank_service.publish(frame, tick);

        self.irq_wait_queue
            .signal(mask)
            .map_err(GameRuntimeError::IrqWait)?;
        os_irq_ffi::dispatch_host_vblank();
        Ok(frame)
    }

    /// Prepara um frame para o caminho NitroMain sem tomar a interrupção ainda.
    ///
    /// Confirma os registros visuais e levanta IF no limite de VBlank. Depois
    /// atualiza o relógio e renderiza ainda dentro do halt hook; o dispatcher
    /// chama `dispatch_pending_platform_irqs` somente após o hook retornar.
    pub fn prepare_vblank_after_render(
        &self,
        mask: IrqMask,
        commit: impl FnOnce(u64),
        render: impl FnOnce(u64),
    ) -> Result<u64, GameRuntimeError> {
        if mask.is_empty() {
            return Err(GameRuntimeError::IrqWait(IrqWaitError::EmptyMask));
        }

        let next_frame = self.lock_frame_clock().frame().saturating_add(1);

        // Publica a entrada compartilhada antes de confirmar o frame e levantar
        // IF. O dispatcher só entrega a interrupção depois do retorno do halt hook.
        self.publish_ds_input_frame(next_frame);
        commit(next_frame);
        os_irq_ffi::raise_host_irq_request(mask);

        let (frame, tick) = {
            let mut clock = self.lock_frame_clock();
            clock.advance_frame();
            (clock.frame(), clock.tick())
        };
        self.vblank_service.publish(frame, tick);
        render(frame);
        Ok(frame)
    }

    /// Conclui o frame quando o provider de DISPSTAT já publicou a borda VBlank.
    ///
    /// Diferentemente de `prepare_vblank_after_render`, este caminho não cria
    /// um pedido IF sintético: `update_platinum_display_timing` é a única fonte
    /// de HBlank/VBlank/VCount quando há uma sessão guest ativa. Assim o bit IF
    /// depende dos enables reais de DISPSTAT. O dispatcher continua sendo
    /// chamado somente depois que o halt hook retorna.
    pub fn complete_display_frame_after_render(
        &self,
        commit: impl FnOnce(u64),
        render: impl FnOnce(u64),
    ) -> u64 {
        let next_frame = self.lock_frame_clock().frame().saturating_add(1);

        self.publish_ds_input_frame(next_frame);
        commit(next_frame);

        let (frame, tick) = {
            let mut clock = self.lock_frame_clock();
            clock.advance_frame();
            (clock.frame(), clock.tick())
        };
        self.vblank_service.publish(frame, tick);
        render(frame);
        frame
    }

    /// Instala o roteador compartilhado entre o adaptador host e o runtime.
    ///
    /// O roteador é opcional: sem ele, GuestMemorySession mantém o contrato
    /// anterior e pode receber entrada diretamente por DsInputService::set_state.
    pub fn install_input_router(&self, router: InputRouterHandle) -> Option<InputRouterHandle> {
        self.input_router
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .replace(router)
    }

    /// Remove o roteador host e devolve seu handle compartilhado.
    pub fn remove_input_router(&self) -> Option<InputRouterHandle> {
        self.input_router
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    /// Número de falhas ao publicar o estado mesclado no dispositivo DS.
    #[must_use]
    pub fn input_router_error_count(&self) -> u64 {
        self.input_router_errors.load(Ordering::Acquire)
    }

    /// Atualiza a origem física do adaptador host.
    pub fn set_host_input_state(
        &self,
        state: arkeon_ds_services::DsInputState,
    ) -> Result<(), InputRouterError> {
        let router = self
            .input_router
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .ok_or(InputRouterError::RouterNotInstalled)?;
        router.set_host_state(state)
    }

    /// Agenda um pressionamento reproduzível em um frame DS absoluto.
    pub fn schedule_input_press(
        &self,
        frame: u64,
        buttons: u16,
        hold: u64,
    ) -> Result<(), InputRouterError> {
        let router = self
            .input_router
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .ok_or(InputRouterError::RouterNotInstalled)?;
        router.schedule_press(frame, buttons, hold)
    }

    /// Injeta botões por uma duração limitada de frames DS.
    pub fn inject_input(&self, buttons: u16, frames: u32) -> Result<(), InputRouterError> {
        let router = self
            .input_router
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .ok_or(InputRouterError::RouterNotInstalled)?;
        router.inject(buttons, frames)
    }

    /// Instala o dispositivo de entrada compartilhado com GuestMemorySession.
    ///
    /// O mesmo estado é publicado antes da lógica no FrameDriver e antes do
    /// VBlank no frame pump do boot real. O retorno preserva o handle anterior.
    pub fn install_ds_input_service(&self, service: DsInputService) -> Option<DsInputService> {
        self.ds_input_service
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .replace(service)
    }

    /// Remove o dispositivo de entrada host desta sessão.
    pub fn remove_ds_input_service(&self) -> Option<DsInputService> {
        self.ds_input_service
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    /// Publica a entrada física usando o identificador do FrameClock.
    ///
    /// Retorna None quando a sessão ainda não possui um dispositivo de entrada.
    pub fn publish_ds_input_frame(
        &self,
        frame_number: u64,
    ) -> Option<arkeon_ds_services::DsInputSnapshot> {
        // O ARM7 amostra o stylus do estado host pendente antes da publicação
        // do frame, como no handoff de entrada do hardware DS.
        let router = self
            .input_router
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(router) = router {
            match router.publish_frame(frame_number) {
                Ok(state) => {
                    let input_service = self
                        .ds_input_service
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .clone();
                    if input_service.is_some_and(|service| service.set_state(state).is_err()) {
                        self.input_router_errors.fetch_add(1, Ordering::Relaxed);
                    }
                }
                Err(_) => {
                    self.input_router_errors.fetch_add(1, Ordering::Relaxed);
                }
            }
        }

        let pxi_service = self
            .pxi_receive_service
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(service) = pxi_service {
            let report = service.advance_touch_panel_frame(frame_number);
            if report.notifications_dropped != 0 {
                self.pxi_touch_panel_notification_drops
                    .fetch_add(report.notifications_dropped as u64, Ordering::Relaxed);
            }
        }

        self.ds_input_service
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|service| service.publish_frame(frame_number))
    }

    /// Instala o serviço PXI ARM9 usado quando IRQ 18 chega sem handler Nitro C.
    ///
    /// O serviço contém handles Arc do transporte/tabela da sessão, não ponteiros
    /// emprestados. O retorno é o serviço anteriormente instalado, se houver.
    pub fn install_pxi_receive_service(
        &self,
        service: PxiReceiveService,
    ) -> Option<PxiReceiveService> {
        if let Some(clock) = self.host_rtc_clock {
            service.configure_rtc_clock(clock);
        }
        let mut current = self
            .pxi_receive_service
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        current.replace(service)
    }

    /// Remove o serviço PXI host e devolve seu handle.
    pub fn remove_pxi_receive_service(&self) -> Option<PxiReceiveService> {
        self.pxi_receive_service
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    /// Publica DISPSTAT/VCOUNT a partir de uma amostra temporal do DS.
    ///
    /// Quando a sessão ARM9 existe, atualiza os registradores guest e converte
    /// somente as bordas habilitadas em pedidos IF HBlank/VBlank/VCount. Os
    /// handlers não são executados aqui: o dispatcher toma os pedidos em um
    /// ponto seguro do guest ou quando o hook Idle retorna após um sinal. Retorna
    /// `None` sem sessão guest.
    pub fn update_platinum_display_timing(
        &self,
        frame: u64,
        line: u16,
        cycle_in_line: u16,
    ) -> Result<Option<DsDisplayTimingEvents>, DsDisplayTimingError> {
        let events = {
            let mut guest_session = self
                .platinum_guest_session
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let Some(session) = guest_session.as_mut() else {
                return Ok(None);
            };
            session
                .memory_mut()
                .update_display_timing(frame, line, cycle_in_line)?
        };

        let mut irq_bits = 0_u32;
        if events.vblank_irq_requested {
            irq_bits |= os_irq_ffi::OS_IE_V_BLANK;
        }
        if events.hblank_irq_requested {
            irq_bits |= os_irq_ffi::OS_IE_H_BLANK;
        }
        if events.vcount_irq_requested {
            irq_bits |= os_irq_ffi::OS_IE_V_COUNT;
        }
        if irq_bits != 0 {
            os_irq_ffi::raise_host_irq_request(IrqMask::new(irq_bits));
        }

        Ok(Some(events))
    }

    /// Número de falhas ao drenar PXI após uma IRQ 18 entregue.
    #[must_use]
    pub fn pxi_irq_service_error_count(&self) -> u64 {
        self.pxi_irq_service_errors.load(Ordering::Acquire)
    }

    /// Número de falhas ao publicar flags C ou acordar a fila Nitro após uma IRQ.
    #[must_use]
    pub fn c_irq_check_flag_error_count(&self) -> u64 {
        self.c_irq_check_flag_errors.load(Ordering::Acquire)
    }

    /// Número acumulado de notificações automáticas do Touch Panel não enfileiradas.
    #[must_use]
    pub fn pxi_touch_panel_notification_drop_count(&self) -> u64 {
        self.pxi_touch_panel_notification_drops
            .load(Ordering::Acquire)
    }

    /// Toma pedidos IF depois do retorno de OS_Halt e executa os handlers.
    ///
    /// O dispatcher C registrado continua tendo precedência. Quando IRQ 18
    /// chega e sua entrada ainda é o handler vazio padrão, o adaptador Rust PXI
    /// da sessão drena a FIFO antes de acordar waiters. O host idle cede o token
    /// só depois que esta função retorna.
    pub fn dispatch_pending_platform_irqs(&self) -> IrqMask {
        let delivered = os_irq_ffi::dispatch_pending_host_irqs();
        if delivered.is_empty() {
            return delivered;
        }

        let pxi_receive_irq = IrqMask::new(os_irq_ffi::OS_IE_FIFO_RECV);
        if delivered.intersects(pxi_receive_irq)
            && os_irq_ffi::host_irq_has_default_handler(os_irq_ffi::OS_IE_FIFO_RECV)
        {
            let service = self
                .pxi_receive_service
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            if let Some(service) = service
                && service.dispatch_pending(GuestMemoryDomain::Arm9).is_err()
            {
                self.pxi_irq_service_errors.fetch_add(1, Ordering::Relaxed);
            }
        }

        if delivered.intersects(IrqMask::new(os_irq_ffi::OS_IE_TIMER3)) {
            timer3_ffi::mark_host_timer3_irq_delivered();
        }

        // OS_WaitIrq/OS_WaitVBlankIntr consultam a fila C, não apenas a fila
        // Rust do GameRuntime. O handoff é deferred no idle para que os handlers
        // terminem antes de a launcher recuperar o run-token.
        if os_irq_ffi::signal_host_irq_check_flag(delivered).is_err() {
            self.c_irq_check_flag_errors.fetch_add(1, Ordering::Relaxed);
        }

        self.irq_wait_queue
            .signal(delivered)
            .expect("o dispatcher só entrega máscaras IRQ não vazias");
        delivered
    }

    /// Espera a flag do VBlank e retorna o contador de frames observado.
    pub fn wait_for_vblank(&self, mask: IrqMask, clear: bool) -> Result<u64, GameRuntimeError> {
        self.wait_irq(mask, clear)?;
        Ok(self.completed_frame_count())
    }

    /// Sinaliza flags de IRQ observáveis pelo serviço hospedeiro de espera.
    ///
    /// O produtor chama este método quando um evento de IRQ foi entregue pelo
    /// adaptador de plataforma. A máscara permanece fornecida pelo adaptador;
    /// este runtime não fixa valores numéricos de OS_IE_*.
    pub fn signal_irq_check_flag(&self, mask: IrqMask) -> Result<(), GameRuntimeError> {
        self.irq_wait_queue
            .signal(mask)
            .map_err(GameRuntimeError::IrqWait)?;
        // Publica o mesmo evento na fila global que acorda os módulos C upstream.
        os_irq_ffi::signal_host_irq_check_flag(mask).map_err(GameRuntimeError::IrqWait)
    }

    /// Entrega um overflow real de Timer 3 produzido pelo adaptador da plataforma.
    ///
    /// O adaptador deve chamar este método somente quando sua origem de tempo
    /// confirmar um overflow. O método não cria um temporizador nem gera eventos
    /// periódicos; apenas passa o evento pelo dispatcher IE/IME e publica as
    /// fontes efetivamente entregues na fila IRQ desta sessão. O handler C
    /// registrado por `Timer_Start` continua responsável pela flag C global.
    ///
    /// Retorna `Ok(false)` quando a máscara Timer 3 ou o IME lógico impedem
    /// a entrega. A origem automática do evento continua sendo responsabilidade
    /// da camada de plataforma.
    pub fn deliver_timer3_overflow(&self) -> Result<bool, GameRuntimeError> {
        let timer3 = IrqMask::new(os_irq_ffi::OS_IE_TIMER3);
        let delivered = os_irq_ffi::dispatch_host_irq(timer3);
        if delivered.is_empty() {
            return Ok(false);
        }

        self.irq_wait_queue
            .signal(delivered)
            .map_err(GameRuntimeError::IrqWait)?;
        Ok(true)
    }
    /// Polls the Timer_Start clock for elapsed Timer 3 overflows.
    ///
    /// Call this from the future host event loop. The C handler is dispatched
    /// first (and publishes the global C flag); on successful delivery, this
    /// session's Rust IRQ waiters receive the same Timer 3 mask.
    pub fn poll_host_timer3_irq(&self) -> Result<bool, GameRuntimeError> {
        let delivered =
            timer3_ffi::poll_host_timer3_irq().map_err(GameRuntimeError::InvalidTimer3Sample)?;
        if !delivered {
            return Ok(false);
        }

        self.irq_wait_queue
            .signal(IrqMask::new(os_irq_ffi::OS_IE_TIMER3))
            .map_err(GameRuntimeError::IrqWait)?;
        Ok(true)
    }

    /// Consulta as flags de IRQ pendentes sem consumi-las.
    #[must_use]
    pub fn pending_irq_check_flags(&self) -> IrqMask {
        self.irq_wait_queue.pending()
    }

    /// Limpa explicitamente flags de IRQ e retorna quais estavam pendentes.
    pub fn clear_irq_check_flags(&self, mask: IrqMask) -> Result<IrqMask, GameRuntimeError> {
        let runtime_flags = self
            .irq_wait_queue
            .clear(mask)
            .map_err(GameRuntimeError::IrqWait)?;
        let host_flags =
            os_irq_ffi::clear_host_irq_check_flags(mask).map_err(GameRuntimeError::IrqWait)?;
        Ok(runtime_flags | host_flags)
    }

    /// Consulta flags IRQ sem bloquear, consumindo-as opcionalmente.
    pub fn try_wait_irq(
        &self,
        mask: IrqMask,
        clear: bool,
    ) -> Result<Option<IrqMask>, GameRuntimeError> {
        let observed = self
            .irq_wait_queue
            .try_wait_for_any(mask, clear)
            .map_err(GameRuntimeError::IrqWait)?;
        Ok(observed)
    }

    /// Bloqueia até uma das flags solicitadas ficar pendente.
    ///
    /// Com `clear=true`, os bits observados são consumidos; com `false`,
    /// permanecem latched. O runtime não executa handlers dentro da espera.
    pub fn wait_irq(&self, mask: IrqMask, clear: bool) -> Result<IrqMask, GameRuntimeError> {
        let observed = self
            .irq_wait_queue
            .wait_for_any(mask, clear)
            .map_err(GameRuntimeError::IrqWait)?;
        // A fila global permanece latched para os consumidores C; somente
        // OS_WaitIrq(clear=TRUE) ou clear_irq_check_flags a limpa.
        Ok(observed)
    }

    /// Solicita uma transição de fase.
    ///
    /// O runtime exige o estado econômico antes de permitir a fase Ready.
    pub fn transition_to(&mut self, next: EnginePhase) -> Result<(), GameRuntimeError> {
        if next == EnginePhase::Ready && self.player_economy.is_none() {
            return Err(GameRuntimeError::PlayerEconomyMissing);
        }

        self.lifecycle
            .transition_to(next)
            .map_err(GameRuntimeError::InvalidTransition)
    }

    /// Restaura o campo de moedas durante a preparação dos dados do jogo.
    ///
    /// O valor deve vir de uma etapa de decodificação externa; este coordenador
    /// não interpreta blocos binários nem persiste alterações no save.
    pub fn load_player_economy(&mut self, saved_coin_field: u16) -> Result<(), GameRuntimeError> {
        if self.phase() != EnginePhase::LoadingGameData {
            return Err(GameRuntimeError::PlayerEconomyLoadOutsideLoadingPhase {
                actual: self.phase(),
            });
        }

        if self.player_economy.is_some() {
            return Err(GameRuntimeError::PlayerEconomyAlreadyLoaded);
        }

        let economy = PlayerEconomy::from_saved_coin_field(saved_coin_field)
            .map_err(GameRuntimeError::InvalidSavedCoinBalance)?;
        self.player_economy = Some(economy);
        Ok(())
    }

    /// Restaura a economia a partir de uma página PlayerSave já isolada.
    ///
    /// A fatia precisa começar no primeiro byte da estrutura PlayerSave. O parser
    /// do arquivo bruto e a validação dos footers/checksums ainda pertencem à
    /// camada de SaveData, que deve entregar uma página já validada.
    pub fn load_player_economy_from_player_page(
        &mut self,
        player_page: &mut [u8],
    ) -> Result<(), GameRuntimeError> {
        if self.phase() != EnginePhase::LoadingGameData {
            return Err(GameRuntimeError::PlayerEconomyLoadOutsideLoadingPhase {
                actual: self.phase(),
            });
        }

        if self.player_economy.is_some() {
            return Err(GameRuntimeError::PlayerEconomyAlreadyLoaded);
        }

        let saved_coins = PlayerSaveView::new(player_page)
            .map_err(GameRuntimeError::InvalidPlayerSavePage)?
            .coin_balance();
        self.load_player_economy(saved_coins)
    }

    /// Grava o saldo atual na página PlayerSave já isolada.
    ///
    /// Este método altera somente os dois bytes do campo coins; não grava setores
    /// no arquivo de save nem recalcula os checksums dos blocos.
    pub fn write_player_economy_to_player_page(
        &self,
        player_page: &mut [u8],
    ) -> Result<(), GameRuntimeError> {
        let economy = self
            .player_economy
            .as_ref()
            .ok_or(GameRuntimeError::PlayerEconomyMissing)?;
        let mut view =
            PlayerSaveView::new(player_page).map_err(GameRuntimeError::InvalidPlayerSavePage)?;
        view.set_coin_balance(economy.coin_balance())
            .map_err(GameRuntimeError::InvalidSavedCoinBalance)
    }

    /// Restaura a economia diretamente da página Player reconstruída do save.
    ///
    /// A página é localizada pelo ID `SAVE_TABLE_ENTRY_PLAYER` original de
    /// Platinum. O leitor de save valida os footers e escolhe as cópias antes
    /// desta chamada; `with_page_mut` mantém o CRC16 da página sincronizado.
    pub fn load_player_economy_from_save_data(
        &mut self,
        save_data: &mut ReconstructedSaveData,
    ) -> Result<(), GameRuntimeError> {
        save_data
            .with_page_mut(SAVE_TABLE_ENTRY_PLAYER, |page| {
                self.load_player_economy_from_player_page(page)
            })
            .ok_or(GameRuntimeError::SaveDataPageUnavailable {
                page_id: SAVE_TABLE_ENTRY_PLAYER,
            })?
    }

    /// Grava a economia atual diretamente na página Player do save reconstruído.
    ///
    /// A página é localizada pelo ID original de Platinum e seu CRC16 é
    /// recalculado ao término da alteração. Isso ainda não grava o arquivo .sav
    /// no disco nem atualiza os footers dos blocos Normal/Boxes.
    pub fn write_player_economy_to_save_data(
        &self,
        save_data: &mut ReconstructedSaveData,
    ) -> Result<(), GameRuntimeError> {
        save_data
            .with_page_mut(SAVE_TABLE_ENTRY_PLAYER, |page| {
                self.write_player_economy_to_player_page(page)
            })
            .ok_or(GameRuntimeError::SaveDataPageUnavailable {
                page_id: SAVE_TABLE_ENTRY_PLAYER,
            })?
    }

    /// Consulta o estado econômico, caso já tenha sido restaurado.
    #[must_use]
    pub const fn player_economy(&self) -> Option<&PlayerEconomy> {
        self.player_economy.as_ref()
    }

    /// Permite alterar o estado econômico depois de carregado.
    #[must_use]
    pub fn player_economy_mut(&mut self) -> Option<&mut PlayerEconomy> {
        self.player_economy.as_mut()
    }
}

/// Erros de coordenação da sessão nativa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameRuntimeError {
    /// A máquina de estados recusou a transição solicitada.
    InvalidTransition(InvalidTransition),
    /// A sessão guest só pode ser anexada durante LoadingGameData.
    PlatinumGuestSessionAttachOutsideLoadingPhase {
        /// Fase observada no momento da tentativa.
        actual: EnginePhase,
    },
    /// O runtime não possui uma sessão guest ARM9 anexada.
    PlatinumGuestSessionMissing,
    /// O runtime já possui uma sessão guest ARM9.
    PlatinumGuestSessionAlreadyAttached,
    /// A sessão guest só pode ser retirada depois que o runtime chega a Stopped.
    PlatinumGuestSessionDetachBeforeStop {
        /// Fase observada no momento da tentativa.
        actual: EnginePhase,
    },
    /// O arquivo .sav só pode ser anexado durante LoadingGameData.
    PlatinumBackupSessionAttachOutsideLoadingPhase {
        /// Fase observada no momento da tentativa.
        actual: EnginePhase,
    },
    /// O runtime já possui uma sessão de backup flash.
    PlatinumBackupSessionAlreadyAttached,
    /// SaveData só pode ser anexado durante LoadingGameData.
    PlatinumSaveDataAttachOutsideLoadingPhase {
        /// Fase observada na tentativa.
        actual: EnginePhase,
    },
    /// O runtime já possui um objeto SaveData.
    PlatinumSaveDataAlreadyAttached,
    /// O runtime não possui um objeto SaveData inicializado.
    PlatinumSaveDataMissing,
    /// SaveData só pode ser retirado depois que o runtime chega a Stopped.
    PlatinumSaveDataDetachBeforeStop {
        /// Fase observada na tentativa.
        actual: EnginePhase,
    },
    /// O arquivo .sav só pode ser retirado depois que o runtime chega a Stopped.
    PlatinumBackupSessionDetachBeforeStop {
        /// Fase observada no momento da tentativa.
        actual: EnginePhase,
    },
    /// O runtime não possui um arquivo .sav/backup flash anexado.
    PlatinumBackupSessionMissing,
    /// As bindings nativas de save só podem ser usadas durante uma sessão ativa.
    PlatinumSaveBindingsOutsideActivePhase {
        /// Fase observada no momento da tentativa.
        actual: EnginePhase,
    },
    /// O NitroFS só pode ser anexado durante LoadingGameData.
    PlatinumNitroFsAttachOutsideLoadingPhase {
        /// Fase observada no momento da tentativa.
        actual: EnginePhase,
    },
    /// O NitroFS anexado já passou por FS_Init/FS_LoadTable fora do código original.
    PlatinumNitroFsAlreadyInitialized,
    /// A tabela ARM9 y9 não pôde ser instalada no loader nativo.
    PlatinumNitroOverlayTable(arkeon_pokeplatinum::nitro_overlay::OverlayTableInstallError),
    /// O runtime já possui um NitroFS.
    PlatinumNitroFsAlreadyAttached,
    /// O runtime não possui um NitroFS anexado.
    PlatinumNitroFsMissing,
    /// O NitroFS só pode ser retirado depois que o runtime chega a Stopped.
    PlatinumNitroFsDetachBeforeStop {
        /// Fase observada no momento da tentativa.
        actual: EnginePhase,
    },
    /// InitSystem só pode ser executado durante LoadingGameData.
    PlatinumSystemBootOutsideLoadingPhase {
        /// Fase observada no momento da tentativa.
        actual: EnginePhase,
    },
    /// InitSystem já concluiu nesta sessão.
    PlatinumSystemAlreadyBooted,
    /// Uma tentativa anterior de InitSystem falhou; a sessão deve ser descartada.
    PlatinumSystemBootFailedEarlier,
    /// O InitSystem original falhou.
    PlatinumInitSystem(PlatinumInitSystemError),
    /// InitVRAM/InitKeypadAndTouchpad originais falharam.
    PlatinumPostInit(PlatinumPostInitError),
    /// Inicialização de estado de cena só pode ocorrer durante LoadingGameData.
    PlatinumSceneInitOutsideLoadingPhase {
        /// Fase observada no momento da tentativa.
        actual: EnginePhase,
    },
    /// InitSystem original ainda não concluiu nesta sessão.
    PlatinumSceneInitBeforeSystemBoot,
    /// O estado original de cena já foi inicializado nesta sessão.
    PlatinumSceneAlreadyInitialized,
    /// sub_0202419C deixou uma troca de buffers pendente após a inicialização.
    PlatinumSceneInitFailed,
    /// InitRTC original exige que sub_0202419C já tenha concluído.
    PlatinumSceneNotInitialized,
    /// InitRTC original falhou ao consultar o serviço RTC via PXI.
    PlatinumRtcInitFailure(i32),
    /// InitRTC já concluiu nesta sessão e não pode ser repetido.
    PlatinumRtcAlreadyInitialized,
    /// SaveData_Init exige InitRTC original concluído anteriormente.
    PlatinumRtcNotInitialized,
    /// A identidade Nitro-DWC local não pôde ser criada.
    PlatinumDwcUserData(arkeon_pokeplatinum::dwc_user_data::DwcUserDataError),
    /// A inicialização original SaveData_Init falhou ou recusou o resultado.
    PlatinumSaveDataInitialization(arkeon_pokeplatinum::save_data_init::SaveDataInitError),
    /// As bindings de sistema exigem InitSystem concluído.
    PlatinumSystemNotBooted,
    /// A thread host que chama código C não pôde vincular o token Nitro atual.
    PlatinumOsThreadExecutionBindingFailed,
    /// As bindings de sistema só podem ser usadas durante uma sessão ativa.
    PlatinumSystemBindingsOutsideActivePhase {
        /// Fase observada no momento da tentativa.
        actual: EnginePhase,
    },
    /// O reset de máquina só pode ocorrer depois de Stopped.
    PlatinumMachineResetBeforeStop {
        /// Fase observada no momento da tentativa.
        actual: EnginePhase,
    },
    /// Outra sessão inicializou a máquina; este runtime não pode resetá-la.
    PlatinumMachineOwnedByAnotherSession,
    /// A sessão não pode ficar pronta sem o estado econômico mínimo.
    PlayerEconomyMissing,
    /// Um alarme foi agendado antes da inicialização do relógio DS.
    OsTickNotInitialized,
    /// A fila de alarmes recusou o agendamento.
    AlarmQueue(AlarmError),
    /// O serviço hospedeiro de espera IRQ recusou a máscara.
    IrqWait(IrqWaitError),
    /// O campo de save só pode ser restaurado durante LoadingGameData.
    PlayerEconomyLoadOutsideLoadingPhase {
        /// Fase observada no momento da tentativa.
        actual: EnginePhase,
    },
    /// O campo de moedas já foi restaurado nesta sessão.
    PlayerEconomyAlreadyLoaded,
    /// A página Player não está disponível no corpo SaveData reconstruído.
    SaveDataPageUnavailable {
        /// ID original da entrada ausente.
        page_id: u32,
    },
    /// A página PlayerSave está truncada ou possui layout C/Rust incompatível.
    InvalidPlayerSavePage(PlayerSaveViewError),
    /// O valor encontrado no save excede o limite definido pelo jogo.
    InvalidSavedCoinBalance(CoinSetError),
    /// A camada hospedeira forneceu uma amostra regressiva do relógio monotônico.
    InvalidOsTickSample(OsTickClockError),
    /// O modelo Timer 3 recusou a amostra monotônica.
    InvalidTimer3Sample(Timer3ClockError),
}

impl Display for GameRuntimeError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidTransition(error) => Display::fmt(error, formatter),
            Self::PlatinumGuestSessionAttachOutsideLoadingPhase { actual } => write!(
                formatter,
                "a sessão ARM9 só pode ser anexada em LoadingGameData (fase atual: {actual:?})"
            ),
            Self::PlatinumGuestSessionMissing => {
                formatter.write_str("o runtime não possui uma sessão ARM9 anexada")
            }
            Self::PlatinumGuestSessionAlreadyAttached => {
                formatter.write_str("o runtime já possui uma sessão ARM9")
            }
            Self::PlatinumGuestSessionDetachBeforeStop { actual } => write!(
                formatter,
                "a sessão ARM9 só pode ser retirada depois de Stopped (fase atual: {actual:?})"
            ),
            Self::PlatinumBackupSessionAttachOutsideLoadingPhase { actual } => write!(
                formatter,
                "o backup flash só pode ser anexado em LoadingGameData (fase atual: {actual:?})"
            ),
            Self::PlatinumBackupSessionAlreadyAttached => {
                formatter.write_str("o runtime já possui uma sessão de backup flash")
            }
            Self::PlatinumSaveDataAttachOutsideLoadingPhase { actual } => write!(
                formatter,
                "SaveData só pode ser anexado em LoadingGameData (fase atual: {actual:?})"
            ),
            Self::PlatinumSaveDataAlreadyAttached => {
                formatter.write_str("o runtime já possui um objeto SaveData")
            }
            Self::PlatinumSaveDataMissing => {
                formatter.write_str("o runtime não possui um objeto SaveData")
            }
            Self::PlatinumSaveDataDetachBeforeStop { actual } => write!(
                formatter,
                "SaveData só pode ser retirado depois de Stopped (fase atual: {actual:?})"
            ),
            Self::PlatinumBackupSessionDetachBeforeStop { actual } => write!(
                formatter,
                "o arquivo .sav só pode ser retirado depois de Stopped (fase atual: {actual:?})"
            ),
            Self::PlatinumBackupSessionMissing => {
                formatter.write_str("o runtime não possui um arquivo .sav/backup flash anexado")
            }
            Self::PlatinumSaveBindingsOutsideActivePhase { actual } => write!(
                formatter,
                "as bindings nativas de save exigem uma sessão ativa (fase atual: {actual:?})"
            ),
            Self::PlatinumNitroFsAttachOutsideLoadingPhase { actual } => write!(
                formatter,
                "o NitroFS só pode ser anexado em LoadingGameData (fase atual: {actual:?})"
            ),
            Self::PlatinumNitroFsAlreadyInitialized => formatter.write_str(
                "o NitroFS já foi inicializado; FS_Init deve ser chamado pelo InitSystem original",
            ),
            Self::PlatinumNitroOverlayTable(error) => {
                write!(formatter, "tabela ARM9 y9: {error}")
            }
            Self::PlatinumNitroFsAlreadyAttached => {
                formatter.write_str("o runtime já possui um NitroFS")
            }
            Self::PlatinumNitroFsMissing => {
                formatter.write_str("o runtime não possui um NitroFS anexado")
            }
            Self::PlatinumNitroFsDetachBeforeStop { actual } => write!(
                formatter,
                "o NitroFS só pode ser retirado depois de Stopped (fase atual: {actual:?})"
            ),
            Self::PlatinumSystemBootOutsideLoadingPhase { actual } => write!(
                formatter,
                "InitSystem só pode ser executado em LoadingGameData (fase atual: {actual:?})"
            ),
            Self::PlatinumSystemAlreadyBooted => {
                formatter.write_str("InitSystem já foi executado nesta sessão")
            }
            Self::PlatinumSystemBootFailedEarlier => formatter.write_str(
                "uma execução anterior de InitSystem falhou; descarte a sessão depois de Stopped",
            ),
            Self::PlatinumInitSystem(error) => write!(formatter, "InitSystem: {error}"),
            Self::PlatinumPostInit(error) => {
                write!(formatter, "InitVRAM/InitKeypadAndTouchpad: {error}")
            }
            Self::PlatinumSceneInitOutsideLoadingPhase { actual } => write!(
                formatter,
                "sub_0202419C só pode ser executada em LoadingGameData (fase atual: {actual:?})"
            ),
            Self::PlatinumSceneInitBeforeSystemBoot => {
                formatter.write_str("sub_0202419C exige InitSystem concluído")
            }
            Self::PlatinumSceneAlreadyInitialized => {
                formatter.write_str("sub_0202419C já foi executada nesta sessão")
            }
            Self::PlatinumSceneInitFailed => {
                formatter.write_str("sub_0202419C deixou uma troca de buffers pendente")
            }
            Self::PlatinumSceneNotInitialized => {
                formatter.write_str("InitRTC exige sub_0202419C concluída")
            }
            Self::PlatinumRtcInitFailure(code) => {
                write!(formatter, "InitRTC original falhou com RTCResult={code}")
            }
            Self::PlatinumRtcAlreadyInitialized => {
                formatter.write_str("InitRTC já foi executado nesta sessão")
            }
            Self::PlatinumRtcNotInitialized => {
                formatter.write_str("SaveData_Init exige InitRTC original concluído")
            }
            Self::PlatinumDwcUserData(error) => {
                write!(formatter, "identidade Nitro-DWC local: {error:?}")
            }
            Self::PlatinumSaveDataInitialization(error) => {
                write!(formatter, "SaveData_Init original: {error}")
            }
            Self::PlatinumSystemNotBooted => {
                formatter.write_str("InitSystem ainda não concluiu nesta sessão")
            }
            Self::PlatinumOsThreadExecutionBindingFailed => formatter.write_str(
                "não foi possível vincular a thread host à identidade Nitro que possui o token",
            ),
            Self::PlatinumSystemBindingsOutsideActivePhase { actual } => write!(
                formatter,
                "as bindings de sistema exigem uma sessão ativa (fase atual: {actual:?})"
            ),
            Self::PlatinumMachineResetBeforeStop { actual } => write!(
                formatter,
                "o reset de máquina exige Stopped (fase atual: {actual:?})"
            ),
            Self::PlatinumMachineOwnedByAnotherSession => formatter.write_str(
                "outra sessão inicializou a máquina Platinum; somente ela pode resetá-la",
            ),
            Self::PlayerEconomyMissing => {
                formatter.write_str("estado econômico do jogador não foi carregado")
            }
            Self::OsTickNotInitialized => {
                formatter.write_str("o relógio de ticks DS ainda não foi inicializado")
            }
            Self::AlarmQueue(error) => write!(formatter, "fila de alarmes: {error}"),
            Self::IrqWait(error) => write!(formatter, "espera de IRQ: {error}"),
            Self::PlayerEconomyLoadOutsideLoadingPhase { actual } => write!(
                formatter,
                "o estado econômico só pode ser carregado em LoadingGameData (fase atual: {actual:?})"
            ),
            Self::PlayerEconomyAlreadyLoaded => {
                formatter.write_str("o estado econômico já foi carregado nesta sessão")
            }
            Self::SaveDataPageUnavailable { page_id } => {
                write!(
                    formatter,
                    "página SaveTable {page_id} não encontrada no save reconstruído"
                )
            }
            Self::InvalidPlayerSavePage(error) => {
                write!(formatter, "página PlayerSave inválida: {error}")
            }
            Self::InvalidSavedCoinBalance(error) => {
                write!(formatter, "campo de moedas do save inválido: {error}")
            }
            Self::InvalidOsTickSample(error) => {
                write!(formatter, "amostra inválida do relógio monotônico: {error}")
            }
            Self::InvalidTimer3Sample(error) => {
                write!(formatter, "amostra inválida do Timer 3: {error}")
            }
        }
    }
}

impl Error for GameRuntimeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::InvalidTransition(error) => Some(error),
            Self::InvalidPlayerSavePage(error) => Some(error),
            Self::InvalidSavedCoinBalance(error) => Some(error),
            Self::InvalidOsTickSample(error) => Some(error),
            Self::InvalidTimer3Sample(error) => Some(error),
            Self::AlarmQueue(error) => Some(error),
            Self::IrqWait(error) => Some(error),
            Self::PlatinumInitSystem(error) => Some(error),
            Self::PlatinumPostInit(error) => Some(error),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::num::NonZeroU64;
    use std::sync::Arc;

    use crate::data_vfs::DataVfs;
    use crate::nitro_fs_archive_registry::FsArchiveTokenRegistry;
    use crate::nitro_fs_runtime::NitroFsRuntime;
    use crate::os_irq_ffi;
    use arkeon_ds_services::{IrqMask, PlatinumAudioError};

    use super::{
        CoinSetError, EngineLifecycle, EnginePhase, GameRuntime, GameRuntimeError,
        HostMonotonicClock, InvalidTransition, IrqWaitError, OsTickClockError, Timer3ClockError,
    };
    use arkeon_pokeplatinum::{
        PlayerSaveView, PlayerSaveViewError, ReconstructedSaveData, SAVE_TABLE_ENTRY_PLAYER,
        SaveBlockDecision, SaveCopyId, SaveDataLoadReport, SaveDataLoadResult,
        SaveSectorComparison, SaveTablePage, crc16_ccitt, player_save_layout,
    };

    #[test]
    fn follows_the_initialization_path() {
        let mut engine = EngineLifecycle::new();
        engine
            .transition_to(EnginePhase::CartridgeValidated)
            .expect("cartucho validado");
        engine
            .transition_to(EnginePhase::LoadingGameData)
            .expect("preparação de dados");
        engine
            .transition_to(EnginePhase::Ready)
            .expect("motor pronto");
        engine
            .transition_to(EnginePhase::Running)
            .expect("sessão iniciada");
        assert_eq!(engine.phase(), EnginePhase::Running);
    }

    #[test]
    fn rejects_skipping_required_steps() {
        let mut engine = EngineLifecycle::new();
        assert_eq!(
            engine.transition_to(EnginePhase::Running),
            Err(InvalidTransition {
                from: EnginePhase::AwaitingCartridge,
                to: EnginePhase::Running,
            })
        );
    }

    #[test]
    fn can_abort_while_loading_game_data() {
        let mut engine = EngineLifecycle::new();
        engine
            .transition_to(EnginePhase::CartridgeValidated)
            .expect("cartucho validado");
        engine
            .transition_to(EnginePhase::LoadingGameData)
            .expect("preparação de dados");
        engine
            .transition_to(EnginePhase::Stopped)
            .expect("abortar preparação de dados");
        assert_eq!(engine.phase(), EnginePhase::Stopped);
    }

    fn runtime_in_loading_phase() -> GameRuntime {
        let mut runtime = GameRuntime::new();
        runtime
            .transition_to(EnginePhase::CartridgeValidated)
            .expect("cartucho validado");
        runtime
            .transition_to(EnginePhase::LoadingGameData)
            .expect("preparação de dados");
        runtime
    }

    #[test]
    fn attaching_platinum_nitro_fs_installs_the_cartridges_arm9_overlay_table() {
        let _guard = os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let reader: crate::platinum_system_session::PlatinumCartridgeReader = Box::new(
            Cursor::new(crate::nitro_fs_runtime::tests::synthetic_rom_with_arm9_overlay()),
        );
        let nitro_fs: crate::platinum_system_session::PlatinumNitroFsRuntime =
            NitroFsRuntime::new_owned(
                reader,
                Arc::new(FsArchiveTokenRegistry::new()),
                DataVfs::empty(),
            )
            .expect("NitroFS possuído com tabela y9");

        let mut runtime = runtime_in_loading_phase();
        runtime
            .attach_platinum_nitro_fs(nitro_fs)
            .expect("anexar NitroFS deve instalar o y9 antes de publicar a sessão");

        assert_eq!(
            runtime
                .platinum_nitro_fs()
                .expect("NitroFS anexado")
                .arm9_overlay_table()
                .len(),
            1
        );

        arkeon_pokeplatinum::nitro_overlay::reset_arm9_overlay_table();
    }

    fn synthetic_reconstructed_player_save(coins: u16) -> ReconstructedSaveData {
        let layout = player_save_layout();
        let mut body = vec![0_u8; layout.size];
        {
            let mut view = PlayerSaveView::new(&mut body).expect("layout PlayerSave");
            view.set_coin_balance(coins).expect("saldo sintético");
        }

        let checksum = crc16_ccitt(&body);
        ReconstructedSaveData {
            report: SaveDataLoadReport {
                result: SaveDataLoadResult::Ok,
                global_counter: Some(1),
                normal: SaveBlockDecision {
                    block_id: 0,
                    comparison: SaveSectorComparison::Valid,
                    selected_copy: Some(SaveCopyId::Primary),
                    footer: None,
                },
                boxes: SaveBlockDecision {
                    block_id: 1,
                    comparison: SaveSectorComparison::Valid,
                    selected_copy: Some(SaveCopyId::Primary),
                    footer: None,
                },
                diagnostics: Vec::new(),
            },
            body: Some(body),
            pages: vec![SaveTablePage {
                page_id: SAVE_TABLE_ENTRY_PLAYER,
                size: u32::try_from(layout.size).expect("PlayerSave cabe em u32"),
                location: 0,
                checksum,
                block_id: 0,
            }],
            page_checksums: Some(vec![checksum]),
        }
    }

    #[test]
    fn runtime_exposes_os_tick_availability_and_checked_getter() {
        let mut runtime = GameRuntime::new();
        assert!(!runtime.os_tick_available());
        assert_eq!(
            runtime.get_os_tick(),
            Err(GameRuntimeError::OsTickNotInitialized)
        );

        runtime.sample_os_tick(500).unwrap();
        assert!(runtime.os_tick_available());
        assert_eq!(runtime.get_os_tick(), Ok(0));
    }

    #[test]
    fn runtime_samples_monotonic_ds_ticks_without_call_count_drift() {
        let mut runtime = GameRuntime::new();
        assert_eq!(runtime.os_tick(), None);

        assert_eq!(runtime.sample_os_tick(1_000_000).unwrap(), 0);
        assert_eq!(runtime.sample_os_tick(1_060_000).unwrap(), 31);
        assert_eq!(runtime.os_tick(), Some(31));
        assert_eq!(runtime.sample_os_tick(1_060_000).unwrap(), 31);
    }

    #[test]
    fn runtime_rejects_regressing_monotonic_tick_samples() {
        let mut runtime = GameRuntime::new();
        runtime.sample_os_tick(100).unwrap();
        runtime.sample_os_tick(200).unwrap();

        assert_eq!(
            runtime.sample_os_tick(199),
            Err(GameRuntimeError::InvalidOsTickSample(
                OsTickClockError::MonotonicTimeWentBackwards {
                    previous_nanos: 200,
                    current_nanos: 199,
                }
            ))
        );
        assert_eq!(runtime.os_tick(), Some(0));
    }

    #[test]
    fn runtime_timer3_has_an_independent_start_epoch_and_64_bit_timestamp() {
        let mut runtime = GameRuntime::new();
        assert_eq!(
            runtime.sample_timer3_timestamp(100),
            Err(GameRuntimeError::InvalidTimer3Sample(
                Timer3ClockError::NotStarted
            ))
        );

        runtime.start_timer3(100);
        assert_eq!(runtime.timer3_timestamp(), Some(0));
        let timestamp = runtime.sample_timer3_timestamp(125_200_100).unwrap();
        assert!(timestamp >= 65_536);
        assert_eq!(runtime.timer3_timestamp(), Some(timestamp));

        runtime.start_timer3(900_000_000);
        assert_eq!(runtime.timer3_timestamp(), Some(0));
    }

    #[test]
    fn runtime_timer3_rejects_regressing_samples_without_losing_timestamp() {
        let mut runtime = GameRuntime::new();
        runtime.start_timer3(100);
        let accepted = runtime.sample_timer3_timestamp(1_000_000).unwrap();

        assert_eq!(
            runtime.sample_timer3_timestamp(999_999),
            Err(GameRuntimeError::InvalidTimer3Sample(
                Timer3ClockError::MonotonicTimeWentBackwards {
                    previous_nanos: 1_000_000,
                    current_nanos: 999_999,
                }
            ))
        );
        assert_eq!(runtime.timer3_timestamp(), Some(accepted));
    }

    #[test]
    fn runtime_uses_the_native_monotonic_source_for_os_ticks() {
        let source = HostMonotonicClock::new();
        let mut runtime = GameRuntime::new();

        runtime.initialize_os_tick_clock(&source);
        assert_eq!(runtime.os_tick(), Some(0));

        let sampled = runtime.sample_host_os_tick(&source).unwrap();
        assert_eq!(runtime.os_tick(), Some(sampled));
    }

    #[test]
    fn runtime_can_poll_alarms_directly_from_the_host_clock() {
        let source = HostMonotonicClock::new();
        let mut runtime = GameRuntime::new();
        runtime.initialize_os_tick_clock(&source);
        let id = runtime.schedule_alarm_after(0).unwrap();

        let events = runtime.poll_due_alarms_from_host(&source).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].id(), id);
    }

    #[test]
    fn runtime_vblank_advances_frame_before_waking_waiters() {
        let runtime = GameRuntime::new();
        let vblank = IrqMask::new(0b0001);

        assert_eq!(runtime.completed_frame_count(), 0);
        let signalled_frame = runtime.signal_vblank(vblank).unwrap();
        assert_eq!(signalled_frame, 1);
        assert_eq!(runtime.completed_frame_count(), 1);

        assert_eq!(runtime.wait_for_vblank(vblank, true), Ok(1));
        assert_eq!(runtime.pending_irq_check_flags(), IrqMask::new(0));
        runtime.clear_irq_check_flags(vblank).unwrap();
    }

    #[test]
    fn native_halt_frame_commits_raises_if_then_renders_before_dispatch() {
        use std::cell::RefCell;

        let runtime = GameRuntime::new();
        let vblank = IrqMask::new(os_irq_ffi::OS_IE_V_BLANK);
        let events = RefCell::new(Vec::new());
        let frame = runtime
            .prepare_vblank_after_render(
                vblank,
                |number| {
                    assert_eq!(number, 1);
                    assert_eq!(runtime.completed_frame_count(), 0);
                    events.borrow_mut().push("commit");
                },
                |number| {
                    assert_eq!(number, 1);
                    assert_eq!(runtime.completed_frame_count(), 1);
                    events.borrow_mut().push("render");
                },
            )
            .unwrap();

        assert_eq!(frame, 1);
        assert_eq!(events.into_inner(), vec!["commit", "render"]);
        assert!(os_irq_ffi::pending_host_irq_requests().intersects(vblank));
        os_irq_ffi::clear_host_irq_requests(vblank);
    }

    #[test]
    fn display_timed_frame_does_not_synthesize_a_vblank_irq() {
        use std::cell::RefCell;

        let runtime = GameRuntime::new();
        let vblank = IrqMask::new(os_irq_ffi::OS_IE_V_BLANK);
        os_irq_ffi::clear_host_irq_requests(vblank);
        let events = RefCell::new(Vec::new());

        let frame = runtime.complete_display_frame_after_render(
            |number| {
                assert_eq!(number, 1);
                assert_eq!(runtime.completed_frame_count(), 0);
                events.borrow_mut().push("commit");
            },
            |number| {
                assert_eq!(number, 1);
                assert_eq!(runtime.completed_frame_count(), 1);
                events.borrow_mut().push("render");
            },
        );

        assert_eq!(frame, 1);
        assert_eq!(events.into_inner(), vec!["commit", "render"]);
        assert_eq!(runtime.completed_frame_count(), 1);
        assert!(
            !os_irq_ffi::pending_host_irq_requests().intersects(vblank),
            "o provider de display, não o publicador do frame, controla o pedido IF"
        );
        os_irq_ffi::clear_host_irq_requests(vblank);
    }

    #[test]
    fn runtime_halt_frame_commits_and_renders_before_delivering_vblank() {
        let runtime = GameRuntime::new();
        use std::cell::RefCell;

        let vblank = IrqMask::new(0b0001);
        let events = RefCell::new(Vec::new());

        let frame = runtime
            .signal_vblank_after_render(
                vblank,
                |number| {
                    assert_eq!(number, 1);
                    events.borrow_mut().push("commit");
                },
                |number| {
                    assert_eq!(number, 1);
                    events.borrow_mut().push("render");
                },
            )
            .unwrap();

        assert_eq!(frame, 1);
        assert_eq!(events.into_inner(), vec!["commit", "render"]);
        assert_eq!(runtime.wait_for_vblank(vblank, true), Ok(1));
    }

    #[test]
    fn runtime_rejects_empty_vblank_mask_without_advancing_frame() {
        let runtime = GameRuntime::new();
        assert_eq!(
            runtime.signal_vblank(IrqMask::new(0)),
            Err(GameRuntimeError::IrqWait(IrqWaitError::EmptyMask))
        );
        assert_eq!(runtime.completed_frame_count(), 0);
    }

    #[test]
    fn runtime_frame_tick_is_independent_from_subframe_os_tick() {
        let mut runtime = GameRuntime::new();
        runtime.signal_vblank(IrqMask::new(1)).unwrap();
        let frame_tick = runtime.frame_tick();

        // Amostrar o relógio sub-frame não avança o FrameClock.
        runtime.sample_os_tick(1_000_000).unwrap();
        runtime.sample_os_tick(2_000_000).unwrap();

        assert_eq!(runtime.completed_frame_count(), 1);
        assert_eq!(runtime.frame_tick(), frame_tick);
        runtime.clear_irq_check_flags(IrqMask::new(1)).unwrap();
    }

    #[test]
    fn runtime_wait_irq_observes_latched_flag_and_consumes_it() {
        let runtime = GameRuntime::new();
        let vblank = IrqMask::new(0b0001);

        runtime.signal_irq_check_flag(vblank).unwrap();
        assert_eq!(runtime.pending_irq_check_flags(), vblank);
        assert_eq!(runtime.wait_irq(vblank, true), Ok(vblank));
        assert_eq!(runtime.pending_irq_check_flags(), IrqMask::new(0));
        runtime.clear_irq_check_flags(vblank).unwrap();
    }

    #[test]
    fn runtime_wait_irq_can_preserve_and_then_clear_flag() {
        let runtime = GameRuntime::new();
        let vblank = IrqMask::new(0b0001);

        runtime.signal_irq_check_flag(vblank).unwrap();
        assert_eq!(runtime.wait_irq(vblank, false), Ok(vblank));
        assert_eq!(runtime.try_wait_irq(vblank, false), Ok(Some(vblank)));
        assert_eq!(runtime.clear_irq_check_flags(vblank), Ok(vblank));
        assert_eq!(runtime.try_wait_irq(vblank, true), Ok(None));
    }

    #[test]
    fn runtime_wait_irq_rejects_empty_masks() {
        let runtime = GameRuntime::new();
        assert_eq!(
            runtime.signal_irq_check_flag(IrqMask::new(0)),
            Err(GameRuntimeError::IrqWait(IrqWaitError::EmptyMask))
        );
    }

    #[test]
    fn runtime_requires_clock_initialization_before_scheduling_alarms() {
        let mut runtime = GameRuntime::new();
        assert_eq!(
            runtime.schedule_alarm_after(10),
            Err(GameRuntimeError::OsTickNotInitialized)
        );
        assert_eq!(runtime.pending_alarm_count(), 0);
    }

    #[test]
    fn runtime_dispatches_one_shot_alarm_from_monotonic_ds_ticks() {
        let mut runtime = GameRuntime::new();
        runtime.sample_os_tick(1_000_000).unwrap();
        let id = runtime.schedule_alarm_after(31).unwrap();

        assert!(runtime.poll_due_alarms(1_059_000).unwrap().is_empty());
        assert_eq!(runtime.pending_alarm_count(), 1);

        let events = runtime.poll_due_alarms(1_060_000).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].id(), id);
        assert_eq!(events[0].scheduled_tick(), 31);
        assert_eq!(events[0].fired_at_tick(), 31);
        assert_eq!(runtime.pending_alarm_count(), 0);
    }

    #[test]
    fn runtime_coalesces_late_periodic_alarms_without_callback_bursts() {
        let mut runtime = GameRuntime::new();
        runtime.sample_os_tick(0).unwrap();
        let id = runtime
            .schedule_repeating_alarm_after(10, NonZeroU64::new(10).unwrap())
            .unwrap();

        // Um pouco além do instante correspondente ao tick 35.
        let at_tick_35 = u64::try_from(crate::os_tick::ds_ticks_to_elapsed_nanos(35) + 1).unwrap();
        let events = runtime.poll_due_alarms(at_tick_35).unwrap();

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].id(), id);
        assert_eq!(events[0].scheduled_tick(), 10);
        assert_eq!(events[0].missed_periods(), 2);
        assert_eq!(events[0].next_deadline(), Some(40));
        assert_eq!(runtime.pending_alarm_count(), 1);
    }

    #[test]
    fn runtime_cancels_alarm_before_it_is_due() {
        let mut runtime = GameRuntime::new();
        runtime.sample_os_tick(500).unwrap();
        let id = runtime.schedule_alarm_after(100).unwrap();

        assert!(runtime.cancel_alarm(id));
        assert!(!runtime.cancel_alarm(id));
        assert_eq!(runtime.pending_alarm_count(), 0);
        assert!(runtime.poll_due_alarms(1_000_000).unwrap().is_empty());
    }

    #[test]
    fn platinum_audio_control_state_is_owned_by_each_game_session() {
        let mut first = GameRuntime::new();
        let mut second = GameRuntime::new();

        first.platinum_audio_service_mut().initialize();
        assert_eq!(first.platinum_audio_service_mut().tick(), Ok(1));
        assert_eq!(
            second.platinum_audio_service_mut().tick(),
            Err(PlatinumAudioError::NotInitialized)
        );
    }

    #[test]
    fn runtime_requires_player_economy_before_ready() {
        let mut runtime = runtime_in_loading_phase();

        assert_eq!(
            runtime.transition_to(EnginePhase::Ready),
            Err(GameRuntimeError::PlayerEconomyMissing)
        );
        assert_eq!(runtime.phase(), EnginePhase::LoadingGameData);
    }

    #[test]
    fn runtime_restores_coins_and_enters_running_phase() {
        let mut runtime = runtime_in_loading_phase();
        runtime
            .load_player_economy(1_250)
            .expect("campo de moedas válido");
        runtime
            .transition_to(EnginePhase::Ready)
            .expect("estado mínimo carregado");
        runtime
            .transition_to(EnginePhase::Running)
            .expect("sessão iniciada");

        assert_eq!(runtime.phase(), EnginePhase::Running);
        assert_eq!(
            runtime
                .player_economy()
                .map(|economy| economy.coin_balance()),
            Some(1_250)
        );
    }

    #[test]
    fn runtime_loads_and_writes_coins_through_reconstructed_platinum_save() {
        let mut runtime = runtime_in_loading_phase();
        let mut save_data = synthetic_reconstructed_player_save(1_250);

        runtime
            .load_player_economy_from_save_data(&mut save_data)
            .expect("restaurar página Player do SaveData");
        assert_eq!(
            runtime.player_economy().map(|state| state.coin_balance()),
            Some(1_250)
        );

        assert!(
            runtime
                .player_economy_mut()
                .expect("estado econômico")
                .add_coins(250)
        );
        runtime
            .write_player_economy_to_save_data(&mut save_data)
            .expect("gravar página Player no corpo reconstruído");

        let body = save_data.body.as_ref().expect("corpo reconstruído");
        let mut player_page = body.clone();
        let view = PlayerSaveView::new(&mut player_page).expect("página Player");
        assert_eq!(view.coin_balance(), 1_500);
        assert_eq!(
            save_data.page_checksums.as_ref().expect("CRC da página")[0],
            crc16_ccitt(&body[..player_page.len()])
        );
    }

    #[test]
    fn runtime_reports_missing_player_page_in_reconstructed_save() {
        let mut runtime = runtime_in_loading_phase();
        let mut save_data = synthetic_reconstructed_player_save(400);
        save_data.pages[0].page_id = 0;

        assert_eq!(
            runtime.load_player_economy_from_save_data(&mut save_data),
            Err(GameRuntimeError::SaveDataPageUnavailable {
                page_id: SAVE_TABLE_ENTRY_PLAYER,
            })
        );
        assert!(runtime.player_economy().is_none());
    }

    #[test]
    fn runtime_rejects_out_of_range_save_coin_field() {
        let mut runtime = runtime_in_loading_phase();

        assert_eq!(
            runtime.load_player_economy(50_001),
            Err(GameRuntimeError::InvalidSavedCoinBalance(
                CoinSetError::AboveMaximum {
                    requested: 50_001,
                    maximum: 50_000,
                }
            ))
        );
        assert!(runtime.player_economy().is_none());
        assert_eq!(runtime.phase(), EnginePhase::LoadingGameData);
    }

    #[test]
    fn runtime_rejects_player_economy_outside_loading_phase() {
        let mut runtime = GameRuntime::new();

        assert_eq!(
            runtime.load_player_economy(100),
            Err(GameRuntimeError::PlayerEconomyLoadOutsideLoadingPhase {
                actual: EnginePhase::AwaitingCartridge,
            })
        );
    }

    #[test]
    fn runtime_rejects_duplicate_player_economy_restore() {
        let mut runtime = runtime_in_loading_phase();
        runtime
            .load_player_economy(500)
            .expect("primeira restauração");

        assert_eq!(
            runtime.load_player_economy(900),
            Err(GameRuntimeError::PlayerEconomyAlreadyLoaded)
        );
        assert_eq!(
            runtime
                .player_economy()
                .map(|economy| economy.coin_balance()),
            Some(500)
        );
    }

    #[test]
    fn runtime_economy_delegates_mutations_to_upstream_coins() {
        let mut runtime = runtime_in_loading_phase();
        runtime
            .load_player_economy(40_000)
            .expect("campo de moedas válido");

        let economy = runtime
            .player_economy_mut()
            .expect("estado econômico presente");
        assert!(!economy.can_add_coins(30_000));
        assert!(economy.add_coins(30_000));
        assert_eq!(economy.coin_balance(), 4_464);
        assert!(economy.subtract_coins(464));
        assert_eq!(economy.coin_balance(), 4_000);
    }

    #[test]
    fn runtime_loads_and_writes_coins_through_player_save_layout() {
        let layout = player_save_layout();
        let mut page = vec![0_u8; layout.size];
        {
            let mut view = PlayerSaveView::new(&mut page).expect("página PlayerSave completa");
            view.set_coin_balance(1_250).expect("saldo inicial válido");
        }

        let mut runtime = runtime_in_loading_phase();
        runtime
            .load_player_economy_from_player_page(&mut page)
            .expect("campo PlayerSave válido");
        runtime
            .player_economy_mut()
            .expect("estado econômico presente")
            .add_coins(300);

        runtime
            .write_player_economy_to_player_page(&mut page)
            .expect("grava somente o campo coins na página");

        let view = PlayerSaveView::new(&mut page).expect("página PlayerSave completa");
        assert_eq!(view.coin_balance(), 1_550);
    }

    #[test]
    fn runtime_rejects_truncated_player_save_page_without_loading_state() {
        let mut runtime = runtime_in_loading_phase();
        let mut page = [0_u8; 43];

        assert_eq!(
            runtime.load_player_economy_from_player_page(&mut page),
            Err(GameRuntimeError::InvalidPlayerSavePage(
                PlayerSaveViewError::PageTooShort {
                    actual: 43,
                    required: 44,
                }
            ))
        );
        assert!(runtime.player_economy().is_none());
    }

    #[test]
    fn supports_pause_resume_and_stop() {
        let mut engine = EngineLifecycle::new();
        for phase in [
            EnginePhase::CartridgeValidated,
            EnginePhase::LoadingGameData,
            EnginePhase::Ready,
            EnginePhase::Running,
            EnginePhase::Paused,
            EnginePhase::Running,
            EnginePhase::Stopped,
        ] {
            engine.transition_to(phase).expect("transição válida");
        }
        assert_eq!(engine.phase(), EnginePhase::Stopped);
    }
}

#[cfg(test)]
mod host_rtc_runtime_tests {
    use crate::os_irq_ffi;
    use arkeon_ds_services::{DS_KEY_B, DsInputState, IrqMask, RtcDateTime, RtcError};

    use super::{EnginePhase, GameRuntime, GameRuntimeError};

    #[test]
    fn platform_configures_and_updates_the_runtime_rtc() {
        let mut runtime = GameRuntime::new();
        assert!(runtime.host_rtc_clock().is_none());

        runtime.configure_host_rtc(-180).unwrap();
        let expected = RtcDateTime::new(2026, 12, 4, 8, 30, 0).unwrap();
        runtime
            .host_rtc_clock_mut()
            .unwrap()
            .set_fixed_time(expected);

        assert_eq!(runtime.host_rtc_clock().unwrap().now(), Ok(expected));

        runtime.configure_host_rtc(-240).unwrap();
        assert_eq!(
            runtime.host_rtc_clock().unwrap().local_utc_offset_minutes(),
            -240
        );
        assert_eq!(runtime.host_rtc_clock().unwrap().now(), Ok(expected));
    }

    #[test]
    fn invalid_platform_offset_does_not_create_an_rtc() {
        let mut runtime = GameRuntime::new();

        assert_eq!(
            runtime.configure_host_rtc(841),
            Err(RtcError::InvalidUtcOffset(841))
        );
        assert!(runtime.host_rtc_clock().is_none());
    }

    #[test]
    fn original_rtc_init_requires_a_completed_persistent_system_boot() {
        let mut runtime = GameRuntime::new();
        runtime
            .transition_to(EnginePhase::CartridgeValidated)
            .expect("cartucho validado");
        runtime
            .transition_to(EnginePhase::LoadingGameData)
            .expect("dados em preparação");

        assert_eq!(
            runtime.initialize_platinum_rtc(),
            Err(GameRuntimeError::PlatinumSystemNotBooted)
        );
    }

    #[test]
    fn original_scene_initializer_requires_loading_phase() {
        let mut runtime = GameRuntime::new();
        assert_eq!(
            runtime.initialize_platinum_scene_state(),
            Err(GameRuntimeError::PlatinumSceneInitOutsideLoadingPhase {
                actual: EnginePhase::AwaitingCartridge,
            })
        );
        assert!(!runtime.is_platinum_scene_initialized());
    }

    #[test]
    fn original_scene_initializer_requires_completed_system_boot() {
        let mut runtime = GameRuntime::new();
        runtime
            .transition_to(EnginePhase::CartridgeValidated)
            .expect("cartucho validado");
        runtime
            .transition_to(EnginePhase::LoadingGameData)
            .expect("dados em preparação");

        assert_eq!(
            runtime.initialize_platinum_scene_state(),
            Err(GameRuntimeError::PlatinumSceneInitBeforeSystemBoot)
        );
        assert!(!runtime.is_platinum_scene_initialized());
    }

    #[test]
    fn prepared_vblank_publishes_session_input_before_commit_and_irq() {
        use crate::guest_memory::GuestMemorySession;

        os_irq_ffi::OS_ResetRequestIrqMask(1);
        let runtime = GameRuntime::new();
        let session = GuestMemorySession::new(16 * 1024, 16 * 1024);
        session
            .set_input_state(DsInputState {
                buttons: DS_KEY_B,
                ..DsInputState::released()
            })
            .expect("configurar entrada host");
        assert!(
            runtime
                .install_ds_input_service(session.ds_input_service())
                .is_none()
        );

        let frame = runtime
            .prepare_vblank_after_render(
                IrqMask::new(1),
                |number| {
                    assert_eq!(number, 1);
                    assert_eq!(session.input_snapshot().frame_number, number);
                    assert_eq!(session.input_snapshot().keyinput, 0x03FD);
                },
                |_| {},
            )
            .expect("preparar VBlank");
        assert_eq!(frame, 1);
        assert_eq!(session.input_snapshot().frame_number, 1);
        os_irq_ffi::OS_ResetRequestIrqMask(1);
    }
}
