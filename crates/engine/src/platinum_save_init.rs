//! Orquestra a inicialização original de SaveData para backups vazios e válidos.
//!
//! LOAD_RESULT_OK exige que as rotinas originais State_Load e Extra_LoadCheck
//! concluam; Corrupt/Error permanecem bloqueados até a recuperação ser integrada.

use arkeon_pokeplatinum::dwc_user_data::DwcUserDataThreadBinding;
use arkeon_pokeplatinum::pc_boxes_session::PcBoxesInitThreadBinding;
use arkeon_pokeplatinum::save_data_init::SaveDataInitSession;

use crate::{EnginePhase, GameRuntime, GameRuntimeError};

unsafe extern "C" {
    fn Arkeon_PCBoxes_Init_Run(storage: *mut core::ffi::c_void);
    fn Arkeon_Underground_Init_SetVBlankCounter(value: u32) -> u32;
    fn MTRNG_SetSeed(seed: u32);
}

/// Inicializa o objeto de save original e transfere sua propriedade ao runtime.
///
/// A sequência exige InitSystem concluído (incluindo FS_Init/FS_LoadTable),
/// InitRTC concluído, Main RAM/OS lock pool anexados, backup CARD disponível e
/// OS tick inicializado. O callback PCBoxes original e a identidade DWC local
/// são vinculados somente durante a chamada síncrona às 38 initFunc.
///
/// Saves válidos são aceitos após os dois blocos e os extras serem carregados
/// pelas rotinas originais. Corrupt/Error continuam recusados antes dos caminhos
/// C de recuperação, que ainda não foram implementados.
pub(crate) fn initialize_save_data(runtime: &mut GameRuntime) -> Result<(), GameRuntimeError> {
    let actual = runtime.phase();
    if actual != EnginePhase::LoadingGameData {
        return Err(GameRuntimeError::PlatinumSaveDataAttachOutsideLoadingPhase { actual });
    }
    if runtime.has_platinum_save_data() {
        return Err(GameRuntimeError::PlatinumSaveDataAlreadyAttached);
    }
    if runtime.platinum_system_boot_report().is_none() {
        return Err(GameRuntimeError::PlatinumSystemNotBooted);
    }
    if runtime.platinum_guest_session().is_none() {
        return Err(GameRuntimeError::PlatinumGuestSessionMissing);
    }
    if runtime.platinum_nitro_fs().is_none() {
        return Err(GameRuntimeError::PlatinumNitroFsMissing);
    }
    if runtime.platinum_backup_session().is_none() {
        return Err(GameRuntimeError::PlatinumBackupSessionMissing);
    }
    if !runtime.is_platinum_rtc_initialized() {
        return Err(GameRuntimeError::PlatinumRtcNotInitialized);
    }
    if crate::os_tick_ffi::OS_IsTickAvailable() == 0 {
        return Err(GameRuntimeError::OsTickNotInitialized);
    }

    // Esta identidade é pseudo-local, não autenticada, e permite inicializar
    // o registro DWC offline sem alegar compatibilidade com Nintendo WFC.
    let _dwc_binding = DwcUserDataThreadBinding::bind_for_host_process()
        .map_err(GameRuntimeError::PlatinumDwcUserData)?;

    // SaveTable_Clear chama PCBoxes_Init pelo callback thread-local do port.
    // SAFETY: o símbolo é o wrapper do corpo PCBoxes_Init original da revisão
    // Platinum fixada; NitroFS/heap/SaveData estarão ativos durante a closure.
    let _pc_boxes_binding = unsafe { PcBoxesInitThreadBinding::bind(Arkeon_PCBoxes_Init_Run) };

    // A sequência do boot inicializa o LCRNG antes das initFunc. A seed vem
    // do tick DS inicializado; o contador do Underground parte do VBlank atual.
    // SAFETY: os dois wrappers atualizam somente estado C da thread/sessão ativa.
    unsafe {
        MTRNG_SetSeed(crate::os_tick_ffi::OS_GetTick() as u32);
        Arkeon_Underground_Init_SetVBlankCounter(crate::os_irq_ffi::OS_GetVBlankCount());
    }

    let initialized = runtime.with_platinum_save_bindings(|| {
        // SAFETY: todas as pré-condições verificadas acima permanecem ativas
        // durante esta chamada síncrona e as bindings são RAII.
        unsafe { SaveDataInitSession::initialize_supported() }
    })?;
    let save_data = initialized.map_err(GameRuntimeError::PlatinumSaveDataInitialization)?;

    runtime.attach_platinum_save_data(save_data)
}

/// Compatibilidade para callers que ainda especificam explicitamente um novo jogo.
pub(crate) fn initialize_empty_save(runtime: &mut GameRuntime) -> Result<(), GameRuntimeError> {
    initialize_save_data(runtime)
}

#[cfg(test)]
mod tests {
    use crate::{EnginePhase, GameRuntime, GameRuntimeError};

    #[test]
    fn empty_save_initialization_is_rejected_before_loading_game_data() {
        let mut runtime = GameRuntime::new();
        assert_eq!(
            runtime.initialize_platinum_empty_save(),
            Err(
                GameRuntimeError::PlatinumSaveDataAttachOutsideLoadingPhase {
                    actual: EnginePhase::AwaitingCartridge,
                }
            )
        );
    }

    #[test]
    fn empty_save_initialization_requires_the_original_system_boot() {
        let mut runtime = GameRuntime::new();
        runtime
            .transition_to(EnginePhase::CartridgeValidated)
            .expect("validate cartridge");
        runtime
            .transition_to(EnginePhase::LoadingGameData)
            .expect("enter loading phase");

        assert_eq!(
            runtime.initialize_platinum_empty_save(),
            Err(GameRuntimeError::PlatinumSystemNotBooted)
        );
        assert!(
            !runtime.has_platinum_save_data(),
            "precondition failure must not allocate or attach a SaveData object"
        );
    }
}
