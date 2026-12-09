//! Sessão Rust para o motor 3D de hardware do Eidos.
//!
//! A implementação C mantém a Geometry Engine DS (GX FIFO, matrizes, luzes,
//! clipping, texturas e rasterizador). Este adaptador liga-a à janela I/O e
//! às vistas VRAM fornecidas pela sessão guest do Arkeon. Os ponteiros só
//! permanecem vinculados durante um único drain do PIPE.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::sync::{Mutex, MutexGuard};

const IO_WINDOW_BYTES: usize = 0x1_0000;
const TEXTURE_DATA_BYTES: usize = 0x8_0000;
const TEXTURE_PALETTE_BYTES: usize = 0x1_8000;
const FRAME_WIDTH: usize = 256;
const FRAME_HEIGHT: usize = 192;
const FRAME_RGBA_BYTES: usize = FRAME_WIDTH * FRAME_HEIGHT * 4;

static EIDOS_G3D_GLOBAL_LOCK: Mutex<()> = Mutex::new(());

/// Diagnóstico detalhado do último SWAP_BUFFERS produzido pelo Eidos.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EidosHardware3dDiagnostics {
    /// DISP3DCNT efetivo no frame.
    pub disp3dcnt: u32,
    /// Vértices presentes na geometria.
    pub vertices: u32,
    /// Polígonos presentes na geometria.
    pub polygons: u32,
    /// Polígonos enviados ao rasterizador.
    pub raster_submitted: u32,
    /// Polígonos que passaram clipping e culling.
    pub raster_drawn: u32,
    /// Rejeições por quantidade de vértices.
    pub reject_count: u32,
    /// Rejeições por alpha zero.
    pub reject_alpha_zero: u32,
    /// Rejeições por modo shadow.
    pub reject_shadow: u32,
    /// Rejeições por clipping.
    pub reject_clip: u32,
    /// Rejeições por área degenerada.
    pub reject_degenerate: u32,
    /// Rejeições por face/culling.
    pub reject_cull: u32,
    /// Chamadas de resolução de textura.
    pub texture_lookups: u32,
    /// Chamadas ignoradas porque DISP3DCNT bit 0 estava desligado.
    pub texture_disabled: u32,
    /// Chamadas em polígonos sem textura.
    pub texture_none: u32,
    /// Texturas disponíveis após cache/decoder.
    pub texture_available: u32,
    /// Falhas de cache/decodificação de textura.
    pub texture_decode_failures: u32,
    /// TEXIMAGE_PARAM do primeiro polígono.
    pub first_teximage: u32,
    /// POLYGON_ATTR do primeiro polígono.
    pub first_polygon_attr: u32,
}

/// Snapshot produzido pelo motor 3D nativo no fim de um drain GX.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EidosHardware3dResult {
    /// Novo framebuffer após SWAP_BUFFERS; None quando não houve swap.
    pub rgba: Option<Vec<u8>>,
    /// Contador monotónico de frames renderizados pela sessão nativa.
    pub frame_count: u32,
    /// Máscara de funcionalidades de hardware não reproduzidas pelo Eidos.
    pub unsupported: u32,
    /// GXSTAT com os estados das pilhas matriciais do motor Eidos.
    pub gxstat: u32,
    /// RAM_COUNT (polygon count nos bits baixos, vertex count nos altos).
    pub ram_count: u32,
    /// Resultado XYZW de POS_TEST.
    pub position_test: [u32; 4],
    /// Resultado XYZ de VEC_TEST.
    pub vector_test: [u16; 3],
    /// Resultado CLIPMTX_RESULT (16 words).
    pub clip_matrix: [u32; 16],
    /// Resultado VECMTX_RESULT (9 words).
    pub vector_matrix: [u32; 9],
    /// Estatísticas do último frame enviado ao rasterizador Eidos.
    pub diagnostics: EidosHardware3dDiagnostics,
}

/// Erro ao vincular ou executar o motor 3D nativo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EidosHardware3dError {
    /// Buffer de entrada menor que a janela de hardware exigida.
    InvalidBuffer {
        /// Nome do buffer.
        name: &'static str,
        /// Comprimento mínimo em bytes.
        expected: usize,
        /// Comprimento fornecido.
        actual: usize,
    },
    /// O adaptador C recusou um opcode ou o estado vinculado.
    NativeFailure(i32),
    /// A quantidade de parâmetros não cabe no contrato C.
    TooManyParameters(usize),
}

impl Display for EidosHardware3dError {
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
            Self::NativeFailure(code) => {
                write!(formatter, "motor 3D nativo Eidos falhou com código {code}")
            }
            Self::TooManyParameters(count) => {
                write!(formatter, "comando GX contém {count} parâmetros")
            }
        }
    }
}

impl Error for EidosHardware3dError {}

#[repr(C)]
struct RawEidosHardware3dInput {
    io: *mut u8,
    io_size: usize,
    texture_data: *const u8,
    texture_data_size: usize,
    texture_palette: *const u8,
    texture_palette_size: usize,
}

#[repr(C)]
#[derive(Default)]
struct RawEidosHardware3dOutput {
    frame_count: u32,
    frame_available: u32,
    unsupported: u32,
    gxstat: u32,
    ram_count: u32,
    position_test: [u32; 4],
    vector_test: [u16; 3],
    clip_matrix: [u32; 16],
    vector_matrix: [u32; 9],
    diagnostics: [u32; 18],
}

unsafe extern "C" {
    fn arkeon_eidos_g3d_begin(input: *const RawEidosHardware3dInput, reset_engine: i32) -> i32;
    fn arkeon_eidos_g3d_command(opcode: u32, parameters: *const u32, parameter_count: u32) -> i32;
    fn arkeon_eidos_g3d_acknowledge_stack_reset(irq_mode: u32) -> i32;
    fn arkeon_eidos_g3d_finish(
        previous_frame_count: u32,
        rgba: *mut u8,
        rgba_capacity: usize,
        output: *mut RawEidosHardware3dOutput,
    ) -> i32;
    fn arkeon_eidos_g3d_unbind();
}

/// Dono serial do motor 3D de hardware Eidos.
///
/// O upstream hw3d.c conserva uma única instância estática. O guard global
/// impede que duas sessões Rust reinicializem ou alimentem essa instância em
/// paralelo, incluindo os testes executados em threads separadas.
pub struct EidosHardware3dSession {
    _global_lock: MutexGuard<'static, ()>,
    frame_count: u32,
    reset_pending: bool,
}

impl EidosHardware3dSession {
    /// Cria uma sessão exclusiva; o reset real ocorre no primeiro bind,
    /// quando o backing I/O da sessão guest já está disponível.
    #[must_use]
    pub fn new() -> Self {
        let global_lock = EIDOS_G3D_GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Self {
            _global_lock: global_lock,
            frame_count: 0,
            reset_pending: true,
        }
    }

    /// Vincula o I/O DS e as vistas de textura da sessão guest para um drain.
    ///
    /// O binding mantém os slices emprestados vivos até finish ou drop.
    ///
    /// # Errors
    ///
    /// Retorna erro quando uma janela não tem o tamanho completo ou o bridge
    /// nativo recusa o estado.
    pub fn bind<'session, 'memory>(
        &'session mut self,
        io: &'memory mut [u8],
        texture_data: &'memory [u8],
        texture_palette: &'memory [u8],
    ) -> Result<EidosHardware3dBinding<'session, 'memory>, EidosHardware3dError> {
        validate_buffer("DS I/O", io.len(), IO_WINDOW_BYTES)?;
        validate_buffer("VRAM texture data", texture_data.len(), TEXTURE_DATA_BYTES)?;
        validate_buffer(
            "VRAM texture palette",
            texture_palette.len(),
            TEXTURE_PALETTE_BYTES,
        )?;

        let input = RawEidosHardware3dInput {
            io: io.as_mut_ptr(),
            io_size: io.len(),
            texture_data: texture_data.as_ptr(),
            texture_data_size: texture_data.len(),
            texture_palette: texture_palette.as_ptr(),
            texture_palette_size: texture_palette.len(),
        };
        // SAFETY: os slices emprestados permanecem dentro do binding; o C não
        // guarda nenhum ponteiro após arkeon_eidos_g3d_unbind.
        let reset_engine = if self.reset_pending { 1 } else { 0 };
        let result = unsafe { arkeon_eidos_g3d_begin(&input, reset_engine) };
        if result != 0 {
            // SAFETY: unbind only clears C-side pointer slots.
            unsafe { arkeon_eidos_g3d_unbind() };
            return Err(EidosHardware3dError::NativeFailure(result));
        }
        self.reset_pending = false;

        Ok(EidosHardware3dBinding {
            session: self,
            _io: io,
            _texture_data: texture_data,
            _texture_palette: texture_palette,
            finished: false,
        })
    }
}

impl Default for EidosHardware3dSession {
    fn default() -> Self {
        Self::new()
    }
}

/// Binding temporário dos snapshots guest ao motor global do Eidos.
pub struct EidosHardware3dBinding<'session, 'memory> {
    session: &'session mut EidosHardware3dSession,
    _io: &'memory mut [u8],
    _texture_data: &'memory [u8],
    _texture_palette: &'memory [u8],
    finished: bool,
}

impl EidosHardware3dBinding<'_, '_> {
    /// Encaminha um comando já montado pela FIFO guest ao port GX do Eidos.
    ///
    /// # Errors
    ///
    /// Retorna erro quando o comando ou a quantidade de parâmetros é inválida.
    pub fn submit_command(
        &mut self,
        opcode: u8,
        parameters: &[u32],
    ) -> Result<(), EidosHardware3dError> {
        let parameter_count = u32::try_from(parameters.len())
            .map_err(|_| EidosHardware3dError::TooManyParameters(parameters.len()))?;
        // SAFETY: parameters aponta para uma fatia válida durante a chamada;
        // o bridge C consome os valores imediatamente e não os retém.
        let result = unsafe {
            arkeon_eidos_g3d_command(u32::from(opcode), parameters.as_ptr(), parameter_count)
        };
        if result != 0 {
            return Err(EidosHardware3dError::NativeFailure(result));
        }
        Ok(())
    }

    /// Aplica o acknowledge W1C de GXSTAT e reinicia o estado de erro das pilhas.
    ///
    /// # Errors
    ///
    /// Retorna erro se o motor nativo não estiver vinculado.
    pub fn acknowledge_stack_reset(&mut self, irq_mode: u8) -> Result<(), EidosHardware3dError> {
        // SAFETY: o binding mantém o estado I/O instalado até finish/drop.
        let result = unsafe { arkeon_eidos_g3d_acknowledge_stack_reset(u32::from(irq_mode & 3)) };
        if result != 0 {
            return Err(EidosHardware3dError::NativeFailure(result));
        }
        Ok(())
    }

    /// Sincroniza os registradores de resultado e copia um novo framebuffer.
    ///
    /// # Errors
    ///
    /// Retorna erro em falha do rasterizador ou da cópia do framebuffer.
    pub fn finish(mut self) -> Result<EidosHardware3dResult, EidosHardware3dError> {
        let mut rgba = vec![0_u8; FRAME_RGBA_BYTES];
        let mut output = RawEidosHardware3dOutput::default();
        // SAFETY: os ponteiros continuam válidos; rgba tem a capacidade
        // solicitada e output é uma estrutura C compatível.
        let result = unsafe {
            arkeon_eidos_g3d_finish(
                self.session.frame_count,
                rgba.as_mut_ptr(),
                rgba.len(),
                &mut output,
            )
        };
        if result != 0 {
            return Err(EidosHardware3dError::NativeFailure(result));
        }

        self.session.frame_count = output.frame_count;
        self.finished = true;
        // SAFETY: encerra o uso dos ponteiros emprestados antes de liberá-los.
        unsafe { arkeon_eidos_g3d_unbind() };

        Ok(EidosHardware3dResult {
            rgba: (output.frame_available != 0).then_some(rgba),
            frame_count: output.frame_count,
            unsupported: output.unsupported,
            gxstat: output.gxstat,
            ram_count: output.ram_count,
            position_test: output.position_test,
            vector_test: output.vector_test,
            clip_matrix: output.clip_matrix,
            vector_matrix: output.vector_matrix,
            diagnostics: EidosHardware3dDiagnostics {
                disp3dcnt: output.diagnostics[0],
                vertices: output.diagnostics[1],
                polygons: output.diagnostics[2],
                raster_submitted: output.diagnostics[3],
                raster_drawn: output.diagnostics[4],
                reject_count: output.diagnostics[5],
                reject_alpha_zero: output.diagnostics[6],
                reject_shadow: output.diagnostics[7],
                reject_clip: output.diagnostics[8],
                reject_degenerate: output.diagnostics[9],
                reject_cull: output.diagnostics[10],
                texture_lookups: output.diagnostics[11],
                texture_disabled: output.diagnostics[12],
                texture_none: output.diagnostics[13],
                texture_available: output.diagnostics[14],
                texture_decode_failures: output.diagnostics[15],
                first_teximage: output.diagnostics[16],
                first_polygon_attr: output.diagnostics[17],
            },
        })
    }
}

impl Drop for EidosHardware3dBinding<'_, '_> {
    fn drop(&mut self) {
        if !self.finished {
            // SAFETY: dropping the binding ends the lifetime of all slices
            // installed in C, so clear every retained pointer first.
            unsafe { arkeon_eidos_g3d_unbind() };
        }
    }
}

fn validate_buffer(
    name: &'static str,
    actual: usize,
    expected: usize,
) -> Result<(), EidosHardware3dError> {
    if actual < expected {
        return Err(EidosHardware3dError::InvalidBuffer {
            name,
            expected,
            actual,
        });
    }
    Ok(())
}
