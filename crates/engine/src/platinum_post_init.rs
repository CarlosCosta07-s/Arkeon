//! Execução das rotinas originais de VRAM e input que seguem InitSystem em NitroMain.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::PlatinumArm9GuestSession;
use crate::platinum_boot_ffi::{
    bind_platinum_boot_api, platinum_boot_api_failure_count, touch_adapter_is_initialized,
};
use crate::platinum_gx_ffi::gx_vram_lcdc_api_failure_count;
use arkeon_ds_sdk_compat::mi_address_translation_failure_count;

/// Falhas ao executar as rotinas upstream InitVRAM e InitKeypadAndTouchpad.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatinumPostInitError {
    /// InitVRAM não foi incluída no objeto C original.
    VramEntryNotLinked,
    /// InitKeypadAndTouchpad não foi incluída no objeto C original.
    InputEntryNotLinked,
    /// A chamada original a GX_SetBankForLCDC/GX_DisableBankForLCDC falhou.
    LcdcApiFailures(u64),
    /// Uma primitiva MI recebeu um endereço DS que não pôde ser mapeado ao backing host.
    MiPointerTranslationFailures(u64),
    /// Um serviço OS/Nitro falhou durante as rotinas de inicialização.
    BootApiFailures(u64),
    /// As operações LCDC não devolveram os nove bancos ao estado desabilitado.
    VramBanksRemainMapped([u8; 9]),
    /// InitVRAM não preencheu ambos os bancos OAM com o valor Nitro 0xC0.
    OamInitializationMismatch,
    /// O adaptador Nitro de touchscreen não foi inicializado pelo código original.
    TouchAdapterNotInitialized,
}

impl Display for PlatinumPostInitError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::VramEntryNotLinked => formatter.write_str("InitVRAM original não foi ligada"),
            Self::InputEntryNotLinked => {
                formatter.write_str("InitKeypadAndTouchpad original não foi ligada")
            }
            Self::LcdcApiFailures(count) => {
                write!(formatter, "{count} falhas nas APIs GX LCDC")
            }
            Self::MiPointerTranslationFailures(count) => write!(
                formatter,
                "{count} endereços DS não foram traduzidos pelas primitivas MI"
            ),
            Self::BootApiFailures(count) => {
                write!(formatter, "{count} falhas nos serviços Nitro de bootstrap")
            }
            Self::VramBanksRemainMapped(controls) => write!(
                formatter,
                "InitVRAM deixou bancos VRAM habilitados: {controls:02X?}"
            ),
            Self::OamInitializationMismatch => {
                formatter.write_str("OAM não corresponde ao preenchimento original com 0xC0")
            }
            Self::TouchAdapterNotInitialized => {
                formatter.write_str("TP_Init original não inicializou o adaptador host")
            }
        }
    }
}

impl Error for PlatinumPostInitError {}

/// Evidências observadas depois de executar as duas rotinas upstream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatinumPostInitReport {
    /// Endereço host da rotina original InitVRAM.
    pub init_vram_entry_address: usize,
    /// Endereço host da rotina original InitKeypadAndTouchpad.
    pub init_input_entry_address: usize,
    /// Conteúdo dos nove registradores VRAMCNT depois de InitVRAM.
    pub vram_bank_controls: [u8; 9],
    /// Quantidade de bytes OAM confirmados com o valor 0xC0.
    pub initialized_oam_bytes: usize,
    /// Quantidade de bytes de palette RAM confirmados zerados.
    pub cleared_palette_bytes: usize,
    /// Falhas novas na tradução de ponteiros DS durante as primitivas MI.
    pub mi_pointer_translation_failures: u64,
    /// Falhas novas na API GX LCDC.
    pub lcdc_api_failures: u64,
    /// Confirma que TP_Init original inicializou o adaptador host.
    pub touch_adapter_initialized: bool,
}

/// Executa InitVRAM e InitKeypadAndTouchpad do system.c original, nesta ordem.
///
/// Os ponteiros DS passados pelo C original às primitivas MI são traduzidos
/// pelo callback de sessão instalado por bind_platinum_boot_api. Ponteiros
/// host normais permanecem inalterados.
///
/// Chame depois de InitSystem e dentro da mesma sessão Platinum. A função não
/// executa NitroMain, não cria janelas e não simula gameplay.
#[allow(unsafe_code)]
pub fn run_platinum_post_init(
    session: &mut PlatinumArm9GuestSession,
) -> Result<PlatinumPostInitReport, PlatinumPostInitError> {
    let init_vram_entry = arkeon_pokeplatinum::system_abi::init_vram_entry_address();
    if init_vram_entry == 0 {
        return Err(PlatinumPostInitError::VramEntryNotLinked);
    }
    let init_input_entry =
        arkeon_pokeplatinum::system_abi::init_keypad_and_touchpad_entry_address();
    if init_input_entry == 0 {
        return Err(PlatinumPostInitError::InputEntryNotLinked);
    }

    let mi_failures_before = mi_address_translation_failure_count();
    let gx_failures_before = gx_vram_lcdc_api_failure_count();
    let boot_failures_before = platinum_boot_api_failure_count();
    let vram_before = session.memory_mut().vram_memory_snapshot();

    {
        let _binding = bind_platinum_boot_api(session.memory_mut());

        // SAFETY: os endereços são probes das funções originais vinculadas no
        // mesmo objeto C. O binding da sessão e o tradutor MI duram pelas duas
        // chamadas síncronas e por todos os serviços alcançados a partir delas.
        let init_vram: unsafe extern "C" fn() =
            unsafe { core::mem::transmute(init_vram_entry) };
        let init_input: unsafe extern "C" fn() =
            unsafe { core::mem::transmute(init_input_entry) };
        unsafe {
            init_vram();
            init_input();
        }
    }

    let mi_pointer_translation_failures =
        mi_address_translation_failure_count().saturating_sub(mi_failures_before);
    if mi_pointer_translation_failures != 0 {
        return Err(PlatinumPostInitError::MiPointerTranslationFailures(
            mi_pointer_translation_failures,
        ));
    }

    let lcdc_api_failures =
        gx_vram_lcdc_api_failure_count().saturating_sub(gx_failures_before);
    if lcdc_api_failures != 0 {
        return Err(PlatinumPostInitError::LcdcApiFailures(lcdc_api_failures));
    }

    let boot_failures =
        platinum_boot_api_failure_count().saturating_sub(boot_failures_before);
    if boot_failures != 0 {
        return Err(PlatinumPostInitError::BootApiFailures(boot_failures));
    }

    if !touch_adapter_is_initialized() {
        return Err(PlatinumPostInitError::TouchAdapterNotInitialized);
    }

    let vram_after = session.memory_mut().vram_memory_snapshot();
    let vram_bank_controls = vram_after.bank_controls();
    if vram_bank_controls != [0; 9] {
        return Err(PlatinumPostInitError::VramBanksRemainMapped(
            vram_bank_controls,
        ));
    }

    let display_after = session.memory_mut().display_memory_snapshot();
    let initialized_oam_bytes = display_after
        .oam()
        .iter()
        .filter(|byte| **byte == 0xC0)
        .count();
    if initialized_oam_bytes != display_after.oam().len() {
        return Err(PlatinumPostInitError::OamInitializationMismatch);
    }

    let cleared_palette_bytes = display_after
        .palette_ram()
        .iter()
        .filter(|byte| **byte == 0)
        .count();

    debug_assert!(vram_after.generation() > vram_before.generation());

    Ok(PlatinumPostInitReport {
        init_vram_entry_address: init_vram_entry,
        init_input_entry_address: init_input_entry,
        vram_bank_controls,
        initialized_oam_bytes,
        cleared_palette_bytes,
        mi_pointer_translation_failures,
        lcdc_api_failures,
        touch_adapter_initialized: true,
    })
}
