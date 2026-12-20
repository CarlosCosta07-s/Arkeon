//! Subconjunto de GX VRAMCNT necessário para a inicialização LCDC de Platinum.
//!
//! Os símbolos usam o mesmo binding TLS de Arkeon_DsPtr: não existe sessão
//! global, e operações feitas pelo C são aplicadas à GuestMemorySession ativa.

use std::sync::Once;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::ds_address_ffi::with_active_session_mut;
use crate::guest_memory::GuestMemoryDomain;

const GX_VRAM_LCDC_ALL: u32 = 0x01FF;
const GX_VRAM_LCDC_HOST_ERROR: u32 = u32::MAX;

static API_FAILURES: AtomicU64 = AtomicU64::new(0);

static NNS_G3D_TEXTURE_CALLBACKS: Once = Once::new();

/// Instala callbacks estáveis para que o adaptador C NNS possa acessar a sessão
/// ARM9 atual sem criar dependência de link estática de pokeplatinum -> engine.
#[allow(unsafe_code)]
pub(crate) fn install_nns_g3d_texture_callbacks() {
    NNS_G3D_TEXTURE_CALLBACKS.call_once(|| {
        unsafe extern "C" {
            fn Arkeon_NNS_G3dSetTextureVramCallbacks(
                texture_range: extern "C" fn(u32, u32) -> i32,
                texture_write: unsafe extern "C" fn(u32, *const core::ffi::c_void, u32) -> i32,
                palette_range: extern "C" fn(u32, u32) -> i32,
                palette_write: unsafe extern "C" fn(u32, *const core::ffi::c_void, u32) -> i32,
            );
        }

        // SAFETY: the C adapter stores process-lifetime function pointers only.
        // Each callback resolves the session through the current thread's binding.
        unsafe {
            Arkeon_NNS_G3dSetTextureVramCallbacks(
                g3d_texture_vram_range_mapped,
                nns_g3d_texture_vram_write_callback,
                g3d_texture_palette_vram_range_mapped,
                nns_g3d_texture_palette_vram_write_callback,
            );
        }
    });
}

#[allow(unsafe_code)]
unsafe extern "C" fn nns_g3d_texture_vram_write_callback(
    offset: u32,
    source: *const core::ffi::c_void,
    length: u32,
) -> i32 {
    // SAFETY: forwarded unchanged to the synchronous validated VRAM writer.
    unsafe { g3d_texture_vram_write(offset, source.cast(), length) }
}

#[allow(unsafe_code)]
unsafe extern "C" fn nns_g3d_texture_palette_vram_write_callback(
    offset: u32,
    source: *const core::ffi::c_void,
    length: u32,
) -> i32 {
    // SAFETY: forwarded unchanged to the synchronous validated VRAM writer.
    unsafe { g3d_texture_palette_vram_write(offset, source.cast(), length) }
}

/// Número acumulado de chamadas GX LCDC sem binding ARM9 ou com máscara inválida.
#[must_use]
pub fn gx_vram_lcdc_api_failure_count() -> u64 {
    API_FAILURES.load(Ordering::Acquire)
}

/// Verifies that an entire 3D texture view range is backed by active VRAM banks.
#[unsafe(export_name = "Arkeon_G3dTextureVramRangeMapped")]
pub extern "C" fn g3d_texture_vram_range_mapped(offset: u32, length: u32) -> i32 {
    let result = with_active_session_mut(|session, domain| {
        domain == GuestMemoryDomain::Arm9
            && session.is_3d_texture_vram_range_mapped(offset as usize, length as usize)
    });
    i32::from(result == Some(true))
}

/// Verifies that an entire 3D texture-palette view range is backed by active VRAM banks.
#[unsafe(export_name = "Arkeon_G3dTexturePaletteVramRangeMapped")]
pub extern "C" fn g3d_texture_palette_vram_range_mapped(offset: u32, length: u32) -> i32 {
    let result = with_active_session_mut(|session, domain| {
        domain == GuestMemoryDomain::Arm9
            && session.is_3d_texture_palette_vram_range_mapped(offset as usize, length as usize)
    });
    i32::from(result == Some(true))
}

/// Copies a validated byte span into the active DS 3D texture memory view.
///
/// # Safety
///
/// For a non-zero length, `source` must point to at least `length` readable
/// bytes for the duration of this synchronous call. The function never retains
/// the pointer and rejects unmapped texture-view pages.
#[allow(unsafe_code)]
#[unsafe(export_name = "Arkeon_G3dTextureVramWrite")]
pub unsafe extern "C" fn g3d_texture_vram_write(
    offset: u32,
    source: *const u8,
    length: u32,
) -> i32 {
    if source.is_null() || length == 0 || length > 0x80000 {
        API_FAILURES.fetch_add(1, Ordering::Relaxed);
        return 0;
    }
    // SAFETY: guaranteed by the C caller contract above; the slice is consumed
    // synchronously by GuestMemorySession and is not stored.
    let bytes = unsafe { std::slice::from_raw_parts(source, length as usize) };
    let result = with_active_session_mut(|session, domain| {
        domain == GuestMemoryDomain::Arm9 && session.write_3d_texture_vram(offset as usize, bytes)
    });
    match result {
        Some(true) => 1,
        Some(false) | None => {
            API_FAILURES.fetch_add(1, Ordering::Relaxed);
            0
        }
    }
}

/// Copies a validated byte span into the active DS 3D texture-palette view.
///
/// # Safety
///
/// For a non-zero length, `source` must point to at least `length` readable
/// bytes for the duration of this synchronous call. The function never retains
/// the pointer and rejects unmapped palette-view pages.
#[allow(unsafe_code)]
#[unsafe(export_name = "Arkeon_G3dTexturePaletteVramWrite")]
pub unsafe extern "C" fn g3d_texture_palette_vram_write(
    offset: u32,
    source: *const u8,
    length: u32,
) -> i32 {
    if source.is_null() || length == 0 || length > 0x18000 {
        API_FAILURES.fetch_add(1, Ordering::Relaxed);
        return 0;
    }
    // SAFETY: guaranteed by the C caller contract above; the slice is consumed
    // synchronously by GuestMemorySession and is not stored.
    let bytes = unsafe { std::slice::from_raw_parts(source, length as usize) };
    let result = with_active_session_mut(|session, domain| {
        domain == GuestMemoryDomain::Arm9
            && session.write_3d_texture_palette_vram(offset as usize, bytes)
    });
    match result {
        Some(true) => 1,
        Some(false) | None => {
            API_FAILURES.fetch_add(1, Ordering::Relaxed);
            0
        }
    }
}

/*
 * GX texture uploads are synchronous on the host. The guest-visible texture
 * and palette slots are backed by the same physical banks, so Begin/End do not
 * need to remap banks through the LCDC window or schedule hardware DMA.
 */

/// Opens the synchronous host texture-upload section.
///
/// No bank remapping is needed: the session writes directly to its texture
/// VRAM view, which shares the physical backing with the guest-visible banks.
#[unsafe(export_name = "GX_BeginLoadTex")]
pub extern "C" fn gx_begin_load_tex() {}

/// Copies texture bytes into the currently mapped 3D texture VRAM view.
///
/// Both destination and byte count must be four-byte aligned. The whole range
/// must be mapped by the active ARM9 session; invalid or unmapped spans are
/// rejected without retaining the input pointer.
///
/// # Safety
///
/// For a non-zero size_bytes, source must point to at least that many
/// readable bytes for the duration of this synchronous call. The caller must
/// keep the source allocation alive and must not mutate it until the call ends.
#[allow(unsafe_code)]
#[unsafe(export_name = "GX_LoadTex")]
pub unsafe extern "C" fn gx_load_tex(source: *const u8, destination: u32, size_bytes: u32) {
    // Nitro requires both the destination and transfer length to be
    // four-byte aligned. The shared VRAM writer validates capacity and
    // requires the destination range to be backed by currently mapped banks.
    if !destination.is_multiple_of(4) || !size_bytes.is_multiple_of(4) {
        API_FAILURES.fetch_add(1, Ordering::Relaxed);
        return;
    }

    // SAFETY: the caller follows the Nitro C contract: source points to at
    // least size_bytes readable bytes for this synchronous call. The shared
    // writer does not retain the pointer.
    let _ = unsafe { g3d_texture_vram_write(destination, source, size_bytes) };
}

/// Closes the synchronous host texture-upload section.
#[unsafe(export_name = "GX_EndLoadTex")]
pub extern "C" fn gx_end_load_tex() {}

/// Opens the synchronous host texture-palette upload section.
#[unsafe(export_name = "GX_BeginLoadTexPltt")]
pub extern "C" fn gx_begin_load_tex_pltt() {}

/// Copies texture-palette bytes into the mapped 3D texture-palette VRAM view.
///
/// Both destination and byte count must be four-byte aligned. The entire range
/// must be mapped by the active ARM9 session; invalid or unmapped spans are
/// rejected without retaining the input pointer.
///
/// # Safety
///
/// For a non-zero size_bytes, source must point to at least that many
/// readable bytes for the duration of this synchronous call. The caller must
/// keep the source allocation alive and must not mutate it until the call ends.
#[allow(unsafe_code)]
#[unsafe(export_name = "GX_LoadTexPltt")]
pub unsafe extern "C" fn gx_load_tex_pltt(source: *const u8, destination: u32, size_bytes: u32) {
    if !destination.is_multiple_of(4) || !size_bytes.is_multiple_of(4) {
        API_FAILURES.fetch_add(1, Ordering::Relaxed);
        return;
    }

    // SAFETY: the caller follows the Nitro C contract: source points to at
    // least size_bytes readable bytes for this synchronous call. The shared
    // writer does not retain the pointer.
    let _ = unsafe { g3d_texture_palette_vram_write(destination, source, size_bytes) };
}

/// Closes the synchronous host texture-palette upload section.
#[unsafe(export_name = "GX_EndLoadTexPltt")]
pub extern "C" fn gx_end_load_tex_pltt() {}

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
        domain == GuestMemoryDomain::Arm9 && session.set_vram_lcdc_bank_mask(lcdc as u16)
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

const VRAMCNT_BASE: u32 = 0x0400_0240;
const VRAMCNT_REGISTER_OFFSETS: [u32; 9] = [0, 1, 2, 3, 4, 5, 6, 8, 9];

const MAIN_DISPCNT: u32 = 0x0400_0000;
const SUB_DISPCNT: u32 = 0x0400_1000;
const DISP3DCNT: u32 = 0x0400_0060;
const DISPCNT_BG_EXT_PALETTE: u32 = 0x4000_0000;
const DISPCNT_OBJ_EXT_PALETTE: u32 = 0x8000_0000;
const DISP3DCNT_TEXTURE_MAPPING_ENABLE: u16 = 0x0001;

#[derive(Clone, Copy)]
enum VramBankGroup {
    Bg,
    BgExtPltt,
    SubBg,
    SubBgExtPltt,
    Obj,
    ObjExtPltt,
    SubObj,
    SubObjExtPltt,
    Tex,
    TexPltt,
}

impl VramBankGroup {
    fn owns(self, bank: usize, control: u8) -> bool {
        let master = match bank {
            0 | 1 => control & 0x03,
            _ => control & 0x07,
        };
        if control & 0x80 == 0 {
            return false;
        }
        match self {
            Self::Bg => (bank <= 6) && master == 1,
            Self::BgExtPltt => (4..=6).contains(&bank) && master == 4,
            Self::SubBg => (bank == 2 && master == 4) || ((bank == 7 || bank == 8) && master == 1),
            Self::SubBgExtPltt => bank == 7 && master == 2,
            Self::Obj => (bank <= 1 || (4..=6).contains(&bank)) && master == 2,
            Self::ObjExtPltt => (5..=6).contains(&bank) && master == 5,
            Self::SubObj => (bank == 3 && master == 4) || (bank == 8 && master == 2),
            Self::SubObjExtPltt => bank == 8 && master == 3,
            Self::Tex => bank <= 3 && master == 3,
            Self::TexPltt => (4..=6).contains(&bank) && master == 3,
        }
    }
}

fn read_vram_bank_control(
    session: &crate::guest_memory::GuestMemorySession,
    bank: usize,
) -> Option<u8> {
    let offset = *VRAMCNT_REGISTER_OFFSETS.get(bank)?;
    let mut value = [0_u8; 1];
    session
        .read(
            GuestMemoryDomain::Arm9,
            crate::guest_memory::GuestAddress::new(VRAMCNT_BASE + offset),
            &mut value,
        )
        .ok()?;
    Some(value[0])
}

fn write_vram_bank_control(
    session: &mut crate::guest_memory::GuestMemorySession,
    bank: usize,
    value: u8,
) -> bool {
    let Some(offset) = VRAMCNT_REGISTER_OFFSETS.get(bank).copied() else {
        return false;
    };
    session
        .write(
            GuestMemoryDomain::Arm9,
            crate::guest_memory::GuestAddress::new(VRAMCNT_BASE + offset),
            &[value],
        )
        .is_ok()
}

fn update_u32_register_bit(
    session: &mut crate::guest_memory::GuestMemorySession,
    address: u32,
    mask: u32,
    enabled: bool,
) -> bool {
    let guest_address = crate::guest_memory::GuestAddress::new(address);
    let Ok(current) = session.read_u32_le(GuestMemoryDomain::Arm9, guest_address) else {
        return false;
    };
    let next = if enabled {
        current | mask
    } else {
        current & !mask
    };
    session
        .write_u32_le(GuestMemoryDomain::Arm9, guest_address, next)
        .is_ok()
}

fn update_u16_register_bit(
    session: &mut crate::guest_memory::GuestMemorySession,
    address: u32,
    mask: u16,
    enabled: bool,
) -> bool {
    let guest_address = crate::guest_memory::GuestAddress::new(address);
    let Ok(current) = session.read_u16_le(GuestMemoryDomain::Arm9, guest_address) else {
        return false;
    };
    let next = if enabled {
        current | mask
    } else {
        current & !mask
    };
    session
        .write_u16_le(GuestMemoryDomain::Arm9, guest_address, next)
        .is_ok()
}

/// Atualiza os bits de controle paralelos ao mapeamento de bancos no NitroSDK.
fn update_group_register_enable_state(
    session: &mut crate::guest_memory::GuestMemorySession,
    group: VramBankGroup,
    enabled: bool,
) -> bool {
    match group {
        VramBankGroup::BgExtPltt => {
            update_u32_register_bit(session, MAIN_DISPCNT, DISPCNT_BG_EXT_PALETTE, enabled)
        }
        VramBankGroup::ObjExtPltt => {
            update_u32_register_bit(session, MAIN_DISPCNT, DISPCNT_OBJ_EXT_PALETTE, enabled)
        }
        VramBankGroup::SubBgExtPltt => {
            update_u32_register_bit(session, SUB_DISPCNT, DISPCNT_BG_EXT_PALETTE, enabled)
        }
        VramBankGroup::SubObjExtPltt => {
            update_u32_register_bit(session, SUB_DISPCNT, DISPCNT_OBJ_EXT_PALETTE, enabled)
        }
        VramBankGroup::Tex => update_u16_register_bit(
            session,
            DISP3DCNT,
            DISP3DCNT_TEXTURE_MAPPING_ENABLE,
            enabled,
        ),
        VramBankGroup::Bg
        | VramBankGroup::SubBg
        | VramBankGroup::Obj
        | VramBankGroup::SubObj
        | VramBankGroup::TexPltt => true,
    }
}

fn reset_vram_bank_group(
    session: &mut crate::guest_memory::GuestMemorySession,
    group: VramBankGroup,
) -> Option<u16> {
    let mut mask = 0_u16;
    for bank in 0..9 {
        let control = read_vram_bank_control(session, bank)?;
        if group.owns(bank, control) {
            mask |= 1 << bank;
        }
    }
    for bank in 0..9 {
        if mask & (1 << bank) != 0 && !write_vram_bank_control(session, bank, 0x80) {
            return None;
        }
    }
    Some(mask)
}

fn set_vram_bank_group(group: VramBankGroup, mappings: Option<&[(u8, u8)]>) {
    let Some(mappings) = mappings else {
        API_FAILURES.fetch_add(1, Ordering::Relaxed);
        return;
    };
    let result = with_active_session_mut(|session, domain| {
        if domain != GuestMemoryDomain::Arm9 || reset_vram_bank_group(session, group).is_none() {
            return false;
        }
        for &(bank, control) in mappings {
            if !write_vram_bank_control(session, usize::from(bank), control) {
                return false;
            }
        }
        update_group_register_enable_state(session, group, !mappings.is_empty())
    });
    if result != Some(true) {
        API_FAILURES.fetch_add(1, Ordering::Relaxed);
    }
}

fn reset_vram_bank_group_ffi(group: VramBankGroup) -> i32 {
    let result = with_active_session_mut(|session, domain| {
        if domain != GuestMemoryDomain::Arm9 {
            return None;
        }
        let mask = reset_vram_bank_group(session, group)?;
        if update_group_register_enable_state(session, group, false) {
            Some(mask)
        } else {
            None
        }
    });
    match result {
        Some(Some(mask)) => i32::from(mask),
        Some(None) | None => {
            API_FAILURES.fetch_add(1, Ordering::Relaxed);
            0
        }
    }
}

const NONE: &[(u8, u8)] = &[];

fn bg_mapping(value: i32) -> Option<&'static [(u8, u8)]> {
    Some(match value {
        0x000 => NONE,
        0x020 => &[(5, 0x81)],
        0x040 => &[(6, 0x81)],
        0x060 => &[(5, 0x81), (6, 0x89)],
        0x010 => &[(4, 0x81)],
        0x030 => &[(4, 0x81), (5, 0x91)],
        0x070 => &[(4, 0x81), (5, 0x91), (6, 0x99)],
        0x001 => &[(0, 0x81)],
        0x002 => &[(1, 0x81)],
        0x004 => &[(2, 0x81)],
        0x008 => &[(3, 0x81)],
        0x003 => &[(0, 0x81), (1, 0x89)],
        0x006 => &[(1, 0x81), (2, 0x89)],
        0x00C => &[(2, 0x81), (3, 0x89)],
        0x007 => &[(0, 0x81), (1, 0x89), (2, 0x91)],
        0x00E => &[(1, 0x81), (2, 0x89), (3, 0x91)],
        0x00F => &[(0, 0x81), (1, 0x89), (2, 0x91), (3, 0x99)],
        0x050 => &[(4, 0x81), (6, 0x91)],
        0x005 => &[(0, 0x81), (2, 0x89)],
        0x009 => &[(0, 0x81), (3, 0x89)],
        0x00A => &[(1, 0x81), (3, 0x89)],
        0x00B => &[(0, 0x81), (1, 0x89), (3, 0x91)],
        0x00D => &[(0, 0x81), (2, 0x89), (3, 0x91)],
        _ => return None,
    })
}

fn bg_ext_pltt_mapping(value: i32) -> Option<&'static [(u8, u8)]> {
    Some(match value {
        0x000 => NONE,
        0x020 => &[(5, 0x84)],
        0x040 => &[(6, 0x8C)],
        0x010 => &[(4, 0x84)],
        0x060 => &[(5, 0x84), (6, 0x8C)],
        _ => return None,
    })
}

fn sub_bg_mapping(value: i32) -> Option<&'static [(u8, u8)]> {
    Some(match value {
        0x000 => NONE,
        0x004 => &[(2, 0x84)],
        0x080 => &[(7, 0x81)],
        0x180 => &[(7, 0x81), (8, 0x81)],
        _ => return None,
    })
}

fn sub_bg_ext_pltt_mapping(value: i32) -> Option<&'static [(u8, u8)]> {
    Some(match value {
        0x000 => NONE,
        0x080 => &[(7, 0x82)],
        _ => return None,
    })
}

fn obj_mapping(value: i32) -> Option<&'static [(u8, u8)]> {
    Some(match value {
        0x000 => NONE,
        0x020 => &[(5, 0x82)],
        0x040 => &[(6, 0x82)],
        0x060 => &[(5, 0x82), (6, 0x8A)],
        0x010 => &[(4, 0x82)],
        0x030 => &[(4, 0x82), (5, 0x92)],
        0x050 => &[(4, 0x82), (6, 0x92)],
        0x070 => &[(4, 0x82), (5, 0x92), (6, 0x9A)],
        0x001 => &[(0, 0x82)],
        0x002 => &[(1, 0x82)],
        0x003 => &[(0, 0x82), (1, 0x8A)],
        _ => return None,
    })
}

fn obj_ext_pltt_mapping(value: i32) -> Option<&'static [(u8, u8)]> {
    Some(match value {
        0x000 => NONE,
        0x020 => &[(5, 0x85)],
        0x040 => &[(6, 0x85)],
        _ => return None,
    })
}

fn sub_obj_mapping(value: i32) -> Option<&'static [(u8, u8)]> {
    Some(match value {
        0x000 => NONE,
        0x008 => &[(3, 0x84)],
        0x100 => &[(8, 0x82)],
        _ => return None,
    })
}

fn sub_obj_ext_pltt_mapping(value: i32) -> Option<&'static [(u8, u8)]> {
    Some(match value {
        0x000 => NONE,
        0x100 => &[(8, 0x83)],
        _ => return None,
    })
}

fn tex_mapping(value: i32) -> Option<&'static [(u8, u8)]> {
    Some(match value {
        0x000 => NONE,
        0x001 => &[(0, 0x83)],
        0x002 => &[(1, 0x83)],
        0x004 => &[(2, 0x83)],
        0x008 => &[(3, 0x83)],
        0x003 => &[(0, 0x83), (1, 0x8B)],
        0x006 => &[(1, 0x83), (2, 0x8B)],
        0x00C => &[(2, 0x83), (3, 0x8B)],
        0x007 => &[(0, 0x83), (1, 0x8B), (2, 0x93)],
        0x00E => &[(1, 0x83), (2, 0x8B), (3, 0x93)],
        0x00F => &[(0, 0x83), (1, 0x8B), (2, 0x93), (3, 0x9B)],
        0x005 => &[(0, 0x83), (2, 0x8B)],
        0x009 => &[(0, 0x83), (3, 0x8B)],
        0x00A => &[(1, 0x83), (3, 0x8B)],
        0x00B => &[(0, 0x83), (1, 0x8B), (3, 0x93)],
        0x00D => &[(0, 0x83), (2, 0x8B), (3, 0x93)],
        _ => return None,
    })
}

fn tex_pltt_mapping(value: i32) -> Option<&'static [(u8, u8)]> {
    Some(match value {
        0x000 => NONE,
        0x020 => &[(5, 0x83)],
        0x040 => &[(6, 0x83)],
        0x060 => &[(5, 0x83), (6, 0x8B)],
        0x010 => &[(4, 0x83)],
        0x030 => &[(4, 0x83), (5, 0x93)],
        0x070 => &[(4, 0x83), (5, 0x93), (6, 0x9B)],
        _ => return None,
    })
}

/* Every exported function preserves the original Nitro enum-width C ABI. */

#[allow(non_snake_case)]
/// Assigna bancos físicos aos backgrounds do engine principal usando o enum Nitro `GXVRamBG`.
#[unsafe(export_name = "GX_SetBankForBG")]
pub extern "C" fn gx_set_bank_for_bg(value: i32) {
    set_vram_bank_group(VramBankGroup::Bg, bg_mapping(value));
}
#[allow(non_snake_case)]
/// Mapeia bancos de paleta estendida de background do engine principal.
#[unsafe(export_name = "GX_SetBankForBGExtPltt")]
pub extern "C" fn gx_set_bank_for_bg_ext_pltt(value: i32) {
    set_vram_bank_group(VramBankGroup::BgExtPltt, bg_ext_pltt_mapping(value));
}
#[allow(non_snake_case)]
/// Mapeia bancos de background do engine secundário.
#[unsafe(export_name = "GX_SetBankForSubBG")]
pub extern "C" fn gx_set_bank_for_sub_bg(value: i32) {
    set_vram_bank_group(VramBankGroup::SubBg, sub_bg_mapping(value));
}
#[allow(non_snake_case)]
/// Mapeia a paleta estendida de background do engine secundário.
#[unsafe(export_name = "GX_SetBankForSubBGExtPltt")]
pub extern "C" fn gx_set_bank_for_sub_bg_ext_pltt(value: i32) {
    set_vram_bank_group(VramBankGroup::SubBgExtPltt, sub_bg_ext_pltt_mapping(value));
}
#[allow(non_snake_case)]
/// Mapeia bancos de tiles OBJ do engine principal.
#[unsafe(export_name = "GX_SetBankForOBJ")]
pub extern "C" fn gx_set_bank_for_obj(value: i32) {
    set_vram_bank_group(VramBankGroup::Obj, obj_mapping(value));
}
#[allow(non_snake_case)]
/// Mapeia paletas estendidas OBJ do engine principal.
#[unsafe(export_name = "GX_SetBankForOBJExtPltt")]
pub extern "C" fn gx_set_bank_for_obj_ext_pltt(value: i32) {
    set_vram_bank_group(VramBankGroup::ObjExtPltt, obj_ext_pltt_mapping(value));
}
#[allow(non_snake_case)]
/// Mapeia bancos de tiles OBJ do engine secundário.
#[unsafe(export_name = "GX_SetBankForSubOBJ")]
pub extern "C" fn gx_set_bank_for_sub_obj(value: i32) {
    set_vram_bank_group(VramBankGroup::SubObj, sub_obj_mapping(value));
}
#[allow(non_snake_case)]
/// Mapeia a paleta estendida OBJ do engine secundário.
#[unsafe(export_name = "GX_SetBankForSubOBJExtPltt")]
pub extern "C" fn gx_set_bank_for_sub_obj_ext_pltt(value: i32) {
    set_vram_bank_group(
        VramBankGroup::SubObjExtPltt,
        sub_obj_ext_pltt_mapping(value),
    );
}
#[allow(non_snake_case)]
/// Mapeia bancos de memória VRAM para texturas 3D.
#[unsafe(export_name = "GX_SetBankForTex")]
pub extern "C" fn gx_set_bank_for_tex(value: i32) {
    set_vram_bank_group(VramBankGroup::Tex, tex_mapping(value));
}
#[allow(non_snake_case)]
/// Mapeia bancos de memória VRAM para paletas de textura 3D.
#[unsafe(export_name = "GX_SetBankForTexPltt")]
pub extern "C" fn gx_set_bank_for_tex_pltt(value: i32) {
    set_vram_bank_group(VramBankGroup::TexPltt, tex_pltt_mapping(value));
}

#[allow(non_snake_case)]
/// Move para LCDC os bancos atualmente atribuídos ao background principal e retorna a máscara Nitro anterior.
#[unsafe(export_name = "GX_ResetBankForBG")]
pub extern "C" fn gx_reset_bank_for_bg() -> i32 {
    reset_vram_bank_group_ffi(VramBankGroup::Bg)
}
#[allow(non_snake_case)]
/// Move para LCDC os bancos atualmente atribuídos à paleta BG principal e retorna a máscara Nitro anterior.
#[unsafe(export_name = "GX_ResetBankForBGExtPltt")]
pub extern "C" fn gx_reset_bank_for_bg_ext_pltt() -> i32 {
    reset_vram_bank_group_ffi(VramBankGroup::BgExtPltt)
}
#[allow(non_snake_case)]
/// Move para LCDC os bancos atualmente atribuídos ao background secundário e retorna a máscara Nitro anterior.
#[unsafe(export_name = "GX_ResetBankForSubBG")]
pub extern "C" fn gx_reset_bank_for_sub_bg() -> i32 {
    reset_vram_bank_group_ffi(VramBankGroup::SubBg)
}
#[allow(non_snake_case)]
/// Move para LCDC o banco da paleta BG secundária e retorna a máscara Nitro anterior.
#[unsafe(export_name = "GX_ResetBankForSubBGExtPltt")]
pub extern "C" fn gx_reset_bank_for_sub_bg_ext_pltt() -> i32 {
    reset_vram_bank_group_ffi(VramBankGroup::SubBgExtPltt)
}
#[allow(non_snake_case)]
/// Move para LCDC os bancos atualmente atribuídos a OBJ principal e retorna a máscara Nitro anterior.
#[unsafe(export_name = "GX_ResetBankForOBJ")]
pub extern "C" fn gx_reset_bank_for_obj() -> i32 {
    reset_vram_bank_group_ffi(VramBankGroup::Obj)
}
#[allow(non_snake_case)]
/// Move para LCDC os bancos atualmente atribuídos à paleta OBJ principal e retorna a máscara Nitro anterior.
#[unsafe(export_name = "GX_ResetBankForOBJExtPltt")]
pub extern "C" fn gx_reset_bank_for_obj_ext_pltt() -> i32 {
    reset_vram_bank_group_ffi(VramBankGroup::ObjExtPltt)
}
#[allow(non_snake_case)]
/// Move para LCDC os bancos atualmente atribuídos a OBJ secundário e retorna a máscara Nitro anterior.
#[unsafe(export_name = "GX_ResetBankForSubOBJ")]
pub extern "C" fn gx_reset_bank_for_sub_obj() -> i32 {
    reset_vram_bank_group_ffi(VramBankGroup::SubObj)
}
#[allow(non_snake_case)]
/// Move para LCDC o banco da paleta OBJ secundária e retorna a máscara Nitro anterior.
#[unsafe(export_name = "GX_ResetBankForSubOBJExtPltt")]
pub extern "C" fn gx_reset_bank_for_sub_obj_ext_pltt() -> i32 {
    reset_vram_bank_group_ffi(VramBankGroup::SubObjExtPltt)
}
#[allow(non_snake_case)]
/// Move para LCDC os bancos de textura 3D e retorna a máscara Nitro anterior.
#[unsafe(export_name = "GX_ResetBankForTex")]
pub extern "C" fn gx_reset_bank_for_tex() -> i32 {
    reset_vram_bank_group_ffi(VramBankGroup::Tex)
}
#[allow(non_snake_case)]
/// Move para LCDC os bancos de paleta de textura 3D e retorna a máscara Nitro anterior.
#[unsafe(export_name = "GX_ResetBankForTexPltt")]
pub extern "C" fn gx_reset_bank_for_tex_pltt() -> i32 {
    reset_vram_bank_group_ffi(VramBankGroup::TexPltt)
}

/// Máscara Nitro atual de um grupo de bancos, lida direto do VRAMCNT do guest.
///
/// O valor do enum `GXVRam*` do NitroSDK é a própria máscara de bancos
/// (A=0x001 ... I=0x100), então a máscara dos bancos habilitados e atribuídos
/// ao grupo é o valor que `GX_GetBankFor*` devolve. Sem sessão ARM9 ligada
/// devolve 0 (nenhum banco) e conta uma falha.
fn get_vram_bank_group_mask(group: VramBankGroup) -> i32 {
    let result = with_active_session_mut(|session, domain| {
        if domain != GuestMemoryDomain::Arm9 {
            return None;
        }
        let mut mask = 0_u16;
        for bank in 0..9 {
            let control = read_vram_bank_control(session, bank)?;
            if group.owns(bank, control) {
                mask |= 1 << bank;
            }
        }
        Some(mask)
    });
    match result {
        Some(Some(mask)) => i32::from(mask),
        Some(None) | None => {
            API_FAILURES.fetch_add(1, Ordering::Relaxed);
            0
        }
    }
}

#[allow(non_snake_case)]
/// Máscara Nitro dos bancos atribuídos ao background principal.
#[unsafe(export_name = "GX_GetBankForBG")]
pub extern "C" fn gx_get_bank_for_bg() -> i32 {
    get_vram_bank_group_mask(VramBankGroup::Bg)
}
#[allow(non_snake_case)]
/// Máscara Nitro dos bancos de paleta estendida de background principal.
#[unsafe(export_name = "GX_GetBankForBGExtPltt")]
pub extern "C" fn gx_get_bank_for_bg_ext_pltt() -> i32 {
    get_vram_bank_group_mask(VramBankGroup::BgExtPltt)
}
#[allow(non_snake_case)]
/// Máscara Nitro dos bancos de background do engine secundário.
#[unsafe(export_name = "GX_GetBankForSubBG")]
pub extern "C" fn gx_get_bank_for_sub_bg() -> i32 {
    get_vram_bank_group_mask(VramBankGroup::SubBg)
}
#[allow(non_snake_case)]
/// Máscara Nitro da paleta estendida de background secundário.
#[unsafe(export_name = "GX_GetBankForSubBGExtPltt")]
pub extern "C" fn gx_get_bank_for_sub_bg_ext_pltt() -> i32 {
    get_vram_bank_group_mask(VramBankGroup::SubBgExtPltt)
}
#[allow(non_snake_case)]
/// Máscara Nitro dos bancos de tiles OBJ do engine principal.
#[unsafe(export_name = "GX_GetBankForOBJ")]
pub extern "C" fn gx_get_bank_for_obj() -> i32 {
    get_vram_bank_group_mask(VramBankGroup::Obj)
}
#[allow(non_snake_case)]
/// Máscara Nitro das paletas estendidas OBJ do engine principal.
#[unsafe(export_name = "GX_GetBankForOBJExtPltt")]
pub extern "C" fn gx_get_bank_for_obj_ext_pltt() -> i32 {
    get_vram_bank_group_mask(VramBankGroup::ObjExtPltt)
}
#[allow(non_snake_case)]
/// Máscara Nitro dos bancos de tiles OBJ do engine secundário.
#[unsafe(export_name = "GX_GetBankForSubOBJ")]
pub extern "C" fn gx_get_bank_for_sub_obj() -> i32 {
    get_vram_bank_group_mask(VramBankGroup::SubObj)
}
#[allow(non_snake_case)]
/// Máscara Nitro da paleta estendida OBJ do engine secundário.
#[unsafe(export_name = "GX_GetBankForSubOBJExtPltt")]
pub extern "C" fn gx_get_bank_for_sub_obj_ext_pltt() -> i32 {
    get_vram_bank_group_mask(VramBankGroup::SubObjExtPltt)
}
#[allow(non_snake_case)]
/// Máscara Nitro dos bancos de textura 3D.
#[unsafe(export_name = "GX_GetBankForTex")]
pub extern "C" fn gx_get_bank_for_tex() -> i32 {
    get_vram_bank_group_mask(VramBankGroup::Tex)
}
#[allow(non_snake_case)]
/// Máscara Nitro dos bancos de paleta de textura 3D.
#[unsafe(export_name = "GX_GetBankForTexPltt")]
pub extern "C" fn gx_get_bank_for_tex_pltt() -> i32 {
    get_vram_bank_group_mask(VramBankGroup::TexPltt)
}

#[cfg(test)]
mod tests {
    use super::{
        gx_get_bank_for_bg, gx_get_bank_for_obj, gx_get_bank_for_obj_ext_pltt,
        gx_get_bank_for_sub_obj, gx_get_bank_for_tex, gx_reset_bank_for_bg, gx_set_bank_for_bg,
        gx_set_bank_for_obj, gx_set_bank_for_sub_obj, gx_vram_lcdc_api_failure_count,
        read_vram_bank_control,
    };
    use crate::ds_address_ffi::{bind_ds_address_api, with_active_session_mut};
    use crate::guest_memory::{GuestMemoryDomain, GuestMemorySession};
    use std::sync::{Mutex, MutexGuard};

    // API_FAILURES é um contador global de processo. Serializar as fixtures
    // deste módulo torna as comparações antes/depois determinísticas.
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn lock_test_state() -> MutexGuard<'static, ()> {
        TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[test]
    fn bg_bank_assignment_and_reset_update_the_guest_vramcnt_registers() {
        let _guard = lock_test_state();
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);

        gx_set_bank_for_bg(0x003);

        let mapped = with_active_session_mut(|active, _| {
            [
                read_vram_bank_control(active, 0).expect("VRAMCNT_A deve ser legível"),
                read_vram_bank_control(active, 1).expect("VRAMCNT_B deve ser legível"),
                read_vram_bank_control(active, 2).expect("VRAMCNT_C deve ser legível"),
            ]
        })
        .expect("sessão ARM9 deve permanecer vinculada");
        assert_eq!(mapped, [0x81, 0x89, 0x00]);

        assert_eq!(gx_reset_bank_for_bg(), 0x003);

        let reset = with_active_session_mut(|active, _| {
            [
                read_vram_bank_control(active, 0).expect("VRAMCNT_A deve ser legível"),
                read_vram_bank_control(active, 1).expect("VRAMCNT_B deve ser legível"),
                read_vram_bank_control(active, 2).expect("VRAMCNT_C deve ser legível"),
            ]
        })
        .expect("sessão ARM9 deve permanecer vinculada");
        assert_eq!(reset, [0x80, 0x80, 0x00]);
    }

    #[test]
    fn extended_palette_and_texture_bank_apis_toggle_nitro_control_bits() {
        let _guard = lock_test_state();
        use super::{
            DISP3DCNT, DISP3DCNT_TEXTURE_MAPPING_ENABLE, DISPCNT_BG_EXT_PALETTE, SUB_DISPCNT,
            gx_set_bank_for_sub_bg_ext_pltt, gx_set_bank_for_tex,
        };
        use crate::guest_memory::GuestAddress;

        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);

        gx_set_bank_for_sub_bg_ext_pltt(0x080);
        let sub_display = with_active_session_mut(|active, _| {
            active
                .read_u32_le(GuestMemoryDomain::Arm9, GuestAddress::new(SUB_DISPCNT))
                .expect("SUB_DISPCNT deve ser legível")
        })
        .expect("sessão ARM9 deve permanecer vinculada");
        assert_ne!(sub_display & DISPCNT_BG_EXT_PALETTE, 0);

        gx_set_bank_for_sub_bg_ext_pltt(0x000);
        let sub_display = with_active_session_mut(|active, _| {
            active
                .read_u32_le(GuestMemoryDomain::Arm9, GuestAddress::new(SUB_DISPCNT))
                .expect("SUB_DISPCNT deve ser legível")
        })
        .expect("sessão ARM9 deve permanecer vinculada");
        assert_eq!(sub_display & DISPCNT_BG_EXT_PALETTE, 0);

        gx_set_bank_for_tex(0x001);
        let texture_control = with_active_session_mut(|active, _| {
            active
                .read_u16_le(GuestMemoryDomain::Arm9, GuestAddress::new(DISP3DCNT))
                .expect("DISP3DCNT deve ser legível")
        })
        .expect("sessão ARM9 deve permanecer vinculada");
        assert_ne!(texture_control & DISP3DCNT_TEXTURE_MAPPING_ENABLE, 0);

        gx_set_bank_for_tex(0x000);
        let texture_control = with_active_session_mut(|active, _| {
            active
                .read_u16_le(GuestMemoryDomain::Arm9, GuestAddress::new(DISP3DCNT))
                .expect("DISP3DCNT deve ser legível")
        })
        .expect("sessão ARM9 deve permanecer vinculada");
        assert_eq!(texture_control & DISP3DCNT_TEXTURE_MAPPING_ENABLE, 0);
    }

    #[test]
    fn three_d_texture_upload_ffi_rejects_unmapped_views_and_writes_mapped_banks() {
        let _guard = lock_test_state();
        use super::{g3d_texture_vram_range_mapped, g3d_texture_vram_write, gx_set_bank_for_tex};

        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let bytes = [0x13_u8, 0x27, 0x39, 0x4B];

        assert_eq!(g3d_texture_vram_range_mapped(0, bytes.len() as u32), 0);
        // Bank A, texture slot zero. VRAMCNT and the texture view share state
        // within this same guest session.
        gx_set_bank_for_tex(0x001);
        assert_eq!(g3d_texture_vram_range_mapped(0, bytes.len() as u32), 1);

        // SAFETY: bytes is a live aligned stack array and the FFI consumes it
        // synchronously without retaining the pointer.
        let written = unsafe { g3d_texture_vram_write(0, bytes.as_ptr(), bytes.len() as u32) };
        assert_eq!(written, 1);

        let snapshot = with_active_session_mut(|active, _| active.vram_memory_snapshot())
            .expect("session remains bound");
        let mut observed = [0_u8; 4];
        assert!(snapshot.read_view(
            arkeon_ds_services::DsVramView::TextureData,
            0,
            &mut observed,
        ));
        assert_eq!(observed, bytes);

        // A write crossing from mapped slot zero into unmapped slot one fails
        // atomically; no prefix is accepted.
        let before = gx_vram_lcdc_api_failure_count();
        // SAFETY: bytes remains a live array and the adapter only reads four bytes.
        let rejected =
            unsafe { g3d_texture_vram_write(0x1_FFFE, bytes.as_ptr(), bytes.len() as u32) };
        assert_eq!(rejected, 0);
        assert!(gx_vram_lcdc_api_failure_count() > before);
    }

    #[test]
    fn three_d_texture_palette_upload_ffi_uses_only_the_palette_view() {
        let _guard = lock_test_state();
        use super::{
            g3d_texture_palette_vram_range_mapped, g3d_texture_palette_vram_write,
            gx_set_bank_for_tex_pltt,
        };

        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let palette = [0x10_u8, 0x20, 0x30, 0x40];

        assert_eq!(
            g3d_texture_palette_vram_range_mapped(0, palette.len() as u32),
            0
        );
        gx_set_bank_for_tex_pltt(0x010); // Bank E, palette segment zero.
        assert_eq!(
            g3d_texture_palette_vram_range_mapped(0, palette.len() as u32),
            1
        );
        // SAFETY: palette is a live stack array consumed synchronously.
        let palette_written =
            unsafe { g3d_texture_palette_vram_write(0, palette.as_ptr(), palette.len() as u32) };
        assert_eq!(palette_written, 1);

        let snapshot = with_active_session_mut(|active, _| active.vram_memory_snapshot())
            .expect("session remains bound");
        let mut observed = [0_u8; 4];
        assert!(snapshot.read_view(
            arkeon_ds_services::DsVramView::TexturePalette,
            0,
            &mut observed,
        ));
        assert_eq!(observed, palette);
    }

    #[test]
    fn gx_load_tex_uses_the_mapped_texture_slot_synchronously() {
        let _guard = lock_test_state();
        use super::{gx_begin_load_tex, gx_end_load_tex, gx_load_tex, gx_set_bank_for_tex};
        use arkeon_ds_services::DsVramView;

        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let source = [0x91_u8, 0x82, 0x73, 0x64, 0x55, 0x46, 0x37, 0x28];

        gx_set_bank_for_tex(0x001); // VRAM A, first 128 KiB texture segment.
        gx_begin_load_tex();
        // SAFETY: source is a live eight-byte array and the transfer is synchronous.
        unsafe { gx_load_tex(source.as_ptr(), 4, source.len() as u32) };
        gx_end_load_tex();

        let snapshot = with_active_session_mut(|active, _| active.vram_memory_snapshot())
            .expect("session remains bound");
        let mut observed = [0_u8; 8];
        assert!(snapshot.read_view(DsVramView::TextureData, 4, &mut observed));
        assert_eq!(observed, source);
    }

    #[test]
    fn gx_load_tex_rejects_unaligned_or_unmapped_ranges_without_partial_writes() {
        let _guard = lock_test_state();
        use super::{gx_load_tex, gx_set_bank_for_tex, gx_vram_lcdc_api_failure_count};
        use arkeon_ds_services::DsVramView;

        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let source = [0xA1_u8, 0xB2, 0xC3, 0xD4, 0xE5, 0xF6, 0x17, 0x28];
        gx_set_bank_for_tex(0x001);

        let before = gx_vram_lcdc_api_failure_count();
        // SAFETY: source remains live for each synchronous call.
        unsafe {
            gx_load_tex(source.as_ptr(), 2, source.len() as u32);
            gx_load_tex(source.as_ptr(), 0x1_FFFC, source.len() as u32);
        }
        assert!(gx_vram_lcdc_api_failure_count() >= before + 2);

        let snapshot = with_active_session_mut(|active, _| active.vram_memory_snapshot())
            .expect("session remains bound");
        let mut observed = [0xFF_u8; 8];
        assert!(snapshot.read_view(DsVramView::TextureData, 0x1_FFFC, &mut observed));
        assert_eq!(observed, [0; 8]);
    }

    #[test]
    fn gx_load_tex_pltt_uses_the_mapped_palette_slot_synchronously() {
        let _guard = lock_test_state();
        use super::{
            gx_begin_load_tex_pltt, gx_end_load_tex_pltt, gx_load_tex_pltt,
            gx_set_bank_for_tex_pltt,
        };
        use arkeon_ds_services::DsVramView;

        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let source = [0x0F_u8, 0x1E, 0x2D, 0x3C, 0x4B, 0x5A, 0x69, 0x78];

        gx_set_bank_for_tex_pltt(0x010); // VRAM E, first 16 KiB palette segment.
        gx_begin_load_tex_pltt();
        // SAFETY: source is a live eight-byte array and the transfer is synchronous.
        unsafe { gx_load_tex_pltt(source.as_ptr(), 8, source.len() as u32) };
        gx_end_load_tex_pltt();

        let snapshot = with_active_session_mut(|active, _| active.vram_memory_snapshot())
            .expect("session remains bound");
        let mut observed = [0_u8; 8];
        assert!(snapshot.read_view(DsVramView::TexturePalette, 8, &mut observed));
        assert_eq!(observed, source);
    }

    #[test]
    fn gx_load_tex_pltt_rejects_unaligned_or_unmapped_ranges() {
        let _guard = lock_test_state();
        use super::{gx_load_tex_pltt, gx_set_bank_for_tex_pltt, gx_vram_lcdc_api_failure_count};

        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let source = [0x11_u8, 0x22, 0x33, 0x44];
        gx_set_bank_for_tex_pltt(0x010);

        let before = gx_vram_lcdc_api_failure_count();
        // SAFETY: source remains live for each synchronous call.
        unsafe {
            gx_load_tex_pltt(source.as_ptr(), 2, source.len() as u32);
            gx_load_tex_pltt(source.as_ptr(), 0x3_FFFC, source.len() as u32);
        }
        assert!(gx_vram_lcdc_api_failure_count() >= before + 2);
    }

    #[test]
    fn nns_g3d_uploads_normal_compressed_and_palette_bytes_to_the_bound_vram_views() {
        let _guard = lock_test_state();
        use super::{gx_set_bank_for_tex, gx_set_bank_for_tex_pltt};
        use arkeon_ds_services::DsVramView;

        unsafe extern "C" {
            fn Arkeon_Pokeplatinum_NnsG3dTextureUploadProbe() -> i32;
        }

        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);

        // A/B provide 256 KiB of texture space for the normal, 4x4 and
        // remapped 4x4 index streams. E is the valid single-bank texture-
        // palette mapping (0x010); 0x050 is not a Nitro GXVRamTexPltt enum.
        gx_set_bank_for_tex(0x003);
        gx_set_bank_for_tex_pltt(0x010);

        // SAFETY: the C probe owns its synthetic TEX0 buffers on its stack.
        // It calls the NNS loader synchronously while this ARM9 VRAM binding
        // remains active, and does not retain any pointer after returning.
        let status = unsafe { Arkeon_Pokeplatinum_NnsG3dTextureUploadProbe() };
        assert_eq!(
            status, 0,
            "NNS texture upload probe failed at stage {status}"
        );

        let snapshot = with_active_session_mut(|active, _| active.vram_memory_snapshot())
            .expect("session remains bound");

        let normal: [u8; 16] = core::array::from_fn(|index| 0x10 + index as u8);
        let compressed: [u8; 16] = core::array::from_fn(|index| 0x30 + index as u8);
        let compressed_indices: [u8; 8] = core::array::from_fn(|index| 0x50 + index as u8);
        let palette: [u8; 8] = core::array::from_fn(|index| 0x70 + index as u8);

        let mut observed_normal = [0_u8; 16];
        let mut observed_compressed = [0_u8; 16];
        let mut observed_indices = [0_u8; 8];
        let mut observed_palette = [0_u8; 8];
        let mut invalid_texture_target = [0xFF_u8; 16];
        let mut invalid_palette_target = [0xFF_u8; 8];

        assert!(snapshot.read_view(DsVramView::TextureData, 0x10, &mut observed_normal));
        assert!(snapshot.read_view(DsVramView::TextureData, 0x100, &mut observed_compressed));
        assert!(snapshot.read_view(DsVramView::TextureData, 0x20080, &mut observed_indices));
        assert!(snapshot.read_view(DsVramView::TexturePalette, 0x20, &mut observed_palette));
        assert!(snapshot.read_view(DsVramView::TextureData, 0x40, &mut invalid_texture_target));
        assert!(snapshot.read_view(
            DsVramView::TexturePalette,
            0x60,
            &mut invalid_palette_target
        ));

        assert_eq!(observed_normal, normal);
        assert_eq!(observed_compressed, compressed);
        assert_eq!(observed_indices, compressed_indices);
        assert_eq!(observed_palette, palette);
        assert_eq!(invalid_texture_target, [0; 16]);
        assert_eq!(invalid_palette_target, [0; 8]);
    }

    #[test]
    fn unsupported_texture_palette_bank_enum_does_not_create_a_mapping() {
        let _guard = lock_test_state();
        use super::{
            g3d_texture_palette_vram_range_mapped, gx_set_bank_for_tex_pltt,
            gx_vram_lcdc_api_failure_count,
        };

        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);

        let before = gx_vram_lcdc_api_failure_count();
        gx_set_bank_for_tex_pltt(0x050); // Not a Nitro GXVRamTexPltt enum.
        assert_eq!(gx_vram_lcdc_api_failure_count(), before + 1);
        assert_eq!(g3d_texture_palette_vram_range_mapped(0, 16), 0);

        gx_set_bank_for_tex_pltt(0x010); // VRAM E, a valid palette mapping.
        assert_eq!(g3d_texture_palette_vram_range_mapped(0, 16), 1);
    }

    #[test]
    fn unsupported_bg_bank_enum_fails_without_changing_vramcnt() {
        let _guard = lock_test_state();
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let before = gx_vram_lcdc_api_failure_count();

        gx_set_bank_for_bg(0x100);

        let controls = with_active_session_mut(|active, _| {
            [
                read_vram_bank_control(active, 0).expect("VRAMCNT_A deve ser legível"),
                read_vram_bank_control(active, 1).expect("VRAMCNT_B deve ser legível"),
            ]
        })
        .expect("sessão ARM9 deve permanecer vinculada");
        assert_eq!(controls, [0, 0]);
        assert!(gx_vram_lcdc_api_failure_count() > before);
    }

    #[test]
    fn bank_getters_report_the_nitro_mask_of_each_group_from_vramcnt() {
        let _guard = lock_test_state();
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let failures = gx_vram_lcdc_api_failure_count();

        // Nada atribuído: todos os grupos vazios.
        assert_eq!(gx_get_bank_for_obj(), 0);
        assert_eq!(gx_get_bank_for_sub_obj(), 0);

        // 256 KiB: bancos A+B como OBJ principal (GX_VRAM_OBJ_256_AB = 0x003).
        gx_set_bank_for_obj(0x003);
        // 128 KiB: banco D como OBJ secundário (GX_VRAM_SUB_OBJ_128_D = 0x008).
        gx_set_bank_for_sub_obj(0x008);
        assert_eq!(gx_get_bank_for_obj(), 0x003);
        assert_eq!(gx_get_bank_for_sub_obj(), 0x008);

        // Grupos distintos não se contaminam.
        assert_eq!(gx_get_bank_for_bg(), 0);
        assert_eq!(gx_get_bank_for_tex(), 0);
        assert_eq!(gx_get_bank_for_obj_ext_pltt(), 0);

        // Reatribuir substitui a máscara anterior do grupo (E+F+G = 0x070).
        gx_set_bank_for_obj(0x070);
        assert_eq!(gx_get_bank_for_obj(), 0x070);
        assert_eq!(gx_get_bank_for_sub_obj(), 0x008);

        assert_eq!(gx_vram_lcdc_api_failure_count(), failures);
    }

    #[test]
    fn bank_getters_without_a_session_return_no_banks_and_count_a_failure() {
        let _guard = lock_test_state();
        let failures = gx_vram_lcdc_api_failure_count();

        assert_eq!(gx_get_bank_for_obj(), 0);

        assert_eq!(gx_vram_lcdc_api_failure_count(), failures + 1);
    }
}
