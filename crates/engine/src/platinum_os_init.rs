//! Primeira composição dos serviços host necessários antes de InitSystem.
//!
//! Esta etapa configura OS_InitArena usando o backing Platinum já preparado e
//! executa o handshake OS_InitLock na memória compartilhada da sessão. Ela não
//! substitui OS_Init: IRQ, threads, registradores, FS e chamada NitroMain ainda
//! precisam ser ligados ao executável do jogo.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use arkeon_ds_services::os_arena_ffi::{
    Arkeon_HostArenaIsConfigured, Arkeon_HostArenaIsInitialized, OS_InitArena,
};
use arkeon_ds_services::{OsInitLockPairError, OsInitLockPairReport};

use crate::guest_memory::GuestMemorySession;

/// Falhas ao compor a arena Main e o handshake de locks da sessão Platinum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatinumOsInitFoundationError {
    /// O loader ainda não configurou o backing da Main Arena de Platinum.
    MainArenaNotConfigured,
    /// OS_InitArena não confirmou sua inicialização no backing configurado.
    ArenaInitializationRejected,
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
            Self::LockPair(error) => Display::fmt(error, formatter),
        }
    }
}

impl Error for PlatinumOsInitFoundationError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::LockPair(error) => Some(error),
            Self::MainArenaNotConfigured | Self::ArenaInitializationRejected => None,
        }
    }
}

/// Resultado das duas primeiras primitivas OS preparadas para o boot host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumOsInitFoundationReport {
    /// Indica se esta chamada executou OS_InitArena ou o encontrou inicializado.
    pub arena_initialized_by_call: bool,
    /// Relatório do handshake OS_InitLock ligado à sessão guest.
    pub lock_pair: OsInitLockPairReport,
}

/// Inicializa arena Main e locks compartilhados na ordem do bootstrap host.
///
/// O backing precisa ter sido configurado por
/// `prepare_platinum_main_arena`. OS_InitArena é one-shot; quando já foi
/// inicializado para esse backing, a chamada prossegue sem reinicializá-lo.
/// O lock handshake também é one-shot por `GuestMemorySession`.
///
/// Esta composição não é a função OS_Init do NitroSDK e não inicia o jogo.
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

    let lock_pair = session
        .initialize_os_lock_pair_with_host_peer(lock_step_limit)
        .map_err(PlatinumOsInitFoundationError::LockPair)?;

    Ok(PlatinumOsInitFoundationReport {
        arena_initialized_by_call,
        lock_pair,
    })
}
