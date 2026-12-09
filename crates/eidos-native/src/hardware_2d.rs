//! Adaptador de estado de hardware 2D para o compositor nativo do Eidos.
//!
//! O estado é fornecido explicitamente pelo host: não usa a memória global,
//! janelas ou shims DS do Eidos. Isso permite ligar o compositor genérico ao
//! backing guest real do Arkeon, sem duplicar a propriedade dos registradores.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

const IO_BYTES: usize = 0x1070;
const PALETTE_BYTES: usize = 0x800;
const OAM_BYTES: usize = 0x800;
const MAIN_BG_BYTES: usize = 0x80000;
const SUB_BG_BYTES: usize = 0x20000;
const MAIN_OBJ_BYTES: usize = 0x40000;
const SUB_OBJ_BYTES: usize = 0x20000;
const BG_EXTPAL_BYTES: usize = 0x8000;
const OBJ_EXTPAL_BYTES: usize = 0x2000;
const PHYSICAL_VRAM_BYTES: usize = 0xA4000;
const SCREEN_PIXELS: usize = 256 * 192;
const SCREEN_BYTES: usize = SCREEN_PIXELS * 4;

/// Snapshot de hardware DS que alimenta o compositor Eidos.
///
/// As janelas BG/OBJ devem conter os bytes visíveis ao ARM9 após o mapeamento
/// VRAMCNT. As paletas estendidas são fornecidas como slots contíguos. A VRAM
/// física é mutável porque DISPCAPCNT pode gravar no banco LCDC selecionado.
pub struct EidosHardware2dState<'a> {
    /// Janela IO de 0x04000000 até pelo menos 0x04001070.
    pub io: &'a mut [u8],
    /// Palette RAM física de 2 KiB.
    pub palette: &'a [u8],
    /// OAM física de 2 KiB.
    pub oam: &'a [u8],
    /// Janela Main BG de 512 KiB.
    pub main_bg: &'a [u8],
    /// Janela Sub BG de 128 KiB.
    pub sub_bg: &'a [u8],
    /// Janela Main OBJ de 256 KiB.
    pub main_obj: &'a [u8],
    /// Janela Sub OBJ de 128 KiB.
    pub sub_obj: &'a [u8],
    /// Quatro slots Main BG extended palette (8 KiB cada).
    pub main_bg_extpal: &'a [u8],
    /// Slot Main OBJ extended palette (8 KiB).
    pub main_obj_extpal: &'a [u8],
    /// Quatro slots Sub BG extended palette (8 KiB cada).
    pub sub_bg_extpal: &'a [u8],
    /// Slot Sub OBJ extended palette (8 KiB).
    pub sub_obj_extpal: &'a [u8],
    /// Armazenamento físico concatenado dos bancos A-I.
    pub physical_vram: &'a mut [u8],
    /// VRAMCNT A-I na ordem dos bancos.
    pub vram_controls: [u8; 9],
    /// Framebuffer BG0 3D opcional, RGBA8 256×192.
    pub rgba3d: Option<&'a [[u8; 4]]>,
}

/// Resultado das duas telas, em ordem física superior/inferior.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EidosHardware2dFrame {
    /// Tela física superior, RGBA8 256×192.
    pub top: Vec<[u8; 4]>,
    /// Tela física inferior, RGBA8 256×192.
    pub bottom: Vec<[u8; 4]>,
    /// Flags não suportadas, em ordem [main, sub].
    pub unsupported: [u32; 2],
}

/// Erros ao montar ou executar um quadro com o compositor Eidos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EidosHardware2dError {
    /// Um buffer não contém o tamanho mínimo esperado.
    InvalidBuffer {
        /// Nome do buffer.
        name: &'static str,
        /// Tamanho mínimo.
        expected: usize,
        /// Tamanho recebido.
        actual: usize,
    },
    /// O framebuffer 3D não tem 256×192 pixels.
    InvalidThreeDimensionalFrame {
        /// Quantidade de pixels esperada.
        expected: usize,
        /// Quantidade recebida.
        actual: usize,
    },
    /// O compositor nativo recusou o estado ou não conseguiu alocar memória.
    NativeRenderFailed(i32),
}

impl Display for EidosHardware2dError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidBuffer {
                name,
                expected,
                actual,
            } => write!(
                formatter,
                "{name}: esperado pelo menos {expected} bytes, recebido {actual}"
            ),
            Self::InvalidThreeDimensionalFrame { expected, actual } => write!(
                formatter,
                "framebuffer BG0 3D: esperado {expected} pixels, recebido {actual}"
            ),
            Self::NativeRenderFailed(code) => {
                write!(
                    formatter,
                    "compositor nativo Eidos falhou com código {code}"
                )
            }
        }
    }
}

impl Error for EidosHardware2dError {}

#[repr(C)]
struct RawEidosHardware2dInput {
    io: *mut u8,
    io_size: usize,
    palette: *const u8,
    palette_size: usize,
    oam: *const u8,
    oam_size: usize,
    main_bg: *const u8,
    main_bg_size: usize,
    sub_bg: *const u8,
    sub_bg_size: usize,
    main_obj: *const u8,
    main_obj_size: usize,
    sub_obj: *const u8,
    sub_obj_size: usize,
    main_bg_extpal: *const u8,
    main_bg_extpal_size: usize,
    main_obj_extpal: *const u8,
    main_obj_extpal_size: usize,
    sub_bg_extpal: *const u8,
    sub_bg_extpal_size: usize,
    sub_obj_extpal: *const u8,
    sub_obj_extpal_size: usize,
    physical_vram: *mut u8,
    physical_vram_size: usize,
    vram_controls: [u8; 9],
    rgba3d: *const u8,
    rgba3d_size: usize,
}

unsafe extern "C" {
    fn arkeon_eidos_hw2d_render(
        input: *const RawEidosHardware2dInput,
        top: *mut u8,
        bottom: *mut u8,
        output_capacity: usize,
        unsupported: *mut u32,
    ) -> i32;
}

/// Executa o compositor Eidos sobre snapshots explícitos do Arkeon.
///
/// A função pode modificar IO (conclusão de captura) e VRAM física
/// (DISPCAPCNT). O chamador publica essas alterações na sessão guest.
///
/// # Errors
///
/// Retorna erro para buffers incompletos, framebuffer 3D inválido ou falha C.
pub fn render(
    state: &mut EidosHardware2dState<'_>,
) -> Result<EidosHardware2dFrame, EidosHardware2dError> {
    validate_buffer("IO", state.io.len(), IO_BYTES)?;
    validate_buffer("palette", state.palette.len(), PALETTE_BYTES)?;
    validate_buffer("OAM", state.oam.len(), OAM_BYTES)?;
    validate_buffer("Main BG VRAM", state.main_bg.len(), MAIN_BG_BYTES)?;
    validate_buffer("Sub BG VRAM", state.sub_bg.len(), SUB_BG_BYTES)?;
    validate_buffer("Main OBJ VRAM", state.main_obj.len(), MAIN_OBJ_BYTES)?;
    validate_buffer("Sub OBJ VRAM", state.sub_obj.len(), SUB_OBJ_BYTES)?;
    validate_buffer(
        "Main BG extended palette",
        state.main_bg_extpal.len(),
        BG_EXTPAL_BYTES,
    )?;
    validate_buffer(
        "Main OBJ extended palette",
        state.main_obj_extpal.len(),
        OBJ_EXTPAL_BYTES,
    )?;
    validate_buffer(
        "Sub BG extended palette",
        state.sub_bg_extpal.len(),
        BG_EXTPAL_BYTES,
    )?;
    validate_buffer(
        "Sub OBJ extended palette",
        state.sub_obj_extpal.len(),
        OBJ_EXTPAL_BYTES,
    )?;
    validate_buffer(
        "physical VRAM",
        state.physical_vram.len(),
        PHYSICAL_VRAM_BYTES,
    )?;

    let (rgba3d, rgba3d_size) = match state.rgba3d {
        Some(pixels) if pixels.len() == SCREEN_PIXELS => {
            (pixels.as_ptr().cast::<u8>(), SCREEN_BYTES)
        }
        Some(pixels) => {
            return Err(EidosHardware2dError::InvalidThreeDimensionalFrame {
                expected: SCREEN_PIXELS,
                actual: pixels.len(),
            });
        }
        None => (std::ptr::null(), 0),
    };

    let raw = RawEidosHardware2dInput {
        io: state.io.as_mut_ptr(),
        io_size: state.io.len(),
        palette: state.palette.as_ptr(),
        palette_size: state.palette.len(),
        oam: state.oam.as_ptr(),
        oam_size: state.oam.len(),
        main_bg: state.main_bg.as_ptr(),
        main_bg_size: state.main_bg.len(),
        sub_bg: state.sub_bg.as_ptr(),
        sub_bg_size: state.sub_bg.len(),
        main_obj: state.main_obj.as_ptr(),
        main_obj_size: state.main_obj.len(),
        sub_obj: state.sub_obj.as_ptr(),
        sub_obj_size: state.sub_obj.len(),
        main_bg_extpal: state.main_bg_extpal.as_ptr(),
        main_bg_extpal_size: state.main_bg_extpal.len(),
        main_obj_extpal: state.main_obj_extpal.as_ptr(),
        main_obj_extpal_size: state.main_obj_extpal.len(),
        sub_bg_extpal: state.sub_bg_extpal.as_ptr(),
        sub_bg_extpal_size: state.sub_bg_extpal.len(),
        sub_obj_extpal: state.sub_obj_extpal.as_ptr(),
        sub_obj_extpal_size: state.sub_obj_extpal.len(),
        physical_vram: state.physical_vram.as_mut_ptr(),
        physical_vram_size: state.physical_vram.len(),
        vram_controls: state.vram_controls,
        rgba3d,
        rgba3d_size,
    };

    let mut top = vec![[0_u8; 4]; SCREEN_PIXELS];
    let mut bottom = vec![[0_u8; 4]; SCREEN_PIXELS];
    let mut unsupported = [0_u32; 2];

    // SAFETY: os ponteiros apontam para slices válidos e não sobrepostos
    // durante a chamada; o código C não retém nenhum deles após retornar.
    let result = unsafe {
        arkeon_eidos_hw2d_render(
            &raw,
            top.as_mut_ptr().cast::<u8>(),
            bottom.as_mut_ptr().cast::<u8>(),
            SCREEN_BYTES,
            unsupported.as_mut_ptr(),
        )
    };
    if result != 0 {
        return Err(EidosHardware2dError::NativeRenderFailed(result));
    }

    Ok(EidosHardware2dFrame {
        top,
        bottom,
        unsupported,
    })
}

fn validate_buffer(
    name: &'static str,
    actual: usize,
    expected: usize,
) -> Result<(), EidosHardware2dError> {
    if actual < expected {
        return Err(EidosHardware2dError::InvalidBuffer {
            name,
            expected,
            actual,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{EidosHardware2dState, render};

    #[test]
    fn renders_synthetic_hardware_state_without_global_ds_memory() {
        let mut io = vec![0_u8; 0x1070];
        io[0..4].copy_from_slice(&0x0001_0000_u32.to_le_bytes());
        io[0x304..0x306].copy_from_slice(&0x8000_u16.to_le_bytes());
        let mut palette = vec![0_u8; 0x800];
        palette[0..2].copy_from_slice(&0x001F_u16.to_le_bytes());
        let oam = vec![0_u8; 0x800];
        let main_bg = vec![0_u8; 0x80000];
        let sub_bg = vec![0_u8; 0x20000];
        let main_obj = vec![0_u8; 0x40000];
        let sub_obj = vec![0_u8; 0x20000];
        let main_bg_extpal = vec![0_u8; 0x8000];
        let main_obj_extpal = vec![0_u8; 0x2000];
        let sub_bg_extpal = vec![0_u8; 0x8000];
        let sub_obj_extpal = vec![0_u8; 0x2000];
        let mut physical_vram = vec![0_u8; 0xA4000];

        let mut state = EidosHardware2dState {
            io: &mut io,
            palette: &palette,
            oam: &oam,
            main_bg: &main_bg,
            sub_bg: &sub_bg,
            main_obj: &main_obj,
            sub_obj: &sub_obj,
            main_bg_extpal: &main_bg_extpal,
            main_obj_extpal: &main_obj_extpal,
            sub_bg_extpal: &sub_bg_extpal,
            sub_obj_extpal: &sub_obj_extpal,
            physical_vram: &mut physical_vram,
            vram_controls: [0; 9],
            rgba3d: None,
        };

        let frame = render(&mut state).expect("Eidos renders synthetic hardware state");
        assert_eq!(frame.top[0], [255, 0, 0, 255]);
        assert_eq!(frame.bottom[0], [255, 255, 255, 255]);
        assert_eq!(frame.unsupported, [0, 0]);
    }
}
