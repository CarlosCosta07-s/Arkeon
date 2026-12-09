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
    /// InitVRAM não zerou o backing físico de VRAM.
    VramClearMismatch,
    /// InitVRAM não preencheu ambos os bancos OAM com a palavra Nitro 0x000000C0.
    OamInitializationMismatch,
    /// InitVRAM não zerou toda a palette RAM.
    PaletteInitializationMismatch,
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
            Self::VramClearMismatch => {
                formatter.write_str("InitVRAM não zerou o backing físico da VRAM")
            }
            Self::OamInitializationMismatch => {
                formatter.write_str("OAM não corresponde ao preenchimento original com palavras 0x000000C0")
            }
            Self::PaletteInitializationMismatch => {
                formatter.write_str("InitVRAM não zerou toda a palette RAM")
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
    /// Quantidade de bytes VRAM confirmados zerados.
    pub cleared_vram_bytes: usize,
    /// Quantidade de palavras OAM confirmadas com o valor 0x000000C0.
    pub initialized_oam_words: usize,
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

    let cleared_vram_bytes = vram_after
        .physical_bytes()
        .iter()
        .filter(|byte| **byte == 0)
        .count();
    if cleared_vram_bytes != vram_after.physical_bytes().len() {
        return Err(PlatinumPostInitError::VramClearMismatch);
    }

    let display_after = session.memory_mut().display_memory_snapshot();
    let initialized_oam_words = display_after
        .oam()
        .chunks_exact(4)
        .filter(|word| word[0] == 0xC0 && word[1..] == [0, 0, 0])
        .count();
    if initialized_oam_words != display_after.oam().len() / 4 {
        return Err(PlatinumPostInitError::OamInitializationMismatch);
    }

    let cleared_palette_bytes = display_after
        .palette_ram()
        .iter()
        .filter(|byte| **byte == 0)
        .count();
    if cleared_palette_bytes != display_after.palette_ram().len() {
        return Err(PlatinumPostInitError::PaletteInitializationMismatch);
    }

    debug_assert!(vram_after.generation() > vram_before.generation());

    Ok(PlatinumPostInitReport {
        init_vram_entry_address: init_vram_entry,
        init_input_entry_address: init_input_entry,
        vram_bank_controls,
        cleared_vram_bytes,
        initialized_oam_words,
        cleared_palette_bytes,
        mi_pointer_translation_failures,
        lcdc_api_failures,
        touch_adapter_initialized: true,
    })
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};
    use crate::platinum_boot_ffi::{
        bind_platinum_boot_api, platinum_boot_api_failure_count,
        reset_platinum_boot_api_state_for_session, touch_adapter_is_initialized,
    };

    #[test]
    fn original_init_vram_and_touch_use_session_bound_guest_pointer_translation() {
        let mut memory = GuestMemorySession::new(4096, 4096);
        assert!(memory.set_vram_lcdc_bank_mask(0x01FF));

        let vram_size = arkeon_ds_services::VRAM_PHYSICAL_BYTES;
        let palette_size = memory.display_memory_snapshot().palette_ram().len();
        let oam_size = memory.display_memory_snapshot().oam().len();

        for (address, size) in [
            (0x0680_0000, vram_size),
            (0x0500_0000, palette_size),
            (0x0700_0000, oam_size),
        ] {
            let pointer = memory
                .resolve_host_pointer(
                    GuestMemoryDomain::Arm9,
                    GuestAddress::new(address),
                    size,
                    4,
                )
                .expect("endereço DS deve resolver para backing host especializado");
            // SAFETY: o ponteiro foi resolvido por GuestMemorySession para um
            // intervalo contíguo, gravável, alinhado e coberto pelo backing.
            unsafe { pointer.as_ptr().write_bytes(0xA5, size) };
        }

        reset_platinum_boot_api_state_for_session();
        let init_vram_entry = arkeon_pokeplatinum::system_abi::init_vram_entry_address();
        let init_input_entry =
            arkeon_pokeplatinum::system_abi::init_keypad_and_touchpad_entry_address();
        assert_ne!(init_vram_entry, 0);
        assert_ne!(init_input_entry, 0);

        let mi_failures_before = mi_address_translation_failure_count();
        let boot_failures_before = platinum_boot_api_failure_count();
        {
            let _binding = bind_platinum_boot_api(&mut memory);
            // SAFETY: ambos os endereços são funções originais ligadas pelo
            // objeto C do mesmo binário; a sessão e o callback MI continuam
            // vinculados durante as duas chamadas síncronas.
            let init_vram: unsafe extern "C" fn() =
                unsafe { core::mem::transmute(init_vram_entry) };
            let init_input: unsafe extern "C" fn() =
                unsafe { core::mem::transmute(init_input_entry) };
            unsafe {
                init_vram();
                init_input();
            }
        }

        assert_eq!(
            mi_address_translation_failure_count(),
            mi_failures_before,
            "todas as regiões 0x05/0x06/0x07 devem ser traduzidas sem falhas"
        );
        assert_eq!(
            platinum_boot_api_failure_count(),
            boot_failures_before,
            "os serviços Nitro chamados pelas rotinas originais não devem falhar"
        );
        assert!(touch_adapter_is_initialized());

        let vram = memory.vram_memory_snapshot();
        assert_eq!(vram.bank_controls(), [0; 9]);
        assert!(vram.physical_bytes().iter().all(|byte| *byte == 0));

        let display = memory.display_memory_snapshot();
        assert!(display.palette_ram().iter().all(|byte| *byte == 0));
        assert!(display
            .oam()
            .chunks_exact(4)
            .all(|word| word[0] == 0xC0 && word[1..] == [0, 0, 0]));
    }
}
