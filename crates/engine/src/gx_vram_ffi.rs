//! Subconjunto de GX VRAMCNT necessário para a inicialização LCDC de Platinum.
//!
//! Os símbolos usam o mesmo binding TLS de Arkeon_DsPtr: não existe sessão
//! global, e operações feitas pelo C são aplicadas à GuestMemorySession ativa.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::ds_address_ffi::with_active_session_mut;
use crate::guest_memory::GuestMemoryDomain;

const GX_VRAM_LCDC_ALL: u32 = 0x01FF;
const GX_VRAM_LCDC_HOST_ERROR: u32 = u32::MAX;

static API_FAILURES: AtomicU64 = AtomicU64::new(0);

/// Número acumulado de chamadas GX LCDC sem binding ARM9 ou com máscara inválida.
#[must_use]
pub fn gx_vram_lcdc_api_failure_count() -> u64 {
    API_FAILURES.load(Ordering::Acquire)
}

/// NitroSDK GX_SetBankForLCDC: move os bancos indicados para MST=0/LCDC.
///
/// O parâmetro é uma máscara inteira de nove bits (A-I). Bancos ausentes na
/// máscara conservam a atribuição anterior, como na API Nitro. A falha é
/// registrada para o host, pois a ABI original retorna void.
#[unsafe(export_name = "GX_SetBankForLCDC")]
pub extern "C" fn gx_set_bank_for_lcdc(lcdc: i32) {
    if lcdc < 0 || (lcdc as u32) & !GX_VRAM_LCDC_ALL != 0 {
        API_FAILURES.fetch_add(1, Ordering::Relaxed);
        return;
    }

    let result = with_active_session_mut(|session, domain| {
        domain == GuestMemoryDomain::Arm9
            && session.set_vram_lcdc_bank_mask(lcdc as u16)
    });

    if !matches!(result, Some(true)) {
        API_FAILURES.fetch_add(1, Ordering::Relaxed);
    }
}

/// NitroSDK GX_DisableBankForLCDC: desabilita e devolve a máscara antes ativa.
///
/// Retorna GX_VRAM_LCDC_NONE quando nenhum banco estava em LCDC. u32::MAX
/// é um sentinel exclusivo do host para ausência de binding ou domínio ARM7;
/// o chamador pode consultar gx_vram_lcdc_api_failure_count para detectar falhas.
#[unsafe(export_name = "GX_DisableBankForLCDC")]
pub extern "C" fn gx_disable_bank_for_lcdc() -> u32 {
    let result = with_active_session_mut(|session, domain| {
        if domain == GuestMemoryDomain::Arm9 {
            Some(u32::from(session.disable_vram_lcdc_bank_mask()))
        } else {
            None
        }
    });

    match result {
        Some(Some(mask)) => mask,
        Some(None) | None => {
            API_FAILURES.fetch_add(1, Ordering::Relaxed);
            GX_VRAM_LCDC_HOST_ERROR
        }
    }
}
