//! Serviços GX 2D/3D do NitroSDK implementados sobre os registradores guest.

use crate::guest_memory::{GuestAddress, GuestMemoryDomain};
use crate::platinum_boot_ffi::with_active_session_mut;
#[cfg(test)]
use std::cell::Cell;
use std::slice;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const MAIN_DISPCNT: u32 = 0x0400_0000;
const SUB_DISPCNT: u32 = 0x0400_1000;
const DISPCNT_VISIBLE_PLANES_SHIFT: u32 = 8;
const DISPCNT_VISIBLE_PLANES_MASK: u32 = 0x1F << DISPCNT_VISIBLE_PLANES_SHIFT;
const DISPCNT_MODE_MASK: u32 = 0x3 << 16;
const DISPCNT_MODE_GRAPHICS: u32 = 1 << 16;
const DISPSTAT: u32 = 0x0400_0004;
const POWCNT1: u32 = 0x0400_0304;
const POWCNT_LCD_SWAP: u16 = 1 << 15;
const DISP3DCNT: u32 = 0x0400_0060;
const DISP3DCNT_GX_ENABLE: u16 = 1 << 13;
const DISP3DCNT_RENDER_ENABLE: u16 = 1 << 12;
const DISP3DCNT_SHADING_HIGHLIGHT: u16 = 1 << 1;
const DISP3DCNT_ALPHA_TEST: u16 = 1 << 2;
const DISP3DCNT_ALPHA_BLEND: u16 = 1 << 3;
const DISP3DCNT_ANTIALIAS: u16 = 1 << 4;
const DISP3DCNT_EDGE_MARKING: u16 = 1 << 5;
const DISP3DCNT_FOG_ALPHA: u16 = 1 << 6;
const DISP3DCNT_FOG_ENABLE: u16 = 1 << 7;
const DISP3DCNT_FOG_SLOPE_MASK: u16 = 0x0F << 8;
const ALPHA_TEST_REF: u32 = 0x0400_0340;
const CLEAR_COLOR: u32 = 0x0400_0350;
const CLEAR_DEPTH: u32 = 0x0400_0354;
const FOG_COLOR: u32 = 0x0400_0358;
const FOG_OFFSET: u32 = 0x0400_035C;
const EDGE_COLOR_TABLE: u32 = 0x0400_0330;
const FOG_DENSITY_TABLE: u32 = 0x0400_0360;
const EDGE_COLOR_COUNT: usize = 8;
const FOG_DENSITY_WORD_COUNT: usize = 8;
const FOG_DENSITY_RESERVED_BITS: u32 = 0x8080_8080;
const GX_STATUS: u32 = 0x0400_0600;
const GXSTAT_GEOMETRY_BUSY: u32 = 1 << 27;
const GXSTAT_MATRIX_STACK_ACK: u32 = 1 << 15;
const GXSTAT_MATRIX_STACK_BUSY: u32 = 1 << 14;
const GXSTAT_MATRIX_STACK_POINTER_MASK: u32 = 0x1F << 8;
const GXSTAT_PROJECTION_STACK_POINTER: u32 = 1 << 13;
const GX_POLYGON_ATTR_PORT: u32 = 0x0400_04A4;
const GX_TEXIMAGE_PARAM_PORT: u32 = 0x0400_04A8;
const GX_TEXPLTT_BASE_PORT: u32 = 0x0400_04AC;
const GX_SWAP_BUFFERS_PORT: u32 = 0x0400_0540;
static NNS_GEOMETRY_COMMAND_SINK_INSTALLED: OnceLock<bool> = OnceLock::new();
const DISPSTAT_VBLANK_IRQ: u16 = 1 << 3;
const DISPSTAT_HBLANK_IRQ: u16 = 1 << 4;
const DISPSTAT_HBLANK_STATUS: u16 = 1 << 1;
const VCOUNT: u32 = 0x0400_0006;
const VCOUNT_MASK: u16 = 0x01FF;

static GX_INITIALIZED: AtomicBool = AtomicBool::new(false);
static GX_POWER_STATE: AtomicU32 = AtomicU32::new(0);

#[cfg(not(test))]
static API_FAILURES: AtomicU32 = AtomicU32::new(0);

// O contador de diagnóstico é global em produção. Nos testes unitários, cada
// thread possui seu contador para que fixtures paralelas não contaminem as
// asserções de delta umas das outras.
#[cfg(test)]
thread_local! {
    static TEST_API_FAILURES: Cell<u32> = const { Cell::new(0) };
}

fn record_failure() {
    #[cfg(test)]
    TEST_API_FAILURES.with(|count| count.set(count.get().saturating_add(1)));

    #[cfg(not(test))]
    API_FAILURES.fetch_add(1, Ordering::Relaxed);
}

fn read_u16(session: &crate::guest_memory::GuestMemorySession, address: u32) -> Option<u16> {
    session
        .read_u16_le(GuestMemoryDomain::Arm9, GuestAddress::new(address))
        .ok()
}

fn write_u16(
    session: &mut crate::guest_memory::GuestMemorySession,
    address: u32,
    value: u16,
) -> bool {
    session
        .write_u16_le(GuestMemoryDomain::Arm9, GuestAddress::new(address), value)
        .is_ok()
}

fn read_u32(session: &crate::guest_memory::GuestMemorySession, address: u32) -> Option<u32> {
    session
        .read_u32_le(GuestMemoryDomain::Arm9, GuestAddress::new(address))
        .ok()
}

fn write_u32(
    session: &mut crate::guest_memory::GuestMemorySession,
    address: u32,
    value: u32,
) -> bool {
    session
        .write_u32_le(GuestMemoryDomain::Arm9, GuestAddress::new(address), value)
        .is_ok()
}

fn update_disp3dcnt(mask: u16, value: u16) -> bool {
    with_active_session_mut(|session| {
        let Some(current) = read_u16(session, DISP3DCNT) else {
            return false;
        };
        write_u16(session, DISP3DCNT, (current & !mask) | (value & mask))
    })
    .unwrap_or(false)
}

fn write_gx_indirect_command(
    session: &mut crate::guest_memory::GuestMemorySession,
    opcode: u8,
    parameters: &[u32],
) -> bool {
    let Some(expected) = arkeon_ds_services::geometry_fifo::gx_opcode_parameter_count(opcode)
    else {
        return false;
    };
    if usize::from(expected) != parameters.len() || opcode < 0x10 {
        return false;
    }
    let Some(address) = (u32::from(opcode) - 0x10)
        .checked_mul(4)
        .and_then(|offset| {
            arkeon_ds_services::geometry_fifo::GX_COMMAND_PORTS_ADDRESS_BASE.checked_add(offset)
        })
    else {
        return false;
    };

    if parameters.is_empty() {
        return write_u32(session, address, 0);
    }
    for parameter in parameters {
        if !write_u32(session, address, *parameter) {
            return false;
        }
    }
    true
}

fn set_visible_planes(address: u32, planes: i32) -> bool {
    if planes < 0 || (planes as u32) & !0x1F != 0 {
        return false;
    }
    with_active_session_mut(|session| {
        let Some(current) = read_u32(session, address) else {
            return false;
        };
        write_u32(
            session,
            address,
            (current & !DISPCNT_VISIBLE_PLANES_MASK)
                | (((planes as u32) << DISPCNT_VISIBLE_PLANES_SHIFT) & DISPCNT_VISIBLE_PLANES_MASK),
        )
    })
    .unwrap_or(false)
}

/// Instala um callback único e stateless para as APIs NNS de geometria.
pub(crate) fn ensure_nns_geometry_command_sink() -> bool {
    *NNS_GEOMETRY_COMMAND_SINK_INSTALLED.get_or_init(|| {
        arkeon_pokeplatinum::nns_g3d_global::install_geometry_command_sink(
            submit_nns_g3d_geometry_command,
        )
    })
}

/// Encaminha um comando NNS completo para a porta indireta correspondente da FIFO GX guest.
///
/// # Safety
///
/// Quando `parameter_count` é maior que zero, `parameters` deve apontar para pelo
/// menos essa quantidade de valores `u32` inicializados, alinhados e legíveis durante
/// toda a chamada síncrona. Com zero parâmetros, o ponteiro é ignorado.
#[allow(unsafe_code)]
pub unsafe extern "C" fn submit_nns_g3d_geometry_command(
    opcode: u8,
    parameters: *const u32,
    parameter_count: u32,
) -> core::ffi::c_int {
    let Some(expected_parameters) =
        arkeon_ds_services::geometry_fifo::gx_opcode_parameter_count(opcode)
    else {
        record_failure();
        return -1;
    };
    if parameter_count > 32
        || parameter_count != u32::from(expected_parameters)
        || (parameter_count != 0
            && (parameters.is_null()
                || !(parameters as usize).is_multiple_of(core::mem::align_of::<u32>())))
    {
        record_failure();
        return -1;
    }
    let Some(port_offset) = u32::from(opcode).checked_sub(0x10) else {
        record_failure();
        return -1;
    };
    let address =
        arkeon_ds_services::geometry_fifo::GX_COMMAND_PORTS_ADDRESS_BASE + port_offset * 4;
    let parameter_slice: &[u32] = if parameter_count == 0 {
        &[]
    } else {
        // SAFETY: o C envia um array alinhado e válido durante a chamada síncrona.
        unsafe { core::slice::from_raw_parts(parameters, parameter_count as usize) }
    };
    let result = with_active_session_mut(|session| {
        if parameter_slice.is_empty() {
            return write_u32(session, address, 0);
        }
        for parameter in parameter_slice {
            if !write_u32(session, address, *parameter) {
                return false;
            }
        }
        true
    });
    match result {
        Some(true) => 0,
        Some(false) | None => {
            record_failure();
            -1
        }
    }
}

/// Número de chamadas GX que falharam por ausência de binding ou MMIO.
#[must_use]
pub fn gx_api_failure_count() -> u32 {
    #[cfg(test)]
    {
        TEST_API_FAILURES.with(Cell::get)
    }

    #[cfg(not(test))]
    {
        API_FAILURES.load(Ordering::Acquire)
    }
}

/// Estado host de GX_Init.
#[must_use]
pub fn gx_is_initialized() -> bool {
    GX_INITIALIZED.load(Ordering::Acquire)
}

/// Readback dos bits de power GX atualmente pedidos pelo jogo.
#[must_use]
pub fn gx_power_state() -> u32 {
    GX_POWER_STATE.load(Ordering::Acquire)
}

/// Reseta os sinais host de GX antes de preparar uma nova sessão.
pub fn reset_platinum_gx_api_state_for_session() {
    GX_INITIALIZED.store(false, Ordering::Release);
    GX_POWER_STATE.store(0, Ordering::Release);

    #[cfg(test)]
    TEST_API_FAILURES.with(|count| count.set(0));

    #[cfg(not(test))]
    API_FAILURES.store(0, Ordering::Release);
}

/// GX_SetPower escreve os quatro bits principais de alimentação em POWCNT1.
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_SetPower")]
pub extern "C" fn gx_set_power(power: u32) {
    let result = with_active_session_mut(|session| {
        let Some(current) = read_u16(session, POWCNT1) else {
            return false;
        };
        let next = (current & !0x000F) | (power as u16 & 0x000F);
        write_u16(session, POWCNT1, next)
    });
    if result == Some(true) {
        GX_POWER_STATE.store(power & 0x000F, Ordering::Release);
    } else {
        record_failure();
    }
}

/// GX_Init inicializa DISPCNT/BG control dos dois engines sem inventar estado de cena.
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_Init")]
pub extern "C" fn gx_init() {
    let result = with_active_session_mut(|session| {
        if !write_u32(session, MAIN_DISPCNT, 0) || !write_u32(session, SUB_DISPCNT, 0) {
            return false;
        }
        for address in [
            0x0400_0008,
            0x0400_000A,
            0x0400_000C,
            0x0400_000E,
            0x0400_1008,
            0x0400_100A,
            0x0400_100C,
            0x0400_100E,
        ] {
            if !write_u16(session, address, 0) {
                return false;
            }
        }
        true
    });
    if result == Some(true) {
        GX_INITIALIZED.store(true, Ordering::Release);
    } else {
        record_failure();
    }
}

/// GX_DispOff seleciona o modo de display desligado no engine principal.
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_DispOff")]
pub extern "C" fn gx_disp_off() {
    let result = with_active_session_mut(|session| {
        let Some(current) = read_u32(session, MAIN_DISPCNT) else {
            return false;
        };
        write_u32(session, MAIN_DISPCNT, current & !(3 << 16))
    });
    if result != Some(true) {
        record_failure();
    }
}

/// GXS_DispOff seleciona o modo de display desligado no engine secundário.
#[allow(non_snake_case)]
#[unsafe(export_name = "GXS_DispOff")]
pub extern "C" fn gxs_disp_off() {
    let result = with_active_session_mut(|session| {
        let Some(current) = read_u32(session, SUB_DISPCNT) else {
            return false;
        };
        write_u32(session, SUB_DISPCNT, current & !(3 << 16))
    });
    if result != Some(true) {
        record_failure();
    }
}

/// GX_SetDispSelect usa POWCNT1.LCD_SWAP para selecionar a ligação das telas.
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_SetDispSelect")]
pub extern "C" fn gx_set_disp_select(select: u32) {
    let result = with_active_session_mut(|session| {
        let Some(current) = read_u16(session, POWCNT1) else {
            return false;
        };
        let next = if select == 0 {
            current & !POWCNT_LCD_SWAP
        } else {
            current | POWCNT_LCD_SWAP
        };
        write_u16(session, POWCNT1, next)
    });
    if result != Some(true) {
        record_failure();
    }
}

/// GX_VBlankIntr controla DISPSTAT.VBlank IRQ enable e devolve o bit anterior.
///
/// O retorno é o valor de máscara original do NitroSDK (zero ou `0x0008`).
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_VBlankIntr")]
pub extern "C" fn gx_vblank_intr(enable: i32) -> i32 {
    let mut previous = 0_u16;
    let result = with_active_session_mut(|session| {
        let Some(current) = read_u16(session, DISPSTAT) else {
            return false;
        };
        previous = current & DISPSTAT_VBLANK_IRQ;
        let next = if enable != 0 {
            current | DISPSTAT_VBLANK_IRQ
        } else {
            current & !DISPSTAT_VBLANK_IRQ
        };
        write_u16(session, DISPSTAT, next)
    });
    if result == Some(true) {
        i32::from(previous)
    } else {
        record_failure();
        0
    }
}

/// GX_HBlankIntr controla DISPSTAT.HBlank IRQ enable e devolve o bit anterior.
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_HBlankIntr")]
pub extern "C" fn gx_hblank_intr(enable: i32) -> i32 {
    let mut previous = 0_u16;
    let result = with_active_session_mut(|session| {
        let Some(current) = read_u16(session, DISPSTAT) else {
            return false;
        };
        previous = current & DISPSTAT_HBLANK_IRQ;
        let next = if enable != 0 {
            current | DISPSTAT_HBLANK_IRQ
        } else {
            current & !DISPSTAT_HBLANK_IRQ
        };
        write_u16(session, DISPSTAT, next)
    });
    if result == Some(true) {
        i32::from(previous)
    } else {
        record_failure();
        0
    }
}

/// GX_IsHBlank lê DISPSTAT.HBLK (zero ou a máscara 0x0002).
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_IsHBlank")]
pub extern "C" fn gx_is_hblank() -> i32 {
    match with_active_session_mut(|session| read_u16(session, DISPSTAT)).flatten() {
        Some(status) => i32::from(status & DISPSTAT_HBLANK_STATUS),
        None => {
            record_failure();
            0
        }
    }
}

/// GX_GetVCount lê o registrador de scanline VCOUNT (0..263).
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_GetVCount")]
pub extern "C" fn gx_get_vcount() -> i32 {
    match with_active_session_mut(|session| read_u16(session, VCOUNT)).flatten() {
        Some(count) => i32::from(count & VCOUNT_MASK),
        None => {
            record_failure();
            0
        }
    }
}

/// Reconstrói as pilhas de textura, projeção e posição/vetor como NitroSDK.
///
/// O ACK W1C é aplicado à sessão primeiro (ele zera o ponteiro de projeção
/// neste backend); em seguida, os comandos MTX são colocados na FIFO, em ordem.
/// Ao contrário do busy-wait do hardware, a versão host falha fechada se o bit
/// de acesso à pilha estiver ativo, em vez de bloquear a thread do jogo.
#[allow(non_snake_case)]
#[unsafe(export_name = "G3X_InitMtxStack")]
pub extern "C" fn g3x_init_mtx_stack() {
    let result = with_active_session_mut(|session| {
        let Some(status) = read_u32(session, GX_STATUS) else {
            return false;
        };
        if status & GXSTAT_MATRIX_STACK_BUSY != 0 {
            return false;
        }
        if !write_u32(session, GX_STATUS, status | GXSTAT_MATRIX_STACK_ACK) {
            return false;
        }
        let Some(status_after_ack) = read_u32(session, GX_STATUS) else {
            return false;
        };
        if status_after_ack & GXSTAT_MATRIX_STACK_BUSY != 0 {
            return false;
        }

        let position_level = (status_after_ack & GXSTAT_MATRIX_STACK_POINTER_MASK) >> 8;
        let projection_level = if status_after_ack & GXSTAT_PROJECTION_STACK_POINTER != 0 {
            1
        } else {
            0
        };

        // Texture stack -> identity.
        if !write_gx_indirect_command(session, 0x10, &[3])
            || !write_gx_indirect_command(session, 0x15, &[])
            // Projection stack -> pop its current depth, then identity.
            || !write_gx_indirect_command(session, 0x10, &[0])
        {
            return false;
        }
        if projection_level != 0 && !write_gx_indirect_command(session, 0x12, &[projection_level]) {
            return false;
        }
        if !write_gx_indirect_command(session, 0x15, &[])
            // Position/vector stack -> pop its current depth, then identity.
            || !write_gx_indirect_command(session, 0x10, &[2])
            || !write_gx_indirect_command(session, 0x12, &[position_level])
            || !write_gx_indirect_command(session, 0x15, &[])
        {
            return false;
        }
        true
    });
    if result != Some(true) {
        record_failure();
    }
}

/// Ajusta o modo toon/highlight no registrador DISP3DCNT.
#[allow(non_snake_case)]
#[unsafe(export_name = "G3X_SetShading")]
pub extern "C" fn g3x_set_shading(shading: i32) {
    if !(0..=1).contains(&shading) {
        record_failure();
        return;
    }
    let value = if shading == 0 {
        0
    } else {
        DISP3DCNT_SHADING_HIGHLIGHT
    };
    if !update_disp3dcnt(DISP3DCNT_SHADING_HIGHLIGHT, value) {
        record_failure();
    }
}

/// Configura o limiar alfa de 5 bits e habilita/desabilita alpha test.
#[allow(non_snake_case)]
#[unsafe(export_name = "G3X_AlphaTest")]
pub extern "C" fn g3x_alpha_test(enable: i32, reference: i32) {
    let result = with_active_session_mut(|session| {
        let Some(current) = read_u16(session, DISP3DCNT) else {
            return false;
        };
        if enable != 0
            && (!(0..=31).contains(&reference)
                || !write_u16(session, ALPHA_TEST_REF, reference as u16))
        {
            return false;
        }
        let next = if enable != 0 {
            current | DISP3DCNT_ALPHA_TEST
        } else {
            current & !DISP3DCNT_ALPHA_TEST
        };
        write_u16(session, DISP3DCNT, next)
    });
    if result != Some(true) {
        record_failure();
    }
}

/// Habilita ou desabilita mistura alfa no motor de renderização 3D.
#[allow(non_snake_case)]
#[unsafe(export_name = "G3X_AlphaBlend")]
pub extern "C" fn g3x_alpha_blend(enable: i32) {
    let value = if enable != 0 {
        DISP3DCNT_ALPHA_BLEND
    } else {
        0
    };
    if !update_disp3dcnt(DISP3DCNT_ALPHA_BLEND, value) {
        record_failure();
    }
}

/// Habilita ou desabilita antialiasing no motor de renderização 3D.
#[allow(non_snake_case)]
#[unsafe(export_name = "G3X_AntiAlias")]
pub extern "C" fn g3x_antialias(enable: i32) {
    let value = if enable != 0 { DISP3DCNT_ANTIALIAS } else { 0 };
    if !update_disp3dcnt(DISP3DCNT_ANTIALIAS, value) {
        record_failure();
    }
}

/// Habilita ou desabilita contorno de polígonos.
#[allow(non_snake_case)]
#[unsafe(export_name = "G3X_EdgeMarking")]
pub extern "C" fn g3x_edge_marking(enable: i32) {
    let value = if enable != 0 {
        DISP3DCNT_EDGE_MARKING
    } else {
        0
    };
    if !update_disp3dcnt(DISP3DCNT_EDGE_MARKING, value) {
        record_failure();
    }
}

/// Configura fog, modo de combinação, faixa de densidade e deslocamento.
#[allow(non_snake_case)]
#[unsafe(export_name = "G3X_SetFog")]
pub extern "C" fn g3x_set_fog(enable: i32, fog_mode: i32, fog_slope: i32, fog_offset: i32) {
    let result = with_active_session_mut(|session| {
        let Some(current) = read_u16(session, DISP3DCNT) else {
            return false;
        };
        if enable == 0 {
            return write_u16(session, DISP3DCNT, current & !DISP3DCNT_FOG_ENABLE);
        }
        if !(0..=1).contains(&fog_mode)
            || !(0..=10).contains(&fog_slope)
            || !(0..=0x7FFF).contains(&fog_offset)
            || !write_u16(session, FOG_OFFSET, fog_offset as u16)
        {
            return false;
        }
        let fog_fields = DISP3DCNT_FOG_ENABLE
            | if fog_mode == 0 {
                0
            } else {
                DISP3DCNT_FOG_ALPHA
            }
            | ((fog_slope as u16) << 8);
        let fog_mask = DISP3DCNT_FOG_ENABLE | DISP3DCNT_FOG_ALPHA | DISP3DCNT_FOG_SLOPE_MASK;
        write_u16(session, DISP3DCNT, (current & !fog_mask) | fog_fields)
    });
    if result != Some(true) {
        record_failure();
    }
}

/// Configura a cor de fundo, alpha, profundidade e ID usados pelo clear 3D.
#[allow(non_snake_case)]
#[unsafe(export_name = "G3X_SetClearColor")]
pub extern "C" fn g3x_set_clear_color(rgb: u16, alpha: i32, depth: i32, polygon_id: i32, fog: i32) {
    if rgb > 0x7FFF
        || !(0..=31).contains(&alpha)
        || !(0..=0x7FFF).contains(&depth)
        || !(0..=63).contains(&polygon_id)
    {
        record_failure();
        return;
    }
    let clear_color = u32::from(rgb)
        | (u32::from(fog != 0) << 15)
        | ((alpha as u32) << 16)
        | ((polygon_id as u32) << 24);
    let result = with_active_session_mut(|session| {
        write_u32(session, CLEAR_COLOR, clear_color)
            && write_u16(session, CLEAR_DEPTH, depth as u16)
    });
    if result != Some(true) {
        record_failure();
    }
}

/// Configura a cor e a opacidade global do fog.
#[allow(non_snake_case)]
#[unsafe(export_name = "G3X_SetFogColor")]
pub extern "C" fn g3x_set_fog_color(rgb: u16, alpha: i32) {
    if rgb > 0x7FFF || !(0..=31).contains(&alpha) {
        record_failure();
        return;
    }
    let packed = u32::from(rgb) | ((alpha as u32) << 16);
    if !with_active_session_mut(|session| write_u32(session, FOG_COLOR, packed)).unwrap_or(false) {
        record_failure();
    }
}

/// Escreve os oito valores RGB555 da tabela de contorno no MMIO do guest.
///
/// A tabela do DS ocupa 16 bytes em 0x04000330. O chamador fornece oito
/// halfwords GXRgb; valores com o bit 15 ativo são recusados antes de qualquer
/// escrita, para evitar deixar uma tabela parcialmente atualizada.
///
/// # Safety
///
/// `rgb_8` deve apontar para oito valores u16 legíveis e alinhados durante
/// toda a chamada.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(export_name = "G3X_SetEdgeColorTable")]
pub unsafe extern "C" fn g3x_set_edge_color_table(rgb_8: *const u16) {
    if rgb_8.is_null() || !(rgb_8 as usize).is_multiple_of(core::mem::align_of::<u16>()) {
        record_failure();
        return;
    }

    // SAFETY: validade e alinhamento do buffer fazem parte do contrato C desta API.
    let colors = unsafe { slice::from_raw_parts(rgb_8, EDGE_COLOR_COUNT) };
    if colors.iter().any(|color| color & !0x7FFF != 0) {
        record_failure();
        return;
    }

    let result =
        with_active_session_mut(|session| {
            colors.iter().copied().enumerate().all(|(index, color)| {
                write_u16(session, EDGE_COLOR_TABLE + (index as u32) * 2, color)
            })
        });
    if result != Some(true) {
        record_failure();
    }
}

/// Escreve a tabela de 32 densidades de fog (oito palavras empacotadas).
///
/// Cada u32 contém quatro densidades de 7 bits, na ordem little-endian
/// observada pelo MMIO do DS. O bit alto de cada byte é reservado e deve ser
/// zero. A região MMIO ocupa 32 bytes a partir de 0x04000360.
///
/// # Safety
///
/// `fog_table` deve apontar para oito valores u32 legíveis e alinhados durante
/// toda a chamada.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(export_name = "G3X_SetFogTable")]
pub unsafe extern "C" fn g3x_set_fog_table(fog_table: *const u32) {
    if fog_table.is_null() || !(fog_table as usize).is_multiple_of(core::mem::align_of::<u32>()) {
        record_failure();
        return;
    }

    // SAFETY: validade e alinhamento do buffer fazem parte do contrato C desta API.
    let words = unsafe { slice::from_raw_parts(fog_table, FOG_DENSITY_WORD_COUNT) };
    if words
        .iter()
        .any(|word| word & FOG_DENSITY_RESERVED_BITS != 0)
    {
        record_failure();
        return;
    }

    let result =
        with_active_session_mut(|session| {
            words.iter().copied().enumerate().all(|(index, word)| {
                write_u32(session, FOG_DENSITY_TABLE + (index as u32) * 4, word)
            })
        });
    if result != Some(true) {
        record_failure();
    }
}

/// Define o retângulo de desenho 3D por meio do comando GX Viewport.
#[allow(non_snake_case)]
#[unsafe(export_name = "G3_ViewPort")]
pub extern "C" fn g3_viewport(x1: i32, y1: i32, x2: i32, y2: i32) {
    if !(0..=255).contains(&x1)
        || !(0..=191).contains(&y1)
        || !(0..=255).contains(&x2)
        || !(0..=191).contains(&y2)
    {
        record_failure();
        return;
    }
    let packed = x1 as u32 | ((y1 as u32) << 8) | ((x2 as u32) << 16) | ((y2 as u32) << 24);
    let result =
        with_active_session_mut(|session| write_gx_indirect_command(session, 0x60, &[packed]));
    if result != Some(true) {
        record_failure();
    }
}

/// NitroSDK G3X_Reset reconhece o estado W1C de GXSTAT.
///
/// A sessão registra o pedido de reset das pilhas; GxGeometryHostSession
/// encaminha esse pedido ao Eidos no próximo drain, antes de consumir a FIFO.
#[allow(non_snake_case)]
#[unsafe(export_name = "G3X_Reset")]
pub extern "C" fn g3x_reset() {
    let result = with_active_session_mut(|session| {
        let Some(status) = read_u32(session, GX_STATUS) else {
            return false;
        };
        // NitroSDK waits for GXSTAT.BUSY to clear before touching stack state.
        // The host is cooperative rather than spinning: a reset requested
        // during an active drain is rejected and counted by the C ABI.
        if status & GXSTAT_GEOMETRY_BUSY != 0 {
            return false;
        }
        let Some(display_3d_control) = read_u16(session, DISP3DCNT) else {
            return false;
        };
        if !write_u32(session, GX_STATUS, status | GXSTAT_MATRIX_STACK_ACK)
            || !write_u16(
                session,
                DISP3DCNT,
                display_3d_control | DISP3DCNT_GX_ENABLE | DISP3DCNT_RENDER_ENABLE,
            )
        {
            return false;
        }

        // G3X_ResetMtxStack is handled by GxGeometryHostSession through
        // acknowledge_stack_reset on the next drain. These three register
        // writes are the remaining observable tail of the original NitroSDK
        // routine and must remain ordered before a following SWAP_BUFFERS.
        write_u32(session, GX_POLYGON_ATTR_PORT, 0x001F_0080)
            && write_u32(session, GX_TEXIMAGE_PARAM_PORT, 0)
            && write_u32(session, GX_TEXPLTT_BASE_PORT, 0)
    });
    if result != Some(true) {
        record_failure();
    }
}

/// NitroSDK G3_SwapBuffers publica o opcode 0x50 pela porta indireta DS.
///
/// sort_mode e buffer_mode são enums Nitro de 32 bits: AUTO/MANUAL = 0/1
/// e Z/W = 0/1. O consumidor GX host processa a entrada no próximo drain,
/// usando o caminho de SWAP_BUFFERS do Eidos e publicando o novo framebuffer.
#[allow(non_snake_case)]
#[unsafe(export_name = "G3_SwapBuffers")]
pub extern "C" fn g3_swap_buffers(sort_mode: core::ffi::c_int, buffer_mode: core::ffi::c_int) {
    if !(0..=1).contains(&sort_mode) || !(0..=1).contains(&buffer_mode) {
        record_failure();
        return;
    }

    let packed = sort_mode as u32 | ((buffer_mode as u32) << 1);
    let result =
        with_active_session_mut(|session| write_u32(session, GX_SWAP_BUFFERS_PORT, packed));
    if result != Some(true) {
        record_failure();
    }
}

/// GX_SetVisiblePlane altera somente os cinco bits de habilitação BG0-BG3/OBJ.
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_SetVisiblePlane")]
pub extern "C" fn gx_set_visible_plane(planes: core::ffi::c_int) {
    if !set_visible_planes(MAIN_DISPCNT, planes) {
        record_failure();
    }
}

/// GXS_SetVisiblePlane altera somente os cinco bits de habilitação do engine B.
#[allow(non_snake_case)]
#[unsafe(export_name = "GXS_SetVisiblePlane")]
pub extern "C" fn gxs_set_visible_plane(planes: core::ffi::c_int) {
    if !set_visible_planes(SUB_DISPCNT, planes) {
        record_failure();
    }
}

/// GX_DispOn seleciona o modo GRAPHICS sem sobrescrever camadas ou janelas.
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_DispOn")]
pub extern "C" fn gx_disp_on() {
    if !with_active_session_mut(|session| {
        let Some(current) = read_u32(session, MAIN_DISPCNT) else {
            return false;
        };
        write_u32(
            session,
            MAIN_DISPCNT,
            (current & !DISPCNT_MODE_MASK) | DISPCNT_MODE_GRAPHICS,
        )
    })
    .unwrap_or(false)
    {
        record_failure();
    }
}

/// GXS_DispOn seleciona o modo GRAPHICS do engine B.
#[allow(non_snake_case)]
#[unsafe(export_name = "GXS_DispOn")]
pub extern "C" fn gxs_disp_on() {
    if !with_active_session_mut(|session| {
        let Some(current) = read_u32(session, SUB_DISPCNT) else {
            return false;
        };
        write_u32(
            session,
            SUB_DISPCNT,
            (current & !DISPCNT_MODE_MASK) | DISPCNT_MODE_GRAPHICS,
        )
    })
    .unwrap_or(false)
    {
        record_failure();
    }
}

const DISPCNT_OBJ_MAPPING_MASK: u32 = (1 << 4) | (3 << 20);
const OBJ_MODE_2D: u32 = 0;
const OBJ_MODE_1D_32K: u32 = 1 << 4;
const OBJ_MODE_1D_64K: u32 = (1 << 4) | (1 << 20);
const OBJ_MODE_1D_128K: u32 = (1 << 4) | (2 << 20);
const OBJ_MODE_1D_256K: u32 = (1 << 4) | (3 << 20);

fn set_obj_vram_mode(dispcnt: u32, mode: u32, allow_256k: bool) {
    let valid = matches!(
        mode,
        OBJ_MODE_2D | OBJ_MODE_1D_32K | OBJ_MODE_1D_64K | OBJ_MODE_1D_128K
    ) || (allow_256k && mode == OBJ_MODE_1D_256K);
    let result = valid
        .then(|| {
            with_active_session_mut(|session| {
                let current = read_u32(session, dispcnt)?;
                write_u32(
                    session,
                    dispcnt,
                    (current & !DISPCNT_OBJ_MAPPING_MASK) | mode,
                )
                .then_some(())
            })
            .flatten()
        })
        .flatten();
    if result.is_none() {
        record_failure();
    }
}

fn get_obj_vram_mode(dispcnt: u32) -> u32 {
    let mode = with_active_session_mut(|session| {
        read_u32(session, dispcnt).map(|value| value & DISPCNT_OBJ_MAPPING_MASK)
    })
    .flatten();
    mode.unwrap_or_else(|| {
        record_failure();
        OBJ_MODE_2D
    })
}

/// `GX_SetOBJVRamModeChar`: DISPCNT bit 4 (1D mapping) and bits 20-21 (boundary), main engine.
/// Values outside the five Nitro encodings are refused and counted.
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_SetOBJVRamModeChar")]
pub extern "C" fn gx_set_obj_vram_mode_char(mode: u32) {
    set_obj_vram_mode(MAIN_DISPCNT, mode, true);
}

/// `GXS_SetOBJVRamModeChar`: the sub engine has no 256 KiB OBJ window, so that mode is refused.
#[allow(non_snake_case)]
#[unsafe(export_name = "GXS_SetOBJVRamModeChar")]
pub extern "C" fn gxs_set_obj_vram_mode_char(mode: u32) {
    set_obj_vram_mode(SUB_DISPCNT, mode, false);
}

/// `GX_GetOBJVRamModeChar`: reads the mapping mode back from the main DISPCNT.
#[allow(non_snake_case)]
#[unsafe(export_name = "GX_GetOBJVRamModeChar")]
pub extern "C" fn gx_get_obj_vram_mode_char() -> u32 {
    get_obj_vram_mode(MAIN_DISPCNT)
}

/// `GXS_GetOBJVRamModeChar`: reads the mapping mode back from the sub DISPCNT.
#[allow(non_snake_case)]
#[unsafe(export_name = "GXS_GetOBJVRamModeChar")]
pub extern "C" fn gxs_get_obj_vram_mode_char() -> u32 {
    get_obj_vram_mode(SUB_DISPCNT)
}

#[cfg(test)]
mod tests {
    use super::{
        DISPCNT_MODE_GRAPHICS, DISPCNT_MODE_MASK, DISPSTAT, DISPSTAT_HBLANK_IRQ,
        DISPSTAT_HBLANK_STATUS, DISPSTAT_VBLANK_IRQ, GX_STATUS, MAIN_DISPCNT, SUB_DISPCNT,
        g3_swap_buffers, g3x_init_mtx_stack, g3x_reset, gx_api_failure_count, gx_disp_on,
        gx_get_vcount, gx_hblank_intr, gx_is_hblank, gx_power_state, gx_set_visible_plane,
        gx_vblank_intr, gxs_disp_on, gxs_set_visible_plane,
    };
    use crate::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};
    use crate::gx_bg_ffi::{
        g2_blend_none, g2s_blend_none, gx_set_visible_wnd, gxs_set_visible_wnd,
    };
    use crate::platinum_boot_ffi::{bind_platinum_boot_api, with_active_session_mut};

    #[allow(unsafe_code)]
    unsafe extern "C" {
        fn Arkeon_Pokeplatinum_NnsG3dFlushVPProbe() -> i32;
    }

    #[test]
    fn obj_vram_mode_round_trips_through_dispcnt_and_keeps_other_bits() {
        use super::{
            gx_get_obj_vram_mode_char, gx_set_obj_vram_mode_char, gxs_get_obj_vram_mode_char,
            gxs_set_obj_vram_mode_char,
        };
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);
        let seed = with_active_session_mut(|active| {
            active
                .write_u32_le(
                    GuestMemoryDomain::Arm9,
                    GuestAddress::new(MAIN_DISPCNT),
                    0x0001_0F20,
                )
                .is_ok()
        });
        assert_eq!(seed, Some(true));
        let before = gx_api_failure_count();

        gx_set_obj_vram_mode_char(0x10 | (2 << 20));
        assert_eq!(gx_get_obj_vram_mode_char(), 0x10 | (2 << 20));
        gx_set_obj_vram_mode_char(0x10 | (3 << 20));
        assert_eq!(gx_get_obj_vram_mode_char(), 0x10 | (3 << 20));
        gx_set_obj_vram_mode_char(0);
        assert_eq!(gx_get_obj_vram_mode_char(), 0);
        let dispcnt = with_active_session_mut(|active| {
            active
                .read_u32_le(GuestMemoryDomain::Arm9, GuestAddress::new(MAIN_DISPCNT))
                .unwrap()
        });
        assert_eq!(
            dispcnt,
            Some(0x0001_0F20),
            "other DISPCNT bits must survive"
        );

        gxs_set_obj_vram_mode_char(0x10 | (1 << 20));
        assert_eq!(gxs_get_obj_vram_mode_char(), 0x10 | (1 << 20));
        assert_eq!(gx_api_failure_count(), before);

        // Invalid encodings and the sub engine's missing 256K mode are refused.
        gx_set_obj_vram_mode_char(0x20);
        gxs_set_obj_vram_mode_char(0x10 | (3 << 20));
        assert_eq!(gxs_get_obj_vram_mode_char(), 0x10 | (1 << 20));
        assert_eq!(gx_api_failure_count(), before + 2);
    }

    #[test]
    fn gx_interrupt_enable_apis_return_previous_bits_and_preserve_dispstat() {
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);
        let initial = 0xA5A1_u16;
        let write = with_active_session_mut(|active| {
            active.write_u16_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(DISPSTAT),
                initial,
            )
        });
        assert_eq!(write, Some(Ok(())));
        assert!(matches!(
            with_active_session_mut(|active| active.update_display_timing(0, 192, 0)),
            Some(Ok(_))
        ));

        assert_eq!(gx_hblank_intr(1), 0);
        assert_eq!(gx_vblank_intr(1), 0);
        let enabled = with_active_session_mut(|active| {
            active.read_u16_le(GuestMemoryDomain::Arm9, GuestAddress::new(DISPSTAT))
        });
        assert_eq!(enabled, Some(Ok(0xA5B9)));

        assert_eq!(gx_hblank_intr(0), i32::from(DISPSTAT_HBLANK_IRQ));
        assert_eq!(gx_vblank_intr(0), i32::from(DISPSTAT_VBLANK_IRQ));
        let disabled = with_active_session_mut(|active| {
            active.read_u16_le(GuestMemoryDomain::Arm9, GuestAddress::new(DISPSTAT))
        });
        assert_eq!(disabled, Some(Ok(initial)));
    }

    #[test]
    fn gx_hblank_and_vcount_getters_read_mmio_registers() {
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);
        let status = 0xA5A1;
        let status_write = with_active_session_mut(|active| {
            active.write_u16_le(GuestMemoryDomain::Arm9, GuestAddress::new(DISPSTAT), status)
        });
        assert_eq!(status_write, Some(Ok(())));
        assert!(matches!(
            with_active_session_mut(|active| active.update_display_timing(0, 7, 1_800)),
            Some(Ok(_))
        ));

        assert_eq!(gx_is_hblank(), i32::from(DISPSTAT_HBLANK_STATUS));
        assert_eq!(gx_get_vcount(), 7);
    }

    #[test]
    fn visible_plane_apis_update_only_the_plane_bits_of_each_engine() {
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);
        let main_before = with_active_session_mut(|active| {
            active.write_u32_le(
                GuestMemoryDomain::Arm9,
                crate::guest_memory::GuestAddress::new(MAIN_DISPCNT),
                0xA5A5_0003,
            )
        });
        assert_eq!(main_before, Some(Ok(())));

        let sub_before = with_active_session_mut(|active| {
            active.write_u32_le(
                GuestMemoryDomain::Arm9,
                crate::guest_memory::GuestAddress::new(SUB_DISPCNT),
                0x5A5A_0007,
            )
        });
        assert_eq!(sub_before, Some(Ok(())));

        gx_set_visible_plane(0x15);
        gxs_set_visible_plane(0x0A);

        let main = with_active_session_mut(|active| {
            active.read_u32_le(
                GuestMemoryDomain::Arm9,
                crate::guest_memory::GuestAddress::new(MAIN_DISPCNT),
            )
        });
        let sub = with_active_session_mut(|active| {
            active.read_u32_le(
                GuestMemoryDomain::Arm9,
                crate::guest_memory::GuestAddress::new(SUB_DISPCNT),
            )
        });
        assert_eq!(main, Some(Ok((0xA5A5_0003 & !0x1F00) | (0x15 << 8))));
        assert_eq!(sub, Some(Ok((0x5A5A_0007 & !0x1F00) | (0x0A << 8))));
    }

    #[test]
    fn display_on_selects_graphics_mode_without_clobbering_other_bits() {
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);
        let initial = 0xA5A5_003F_u32 | (2 << 16);
        for address in [MAIN_DISPCNT, SUB_DISPCNT] {
            let write = with_active_session_mut(|active| {
                active.write_u32_le(
                    GuestMemoryDomain::Arm9,
                    crate::guest_memory::GuestAddress::new(address),
                    initial,
                )
            });
            assert_eq!(write, Some(Ok(())));
        }

        gx_disp_on();
        gxs_disp_on();

        for address in [MAIN_DISPCNT, SUB_DISPCNT] {
            let value = with_active_session_mut(|active| {
                active.read_u32_le(
                    GuestMemoryDomain::Arm9,
                    crate::guest_memory::GuestAddress::new(address),
                )
            });
            assert_eq!(
                value,
                Some(Ok((initial & !DISPCNT_MODE_MASK) | DISPCNT_MODE_GRAPHICS))
            );
        }
    }

    #[test]
    fn visible_plane_api_rejects_invalid_mask_without_modifying_register() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);
        let before = with_active_session_mut(|active| {
            active.read_u32_le(
                GuestMemoryDomain::Arm9,
                crate::guest_memory::GuestAddress::new(MAIN_DISPCNT),
            )
        });
        let failures_before = gx_api_failure_count();

        gx_set_visible_plane(0x20);

        let after = with_active_session_mut(|active| {
            active.read_u32_le(
                GuestMemoryDomain::Arm9,
                crate::guest_memory::GuestAddress::new(MAIN_DISPCNT),
            )
        });
        assert_eq!(after, before);
        assert_eq!(gx_api_failure_count(), failures_before + 1);
    }

    #[test]
    fn gx_power_readback_is_bounded_to_the_four_control_bits() {
        assert!(gx_power_state() & !0x0F == 0);
    }

    #[test]
    fn g3x_render_state_apis_write_expected_mmio_fields() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);

        let seeded =
            with_active_session_mut(|active| super::write_u16(active, super::DISP3DCNT, 0x8001));
        assert_eq!(seeded, Some(true));

        super::g3x_set_shading(1);
        super::g3x_alpha_test(1, 17);
        super::g3x_alpha_blend(1);
        super::g3x_antialias(1);
        super::g3x_edge_marking(1);
        super::g3x_set_fog(1, 1, 4, 0x1234);
        super::g3x_set_clear_color(0x1234, 17, 0x5678, 42, 1);
        super::g3x_set_fog_color(0x2345, 23);

        let state = with_active_session_mut(|active| {
            (
                super::read_u16(active, super::DISP3DCNT),
                super::read_u16(active, super::ALPHA_TEST_REF),
                super::read_u16(active, super::FOG_OFFSET),
                super::read_u32(active, super::CLEAR_COLOR),
                super::read_u16(active, super::CLEAR_DEPTH),
                super::read_u32(active, super::FOG_COLOR),
            )
        })
        .expect("sessão guest deve continuar vinculada");

        let control = state.0.expect("DISP3DCNT deve permanecer legível");
        assert_eq!(
            control & 0x8001,
            0x8001,
            "bits não relacionados são preservados"
        );
        assert_eq!(
            control
                & (super::DISP3DCNT_SHADING_HIGHLIGHT
                    | super::DISP3DCNT_ALPHA_TEST
                    | super::DISP3DCNT_ALPHA_BLEND
                    | super::DISP3DCNT_ANTIALIAS
                    | super::DISP3DCNT_EDGE_MARKING
                    | super::DISP3DCNT_FOG_ALPHA
                    | super::DISP3DCNT_FOG_ENABLE
                    | super::DISP3DCNT_FOG_SLOPE_MASK),
            super::DISP3DCNT_SHADING_HIGHLIGHT
                | super::DISP3DCNT_ALPHA_TEST
                | super::DISP3DCNT_ALPHA_BLEND
                | super::DISP3DCNT_ANTIALIAS
                | super::DISP3DCNT_EDGE_MARKING
                | super::DISP3DCNT_FOG_ALPHA
                | super::DISP3DCNT_FOG_ENABLE
                | (4 << 8)
        );
        assert_eq!(state.1, Some(17));
        assert_eq!(state.2, Some(0x1234));
        assert_eq!(state.3, Some(0x2A11_9234));
        assert_eq!(state.4, Some(0x5678));
        assert_eq!(state.5, Some(0x0017_2345));
    }

    #[test]
    fn g3x_edge_and_fog_tables_copy_all_packed_values_to_guest_mmio() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);
        let edge_colors = [
            0x001F_u16, 0x03E0, 0x7C00, 0x4210, 0x2108, 0x6318, 0x56B5, 0x7FFF,
        ];
        // Four 7-bit fog densities are packed in each little-endian u32.
        let fog_words = [
            0x7F_60_40_00_u32,
            0x70_50_30_10,
            0x7E_6E_5E_4E,
            0x7D_6D_5D_4D,
            0x7C_6C_5C_4C,
            0x7B_6B_5B_4B,
            0x7A_6A_5A_4A,
            0x79_69_59_49,
        ];
        let failures_before = gx_api_failure_count();

        // SAFETY: os dois arrays têm o comprimento e alinhamento exigidos pela ABI.
        unsafe {
            super::g3x_set_edge_color_table(edge_colors.as_ptr());
            super::g3x_set_fog_table(fog_words.as_ptr());
        }

        let state = with_active_session_mut(|active| {
            let edge = core::array::from_fn(|index| {
                super::read_u16(active, super::EDGE_COLOR_TABLE + (index as u32) * 2)
                    .expect("registro edge color deve ser legível")
            });
            let fog = core::array::from_fn(|index| {
                super::read_u32(active, super::FOG_DENSITY_TABLE + (index as u32) * 4)
                    .expect("registro fog deve ser legível")
            });
            (edge, fog)
        })
        .expect("sessão guest deve continuar vinculada");
        assert_eq!(state.0, edge_colors);
        assert_eq!(state.1, fog_words);
        assert_eq!(gx_api_failure_count(), failures_before);
    }

    #[test]
    fn g3x_edge_and_fog_tables_reject_reserved_bits_without_partial_writes() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);
        let edge_seed = [0x1234_u16; 8];
        let fog_seed = [0x1234_5678_u32; 8];
        let edge_invalid = [
            0x1234_u16, 0x1234, 0x1234, 0x1234, 0x1234, 0x1234, 0x1234, 0x9234,
        ];
        let mut fog_invalid = fog_seed;
        fog_invalid[7] = 0x0080_0000;
        let failures_before = gx_api_failure_count();

        // SAFETY: os buffers são válidos; apenas seus valores codificados são inválidos.
        unsafe {
            super::g3x_set_edge_color_table(edge_seed.as_ptr());
            super::g3x_set_fog_table(fog_seed.as_ptr());
        }
        let before = with_active_session_mut(|active| {
            let edge = core::array::from_fn(|index| {
                super::read_u16(active, super::EDGE_COLOR_TABLE + (index as u32) * 2)
                    .expect("registro edge color deve ser legível")
            });
            let fog = core::array::from_fn(|index| {
                super::read_u32(active, super::FOG_DENSITY_TABLE + (index as u32) * 4)
                    .expect("registro fog deve ser legível")
            });
            (edge, fog)
        })
        .expect("sessão guest deve continuar vinculada");

        unsafe {
            super::g3x_set_edge_color_table(edge_invalid.as_ptr());
            super::g3x_set_fog_table(fog_invalid.as_ptr());
        }

        let after = with_active_session_mut(|active| {
            let edge = core::array::from_fn(|index| {
                super::read_u16(active, super::EDGE_COLOR_TABLE + (index as u32) * 2)
                    .expect("registro edge color deve ser legível")
            });
            let fog = core::array::from_fn(|index| {
                super::read_u32(active, super::FOG_DENSITY_TABLE + (index as u32) * 4)
                    .expect("registro fog deve ser legível")
            });
            (edge, fog)
        })
        .expect("sessão guest deve continuar vinculada");

        assert_eq!(before, (edge_seed, fog_seed));
        assert_eq!(after, before, "tabelas inválidas não podem alterar MMIO");
        assert_eq!(gx_api_failure_count(), failures_before + 2);
    }

    #[test]
    fn g3_viewport_is_sent_through_the_indirect_geometry_fifo() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);
        let failures_before = super::gx_api_failure_count();

        super::g3_viewport(0, 0, 255, 191);

        let entry = with_active_session_mut(|active| active.take_geometry_fifo_pipe_entry())
            .flatten()
            .expect("viewport deve gerar uma entrada GX");
        assert_eq!(entry.opcode, 0x60);
        assert_eq!(entry.parameter, 0xBFFF_0000);
        assert_eq!(super::gx_api_failure_count(), failures_before);
    }

    #[test]
    fn g3x_render_state_apis_reject_invalid_fields_without_mutating_registers() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);
        let seeded = with_active_session_mut(|active| {
            super::write_u16(active, super::DISP3DCNT, 0x0001)
                && super::write_u16(active, super::ALPHA_TEST_REF, 9)
        });
        assert_eq!(seeded, Some(true));
        let failures_before = super::gx_api_failure_count();

        super::g3x_set_shading(2);
        super::g3x_alpha_test(1, 32);
        super::g3x_set_fog(1, 2, 4, 0x1234);
        super::g3x_set_clear_color(0xFFFF, 17, 0x5678, 42, 1);
        super::g3x_set_fog_color(0x2345, 32);
        super::g3_viewport(0, 0, 256, 191);

        let state = with_active_session_mut(|active| {
            (
                super::read_u16(active, super::DISP3DCNT),
                super::read_u16(active, super::ALPHA_TEST_REF),
                active.take_geometry_fifo_pipe_entry(),
            )
        })
        .expect("sessão guest deve continuar vinculada");
        assert_eq!(state.0, Some(0x0001));
        assert_eq!(state.1, Some(9));
        assert_eq!(state.2, None);
        assert_eq!(super::gx_api_failure_count(), failures_before + 6);
    }

    #[test]
    fn original_g3x_init_mtx_stack_resets_all_matrix_modes_in_order() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);
        let failures_before = gx_api_failure_count();

        let seeded = with_active_session_mut(|active| {
            active.set_geometry_matrix_status(5, 1, false, true);
        });
        assert_eq!(seeded, Some(()));

        g3x_init_mtx_stack();

        let status = with_active_session_mut(|active| super::read_u32(active, GX_STATUS))
            .flatten()
            .expect("GXSTAT deve continuar legível após o ACK");
        assert_eq!(
            (status >> 8) & 0x1F,
            5,
            "position stack pointer is preserved"
        );
        assert_eq!(
            (status >> 13) & 1,
            0,
            "projection stack pointer is reset by ACK"
        );
        assert_eq!(status & (1 << 15), 0, "matrix stack error is acknowledged");

        let reset_requested =
            with_active_session_mut(|active| active.take_geometry_matrix_stack_reset_request());
        assert_eq!(reset_requested, Some(true));

        let entries = with_active_session_mut(|active| {
            let mut entries = Vec::new();
            while let Some(entry) = active.take_geometry_fifo_pipe_entry() {
                entries.push((entry.opcode, entry.parameter));
            }
            entries
        })
        .expect("sessão GX deve continuar vinculada");
        assert_eq!(
            entries,
            [
                (0x10, 3), // texture matrix mode
                (0x15, 0), // texture identity
                (0x10, 0), // projection matrix mode
                (0x15, 0), // projection identity (ACK already cleared its level)
                (0x10, 2), // position/vector matrix mode
                (0x12, 5), // pop the saved position/vector depth
                (0x15, 0), // position/vector identity
            ]
        );
        assert_eq!(gx_api_failure_count(), failures_before);
    }

    #[test]
    fn g3x_init_mtx_stack_fails_closed_while_stack_is_busy() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);
        let failures_before = gx_api_failure_count();

        let seeded = with_active_session_mut(|active| {
            active.set_geometry_matrix_status(4, 0, true, false);
        });
        assert_eq!(seeded, Some(()));

        g3x_init_mtx_stack();

        assert_eq!(gx_api_failure_count(), failures_before + 1);
        assert_eq!(
            with_active_session_mut(|active| active.take_geometry_matrix_stack_reset_request()),
            Some(false),
            "a busy stack must not receive a partial reset"
        );
        assert!(
            with_active_session_mut(|active| active.take_geometry_fifo_pipe_entry())
                .flatten()
                .is_none(),
            "a busy stack must not enqueue matrix commands"
        );
    }

    #[test]
    fn original_gx_reset_acknowledges_matrix_stack_and_preserves_fifo_irq_mode() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);
        let failures_before = gx_api_failure_count();

        g3x_reset();

        let reset_requested =
            with_active_session_mut(|active| active.take_geometry_matrix_stack_reset_request());
        assert_eq!(reset_requested, Some(true));
        assert_eq!(gx_api_failure_count(), failures_before);
    }

    #[test]
    fn nns_geometry_push_and_pop_use_the_guest_fifo_in_call_order() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);
        let failures_before = gx_api_failure_count();
        let nns_failures_before =
            arkeon_pokeplatinum::nns_g3d_global::geometry_command_failure_count();

        arkeon_pokeplatinum::nns_g3d_global::push_matrix();
        arkeon_pokeplatinum::nns_g3d_global::pop_matrix(3);
        arkeon_pokeplatinum::nns_g3d_global::flush_geometry_buffer();

        let first = with_active_session_mut(|active| active.take_geometry_fifo_pipe_entry())
            .flatten()
            .expect("NNS_G3dGePushMtx deve publicar uma entrada no PIPE");
        let second = with_active_session_mut(|active| active.take_geometry_fifo_pipe_entry())
            .flatten()
            .expect("NNS_G3dGePopMtx deve publicar uma entrada no PIPE");

        assert_eq!((first.opcode, first.parameter), (0x11, 0));
        assert_eq!((second.opcode, second.parameter), (0x12, 3));
        assert!(
            with_active_session_mut(|active| active.take_geometry_fifo_pipe_entry())
                .flatten()
                .is_none()
        );
        assert_eq!(gx_api_failure_count(), failures_before);
        assert_eq!(
            arkeon_pokeplatinum::nns_g3d_global::geometry_command_failure_count(),
            nns_failures_before
        );
    }

    #[test]
    fn nns_global_flush_vp_submits_ordered_matrix_and_scene_state_commands() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);
        let gx_failures_before = gx_api_failure_count();
        let nns_failures_before =
            arkeon_pokeplatinum::nns_g3d_global::geometry_command_failure_count();

        // SAFETY: a fixture usa somente dados de stack e o binding GX guest ativo.
        let status = unsafe { Arkeon_Pokeplatinum_NnsG3dFlushVPProbe() };
        assert_eq!(status, 0, "NNS global flush probe failed at stage {status}");

        let entries = with_active_session_mut(|active| {
            let mut entries = Vec::new();
            while let Some(entry) = active.take_geometry_fifo_pipe_entry() {
                entries.push(entry);
            }
            entries
        })
        .expect("binding GX guest deve permanecer ativo");
        assert_eq!(entries.len(), 46);

        assert_eq!((entries[0].opcode, entries[0].parameter), (0x10, 0));
        assert!(entries[1..17].iter().all(|entry| entry.opcode == 0x16));
        assert_eq!((entries[17].opcode, entries[17].parameter), (0x10, 2));
        assert_eq!((entries[18].opcode, entries[18].parameter), (0x15, 0));

        // FlushVP keeps V*P on the projection stack and publishes the base SRT
        // to the position/vector stack before scene lighting/material state.
        assert!(entries[19..22].iter().all(|entry| entry.opcode == 0x1C));
        assert!(entries[19..22].iter().all(|entry| entry.parameter == 0));
        assert!(entries[22..31].iter().all(|entry| entry.opcode == 0x1A));
        assert_eq!(
            entries[22..31]
                .iter()
                .map(|entry| entry.parameter)
                .collect::<Vec<_>>(),
            [1 << 12, 0, 0, 0, 1 << 12, 0, 0, 0, 1 << 12]
        );
        assert!(entries[31..34].iter().all(|entry| entry.opcode == 0x1B));
        assert!(
            entries[31..34]
                .iter()
                .all(|entry| entry.parameter == 1 << 12)
        );

        assert_eq!(
            (entries[34].opcode, entries[34].parameter),
            (0x60, 0x96C8_0403)
        );

        let packed_light = 511_u32 | (768_u32 << 10) | (128_u32 << 20);
        let first_light_color = 1 | (2 << 5) | (3 << 10);
        assert_eq!(
            (entries[35].opcode, entries[35].parameter),
            (0x32, packed_light)
        );
        assert_eq!(
            (entries[36].opcode, entries[36].parameter),
            (0x33, first_light_color)
        );
        assert_eq!((entries[37].opcode, entries[37].parameter), (0x32, 1 << 30));
        assert_eq!((entries[38].opcode, entries[38].parameter), (0x33, 1 << 30));
        assert_eq!((entries[39].opcode, entries[39].parameter), (0x32, 2 << 30));
        assert_eq!((entries[40].opcode, entries[40].parameter), (0x33, 2 << 30));
        assert_eq!((entries[41].opcode, entries[41].parameter), (0x32, 3 << 30));
        assert_eq!((entries[42].opcode, entries[42].parameter), (0x33, 3 << 30));
        let rgb = |r: u32, g: u32, b: u32| r | (g << 5) | (b << 10);
        assert_eq!(
            (entries[43].opcode, entries[43].parameter),
            (0x30, rgb(4, 5, 6) | (1 << 15) | (rgb(7, 8, 9) << 16))
        );
        assert_eq!(
            (entries[44].opcode, entries[44].parameter),
            (0x31, rgb(10, 11, 12) | (1 << 15) | (rgb(13, 14, 15) << 16))
        );
        assert_eq!(
            (entries[45].opcode, entries[45].parameter),
            (0x29, 0x0B | (2 << 6) | (31 << 16) | (13 << 24) | (1 << 15))
        );
        assert_eq!(gx_api_failure_count(), gx_failures_before);
        assert_eq!(
            arkeon_pokeplatinum::nns_g3d_global::geometry_command_failure_count(),
            nns_failures_before
        );
    }

    #[test]
    fn original_g3_swap_buffers_queues_the_hardware_swap_opcode() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);
        let failures_before = gx_api_failure_count();

        g3_swap_buffers(0, 1);

        let entry = with_active_session_mut(|active| active.take_geometry_fifo_pipe_entry())
            .flatten()
            .expect("G3_SwapBuffers deve publicar uma entrada no PIPE");
        assert_eq!(entry.opcode, 0x50);
        assert_eq!(entry.parameter, 0x02);
        assert_eq!(gx_api_failure_count(), failures_before);
    }

    #[test]
    fn invalid_g3_swap_enum_values_fail_closed_without_queueing() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);
        let failures_before = gx_api_failure_count();
        let gx_status_before = with_active_session_mut(|active| {
            active.read_u32_le(
                GuestMemoryDomain::Arm9,
                crate::guest_memory::GuestAddress::new(GX_STATUS),
            )
        });

        g3_swap_buffers(2, 1);

        assert_eq!(gx_api_failure_count(), failures_before + 1);
        assert!(
            with_active_session_mut(|active| active.take_geometry_fifo_pipe_entry())
                .flatten()
                .is_none()
        );
        assert_eq!(
            with_active_session_mut(|active| {
                active.read_u32_le(
                    GuestMemoryDomain::Arm9,
                    crate::guest_memory::GuestAddress::new(GX_STATUS),
                )
            }),
            gx_status_before,
            "um enum inválido não pode alterar os registradores GX"
        );
    }

    #[test]
    fn visible_window_apis_update_only_the_three_window_bits() {
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);
        let main_before = 0xA5A5_5A5A_u32;
        let sub_before = 0x5A5A_A5A5_u32;

        for (address, value) in [(MAIN_DISPCNT, main_before), (SUB_DISPCNT, sub_before)] {
            let write = with_active_session_mut(|active| {
                active.write_u32_le(GuestMemoryDomain::Arm9, GuestAddress::new(address), value)
            });
            assert_eq!(write, Some(Ok(())));
        }

        gx_set_visible_wnd(0x05);
        gxs_set_visible_wnd(0x02);

        let main_after = with_active_session_mut(|active| {
            active.read_u32_le(GuestMemoryDomain::Arm9, GuestAddress::new(MAIN_DISPCNT))
        });
        let sub_after = with_active_session_mut(|active| {
            active.read_u32_le(GuestMemoryDomain::Arm9, GuestAddress::new(SUB_DISPCNT))
        });
        assert_eq!(
            main_after,
            Some(Ok((main_before & !0x0000_E000) | (0x05 << 13)))
        );
        assert_eq!(
            sub_after,
            Some(Ok((sub_before & !0x0000_E000) | (0x02 << 13)))
        );
    }

    #[test]
    fn blend_none_apis_clear_their_own_registers() {
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);

        for address in [0x0400_0050, 0x0400_1050] {
            let write = with_active_session_mut(|active| {
                active.write_u16_le(GuestMemoryDomain::Arm9, GuestAddress::new(address), 0xFFFF)
            });
            assert_eq!(write, Some(Ok(())));
        }

        g2_blend_none();
        g2s_blend_none();

        for address in [0x0400_0050, 0x0400_1050] {
            let value = with_active_session_mut(|active| {
                active.read_u16_le(GuestMemoryDomain::Arm9, GuestAddress::new(address))
            });
            assert_eq!(value, Some(Ok(0)));
        }
    }
}
