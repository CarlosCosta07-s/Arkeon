//! Preparação da Main Arena do host a partir da imagem local de Pokémon Platinum.
//!
//! Esta etapa configura somente o backing hospedeiro antes de OS_Init. Ela não
//! executa OS_Init, InitSystem, NitroMain nem qualquer rotina de gameplay.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::io::{Read, Seek};

use crate::guest_memory::{
    GuestAddress, GuestMemoryDomain, GuestMemoryError, GuestMemoryRegionId, GuestMemorySession,
};
use arkeon_cartridge::{
    NitroFs, NitroFsError, PlatinumSdkTsDtcMemoryLayout, PlatinumSdkTsDtcMemoryLayoutError,
    PlatinumSdkTsMainArenaLayout,
};
use arkeon_ds_services::os_arena_ffi::{
    Arkeon_ConfigurePlatinumMainArena, Arkeon_HostArenaCapacity, Arkeon_HostArenaIsConfigured,
    Arkeon_HostArenaIsInitialized,
};
use arkeon_ds_services::{
    PLATINUM_ARM9_MAIN_ARENA_ALIGNMENT, PlatinumArm9MainArenaBounds, PlatinumArm9MemoryError,
};
/// Falhas ao preparar o backing host da Main Arena de Platinum.
#[derive(Debug)]
pub enum PlatinumMainArenaPreparationError {
    /// A imagem ARM9 ou a tabela de overlays não pôde ser interpretada.
    NitroFs(NitroFsError),
    /// O low/high derivado não satisfaz o mapa NitroSDK ou o orçamento de boot.
    Memory(PlatinumArm9MemoryError),
    /// As seções DTCM não respeitam os limites fixados pelo linker Platinum.
    DtcMemoryLayout(PlatinumSdkTsDtcMemoryLayoutError),
    /// O backing DTCM possui tamanho diferente da janela fixa do hardware.
    InvalidDtcMemoryBackingLength {
        /// Comprimento exigido pelo NitroSDK.
        expected: usize,
        /// Comprimento do backing preparado.
        actual: usize,
    },
    /// Uma operação no mapa de memória guest falhou.
    GuestMemory(GuestMemoryError),
    /// A escrita falhou e a remoção de rollback também falhou.
    GuestMemoryRollback {
        /// Falha ao preencher a região DTCM.
        write_error: GuestMemoryError,
        /// Falha ao remover a região parcialmente inicializada.
        rollback_error: GuestMemoryError,
    },
    /// O alinhamento físico solicitado não atende ao NitroSDK/ABI host.
    InvalidHostAlignment(u32),
    /// OS_InitArena já foi executado; o backing não pode ser substituído.
    ArenaAlreadyInitialized,
    /// A API host recusou a configuração derivada da imagem.
    HostConfigurationRejected,
    /// A capacidade configurada não corresponde ao intervalo validado.
    HostCapacityMismatch {
        /// Capacidade derivada do mapa ARM9 de Platinum.
        expected: u32,
        /// Capacidade efetivamente reportada pelo serviço host.
        actual: u32,
    },
}

impl Display for PlatinumMainArenaPreparationError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::NitroFs(error) => write!(formatter, "imagem Platinum: {error}"),
            Self::Memory(error) => write!(formatter, "Main Arena Platinum: {error}"),
            Self::DtcMemoryLayout(error) => write!(formatter, "DTCM Platinum: {error}"),
            Self::InvalidDtcMemoryBackingLength { expected, actual } => write!(
                formatter,
                "backing DTCM possui {actual} bytes; esperado {expected}"
            ),
            Self::GuestMemory(error) => write!(formatter, "memória guest Platinum: {error}"),
            Self::GuestMemoryRollback {
                write_error,
                rollback_error,
            } => write!(
                formatter,
                "falha ao preencher DTCM ({write_error}) e ao reverter o mapeamento ({rollback_error})"
            ),
            Self::InvalidHostAlignment(alignment) => write!(
                formatter,
                "alinhamento host {alignment} inválido; use potência de dois e no mínimo {PLATINUM_ARM9_MAIN_ARENA_ALIGNMENT}"
            ),
            Self::ArenaAlreadyInitialized => formatter
                .write_str("OS_InitArena já foi executado; a arena não pode ser reconfigurada"),
            Self::HostConfigurationRejected => {
                formatter.write_str("o serviço host recusou a configuração da Main Arena")
            }
            Self::HostCapacityMismatch { expected, actual } => write!(
                formatter,
                "capacidade host {actual:#x} diverge da capacidade Platinum validada {expected:#x}"
            ),
        }
    }
}

impl Error for PlatinumMainArenaPreparationError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::NitroFs(error) => Some(error),
            Self::Memory(error) => Some(error),
            Self::DtcMemoryLayout(error) => Some(error),
            Self::GuestMemory(error) => Some(error),
            Self::GuestMemoryRollback { write_error, .. } => Some(write_error),
            Self::InvalidDtcMemoryBackingLength { .. } => None,
            _ => None,
        }
    }
}

impl From<NitroFsError> for PlatinumMainArenaPreparationError {
    fn from(value: NitroFsError) -> Self {
        Self::NitroFs(value)
    }
}

impl From<PlatinumArm9MemoryError> for PlatinumMainArenaPreparationError {
    fn from(value: PlatinumArm9MemoryError) -> Self {
        Self::Memory(value)
    }
}

impl From<PlatinumSdkTsDtcMemoryLayoutError> for PlatinumMainArenaPreparationError {
    fn from(value: PlatinumSdkTsDtcMemoryLayoutError) -> Self {
        Self::DtcMemoryLayout(value)
    }
}

impl From<GuestMemoryError> for PlatinumMainArenaPreparationError {
    fn from(value: GuestMemoryError) -> Self {
        Self::GuestMemory(value)
    }
}

/// Relatório da configuração host, mantendo os endereços DS separados dos ponteiros host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatinumMainArenaPreparation {
    layout: PlatinumSdkTsMainArenaLayout,
    dtcm_layout: PlatinumSdkTsDtcMemoryLayout,
    dtcm_backing: Vec<u8>,
    minimum_known_boot_bytes: usize,
    host_base_alignment: u32,
}

impl PlatinumMainArenaPreparation {
    /// Layout DS reconstruído do ARM9 e dos overlays da imagem.
    #[must_use]
    pub const fn layout(&self) -> &PlatinumSdkTsMainArenaLayout {
        &self.layout
    }

    /// Layout DTCM medido a partir das seções autoload do ARM9 selecionado.
    ///
    /// O resultado valida os limites, mas ainda não significa que o backing DTCM
    /// foi alocado ou preenchido na GuestMemorySession.
    #[must_use]
    pub const fn dtcm_layout(&self) -> &PlatinumSdkTsDtcMemoryLayout {
        &self.dtcm_layout
    }

    /// Quantidade de bytes do backing DTCM materializado a partir da imagem ARM9.
    #[must_use]
    pub const fn dtcm_backing_size(&self) -> usize {
        self.dtcm_backing.len()
    }

    /// Instala o DTCM ARM9 no espaço guest antes de executar OS_Init.
    ///
    /// A região é alocada no endereço DS fixo e preenchida com os bytes
    /// autoload materializados. Se a escrita falhar, o mapeamento é removido;
    /// uma falha adicional de rollback é reportada explicitamente.
    pub fn install_dtcm(
        &self,
        session: &mut GuestMemorySession,
    ) -> Result<GuestMemoryRegionId, PlatinumMainArenaPreparationError> {
        let expected_size = arkeon_cartridge::PLATINUM_SDK_TS_DTCM_SIZE as usize;
        if self.dtcm_backing.len() != expected_size {
            return Err(
                PlatinumMainArenaPreparationError::InvalidDtcMemoryBackingLength {
                    expected: expected_size,
                    actual: self.dtcm_backing.len(),
                },
            );
        }

        let address = GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_DTCM_BASE);
        let region_id = session.allocate_region(GuestMemoryDomain::Arm9, address, expected_size)?;
        if let Err(write_error) =
            session.write(GuestMemoryDomain::Arm9, address, &self.dtcm_backing)
        {
            return match session.release_region(GuestMemoryDomain::Arm9, region_id) {
                Ok(_backing) => Err(PlatinumMainArenaPreparationError::GuestMemory(write_error)),
                Err(rollback_error) => {
                    Err(PlatinumMainArenaPreparationError::GuestMemoryRollback {
                        write_error,
                        rollback_error,
                    })
                }
            };
        }
        Ok(region_id)
    }

    /// Orçamento mínimo conhecido de InitSystem, incluindo o pior preSize (256).
    #[must_use]
    pub const fn minimum_known_boot_bytes(&self) -> usize {
        self.minimum_known_boot_bytes
    }

    /// Alinhamento físico solicitado ao alocador host.
    #[must_use]
    pub const fn host_base_alignment(&self) -> u32 {
        self.host_base_alignment
    }
}

/// Mede o layout SDK_4M/SDK_TS de Platinum e configura o backing host antes de OS_Init.
///
/// O low vem dos module params e overlays ARM9 da imagem final; o high vem do
/// perfil SDK_4M/SDK_TS fixado pelo build de Platinum. A função valida ainda o
/// orçamento conhecido de InitSystem para o pior preSize possível (256 bytes).
///
/// Esta função **não chama OS_InitArena nem OS_Init**. A chamada original de
/// OS_Init deverá fazê-lo, na ordem NitroSDK, depois que o loader preparar o
/// backing. Os endereços retornados são endereços DS e nunca são ponteiros host.
pub fn prepare_platinum_main_arena<R: Read + Seek>(
    filesystem: &mut NitroFs<R>,
    maximum_arm9_size: usize,
    host_base_alignment: u32,
) -> Result<PlatinumMainArenaPreparation, PlatinumMainArenaPreparationError> {
    if host_base_alignment < PLATINUM_ARM9_MAIN_ARENA_ALIGNMENT
        || !host_base_alignment.is_power_of_two()
    {
        return Err(PlatinumMainArenaPreparationError::InvalidHostAlignment(
            host_base_alignment,
        ));
    }
    if Arkeon_HostArenaIsInitialized() != 0 {
        return Err(PlatinumMainArenaPreparationError::ArenaAlreadyInitialized);
    }

    let (layout, dtcm_layout, dtcm_backing) =
        filesystem.prepare_platinum_bootstrap_memory(maximum_arm9_size)?;
    let bounds = PlatinumArm9MainArenaBounds::new(layout.linker_low(), layout.arena_high())?;
    let budget = bounds.validate_known_bootstrap(256)?;

    if Arkeon_ConfigurePlatinumMainArena(bounds.low(), bounds.high(), host_base_alignment) != 1 {
        return Err(PlatinumMainArenaPreparationError::HostConfigurationRejected);
    }

    if Arkeon_HostArenaIsConfigured(0) != 1 {
        return Err(PlatinumMainArenaPreparationError::HostConfigurationRejected);
    }
    let actual_capacity = Arkeon_HostArenaCapacity(0);
    if actual_capacity != bounds.capacity() {
        return Err(PlatinumMainArenaPreparationError::HostCapacityMismatch {
            expected: bounds.capacity(),
            actual: actual_capacity,
        });
    }

    Ok(PlatinumMainArenaPreparation {
        layout,
        dtcm_layout,
        dtcm_backing,
        minimum_known_boot_bytes: budget.minimum_known_bytes(),
        host_base_alignment,
    })
}
