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
    NitroFs, NitroFsError, PLATINUM_SDK_TS_DTCM_SIZE, PLATINUM_SDK_TS_MAIN_RAM_PHYSICAL_SIZE,
    PLATINUM_SDK_TS_MAIN_RAM_START, PlatinumSdkTsDtcMemoryLayout,
    PlatinumSdkTsDtcMemoryLayoutError, PlatinumSdkTsMainArenaLayout,
};
use arkeon_ds_services::os_arena_ffi::{
    Arkeon_ConfigurePlatinumMainArena, Arkeon_HostArenaCapacity, Arkeon_HostArenaIsConfigured,
    Arkeon_HostArenaIsInitialized, bind_platinum_main_arena_backing,
};
use arkeon_ds_services::sys_task_ffi::{PlatinumSystemTaskManagerPrefixWire, SysTaskManagerWire};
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
    /// O backing físico Main RAM possui tamanho diferente da janela de 4 MiB.
    InvalidMainMemoryBackingLength {
        /// Comprimento físico exigido pelo mapa ARM9.
        expected: usize,
        /// Comprimento do backing preparado.
        actual: usize,
    },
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
    /// A instalação do DTCM falhou e a reserva anterior de Main RAM não pôde ser removida.
    MainRamRollback {
        /// Falha original ao instalar DTCM.
        install_error: Box<PlatinumMainArenaPreparationError>,
        /// Falha ao remover a Main RAM reservada pela operação composta.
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
            Self::InvalidMainMemoryBackingLength { expected, actual } => write!(
                formatter,
                "backing Main RAM possui {actual} bytes; esperado {expected}"
            ),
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
            Self::MainRamRollback {
                install_error,
                rollback_error,
            } => write!(
                formatter,
                "falha ao instalar DTCM ({install_error}) e ao reverter Main RAM ({rollback_error})"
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
            Self::MainRamRollback { install_error, .. } => Some(install_error.as_ref()),
            Self::InvalidMainMemoryBackingLength { .. }
            | Self::InvalidDtcMemoryBackingLength { .. } => None,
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
    main_ram_backing: Vec<u8>,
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

    /// Quantidade de bytes da imagem estática/copy table materializada para Main RAM.
    #[must_use]
    pub const fn main_ram_backing_size(&self) -> usize {
        self.main_ram_backing.len()
    }

    /// Quantidade de bytes do backing DTCM materializado a partir da imagem ARM9.
    #[must_use]
    pub const fn dtcm_backing_size(&self) -> usize {
        self.dtcm_backing.len()
    }

    /// Instala a imagem estática/copy table Main RAM e o DTCM autoload no mapa guest.
    ///
    /// A reserva física Main RAM é preenchida com os bytes preparados do ARM9;
    /// o DTCM recebe as seções copy/autoload de sua própria janela. Overlays
    /// não são copiados aqui e continuam carregados sob demanda. Se Main RAM
    /// ou DTCM falhar, a região Main RAM criada pela transação é removida.
    pub fn install_arm9_memory_backings(
        &self,
        session: &mut GuestMemorySession,
    ) -> Result<PlatinumArm9MemoryBackings, PlatinumMainArenaPreparationError> {
        install_arm9_memory_backings(session, &self.main_ram_backing, &self.dtcm_backing)
    }

    /// Consome a preparação e cria o proprietário persistente das regiões ARM9.
    ///
    /// Main RAM e DTCM são instaladas no mesmo mapa guest, com orçamento total
    /// calculado a partir dos tamanhos físicos definidos para Platinum. O objeto
    /// retornado mantém a sessão viva e pode ser armazenado pelo runtime até o
    /// encerramento do jogo.
    pub fn install_into_guest_session(
        self,
    ) -> Result<PlatinumArm9GuestSession, PlatinumMainArenaPreparationError> {
        let main_ram_backing_size = self.main_ram_backing.len();
        let dtcm_backing_size = self.dtcm_backing.len();
        let mut guest_memory = new_platinum_arm9_guest_memory_session();
        let backings = install_arm9_memory_backings(
            &mut guest_memory,
            &self.main_ram_backing,
            &self.dtcm_backing,
        )?;

        // O Main Arena recebe uma subfaixa do mesmo backing de 4 MiB mapeado
        // em GuestMemorySession, não uma segunda alocação host independente.
        let main_ram_storage = guest_memory
            .shared_backing(GuestMemoryDomain::Arm9, backings.main_ram_region())
            .ok_or(PlatinumMainArenaPreparationError::GuestMemory(
                GuestMemoryError::RegionNotOwned {
                    region_id: backings.main_ram_region().get(),
                },
            ))?;
        let arena_offset = (self.layout.linker_low() - PLATINUM_SDK_TS_MAIN_RAM_START) as usize;
        let arena_length = (self.layout.arena_high() - self.layout.linker_low()) as usize;
        let arena_backing = main_ram_storage
            .subrange(arena_offset, arena_length)
            .ok_or(PlatinumMainArenaPreparationError::HostConfigurationRejected)?;
        if !bind_platinum_main_arena_backing(arena_backing) {
            return Err(PlatinumMainArenaPreparationError::HostConfigurationRejected);
        }

        Ok(PlatinumArm9GuestSession {
            guest_memory,
            system_prefix: Box::new(PlatinumSystemTaskManagerPrefixWire::new()),
            backings,
            layout: self.layout,
            dtcm_layout: self.dtcm_layout,
            minimum_known_boot_bytes: self.minimum_known_boot_bytes,
            host_base_alignment: self.host_base_alignment,
            main_ram_backing_size,
            dtcm_backing_size,
        })
    }

    /// Instala o DTCM ARM9 isoladamente no espaço guest antes de executar OS_Init.
    ///
    /// A região é alocada no endereço DS fixo e preenchida com os bytes
    /// autoload materializados. Se a escrita falhar, o mapeamento é removido;
    /// uma falha adicional de rollback é reportada explicitamente.
    pub fn install_dtcm(
        &self,
        session: &mut GuestMemorySession,
    ) -> Result<GuestMemoryRegionId, PlatinumMainArenaPreparationError> {
        install_dtcm_backing(session, &self.dtcm_backing)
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

/// Identificadores das duas regiões guest materializadas antes de OS_Init.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumArm9MemoryBackings {
    main_ram_region: GuestMemoryRegionId,
    dtcm_region: GuestMemoryRegionId,
}

impl PlatinumArm9MemoryBackings {
    /// Região física de 4 MiB da Main RAM ARM9.
    #[must_use]
    pub const fn main_ram_region(self) -> GuestMemoryRegionId {
        self.main_ram_region
    }

    /// Região DTCM preenchida com os dados autoload do ARM9 selecionado.
    #[must_use]
    pub const fn dtcm_region(self) -> GuestMemoryRegionId {
        self.dtcm_region
    }
}

fn new_platinum_arm9_guest_memory_session() -> GuestMemorySession {
    let main_ram_size = PLATINUM_SDK_TS_MAIN_RAM_PHYSICAL_SIZE as usize;
    let dtcm_size = PLATINUM_SDK_TS_DTCM_SIZE as usize;
    GuestMemorySession::new(main_ram_size + dtcm_size, main_ram_size)
}

/// Proprietário das regiões Main RAM e DTCM de uma sessão ARM9 de Platinum.
///
/// O runtime deve manter este objeto vivo durante toda a execução do código
/// original: os endereços guest continuam resolvidos pelo mesmo mapa e os
/// serviços Nitro recebem acesso à mesma `GuestMemorySession`.
pub struct PlatinumArm9GuestSession {
    guest_memory: GuestMemorySession,
    // Boxed so C task-manager bindings keep a stable System-prefix address
    // when this session moves into GameRuntime or between host owners.
    system_prefix: Box<PlatinumSystemTaskManagerPrefixWire>,
    backings: PlatinumArm9MemoryBackings,
    layout: PlatinumSdkTsMainArenaLayout,
    dtcm_layout: PlatinumSdkTsDtcMemoryLayout,
    minimum_known_boot_bytes: usize,
    host_base_alignment: u32,
    main_ram_backing_size: usize,
    dtcm_backing_size: usize,
}

impl fmt::Debug for PlatinumArm9GuestSession {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PlatinumArm9GuestSession")
            .field("backings", &self.backings)
            .field(
                "system_task_managers",
                &self.system_prefix.manager_pointers(),
            )
            .field("layout", &self.layout)
            .field("dtcm_layout", &self.dtcm_layout)
            .field("minimum_known_boot_bytes", &self.minimum_known_boot_bytes)
            .field("host_base_alignment", &self.host_base_alignment)
            .field("main_ram_backing_size", &self.main_ram_backing_size)
            .field("dtcm_backing_size", &self.dtcm_backing_size)
            .finish_non_exhaustive()
    }
}

impl PlatinumArm9GuestSession {
    /// Mapa guest persistente com os dois backings ARM9 instalados.
    #[must_use]
    pub const fn memory(&self) -> &GuestMemorySession {
        &self.guest_memory
    }

    /// Acesso mutável ao mesmo mapa durante a preparação e execução do jogo.
    pub fn memory_mut(&mut self) -> &mut GuestMemorySession {
        &mut self.guest_memory
    }

    /// Executa o diagnóstico parcial de heaps raiz e quatro SysTaskManagers
    /// sobre a Main Arena desta sessão, mantendo o prefixo System vivo enquanto
    /// os símbolos C globais estiverem vinculados. Não equivale a OS_Init completo.
    ///
    /// O chamador deve garantir exclusividade do fluxo de inicialização: nenhum
    /// worker, callback ou handler pode acessar arenas/heap/managers durante
    /// esta composição. A sessão permanece proprietária do prefixo após retornar.
    pub fn initialize_diagnostic_platinum_heap_and_task_managers(
        &mut self,
        lock_step_limit: u32,
        pre_size: u32,
    ) -> Result<
        crate::platinum_os_init::PlatinumHeapAndTaskManagerInitReport,
        crate::platinum_os_init::PlatinumHeapAndTaskManagerInitError,
    > {
        crate::platinum_os_init::initialize_platinum_os_init_heap_and_task_managers(
            &mut self.guest_memory,
            lock_step_limit,
            pre_size,
            self.system_prefix.as_mut(),
        )
    }

    /// Ponteiros dos quatro managers ligados ao prefixo System persistente.
    ///
    /// Permanecem válidos até o teardown ordenado dos serviços host desta sessão.
    #[must_use]
    pub fn system_task_manager_pointers(&self) -> [*mut SysTaskManagerWire; 4] {
        self.system_prefix.manager_pointers()
    }

    /// Identificadores das regiões Main RAM e DTCM desta sessão.
    #[must_use]
    pub const fn backings(&self) -> PlatinumArm9MemoryBackings {
        self.backings
    }

    /// Layout da Main Arena medido a partir da imagem ARM9 e overlays.
    #[must_use]
    pub const fn layout(&self) -> &PlatinumSdkTsMainArenaLayout {
        &self.layout
    }

    /// Layout DTCM medido a partir das seções autoload.
    #[must_use]
    pub const fn dtcm_layout(&self) -> &PlatinumSdkTsDtcMemoryLayout {
        &self.dtcm_layout
    }

    /// Orçamento mínimo conhecido de InitSystem, incluindo o pior preSize.
    #[must_use]
    pub const fn minimum_known_boot_bytes(&self) -> usize {
        self.minimum_known_boot_bytes
    }

    /// Alinhamento físico solicitado ao alocador host.
    #[must_use]
    pub const fn host_base_alignment(&self) -> u32 {
        self.host_base_alignment
    }

    /// Comprimento do backing materializado de Main RAM.
    #[must_use]
    pub const fn main_ram_backing_size(&self) -> usize {
        self.main_ram_backing_size
    }

    /// Comprimento do backing materializado de DTCM.
    #[must_use]
    pub const fn dtcm_backing_size(&self) -> usize {
        self.dtcm_backing_size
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

    let (layout, dtcm_layout, main_ram_backing, dtcm_backing) =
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
        main_ram_backing,
        dtcm_backing,
        minimum_known_boot_bytes: budget.minimum_known_bytes(),
        host_base_alignment,
    })
}

/// Reserva Main RAM e instala DTCM em uma única transação de memória guest.
fn install_arm9_memory_backings(
    session: &mut GuestMemorySession,
    main_ram_backing: &[u8],
    dtcm_backing: &[u8],
) -> Result<PlatinumArm9MemoryBackings, PlatinumMainArenaPreparationError> {
    let expected_main_size = PLATINUM_SDK_TS_MAIN_RAM_PHYSICAL_SIZE as usize;
    if main_ram_backing.len() != expected_main_size {
        return Err(
            PlatinumMainArenaPreparationError::InvalidMainMemoryBackingLength {
                expected: expected_main_size,
                actual: main_ram_backing.len(),
            },
        );
    }

    let main_ram_region = session.allocate_arm9_main_ram()?;
    let main_ram_address = GuestAddress::new(arkeon_ds_services::PLATINUM_ARM9_MAIN_RAM_BASE);
    if let Err(write_error) =
        session.write(GuestMemoryDomain::Arm9, main_ram_address, main_ram_backing)
    {
        return match session.release_region(GuestMemoryDomain::Arm9, main_ram_region) {
            Ok(_backing) => Err(PlatinumMainArenaPreparationError::GuestMemory(write_error)),
            Err(rollback_error) => Err(PlatinumMainArenaPreparationError::MainRamRollback {
                install_error: Box::new(PlatinumMainArenaPreparationError::GuestMemory(
                    write_error,
                )),
                rollback_error,
            }),
        };
    }

    match install_dtcm_backing(session, dtcm_backing) {
        Ok(dtcm_region) => Ok(PlatinumArm9MemoryBackings {
            main_ram_region,
            dtcm_region,
        }),
        Err(install_error) => {
            match session.release_region(GuestMemoryDomain::Arm9, main_ram_region) {
                Ok(_backing) => Err(install_error),
                Err(rollback_error) => Err(PlatinumMainArenaPreparationError::MainRamRollback {
                    install_error: Box::new(install_error),
                    rollback_error,
                }),
            }
        }
    }
}

/// Instala os bytes DTCM autoload em seu endereço físico fixo.
fn install_dtcm_backing(
    session: &mut GuestMemorySession,
    dtcm_backing: &[u8],
) -> Result<GuestMemoryRegionId, PlatinumMainArenaPreparationError> {
    let expected_size = arkeon_cartridge::PLATINUM_SDK_TS_DTCM_SIZE as usize;
    if dtcm_backing.len() != expected_size {
        return Err(
            PlatinumMainArenaPreparationError::InvalidDtcMemoryBackingLength {
                expected: expected_size,
                actual: dtcm_backing.len(),
            },
        );
    }

    let address = GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_DTCM_BASE);
    let region_id = session.allocate_region(GuestMemoryDomain::Arm9, address, expected_size)?;
    if let Err(write_error) = session.write(GuestMemoryDomain::Arm9, address, dtcm_backing) {
        return match session.release_region(GuestMemoryDomain::Arm9, region_id) {
            Ok(_backing) => Err(PlatinumMainArenaPreparationError::GuestMemory(write_error)),
            Err(rollback_error) => Err(PlatinumMainArenaPreparationError::GuestMemoryRollback {
                write_error,
                rollback_error,
            }),
        };
    }
    Ok(region_id)
}

#[cfg(test)]
#[allow(unsafe_code)]
mod tests {
    use super::{
        PlatinumMainArenaPreparationError, install_arm9_memory_backings,
        new_platinum_arm9_guest_memory_session,
    };
    use crate::backup_flash_session::BackupFlashFileSession;
    use crate::guest_memory::{
        GuestAddress, GuestMemoryDomain, GuestMemoryError, GuestMemorySession,
    };
    use crate::platinum_boot_ffi::{os_get_lock_id, os_release_lock_id};
    use crate::platinum_card_ffi::{
        CARD_BACKUP_TYPE_FLASH_4MBITS, CARD_RESULT_SUCCESS, card_get_result_code,
        card_identify_backup, card_lock_backup, card_unlock_backup,
        card_write_and_verify_flash_async,
    };
    use crate::{EnginePhase, GameRuntime, GameRuntimeError};
    use arkeon_ds_services::BackupFlashType;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SAVE_PATH_SEQUENCE: AtomicU64 = AtomicU64::new(0);

    struct RuntimeSavePath(PathBuf);

    impl RuntimeSavePath {
        fn new() -> Self {
            let sequence = SAVE_PATH_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            Self(std::env::temp_dir().join(format!(
                "arkeon-game-runtime-save-{}-{sequence}.sav",
                std::process::id()
            )))
        }
    }

    impl Drop for RuntimeSavePath {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }
    use crate::nitro_fs_ffi::tests::{
        synthetic_message_bank_with_entries, synthetic_narc, synthetic_rom_with_message_narc,
    };
    use crate::nitro_fs_ffi::{bind_nitro_fs_api, fs_init, nitro_fs_api_thread_failure_count};
    use crate::nitro_fs_runtime::NitroFsRuntime;
    use arkeon_cartridge::{
        NdsArm9ModuleParams, NdsOverlayTable, OverlayProcessor, PLATINUM_SDK_TS_DTCM_BASE,
        PLATINUM_SDK_TS_DTCM_SIZE, PlatinumSdkTsDtcMemoryLayout, PlatinumSdkTsMainArenaLayout,
    };
    use arkeon_ds_services::os_arena_ffi::{
        Arkeon_ConfigurePlatinumMainArena, OS_InitArena, bind_platinum_main_arena_backing,
    };
    use arkeon_ds_services::platinum_arm9_memory::PLATINUM_ARM9_MAIN_ARENA_HI;
    use arkeon_ds_services::platinum_heap_ffi::{
        Arkeon_InitializePlatinumHeapSystem, HeapExp_FndGetTotalFreeSize,
    };
    use arkeon_ds_services::shared_memory::SharedMemoryBacking;
    use arkeon_ds_services::sys_task_ffi::PlatinumSystemTaskManagerPrefixWire;
    use arkeon_pokeplatinum::dwc_user_data::DwcUserDataThreadBinding;
    use arkeon_pokeplatinum::pc_boxes_session::PcBoxesInitThreadBinding;
    use arkeon_pokeplatinum::save_data_init::SaveDataInitEmptySession;
    use std::io::Cursor;

    fn synthetic_arm9_guest_session() -> super::PlatinumArm9GuestSession {
        let load_address = arkeon_cartridge::PLATINUM_SDK_TS_MAIN_RAM_START;
        let mut expanded_arm9 = vec![0_u8; 0x100];
        let module_words = [
            0,
            0,
            load_address + expanded_arm9.len() as u32,
            0,
            0,
            0,
            0,
            0xDEC0_0621,
            0x2106_C0DE,
        ];
        for (index, word) in module_words.into_iter().enumerate() {
            let start = index * 4;
            expanded_arm9[start..start + 4].copy_from_slice(&word.to_le_bytes());
        }
        expanded_arm9[0x40] = 0x47;
        expanded_arm9[0x41] = 0xA9;

        let params = NdsArm9ModuleParams::parse(&expanded_arm9, load_address, 0)
            .expect("module params sintéticos");
        let overlays = NdsOverlayTable::empty(OverlayProcessor::Arm9);
        let layout = PlatinumSdkTsMainArenaLayout::measure(&params, &overlays)
            .expect("layout Main sintético");
        let dtcm_layout = PlatinumSdkTsDtcMemoryLayout::measure(&params, &overlays)
            .expect("layout DTCM sintético");
        let main_ram_backing = layout
            .materialize_backing(&params, &expanded_arm9)
            .expect("materializar Main RAM sintética");
        let dtcm_backing = dtcm_layout
            .materialize_backing(&params, &expanded_arm9)
            .expect("materializar DTCM sintético");
        let mut guest_memory = new_platinum_arm9_guest_memory_session();
        let backings =
            install_arm9_memory_backings(&mut guest_memory, &main_ram_backing, &dtcm_backing)
                .expect("instalar backings ARM9 sintéticos");

        super::PlatinumArm9GuestSession {
            guest_memory,
            system_prefix: Box::new(PlatinumSystemTaskManagerPrefixWire::new()),
            backings,
            layout,
            dtcm_layout,
            minimum_known_boot_bytes: 0,
            host_base_alignment: 32,
            main_ram_backing_size: main_ram_backing.len(),
            dtcm_backing_size: dtcm_backing.len(),
        }
    }

    #[test]
    fn game_runtime_owns_the_arm9_session_until_stopped() {
        let mut runtime = GameRuntime::new();
        let premature_session = synthetic_arm9_guest_session();
        assert_eq!(
            runtime.attach_platinum_guest_session(premature_session),
            Err(
                GameRuntimeError::PlatinumGuestSessionAttachOutsideLoadingPhase {
                    actual: EnginePhase::AwaitingCartridge,
                }
            )
        );
        assert!(runtime.platinum_guest_session().is_none());

        runtime
            .transition_to(EnginePhase::CartridgeValidated)
            .expect("validar cartucho");
        runtime
            .transition_to(EnginePhase::LoadingGameData)
            .expect("preparar dados");

        let session = synthetic_arm9_guest_session();
        let system_prefix_address = session.system_prefix.as_ref() as *const _ as usize;
        runtime
            .attach_platinum_guest_session(session)
            .expect("anexar sessão ARM9 ao runtime");
        let retained = runtime
            .platinum_guest_session()
            .expect("runtime retém a sessão ARM9");
        assert_eq!(
            retained.system_prefix.as_ref() as *const _ as usize,
            system_prefix_address,
            "mover a sessão para GameRuntime não pode invalidar o endereço System guardado pelo C"
        );
        let mut main_probe = [0_u8; 2];
        retained
            .memory()
            .read(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_MAIN_RAM_START + 0x40),
                &mut main_probe,
            )
            .expect("ler a Main RAM pelo runtime");
        assert_eq!(main_probe, [0x47, 0xA9]);

        assert_eq!(
            runtime.attach_platinum_guest_session(synthetic_arm9_guest_session()),
            Err(GameRuntimeError::PlatinumGuestSessionAlreadyAttached)
        );
        assert!(matches!(
            runtime.take_platinum_guest_session(),
            Err(GameRuntimeError::PlatinumGuestSessionDetachBeforeStop {
                actual: EnginePhase::LoadingGameData,
            })
        ));

        runtime
            .load_player_economy(0)
            .expect("preparar estado mínimo antes de Ready");
        runtime
            .transition_to(EnginePhase::Ready)
            .expect("runtime pronto");
        runtime
            .transition_to(EnginePhase::Running)
            .expect("iniciar sessão");
        runtime
            .transition_to(EnginePhase::Stopped)
            .expect("encerrar sessão");

        let retired = runtime
            .take_platinum_guest_session()
            .expect("sessão encerrada")
            .expect("devolver propriedade ARM9 no teardown");
        assert_eq!(
            retired.main_ram_backing_size(),
            arkeon_cartridge::PLATINUM_SDK_TS_MAIN_RAM_PHYSICAL_SIZE as usize
        );
    }

    unsafe extern "C" {
        fn Arkeon_SaveData_ClearProbe_SizeOf() -> usize;
        fn Arkeon_SaveData_LoadStateProbe(
            storage: *mut std::ffi::c_void,
            load_result: *mut i32,
            frontier_result: *mut i32,
            video_result: *mut i32,
        ) -> i32;
        fn Arkeon_SaveData_LoadStateProbe_LoadResultOk() -> i32;
        fn Arkeon_SaveData_LoadCheckFooterProbe(
            storage: *mut std::ffi::c_void,
            values: *mut u32,
        ) -> i32;
        fn Arkeon_SaveData_ClearProbe_GetPage(
            storage: *mut std::ffi::c_void,
            data_id: u32,
        ) -> *mut std::ffi::c_void;
        fn Arkeon_SaveData_ClearProbe_GetPageSize(
            storage: *const std::ffi::c_void,
            data_id: u32,
        ) -> u32;
        #[link_name = "Arkeon_SaveData_CardBackupTypeProbe"]
        fn original_savedata_card_backup_type_probe() -> i32;
        #[link_name = "Arkeon_SaveData_CardLoadProbe"]
        fn original_savedata_card_load_probe(
            address: u32,
            destination: *mut u8,
            length: u32,
        ) -> i32;
        #[link_name = "Arkeon_SaveData_CardSaveProbe"]
        fn original_savedata_card_save_probe(address: u32, source: *const u8, length: u32) -> i32;
        fn Arkeon_PCBoxes_Init_SizeOf() -> u32;
        fn Arkeon_PCBoxes_Init_Run(storage: *mut std::ffi::c_void);
        fn Arkeon_PCBoxes_StorageTextBankId() -> u32;
        fn Arkeon_PCBoxes_Init_Validate(
            storage: *const std::ffi::c_void,
            expected_names: *const [u16; 20],
        ) -> i32;
        fn Arkeon_Pokeplatinum_SeedRtcUnitGlobalsForTest(
            year: u32,
            month: u32,
            day: u32,
            week: u32,
            hour: u32,
            minute: u32,
            second: u32,
        );
        fn Arkeon_Underground_Init_SetVBlankCounter(value: u32) -> u32;
        fn MTRNG_SetSeed(seed: u32);
        #[link_name = "InitCRC16Table"]
        fn original_crc16_table_init(heap_id: u32);
        #[link_name = "CalcCRC16Checksum"]
        fn original_crc16_checksum_probe(data: *const u8, data_length: u32) -> u16;
    }

    #[test]
    #[allow(clippy::redundant_closure)] // C ABI exige closure Rust para FnOnce.
    fn original_savedata_state_load_reads_normal_and_boxes_from_a_valid_save() {
        const EXPECTED_COINS: u16 = 1_237;

        let _global_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        // SAFETY: this test owns all process-global Platinum services and no
        // game thread or C callback is executing while the old state is reset.
        unsafe { crate::platinum_machine_reset::reset_platinum_machine_globals() };

        let main_low = 0x0210_0000;
        let main_capacity = (PLATINUM_ARM9_MAIN_ARENA_HI - main_low) as usize;
        assert_eq!(
            Arkeon_ConfigurePlatinumMainArena(main_low, PLATINUM_ARM9_MAIN_ARENA_HI, 32),
            1,
            "configure Platinum's original Main Arena window"
        );
        let guest_ram = SharedMemoryBacking::try_new(main_capacity + 0x1000, 64)
            .expect("backing sintético da Main Arena");
        assert!(bind_platinum_main_arena_backing(
            guest_ram
                .subrange(0x1000, main_capacity)
                .expect("backing da Main Arena")
        ));
        OS_InitArena();
        assert_eq!(
            Arkeon_InitializePlatinumHeapSystem(0),
            1,
            "initialize the original Platinum heaps for SaveData_LoadCheck"
        );

        // InitSystem calls this original math_util.c routine after creating
        // HEAP_ID_SYSTEM. Establish the same prerequisite before SaveData C.
        unsafe { original_crc16_table_init(0) };
        let crc_vector = *b"123456789";
        assert_eq!(
            unsafe { original_crc16_checksum_probe(crc_vector.as_ptr(), crc_vector.len() as u32) },
            0x29B1,
            "Nitro CRC16/CCITT table must match the original 0xFFFF-seeded result"
        );

        let save_path = RuntimeSavePath::new();
        let mut synthetic_image =
            crate::save_data_session::tests::synthetic_save_image_with_uninitialized_misc(
                EXPECTED_COINS,
            );
        synthetic_image.resize(
            BackupFlashType::Flash4Mbit.capacity_bytes(),
            arkeon_ds_services::BACKUP_FLASH_ERASED_VALUE,
        );
        fs::write(&save_path.0, synthetic_image)
            .expect("write full-capacity synthetic retail-format Platinum save image");

        let mut runtime = GameRuntime::new();
        runtime
            .transition_to(EnginePhase::CartridgeValidated)
            .expect("validate cartridge");
        runtime
            .transition_to(EnginePhase::LoadingGameData)
            .expect("enter game-data loading");

        let mut guest = synthetic_arm9_guest_session();
        guest
            .memory_mut()
            .with_pxi_c_api(GuestMemoryDomain::Arm9, || crate::pxi_ffi::pxi_init());
        guest
            .memory_mut()
            .initialize_os_lock_pair_with_host_peer(32)
            .expect("complete the ARM9/ARM7 OS lock handshake");
        runtime
            .attach_platinum_guest_session(guest)
            .expect("attach ARM9 guest session");

        let backup = BackupFlashFileSession::open(&save_path.0, BackupFlashType::Flash4Mbit)
            .expect("open synthetic 4-Mbit CARD image");
        assert!(
            backup.has_persisted_image(),
            "the valid save fixture must be visible through CARD"
        );
        runtime
            .attach_platinum_backup_session(backup)
            .expect("attach synthetic save image");

        let storage_size = unsafe { Arkeon_SaveData_ClearProbe_SizeOf() };
        let mut storage = vec![0_u64; storage_size.div_ceil(std::mem::size_of::<u64>())];
        let (loaded, observed_result, frontier_result, video_result, footer_diagnostics) = runtime
            .with_platinum_save_bindings(|| {
                let mut load_result = -1;
                let mut frontier_result = -1;
                let mut video_result = -1;
                let mut footer_diagnostics = [0_u32; 22];
                // SaveData_Init identifies the physical chip before its first
                // LoadCheck. This probe calls the lower-level CARD reader
                // directly, so establish that same original precondition first.
                let backup_identified = unsafe { original_savedata_card_backup_type_probe() };
                assert_eq!(
                    backup_identified, 1,
                    "o CARD original deve identificar o chip antes da leitura dos footers"
                );
                // SAFETY: the fixture owns the exact SaveData-sized aligned
                // storage, initialized Platinum heap, guest lock pool and CARD.
                let diagnostics_ok = unsafe {
                    Arkeon_SaveData_LoadCheckFooterProbe(
                        storage.as_mut_ptr().cast::<std::ffi::c_void>(),
                        footer_diagnostics.as_mut_ptr(),
                    )
                };
                assert_eq!(diagnostics_ok, 1, "original C footer diagnostics must run");
                let loaded = unsafe {
                    Arkeon_SaveData_LoadStateProbe(
                        storage.as_mut_ptr().cast::<std::ffi::c_void>(),
                        &mut load_result,
                        &mut frontier_result,
                        &mut video_result,
                    )
                };
                (
                    loaded,
                    load_result,
                    frontier_result,
                    video_result,
                    footer_diagnostics,
                )
            })
            .expect("run original SaveData_LoadCheck/SaveDataState_Load with CARD bound");
        assert_eq!(
            footer_diagnostics[0..2],
            [1, 1],
            "original CARD reads must return both sector images"
        );
        for sector_index in 0..2 {
            for block_index in 0..2 {
                let base = 2 + sector_index * 10 + block_index * 5;
                assert_eq!(
                    footer_diagnostics[base], 1,
                    "original footer validation failed: diagnostics={footer_diagnostics:?}"
                );
                assert_eq!(
                    footer_diagnostics[base + 4],
                    0,
                    "original footer CRC mismatch: diagnostics={footer_diagnostics:?}"
                );
            }
        }
        assert_eq!(
            observed_result,
            unsafe { Arkeon_SaveData_LoadStateProbe_LoadResultOk() },
            "the original LoadCheck must select the coherent Normal/Boxes copies"
        );
        assert_eq!(
            loaded, 1,
            "the original SaveDataState_Load must read and validate both blocks"
        );
        assert_eq!(
            frontier_result,
            unsafe { Arkeon_SaveData_LoadStateProbe_LoadResultOk() },
            "the original Extra_LoadCheck must accept a MiscSaveBlock without initialized extras"
        );
        assert_eq!(
            video_result,
            unsafe { Arkeon_SaveData_LoadStateProbe_LoadResultOk() },
            "the original Extra_LoadCheck must leave video-save status healthy when no extras exist"
        );

        let storage_ptr = storage.as_mut_ptr().cast::<std::ffi::c_void>();
        let player_page = unsafe { Arkeon_SaveData_ClearProbe_GetPage(storage_ptr, 1) };
        let player_page_size =
            unsafe { Arkeon_SaveData_ClearProbe_GetPageSize(storage_ptr, 1) } as usize;
        assert!(
            !player_page.is_null(),
            "Player SaveTable page must be mapped"
        );
        let player_bytes =
            unsafe { std::slice::from_raw_parts_mut(player_page.cast::<u8>(), player_page_size) };
        assert_eq!(
            arkeon_pokeplatinum::PlayerSaveView::new(player_bytes)
                .expect("validate loaded PlayerSave ABI")
                .coin_balance(),
            EXPECTED_COINS,
            "the original block loader must restore the Player page from CARD"
        );

        let boxes_page = unsafe { Arkeon_SaveData_ClearProbe_GetPage(storage_ptr, 37) };
        let boxes_page_size =
            unsafe { Arkeon_SaveData_ClearProbe_GetPageSize(storage_ptr, 37) } as usize;
        assert!(
            !boxes_page.is_null(),
            "PC Boxes SaveTable page must be mapped"
        );
        assert!(boxes_page_size > 4);
        assert_eq!(
            unsafe { *boxes_page.cast::<u8>() },
            0x5A,
            "the original block loader must restore the Boxes block from CARD"
        );

        drop(storage);

        // The complete original SaveData_Init path must accept the same valid
        // image after its disposable LoadCheck preflight, load both main blocks
        // and the extras, and return an object owned by GameRuntime.
        let mut save_data = runtime
            .with_platinum_save_bindings(|| unsafe {
                arkeon_pokeplatinum::save_data_init::SaveDataInitSession::initialize_supported()
            })
            .expect("run original SaveData_Init with CARD and guest bindings")
            .expect("original SaveData_Init must accept the validated save image");
        let load_result_ok = unsafe { Arkeon_SaveData_LoadStateProbe_LoadResultOk() };
        assert_eq!(save_data.load_result(), load_result_ok);
        assert_eq!(save_data.frontier_load_result(), Some(load_result_ok));
        assert_eq!(save_data.video_load_result(), Some(load_result_ok));
        assert!(save_data.backup_exists());
        assert!(save_data.data_exists());
        assert!(!save_data.is_new_game_data());
        assert!(!save_data.full_save_required());

        let player_page = save_data.page_mut(1).expect("loaded Player SaveTable page");
        assert_eq!(
            arkeon_pokeplatinum::PlayerSaveView::new(player_page)
                .expect("validate SaveData_Init Player page")
                .coin_balance(),
            EXPECTED_COINS
        );
        let boxes_page = save_data.page_mut(37).expect("loaded Boxes SaveTable page");
        assert_eq!(boxes_page[0], 0x5A);

        runtime
            .attach_platinum_save_data(save_data)
            .expect("GameRuntime takes ownership of the valid original SaveData");
        assert!(runtime.has_platinum_save_data());
        runtime
            .with_platinum_save_data(|save| {
                assert!(
                    arkeon_pokeplatinum::savedata_session::is_current_thread_bound(),
                    "GameRuntime must bind the valid SaveData during C access"
                );
                assert!(save.data_exists());
            })
            .expect("bind the GameRuntime-owned valid SaveData");
        runtime
            .load_player_economy(0)
            .expect("prepare the minimum runtime state for orderly stop");
        runtime
            .transition_to(EnginePhase::Ready)
            .expect("make the valid-save runtime ready");
        runtime
            .transition_to(EnginePhase::Stopped)
            .expect("stop before releasing valid SaveData");
        assert!(
            runtime
                .release_platinum_save_data()
                .expect("release valid SaveData only after Stopped")
        );
        assert!(!runtime.has_platinum_save_data());

        // SAFETY: the SaveData owner has released its heap allocation and all
        // CARD calls/bindings have ended before machine-global teardown.
        unsafe { crate::platinum_machine_reset::reset_platinum_machine_globals() };
        drop(runtime);
        drop(guest_ram);
    }

    #[test]
    #[allow(clippy::redundant_closure)] // C ABI exige closure Rust para FnOnce.
    fn game_runtime_binds_its_arm9_lock_pool_and_backup_file_for_c_calls() {
        let mut runtime = GameRuntime::new();
        runtime
            .transition_to(EnginePhase::CartridgeValidated)
            .expect("validar cartucho");
        runtime
            .transition_to(EnginePhase::LoadingGameData)
            .expect("preparar dados");

        let mut guest = synthetic_arm9_guest_session();
        guest
            .memory_mut()
            .with_pxi_c_api(GuestMemoryDomain::Arm9, || crate::pxi_ffi::pxi_init());
        guest
            .memory_mut()
            .initialize_os_lock_pair_with_host_peer(32)
            .expect("concluir handshake OS_InitLock");
        runtime
            .attach_platinum_guest_session(guest)
            .expect("anexar memória ARM9");

        let save_path = RuntimeSavePath::new();
        let backup = BackupFlashFileSession::open(&save_path.0, BackupFlashType::Flash4Mbit)
            .expect("abrir backup flash");
        runtime
            .attach_platinum_backup_session(backup)
            .expect("anexar arquivo .sav");

        assert!(
            runtime
                .platinum_backup_session()
                .is_some_and(|session| !session.has_persisted_image())
        );
        assert!(!save_path.0.exists());

        runtime
            .with_platinum_save_bindings(|| {
                // SAFETY: the probe has no pointer arguments; both OS and CARD
                // bindings are active and the OS_InitLock handshake is complete.
                let original_backup_probe = unsafe { original_savedata_card_backup_type_probe() };
                assert_eq!(
                    original_backup_probe, 1,
                    "SaveData_CardBackupType original deve reconhecer o chip de 4 Mbit"
                );

                let lock_id = os_get_lock_id();
                assert_eq!(lock_id, 0x40);
                card_lock_backup(lock_id as u16);
                assert_eq!(card_identify_backup(CARD_BACKUP_TYPE_FLASH_4MBITS), 1);

                let payload = *b"PLATINUM";
                // SAFETY: the payload remains readable for this synchronous host
                // operation, and the selected 4-Mbit flash has a valid 8-byte range.
                unsafe {
                    card_write_and_verify_flash_async(
                        0x200,
                        payload.as_ptr().cast(),
                        payload.len() as u32,
                        None,
                        std::ptr::null_mut(),
                    );
                }
                assert_eq!(card_get_result_code(), CARD_RESULT_SUCCESS);
                card_unlock_backup(lock_id as u16);
                os_release_lock_id(lock_id as u16);

                let mut card_load_readback = [0_u8; 8];
                // SAFETY: the destination is writable for eight bytes. The
                // original C routine acquires/releases its own Nitro lock ID.
                let loaded = unsafe {
                    original_savedata_card_load_probe(
                        0x200,
                        card_load_readback.as_mut_ptr(),
                        card_load_readback.len() as u32,
                    )
                };
                assert_eq!(loaded, 1, "SaveData_CardLoad original deve ler o chip");
                assert_eq!(&card_load_readback, b"PLATINUM");
                assert_eq!(
                    os_get_lock_id(),
                    0x40,
                    "SaveData_CardLoad deve devolver seu lock ID ao pool"
                );
                os_release_lock_id(0x40);

                let original_save_payload = *b"ORIGINAL";
                // SAFETY: the C save routine reads eight bytes synchronously;
                // its CARD DMA callback is completed inline by this host backend.
                let saved = unsafe {
                    original_savedata_card_save_probe(
                        0x240,
                        original_save_payload.as_ptr(),
                        original_save_payload.len() as u32,
                    )
                };
                assert_eq!(saved, 1, "SaveData_CardSave original deve gravar");
                assert_eq!(
                    card_get_result_code(),
                    CARD_RESULT_SUCCESS,
                    "CARD_GetResultCode precisa sobreviver ao CARD_UnlockBackup"
                );
                assert_eq!(
                    os_get_lock_id(),
                    0x40,
                    "SaveData_CardSave_Main deve devolver seu lock ID ao pool"
                );
                os_release_lock_id(0x40);

                let mut original_save_readback = [0_u8; 8];
                // SAFETY: the destination is writable for eight bytes; the
                // original load function acquires and releases its own Nitro ID.
                let loaded_saved = unsafe {
                    original_savedata_card_load_probe(
                        0x240,
                        original_save_readback.as_mut_ptr(),
                        original_save_readback.len() as u32,
                    )
                };
                assert_eq!(loaded_saved, 1);
                assert_eq!(&original_save_readback, b"ORIGINAL");
            })
            .expect("executar C com bindings guest e CARD do mesmo runtime");

        assert!(
            runtime
                .platinum_backup_session()
                .is_some_and(BackupFlashFileSession::has_persisted_image)
        );
        let image = fs::read(&save_path.0).expect("persistir .sav pelo backend CARD");
        assert_eq!(image.len(), 512 * 1024);
        assert_eq!(&image[0x200..0x208], b"PLATINUM");

        assert!(matches!(
            runtime.take_platinum_backup_session(),
            Err(GameRuntimeError::PlatinumBackupSessionDetachBeforeStop {
                actual: EnginePhase::LoadingGameData
            })
        ));
        runtime
            .load_player_economy(0)
            .expect("preparar estado mínimo do jogador");
        runtime
            .transition_to(EnginePhase::Ready)
            .expect("runtime pronto");
        runtime
            .transition_to(EnginePhase::Running)
            .expect("iniciar sessão");
        runtime
            .transition_to(EnginePhase::Stopped)
            .expect("encerrar sessão");

        assert!(
            runtime
                .take_platinum_backup_session()
                .expect("retirar backup depois de Stopped")
                .is_some()
        );
        assert!(
            runtime
                .take_platinum_guest_session()
                .expect("retirar guest session depois de Stopped")
                .is_some()
        );
    }

    #[test]
    #[allow(clippy::redundant_closure)] // C ABI exige closure Rust para FnOnce.
    fn original_savedata_init_classifies_an_erased_backup_and_builds_a_new_game() {
        use crate::platinum_machine_reset::reset_platinum_machine_globals;

        const BOX_COUNT: usize = 18;
        const BOX_NAME_LENGTH: usize = 20;
        const CHAR_EOS: u16 = 0xFFFF;
        const HEAP_ID_SAVE: u32 = 1;
        const HEAP_ID_APPLICATION: u32 = 3;

        let _global_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        // SAFETY: the lock serializes the process-global Platinum heaps,
        // allocator cursors, IRQ state and thread-local native services.
        unsafe { reset_platinum_machine_globals() };

        let main_low = 0x0210_0000;
        let main_capacity = (PLATINUM_ARM9_MAIN_ARENA_HI - main_low) as usize;
        assert_eq!(
            Arkeon_ConfigurePlatinumMainArena(main_low, PLATINUM_ARM9_MAIN_ARENA_HI, 32,),
            1,
            "configure Platinum's original Main Arena window"
        );
        let guest_ram = SharedMemoryBacking::try_new(main_capacity + 0x1000, 64)
            .expect("backing sintético da Main Arena");
        assert!(bind_platinum_main_arena_backing(
            guest_ram
                .subrange(0x1000, main_capacity)
                .expect("backing da Main Arena")
        ));
        OS_InitArena();
        assert_eq!(
            Arkeon_InitializePlatinumHeapSystem(0),
            1,
            "initialize Platinum's four original root heaps, including SAVE/APPLICATION"
        );

        let text_bank_id = unsafe { Arkeon_PCBoxes_StorageTextBankId() } as usize;
        assert_eq!(text_bank_id, 18, "pinned Platinum message-bank order");
        let mut expected_names = [[0_u16; BOX_NAME_LENGTH]; BOX_COUNT];
        let mut bank_entries = vec![vec![CHAR_EOS]; 24];
        for box_id in 0..BOX_COUNT {
            let label = format!("BOX {}", box_id + 1);
            let mut encoded = Vec::with_capacity(label.len() + 1);
            for (index, byte) in label.bytes().enumerate() {
                let value = u16::from(byte);
                expected_names[box_id][index] = value;
                encoded.push(value);
            }
            expected_names[box_id][label.len()] = CHAR_EOS;
            encoded.push(CHAR_EOS);
            bank_entries[6 + box_id] = encoded;
        }
        let message_bank = synthetic_message_bank_with_entries(&bank_entries);
        let narc_members: Vec<Vec<u8>> = (0..=text_bank_id).map(|_| message_bank.clone()).collect();
        let narc_member_refs: Vec<&[u8]> = narc_members.iter().map(Vec::as_slice).collect();
        let message_narc = synthetic_narc(&narc_member_refs);
        let mut reader = Cursor::new(synthetic_rom_with_message_narc(&message_narc));
        let mut nitro_fs =
            NitroFsRuntime::new(&mut reader).expect("NitroFS sintético com NARC de mensagens");
        let _nitro_fs_binding = bind_nitro_fs_api(&mut nitro_fs);
        fs_init(1);
        let fs_failures_before = nitro_fs_api_thread_failure_count();

        let save_free_before = HeapExp_FndGetTotalFreeSize(HEAP_ID_SAVE);
        let application_free_before = HeapExp_FndGetTotalFreeSize(HEAP_ID_APPLICATION);

        let mut runtime = GameRuntime::new();
        runtime
            .transition_to(EnginePhase::CartridgeValidated)
            .expect("validate Platinum cartridge");
        runtime
            .transition_to(EnginePhase::LoadingGameData)
            .expect("enter game-data loading");

        let mut guest = synthetic_arm9_guest_session();
        guest
            .memory_mut()
            .with_pxi_c_api(GuestMemoryDomain::Arm9, || crate::pxi_ffi::pxi_init());
        guest
            .memory_mut()
            .initialize_os_lock_pair_with_host_peer(32)
            .expect("complete the original ARM9/ARM7 OS lock handshake");
        runtime
            .attach_platinum_guest_session(guest)
            .expect("attach guest ARM9 session");

        let save_path = RuntimeSavePath::new();
        let backup = BackupFlashFileSession::open(&save_path.0, BackupFlashType::Flash4Mbit)
            .expect("open erased 4-Mbit backup flash");
        assert!(!backup.has_persisted_image());
        runtime
            .attach_platinum_backup_session(backup)
            .expect("attach erased backup image");

        let _dwc_binding = DwcUserDataThreadBinding::bind(0x12345_6789ab, 0x1020_3040)
            .expect("bind the deterministic local offline DWC identity");
        // SAFETY: RTC/RNG globals are seeded before running the synchronous
        // original SaveData initialization and all 38 original page initFuncs.
        unsafe {
            Arkeon_Pokeplatinum_SeedRtcUnitGlobalsForTest(26, 12, 7, 2, 12, 34, 56);
            MTRNG_SetSeed(5489);
            Arkeon_Underground_Init_SetVBlankCounter(0x42);
        }

        let (observed_load_result, empty_result, save_data) = runtime
            .with_platinum_save_bindings(|| {
                // The original SaveTable_Clear dispatches PCBoxes_Init through
                // this thread-local callback while NitroFS and Platinum heaps
                // remain active.
                // SAFETY: Arkeon_PCBoxes_Init_Run is the original upstream C
                // initializer wrapper, and this thread owns its host services.
                let _pc_boxes_binding =
                    unsafe { PcBoxesInitThreadBinding::bind(Arkeon_PCBoxes_Init_Run) };

                // SAFETY: the test has initialized Platinum heaps, guest OS/CARD,
                // RTC/RNG, NitroFS, DWC identity and the original PCBoxes callback.
                let mut save_data = unsafe {
                    SaveDataInitEmptySession::initialize_empty()
                        .expect("original SaveData_Init must accept the erased backup")
                };
                let observed_load_result = save_data.load_result();
                let empty_result = observed_load_result;
                assert!(
                    save_data.backup_exists(),
                    "SaveData_Init must preserve physical 4-Mbit backup presence"
                );
                assert!(
                    !save_data.data_exists(),
                    "an erased chip has no persisted save data"
                );
                assert!(
                    save_data.is_new_game_data(),
                    "the original SaveData_Clear must mark the new game"
                );
                assert!(
                    save_data.full_save_required(),
                    "the original SaveData_Clear must require a full save"
                );

                for data_id in 0..38 {
                    let size = save_data.page_size(data_id).unwrap_or_default();
                    assert!(
                        size >= 4,
                        "SaveTable page {data_id} must have a measured size"
                    );
                    assert!(
                        save_data.page_mut(data_id).is_some(),
                        "SaveTable page {data_id} must be mapped inside SaveDataBody"
                    );
                }

                let wifi_page = save_data.page_mut(29).expect("WiFiList SaveTable page");
                assert!(
                    arkeon_pokeplatinum::dwc_user_data::validate_user_data(wifi_page),
                    "WiFiList_Init must persist a valid local Nitro-DWC CRC32 record"
                );

                let pc_boxes_raw_size = unsafe { Arkeon_PCBoxes_Init_SizeOf() } as usize;
                let pc_boxes_page_size = pc_boxes_raw_size + 4 - (pc_boxes_raw_size % 4) + 4;
                assert_eq!(
                    save_data.page_size(37),
                    Some(pc_boxes_page_size),
                    "PCBoxes page size must follow SaveTableEntry_BodySize's original alignment"
                );
                let pc_boxes_page = save_data.page_mut(37).expect("PCBoxes SaveTable page");
                assert_eq!(
                    unsafe {
                        Arkeon_PCBoxes_Init_Validate(
                            pc_boxes_page.as_ptr().cast(),
                            expected_names.as_ptr(),
                        )
                    },
                    1,
                    "the actual SaveData_Init chain must initialize all PC boxes with original data"
                );

                (observed_load_result, empty_result, save_data)
            })
            .expect("run original CARD operations under the guest runtime bindings");

        assert_eq!(observed_load_result, empty_result);
        runtime
            .attach_platinum_save_data(save_data)
            .expect("GameRuntime must take ownership of the original SaveData heap object");
        assert!(runtime.has_platinum_save_data());
        assert_eq!(
            runtime.release_platinum_save_data(),
            Err(GameRuntimeError::PlatinumSaveDataDetachBeforeStop {
                actual: EnginePhase::LoadingGameData,
            }),
            "SaveData cannot be released while C services may still reference it"
        );
        assert!(runtime.has_platinum_save_data());
        runtime
            .with_platinum_save_bindings(|| {
                assert!(
                    arkeon_pokeplatinum::savedata_session::is_current_thread_bound(),
                    "GameRuntime must bind its owned SaveData while invoking original C"
                );
            })
            .expect("bind the GameRuntime-owned SaveData to the C thread");
        assert_eq!(nitro_fs_api_thread_failure_count(), fs_failures_before);
        drop(_nitro_fs_binding);
        assert_eq!(
            nitro_fs.files().open_file_count(),
            0,
            "PCBoxes_Init must close its on-demand message NARC"
        );
        assert!(
            HeapExp_FndGetTotalFreeSize(HEAP_ID_SAVE) < save_free_before,
            "GameRuntime must retain the SaveData allocation in Platinum's SAVE heap"
        );
        assert_eq!(
            HeapExp_FndGetTotalFreeSize(HEAP_ID_APPLICATION),
            application_free_before,
            "SaveData_LoadCheck must release both temporary sector buffers"
        );
        assert!(
            !save_path.0.exists(),
            "reading an erased backup must not create or persist a .sav file"
        );

        // The owner releases its SaveData allocation before the machine globals
        // and Platinum heaps are reset.
        runtime
            .load_player_economy(0)
            .expect("prepare the minimum runtime state for orderly stop");
        runtime
            .transition_to(EnginePhase::Ready)
            .expect("make the prepared runtime ready");
        runtime
            .transition_to(EnginePhase::Stopped)
            .expect("stop before releasing SaveData");
        assert!(
            runtime
                .release_platinum_save_data()
                .expect("SaveData release requires Stopped"),
            "GameRuntime must release its owned SaveData"
        );
        assert!(!runtime.has_platinum_save_data());
        assert_eq!(
            HeapExp_FndGetTotalFreeSize(HEAP_ID_SAVE),
            save_free_before,
            "the SaveData allocation must be returned to Platinum's SAVE heap"
        );

        drop(_dwc_binding);
        // SAFETY: all scoped SaveData, NitroFS, DWC and PCBoxes bindings have ended;
        // the owned SaveData has returned its allocation before the machine reset.
        unsafe { reset_platinum_machine_globals() };
        drop(guest_ram);
    }

    #[test]
    fn installs_main_ram_and_dtcm_as_separate_guest_backings() {
        let main_ram_size = (arkeon_ds_services::PLATINUM_ARM9_MAIN_RAM_END
            - arkeon_ds_services::PLATINUM_ARM9_MAIN_RAM_BASE) as usize;
        let dtcm_size = PLATINUM_SDK_TS_DTCM_SIZE as usize;
        let main_ram_backing = vec![0x33; main_ram_size];
        let dtcm_backing = vec![0x5A; dtcm_size];
        let mut session = new_platinum_arm9_guest_memory_session();

        let backings = install_arm9_memory_backings(&mut session, &main_ram_backing, &dtcm_backing)
            .expect("instalar imagem Main RAM e DTCM antes de OS_Init");

        let mut main_first = [0xFF; 4];
        session
            .read(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(arkeon_ds_services::PLATINUM_ARM9_MAIN_RAM_BASE),
                &mut main_first,
            )
            .expect("ler bytes da imagem ARM9 em Main RAM");
        assert_eq!(main_first, [0x33; 4]);

        let mut dtcm_first = [0; 4];
        session
            .read(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(PLATINUM_SDK_TS_DTCM_BASE),
                &mut dtcm_first,
            )
            .expect("ler DTCM autoload");
        assert_eq!(dtcm_first, [0x5A; 4]);
        assert_ne!(backings.main_ram_region(), backings.dtcm_region());
    }

    #[test]
    fn failed_dtcm_install_rolls_back_the_main_ram_region() {
        let main_ram_size = (arkeon_ds_services::PLATINUM_ARM9_MAIN_RAM_END
            - arkeon_ds_services::PLATINUM_ARM9_MAIN_RAM_BASE) as usize;
        let dtcm_size = PLATINUM_SDK_TS_DTCM_SIZE as usize;
        let mut session = GuestMemorySession::new(main_ram_size + dtcm_size + 0x100, main_ram_size);
        let dtcm_address = GuestAddress::new(PLATINUM_SDK_TS_DTCM_BASE + 0x100);
        session
            .allocate_region(GuestMemoryDomain::Arm9, dtcm_address, 0x100)
            .expect("mapear uma região DTCM preexistente");
        session
            .write(GuestMemoryDomain::Arm9, dtcm_address, &[0xCA; 0x100])
            .expect("marcar os bytes da região DTCM original");

        let main_ram_backing = vec![0x33; main_ram_size];
        let collision_backing = vec![0x55; dtcm_size];
        assert!(matches!(
            install_arm9_memory_backings(&mut session, &main_ram_backing, &collision_backing),
            Err(PlatinumMainArenaPreparationError::GuestMemory(
                GuestMemoryError::OverlappingRegions { .. }
            ))
        ));

        let mut main_ram_probe = [0xFF; 1];
        assert!(matches!(
            session.read(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(arkeon_ds_services::PLATINUM_ARM9_MAIN_RAM_BASE),
                &mut main_ram_probe
            ),
            Err(GuestMemoryError::UnmappedRange { .. })
        ));

        let mut dtcm_probe = [0; 1];
        session
            .read(GuestMemoryDomain::Arm9, dtcm_address, &mut dtcm_probe)
            .expect("preservar DTCM preexistente após rollback");
        assert_eq!(dtcm_probe, [0xCA]);
    }

    #[test]
    fn invalid_main_ram_backing_is_rejected_before_reserving_the_region() {
        let main_ram_size = (arkeon_ds_services::PLATINUM_ARM9_MAIN_RAM_END
            - arkeon_ds_services::PLATINUM_ARM9_MAIN_RAM_BASE) as usize;
        let dtcm_size = PLATINUM_SDK_TS_DTCM_SIZE as usize;
        let mut session = GuestMemorySession::new(main_ram_size + dtcm_size, main_ram_size);
        let invalid_main_backing = vec![0x11; main_ram_size - 1];
        let dtcm_backing = vec![0x55; dtcm_size];

        assert!(matches!(
            install_arm9_memory_backings(&mut session, &invalid_main_backing, &dtcm_backing),
            Err(PlatinumMainArenaPreparationError::InvalidMainMemoryBackingLength {
                expected,
                actual
            }) if expected == main_ram_size && actual == main_ram_size - 1
        ));

        let mut main_ram_probe = [0xFF; 1];
        assert!(matches!(
            session.read(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(arkeon_ds_services::PLATINUM_ARM9_MAIN_RAM_BASE),
                &mut main_ram_probe
            ),
            Err(GuestMemoryError::UnmappedRange { .. })
        ));
    }

    #[test]
    fn invalid_dtcm_backing_does_not_leave_main_ram_mapped() {
        let main_ram_size = (arkeon_ds_services::PLATINUM_ARM9_MAIN_RAM_END
            - arkeon_ds_services::PLATINUM_ARM9_MAIN_RAM_BASE) as usize;
        let dtcm_size = PLATINUM_SDK_TS_DTCM_SIZE as usize;
        let mut session = GuestMemorySession::new(main_ram_size, main_ram_size);

        let main_ram_backing = vec![0x33; main_ram_size];
        let invalid_backing = vec![0x11; dtcm_size - 1];
        assert!(matches!(
            install_arm9_memory_backings(&mut session, &main_ram_backing, &invalid_backing),
            Err(PlatinumMainArenaPreparationError::InvalidDtcMemoryBackingLength {
                expected,
                actual
            }) if expected == dtcm_size && actual == dtcm_size - 1
        ));

        let mut main_ram_probe = [0xFF; 1];
        assert!(matches!(
            session.read(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(arkeon_ds_services::PLATINUM_ARM9_MAIN_RAM_BASE),
                &mut main_ram_probe
            ),
            Err(GuestMemoryError::UnmappedRange { .. })
        ));
    }
    #[test]
    fn original_platinum_system_prefix_matches_the_rust_host_abi() {
        let init_system = arkeon_pokeplatinum::system_abi::init_system_entry_address();
        let system = arkeon_pokeplatinum::system_abi::system_address();
        assert_ne!(
            init_system, 0,
            "InitSystem must be linked from pinned Platinum"
        );
        assert!(
            !system.is_null(),
            "gSystem must be the original Platinum global"
        );

        let upstream = arkeon_pokeplatinum::system_abi::system_prefix_layout();
        let rust = PlatinumSystemTaskManagerPrefixWire::abi_layout();
        assert!(
            upstream[0] >= rust[0],
            "System must contain the task-manager prefix"
        );
        assert_eq!(
            upstream[1], rust[1],
            "System and prefix alignment must match"
        );
        assert_eq!(
            &upstream[2..],
            &rust[2..],
            "the real upstream System prefix must match the host task-manager ABI"
        );
    }

    fn synthetic_platinum_nitro_fs() -> crate::platinum_system_session::PlatinumNitroFsRuntime {
        let reader: crate::platinum_system_session::PlatinumCartridgeReader = Box::new(
            std::io::Cursor::new(crate::nitro_fs_runtime::tests::synthetic_rom()),
        );
        crate::nitro_fs_runtime::NitroFsRuntime::new_owned(
            reader,
            std::sync::Arc::new(crate::nitro_fs_archive_registry::FsArchiveTokenRegistry::new()),
            crate::data_vfs::DataVfs::empty(),
        )
        .expect("NitroFS sintético")
    }

    #[test]
    fn game_runtime_owns_nitro_fs_and_guards_the_original_init_system() {
        use crate::platinum_system_session::PlatinumSystemBootState;

        let mut runtime = GameRuntime::new();
        assert_eq!(
            runtime.attach_platinum_nitro_fs(synthetic_platinum_nitro_fs()),
            Err(GameRuntimeError::PlatinumNitroFsAttachOutsideLoadingPhase {
                actual: EnginePhase::AwaitingCartridge,
            })
        );
        assert_eq!(
            runtime.run_platinum_init_system().err(),
            Some(GameRuntimeError::PlatinumSystemBootOutsideLoadingPhase {
                actual: EnginePhase::AwaitingCartridge,
            })
        );

        runtime
            .transition_to(EnginePhase::CartridgeValidated)
            .expect("validar cartucho");
        runtime
            .transition_to(EnginePhase::LoadingGameData)
            .expect("preparar dados");

        // FS_Init pertence ao InitSystem original: um NitroFS já inicializado é recusado.
        let initialized = synthetic_platinum_nitro_fs();
        initialized.init(0).expect("FS_Init fora do jogo");
        assert_eq!(
            runtime.attach_platinum_nitro_fs(initialized),
            Err(GameRuntimeError::PlatinumNitroFsAlreadyInitialized)
        );

        // Sem sessão ARM9 nem NitroFS, o boot recusa antes de qualquer chamada C.
        assert_eq!(
            runtime.run_platinum_init_system().err(),
            Some(GameRuntimeError::PlatinumGuestSessionMissing)
        );
        runtime
            .attach_platinum_guest_session(synthetic_arm9_guest_session())
            .expect("anexar sessão ARM9");
        assert_eq!(
            runtime.run_platinum_init_system().err(),
            Some(GameRuntimeError::PlatinumNitroFsMissing)
        );
        assert_eq!(
            runtime.platinum_system_boot_state(),
            &PlatinumSystemBootState::NotStarted,
            "recusas de pré-condição não podem marcar a sessão como falha"
        );

        runtime
            .attach_platinum_nitro_fs(synthetic_platinum_nitro_fs())
            .expect("anexar NitroFS");
        assert_eq!(
            runtime.attach_platinum_nitro_fs(synthetic_platinum_nitro_fs()),
            Err(GameRuntimeError::PlatinumNitroFsAlreadyAttached)
        );
        assert!(
            runtime
                .platinum_nitro_fs()
                .is_some_and(|nitro_fs| !nitro_fs.is_initialized())
        );

        // Sem InitSystem concluído, nenhuma chamada C recebe as bindings de jogo.
        let mut called = false;
        assert_eq!(
            runtime.with_platinum_system_bindings(|| called = true),
            Err(GameRuntimeError::PlatinumSystemNotBooted)
        );
        assert!(!called);
        assert!(runtime.platinum_system_boot_report().is_none());

        // O NitroFS permanece com o runtime até Stopped.
        assert_eq!(
            runtime.take_platinum_nitro_fs().err(),
            Some(GameRuntimeError::PlatinumNitroFsDetachBeforeStop {
                actual: EnginePhase::LoadingGameData,
            })
        );
        runtime
            .load_player_economy(0)
            .expect("estado econômico mínimo");
        runtime
            .transition_to(EnginePhase::Ready)
            .expect("sessão pronta");
        assert_eq!(
            runtime.with_platinum_system_bindings(|| ()),
            Err(GameRuntimeError::PlatinumSystemNotBooted)
        );
        assert_eq!(
            runtime.run_platinum_init_system().err(),
            Some(GameRuntimeError::PlatinumSystemBootOutsideLoadingPhase {
                actual: EnginePhase::Ready,
            })
        );
        runtime
            .transition_to(EnginePhase::Running)
            .expect("executar");
        runtime
            .transition_to(EnginePhase::Stopped)
            .expect("encerrar sessão");
        assert_eq!(
            runtime.with_platinum_system_bindings(|| ()),
            Err(GameRuntimeError::PlatinumSystemBindingsOutsideActivePhase {
                actual: EnginePhase::Stopped,
            })
        );
        let nitro_fs = runtime
            .take_platinum_nitro_fs()
            .expect("retirar após Stopped")
            .expect("NitroFS retido até o teardown");
        assert!(!nitro_fs.is_initialized());
        assert!(runtime.platinum_nitro_fs().is_none());
        let _ = runtime.take_platinum_guest_session();
    }

    #[test]
    fn game_runtime_machine_reset_releases_the_session_only_after_stop() {
        use crate::platinum_system_session::PlatinumSystemBootState;

        let _guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let mut runtime = GameRuntime::new();
        runtime
            .transition_to(EnginePhase::CartridgeValidated)
            .expect("validar cartucho");
        runtime
            .transition_to(EnginePhase::LoadingGameData)
            .expect("preparar dados");
        runtime
            .attach_platinum_guest_session(synthetic_arm9_guest_session())
            .expect("anexar sessão ARM9");
        runtime
            .attach_platinum_nitro_fs(synthetic_platinum_nitro_fs())
            .expect("anexar NitroFS");

        assert_eq!(
            runtime.reset_platinum_machine().err(),
            Some(GameRuntimeError::PlatinumMachineResetBeforeStop {
                actual: EnginePhase::LoadingGameData,
            })
        );
        assert!(
            runtime.platinum_nitro_fs().is_some(),
            "recusa não libera nada"
        );

        runtime
            .load_player_economy(0)
            .expect("estado econômico mínimo");
        runtime
            .transition_to(EnginePhase::Ready)
            .expect("sessão pronta");
        runtime
            .transition_to(EnginePhase::Stopped)
            .expect("encerrar sessão");
        let report = runtime.reset_platinum_machine().expect("reset de máquina");
        assert_eq!(
            report.previous_boot_state,
            PlatinumSystemBootState::NotStarted
        );
        assert!(report.released_guest_session);
        assert!(report.released_nitro_fs);
        assert!(!report.released_backup_session);
        assert_eq!(
            runtime.platinum_system_boot_state(),
            &PlatinumSystemBootState::NotStarted
        );
        assert!(runtime.take_platinum_guest_session().unwrap().is_none());
        assert!(runtime.take_platinum_nitro_fs().unwrap().is_none());

        // Power-on: nenhum estado de boot sobrevive para a próxima sessão.
        assert_eq!(
            arkeon_pokeplatinum::system_abi::system_task_manager_addresses(),
            [0; 4]
        );
        assert_eq!(
            arkeon_ds_services::platinum_heap_ffi::Arkeon_PlatinumHeapIsInitialized(),
            0
        );
        assert_eq!(crate::os_tick_ffi::OS_IsTickAvailable(), 0);

        // Um runtime novo pode preparar outra sessão no mesmo processo.
        let mut next = GameRuntime::new();
        next.transition_to(EnginePhase::CartridgeValidated).unwrap();
        next.transition_to(EnginePhase::LoadingGameData).unwrap();
        next.attach_platinum_guest_session(synthetic_arm9_guest_session())
            .expect("nova sessão ARM9 após o reset");
        next.attach_platinum_nitro_fs(synthetic_platinum_nitro_fs())
            .expect("novo NitroFS após o reset");
        next.load_player_economy(0).unwrap();
        next.transition_to(EnginePhase::Ready).unwrap();
        next.transition_to(EnginePhase::Stopped).unwrap();
        next.reset_platinum_machine().expect("reset da nova sessão");
    }

    #[test]
    fn configured_host_rtc_is_installed_in_the_guest_pxi_before_init_system() {
        let mut runtime = GameRuntime::new();
        runtime
            .transition_to(EnginePhase::CartridgeValidated)
            .expect("cartucho validado");
        runtime
            .transition_to(EnginePhase::LoadingGameData)
            .expect("preparação de dados");

        runtime
            .configure_host_rtc(-180)
            .expect("configurar UTC-03:00 antes do attach");
        runtime
            .attach_platinum_guest_session(synthetic_arm9_guest_session())
            .expect("anexar sessão guest");

        let service = runtime
            .platinum_guest_session()
            .expect("sessão ARM9 anexada")
            .memory()
            .pxi_receive_service();
        assert!(
            service.has_rtc_device(),
            "o PXI guest deve receber o relógio local antes de PXI_InitFifo"
        );

        // Mudanças de fuso posteriores ao attach também precisam chegar ao
        // dispositivo PXI que InitSystem e InitRTC realmente consultam.
        runtime
            .configure_host_rtc(-240)
            .expect("atualizar UTC-04:00 na sessão ativa");
        assert!(service.has_rtc_device());
    }
}
