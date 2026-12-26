//! Janela Winit e tradução de eventos para os contratos do engine.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

use crate::wgpu_presenter::{PresentStatus, WgpuPresenter, WgpuPresenterError};
use arkeon_engine::display_layout::{Layout, Viewport};
use arkeon_engine::input_router::{InputRouterError, InputRouterHandle};
use arkeon_engine::platform_events::{
    HostInputSnapshot, PlatformEvent, PlatformEventError, PlatformEventPump,
};
use arkeon_engine::platform_input::{PlatformInputMapper, PlatformInputState, scancode};
use arkeon_engine::surface_lifecycle::{
    SurfaceAction, SurfaceExtent, SurfaceLifecycle, SurfaceLifecycleError,
};
use arkeon_renderer::present::PresentedFrame;
use arkeon_renderer::upload::{GpuUploadError, GpuUploadFrame};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::error::EventLoopError;
use winit::event::{ElementState, MouseButton, Touch, TouchPhase, WindowEvent};
use winit::event_loop::{
    ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy, OwnedDisplayHandle,
};
use winit::keyboard::{KeyCode, PhysicalKey};
#[cfg(target_os = "android")]
use winit::platform::android::{EventLoopBuilderExtAndroid, activity::AndroidApp};
use winit::window::{Window, WindowId};

/// Snapshot lógico da superfície para o presenter da plataforma.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostSurfaceSnapshot {
    /// Indica se a janela está pronta para receber frames.
    pub can_render: bool,
    /// Geração atualmente ativa, se houver.
    pub generation: Option<u64>,
    /// Última ação produzida pela máquina de estados.
    pub last_action: Option<SurfaceAction>,
    /// Dimensão física reportada pela janela.
    pub extent: Option<SurfaceExtent>,
    /// Indica se a superfície GPU terminou sua inicialização.
    pub presenter_ready: bool,
    /// Último erro de inicialização/apresentação GPU, se houver.
    pub last_presenter_error: Option<String>,
}

/// Handle compartilhável para entrada host e estado da janela.
#[derive(Clone)]
pub struct HostInputHandle {
    shared: Arc<Mutex<HostSharedState>>,
    epoch: Instant,
}

impl HostInputHandle {
    fn new() -> Self {
        Self {
            shared: Arc::new(Mutex::new(HostSharedState::default())),
            epoch: Instant::now(),
        }
    }

    /// Snapshot atual do teclado, gamepad e ponteiro.
    #[must_use]
    pub fn snapshot(&self) -> HostInputSnapshot {
        lock_shared(&self.shared).input.snapshot()
    }

    /// Converte e publica a entrada atual no InputRouter do engine.
    ///
    /// O relógio usado pelo mapper é monotônico e compartilhado com os eventos
    /// recebidos da janela.
    ///
    /// # Errors
    ///
    /// Retorna o erro do InputRouter quando a publicação não pode ser concluída.
    pub fn map_and_publish(
        &self,
        mapper: &mut PlatformInputMapper,
        layout: &Layout,
        viewport: &Viewport,
        router: &InputRouterHandle,
    ) -> Result<PlatformInputState, InputRouterError> {
        let now_ms = self.elapsed_millis();
        lock_shared(&self.shared)
            .input
            .map_and_publish(mapper, now_ms, layout, viewport, router)
    }

    /// Tempo monotônico desde a criação do host, em milissegundos.
    #[must_use]
    pub fn elapsed_millis(&self) -> u64 {
        u64::try_from(self.epoch.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// Último erro ao processar um evento nativo inconsistente.
    #[must_use]
    pub fn last_input_error(&self) -> Option<PlatformEventError> {
        lock_shared(&self.shared).last_input_error
    }

    /// Estado atual da janela e da superfície lógica.
    #[must_use]
    pub fn surface_snapshot(&self) -> HostSurfaceSnapshot {
        let shared = lock_shared(&self.shared);
        HostSurfaceSnapshot {
            can_render: shared.surface.can_render() && shared.presenter_ready,
            generation: shared.surface.active_generation(),
            last_action: shared.last_surface_action,
            extent: shared.surface.window_extent(),
            presenter_ready: shared.presenter_ready,
            last_presenter_error: shared.last_presenter_error.clone(),
        }
    }
}

/// Handle thread-safe para enviar frames compostos à janela host.
#[derive(Clone)]
pub struct HostRenderHandle {
    proxy: EventLoopProxy<HostUserEvent>,
    canvas_width: u32,
    canvas_height: u32,
    latest_upload: Arc<Mutex<Option<GpuUploadFrame>>>,
}

impl HostRenderHandle {
    fn new(
        proxy: EventLoopProxy<HostUserEvent>,
        canvas_width: u32,
        canvas_height: u32,
        latest_upload: Arc<Mutex<Option<GpuUploadFrame>>>,
    ) -> Self {
        Self {
            proxy,
            canvas_width,
            canvas_height,
            latest_upload,
        }
    }

    /// Envia um frame RGBA8 composto para ser apresentado na janela.
    ///
    /// A conversão para pitch GPU alinhado acontece antes de atravessar a
    /// fronteira do event loop. O frame mais recente substitui o anterior.
    ///
    /// # Errors
    ///
    /// Retorna erro se as dimensões divergirem do canvas configurado, se o
    /// buffer RGBA for inválido ou se o event loop já tiver sido encerrado.
    pub fn submit_frame(&self, frame: &PresentedFrame) -> Result<(), HostRenderError> {
        if frame.width != self.canvas_width || frame.height != self.canvas_height {
            return Err(HostRenderError::DimensionsMismatch {
                expected_width: self.canvas_width,
                expected_height: self.canvas_height,
                actual_width: frame.width,
                actual_height: frame.height,
            });
        }

        {
            let mut latest = lock_upload(&self.latest_upload);
            match latest.as_mut() {
                Some(upload) => upload
                    .update_from_presented_frame(frame)
                    .map_err(HostRenderError::Upload)?,
                None => {
                    *latest = Some(
                        GpuUploadFrame::from_presented_frame(frame)
                            .map_err(HostRenderError::Upload)?,
                    );
                }
            }
        }
        self.proxy
            .send_event(HostUserEvent::FrameReady)
            .map_err(|_| HostRenderError::EventLoopClosed)
    }

    /// Acorda o event loop para consumir uma composição pendente na thread da janela.
    ///
    /// Não envia pixels nem executa a composição; o callback instalado por
    /// WindowHost::run_with_frame_callback será executado no event loop.
    pub fn request_frame_callback(&self) -> Result<(), HostRenderError> {
        self.proxy
            .send_event(HostUserEvent::FrameTick)
            .map_err(|_| HostRenderError::EventLoopClosed)
    }

    /// Dimensões lógicas que os frames enviados precisam respeitar.
    #[must_use]
    pub const fn canvas_extent(&self) -> (u32, u32) {
        (self.canvas_width, self.canvas_height)
    }
}

/// Erros ao enviar um frame para o presenter host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostRenderError {
    /// O frame não possui as dimensões configuradas no host.
    DimensionsMismatch {
        /// Largura esperada.
        expected_width: u32,
        /// Altura esperada.
        expected_height: u32,
        /// Largura recebida.
        actual_width: u32,
        /// Altura recebida.
        actual_height: u32,
    },
    /// O canvas RGBA8 não pôde ser convertido para o formato de upload.
    Upload(GpuUploadError),
    /// O event loop já foi encerrado.
    EventLoopClosed,
}

impl Display for HostRenderError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::DimensionsMismatch {
                expected_width,
                expected_height,
                actual_width,
                actual_height,
            } => write!(
                formatter,
                "canvas esperado {expected_width}x{expected_height}; recebido {actual_width}x{actual_height}"
            ),
            Self::Upload(error) => write!(formatter, "preparação do frame host: {error}"),
            Self::EventLoopClosed => formatter.write_str("event loop host encerrado"),
        }
    }
}

impl Error for HostRenderError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Upload(error) => Some(error),
            Self::DimensionsMismatch { .. } | Self::EventLoopClosed => None,
        }
    }
}

enum HostUserEvent {
    PresenterReady {
        generation: u64,
        pending: Arc<Mutex<Option<Result<WgpuPresenter, WgpuPresenterError>>>>,
    },
    FrameReady,
    FrameTick,
}

struct PresenterInitTask {
    cancelled: Arc<AtomicBool>,
    worker: Thread,
    pending: Arc<Mutex<Option<Result<WgpuPresenter, WgpuPresenterError>>>>,
}

impl PresenterInitTask {
    fn cancel(self) {
        self.cancelled.store(true, Ordering::Release);
        self.worker.unpark();
        lock_presenter_result(&self.pending).take();
    }
}

fn lock_presenter_result(
    pending: &Mutex<Option<Result<WgpuPresenter, WgpuPresenterError>>>,
) -> MutexGuard<'_, Option<Result<WgpuPresenter, WgpuPresenterError>>> {
    pending.lock().unwrap_or_else(PoisonError::into_inner)
}

struct ThreadWaker(Thread);

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.unpark();
    }
}

fn block_on_cancellable<F: Future>(future: F, cancelled: Arc<AtomicBool>) -> Option<F::Output> {
    let worker = thread::current();
    let waker = Waker::from(Arc::new(ThreadWaker(worker.clone())));
    let mut context = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);

    loop {
        if cancelled.load(Ordering::Acquire) {
            return None;
        }
        match future.as_mut().poll(&mut context) {
            Poll::Ready(output) => return Some(output),
            Poll::Pending => thread::park_timeout(Duration::from_millis(8)),
        }
    }
}

#[derive(Default)]
struct HostSharedState {
    input: PlatformEventPump,
    surface: SurfaceLifecycle,
    last_surface_action: Option<SurfaceAction>,
    last_input_error: Option<PlatformEventError>,
    presenter_ready: bool,
    last_presenter_error: Option<String>,
}

fn lock_shared(shared: &Mutex<HostSharedState>) -> MutexGuard<'_, HostSharedState> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

fn lock_upload(upload: &Mutex<Option<GpuUploadFrame>>) -> MutexGuard<'_, Option<GpuUploadFrame>> {
    upload.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Erros ao inicializar ou executar a janela host.
#[derive(Debug)]
pub enum WindowHostError {
    /// O sistema não conseguiu criar ou executar o event loop.
    EventLoop(EventLoopError),
    /// O backend não conseguiu criar a janela nativa.
    WindowCreation(String),
    /// As dimensões configuradas para o canvas são vazias.
    InvalidCanvasExtent,
    /// O event loop Android precisa receber o AndroidApp da NativeActivity.
    AndroidAppRequired,
    /// A máquina de estados da superfície detectou uma falha irrecuperável.
    SurfaceLifecycle(SurfaceLifecycleError),
}

impl Display for WindowHostError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::EventLoop(error) => write!(formatter, "event loop Winit: {error}"),
            Self::WindowCreation(error) => write!(formatter, "criação da janela: {error}"),
            Self::InvalidCanvasExtent => formatter.write_str("dimensões do canvas host vazias"),
            Self::AndroidAppRequired => formatter.write_str(
                "no Android, use WindowHost::with_android_app com o AndroidApp da NativeActivity",
            ),
            Self::SurfaceLifecycle(error) => {
                write!(formatter, "ciclo de vida da superfície: {error}")
            }
        }
    }
}

impl Error for WindowHostError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::EventLoop(error) => Some(error),
            Self::SurfaceLifecycle(error) => Some(error),
            Self::WindowCreation(_) | Self::InvalidCanvasExtent | Self::AndroidAppRequired => None,
        }
    }
}

/// Dono do event loop Winit e da janela host.
///
/// A janela é criada após Resumed, não no construtor. Isso permite usar a mesma
/// sequência em desktop e Android, onde o NativeWindow só existe após a retomada.
pub struct WindowHost {
    event_loop: Option<EventLoop<HostUserEvent>>,
    application: WindowApplication,
    input: HostInputHandle,
    render: HostRenderHandle,
}

impl WindowHost {
    /// Cria o event loop sem criar uma janela antecipadamente.
    ///
    /// # Errors
    ///
    /// Retorna erro quando Winit não consegue inicializar o event loop.
    pub fn new() -> Result<Self, WindowHostError> {
        Self::with_canvas(256, 384)
    }

    /// Cria o host com dimensões explícitas para o canvas DS composto.
    ///
    /// No Android, esta função falha de forma explícita: a NativeActivity deve
    /// fornecer seu AndroidApp por meio de [`with_android_app`].
    ///
    /// # Errors
    ///
    /// Retorna erro para dimensões vazias, falha do event loop ou chamada sem
    /// AndroidApp quando compilado para Android.
    pub fn with_canvas(canvas_width: u32, canvas_height: u32) -> Result<Self, WindowHostError> {
        if canvas_width == 0 || canvas_height == 0 {
            return Err(WindowHostError::InvalidCanvasExtent);
        }

        #[cfg(target_os = "android")]
        {
            let _ = (canvas_width, canvas_height);
            Err(WindowHostError::AndroidAppRequired)
        }

        #[cfg(not(target_os = "android"))]
        {
            let event_loop = EventLoop::<HostUserEvent>::with_user_event()
                .build()
                .map_err(WindowHostError::EventLoop)?;
            Ok(Self::from_event_loop(
                event_loop,
                canvas_width,
                canvas_height,
            ))
        }
    }

    /// Cria o host a partir do AndroidApp fornecido pela NativeActivity.
    ///
    /// Winit exige esse vínculo antes de construir o event loop Android.
    /// O método existe somente no alvo Android.
    ///
    /// # Errors
    ///
    /// Retorna erro para dimensões vazias ou falha ao inicializar o event loop.
    #[cfg(target_os = "android")]
    pub fn with_android_app(
        canvas_width: u32,
        canvas_height: u32,
        android_app: AndroidApp,
    ) -> Result<Self, WindowHostError> {
        if canvas_width == 0 || canvas_height == 0 {
            return Err(WindowHostError::InvalidCanvasExtent);
        }

        let mut builder = EventLoop::<HostUserEvent>::with_user_event();
        builder.with_android_app(android_app);
        let event_loop = builder.build().map_err(WindowHostError::EventLoop)?;
        Ok(Self::from_event_loop(
            event_loop,
            canvas_width,
            canvas_height,
        ))
    }

    fn from_event_loop(
        event_loop: EventLoop<HostUserEvent>,
        canvas_width: u32,
        canvas_height: u32,
    ) -> Self {
        event_loop.set_control_flow(ControlFlow::Wait);

        let display_handle = event_loop.owned_display_handle();
        let proxy = event_loop.create_proxy();
        let input = HostInputHandle::new();
        let latest_upload = Arc::new(Mutex::new(None));
        let render = HostRenderHandle::new(
            proxy.clone(),
            canvas_width,
            canvas_height,
            Arc::clone(&latest_upload),
        );
        let application = WindowApplication::new(
            input.clone(),
            display_handle,
            proxy,
            canvas_width,
            canvas_height,
            latest_upload,
        );
        Self {
            event_loop: Some(event_loop),
            application,
            input,
            render,
        }
    }

    /// Handle de entrada para conectar o event pump ao runtime.
    #[must_use]
    pub fn input(&self) -> HostInputHandle {
        self.input.clone()
    }

    /// Handle para enviar o frame composto mais recente à janela.
    #[must_use]
    pub fn render(&self) -> HostRenderHandle {
        self.render.clone()
    }

    /// Executa o event loop e chama um consumidor de frame na thread principal
    /// quando o worker temporal solicita uma composição.
    ///
    /// O callback pode manter backends de renderização não-Send, como o estado
    /// GX/Eidos que pertence ao contexto da thread da janela. A callback é
    /// acionada por HostRenderHandle::request_frame_callback; a submissão do
    /// RGBA final continua sendo HostRenderHandle::submit_frame.
    pub fn run_with_frame_callback(
        mut self,
        callback: impl FnMut() + 'static,
    ) -> Result<(), WindowHostError> {
        self.application.frame_callback = Some(Box::new(callback));
        self.run()
    }

    /// Executa o event loop até a janela receber CloseRequested.
    ///
    /// # Errors
    ///
    /// Retorna erro do event loop, da criação da janela ou do ciclo de superfície.
    pub fn run(mut self) -> Result<(), WindowHostError> {
        let event_loop = self
            .event_loop
            .take()
            .expect("event loop só pode ser consumido uma vez");
        event_loop
            .run_app(&mut self.application)
            .map_err(WindowHostError::EventLoop)?;

        if let Some(error) = self.application.startup_error.take() {
            return Err(error);
        }
        Ok(())
    }
}

struct WindowApplication {
    window: Option<Arc<Window>>,
    input: HostInputHandle,
    display_handle: OwnedDisplayHandle,
    proxy: EventLoopProxy<HostUserEvent>,
    canvas_width: u32,
    canvas_height: u32,
    presenter: Option<WgpuPresenter>,
    presenter_initialization: Option<PresenterInitTask>,
    latest_upload: Arc<Mutex<Option<GpuUploadFrame>>>,
    startup_error: Option<WindowHostError>,
    frame_callback: Option<Box<dyn FnMut()>>,
}

impl WindowApplication {
    fn new(
        input: HostInputHandle,
        display_handle: OwnedDisplayHandle,
        proxy: EventLoopProxy<HostUserEvent>,
        canvas_width: u32,
        canvas_height: u32,
        latest_upload: Arc<Mutex<Option<GpuUploadFrame>>>,
    ) -> Self {
        Self {
            window: None,
            input,
            display_handle,
            proxy,
            canvas_width,
            canvas_height,
            presenter: None,
            presenter_initialization: None,
            latest_upload,
            startup_error: None,
            frame_callback: None,
        }
    }

    fn cancel_presenter_initialization(&mut self) {
        if let Some(task) = self.presenter_initialization.take() {
            task.cancel();
        }
    }

    fn start_presenter_initialization(&mut self, generation: u64) {
        self.cancel_presenter_initialization();
        let Some(window) = self.window.as_ref().cloned() else {
            return;
        };

        {
            let mut shared = lock_shared(&self.input.shared);
            shared.presenter_ready = false;
            shared.last_presenter_error = None;
        }

        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancelled = Arc::clone(&cancelled);
        let pending = Arc::new(Mutex::new(None));
        let worker_pending = Arc::clone(&pending);
        let display_handle = self.display_handle.clone();
        let proxy = self.proxy.clone();
        let canvas_width = self.canvas_width;
        let canvas_height = self.canvas_height;

        let worker = thread::Builder::new()
            .name("arkeon-wgpu-init".to_owned())
            .spawn(move || {
                let future =
                    WgpuPresenter::new(window, display_handle, canvas_width, canvas_height);
                if let Some(result) = block_on_cancellable(future, Arc::clone(&worker_cancelled)) {
                    let mut slot = lock_presenter_result(&worker_pending);
                    if worker_cancelled.load(Ordering::Acquire) {
                        return;
                    }
                    *slot = Some(result);
                    drop(slot);
                    let _ = proxy.send_event(HostUserEvent::PresenterReady {
                        generation,
                        pending: worker_pending,
                    });
                }
            });

        match worker {
            Ok(worker) => {
                self.presenter_initialization = Some(PresenterInitTask {
                    cancelled,
                    worker: worker.thread().clone(),
                    pending,
                });
            }
            Err(error) => {
                lock_shared(&self.input.shared).last_presenter_error =
                    Some(format!("não foi possível iniciar a thread WGPU: {error}"));
            }
        }
    }

    fn handle_presenter_ready(
        &mut self,
        generation: u64,
        pending: Arc<Mutex<Option<Result<WgpuPresenter, WgpuPresenterError>>>>,
    ) {
        self.presenter_initialization = None;
        let result = lock_presenter_result(&pending).take();
        let Some(result) = result else {
            return;
        };
        let active_generation = lock_shared(&self.input.shared).surface.active_generation();
        if active_generation != Some(generation) || self.window.is_none() {
            return;
        }

        match result {
            Ok(mut presenter) => {
                let Some(window) = self.window.as_ref().cloned() else {
                    return;
                };
                let size = window.inner_size();
                let _ = presenter.resize(size.width, size.height);
                self.presenter = Some(presenter);
                {
                    let mut shared = lock_shared(&self.input.shared);
                    shared.presenter_ready = true;
                    shared.last_presenter_error = None;
                }
                window.request_redraw();
            }
            Err(error) => {
                let mut shared = lock_shared(&self.input.shared);
                shared.presenter_ready = false;
                shared.last_presenter_error = Some(error.to_string());
            }
        }
    }

    fn draw_latest_frame(&mut self, event_loop: &ActiveEventLoop) {
        let Some(presenter) = self.presenter.as_mut() else {
            return;
        };
        let result = {
            let latest_upload = lock_upload(&self.latest_upload);
            match latest_upload.as_ref() {
                Some(upload) => presenter.present(upload),
                None => presenter.clear_black(),
            }
        };

        match result {
            Ok(PresentStatus::SurfaceRecreated) => {
                let result = lock_shared(&self.input.shared).surface.surface_lost();
                self.record_surface_action(result, event_loop);
            }
            Ok(_) => {}
            Err(error) => {
                lock_shared(&self.input.shared).last_presenter_error = Some(error.to_string());
            }
        }
    }

    fn record_surface_action(
        &mut self,
        result: Result<SurfaceAction, SurfaceLifecycleError>,
        event_loop: &ActiveEventLoop,
    ) {
        match result {
            Ok(action) => {
                lock_shared(&self.input.shared).last_surface_action = Some(action);
            }
            Err(error) => {
                self.startup_error = Some(WindowHostError::SurfaceLifecycle(error));
                event_loop.exit();
            }
        }
    }

    fn emit_input(&mut self, event: PlatformEvent) {
        let now_ms = self.input.elapsed_millis();
        let mut shared = lock_shared(&self.input.shared);
        if let Err(error) = shared.input.process_event(event, now_ms) {
            shared.last_input_error = Some(error);
        }
    }

    fn update_pointer(&mut self, x: f64, y: f64) {
        let Some((x, y)) = physical_position_to_i32(x, y) else {
            return;
        };
        self.emit_input(PlatformEvent::PointerMoved { x, y });
    }

    fn handle_touch(&mut self, touch: Touch) {
        self.update_pointer(touch.location.x, touch.location.y);
        match touch.phase {
            TouchPhase::Started => self.emit_input(PlatformEvent::PointerButton { pressed: true }),
            TouchPhase::Ended | TouchPhase::Cancelled => {
                self.emit_input(PlatformEvent::PointerButton { pressed: false });
            }
            TouchPhase::Moved => {}
        }
    }

    fn handle_resize(&mut self, width: u32, height: u32, event_loop: &ActiveEventLoop) {
        let result = lock_shared(&self.input.shared)
            .surface
            .resized(width, height);
        self.record_surface_action(result, event_loop);

        if let Some(presenter) = self.presenter.as_mut() {
            let status = presenter.resize(width, height);
            if status != PresentStatus::SkippedMinimized
                && let Some(window) = self.window.as_ref()
            {
                window.request_redraw();
            }
        }
    }
}

impl ApplicationHandler<HostUserEvent> for WindowApplication {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.set_control_flow(ControlFlow::Wait);
        if self.window.is_none() {
            let attributes = Window::default_attributes()
                .with_title("Arkeon — diagnóstico de plataforma")
                .with_inner_size(PhysicalSize::new(512_u32, 768_u32));
            match event_loop.create_window(attributes) {
                Ok(window) => self.window = Some(Arc::new(window)),
                Err(error) => {
                    self.startup_error = Some(WindowHostError::WindowCreation(error.to_string()));
                    event_loop.exit();
                    return;
                }
            }
        }

        let size = self
            .window
            .as_ref()
            .map(|window| window.inner_size())
            .unwrap_or_default();
        let result = lock_shared(&self.input.shared)
            .surface
            .resumed(size.width, size.height);
        self.record_surface_action(result, event_loop);

        let generation = { lock_shared(&self.input.shared).surface.active_generation() };
        if let Some(generation) = generation
            && self.presenter.is_none()
            && self.presenter_initialization.is_none()
        {
            self.start_presenter_initialization(generation);
        }
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        self.cancel_presenter_initialization();
        self.presenter = None;
        {
            let mut shared = lock_shared(&self.input.shared);
            shared.presenter_ready = false;
            let action = shared.surface.suspended();
            shared.last_surface_action = Some(action);
        }
        self.window = None;
        self.emit_input(PlatformEvent::AppSuspended);
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: HostUserEvent) {
        match event {
            HostUserEvent::PresenterReady {
                generation,
                pending,
            } => self.handle_presenter_ready(generation, pending),
            HostUserEvent::FrameReady => {
                if let Some(window) = self.window.as_ref() {
                    window.request_redraw();
                }
            }
            HostUserEvent::FrameTick => {
                if let Some(callback) = self.frame_callback.as_mut() {
                    callback();
                }
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        if !self
            .window
            .as_ref()
            .is_some_and(|window| window.id() == window_id)
        {
            return;
        }

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                self.handle_resize(size.width, size.height, event_loop);
            }
            WindowEvent::RedrawRequested => self.draw_latest_frame(event_loop),
            WindowEvent::Occluded(false) => {
                if let Some(window) = self.window.as_ref() {
                    window.request_redraw();
                }
            }
            WindowEvent::Focused(false) => self.emit_input(PlatformEvent::FocusLost),
            WindowEvent::KeyboardInput { event, .. } => {
                if let Some(scancode) = keycode_to_scancode(event.physical_key) {
                    self.emit_input(PlatformEvent::Key {
                        scancode,
                        pressed: event.state == ElementState::Pressed,
                        repeat: event.repeat,
                    });
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.update_pointer(position.x, position.y);
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                self.emit_input(PlatformEvent::PointerButton {
                    pressed: state == ElementState::Pressed,
                });
            }
            WindowEvent::Touch(touch) => self.handle_touch(touch),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.set_control_flow(ControlFlow::Wait);
    }
}

impl Drop for WindowApplication {
    fn drop(&mut self) {
        self.cancel_presenter_initialization();
        self.presenter = None;
        self.window = None;
    }
}

/// Converte teclas físicas Winit no espaço de scancodes usado pelo mapper.
#[must_use]
pub fn keycode_to_scancode(physical_key: PhysicalKey) -> Option<u32> {
    let PhysicalKey::Code(code) = physical_key else {
        return None;
    };
    Some(match code {
        KeyCode::KeyA => scancode::A,
        KeyCode::KeyE => scancode::E,
        KeyCode::KeyQ => scancode::Q,
        KeyCode::KeyR => scancode::R,
        KeyCode::KeyS => scancode::S,
        KeyCode::KeyX => scancode::X,
        KeyCode::KeyZ => scancode::Z,
        KeyCode::Enter => scancode::RETURN,
        KeyCode::Backspace => scancode::BACKSPACE,
        KeyCode::Tab => scancode::TAB,
        KeyCode::ArrowRight => scancode::RIGHT,
        KeyCode::ArrowLeft => scancode::LEFT,
        KeyCode::ArrowDown => scancode::DOWN,
        KeyCode::ArrowUp => scancode::UP,
        KeyCode::ShiftRight => scancode::RIGHT_SHIFT,
        _ => return None,
    })
}

fn physical_position_to_i32(x: f64, y: f64) -> Option<(i32, i32)> {
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    let x = x.trunc().clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32;
    let y = y.trunc().clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32;
    Some((x, y))
}

#[cfg(test)]
mod tests {
    use super::{keycode_to_scancode, physical_position_to_i32};
    use arkeon_engine::platform_input::scancode;
    use winit::keyboard::{KeyCode, PhysicalKey};

    #[test]
    fn cancellable_executor_returns_ready_future_values() {
        assert_eq!(
            super::block_on_cancellable(
                std::future::ready(42_u32),
                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            ),
            Some(42)
        );
    }

    #[test]
    fn cancellable_executor_drops_future_when_generation_is_invalidated() {
        assert_eq!(
            super::block_on_cancellable(
                std::future::pending::<u32>(),
                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
            ),
            None
        );
    }

    #[test]
    fn maps_physical_ds_keyboard_bindings() {
        for (key, expected) in [
            (KeyCode::KeyZ, scancode::Z),
            (KeyCode::KeyX, scancode::X),
            (KeyCode::ArrowUp, scancode::UP),
            (KeyCode::ArrowDown, scancode::DOWN),
            (KeyCode::ArrowLeft, scancode::LEFT),
            (KeyCode::ArrowRight, scancode::RIGHT),
            (KeyCode::Enter, scancode::RETURN),
            (KeyCode::Backspace, scancode::BACKSPACE),
        ] {
            assert_eq!(keycode_to_scancode(PhysicalKey::Code(key)), Some(expected));
        }
    }

    #[test]
    fn ignores_nonphysical_or_unmapped_keys() {
        assert_eq!(
            keycode_to_scancode(PhysicalKey::Unidentified(
                winit::keyboard::NativeKeyCode::Unidentified
            )),
            None
        );
        assert_eq!(keycode_to_scancode(PhysicalKey::Code(KeyCode::F12)), None);
    }

    #[test]
    fn rejects_non_finite_pointer_coordinates_and_clamps_extreme_values() {
        assert_eq!(physical_position_to_i32(f64::NAN, 0.0), None);
        assert_eq!(physical_position_to_i32(0.0, f64::INFINITY), None);
        assert_eq!(physical_position_to_i32(12.9, -4.8), Some((12, -4)));
        assert_eq!(
            physical_position_to_i32(f64::MAX, f64::MIN),
            Some((i32::MAX, i32::MIN))
        );
    }
}
