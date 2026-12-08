//! Host SDL3 opcional para janela, entrada, áudio e cadência DS.
//!
//! Este adaptador não importa o UI/embedding de Black/White do Eidos. O ciclo
//! do jogo permanece coordenado pelo runtime Arkeon e recebe snapshots
//! normalizados de teclado, gamepad e stylus.

use std::ffi::{CStr, CString, c_char, c_void};
use std::fmt::{self, Display, Formatter};
use std::ptr::NonNull;

/// Snapshot de entrada SDL3 normalizado para a convenção de botões DS.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Sdl3InputSnapshot {
    /// Máscara dos botões DS: A/B/Select/Start/direções/L/R/X/Y nos bits 0..11.
    pub buttons: u16,
    /// Indica que stylus/toque está pressionado na tela inferior.
    pub stylus_down: u8,
    /// Indica que a janela solicitou encerramento.
    pub quit_requested: u8,
    /// Coordenada X da caneta no espaço lógico 256x192.
    pub stylus_x: i32,
    /// Coordenada Y da caneta no espaço lógico 256x192.
    pub stylus_y: i32,
    /// Largura atual da janela em pontos SDL.
    pub window_width: i32,
    /// Altura atual da janela em pontos SDL.
    pub window_height: i32,
}

/// Erros ao criar e operar o host SDL3.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sdl3HostError {
    /// Não foi possível criar uma janela ou inicializar o SDL3.
    Initialization(String),
    /// O buffer RGBA não corresponde às dimensões do canvas.
    InvalidFrame,
    /// Não foi possível enfileirar áudio PCM no dispositivo SDL3.
    AudioSubmission(String),
    /// A apresentação SDL3 falhou.
    Presentation(String),
    /// A chamada SDL3 falhou por argumento ou estado inválido.
    Operation(String),
}

impl Display for Sdl3HostError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Initialization(message) => write!(formatter, "inicialização SDL3: {message}"),
            Self::InvalidFrame => {
                formatter.write_str("frame RGBA inválido para as dimensões do canvas")
            }
            Self::AudioSubmission(message) => write!(formatter, "áudio SDL3: {message}"),
            Self::Presentation(message) => write!(formatter, "apresentação SDL3: {message}"),
            Self::Operation(message) => write!(formatter, "operação SDL3: {message}"),
        }
    }
}

impl std::error::Error for Sdl3HostError {}

#[allow(unsafe_code)]
mod ffi {
    use super::Sdl3InputSnapshot;
    use std::ffi::{c_char, c_void};

    unsafe extern "C" {
        pub(super) fn arkeon_sdl3_host_create(
            title: *const c_char,
            canvas_width: u32,
            canvas_height: u32,
            vsync: i32,
        ) -> *mut c_void;
        pub(super) fn arkeon_sdl3_host_destroy(host: *mut c_void);
        pub(super) fn arkeon_sdl3_host_last_error() -> *const c_char;
        pub(super) fn arkeon_sdl3_host_audio_available(host: *const c_void) -> i32;
        pub(super) fn arkeon_sdl3_host_submit_audio(
            host: *mut c_void,
            stereo: *const i16,
            frames: u32,
        ) -> i32;
        pub(super) fn arkeon_sdl3_host_poll(
            host: *mut c_void,
            input: *mut Sdl3InputSnapshot,
        ) -> i32;
        pub(super) fn arkeon_sdl3_host_present(
            host: *mut c_void,
            rgba: *const u8,
            bytes: usize,
        ) -> i32;
        pub(super) fn arkeon_sdl3_host_set_vsync(host: *mut c_void, enabled: i32) -> i32;
        pub(super) fn arkeon_sdl3_host_wait_frame(host: *mut c_void);
    }
}

fn last_error() -> String {
    // SAFETY: SDL_GetError devolve uma string estática terminada em NUL.
    let pointer = unsafe { ffi::arkeon_sdl3_host_last_error() };
    if pointer.is_null() {
        return "erro SDL3 desconhecido".to_owned();
    }
    // SAFETY: pointer foi verificado contra NULL e é mantido pelo SDL3.
    unsafe { CStr::from_ptr(pointer) }
        .to_string_lossy()
        .into_owned()
}

/// Host SDL3 opcional. O Winit/WGPU permanece disponível como alternativa.
pub struct Sdl3Host {
    handle: NonNull<c_void>,
    canvas_width: u32,
    canvas_height: u32,
}

impl Sdl3Host {
    /// Cria uma janela SDL3 e abre os dispositivos de entrada/áudio disponíveis.
    ///
    /// O áudio é enviado em PCM16 estéreo a 32768 Hz; o SDL3 converte para o
    /// dispositivo de saída quando necessário.
    pub fn new(
        title: &str,
        canvas_width: u32,
        canvas_height: u32,
        vsync: bool,
    ) -> Result<Self, Sdl3HostError> {
        if title.is_empty()
            || title.contains('\0')
            || canvas_width == 0
            || canvas_height == 0
            || canvas_width > 4096
            || canvas_height > 4096
        {
            return Err(Sdl3HostError::Operation(
                "título ou dimensões do canvas inválidos".into(),
            ));
        }
        let title = CString::new(title)
            .map_err(|_| Sdl3HostError::Operation("título contém NUL".into()))?;
        // SAFETY: SDL copia o título durante a chamada e os parâmetros são escalares.
        let pointer = unsafe {
            ffi::arkeon_sdl3_host_create(
                title.as_ptr(),
                canvas_width,
                canvas_height,
                i32::from(vsync),
            )
        };
        let handle =
            NonNull::new(pointer).ok_or_else(|| Sdl3HostError::Initialization(last_error()))?;
        Ok(Self {
            handle,
            canvas_width,
            canvas_height,
        })
    }

    /// Processa eventos disponíveis e retorna o estado atual dos controles.
    pub fn poll_input(&mut self) -> Result<Sdl3InputSnapshot, Sdl3HostError> {
        let mut snapshot = Sdl3InputSnapshot::default();
        // SAFETY: handle está vivo e snapshot é um struct C-layout gravável.
        let result = unsafe { ffi::arkeon_sdl3_host_poll(self.handle.as_ptr(), &mut snapshot) };
        if result != 0 {
            return Err(Sdl3HostError::Operation(last_error()));
        }
        Ok(snapshot)
    }

    /// Apresenta uma imagem RGBA8, preservando a proporção do canvas.
    pub fn present_rgba(&mut self, rgba: &[u8]) -> Result<(), Sdl3HostError> {
        let expected = usize::try_from(self.canvas_width)
            .ok()
            .and_then(|width| {
                usize::try_from(self.canvas_height)
                    .ok()
                    .and_then(|height| width.checked_mul(height))
            })
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or(Sdl3HostError::InvalidFrame)?;
        if rgba.len() != expected {
            return Err(Sdl3HostError::InvalidFrame);
        }
        // SAFETY: a função C lê exatamente o tamanho do slice e não guarda o ponteiro.
        let result = unsafe {
            ffi::arkeon_sdl3_host_present(self.handle.as_ptr(), rgba.as_ptr(), rgba.len())
        };
        match result {
            0 | 1 => Ok(()),
            _ => Err(Sdl3HostError::Presentation(last_error())),
        }
    }

    /// Envia blocos PCM16 estéreo do mixer Eidos à fila SDL3.
    pub fn submit_audio(&mut self, samples: &[[i16; 2]]) -> Result<(), Sdl3HostError> {
        let frames = u32::try_from(samples.len())
            .map_err(|_| Sdl3HostError::AudioSubmission("bloco de áudio muito grande".into()))?;
        // SAFETY: os pares estéreo são contíguos e permanecem válidos durante a cópia SDL.
        let result = unsafe {
            ffi::arkeon_sdl3_host_submit_audio(
                self.handle.as_ptr(),
                samples.as_ptr().cast(),
                frames,
            )
        };
        if result == 0 {
            Ok(())
        } else {
            Err(Sdl3HostError::AudioSubmission(last_error()))
        }
    }

    /// Indica se o dispositivo de áudio foi aberto com sucesso.
    #[must_use]
    pub fn audio_available(&self) -> bool {
        // SAFETY: handle permanece pertencente a este host.
        unsafe { ffi::arkeon_sdl3_host_audio_available(self.handle.as_ptr()) != 0 }
    }

    /// Ativa ou desativa VSync no presenter SDL3.
    pub fn set_vsync(&mut self, enabled: bool) -> Result<(), Sdl3HostError> {
        // SAFETY: handle permanece pertencente a este host.
        let result = unsafe {
            ffi::arkeon_sdl3_host_set_vsync(self.handle.as_ptr(), i32::from(enabled))
        };
        if result == 0 {
            Ok(())
        } else {
            Err(Sdl3HostError::Operation(last_error()))
        }
    }

    /// Aguarda o próximo frame usando o relógio DS nominal de 560190/33513982 s.
    ///
    /// Não combine espera explícita com VSync ativo sem medir a cadência:
    /// ambos podem limitar a apresentação.
    pub fn wait_for_next_frame(&mut self) {
        // SAFETY: handle permanece pertencente a este host.
        unsafe { ffi::arkeon_sdl3_host_wait_frame(self.handle.as_ptr()) };
    }
}

impl Drop for Sdl3Host {
    fn drop(&mut self) {
        // SAFETY: este handle é destruído exatamente uma vez.
        unsafe { ffi::arkeon_sdl3_host_destroy(self.handle.as_ptr()) };
    }
}
