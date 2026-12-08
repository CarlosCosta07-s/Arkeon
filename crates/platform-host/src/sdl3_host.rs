//! Host SDL3 opcional para janela, entrada, áudio e cadência DS.
//!
//! Este adaptador não importa o UI/embedding de Black/White do Eidos. O ciclo
//! do jogo permanece coordenado pelo runtime Arkeon e recebe snapshots
//! normalizados de teclado, gamepad e stylus.

use std::ffi::{CString, c_void};
use std::fmt::{self, Display, Formatter};
use std::ptr::NonNull;

use arkeon_ds_services::{DsInputState, DsTouchPoint};
use arkeon_engine::input_router::InputRouterHandle;
use crate::PlatinumFrameHostOutput;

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
    /// O snapshot host não pôde ser publicado no roteador DS.
    InputRouter(String),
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
            Self::InputRouter(message) => write!(formatter, "entrada host: {message}"),
        }
    }
}

impl std::error::Error for Sdl3HostError {}

impl Sdl3InputSnapshot {
    /// Converte o snapshot em estado DS, validando as coordenadas do stylus.
    pub fn to_ds_input_state(self) -> Result<DsInputState, Sdl3HostError> {
        let touch = if self.stylus_down != 0 {
            let x = u16::try_from(self.stylus_x)
                .map_err(|_| Sdl3HostError::Operation("stylus X fora do intervalo".into()))?;
            let y = u16::try_from(self.stylus_y)
                .map_err(|_| Sdl3HostError::Operation("stylus Y fora do intervalo".into()))?;
            Some(
                DsTouchPoint::new(x, y)
                    .map_err(|error| Sdl3HostError::Operation(error.to_string()))?,
            )
        } else {
            None
        };
        Ok(DsInputState {
            buttons: self.buttons,
            touch,
            lid_closed: false,
        })
    }
}

#[allow(unsafe_code)]
mod ffi {
    use super::Sdl3InputSnapshot;
    use std::ffi::{CStr, c_char, c_void};
    use std::ptr::NonNull;

    unsafe extern "C" {
        fn arkeon_sdl3_host_create(
            title: *const c_char,
            canvas_width: u32,
            canvas_height: u32,
            vsync: i32,
        ) -> *mut c_void;
        #[cfg(feature = "sdl3-gl-host")]
        fn arkeon_sdl3_gl_host_create(
            title: *const c_char,
            canvas_width: u32,
            canvas_height: u32,
            vsync: i32,
        ) -> *mut c_void;
        fn arkeon_sdl3_host_destroy(host: *mut c_void);
        fn arkeon_sdl3_host_last_error() -> *const c_char;
        fn arkeon_sdl3_host_audio_available(host: *const c_void) -> i32;
        fn arkeon_sdl3_host_submit_audio(host: *mut c_void, stereo: *const i16, frames: u32)
        -> i32;
        fn arkeon_sdl3_host_poll(host: *mut c_void, input: *mut Sdl3InputSnapshot) -> i32;
        fn arkeon_sdl3_host_present(host: *mut c_void, rgba: *const u8, bytes: usize) -> i32;
        fn arkeon_sdl3_host_set_vsync(host: *mut c_void, enabled: i32) -> i32;
        fn arkeon_sdl3_host_wait_frame(host: *mut c_void);
    }

    pub(super) fn create(
        title: *const c_char,
        canvas_width: u32,
        canvas_height: u32,
        vsync: bool,
    ) -> *mut c_void {
        // SAFETY: title is a live NUL-terminated CString for the duration of the call.
        unsafe { arkeon_sdl3_host_create(title, canvas_width, canvas_height, i32::from(vsync)) }
    }

    #[cfg(feature = "sdl3-gl-host")]
    pub(super) fn create_opengl(
        title: *const c_char,
        canvas_width: u32,
        canvas_height: u32,
        vsync: bool,
    ) -> *mut c_void {
        // SAFETY: title is a live NUL-terminated CString for the duration of the call.
        unsafe { arkeon_sdl3_gl_host_create(title, canvas_width, canvas_height, i32::from(vsync)) }
    }

    pub(super) fn destroy(host: NonNull<c_void>) {
        // SAFETY: ownership of the live SDL3 host is consumed exactly once.
        unsafe { arkeon_sdl3_host_destroy(host.as_ptr()) };
    }

    pub(super) fn last_error() -> String {
        // SAFETY: SDL_GetError returns SDL-owned NUL-terminated storage.
        let pointer = unsafe { arkeon_sdl3_host_last_error() };
        if pointer.is_null() {
            return "erro SDL3 desconhecido".to_owned();
        }
        // SAFETY: pointer was checked for NULL and remains SDL-owned.
        unsafe { CStr::from_ptr(pointer) }
            .to_string_lossy()
            .into_owned()
    }

    pub(super) fn audio_available(host: NonNull<c_void>) -> bool {
        // SAFETY: host is a live opaque SDL3 host.
        unsafe { arkeon_sdl3_host_audio_available(host.as_ptr()) != 0 }
    }

    pub(super) fn submit_audio(host: NonNull<c_void>, samples: &[[i16; 2]]) -> i32 {
        let frames = match u32::try_from(samples.len()) {
            Ok(value) => value,
            Err(_) => return -2,
        };
        // SAFETY: sample pairs are contiguous and remain live while SDL copies them.
        unsafe { arkeon_sdl3_host_submit_audio(host.as_ptr(), samples.as_ptr().cast(), frames) }
    }

    pub(super) fn poll(host: NonNull<c_void>, snapshot: &mut Sdl3InputSnapshot) -> i32 {
        // SAFETY: host is live and snapshot is a writable C-layout structure.
        unsafe { arkeon_sdl3_host_poll(host.as_ptr(), snapshot) }
    }

    pub(super) fn present(host: NonNull<c_void>, rgba: &[u8]) -> i32 {
        // SAFETY: SDL reads exactly rgba.len() bytes and does not retain the pointer.
        unsafe { arkeon_sdl3_host_present(host.as_ptr(), rgba.as_ptr(), rgba.len()) }
    }

    pub(super) fn present_pixels(host: NonNull<c_void>, pixels: &[[u8; 4]]) -> i32 {
        let Some(byte_count) = pixels.len().checked_mul(4) else {
            return -2;
        };
        // SAFETY: [u8; 4] has exactly four contiguous bytes and SDL reads
        // byte_count bytes synchronously without retaining the pointer.
        unsafe {
            arkeon_sdl3_host_present(host.as_ptr(), pixels.as_ptr().cast(), byte_count)
        }
    }

    pub(super) fn set_vsync(host: NonNull<c_void>, enabled: bool) -> i32 {
        // SAFETY: host is a live opaque SDL3 host.
        unsafe { arkeon_sdl3_host_set_vsync(host.as_ptr(), i32::from(enabled)) }
    }

    pub(super) fn wait_frame(host: NonNull<c_void>) {
        // SAFETY: host is a live opaque SDL3 host.
        unsafe { arkeon_sdl3_host_wait_frame(host.as_ptr()) };
    }
}

fn normalized_to_pcm16(sample: f32) -> i16 {
    if !sample.is_finite() {
        return 0;
    }
    let sample = sample.clamp(-1.0, 1.0);
    let scale = if sample < 0.0 { 32768.0 } else { 32767.0 };
    (sample * scale).round() as i16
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
        let pointer = ffi::create(title.as_ptr(), canvas_width, canvas_height, vsync);
        let handle = NonNull::new(pointer)
            .ok_or_else(|| Sdl3HostError::Initialization(ffi::last_error()))?;
        Ok(Self {
            handle,
            canvas_width,
            canvas_height,
        })
    }

    /// Cria o mesmo host SDL3, mas usa um presenter OpenGL 3.3 para o canvas.
    ///
    /// O presenter acelera a composição/apresentação do canvas final. A geometria
    /// GX continua usando o framebuffer do renderer Platinum, sem o backend Eidos
    /// de GPU 3D baseado em `G3dSnapshot`.
    ///
    /// # Errors
    ///
    /// Retorna erro se o driver não disponibilizar um contexto OpenGL 3.3.
    #[cfg(feature = "sdl3-gl-host")]
    pub fn new_opengl(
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
        let pointer = ffi::create_opengl(title.as_ptr(), canvas_width, canvas_height, vsync);
        let handle = NonNull::new(pointer)
            .ok_or_else(|| Sdl3HostError::Initialization(ffi::last_error()))?;
        Ok(Self {
            handle,
            canvas_width,
            canvas_height,
        })
    }

    /// Processa eventos disponíveis e retorna o estado atual dos controles.
    pub fn poll_input(&mut self) -> Result<Sdl3InputSnapshot, Sdl3HostError> {
        let mut snapshot = Sdl3InputSnapshot::default();
        let result = ffi::poll(self.handle, &mut snapshot);
        if result != 0 {
            return Err(Sdl3HostError::Operation(ffi::last_error()));
        }
        Ok(snapshot)
    }

    /// Processa eventos SDL3 e publica botões/stylus no roteador existente.
    ///
    /// O canvas de entrada usa o layout vertical DS: o adaptador SDL3 converte
    /// somente a metade inferior para coordenadas de stylus 256x192.
    pub fn poll_input_and_publish(
        &mut self,
        router: &InputRouterHandle,
    ) -> Result<Sdl3InputSnapshot, Sdl3HostError> {
        let snapshot = self.poll_input()?;
        router
            .set_host_state(snapshot.to_ds_input_state()?)
            .map_err(|error| Sdl3HostError::InputRouter(error.to_string()))?;
        Ok(snapshot)
    }

    /// Apresenta o canvas final produzido pelo compositor de Platinum.
    ///
    /// A saída usa os dois framebuffers compostos pelo
    /// `PlatinumFrameHostSession`; nenhuma conversão temporária de pixels é
    /// necessária, pois `[[u8; 4]]` é achatado como bytes contíguos.
    pub fn present_platinum_frame(
        &mut self,
        output: &crate::PlatinumFrameHostOutput,
    ) -> Result<(), Sdl3HostError> {
        let frame = &output.presentation.presented;
        if frame.width != self.canvas_width || frame.height != self.canvas_height {
            return Err(Sdl3HostError::InvalidFrame);
        }
        self.present_rgba(frame.pixels.as_flattened())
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
        let result = ffi::present(self.handle, rgba);
        match result {
            0 | 1 => Ok(()),
            _ => Err(Sdl3HostError::Presentation(ffi::last_error())),
        }
    }

    /// Apresenta diretamente o canvas composto por `PlatinumFrameHostSession`.
    ///
    /// Os pixels `[u8; 4]` são enviados como RGBA8 contíguo, sem alocar um
    /// segundo buffer intermediário. A saída deve ter as dimensões usadas ao
    /// criar este host.
    ///
    /// # Errors
    ///
    /// Retorna erro se o canvas tiver dimensões ou quantidade de pixels inválidas
    /// ou se a apresentação SDL3 falhar.
    pub fn present_platinum_output(
        &mut self,
        output: &PlatinumFrameHostOutput,
    ) -> Result<(), Sdl3HostError> {
        let frame = &output.presentation.presented;
        let expected_pixels = usize::try_from(self.canvas_width)
            .ok()
            .and_then(|width| {
                usize::try_from(self.canvas_height)
                    .ok()
                    .and_then(|height| width.checked_mul(height))
            })
            .ok_or(Sdl3HostError::InvalidFrame)?;
        if frame.width != self.canvas_width
            || frame.height != self.canvas_height
            || frame.pixels.len() != expected_pixels
        {
            return Err(Sdl3HostError::InvalidFrame);
        }
        let result = ffi::present_pixels(self.handle, &frame.pixels);
        match result {
            0 | 1 => Ok(()),
            _ => Err(Sdl3HostError::Presentation(ffi::last_error())),
        }
    }

    /// Envia blocos PCM16 estéreo do mixer Eidos à fila SDL3.
    pub fn submit_audio(&mut self, samples: &[[i16; 2]]) -> Result<(), Sdl3HostError> {
        let result = ffi::submit_audio(self.handle, samples);
        if result == 0 {
            Ok(())
        } else {
            Err(Sdl3HostError::AudioSubmission(ffi::last_error()))
        }
    }

    /// Mistura uma sequência do player nativo Eidos e enfileira PCM no SDL3.
    ///
    /// Esta ponte é útil para testar o sequenciador/mixer Eidos isoladamente.
    /// O runtime global de áudio de Platinum deve usar `render_platinum_audio`
    /// para preservar a arbitragem de canais do jogo.
    pub fn submit_eidos_audio_session(
        &mut self,
        session: &mut arkeon_eidos_native::EidosAudioSession,
        frames: usize,
    ) -> Result<(), Sdl3HostError> {
        const MAX_CHUNK_FRAMES: usize = 256;
        let mut remaining = frames;
        let mut samples = [[0_i16; 2]; MAX_CHUNK_FRAMES];
        while remaining > 0 {
            let chunk_frames = remaining.min(MAX_CHUNK_FRAMES);
            session
                .mix_stereo(&mut samples[..chunk_frames])
                .map_err(|error| Sdl3HostError::AudioSubmission(error.to_string()))?;
            self.submit_audio(&samples[..chunk_frames])?;
            remaining -= chunk_frames;
        }
        Ok(())
    }

    /// Renderiza o mixer compartilhado de Platinum e envia PCM ao dispositivo SDL3.
    ///
    /// A taxa da sessão deve ser 32768 Hz, a taxa interna DS configurada na
    /// abertura do fluxo SDL3. A conversão float→PCM16 usa buffers fixos de stack.
    /// Retorna os frames efetivamente renderizados pelo runtime; o restante do
    /// bloco pode ser silêncio caso as sequências já tenham terminado.
    pub fn render_platinum_audio(
        &mut self,
        runtime: &mut arkeon_engine::platinum_audio_runtime::PlatinumAudioRuntime<'_>,
        frames: usize,
    ) -> Result<usize, Sdl3HostError> {
        const REQUIRED_SAMPLE_RATE: u32 = 32768;
        const MAX_CHUNK_FRAMES: usize = 256;
        if runtime.sample_rate() != REQUIRED_SAMPLE_RATE {
            return Err(Sdl3HostError::AudioSubmission(format!(
                "Platinum está em {} Hz; o host SDL3 exige {} Hz",
                runtime.sample_rate(),
                REQUIRED_SAMPLE_RATE
            )));
        }

        let mut remaining = frames;
        let mut rendered_total = 0_usize;
        let mut float_samples = [0.0_f32; MAX_CHUNK_FRAMES * 2];
        let mut pcm_samples = [[0_i16; 2]; MAX_CHUNK_FRAMES];
        while remaining > 0 {
            let chunk_frames = remaining.min(MAX_CHUNK_FRAMES);
            let sample_count = chunk_frames * 2;
            let rendered = runtime
                .render_f32(&mut float_samples[..sample_count])
                .map_err(|error| Sdl3HostError::AudioSubmission(error.to_string()))?;
            for frame in 0..chunk_frames {
                pcm_samples[frame][0] = normalized_to_pcm16(float_samples[frame * 2]);
                pcm_samples[frame][1] = normalized_to_pcm16(float_samples[frame * 2 + 1]);
            }
            self.submit_audio(&pcm_samples[..chunk_frames])?;
            rendered_total = rendered_total.saturating_add(rendered);
            remaining -= chunk_frames;
        }
        Ok(rendered_total)
    }

    /// Indica se o dispositivo de áudio foi aberto com sucesso.
    #[must_use]
    pub fn audio_available(&self) -> bool {
        ffi::audio_available(self.handle)
    }

    /// Ativa ou desativa VSync no presenter SDL3.
    pub fn set_vsync(&mut self, enabled: bool) -> Result<(), Sdl3HostError> {
        let result = ffi::set_vsync(self.handle, enabled);
        if result == 0 {
            Ok(())
        } else {
            Err(Sdl3HostError::Operation(ffi::last_error()))
        }
    }

    /// Aguarda o próximo frame usando o relógio DS nominal de 560190/33513982 s.
    ///
    /// Não combine espera explícita com VSync ativo sem medir a cadência:
    /// ambos podem limitar a apresentação.
    pub fn wait_for_next_frame(&mut self) {
        ffi::wait_frame(self.handle);
    }
}

impl Drop for Sdl3Host {
    fn drop(&mut self) {
        ffi::destroy(self.handle);
    }
}

#[cfg(test)]
mod tests {
    use super::{Sdl3HostError, Sdl3InputSnapshot};
    use arkeon_ds_services::{DS_KEY_A, DS_KEY_B};

    #[test]
    fn snapshot_converts_buttons_and_lower_screen_stylus() {
        let state = Sdl3InputSnapshot {
            buttons: DS_KEY_A | DS_KEY_B,
            stylus_down: 1,
            stylus_x: 255,
            stylus_y: 191,
            ..Sdl3InputSnapshot::default()
        }
        .to_ds_input_state()
        .unwrap();

        assert_eq!(state.buttons, DS_KEY_A | DS_KEY_B);
        let touch = state.touch.expect("stylus is pressed");
        assert_eq!((touch.x, touch.y), (255, 191));
        assert!(!state.lid_closed);
    }

    #[test]
    fn snapshot_without_stylus_publishes_no_touch() {
        let state = Sdl3InputSnapshot {
            buttons: DS_KEY_A,
            ..Sdl3InputSnapshot::default()
        }
        .to_ds_input_state()
        .unwrap();

        assert_eq!(state.buttons, DS_KEY_A);
        assert!(state.touch.is_none());
    }

    #[test]
    fn snapshot_rejects_out_of_range_stylus_coordinates() {
        let error = Sdl3InputSnapshot {
            stylus_down: 1,
            stylus_x: 256,
            stylus_y: 192,
            ..Sdl3InputSnapshot::default()
        }
        .to_ds_input_state()
        .unwrap_err();

        assert!(matches!(error, Sdl3HostError::Operation(_)));
    }
}
