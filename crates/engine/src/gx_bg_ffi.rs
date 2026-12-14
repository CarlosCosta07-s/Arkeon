//! APIs Nitro GX para configuração 2D e brilho mestre sobre o MMIO ARM9.
//!
//! Este módulo escreve os registradores de estado dos engines 2D. Cópia de
//! tiles/tilemaps, transferências DMA, scanout e rasterização são serviços
//! separados e não são simulados por estas funções.

use core::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::ds_address_ffi::with_active_session_mut;
use crate::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};

const MAIN_DISPCNT: u32 = 0x0400_0000;
const MAIN_DISPSTAT: u32 = 0x0400_0004;
const MAIN_VCOUNT: u32 = 0x0400_0006;
const SUB_DISPCNT: u32 = 0x0400_1000;
const DISPSTAT_HBLK_MASK: u16 = 0x0002;
const DISPSTAT_HBI_MASK: u16 = 0x0010;
const DISPSTAT_VBI_MASK: u16 = 0x0008;
const VCOUNT_MASK: u16 = 0x01FF;
const MAIN_BG_CNT_BASE: u32 = 0x0400_0008;
const SUB_BG_CNT_BASE: u32 = 0x0400_1008;
const MAIN_BG_OFFSET_BASE: u32 = 0x0400_0010;
const SUB_BG_OFFSET_BASE: u32 = 0x0400_1010;
const MAIN_BLDCNT: u32 = 0x0400_0050;
const SUB_BLDCNT: u32 = 0x0400_1050;
const MAIN_MASTER_BRIGHT: u32 = 0x0400_006C;
const SUB_MASTER_BRIGHT: u32 = 0x0400_106C;
const MAIN_WIN0H: u32 = 0x0400_0040;
const MAIN_WIN1H: u32 = 0x0400_0042;
const MAIN_WININ: u32 = 0x0400_0048;
const MAIN_WINOUT: u32 = 0x0400_004A;
const SUB_WIN0H: u32 = 0x0400_1040;
const SUB_WIN1H: u32 = 0x0400_1042;
const SUB_WININ: u32 = 0x0400_1048;
const SUB_WINOUT: u32 = 0x0400_104A;
const DISPCNT_WINDOW_MASK: u32 = 0x0000_E000;
const WINDOW_VISIBLE_MASK: i32 = 0x07;
const WINDOW_PLANE_MASK: i32 = 0x1F;
const WINDOW_REGION_MASK: i32 = 0x3F;
const WINDOW_EFFECT_MASK: u16 = 0x20;
const MASTER_BRIGHT_MODE_UP: u16 = 1 << 14;
const MASTER_BRIGHT_MODE_DOWN: u16 = 2 << 14;
const BLEND_ALPHA_EFFECT: u16 = 0x0040;
const BLEND_BRIGHTEN_EFFECT: u16 = 0x0080;
const BLEND_DARKEN_EFFECT: u16 = 0x00C0;

const BG_CNT_PRESERVE_MASK: u16 = 0x0043; // priority[1:0] + mosaic[6]
const BG_CNT_PRIORITY_MASK: u16 = 0x0003;
const BG_CNT_MOSAIC_MASK: u16 = 0x0040;
const BG_CNT_CHAR_BASE_SHIFT: u32 = 2;
const BG_CNT_COLOR_MODE_SHIFT: u32 = 7;
const BG_CNT_SCREEN_BASE_SHIFT: u32 = 8;
const BG_CNT_EXT_PALETTE_SLOT_SHIFT: u32 = 13;
const BG_CNT_AREA_OVER_SHIFT: u32 = 13;
const BG_CNT_SCREEN_SIZE_SHIFT: u32 = 14;

const DISPCNT_MODE_AND_VRAM_MASK: u32 = 0x000F_0000;
const DISPCNT_BG_MODE_MASK: u32 = 0x0000_0007;
const DISPCNT_BG0_MODE_3D_MASK: u32 = 0x0000_0008;
const DISPCNT_BG_CHAR_OFFSET_MASK: u32 = 0x0700_0000;
const DISPCNT_BG_SCREEN_OFFSET_MASK: u32 = 0x3800_0000;

static BG_API_FAILURES: AtomicU64 = AtomicU64::new(0);

/// Número acumulado de chamadas GX BG inválidas ou sem binding ARM9.
#[must_use]
pub fn gx_bg_api_failure_count() -> u64 {
    BG_API_FAILURES.load(Ordering::Acquire)
}

fn record_bg_failure() {
    BG_API_FAILURES.fetch_add(1, Ordering::Relaxed);
}

fn read_u16(session: &GuestMemorySession, address: u32) -> Option<u16> {
    session
        .read_u16_le(GuestMemoryDomain::Arm9, GuestAddress::new(address))
        .ok()
}

fn write_u16(session: &mut GuestMemorySession, address: u32, value: u16) -> bool {
    session
        .write_u16_le(GuestMemoryDomain::Arm9, GuestAddress::new(address), value)
        .is_ok()
}

fn read_u32(session: &GuestMemorySession, address: u32) -> Option<u32> {
    session
        .read_u32_le(GuestMemoryDomain::Arm9, GuestAddress::new(address))
        .ok()
}

fn write_u32(session: &mut GuestMemorySession, address: u32, value: u32) -> bool {
    session
        .write_u32_le(GuestMemoryDomain::Arm9, GuestAddress::new(address), value)
        .is_ok()
}

fn update_u16(address: u32, update: impl FnOnce(u16) -> u16) -> bool {
    with_active_session_mut(|session, domain| {
        if domain != GuestMemoryDomain::Arm9 {
            return false;
        }
        let Some(current) = read_u16(session, address) else {
            return false;
        };
        write_u16(session, address, update(current))
    })
    .unwrap_or(false)
}

fn read_active_u16(address: u32) -> Option<u16> {
    with_active_session_mut(|session, domain| {
        if domain != GuestMemoryDomain::Arm9 {
            return None;
        }
        read_u16(session, address)
    })
    .flatten()
}

fn set_dispstat_interrupt(mask: u16, enabled: bool) -> i32 {
    let mut previous = None;
    let success = with_active_session_mut(|session, domain| {
        if domain != GuestMemoryDomain::Arm9 {
            return false;
        }
        let Some(current) = read_u16(session, MAIN_DISPSTAT) else {
            return false;
        };
        previous = Some(current & mask);
        let updated = if enabled {
            current | mask
        } else {
            current & !mask
        };
        write_u16(session, MAIN_DISPSTAT, updated)
    })
    .unwrap_or(false);

    if !success {
        record_bg_failure();
        return 0;
    }

    i32::from(previous.unwrap_or_default())
}

fn update_u32(address: u32, update: impl FnOnce(u32) -> u32) -> bool {
    with_active_session_mut(|session, domain| {
        if domain != GuestMemoryDomain::Arm9 {
            return false;
        }
        let Some(current) = read_u32(session, address) else {
            return false;
        };
        write_u32(session, address, update(current))
    })
    .unwrap_or(false)
}

fn bg_cnt_address(sub_engine: bool, bg: u32) -> u32 {
    let base = if sub_engine {
        SUB_BG_CNT_BASE
    } else {
        MAIN_BG_CNT_BASE
    };
    base + bg * 2
}

fn bg_offset_address(sub_engine: bool, bg: u32) -> u32 {
    let base = if sub_engine {
        SUB_BG_OFFSET_BASE
    } else {
        MAIN_BG_OFFSET_BASE
    };
    base + bg * 4
}

fn set_bg_control(sub_engine: bool, bg: u32, fields: Option<u16>) {
    let Some(fields) = fields else {
        record_bg_failure();
        return;
    };
    let address = bg_cnt_address(sub_engine, bg);
    if !update_u16(address, |current| (current & BG_CNT_PRESERVE_MASK) | fields) {
        record_bg_failure();
    }
}

fn bg_text_fields(
    size: i32,
    color_mode: i32,
    screen_base: i32,
    char_base: i32,
    ext_palette_slot: Option<i32>,
) -> Option<u16> {
    if !(0..=3).contains(&size)
        || !(0..=1).contains(&color_mode)
        || !(0..=31).contains(&screen_base)
        || !(0..=15).contains(&char_base)
        || ext_palette_slot.is_some_and(|slot| !(0..=1).contains(&slot))
    {
        return None;
    }

    Some(
        ((size as u16) << BG_CNT_SCREEN_SIZE_SHIFT)
            | ((color_mode as u16) << BG_CNT_COLOR_MODE_SHIFT)
            | ((screen_base as u16) << BG_CNT_SCREEN_BASE_SHIFT)
            | ((char_base as u16) << BG_CNT_CHAR_BASE_SHIFT)
            | (ext_palette_slot.unwrap_or(0) as u16) << BG_CNT_EXT_PALETTE_SLOT_SHIFT,
    )
}

fn bg_affine_fields(size: i32, area_over: i32, screen_base: i32, char_base: i32) -> Option<u16> {
    if !(0..=3).contains(&size)
        || !(0..=1).contains(&area_over)
        || !(0..=31).contains(&screen_base)
        || !(0..=15).contains(&char_base)
    {
        return None;
    }
    Some(
        ((size as u16) << BG_CNT_SCREEN_SIZE_SHIFT)
            | ((area_over as u16) << BG_CNT_AREA_OVER_SHIFT)
            | ((screen_base as u16) << BG_CNT_SCREEN_BASE_SHIFT)
            | ((char_base as u16) << BG_CNT_CHAR_BASE_SHIFT),
    )
}

fn bg_256x16_palette_fields(
    size: i32,
    area_over: i32,
    screen_base: i32,
    char_base: i32,
) -> Option<u16> {
    // The NitroSDK 256x16 palette control reserves bit 2 and uses a 3-bit
    // character base. Its extended mode is zero in the BGxCNT field.
    if !(0..=3).contains(&size)
        || !(0..=1).contains(&area_over)
        || !(0..=31).contains(&screen_base)
        || !(0..=7).contains(&char_base)
    {
        return None;
    }
    Some(
        ((size as u16) << BG_CNT_SCREEN_SIZE_SHIFT)
            | ((area_over as u16) << BG_CNT_AREA_OVER_SHIFT)
            | ((screen_base as u16) << BG_CNT_SCREEN_BASE_SHIFT)
            | ((char_base as u16) << BG_CNT_CHAR_BASE_SHIFT),
    )
}

fn set_bg_priority(sub_engine: bool, bg: u32, priority: i32) {
    if !(0..=3).contains(&priority) {
        record_bg_failure();
        return;
    }
    let address = bg_cnt_address(sub_engine, bg);
    if !update_u16(address, |current| {
        (current & !BG_CNT_PRIORITY_MASK) | priority as u16
    }) {
        record_bg_failure();
    }
}

fn set_bg_mosaic(sub_engine: bool, bg: u32, enabled: bool) {
    let address = bg_cnt_address(sub_engine, bg);
    if !update_u16(address, |current| {
        if enabled {
            current | BG_CNT_MOSAIC_MASK
        } else {
            current & !BG_CNT_MOSAIC_MASK
        }
    }) {
        record_bg_failure();
    }
}

fn set_bg_offset(sub_engine: bool, bg: u32, horizontal: i32, vertical: i32) {
    // NitroSDK masks each coordinate to nine hardware bits.
    let packed = ((horizontal as u32) & 0x01FF) | (((vertical as u32) & 0x01FF) << 16);
    if !with_active_session_mut(|session, domain| {
        domain == GuestMemoryDomain::Arm9
            && write_u32(session, bg_offset_address(sub_engine, bg), packed)
    })
    .unwrap_or(false)
    {
        record_bg_failure();
    }
}

/// Configura o modo gráfico, o modo BG e a atribuição 2D/3D de BG0 no engine principal.
/// Lê o valor bruto de BGxCNT no engine indicado (0=main, 1=sub).
///
/// O valor mantém exatamente os 16 bits Nitro. A interpretação dos bitfields é
/// feita pelo union C compatível com gx_bgcnt.h, evitando duplicar layouts na ABI.
#[allow(non_snake_case)]
#[unsafe(export_name = "Arkeon_GX_ReadBGControl")]
pub extern "C" fn arkeon_gx_read_bg_control(engine: i32, bg: i32) -> u32 {
    if !(0..=1).contains(&engine) || !(0..=3).contains(&bg) {
        record_bg_failure();
        return 0;
    }
    let base = if engine == 0 {
        MAIN_BG_CNT_BASE
    } else {
        SUB_BG_CNT_BASE
    };
    let address = base + (bg as u32) * 2;
    let result = with_active_session_mut(|session, domain| {
        if domain != GuestMemoryDomain::Arm9 {
            return None;
        }
        read_u16(session, address)
    })
    .flatten();

    match result {
        Some(raw) => u32::from(raw),
        None => {
            record_bg_failure();
            0
        }
    }
}

const MAIN_BG_AFFINE_BASE: u32 = 0x0400_0020;
const SUB_BG_AFFINE_BASE: u32 = 0x0400_1020;
const FX32_SHIFT: i32 = 12;
const FX32_ONE: i32 = 1 << FX32_SHIFT;

/// Adapta G2x_SetBGyAffine_ aos registradores guest BG2/BG3.
///
/// A matriz C de quatro fx32 é lida pelo helper de sessão, aceitando memória
/// local host ou um endereço guest válido. Os registradores PA..PD recebem
/// fx16 (fx32 >> 4), seguidos dos centros X/Y em 20.12 >> 4.
#[allow(non_snake_case)]
#[unsafe(export_name = "Arkeon_GX_SetBG_Affine")]
pub extern "C" fn arkeon_gx_set_bg_affine(
    engine: i32,
    bg: i32,
    matrix: *const c_void,
    center_x: i32,
    center_y: i32,
    x1: i32,
    y1: i32,
) {
    if !(0..=1).contains(&engine) || !(2..=3).contains(&bg) || matrix.is_null() {
        record_bg_failure();
        return;
    }

    let result = with_active_session_mut(|session, domain| {
        if domain != GuestMemoryDomain::Arm9 {
            return false;
        }
        let Some(bytes) =
            crate::gx_bg_transfer_ffi::read_source_buffer(session, domain, matrix.cast::<u8>(), 16)
        else {
            return false;
        };

        let mut elements = [0_i32; 4];
        for (index, element) in elements.iter_mut().enumerate() {
            let start = index * 4;
            *element = i32::from_le_bytes([
                bytes[start],
                bytes[start + 1],
                bytes[start + 2],
                bytes[start + 3],
            ]);
        }
        if elements
            .iter()
            .any(|value| *value < -128 * FX32_ONE || *value >= 128 * FX32_ONE)
        {
            return false;
        }

        let [m00, m01, m10, m11] = elements;
        let dx = x1.wrapping_sub(center_x) as i64;
        let dy = y1.wrapping_sub(center_y) as i64;
        let x2 = (i64::from(m00) * dx + i64::from(m01) * dy + (i64::from(center_x) << FX32_SHIFT))
            as i32;
        let y2 = (i64::from(m10) * dx + i64::from(m11) * dy + (i64::from(center_y) << FX32_SHIFT))
            as i32;

        let pa = (m00 >> 4) as i16 as u16;
        let pb = (m01 >> 4) as i16 as u16;
        let pc = (m10 >> 4) as i16 as u16;
        let pd = (m11 >> 4) as i16 as u16;
        let packed = [
            u32::from(pa) | (u32::from(pb) << 16),
            u32::from(pc) | (u32::from(pd) << 16),
            (x2 >> 4) as u32,
            (y2 >> 4) as u32,
        ];

        let base = if engine == 0 {
            MAIN_BG_AFFINE_BASE
        } else {
            SUB_BG_AFFINE_BASE
        };
        let address = base + if bg == 3 { 0x10 } else { 0 };
        let mut register_bytes = [0_u8; 16];
        for (index, value) in packed.into_iter().enumerate() {
            register_bytes[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        session
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(address),
                &register_bytes,
            )
            .is_ok()
    });

    if result != Some(true) {
        record_bg_failure();
    }
}

/// Desativa BLDCNT no engine principal, conforme G2_BlendNone do NitroSDK.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_BlendNone")]
pub extern "C" fn g2_blend_none() {
    if !with_active_session_mut(|session, domain| {
        domain == GuestMemoryDomain::Arm9 && write_u16(session, MAIN_BLDCNT, 0)
    })
    .unwrap_or(false)
    {
        record_bg_failure();
    }
}

/// Desativa BLDCNT no engine secundário.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_BlendNone")]
pub extern "C" fn g2s_blend_none() {
    if !with_active_session_mut(|session, domain| {
        domain == GuestMemoryDomain::Arm9 && write_u16(session, SUB_BLDCNT, 0)
    })
    .unwrap_or(false)
    {
        record_bg_failure();
    }
}

fn set_blend_alpha(address: u32, plane1: i32, plane2: i32, ev1: i32, ev2: i32) {
    // NitroSDK GX_BLEND_PLANEMASK accepts all six plane bits on both targets.
    // GX_ALPHA_ASSERT permits 5-bit EVA/EVB coefficients (0 through 31).
    if !(0..0x40).contains(&plane1)
        || !(0..0x40).contains(&plane2)
        || !(0..=31).contains(&ev1)
        || !(0..=31).contains(&ev2)
    {
        record_bg_failure();
        return;
    }
    let blend_control = BLEND_ALPHA_EFFECT | (plane1 as u16) | ((plane2 as u16) << 8);
    let blend_alpha = (ev1 as u16) | ((ev2 as u16) << 8);
    let packed = u32::from(blend_control) | (u32::from(blend_alpha) << 16);
    if !with_active_session_mut(|session, domain| {
        domain == GuestMemoryDomain::Arm9 && write_u32(session, address, packed)
    })
    .unwrap_or(false)
    {
        record_bg_failure();
    }
}

/// Escreve BLDCNT (efeito e primeiro alvo) e BLDY como G2x_SetBlendBrightness_
/// do NitroSDK: valores negativos escurecem, os demais clareiam.
fn set_blend_brightness(address: u32, plane: i32, brightness: i32) {
    if !(0..0x40).contains(&plane) || !(-16..=16).contains(&brightness) {
        record_bg_failure();
        return;
    }
    let effect = if brightness < 0 {
        BLEND_DARKEN_EFFECT
    } else {
        BLEND_BRIGHTEN_EFFECT
    };
    if !with_active_session_mut(|session, domain| {
        domain == GuestMemoryDomain::Arm9
            && write_u16(session, address, effect | (plane as u16))
            && write_u16(session, address + 4, brightness.unsigned_abs() as u16)
    })
    .unwrap_or(false)
    {
        record_bg_failure();
    }
}

/// Clareia ou escurece as camadas selecionadas do engine principal.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_SetBlendBrightness")]
pub extern "C" fn g2_set_blend_brightness(plane: i32, brightness: i32) {
    set_blend_brightness(MAIN_BLDCNT, plane, brightness);
}

/// Clareia ou escurece as camadas selecionadas do engine secundário.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_SetBlendBrightness")]
pub extern "C" fn g2s_set_blend_brightness(plane: i32, brightness: i32) {
    set_blend_brightness(SUB_BLDCNT, plane, brightness);
}

/// Escreve o registrador MASTER_BRIGHT de um dos engines DS.
///
/// O sinal seleciona clarear (positivo/zero) ou escurecer (negativo); a
/// magnitude é limitada ao fator físico de 0..16. saturating_abs evita
/// overflow para i32::MIN recebido através da ABI C.
fn set_master_brightness(address: u32, brightness: i32) {
    let mode = if brightness < 0 {
        MASTER_BRIGHT_MODE_DOWN
    } else {
        MASTER_BRIGHT_MODE_UP
    };
    let factor = brightness.saturating_abs().min(16) as u16;
    let register = mode | factor;
    if !with_active_session_mut(|session, domain| {
        domain == GuestMemoryDomain::Arm9 && write_u16(session, address, register)
    })
    .unwrap_or(false)
    {
        record_bg_failure();
    }
}

/// Publica a máscara WIN0/WIN1/OBJ no DISPCNT sem alterar os demais modos.
fn set_visible_windows(address: u32, window_mask: i32) {
    if !(0..=WINDOW_VISIBLE_MASK).contains(&window_mask) {
        record_bg_failure();
        return;
    }

    let fields = (window_mask as u32) << 13;
    if !update_u32(address, |current| (current & !DISPCNT_WINDOW_MASK) | fields) {
        record_bg_failure();
    }
}

/// Codifica a posição inclusiva dos limites físicos de uma janela DS.
fn set_window_position(sub_engine: bool, window: i32, x1: i32, y1: i32, x2: i32, y2: i32) {
    if !(0..=1).contains(&window) {
        record_bg_failure();
        return;
    }

    let (win0h, win1h) = if sub_engine {
        (SUB_WIN0H, SUB_WIN1H)
    } else {
        (MAIN_WIN0H, MAIN_WIN1H)
    };
    let horizontal_address = if window == 0 { win0h } else { win1h };
    let vertical_address = horizontal_address + 4;
    let horizontal = (((x1 as u32) & 0xFF) << 8) | ((x2 as u32) & 0xFF);
    let vertical = (((y1 as u32) & 0xFF) << 8) | ((y2 as u32) & 0xFF);

    let written = with_active_session_mut(|session, domain| {
        domain == GuestMemoryDomain::Arm9
            && write_u16(session, horizontal_address, horizontal as u16)
            && write_u16(session, vertical_address, vertical as u16)
    })
    .unwrap_or(false);

    if !written {
        record_bg_failure();
    }
}

/// Atualiza um dos bytes WININ, preservando a máscara da outra janela.
fn set_window_inside_plane(sub_engine: bool, window: i32, plane_mask: i32, apply_effect: bool) {
    if !(0..=1).contains(&window) || !(0..=WINDOW_PLANE_MASK).contains(&plane_mask) {
        record_bg_failure();
        return;
    }

    let address = if sub_engine { SUB_WININ } else { MAIN_WININ };
    let shift = (window as u32) * 8;
    let byte_mask = (WINDOW_REGION_MASK as u16) << shift;
    let mut fields = plane_mask as u16;
    if apply_effect {
        fields |= WINDOW_EFFECT_MASK;
    }
    if !update_u16(address, |current| {
        (current & !byte_mask) | ((fields & WINDOW_REGION_MASK as u16) << shift)
    }) {
        record_bg_failure();
    }
}

/// Atualiza somente a região outside do WINOUT, preservando OBJ window.
fn set_window_outside_plane(sub_engine: bool, plane_mask: i32, apply_effect: bool) {
    if !(0..=WINDOW_PLANE_MASK).contains(&plane_mask) {
        record_bg_failure();
        return;
    }

    let address = if sub_engine { SUB_WINOUT } else { MAIN_WINOUT };
    let mut fields = plane_mask as u16;
    if apply_effect {
        fields |= WINDOW_EFFECT_MASK;
    }
    if !update_u16(address, |current| {
        (current & !(WINDOW_REGION_MASK as u16)) | (fields & WINDOW_REGION_MASK as u16)
    }) {
        record_bg_failure();
    }
}

/// Liga/desliga a geração de IRQ HBlank no DISPSTAT e retorna o bit anterior.
///
/// O retorno preserva o contrato NitroSDK: zero quando estava desabilitado e
/// `0x10` quando já estava habilitado. Isso configura a IRQ; não gera scanlines.
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_HBlankIntr")]
pub extern "C" fn gx_hblank_intr(enable: i32) -> i32 {
    set_dispstat_interrupt(DISPSTAT_HBI_MASK, enable != 0)
}

/// Liga/desliga a geração de IRQ VBlank no DISPSTAT e retorna o bit anterior.
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_VBlankIntr")]
pub extern "C" fn gx_vblank_intr(enable: i32) -> i32 {
    set_dispstat_interrupt(DISPSTAT_VBI_MASK, enable != 0)
}

/// Retorna o estado HBlank lido diretamente de DISPSTAT (bit 1 ou zero).
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_IsHBlank")]
pub extern "C" fn gx_is_hblank() -> i32 {
    match read_active_u16(MAIN_DISPSTAT) {
        Some(status) => i32::from(status & DISPSTAT_HBLK_MASK),
        None => {
            record_bg_failure();
            0
        }
    }
}

/// Retorna VCOUNT (0..263) lido diretamente do registrador DS.
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_GetVCount")]
pub extern "C" fn gx_get_vcount() -> i32 {
    match read_active_u16(MAIN_VCOUNT) {
        Some(count) => i32::from(count & VCOUNT_MASK),
        None => {
            record_bg_failure();
            0
        }
    }
}

/// Define o brilho mestre da tela principal (-16 preto, 0 normal, +16 branco).
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_SetMasterBrightness")]
pub extern "C" fn gx_set_master_brightness(brightness: i32) {
    set_master_brightness(MAIN_MASTER_BRIGHT, brightness);
}

/// Define o brilho mestre da tela secundária (-16 preto, 0 normal, +16 branco).
#[allow(non_snake_case)]
#[unsafe(export_name = "GXS_SetMasterBrightness")]
pub extern "C" fn gxs_set_master_brightness(brightness: i32) {
    set_master_brightness(SUB_MASTER_BRIGHT, brightness);
}

/// Seleciona as regiões de janela habilitadas no engine principal.
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_SetVisibleWnd")]
pub extern "C" fn gx_set_visible_wnd(window_mask: i32) {
    set_visible_windows(MAIN_DISPCNT, window_mask);
}

/// Seleciona as regiões de janela habilitadas no engine secundário.
#[allow(non_snake_case)]
#[unsafe(export_name = "GXS_SetVisibleWnd")]
pub extern "C" fn gxs_set_visible_wnd(window_mask: i32) {
    set_visible_windows(SUB_DISPCNT, window_mask);
}

/// Define os planos visíveis dentro da WIN0 principal e a permissão de efeitos.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_SetWnd0InsidePlane")]
pub extern "C" fn g2_set_wnd0_inside_plane(plane_mask: i32, apply_effect: i32) {
    set_window_inside_plane(false, 0, plane_mask, apply_effect != 0);
}

/// Define os planos visíveis dentro da WIN1 principal e a permissão de efeitos.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_SetWnd1InsidePlane")]
pub extern "C" fn g2_set_wnd1_inside_plane(plane_mask: i32, apply_effect: i32) {
    set_window_inside_plane(false, 1, plane_mask, apply_effect != 0);
}

/// Define os planos visíveis fora das janelas do engine principal.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_SetWndOutsidePlane")]
pub extern "C" fn g2_set_wnd_outside_plane(plane_mask: i32, apply_effect: i32) {
    set_window_outside_plane(false, plane_mask, apply_effect != 0);
}

/// Define os planos visíveis dentro da WIN0 secundária e a permissão de efeitos.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_SetWnd0InsidePlane")]
pub extern "C" fn g2s_set_wnd0_inside_plane(plane_mask: i32, apply_effect: i32) {
    set_window_inside_plane(true, 0, plane_mask, apply_effect != 0);
}

/// Define os planos visíveis dentro da WIN1 secundária e a permissão de efeitos.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_SetWnd1InsidePlane")]
pub extern "C" fn g2s_set_wnd1_inside_plane(plane_mask: i32, apply_effect: i32) {
    set_window_inside_plane(true, 1, plane_mask, apply_effect != 0);
}

/// Define os planos visíveis fora das janelas do engine secundário.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_SetWndOutsidePlane")]
pub extern "C" fn g2s_set_wnd_outside_plane(plane_mask: i32, apply_effect: i32) {
    set_window_outside_plane(true, plane_mask, apply_effect != 0);
}

/// Define o retângulo WIN0 do engine principal (coordenadas DS de 8 bits).
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_SetWnd0Position")]
pub extern "C" fn g2_set_wnd0_position(x1: i32, y1: i32, x2: i32, y2: i32) {
    set_window_position(false, 0, x1, y1, x2, y2);
}

/// Define o retângulo WIN1 do engine principal (coordenadas DS de 8 bits).
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_SetWnd1Position")]
pub extern "C" fn g2_set_wnd1_position(x1: i32, y1: i32, x2: i32, y2: i32) {
    set_window_position(false, 1, x1, y1, x2, y2);
}

/// Define o retângulo WIN0 do engine secundário (coordenadas DS de 8 bits).
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_SetWnd0Position")]
pub extern "C" fn g2s_set_wnd0_position(x1: i32, y1: i32, x2: i32, y2: i32) {
    set_window_position(true, 0, x1, y1, x2, y2);
}

/// Define o retângulo WIN1 do engine secundário (coordenadas DS de 8 bits).
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_SetWnd1Position")]
pub extern "C" fn g2s_set_wnd1_position(x1: i32, y1: i32, x2: i32, y2: i32) {
    set_window_position(true, 1, x1, y1, x2, y2);
}

/// Configura BLDCNT e BLDALPHA do engine principal com os parâmetros Nitro.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_SetBlendAlpha")]
pub extern "C" fn g2_set_blend_alpha(plane1: i32, plane2: i32, ev1: i32, ev2: i32) {
    set_blend_alpha(MAIN_BLDCNT, plane1, plane2, ev1, ev2);
}

/// Configura DB_BLDCNT e DB_BLDALPHA do engine secundário com os parâmetros Nitro.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_SetBlendAlpha")]
pub extern "C" fn g2s_set_blend_alpha(plane1: i32, plane2: i32, ev1: i32, ev2: i32) {
    set_blend_alpha(SUB_BLDCNT, plane1, plane2, ev1, ev2);
}

/// Configura o modo de display, o modo BG e a atribuição 2D/3D de BG0.
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_SetGraphicsMode")]
pub extern "C" fn gx_set_graphics_mode(display_mode: i32, bg_mode: i32, bg0_mode: i32) {
    let display_mode_valid = matches!(display_mode, 0 | 1 | 2 | 3 | 6 | 10 | 14);
    if !display_mode_valid || !(0..=6).contains(&bg_mode) || !(0..=1).contains(&bg0_mode) {
        record_bg_failure();
        return;
    }
    let fields = ((display_mode as u32) << 16)
        | ((bg_mode as u32) & DISPCNT_BG_MODE_MASK)
        | ((bg0_mode as u32) << 3);
    if !update_u32(MAIN_DISPCNT, |current| {
        (current & !(DISPCNT_MODE_AND_VRAM_MASK | DISPCNT_BG_MODE_MASK | DISPCNT_BG0_MODE_3D_MASK))
            | fields
    }) {
        record_bg_failure();
    }
}

/// Configura o modo de BG do engine secundário sem alterar os outros bits de DISPCNT.
#[allow(non_snake_case)]
#[unsafe(export_name = "GXS_SetGraphicsMode")]
pub extern "C" fn gxs_set_graphics_mode(bg_mode: i32) {
    if !(0..=6).contains(&bg_mode) {
        record_bg_failure();
        return;
    }
    if !update_u32(SUB_DISPCNT, |current| {
        (current & !DISPCNT_BG_MODE_MASK) | bg_mode as u32
    }) {
        record_bg_failure();
    }
}

/// Configura o seletor de base de caracteres BG global em DISPCNT.
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_SetBGCharOffset")]
pub extern "C" fn gx_set_bg_char_offset(offset: i32) {
    if !(0..=7).contains(&offset) {
        record_bg_failure();
        return;
    }
    if !update_u32(MAIN_DISPCNT, |current| {
        (current & !DISPCNT_BG_CHAR_OFFSET_MASK) | ((offset as u32) << 24)
    }) {
        record_bg_failure();
    }
}

/// Configura o seletor de base de screen maps BG global em DISPCNT.
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_SetBGScrOffset")]
pub extern "C" fn gx_set_bg_screen_offset(offset: i32) {
    if !(0..=7).contains(&offset) {
        record_bg_failure();
        return;
    }
    if !update_u32(MAIN_DISPCNT, |current| {
        (current & !DISPCNT_BG_SCREEN_OFFSET_MASK) | ((offset as u32) << 27)
    }) {
        record_bg_failure();
    }
}

/// Configura BG0 principal com modo text e seleção de paleta estendida.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_SetBG0Control")]
pub extern "C" fn g2_set_bg0_control(
    size: i32,
    color: i32,
    screen_base: i32,
    char_base: i32,
    ext_palette: i32,
) {
    set_bg_control(
        false,
        0,
        bg_text_fields(size, color, screen_base, char_base, Some(ext_palette)),
    );
}

/// Configura BG1 principal com modo text e seleção de paleta estendida.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_SetBG1Control")]
pub extern "C" fn g2_set_bg1_control(
    size: i32,
    color: i32,
    screen_base: i32,
    char_base: i32,
    ext_palette: i32,
) {
    set_bg_control(
        false,
        1,
        bg_text_fields(size, color, screen_base, char_base, Some(ext_palette)),
    );
}

/// Configura BG2 principal como mapa text.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_SetBG2ControlText")]
pub extern "C" fn g2_set_bg2_control_text(size: i32, color: i32, screen_base: i32, char_base: i32) {
    set_bg_control(
        false,
        2,
        bg_text_fields(size, color, screen_base, char_base, None),
    );
}

/// Configura BG2 principal como mapa affine.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_SetBG2ControlAffine")]
pub extern "C" fn g2_set_bg2_control_affine(
    size: i32,
    area_over: i32,
    screen_base: i32,
    char_base: i32,
) {
    set_bg_control(
        false,
        2,
        bg_affine_fields(size, area_over, screen_base, char_base),
    );
}

/// Configura BG2 principal no formato 256x16 paletas.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_SetBG2Control256x16Pltt")]
pub extern "C" fn g2_set_bg2_control_256x16_palette(
    size: i32,
    area_over: i32,
    screen_base: i32,
    char_base: i32,
) {
    set_bg_control(
        false,
        2,
        bg_256x16_palette_fields(size, area_over, screen_base, char_base),
    );
}

/// Configura BG3 principal como mapa text.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_SetBG3ControlText")]
pub extern "C" fn g2_set_bg3_control_text(size: i32, color: i32, screen_base: i32, char_base: i32) {
    set_bg_control(
        false,
        3,
        bg_text_fields(size, color, screen_base, char_base, None),
    );
}

/// Configura BG3 principal como mapa affine.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_SetBG3ControlAffine")]
pub extern "C" fn g2_set_bg3_control_affine(
    size: i32,
    area_over: i32,
    screen_base: i32,
    char_base: i32,
) {
    set_bg_control(
        false,
        3,
        bg_affine_fields(size, area_over, screen_base, char_base),
    );
}

/// Configura BG3 principal no formato 256x16 paletas.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_SetBG3Control256x16Pltt")]
pub extern "C" fn g2_set_bg3_control_256x16_palette(
    size: i32,
    area_over: i32,
    screen_base: i32,
    char_base: i32,
) {
    set_bg_control(
        false,
        3,
        bg_256x16_palette_fields(size, area_over, screen_base, char_base),
    );
}

/// Configura BG0 secundário com modo text e seleção de paleta estendida.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_SetBG0Control")]
pub extern "C" fn g2s_set_bg0_control(
    size: i32,
    color: i32,
    screen_base: i32,
    char_base: i32,
    ext_palette: i32,
) {
    set_bg_control(
        true,
        0,
        bg_text_fields(size, color, screen_base, char_base, Some(ext_palette)),
    );
}

/// Configura BG1 secundário com modo text e seleção de paleta estendida.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_SetBG1Control")]
pub extern "C" fn g2s_set_bg1_control(
    size: i32,
    color: i32,
    screen_base: i32,
    char_base: i32,
    ext_palette: i32,
) {
    set_bg_control(
        true,
        1,
        bg_text_fields(size, color, screen_base, char_base, Some(ext_palette)),
    );
}

/// Configura BG2 secundário como mapa text.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_SetBG2ControlText")]
pub extern "C" fn g2s_set_bg2_control_text(
    size: i32,
    color: i32,
    screen_base: i32,
    char_base: i32,
) {
    set_bg_control(
        true,
        2,
        bg_text_fields(size, color, screen_base, char_base, None),
    );
}

/// Configura BG2 secundário como mapa affine.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_SetBG2ControlAffine")]
pub extern "C" fn g2s_set_bg2_control_affine(
    size: i32,
    area_over: i32,
    screen_base: i32,
    char_base: i32,
) {
    set_bg_control(
        true,
        2,
        bg_affine_fields(size, area_over, screen_base, char_base),
    );
}

/// Configura BG2 secundário no formato 256x16 paletas.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_SetBG2Control256x16Pltt")]
pub extern "C" fn g2s_set_bg2_control_256x16_palette(
    size: i32,
    area_over: i32,
    screen_base: i32,
    char_base: i32,
) {
    set_bg_control(
        true,
        2,
        bg_256x16_palette_fields(size, area_over, screen_base, char_base),
    );
}

/// Configura BG3 secundário como mapa text.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_SetBG3ControlText")]
pub extern "C" fn g2s_set_bg3_control_text(
    size: i32,
    color: i32,
    screen_base: i32,
    char_base: i32,
) {
    set_bg_control(
        true,
        3,
        bg_text_fields(size, color, screen_base, char_base, None),
    );
}

/// Configura BG3 secundário como mapa affine.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_SetBG3ControlAffine")]
pub extern "C" fn g2s_set_bg3_control_affine(
    size: i32,
    area_over: i32,
    screen_base: i32,
    char_base: i32,
) {
    set_bg_control(
        true,
        3,
        bg_affine_fields(size, area_over, screen_base, char_base),
    );
}

/// Configura BG3 secundário no formato 256x16 paletas.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_SetBG3Control256x16Pltt")]
pub extern "C" fn g2s_set_bg3_control_256x16_palette(
    size: i32,
    area_over: i32,
    screen_base: i32,
    char_base: i32,
) {
    set_bg_control(
        true,
        3,
        bg_256x16_palette_fields(size, area_over, screen_base, char_base),
    );
}

/// Define a prioridade de BG0 do engine principal.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_SetBG0Priority")]
pub extern "C" fn g2_set_bg0_priority(priority: i32) {
    set_bg_priority(false, 0, priority);
}

/// Define a prioridade de BG1 do engine principal.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_SetBG1Priority")]
pub extern "C" fn g2_set_bg1_priority(priority: i32) {
    set_bg_priority(false, 1, priority);
}

/// Define a prioridade de BG2 do engine principal.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_SetBG2Priority")]
pub extern "C" fn g2_set_bg2_priority(priority: i32) {
    set_bg_priority(false, 2, priority);
}

/// Define a prioridade de BG3 do engine principal.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_SetBG3Priority")]
pub extern "C" fn g2_set_bg3_priority(priority: i32) {
    set_bg_priority(false, 3, priority);
}

/// Define a prioridade de BG0 do engine secundário.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_SetBG0Priority")]
pub extern "C" fn g2s_set_bg0_priority(priority: i32) {
    set_bg_priority(true, 0, priority);
}

/// Define a prioridade de BG1 do engine secundário.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_SetBG1Priority")]
pub extern "C" fn g2s_set_bg1_priority(priority: i32) {
    set_bg_priority(true, 1, priority);
}

/// Define a prioridade de BG2 do engine secundário.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_SetBG2Priority")]
pub extern "C" fn g2s_set_bg2_priority(priority: i32) {
    set_bg_priority(true, 2, priority);
}

/// Define a prioridade de BG3 do engine secundário.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_SetBG3Priority")]
pub extern "C" fn g2s_set_bg3_priority(priority: i32) {
    set_bg_priority(true, 3, priority);
}

/// Liga/desliga mosaic em BG0 do engine principal.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_BG0Mosaic")]
pub extern "C" fn g2_bg0_mosaic(enable: i32) {
    set_bg_mosaic(false, 0, enable != 0);
}

/// Liga/desliga mosaic em BG1 do engine principal.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_BG1Mosaic")]
pub extern "C" fn g2_bg1_mosaic(enable: i32) {
    set_bg_mosaic(false, 1, enable != 0);
}

/// Liga/desliga mosaic em BG2 do engine principal.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_BG2Mosaic")]
pub extern "C" fn g2_bg2_mosaic(enable: i32) {
    set_bg_mosaic(false, 2, enable != 0);
}

/// Liga/desliga mosaic em BG3 do engine principal.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_BG3Mosaic")]
pub extern "C" fn g2_bg3_mosaic(enable: i32) {
    set_bg_mosaic(false, 3, enable != 0);
}

/// Liga/desliga mosaic em BG0 do engine secundário.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_BG0Mosaic")]
pub extern "C" fn g2s_bg0_mosaic(enable: i32) {
    set_bg_mosaic(true, 0, enable != 0);
}

/// Liga/desliga mosaic em BG1 do engine secundário.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_BG1Mosaic")]
pub extern "C" fn g2s_bg1_mosaic(enable: i32) {
    set_bg_mosaic(true, 1, enable != 0);
}

/// Liga/desliga mosaic em BG2 do engine secundário.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_BG2Mosaic")]
pub extern "C" fn g2s_bg2_mosaic(enable: i32) {
    set_bg_mosaic(true, 2, enable != 0);
}

/// Liga/desliga mosaic em BG3 do engine secundário.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_BG3Mosaic")]
pub extern "C" fn g2s_bg3_mosaic(enable: i32) {
    set_bg_mosaic(true, 3, enable != 0);
}

/// Define os offsets horizontal/vertical de BG0 principal.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_SetBG0Offset")]
pub extern "C" fn g2_set_bg0_offset(horizontal: i32, vertical: i32) {
    set_bg_offset(false, 0, horizontal, vertical);
}

/// Define os offsets horizontal/vertical de BG1 principal.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_SetBG1Offset")]
pub extern "C" fn g2_set_bg1_offset(horizontal: i32, vertical: i32) {
    set_bg_offset(false, 1, horizontal, vertical);
}

/// Define os offsets horizontal/vertical de BG2 principal.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_SetBG2Offset")]
pub extern "C" fn g2_set_bg2_offset(horizontal: i32, vertical: i32) {
    set_bg_offset(false, 2, horizontal, vertical);
}

/// Define os offsets horizontal/vertical de BG3 principal.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2_SetBG3Offset")]
pub extern "C" fn g2_set_bg3_offset(horizontal: i32, vertical: i32) {
    set_bg_offset(false, 3, horizontal, vertical);
}

/// Define os offsets horizontal/vertical de BG0 secundário.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_SetBG0Offset")]
pub extern "C" fn g2s_set_bg0_offset(horizontal: i32, vertical: i32) {
    set_bg_offset(true, 0, horizontal, vertical);
}

/// Define os offsets horizontal/vertical de BG1 secundário.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_SetBG1Offset")]
pub extern "C" fn g2s_set_bg1_offset(horizontal: i32, vertical: i32) {
    set_bg_offset(true, 1, horizontal, vertical);
}

/// Define os offsets horizontal/vertical de BG2 secundário.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_SetBG2Offset")]
pub extern "C" fn g2s_set_bg2_offset(horizontal: i32, vertical: i32) {
    set_bg_offset(true, 2, horizontal, vertical);
}

/// Define os offsets horizontal/vertical de BG3 secundário.
#[allow(non_snake_case)]
#[unsafe(export_name = "G2S_SetBG3Offset")]
pub extern "C" fn g2s_set_bg3_offset(horizontal: i32, vertical: i32) {
    set_bg_offset(true, 3, horizontal, vertical);
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::{
        DISPSTAT_HBI_MASK, DISPSTAT_HBLK_MASK, DISPSTAT_VBI_MASK, FX32_ONE, MAIN_BG_AFFINE_BASE,
        MAIN_BG_CNT_BASE, MAIN_BG_OFFSET_BASE, MAIN_BLDCNT, MAIN_DISPCNT, MAIN_DISPSTAT,
        MAIN_MASTER_BRIGHT, MAIN_VCOUNT, MAIN_WIN0H, MAIN_WININ, MAIN_WINOUT, SUB_BG_AFFINE_BASE,
        SUB_BG_CNT_BASE, SUB_BG_OFFSET_BASE, SUB_BLDCNT, SUB_DISPCNT, SUB_MASTER_BRIGHT, SUB_WIN1H,
        SUB_WININ, SUB_WINOUT, VCOUNT_MASK, arkeon_gx_read_bg_control, arkeon_gx_set_bg_affine,
        g2_bg2_mosaic,
        g2_blend_none, g2_set_bg0_control, g2_set_bg0_offset, g2_set_bg0_priority,
        g2_set_bg2_control_256x16_palette, g2_set_bg2_control_affine, g2_set_bg2_control_text,
        g2_set_blend_alpha, g2_set_wnd_outside_plane, g2_set_wnd0_inside_plane,
        g2_set_wnd0_position, g2s_blend_none, g2s_set_bg1_control, g2s_set_bg1_offset,
        g2s_set_blend_alpha, g2s_set_wnd_outside_plane, g2s_set_wnd1_inside_plane,
        g2s_set_wnd1_position, gx_bg_api_failure_count, gx_set_bg_char_offset,
        gx_set_bg_screen_offset, gx_set_graphics_mode, gx_set_master_brightness,
        gx_set_visible_wnd, gxs_set_graphics_mode, gxs_set_master_brightness, gxs_set_visible_wnd,
    };
    use crate::ds_address_ffi::{bind_ds_address_api, with_active_session_mut};
    use crate::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn with_session<R>(operation: impl FnOnce(&mut GuestMemorySession) -> R) -> R {
        with_active_session_mut(|session, domain| {
            assert_eq!(domain, GuestMemoryDomain::Arm9);
            operation(session)
        })
        .expect("active ARM9 guest session")
    }

    fn write_guest_u16(address: GuestAddress, value: u16) {
        with_session(|session| {
            session
                .write_u16_le(GuestMemoryDomain::Arm9, address, value)
                .unwrap();
        });
    }

    fn read_guest_u16(address: GuestAddress) -> u16 {
        with_session(|session| {
            session
                .read_u16_le(GuestMemoryDomain::Arm9, address)
                .unwrap()
        })
    }

    fn write_guest_u32(address: GuestAddress, value: u32) {
        with_session(|session| {
            session
                .write_u32_le(GuestMemoryDomain::Arm9, address, value)
                .unwrap();
        });
    }

    fn read_guest_u32(address: GuestAddress) -> u32 {
        with_session(|session| {
            session
                .read_u32_le(GuestMemoryDomain::Arm9, address)
                .unwrap()
        })
    }

    #[test]
    fn bg_control_read_api_returns_exact_register_bits_for_both_engines() {
        let _guard = TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        write_guest_u16(GuestAddress::new(MAIN_BG_CNT_BASE + 4), 0xA55A);
        write_guest_u16(GuestAddress::new(SUB_BG_CNT_BASE + 6), 0x5AA5);

        assert_eq!(arkeon_gx_read_bg_control(0, 2), 0xA55A);
        assert_eq!(arkeon_gx_read_bg_control(1, 3), 0x5AA5);
        assert_eq!(arkeon_gx_read_bg_control(2, 0), 0);
    }

    #[test]
    fn blend_none_clears_only_blend_control_and_preserves_alpha_coefficients() {
        let _guard = TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        write_guest_u32(GuestAddress::new(MAIN_BLDCNT), 0x1234_5678);
        write_guest_u32(GuestAddress::new(SUB_BLDCNT), 0xABCD_EF01);

        g2_blend_none();
        g2s_blend_none();

        assert_eq!(read_guest_u16(GuestAddress::new(MAIN_BLDCNT)), 0);
        assert_eq!(read_guest_u16(GuestAddress::new(SUB_BLDCNT)), 0);
        assert_eq!(read_guest_u16(GuestAddress::new(MAIN_BLDCNT + 2)), 0x1234);
        assert_eq!(read_guest_u16(GuestAddress::new(SUB_BLDCNT + 2)), 0xABCD);
    }

    #[test]
    fn blend_alpha_matches_nitro_bldcnt_and_bldalpha_register_layout() {
        let _guard = TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);

        // BD (0x20) is a valid source plane; the mask supports all six bits.
        g2_set_blend_alpha(0x3F, 0x3F, 31, 31);
        g2s_set_blend_alpha(0x03, 0x30, 26, 10);

        assert_eq!(read_guest_u32(GuestAddress::new(MAIN_BLDCNT)), 0x1F1F_3F7F);
        assert_eq!(read_guest_u32(GuestAddress::new(SUB_BLDCNT)), 0x0A1A_3043);
    }

    #[test]
    fn invalid_blend_alpha_parameters_fail_closed_without_register_changes() {
        let _guard = TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let before = 0xFACE_B00C_u32;
        write_guest_u32(GuestAddress::new(MAIN_BLDCNT), before);
        let failures_before = gx_bg_api_failure_count();

        g2_set_blend_alpha(0x40, 0x01, 10, 10);

        assert_eq!(read_guest_u32(GuestAddress::new(MAIN_BLDCNT)), before);
        assert_eq!(gx_bg_api_failure_count(), failures_before + 1);
    }

    #[test]
    fn dispstat_hblank_and_vblank_interrupt_bits_preserve_all_other_status() {
        let _guard = TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        write_guest_u16(GuestAddress::new(MAIN_DISPSTAT), 0xA5A1);

        assert_eq!(gx_hblank_intr(1), 0);
        assert_eq!(gx_vblank_intr(1), 0);
        assert_eq!(read_guest_u16(GuestAddress::new(MAIN_DISPSTAT)), 0xA5B9);

        assert_eq!(gx_hblank_intr(0), i32::from(DISPSTAT_HBI_MASK));
        assert_eq!(gx_vblank_intr(0), i32::from(DISPSTAT_VBI_MASK));
        assert_eq!(read_guest_u16(GuestAddress::new(MAIN_DISPSTAT)), 0xA5A1);
    }

    #[test]
    fn gx_hblank_and_vcount_read_the_guest_dispstat_registers() {
        let _guard = TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        write_guest_u16(
            GuestAddress::new(MAIN_DISPSTAT),
            0xA5A1 | DISPSTAT_HBLK_MASK,
        );
        write_guest_u16(GuestAddress::new(MAIN_VCOUNT), 263 | !VCOUNT_MASK);

        assert_eq!(gx_is_hblank(), i32::from(DISPSTAT_HBLK_MASK));
        assert_eq!(gx_get_vcount(), 263);
    }

    #[test]
    fn window_visibility_updates_only_the_dispcnt_window_bits_for_both_engines() {
        let _guard = TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let main_before = 0xA5A5_1234;
        let sub_before = 0x5A5A_4321;
        write_guest_u32(GuestAddress::new(MAIN_DISPCNT), main_before);
        write_guest_u32(GuestAddress::new(SUB_DISPCNT), sub_before);

        gx_set_visible_wnd(0b101);
        gxs_set_visible_wnd(0b010);

        assert_eq!(
            read_guest_u32(GuestAddress::new(MAIN_DISPCNT)),
            (main_before & !0x0000_E000) | (0b101 << 13)
        );
        assert_eq!(
            read_guest_u32(GuestAddress::new(SUB_DISPCNT)),
            (sub_before & !0x0000_E000) | (0b010 << 13)
        );
    }

    #[test]
    fn window_positions_pack_eight_bit_edges_on_each_engine() {
        let _guard = TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);

        g2_set_wnd0_position(12, 23, 234, 191);
        g2s_set_wnd1_position(-1, 256, 300, -2);

        assert_eq!(read_guest_u16(GuestAddress::new(MAIN_WIN0H)), 0x0CEA);
        assert_eq!(read_guest_u16(GuestAddress::new(MAIN_WIN0H + 4)), 0x17BF);
        assert_eq!(read_guest_u16(GuestAddress::new(SUB_WIN1H)), 0xFF2C);
        assert_eq!(read_guest_u16(GuestAddress::new(SUB_WIN1H + 4)), 0x00FE);
    }

    #[test]
    fn window_region_masks_preserve_other_regions_and_effect_permissions() {
        let _guard = TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        write_guest_u16(GuestAddress::new(MAIN_WININ), 0xBEEF);
        write_guest_u16(GuestAddress::new(SUB_WININ), 0x1234);
        write_guest_u16(GuestAddress::new(MAIN_WINOUT), 0xCAFE);
        write_guest_u16(GuestAddress::new(SUB_WINOUT), 0x5678);

        g2_set_wnd0_inside_plane(0x1F, 0);
        g2s_set_wnd1_inside_plane(0x05, 1);
        g2_set_wnd_outside_plane(0x10, 1);
        g2s_set_wnd_outside_plane(0x0B, 1);

        assert_eq!(read_guest_u16(GuestAddress::new(MAIN_WININ)), 0xBEDF);
        assert_eq!(read_guest_u16(GuestAddress::new(SUB_WININ)), 0x2534);
        assert_eq!(read_guest_u16(GuestAddress::new(MAIN_WINOUT)), 0xCAF0);
        assert_eq!(read_guest_u16(GuestAddress::new(SUB_WINOUT)), 0x566B);
    }

    #[test]
    fn invalid_window_masks_fail_without_mutating_display_registers() {
        let _guard = TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let before = 0xA55A_3CC3;
        write_guest_u32(GuestAddress::new(MAIN_DISPCNT), before);
        write_guest_u16(GuestAddress::new(MAIN_WININ), 0x1234);
        let failures_before = gx_bg_api_failure_count();

        gx_set_visible_wnd(8);
        g2_set_wnd0_inside_plane(0x20, 0);

        assert_eq!(read_guest_u32(GuestAddress::new(MAIN_DISPCNT)), before);
        assert_eq!(read_guest_u16(GuestAddress::new(MAIN_WININ)), 0x1234);
        assert_eq!(gx_bg_api_failure_count(), failures_before + 2);
    }

    #[test]
    fn master_brightness_writes_signed_modes_to_independent_engine_registers() {
        let _guard = TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);

        gx_set_master_brightness(-7);
        gxs_set_master_brightness(9);

        assert_eq!(
            read_guest_u16(GuestAddress::new(MAIN_MASTER_BRIGHT)),
            0x8007
        );
        assert_eq!(read_guest_u16(GuestAddress::new(SUB_MASTER_BRIGHT)), 0x4009);

        gx_set_master_brightness(0);
        assert_eq!(
            read_guest_u16(GuestAddress::new(MAIN_MASTER_BRIGHT)),
            0x4000
        );
    }

    #[test]
    fn master_brightness_clamps_to_hardware_range_without_signed_overflow() {
        let _guard = TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);

        gx_set_master_brightness(99);
        gxs_set_master_brightness(i32::MIN);

        assert_eq!(
            read_guest_u16(GuestAddress::new(MAIN_MASTER_BRIGHT)),
            0x4010
        );
        assert_eq!(read_guest_u16(GuestAddress::new(SUB_MASTER_BRIGHT)), 0x8010);
    }

    #[test]
    fn nitro_affine_adapter_writes_pa_pd_and_transformed_centers() {
        let _guard = TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let matrix = [FX32_ONE, 0_i32, 0_i32, FX32_ONE];

        arkeon_gx_set_bg_affine(0, 2, matrix.as_ptr().cast(), 10, 20, 5, 7);

        assert_eq!(
            read_guest_u32(GuestAddress::new(MAIN_BG_AFFINE_BASE)),
            0x0000_0100
        );
        assert_eq!(
            read_guest_u32(GuestAddress::new(MAIN_BG_AFFINE_BASE + 4)),
            0x0100_0000
        );
        assert_eq!(
            read_guest_u32(GuestAddress::new(MAIN_BG_AFFINE_BASE + 8)),
            0x0000_0500
        );
        assert_eq!(
            read_guest_u32(GuestAddress::new(MAIN_BG_AFFINE_BASE + 12)),
            0x0000_0700
        );
    }

    #[test]
    fn affine_adapter_routes_bg3_to_sub_engine_registers() {
        let _guard = TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let matrix = [FX32_ONE, 0_i32, 0_i32, FX32_ONE];

        arkeon_gx_set_bg_affine(1, 3, matrix.as_ptr().cast(), 0, 0, 0, 0);

        assert_eq!(
            read_guest_u32(GuestAddress::new(SUB_BG_AFFINE_BASE + 0x10)),
            0x0000_0100
        );
        assert_eq!(
            read_guest_u32(GuestAddress::new(SUB_BG_AFFINE_BASE + 0x14)),
            0x0100_0000
        );
        assert_eq!(
            read_guest_u32(GuestAddress::new(SUB_BG_AFFINE_BASE + 0x18)),
            0
        );
        assert_eq!(
            read_guest_u32(GuestAddress::new(SUB_BG_AFFINE_BASE + 0x1C)),
            0
        );
    }

    #[test]
    fn invalid_affine_matrix_is_rejected_without_register_changes() {
        let _guard = TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let matrix = [128 * FX32_ONE, 0_i32, 0_i32, FX32_ONE];
        let before = 0xA5A5_5A5A_u32;
        write_guest_u32(GuestAddress::new(MAIN_BG_AFFINE_BASE), before);
        let failures_before = gx_bg_api_failure_count();

        arkeon_gx_set_bg_affine(0, 2, matrix.as_ptr().cast(), 0, 0, 0, 0);

        assert_eq!(
            read_guest_u32(GuestAddress::new(MAIN_BG_AFFINE_BASE)),
            before
        );
        assert_eq!(gx_bg_api_failure_count(), failures_before + 1);
    }

    #[test]
    fn graphics_mode_updates_only_mode_fields_for_both_engines() {
        let _guard = TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let failures_before = gx_bg_api_failure_count();
        let initial_main = 0xA5A5_5AF3;
        let initial_sub = 0x5A5A_A5F8;
        write_guest_u32(GuestAddress::new(MAIN_DISPCNT), initial_main);
        write_guest_u32(GuestAddress::new(SUB_DISPCNT), initial_sub);

        gx_set_graphics_mode(1, 2, 1);
        gxs_set_graphics_mode(4);

        assert_eq!(
            read_guest_u32(GuestAddress::new(MAIN_DISPCNT)),
            (initial_main & !0x000F_000F) | (1 << 16) | 2 | (1 << 3)
        );
        assert_eq!(
            read_guest_u32(GuestAddress::new(SUB_DISPCNT)),
            (initial_sub & !0x7) | 4
        );
        assert_eq!(gx_bg_api_failure_count(), failures_before);
    }

    #[test]
    fn bg0_control_preserves_priority_and_mosaic_while_setting_nitro_fields() {
        let _guard = TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let initial = 0x0042_u16;
        write_guest_u16(GuestAddress::new(MAIN_BG_CNT_BASE), initial);

        g2_set_bg0_control(2, 1, 3, 4, 1);

        let actual = read_guest_u16(GuestAddress::new(MAIN_BG_CNT_BASE));
        let expected = initial | (2 << 14) | (1 << 7) | (3 << 8) | (4 << 2) | (1 << 13);
        assert_eq!(actual, expected);
    }

    #[test]
    fn bg_control_variants_encode_text_affine_and_extended_palette_modes() {
        let _guard = TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);

        let bg2 = GuestAddress::new(MAIN_BG_CNT_BASE + 4);
        let bg3 = GuestAddress::new(MAIN_BG_CNT_BASE + 6);

        g2_set_bg2_control_text(3, 1, 7, 5);
        assert_eq!(
            read_guest_u16(bg2),
            (3 << 14) | (1 << 7) | (7 << 8) | (5 << 2)
        );

        g2_set_bg2_control_affine(2, 1, 8, 9);
        assert_eq!(
            read_guest_u16(bg2),
            (2 << 14) | (1 << 13) | (8 << 8) | (9 << 2)
        );

        g2_set_bg2_control_256x16_palette(1, 1, 4, 6);
        assert_eq!(
            read_guest_u16(bg2),
            (1 << 14) | (1 << 13) | (4 << 8) | (6 << 2)
        );

        g2s_set_bg1_control(2, 1, 3, 4, 1);
        assert_eq!(
            read_guest_u16(GuestAddress::new(SUB_BG_CNT_BASE + 2)),
            (2 << 14) | (1 << 7) | (3 << 8) | (4 << 2) | (1 << 13)
        );
        assert_eq!(read_guest_u16(bg3), 0);
    }

    #[test]
    fn priority_mosaic_and_offsets_update_the_correct_registers() {
        let _guard = TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        write_guest_u16(GuestAddress::new(MAIN_BG_CNT_BASE), 0xC00F);

        g2_set_bg0_priority(2);
        g2_bg2_mosaic(1);
        g2_set_bg0_offset(0x234, -2);
        g2s_set_bg1_offset(-1, 0x456);

        assert_eq!(
            read_guest_u16(GuestAddress::new(MAIN_BG_CNT_BASE)) & 0x0043,
            0x0002
        );
        assert_eq!(
            read_guest_u16(GuestAddress::new(MAIN_BG_CNT_BASE + 4)) & 0x0040,
            0x0040
        );
        assert_eq!(
            read_guest_u32(GuestAddress::new(MAIN_BG_OFFSET_BASE)),
            0x01FE_0034
        );
        assert_eq!(
            read_guest_u32(GuestAddress::new(SUB_BG_OFFSET_BASE + 4)),
            0x0056_01FF
        );
    }

    #[test]
    fn invalid_enum_values_fail_closed_without_touching_bgcnt() {
        let _guard = TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let address = GuestAddress::new(SUB_BG_CNT_BASE + 2);
        write_guest_u16(address, 0x1234);
        let failures_before = gx_bg_api_failure_count();

        g2s_set_bg1_control(4, 0, 0, 0, 0);

        assert_eq!(read_guest_u16(address), 0x1234);
        assert_eq!(gx_bg_api_failure_count(), failures_before + 1);
    }

    #[test]
    fn dispcnt_offset_selectors_preserve_unrelated_fields() {
        let _guard = TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
        let initial = 0xA5A5_5A5A;
        write_guest_u32(GuestAddress::new(MAIN_DISPCNT), initial);

        gx_set_bg_char_offset(5);
        gx_set_bg_screen_offset(3);
        let actual = read_guest_u32(GuestAddress::new(MAIN_DISPCNT));
        let expected = (initial & !0x3F00_0000) | (5 << 24) | (3 << 27);
        assert_eq!(actual, expected);
    }
}
