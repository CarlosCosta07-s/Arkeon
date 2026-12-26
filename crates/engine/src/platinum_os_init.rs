//! Serviços de inicialização Nitro host usados por Pokémon Platinum.
//!
//! Este módulo implementa as etapas da fundação de OS_Init e os serviços
//! posteriores à instalação de exceções. O orquestrador C ABI OS_Init em
//! platinum_boot_ffi chama essas etapas na ordem Nitro. O loop persistente e
//! NitroMain continuam fora deste módulo.

use std::error::Error;
use std::ffi::c_void;
use std::fmt::{self, Display, Formatter};

use arkeon_ds_services::os_arena_ffi::{
    Arkeon_HostArenaIsConfigured, Arkeon_HostArenaIsInitialized, OS_InitArena, OS_InitArenaEx,
};
use arkeon_ds_services::sys_task_ffi::PlatinumSystemTaskManagerPrefixWire;
use arkeon_ds_services::{OsInitLockPairError, OsInitLockPairReport};
use arkeon_ds_services::{OsThreadKind, OsThreadPriority, OsThreadState};

use crate::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemoryError, GuestMemorySession};
use crate::os_exception_ffi::OsExceptionInitReport;
use crate::os_irq_ffi::{OS_GetIrqFunction, OS_IE_FIFO_RECV, OS_InitIrqTable};
use crate::platinum_irq_stack::{PlatinumIrqStackError, PlatinumIrqStackStatus};

/// Falhas ao compor a arena Main e o handshake de locks da sessão Platinum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatinumOsInitFoundationError {
    /// OS_InitException não conseguiu configurar os vetores guest.
    Exception(PlatinumOsExceptionInitError),
    /// O loader ainda não configurou o backing DTCM ARM9 de Platinum.
    DtcMemoryNotMapped(GuestMemoryError),
    /// O loader ainda não configurou o backing da Main Arena de Platinum.
    MainArenaNotConfigured,
    /// OS_InitArena não confirmou sua inicialização no backing configurado.
    ArenaInitializationRejected,
    /// PXI_Init não inicializou os endpoints ARM9 e ARM7 desta sessão.
    PxiInitializationRejected,
    /// O handshake IPCSYNC de PXI não terminou no estado zero esperado.
    PxiHandshakeIncomplete,
    /// OS_InitIrqTable removeu ou não recebeu o handler de recepção PXI.
    PxiIrqHandlerNotInstalled,
    /// Os marcadores da pilha IRQ não puderam ser instalados ou consultados.
    IrqStackChecker(PlatinumIrqStackError),
    /// O getter C do NitroSDK retornou um código fora do contrato host/guest.
    IrqStackApiFailure(i32),
    /// Os marcadores acabaram de ser instalados, mas o estado inicial não está limpo.
    IrqStackStatusNotClear(PlatinumIrqStackStatus),
    /// O handshake compartilhado entre ARM9 e o peer host ARM7 falhou.
    LockPair(OsInitLockPairError),
}

impl Display for PlatinumOsInitFoundationError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exception(error) => Display::fmt(error, formatter),
            Self::DtcMemoryNotMapped(error) => {
                write!(
                    formatter,
                    "DTCM ARM9 precisa ser instalado antes de OS_Init: {error}"
                )
            }
            Self::MainArenaNotConfigured => {
                formatter.write_str("Main Arena Platinum ainda não foi configurada")
            }
            Self::ArenaInitializationRejected => {
                formatter.write_str("OS_InitArena não inicializou o backing Main")
            }
            Self::PxiInitializationRejected => {
                formatter.write_str("PXI_Init não inicializou os dois endpoints da sessão")
            }
            Self::PxiHandshakeIncomplete => {
                formatter.write_str("handshake IPCSYNC de PXI não terminou em zero")
            }
            Self::PxiIrqHandlerNotInstalled => {
                formatter.write_str("handler IRQ18 de PXI não permaneceu registrado")
            }
            Self::IrqStackChecker(error) => Display::fmt(error, formatter),
            Self::IrqStackApiFailure(status) => {
                write!(
                    formatter,
                    "serviço C do checker IRQ retornou status inválido: {status}"
                )
            }
            Self::IrqStackStatusNotClear(status) => {
                write!(
                    formatter,
                    "checker IRQ iniciou com estado inesperado: {status:?}"
                )
            }
            Self::LockPair(error) => Display::fmt(error, formatter),
        }
    }
}

impl Error for PlatinumOsInitFoundationError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Exception(error) => Some(error),
            Self::DtcMemoryNotMapped(error) => Some(error),
            Self::IrqStackChecker(error) => Some(error),
            Self::LockPair(error) => Some(error),
            Self::MainArenaNotConfigured
            | Self::ArenaInitializationRejected
            | Self::PxiInitializationRejected
            | Self::PxiHandshakeIncomplete
            | Self::PxiIrqHandlerNotInstalled
            | Self::IrqStackApiFailure(_)
            | Self::IrqStackStatusNotClear(_) => None,
        }
    }
}

/// Falhas ao instalar o vetor host de exceção na memória guest Platinum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatinumOsExceptionInitError {
    /// A API C não encontrou uma sessão guest válida ou a escrita falhou.
    ApiFailure,
    /// OS_InitException não publicou estado observável na sessão.
    StateUnavailable,
}

impl Display for PlatinumOsExceptionInitError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::ApiFailure => formatter.write_str("OS_InitException falhou na sessão guest"),
            Self::StateUnavailable => formatter.write_str("OS_InitException não publicou estado"),
        }
    }
}

impl Error for PlatinumOsExceptionInitError {}

/// Executa OS_InitException pela ABI C host e valida os vetores escritos na sessão.
///
/// Requer Main RAM e DTCM já mapeadas. O endereço de OSi_ExceptionHandler é
/// apenas um token host gravado para compatibilidade de dados; não há CPU ARM.
#[allow(clippy::redundant_closure)] // Adapta extern "C" a FnOnce sem mudar a ABI.
pub fn initialize_platinum_os_exception(
    session: &mut GuestMemorySession,
) -> Result<OsExceptionInitReport, PlatinumOsExceptionInitError> {
    let failures_before = crate::os_exception_ffi::os_exception_api_failure_count();
    session.with_os_exception_c_api(|| crate::os_exception_ffi::os_init_exception());
    if crate::os_exception_ffi::os_exception_api_failure_count() != failures_before {
        return Err(PlatinumOsExceptionInitError::ApiFailure);
    }

    if !session.os_exception_is_initialized() {
        return Err(PlatinumOsExceptionInitError::StateUnavailable);
    }
    session
        .os_exception_report()
        .ok_or(PlatinumOsExceptionInitError::StateUnavailable)
}

/// Falhas ao executar MI_Init no estado MMIO da sessão Platinum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatinumMiInitError {
    /// OS_InitException ainda não concluiu para esta sessão.
    ExceptionNotInitialized,
    /// O serviço C MI_Init não conseguiu acessar a sessão guest.
    ApiFailure,
    /// Não foi possível ler um registrador antes/depois da chamada.
    GuestMemory(GuestMemoryError),
    /// MI_Init não deixou WRAMCNT configurado para ARM7.
    WramBankNotAssigned(u8),
    /// MI_Init não limpou exatamente os bits de stop de DMA0.
    Dma0ControlMismatch {
        /// Valor de DMA0CNT high que deveria resultar da operação MI_StopDma.
        expected: u16,
        /// Valor de DMA0CNT high observado no readback guest.
        actual: u16,
    },
}

impl Display for PlatinumMiInitError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::ExceptionNotInitialized => {
                formatter.write_str("MI_Init exige OS_InitException concluído na mesma sessão")
            }
            Self::ApiFailure => {
                formatter.write_str("MI_Init falhou sem uma sessão guest ARM9 vinculada")
            }
            Self::GuestMemory(error) => write!(formatter, "MMIO guest durante MI_Init: {error}"),
            Self::WramBankNotAssigned(value) => {
                write!(
                    formatter,
                    "MI_Init deixou WRAMCNT={value:#04x}; esperado 0x03"
                )
            }
            Self::Dma0ControlMismatch { expected, actual } => write!(
                formatter,
                "MI_Init deixou DMA0CNT high={actual:#06x}; esperado {expected:#06x}"
            ),
        }
    }
}

impl Error for PlatinumMiInitError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::GuestMemory(error) => Some(error),
            Self::ExceptionNotInitialized
            | Self::ApiFailure
            | Self::WramBankNotAssigned(_)
            | Self::Dma0ControlMismatch { .. } => None,
        }
    }
}

/// Readback reproduzível do MI_Init host após a etapa OS_InitException.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumMiInitReport {
    /// WRAMCNT antes da etapa MI_Init.
    pub wram_control_before: u8,
    /// WRAMCNT final; 0x03 atribui os 32 KiB de WRAM ao ARM7.
    pub wram_control: u8,
    /// Controle DMA0 antes da chamada.
    pub dma0_control_before: u16,
    /// Controle DMA0 depois de limpar timing, repeat e enable.
    pub dma0_control_after: u16,
}

/// Executa o símbolo C MI_Init na posição correta da sequência ARM9 NitroSDK.
///
/// Esta etapa deve ser chamada depois de OS_InitException e antes de
/// OS_InitVAlarm. Ela não é inserida no prefixo de diagnóstico atual porque
/// OS_InitException ainda precisa de uma implementação host completa.
#[allow(clippy::redundant_closure)] // Adapta extern "C" a FnOnce sem mudar a ABI.
pub fn initialize_platinum_mi_after_exception(
    session: &mut GuestMemorySession,
) -> Result<PlatinumMiInitReport, PlatinumMiInitError> {
    if !session.os_exception_is_initialized() {
        return Err(PlatinumMiInitError::ExceptionNotInitialized);
    }

    let wram_address = GuestAddress::new(arkeon_ds_services::VRAMCNT_REGISTER_BASE + 7);
    let dma_address = GuestAddress::new(arkeon_ds_services::DMA0_CONTROL_HIGH_ADDRESS);
    let mut wram_before = [0_u8; 1];
    session
        .read(GuestMemoryDomain::Arm9, wram_address, &mut wram_before)
        .map_err(PlatinumMiInitError::GuestMemory)?;
    let dma0_control_before = session
        .read_u16_le(GuestMemoryDomain::Arm9, dma_address)
        .map_err(PlatinumMiInitError::GuestMemory)?;

    let failure_count = crate::mi_ffi::mi_api_failure_count();
    session.with_mi_c_api(|| crate::mi_ffi::mi_init());
    if crate::mi_ffi::mi_api_failure_count() != failure_count {
        return Err(PlatinumMiInitError::ApiFailure);
    }

    let mut wram_after = [0_u8; 1];
    session
        .read(GuestMemoryDomain::Arm9, wram_address, &mut wram_after)
        .map_err(PlatinumMiInitError::GuestMemory)?;
    let dma0_control_after = session
        .read_u16_le(GuestMemoryDomain::Arm9, dma_address)
        .map_err(PlatinumMiInitError::GuestMemory)?;

    if wram_after[0] != 0x03 {
        return Err(PlatinumMiInitError::WramBankNotAssigned(wram_after[0]));
    }

    let expected_dma0_control = dma0_control_before & !arkeon_ds_services::DMA_STOP_CLEAR_MASK_HIGH;
    if dma0_control_after != expected_dma0_control {
        return Err(PlatinumMiInitError::Dma0ControlMismatch {
            expected: expected_dma0_control,
            actual: dma0_control_after,
        });
    }

    Ok(PlatinumMiInitReport {
        wram_control_before: wram_before[0],
        wram_control: wram_after[0],
        dma0_control_before,
        dma0_control_after,
    })
}

/// Falhas ao inicializar o prefixo do subsistema Nitro VAlarm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatinumVAlarmError {
    /// OS_InitVAlarm não conseguiu acessar a sessão guest.
    ApiFailure,
    /// O subsistema não ficou disponível depois da chamada C.
    NotAvailable,
    /// O bit IRQ V_COUNT permaneceu habilitado depois da primeira inicialização.
    VCountInterruptStillEnabled(u32),
}

impl Display for PlatinumVAlarmError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::ApiFailure => {
                formatter.write_str("OS_InitVAlarm falhou sem uma sessão guest vinculada")
            }
            Self::NotAvailable => {
                formatter.write_str("OS_IsVAlarmAvailable continuou retornando FALSE")
            }
            Self::VCountInterruptStillEnabled(mask) => write!(
                formatter,
                "OS_InitVAlarm deixou IRQ V_COUNT habilitada na máscara {mask:#010x}"
            ),
        }
    }
}

impl Error for PlatinumVAlarmError {}

/// Readback do prefixo de OS_InitVAlarm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumVAlarmReport {
    /// Indica se VAlarm já estava disponível antes desta chamada.
    pub was_available: bool,
    /// Máscara IE depois da inicialização; o bit V_COUNT deve estar limpo.
    pub irq_mask_after: u32,
    /// Contador VFrame inicializado pelo NitroSDK.
    pub frame_count: i32,
    /// Último VCount inicializado pelo NitroSDK.
    pub previous_v_count: i32,
}

/// Executa OS_InitVAlarm pela ABI C, antes de OSi_InitVramExclusive.
///
/// Esta etapa inicializa a disponibilidade, o contador de frames e o último
/// VCount, além de desabilitar IRQ V_COUNT na primeira chamada. Ela não agenda
/// callbacks por scanline; isso exige a futura integração de VCount real.
#[allow(clippy::redundant_closure)] // Adapta extern "C" a FnOnce sem mudar a ABI.
pub fn initialize_platinum_v_alarm(
    session: &mut GuestMemorySession,
) -> Result<PlatinumVAlarmReport, PlatinumVAlarmError> {
    let was_available = session.v_alarm_is_available();
    let failures_before = crate::v_alarm_ffi::v_alarm_api_failure_count();
    session.with_v_alarm_c_api(|| {
        crate::v_alarm_ffi::os_init_v_alarm();
    });
    if crate::v_alarm_ffi::v_alarm_api_failure_count() != failures_before {
        return Err(PlatinumVAlarmError::ApiFailure);
    }

    let is_available = session.with_v_alarm_c_api(|| crate::v_alarm_ffi::os_is_v_alarm_available());
    if is_available != 1 {
        return Err(PlatinumVAlarmError::NotAvailable);
    }

    let irq_mask_after = crate::os_irq_ffi::OS_GetIrqMask();
    if irq_mask_after & crate::os_irq_ffi::OS_IE_V_COUNT != 0 {
        return Err(PlatinumVAlarmError::VCountInterruptStillEnabled(
            irq_mask_after,
        ));
    }

    let state = session.v_alarm_state();
    Ok(PlatinumVAlarmReport {
        was_available,
        irq_mask_after,
        frame_count: state.frame_count(),
        previous_v_count: state.previous_v_count(),
    })
}

/// Falhas ao preparar o controle de exclusividade dos bancos VRAM.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatinumVramExclusiveError {
    /// O OS_InitVAlarm ainda não foi executado para esta sessão.
    VAlarmNotInitialized,
    /// A ABI C OSi_InitVramExclusive não conseguiu acessar a sessão.
    ApiFailure,
    /// A rotina de inicialização não liberou todos os nove bancos.
    BanksStillLocked(u16),
}

impl Display for PlatinumVramExclusiveError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::VAlarmNotInitialized => {
                formatter.write_str("OSi_InitVramExclusive foi chamado antes de OS_InitVAlarm")
            }
            Self::ApiFailure => {
                formatter.write_str("OSi_InitVramExclusive falhou sem uma sessão guest vinculada")
            }
            Self::BanksStillLocked(mask) => write!(
                formatter,
                "OSi_InitVramExclusive deixou banks VRAM ocupadas: {mask:#06x}"
            ),
        }
    }
}

impl Error for PlatinumVramExclusiveError {}

/// Readback da inicialização dos locks exclusivos VRAM.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumVramExclusiveReport {
    /// Máscara das nove banks depois da inicialização; deve ser zero.
    pub occupied_mask: u16,
    /// Quantidade de banks gerenciadas pelo NitroSDK (A–I).
    pub bank_count: usize,
}

/// Executa OSi_InitVramExclusive pelo símbolo C NitroSDK ARM9.
///
/// No OS_Init original esta etapa vem imediatamente depois de OS_InitVAlarm.
/// A função é exposta separadamente até o host concluir a integração do
/// contador VCount e do scheduler VAlarm; não deve ser chamada fora dessa ordem.
#[allow(clippy::redundant_closure)] // Adapta extern "C" a FnOnce sem mudar a ABI.
pub fn initialize_platinum_vram_exclusive(
    session: &mut GuestMemorySession,
) -> Result<PlatinumVramExclusiveReport, PlatinumVramExclusiveError> {
    if !session.v_alarm_is_available() {
        return Err(PlatinumVramExclusiveError::VAlarmNotInitialized);
    }

    let failures_before = crate::vram_exclusive_ffi::vram_exclusive_api_failure_count();
    session.with_vram_exclusive_c_api(|| crate::vram_exclusive_ffi::osi_init_vram_exclusive());

    if crate::vram_exclusive_ffi::vram_exclusive_api_failure_count() != failures_before {
        return Err(PlatinumVramExclusiveError::ApiFailure);
    }

    let occupied_mask = session.vram_exclusive_locks().occupied_mask();
    if occupied_mask != 0 {
        return Err(PlatinumVramExclusiveError::BanksStillLocked(occupied_mask));
    }

    Ok(PlatinumVramExclusiveReport {
        occupied_mask,
        bank_count: arkeon_ds_services::OS_VRAM_BANK_KINDS,
    })
}

/// Falhas do prefixo host OS_InitThread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatinumOsThreadInitError {
    /// A ABI OS_InitThread falhou sem sessão válida ou ao criar o runtime.
    ApiFailure,
    /// OS_IsThreadAvailable permaneceu falso após a inicialização.
    NotAvailable,
    /// O scheduler não publicou as identidades launcher e idle.
    MissingSystemThreads,
    /// Launcher/idle não respeitaram estados ou prioridades do Nitro.
    InvalidSystemThreadState,
}

impl Display for PlatinumOsThreadInitError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::ApiFailure => formatter.write_str("OS_InitThread falhou na sessão host"),
            Self::NotAvailable => {
                formatter.write_str("OS_IsThreadAvailable retornou FALSE após OS_InitThread")
            }
            Self::MissingSystemThreads => {
                formatter.write_str("scheduler host não publicou launcher e idle")
            }
            Self::InvalidSystemThreadState => {
                formatter.write_str("launcher/idle não respeitam prioridade ou estado Nitro")
            }
        }
    }
}

impl Error for PlatinumOsThreadInitError {}

/// Readback das identidades de sistema criadas pelo prefixo OS_InitThread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumOsThreadInitReport {
    /// ID monotônico atribuído à thread launcher host.
    pub launcher_id: u64,
    /// ID monotônico atribuído à thread idle host.
    pub idle_id: u64,
    /// Prioridade Nitro da launcher (16).
    pub launcher_priority: u8,
    /// Prioridade Nitro da idle (32).
    pub idle_priority: u8,
    /// Confirma que a launcher começou como corrente.
    pub launcher_running: bool,
    /// Confirma que a idle começou pronta para receber o token.
    pub idle_ready: bool,
    /// Número de identidades criadas neste primeiro estágio.
    pub thread_count: usize,
}

/// Inicializa o modelo de threads host e valida launcher/idle pela ABI C Nitro.
///
/// O scheduler fica guardado na GuestMemorySession. A thread host idle não é
/// iniciada aqui: ela precisa ser conectada depois ao produtor real de frame,
/// VBlank e dispatch IRQ por meio do idle halt pump.
#[allow(clippy::redundant_closure)] // Adapta extern "C" a FnOnce sem mudar a ABI.
pub fn initialize_platinum_os_thread_host(
    session: &mut GuestMemorySession,
) -> Result<PlatinumOsThreadInitReport, PlatinumOsThreadInitError> {
    let failures_before = crate::os_thread_ffi::os_thread_api_failure_count();
    session.with_os_thread_c_api(|| crate::os_thread_ffi::os_init_thread());

    if crate::os_thread_ffi::os_thread_api_failure_count() != failures_before {
        return Err(PlatinumOsThreadInitError::ApiFailure);
    }

    let available = session.with_os_thread_c_api(|| crate::os_thread_ffi::os_is_thread_available());
    if available != 1 {
        return Err(PlatinumOsThreadInitError::NotAvailable);
    }

    let runtime = session
        .os_thread_host_runtime()
        .ok_or(PlatinumOsThreadInitError::NotAvailable)?;
    let (launcher, idle) = runtime
        .system_threads()
        .ok_or(PlatinumOsThreadInitError::MissingSystemThreads)?;
    let launcher_state = runtime
        .thread(launcher)
        .ok_or(PlatinumOsThreadInitError::MissingSystemThreads)?;
    let idle_state = runtime
        .thread(idle)
        .ok_or(PlatinumOsThreadInitError::MissingSystemThreads)?;

    let launcher_valid = launcher_state.kind == OsThreadKind::Launcher
        && launcher_state.priority == OsThreadPriority::LAUNCHER
        && launcher_state.state == OsThreadState::Running;
    let idle_valid = idle_state.kind == OsThreadKind::Idle
        && idle_state.priority == OsThreadPriority::IDLE
        && idle_state.state == OsThreadState::Ready;
    let thread_count = runtime.thread_count();

    if !launcher_valid || !idle_valid || thread_count != 2 {
        return Err(PlatinumOsThreadInitError::InvalidSystemThreadState);
    }

    Ok(PlatinumOsThreadInitReport {
        launcher_id: launcher.get(),
        idle_id: idle.get(),
        launcher_priority: launcher_state.priority.get(),
        idle_priority: idle_state.priority.get(),
        launcher_running: true,
        idle_ready: true,
        thread_count,
    })
}

/// Falhas ao executar as etapas Nitro posteriores a OS_InitException.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatinumPostExceptionInitError {
    /// Falha na inicialização MI.
    MiInit(PlatinumMiInitError),
    /// Falha no prefixo VAlarm.
    VAlarm(PlatinumVAlarmError),
    /// Falha na inicialização dos locks VRAM.
    VramExclusive(PlatinumVramExclusiveError),
    /// Falha ao inicializar launcher/idle do scheduler host.
    OsThread(PlatinumOsThreadInitError),
}

impl Display for PlatinumPostExceptionInitError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::MiInit(error) => Display::fmt(error, formatter),
            Self::VAlarm(error) => Display::fmt(error, formatter),
            Self::VramExclusive(error) => Display::fmt(error, formatter),
            Self::OsThread(error) => Display::fmt(error, formatter),
        }
    }
}

impl Error for PlatinumPostExceptionInitError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::MiInit(error) => Some(error),
            Self::VAlarm(error) => Some(error),
            Self::VramExclusive(error) => Some(error),
            Self::OsThread(error) => Some(error),
        }
    }
}

/// Relatório da sequência Nitro MI_Init → OS_InitVAlarm → OSi_InitVramExclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumPostExceptionInitReport {
    /// Readback de WRAMCNT e DMA0CNT após MI_Init.
    pub mi_init: PlatinumMiInitReport,
    /// Estado de VAlarm depois de OS_InitVAlarm.
    pub v_alarm: PlatinumVAlarmReport,
    /// Bitmap de ownership VRAM após OSi_InitVramExclusive.
    pub vram_exclusive: PlatinumVramExclusiveReport,
    /// Launcher/idle do scheduler host após OS_InitThread.
    pub os_thread: PlatinumOsThreadInitReport,
}

/// Executa a sequência de inicialização Nitro imediatamente posterior a OS_InitException.
///
/// O chamador deve ter concluído previamente as etapas OS_InitArena/PXI/locks,
/// IRQ table, checker IRQ e OS_InitException. A função mantém a ordem original
/// do SDK: MI_Init → OS_InitVAlarm → OSi_InitVramExclusive → OS_InitThread.
///
/// O prefixo de threads inicializa somente as identidades launcher/idle do
/// scheduler host. O handler de exceção ARM, VAlarm por scanline, ABI/layout
/// C de OSThread, criação de threads de usuário, idle pump real e cartão/PM
/// continuam dependências distintas.
pub fn initialize_platinum_post_exception_services(
    session: &mut GuestMemorySession,
) -> Result<PlatinumPostExceptionInitReport, PlatinumPostExceptionInitError> {
    let mi_init = initialize_platinum_mi_after_exception(session)
        .map_err(PlatinumPostExceptionInitError::MiInit)?;
    let v_alarm =
        initialize_platinum_v_alarm(session).map_err(PlatinumPostExceptionInitError::VAlarm)?;
    let vram_exclusive = initialize_platinum_vram_exclusive(session)
        .map_err(PlatinumPostExceptionInitError::VramExclusive)?;
    let os_thread = initialize_platinum_os_thread_host(session)
        .map_err(PlatinumPostExceptionInitError::OsThread)?;

    Ok(PlatinumPostExceptionInitReport {
        mi_init,
        v_alarm,
        vram_exclusive,
        os_thread,
    })
}

/// Resultado do prefixo OS_Init implementado para o boot host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumOsInitFoundationReport {
    /// Indica se esta chamada executou OS_InitArena ou o encontrou inicializado.
    pub arena_initialized_by_call: bool,
    /// Indica que PXI_Init habilitou ambos endpoints e encerrou o handshake IPCSYNC.
    pub pxi_initialized: bool,
    /// Indica que OS_InitArenaEx concluiu sua etapa de inicialização.
    pub arena_ex_initialized: bool,
    /// Indica que OS_InitIrqTable preparou a infraestrutura IRQ host.
    pub irq_table_initialized: bool,
    /// Confirma que o handler IRQ18 de PXI sobreviveu a OS_InitIrqTable.
    pub pxi_irq_handler_preserved: bool,
    /// Indica que os marcadores de stack IRQ foram instalados no DTCM guest.
    pub irq_stack_checker_initialized: bool,
    /// Status inicial retornado pelo checker IRQ após a instalação.
    pub irq_stack_status: PlatinumIrqStackStatus,
    /// Vetores de exceção configurados depois do checker IRQ, como no NitroSDK.
    pub exception: OsExceptionInitReport,
    /// Relatório do handshake OS_InitLock ligado à sessão guest.
    pub lock_pair: OsInitLockPairReport,
}

/// Executa o prefixo `OS_InitArena → PXI_Init → OS_InitLock → OS_InitArenaEx → OS_InitIrqTable → OS_SetIrqStackChecker → OS_InitException`.
///
/// O backing precisa ter sido configurado por
/// `prepare_platinum_main_arena`. OS_InitArena é one-shot; quando já foi
/// inicializado para esse backing, a chamada prossegue sem reinicializá-lo.
/// PXI_Init roda dentro de um binding C restrito à chamada e valida os dois
/// endpoints e o estado final IPCSYNC antes de iniciar o handshake de locks.
/// Após OS_InitLock, as etapas ArenaEx e IRQ table seguem a ordem do NitroSDK;
/// o handler IRQ18 instalado por PXI deve sobreviver à inicialização da tabela.
/// O checker é executado antes de OS_InitException, que prepara os vetores de
/// exceção guest e limpa o handler de usuário.
///
/// A composição ainda não é a função OS_Init completa e não inicia o jogo.
#[allow(clippy::redundant_closure)] // Adapta extern "C" a FnOnce sem mudar a ABI.
pub fn initialize_platinum_os_init_foundation(
    session: &mut GuestMemorySession,
    lock_step_limit: u32,
) -> Result<PlatinumOsInitFoundationReport, PlatinumOsInitFoundationError> {
    // O SDK acessa as stacks de sistema/IRQ dentro do DTCM. Rejeite a
    // inicialização antes de alterar qualquer estado host caso o loader
    // ainda não tenha instalado a janela ARM9 completa.
    let mut dtcm_probe = [0_u8; arkeon_cartridge::PLATINUM_SDK_TS_DTCM_SIZE as usize];
    session
        .read(
            GuestMemoryDomain::Arm9,
            GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_DTCM_BASE),
            &mut dtcm_probe,
        )
        .map_err(PlatinumOsInitFoundationError::DtcMemoryNotMapped)?;

    if Arkeon_HostArenaIsConfigured(0) != 1 {
        return Err(PlatinumOsInitFoundationError::MainArenaNotConfigured);
    }

    let arena_initialized_by_call = Arkeon_HostArenaIsInitialized() == 0;
    if arena_initialized_by_call {
        OS_InitArena();
    }
    if Arkeon_HostArenaIsInitialized() != 1 {
        return Err(PlatinumOsInitFoundationError::ArenaInitializationRejected);
    }

    let pxi_service = session.pxi_receive_service();
    session.with_pxi_c_api(GuestMemoryDomain::Arm9, || crate::pxi_ffi::pxi_init());

    if !pxi_service.is_endpoint_initialized(GuestMemoryDomain::Arm9)
        || !pxi_service.is_endpoint_initialized(GuestMemoryDomain::Arm7)
    {
        return Err(PlatinumOsInitFoundationError::PxiInitializationRejected);
    }
    let pxi_sync = pxi_service.ipc_sync_link();
    if pxi_sync.arm7_sync_nibble() != 0 || pxi_sync.arm9_echo_nibble() != 0 {
        return Err(PlatinumOsInitFoundationError::PxiHandshakeIncomplete);
    }

    let lock_pair = session
        .initialize_os_lock_pair_with_host_peer(lock_step_limit)
        .map_err(PlatinumOsInitFoundationError::LockPair)?;

    OS_InitArenaEx();
    OS_InitIrqTable();
    let pxi_irq_handler_preserved = OS_GetIrqFunction(OS_IE_FIFO_RECV).is_some();
    if !pxi_irq_handler_preserved {
        return Err(PlatinumOsInitFoundationError::PxiIrqHandlerNotInstalled);
    }

    // Chama os mesmos símbolos C que o código Platinum/NitroSDK conhece.
    // O binding limita o acesso à sessão DTCM durante esta chamada síncrona.
    let irq_stack_status_code = session.with_platinum_irq_stack_c_api(|| {
        crate::platinum_irq_stack_ffi::os_set_irq_stack_checker();
        crate::platinum_irq_stack_ffi::os_get_irq_stack_status()
    });
    let irq_stack_status = match irq_stack_status_code {
        0 => PlatinumIrqStackStatus::NoError,
        1 => PlatinumIrqStackStatus::Overflow,
        2 => PlatinumIrqStackStatus::AboutToOverflow,
        3 => PlatinumIrqStackStatus::Underflow,
        status => return Err(PlatinumOsInitFoundationError::IrqStackApiFailure(status)),
    };
    if irq_stack_status != PlatinumIrqStackStatus::NoError {
        return Err(PlatinumOsInitFoundationError::IrqStackStatusNotClear(
            irq_stack_status,
        ));
    }

    // NitroSDK chama OS_InitException logo depois do checker da pilha IRQ.
    let exception = initialize_platinum_os_exception(session)
        .map_err(PlatinumOsInitFoundationError::Exception)?;

    Ok(PlatinumOsInitFoundationReport {
        arena_initialized_by_call,
        pxi_initialized: true,
        arena_ex_initialized: true,
        irq_table_initialized: true,
        pxi_irq_handler_preserved,
        irq_stack_checker_initialized: true,
        irq_stack_status,
        exception,
        lock_pair,
    })
}

/// Failure while adding Platinum root heaps and System task managers after OS_Init's host foundation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatinumHeapAndTaskManagerInitError {
    /// The arena/PXI/lock/IRQ foundation failed before heap initialization.
    Foundation(PlatinumOsInitFoundationError),
    /// Platinum's four canonical root heaps could not be initialized.
    HeapInitializationRejected,
    /// One or more System task managers could not be allocated or bound.
    TaskManagerInitializationRejected,
}

impl Display for PlatinumHeapAndTaskManagerInitError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Foundation(error) => Display::fmt(error, formatter),
            Self::HeapInitializationRejected => {
                formatter.write_str("Heap_InitSystem rejeitou o perfil original de Platinum")
            }
            Self::TaskManagerInitializationRejected => formatter
                .write_str("falha ao alocar ou vincular os quatro SysTaskManagers de Platinum"),
        }
    }
}

impl Error for PlatinumHeapAndTaskManagerInitError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Foundation(error) => Some(error),
            Self::HeapInitializationRejected | Self::TaskManagerInitializationRejected => None,
        }
    }
}

/// Report for the host-composed heap and task-manager portion of InitSystem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumHeapAndTaskManagerInitReport {
    /// Completed arena/PXI/lock/IRQ foundation.
    pub foundation: PlatinumOsInitFoundationReport,
    /// Digest-derived aligned preSize supplied to Heap_InitSystem.
    pub pre_size: u32,
    /// Confirms the four canonical Platinum root heap tables are active.
    pub heap_tables_initialized: bool,
    /// Confirms Main/VBlank/PostVBlank/Print managers were bound to System.
    pub task_managers_initialized: bool,
}

/// Continues the host startup after the OS_Init foundation:
/// canonical Platinum heaps first, followed by the four System task managers.
///
/// This mirrors the heap/task-manager ordering in
/// `pret/pokeplatinum/src/system.c::InitSystem`. It is still a partial
/// composition: FX/GX initialization, OS tick setup, FS_Init/FS_LoadTable,
/// IRQ/VBlank execution, InitApplication and NitroMain are separate stages.
///
/// The owning `PlatinumArm9GuestSession` retains this boxed ABI prefix for
/// the entire binding lifetime; its layout is independently checked against a
/// C11 host-ABI probe. The caller must keep startup exclusive: no game worker,
/// task callback, IRQ handler or renderer may access the shared services until
/// the composition completes. `pre_size` must be the digest-derived value
/// (0..=256); the current diagnostic deliberately supplies zero while the
/// original entropy/MD5 input is not yet connected.
///
/// If this function returns an error after the foundation succeeds, the caller
/// must treat the session as failed and perform ordered host teardown after the
/// execution stream has stopped.
#[allow(unsafe_code)]
pub(crate) fn initialize_platinum_os_init_heap_and_task_managers(
    session: &mut GuestMemorySession,
    lock_step_limit: u32,
    pre_size: u32,
    system: &mut PlatinumSystemTaskManagerPrefixWire,
) -> Result<PlatinumHeapAndTaskManagerInitReport, PlatinumHeapAndTaskManagerInitError> {
    let foundation = initialize_platinum_os_init_foundation(session, lock_step_limit)
        .map_err(PlatinumHeapAndTaskManagerInitError::Foundation)?;

    if arkeon_ds_services::platinum_heap_ffi::Arkeon_InitializePlatinumHeapSystem(pre_size) != 1 {
        return Err(PlatinumHeapAndTaskManagerInitError::HeapInitializationRejected);
    }

    // The owning session retains `system` in a Box, so its address stays
    // stable until the matching ordered teardown clears all four fields.
    let system_pointer = std::ptr::from_mut(system).cast::<c_void>();
    // SAFETY: the caller holds exclusive startup ownership; this C function
    // writes only the four fields in the independently verified prefix.
    let managers_initialized = unsafe {
        arkeon_ds_services::sys_task_ffi::Arkeon_InitializePlatinumSystemTaskManagers(
            system_pointer,
        )
    };
    if managers_initialized != 1 {
        return Err(PlatinumHeapAndTaskManagerInitError::TaskManagerInitializationRejected);
    }

    Ok(PlatinumHeapAndTaskManagerInitReport {
        foundation,
        pre_size,
        heap_tables_initialized: true,
        task_managers_initialized: true,
    })
}

#[cfg(test)]
mod tests {
    use super::{PlatinumOsInitFoundationError, initialize_platinum_os_init_foundation};
    use crate::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};

    fn session_with_main_ram_and_dtcm() -> GuestMemorySession {
        let main_size = (arkeon_ds_services::PLATINUM_ARM9_MAIN_RAM_END
            - arkeon_ds_services::PLATINUM_ARM9_MAIN_RAM_BASE) as usize;
        let dtcm_size = arkeon_cartridge::PLATINUM_SDK_TS_DTCM_SIZE as usize;
        let mut session = GuestMemorySession::new(main_size + dtcm_size, main_size);
        session
            .allocate_arm9_main_ram()
            .expect("mapear Main RAM ARM9 de 4 MiB");
        session
            .allocate_region(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_DTCM_BASE),
                dtcm_size,
            )
            .expect("mapear DTCM ARM9 de 16 KiB");
        session
    }

    fn initialize_exception(session: &mut GuestMemorySession) {
        super::initialize_platinum_os_exception(session)
            .expect("executar OS_InitException depois de mapear Main RAM e DTCM");
    }

    #[test]
    fn post_exception_sequence_runs_mi_v_alarm_and_vram_in_nitro_order() {
        let _exception_guard = crate::os_exception_ffi::OS_EXCEPTION_TEST_LOCK
            .lock()
            .unwrap();
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let previous_mask = crate::os_irq_ffi::OS_GetIrqMask();
        let mut session = session_with_main_ram_and_dtcm();
        initialize_exception(&mut session);
        let dma0 = GuestAddress::new(arkeon_ds_services::DMA0_CONTROL_HIGH_ADDRESS);
        session
            .write_u16_le(GuestMemoryDomain::Arm9, dma0, 0xFFFF)
            .expect("preparar DMA0CNT antes da sequência pós-exceção");

        let report = super::initialize_platinum_post_exception_services(&mut session)
            .expect("executar as três etapas Nitro posteriores a OS_InitException");

        assert_eq!(report.mi_init.wram_control, 0x03);
        assert_eq!(
            report.mi_init.dma0_control_after,
            !arkeon_ds_services::DMA_STOP_CLEAR_MASK_HIGH
        );
        assert!(!report.v_alarm.was_available);
        assert_eq!(report.v_alarm.frame_count, 0);
        assert_eq!(report.vram_exclusive.occupied_mask, 0);
        assert_eq!(report.vram_exclusive.bank_count, 9);
        assert!(report.os_thread.launcher_running);
        assert!(report.os_thread.idle_ready);
        assert_eq!(report.os_thread.thread_count, 2);
        assert_eq!(report.os_thread.launcher_priority, 16);
        assert_eq!(report.os_thread.idle_priority, 32);
        crate::os_irq_ffi::OS_SetIrqMask(previous_mask);
    }

    #[test]
    fn os_thread_stage_initializes_launcher_and_idle_once() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(64, 32);
        let report = super::initialize_platinum_os_thread_host(&mut session)
            .expect("executar prefixo OS_InitThread");

        assert!(report.launcher_running);
        assert!(report.idle_ready);
        assert_eq!(report.thread_count, 2);
        assert_eq!(report.launcher_priority, 16);
        assert_eq!(report.idle_priority, 32);
        assert_eq!(
            super::initialize_platinum_os_thread_host(&mut session),
            Ok(report)
        );
    }

    #[test]
    fn v_alarm_stage_initializes_state_and_disables_vcount_irq() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let previous_mask = crate::os_irq_ffi::OS_GetIrqMask();
        crate::os_irq_ffi::OS_SetIrqMask(previous_mask | crate::os_irq_ffi::OS_IE_V_COUNT);

        let mut session = GuestMemorySession::new(64, 32);
        let report =
            super::initialize_platinum_v_alarm(&mut session).expect("executar OS_InitVAlarm");
        assert!(!report.was_available);
        assert_eq!(report.irq_mask_after & crate::os_irq_ffi::OS_IE_V_COUNT, 0);
        assert_eq!(report.frame_count, 0);
        assert_eq!(report.previous_v_count, 0);
        assert!(session.v_alarm_is_available());

        crate::os_irq_ffi::OS_SetIrqMask(previous_mask);
    }

    #[test]
    fn vram_exclusive_requires_v_alarm_to_preserve_nitro_order() {
        let mut session = GuestMemorySession::new(64, 32);
        assert_eq!(
            super::initialize_platinum_vram_exclusive(&mut session),
            Err(super::PlatinumVramExclusiveError::VAlarmNotInitialized)
        );
    }

    #[test]
    fn vram_exclusive_stage_resets_all_nine_bank_owners() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(64, 32);
        super::initialize_platinum_v_alarm(&mut session)
            .expect("inicializar VAlarm antes dos locks VRAM");
        assert!(
            session.with_vram_exclusive_c_api(|| {
                crate::vram_exclusive_ffi::osi_try_lock_vram(0x01FF, 0x42)
            }) == 1
        );
        let report = super::initialize_platinum_vram_exclusive(&mut session)
            .expect("executar OSi_InitVramExclusive depois de VAlarm");
        assert_eq!(report.occupied_mask, 0);
        assert_eq!(report.bank_count, 9);
        assert_eq!(session.vram_exclusive_locks().occupied_mask(), 0);
    }

    #[test]
    fn mi_init_stage_validates_wram_and_dma_readback() {
        let _exception_guard = crate::os_exception_ffi::OS_EXCEPTION_TEST_LOCK
            .lock()
            .unwrap();
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let mut session = session_with_main_ram_and_dtcm();
        initialize_exception(&mut session);
        let wram = GuestAddress::new(arkeon_ds_services::VRAMCNT_REGISTER_BASE + 7);
        let dma0 = GuestAddress::new(arkeon_ds_services::DMA0_CONTROL_HIGH_ADDRESS);
        session
            .write(GuestMemoryDomain::Arm9, wram, &[0x01])
            .expect("preparar WRAMCNT");
        session
            .write_u16_le(GuestMemoryDomain::Arm9, dma0, 0xFFFF)
            .expect("preparar DMA0CNT");

        let report = super::initialize_platinum_mi_after_exception(&mut session)
            .expect("executar MI_Init host após OS_InitException");
        assert_eq!(report.wram_control, 0x03);
        assert_eq!(report.dma0_control_before, 0xFFFF);
        assert_eq!(
            report.dma0_control_after,
            !arkeon_ds_services::DMA_STOP_CLEAR_MASK_HIGH
        );
    }

    #[test]
    fn irq_stack_status_error_has_no_nested_error_source() {
        let error = PlatinumOsInitFoundationError::IrqStackStatusNotClear(
            crate::platinum_irq_stack::PlatinumIrqStackStatus::Overflow,
        );

        assert!(std::error::Error::source(&error).is_none());
    }

    #[test]
    fn irq_stack_api_failure_has_no_nested_error_source() {
        let error = PlatinumOsInitFoundationError::IrqStackApiFailure(-1);

        assert!(std::error::Error::source(&error).is_none());
    }

    #[test]
    fn os_init_prefix_rejects_session_without_the_full_dtcm_mapping() {
        let mut session = GuestMemorySession::new(16 * 1024, 16 * 1024);

        assert!(matches!(
            initialize_platinum_os_init_foundation(&mut session, 512),
            Err(PlatinumOsInitFoundationError::DtcMemoryNotMapped(_))
        ));
    }
    #[test]
    fn mi_init_rejects_calls_before_os_init_exception() {
        let mut session = GuestMemorySession::new(64, 32);
        assert_eq!(
            super::initialize_platinum_mi_after_exception(&mut session),
            Err(super::PlatinumMiInitError::ExceptionNotInitialized)
        );
    }

    #[test]
    fn os_init_exception_requires_main_ram_and_dtcm_before_writing() {
        let _exception_guard = crate::os_exception_ffi::OS_EXCEPTION_TEST_LOCK
            .lock()
            .unwrap();
        let dtcm_size = arkeon_cartridge::PLATINUM_SDK_TS_DTCM_SIZE as usize;
        let mut missing_main = GuestMemorySession::new(dtcm_size, dtcm_size);
        missing_main
            .allocate_region(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_DTCM_BASE),
                dtcm_size,
            )
            .expect("mapear somente DTCM");
        assert_eq!(
            super::initialize_platinum_os_exception(&mut missing_main),
            Err(super::PlatinumOsExceptionInitError::ApiFailure)
        );
        assert!(!missing_main.os_exception_is_initialized());

        let main_size = (arkeon_ds_services::PLATINUM_ARM9_MAIN_RAM_END
            - arkeon_ds_services::PLATINUM_ARM9_MAIN_RAM_BASE) as usize;
        let mut missing_dtcm = GuestMemorySession::new(main_size, main_size);
        missing_dtcm
            .allocate_arm9_main_ram()
            .expect("mapear somente Main RAM");
        assert_eq!(
            super::initialize_platinum_os_exception(&mut missing_dtcm),
            Err(super::PlatinumOsExceptionInitError::ApiFailure)
        );
        assert!(!missing_dtcm.os_exception_is_initialized());
    }

    #[test]
    fn os_init_exception_installs_host_token_in_dtcm_and_main_ram_mirror() {
        let _exception_guard = crate::os_exception_ffi::OS_EXCEPTION_TEST_LOCK
            .lock()
            .unwrap();
        let mut session = session_with_main_ram_and_dtcm();
        let report = super::initialize_platinum_os_exception(&mut session)
            .expect("instalar vetores sem debugger");
        let main_mirror = GuestAddress::new(
            crate::os_exception_ffi::OS_EXCEPTION_DEBUGGER_VECTOR_PHYSICAL_ADDRESS,
        );
        let dtcm_vector =
            GuestAddress::new(crate::os_exception_ffi::OS_EXCEPTION_DTCM_VECTOR_ADDRESS);

        assert!(!report.debugger_handler_preserved);
        assert_eq!(report.debugger_handler, None);
        assert_eq!(
            report.host_exception_handler_token,
            crate::os_exception_ffi::OS_EXCEPTION_HOST_HANDLER_TOKEN
        );
        assert_eq!(
            session.read_u32_le(GuestMemoryDomain::Arm9, main_mirror),
            Ok(report.host_exception_handler_token)
        );
        assert_eq!(
            session.read_u32_le(GuestMemoryDomain::Arm9, dtcm_vector),
            Ok(report.host_exception_handler_token)
        );
        assert_eq!(
            report.exception_vector_value,
            report.host_exception_handler_token
        );
        assert_eq!(
            report.debugger_vector_value,
            report.host_exception_handler_token
        );
        assert!(session.os_exception_is_initialized());
    }

    #[test]
    fn os_init_exception_preserves_valid_debugger_handler_and_existing_vector() {
        let _exception_guard = crate::os_exception_ffi::OS_EXCEPTION_TEST_LOCK
            .lock()
            .unwrap();
        let mut session = session_with_main_ram_and_dtcm();
        let debugger_address = GuestAddress::new(
            crate::os_exception_ffi::OS_EXCEPTION_DEBUGGER_VECTOR_PHYSICAL_ADDRESS,
        );
        let vector_address =
            GuestAddress::new(crate::os_exception_ffi::OS_EXCEPTION_DTCM_VECTOR_ADDRESS);
        session
            .write_u32_le(GuestMemoryDomain::Arm9, debugger_address, 0x0260_1234)
            .expect("instalar vetor de debugger sintético");
        session
            .write_u32_le(GuestMemoryDomain::Arm9, vector_address, 0x0200_5678)
            .expect("preparar vetor DTCM existente");

        let report = super::initialize_platinum_os_exception(&mut session)
            .expect("preservar debugger Nitro válido");
        assert!(report.debugger_handler_preserved);
        assert_eq!(report.debugger_handler, Some(0x0260_1234));
        assert_eq!(report.exception_vector_value, 0x0200_5678);
        assert_eq!(report.debugger_vector_value, 0x0260_1234);
        assert_eq!(
            session.read_u32_le(GuestMemoryDomain::Arm9, debugger_address),
            Ok(0x0260_1234)
        );
        assert_eq!(
            session.read_u32_le(GuestMemoryDomain::Arm9, vector_address),
            Ok(0x0200_5678)
        );
    }

    #[test]
    fn os_init_exception_replaces_an_out_of_range_debugger_pointer() {
        let _exception_guard = crate::os_exception_ffi::OS_EXCEPTION_TEST_LOCK
            .lock()
            .unwrap();
        let mut session = session_with_main_ram_and_dtcm();
        let debugger_address = GuestAddress::new(
            crate::os_exception_ffi::OS_EXCEPTION_DEBUGGER_VECTOR_PHYSICAL_ADDRESS,
        );
        session
            .write_u32_le(GuestMemoryDomain::Arm9, debugger_address, 0x025F_FFFF)
            .expect("preparar endereço fora da faixa de debugger");

        let report = super::initialize_platinum_os_exception(&mut session)
            .expect("substituir debugger pointer inválido");
        assert!(!report.debugger_handler_preserved);
        assert_eq!(report.debugger_handler, None);
        assert_eq!(
            report.debugger_vector_value,
            report.host_exception_handler_token
        );
    }
}
