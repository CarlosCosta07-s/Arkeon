//! Execução do InitSystem original de Pokémon Platinum no host.
//!
//! Este runner mantém o backing ARM9, o NitroFS do cartucho e os bindings FFI
//! vinculados durante toda a chamada C original; ao retornar, inspeciona o
//! estado que o próprio código upstream escreveu em gSystem.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::io::{Read, Seek};

use crate::PlatinumArm9GuestSession;
use crate::nitro_fs_ffi::{bind_nitro_fs_api, nitro_fs_api_failure_count};
use crate::nitro_fs_runtime::NitroFsRuntime;
use crate::platinum_boot_ffi::{
    bind_platinum_boot_api, card_is_initialized, fx_is_initialized,
    platinum_boot_api_failure_count, platinum_os_init_missing_stage_mask, pm_is_initialized,
    reset_platinum_boot_api_state_for_session,
};
use crate::platinum_gx_ffi::{
    gx_api_failure_count, gx_is_initialized, reset_platinum_gx_api_state_for_session,
};
use arkeon_ds_services::HostRtcClock;

/// Erros observados ao executar o InitSystem original de Platinum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatinumInitSystemError {
    /// A função original InitSystem não foi incluída no objeto host.
    EntryPointNotLinked,
    /// O runtime ou suas tabelas já foram inicializados nesta sessão.
    NitroFsAlreadyInitialized,
    /// Os heaps globais de Platinum já foram inicializados.
    PlatinumHeapAlreadyInitialized,
    /// gSystem já contém um ou mais task managers.
    SystemAlreadyInitialized,
    /// Um serviço exigido por OS_Init falhou.
    OsServicesFailed {
        /// Quantidade de falhas registradas pelos serviços OS/Nitro.
        failures: u64,
        /// Máscara de etapas Reset/CTRDG/CARD/PM ainda pendentes.
        missing_stage_mask: u32,
    },
    /// FX_Init não registrou a inicialização da aritmética fixa.
    FxNotInitialized,
    /// GX_Init não registrou a inicialização dos registradores de display.
    GxNotInitialized,
    /// Uma ou mais chamadas do adaptador GX falharam.
    GxServiceFailures(u32),
    /// FS_Init não inicializou o runtime NitroFS.
    NitroFsNotInitialized,
    /// FS_LoadTable não publicou FAT/FNT na memória fornecida por Platinum.
    NitroFsTablesNotLoaded,
    /// Uma ou mais operações da ABI NitroFS falharam.
    NitroFsApiFailures(u64),
    /// Heap_InitSystem não inicializou os heaps originais de Platinum.
    PlatinumHeapNotInitialized,
    /// Uma ou mais operações de heap durante InitSystem falharam.
    PlatinumHeapApiFailures(u64),
    /// Um ou mais dos quatro task managers não foram criados em gSystem.
    SystemTaskManagersMissing([bool; 4]),
}

impl Display for PlatinumInitSystemError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::EntryPointNotLinked => formatter.write_str("InitSystem original não está ligado"),
            Self::NitroFsAlreadyInitialized => {
                formatter.write_str("o NitroFS já foi inicializado nesta sessão")
            }
            Self::PlatinumHeapAlreadyInitialized => {
                formatter.write_str("os heaps Platinum já foram inicializados")
            }
            Self::SystemAlreadyInitialized => {
                formatter.write_str("gSystem já contém task managers")
            }
            Self::OsServicesFailed {
                failures,
                missing_stage_mask,
            } => write!(
                formatter,
                "OS_Init registrou {failures} falhas; etapas pendentes={missing_stage_mask:#06b}"
            ),
            Self::FxNotInitialized => formatter.write_str("FX_Init não concluiu"),
            Self::GxNotInitialized => formatter.write_str("GX_Init não concluiu"),
            Self::GxServiceFailures(count) => {
                write!(formatter, "serviços GX registraram {count} falhas")
            }
            Self::NitroFsNotInitialized => formatter.write_str("FS_Init não concluiu"),
            Self::NitroFsTablesNotLoaded => {
                formatter.write_str("FS_LoadTable não carregou FAT/FNT")
            }
            Self::NitroFsApiFailures(count) => {
                write!(formatter, "ABI NitroFS registrou {count} falhas")
            }
            Self::PlatinumHeapNotInitialized => {
                formatter.write_str("Heap_InitSystem não inicializou os heaps Platinum")
            }
            Self::PlatinumHeapApiFailures(count) => {
                write!(
                    formatter,
                    "serviços de heap Platinum registraram {count} falhas"
                )
            }
            Self::SystemTaskManagersMissing(missing) => {
                write!(
                    formatter,
                    "task managers ausentes (main/vblank/post/print): {missing:?}"
                )
            }
        }
    }
}

impl Error for PlatinumInitSystemError {}

/// Resultado da execução real de pret/pokeplatinum/src/system.c::InitSystem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatinumInitSystemReport {
    /// Endereço host da função original InitSystem ligada no objeto C.
    pub init_system_entry_address: usize,
    /// Endereço host do objeto global gSystem original de Platinum.
    pub system_address: usize,
    /// Endereços host dos task managers main, VBlank, post-VBlank e print.
    pub task_manager_addresses: [usize; 4],
    /// Tamanho total requerido para as cópias de FAT e FNT alinhadas.
    pub nitro_fs_table_size: u32,
    /// Tamanho em bytes da tabela FAT original.
    pub fat_size: usize,
    /// Tamanho em bytes da tabela FNT original.
    pub fnt_size: usize,
    /// Confirma que Heap_InitSystem terminou sem erros registrados.
    pub platinum_heap_initialized: bool,
    /// Estados dos task managers main, VBlank, post-VBlank e print.
    pub system_task_managers_initialized: [bool; 4],
    /// Confirma que GX_Init terminou sem erros registrados.
    pub gx_initialized: bool,
}

/// Executa a rotina upstream InitSystem uma única vez para esta sessão.
///
/// O chamador deve criar PlatinumArm9GuestSession a partir da imagem ARM9 e
/// NitroFsRuntime com outro leitor para o mesmo cartucho. O NitroFS deve estar
/// não inicializado: FS_Init e FS_LoadTable serão chamados pelo código original.
///
/// Se houver falha depois da chamada C, descarte a sessão; não tente repetir
/// InitSystem sobre heaps ou gSystem parcialmente inicializados.
#[allow(unsafe_code)]
pub fn run_platinum_init_system<R>(
    session: &mut PlatinumArm9GuestSession,
    nitro_fs: &mut NitroFsRuntime<'_, R>,
) -> Result<PlatinumInitSystemReport, PlatinumInitSystemError>
where
    R: Read + Seek + Send + 'static,
{
    if nitro_fs.is_initialized() || nitro_fs.loaded_tables().is_some() {
        return Err(PlatinumInitSystemError::NitroFsAlreadyInitialized);
    }
    if arkeon_ds_services::platinum_heap_ffi::Arkeon_PlatinumHeapIsInitialized() != 0 {
        return Err(PlatinumInitSystemError::PlatinumHeapAlreadyInitialized);
    }

    let entry = arkeon_pokeplatinum::system_abi::init_system_entry_address();
    if entry == 0 {
        return Err(PlatinumInitSystemError::EntryPointNotLinked);
    }

    let existing_managers = arkeon_pokeplatinum::system_abi::system_task_manager_addresses();
    if existing_managers.iter().any(|address| *address != 0) {
        return Err(PlatinumInitSystemError::SystemAlreadyInitialized);
    }

    // PXI_InitFifo registra o responder RTC somente quando o relógio
    // da sessão já está configurado. Um front-end pode definir seu offset
    // local antes deste runner; na ausência de configuração usamos UTC.
    let rtc_service = session.memory_mut().pxi_receive_service();
    if !rtc_service.has_rtc_device() {
        let host_clock = HostRtcClock::new(0).expect("offset UTC é válido");
        rtc_service.configure_rtc_clock(host_clock);
    }

    let fs_failures_before = nitro_fs_api_failure_count();
    let heap_failures_before =
        arkeon_ds_services::platinum_heap_ffi::Arkeon_PlatinumHeapErrorCount();

    arkeon_pokeplatinum::system_abi::set_system_task_manager_bind_callback(
        arkeon_ds_services::sys_task_ffi::Arkeon_BindPlatinumSystemTaskManagers,
    );

    reset_platinum_boot_api_state_for_session();
    reset_platinum_gx_api_state_for_session();

    {
        let _boot_binding = bind_platinum_boot_api(session.memory_mut());
        let _nitro_fs_binding = bind_nitro_fs_api(nitro_fs);

        // SAFETY: the address comes from the same host-linked C object; InitSystem
        // has C ABI and no arguments. Both guest-memory and NitroFS guards outlive
        // the synchronous call and all C services reached from it.
        let init_system: unsafe extern "C" fn() = unsafe { core::mem::transmute(entry) };
        unsafe { init_system() };
    }

    let os_failures = platinum_boot_api_failure_count();
    let missing_stage_mask = platinum_os_init_missing_stage_mask();
    if os_failures != 0 || missing_stage_mask != 0 {
        return Err(PlatinumInitSystemError::OsServicesFailed {
            failures: os_failures,
            missing_stage_mask,
        });
    }
    if !fx_is_initialized() {
        return Err(PlatinumInitSystemError::FxNotInitialized);
    }
    if !gx_is_initialized() {
        return Err(PlatinumInitSystemError::GxNotInitialized);
    }
    let gx_failures = gx_api_failure_count();
    if gx_failures != 0 {
        return Err(PlatinumInitSystemError::GxServiceFailures(gx_failures));
    }
    if !nitro_fs.is_initialized() {
        return Err(PlatinumInitSystemError::NitroFsNotInitialized);
    }
    let Some(loaded_tables) = nitro_fs.loaded_tables() else {
        return Err(PlatinumInitSystemError::NitroFsTablesNotLoaded);
    };
    let fs_failures = nitro_fs_api_failure_count().saturating_sub(fs_failures_before);
    if fs_failures != 0 {
        return Err(PlatinumInitSystemError::NitroFsApiFailures(fs_failures));
    }
    if !card_is_initialized() || !pm_is_initialized() {
        return Err(PlatinumInitSystemError::OsServicesFailed {
            failures: 1,
            missing_stage_mask: platinum_os_init_missing_stage_mask(),
        });
    }

    if arkeon_ds_services::platinum_heap_ffi::Arkeon_PlatinumHeapIsInitialized() != 1 {
        return Err(PlatinumInitSystemError::PlatinumHeapNotInitialized);
    }
    let heap_failures = arkeon_ds_services::platinum_heap_ffi::Arkeon_PlatinumHeapErrorCount()
        .saturating_sub(heap_failures_before);
    if heap_failures != 0 {
        return Err(PlatinumInitSystemError::PlatinumHeapApiFailures(
            heap_failures,
        ));
    }

    let task_manager_addresses = arkeon_pokeplatinum::system_abi::system_task_manager_addresses();
    let system_task_managers_initialized = task_manager_addresses.map(|address| address != 0);
    if system_task_managers_initialized
        .iter()
        .any(|initialized| !initialized)
    {
        return Err(PlatinumInitSystemError::SystemTaskManagersMissing(
            system_task_managers_initialized.map(|initialized| !initialized),
        ));
    }

    Ok(PlatinumInitSystemReport {
        init_system_entry_address: entry,
        system_address: arkeon_pokeplatinum::system_abi::system_address() as usize,
        task_manager_addresses,
        nitro_fs_table_size: loaded_tables.required_size as u32,
        fat_size: loaded_tables.fat_size,
        fnt_size: loaded_tables.fnt_size,
        platinum_heap_initialized: true,
        system_task_managers_initialized,
        gx_initialized: true,
    })
}
