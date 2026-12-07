//! Primeira composição dos serviços host necessários antes de InitSystem.
//!
//! Esta etapa executa o prefixo host de OS_Init na ordem Nitro: Main Arena,
//! PXI_Init e handshake OS_InitLock. Ela não substitui OS_Init: OS_InitArenaEx,
//! IRQ, exceções, MI, VAlarm, threads, cartões e chamada NitroMain ainda precisam
//! ser ligados ao executável do jogo.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use arkeon_ds_services::os_arena_ffi::{
    Arkeon_HostArenaIsConfigured, Arkeon_HostArenaIsInitialized, OS_InitArena,
};
use arkeon_ds_services::{OsInitLockPairError, OsInitLockPairReport};

use crate::guest_memory::{GuestMemoryDomain, GuestMemorySession};

/// Falhas ao compor a arena Main e o handshake de locks da sessão Platinum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatinumOsInitFoundationError {
    /// O loader ainda não configurou o backing da Main Arena de Platinum.
    MainArenaNotConfigured,
    /// OS_InitArena não confirmou sua inicialização no backing configurado.
    ArenaInitializationRejected,
    /// PXI_Init não inicializou os endpoints ARM9 e ARM7 desta sessão.
    PxiInitializationRejected,
    /// O handshake IPCSYNC de PXI não terminou no estado zero esperado.
    PxiHandshakeIncomplete,
    /// O handshake compartilhado entre ARM9 e o peer host ARM7 falhou.
    LockPair(OsInitLockPairError),
}

impl Display for PlatinumOsInitFoundationError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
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
            Self::LockPair(error) => Display::fmt(error, formatter),
        }
    }
}

impl Error for PlatinumOsInitFoundationError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::LockPair(error) => Some(error),
            Self::MainArenaNotConfigured
            | Self::ArenaInitializationRejected
            | Self::PxiInitializationRejected
            | Self::PxiHandshakeIncomplete => None,
        }
    }
}

/// Resultado do prefixo OS_Init implementado para o boot host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumOsInitFoundationReport {
    /// Indica se esta chamada executou OS_InitArena ou o encontrou inicializado.
    pub arena_initialized_by_call: bool,
    /// Indica que PXI_Init habilitou ambos endpoints e encerrou o handshake IPCSYNC.
    pub pxi_initialized: bool,
    /// Relatório do handshake OS_InitLock ligado à sessão guest.
    pub lock_pair: OsInitLockPairReport,
}

/// Executa o prefixo `OS_InitArena → PXI_Init → OS_InitLock` para Platinum.
///
/// O backing precisa ter sido configurado por
/// `prepare_platinum_main_arena`. OS_InitArena é one-shot; quando já foi
/// inicializado para esse backing, a chamada prossegue sem reinicializá-lo.
/// PXI_Init roda dentro de um binding C restrito à chamada e valida os dois
/// endpoints e o estado final IPCSYNC antes de iniciar o handshake de locks.
///
/// Esta composição não é a função OS_Init completa do NitroSDK e não inicia o jogo.
pub fn initialize_platinum_os_init_foundation(
    session: &mut GuestMemorySession,
    lock_step_limit: u32,
) -> Result<PlatinumOsInitFoundationReport, PlatinumOsInitFoundationError> {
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

    Ok(PlatinumOsInitFoundationReport {
        arena_initialized_by_call,
        pxi_initialized: true,
        lock_pair,
    })
}
