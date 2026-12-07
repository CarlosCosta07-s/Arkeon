//! Janela Winit e tradução de eventos para os contratos do engine.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use arkeon_engine::display_layout::{Layout, Viewport};
use arkeon_engine::input_router::{InputRouterError, InputRouterHandle};
use arkeon_engine::platform_events::{
    HostInputSnapshot, PlatformEvent, PlatformEventError, PlatformEventPump,
};
use arkeon_engine::platform_input::{PlatformInputMapper, PlatformInputState, scancode};
use arkeon_engine::surface_lifecycle::{
    SurfaceAction, SurfaceExtent, SurfaceLifecycle, SurfaceLifecycleError,
};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::error::EventLoopError;
use winit::event::{ElementState, MouseButton, Touch, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

/// Snapshot lógico da superfície para o presenter da plataforma.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostSurfaceSnapshot {
    /// Indica se a janela está pronta para receber frames.
    pub can_render: bool,
    /// Geração atualmente ativa, se houver.
    pub generation: Option<u64>,
    /// Última ação produzida pela máquina de estados.
    pub last_action: Option<SurfaceAction>,
    /// Dimensão física reportada pela janela.
    pub extent: Option<SurfaceExtent>,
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
            can_render: shared.surface.can_render(),
            generation: shared.surface.active_generation(),
            last_action: shared.last_surface_action,
            extent: shared.surface.window_extent(),
        }
    }
}

#[derive(Default)]
struct HostSharedState {
    input: PlatformEventPump,
    surface: SurfaceLifecycle,
    last_surface_action: Option<SurfaceAction>,
    last_input_error: Option<PlatformEventError>,
}

fn lock_shared(shared: &Mutex<HostSharedState>) -> MutexGuard<'_, HostSharedState> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Erros ao inicializar ou executar a janela host.
#[derive(Debug)]
pub enum WindowHostError {
    /// O sistema não conseguiu criar ou executar o event loop.
    EventLoop(EventLoopError),
    /// O backend não conseguiu criar a janela nativa.
    WindowCreation(String),
    /// A máquina de estados da superfície detectou uma falha irrecuperável.
    SurfaceLifecycle(SurfaceLifecycleError),
}

impl Display for WindowHostError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::EventLoop(error) => write!(formatter, "event loop Winit: {error}"),
            Self::WindowCreation(error) => write!(formatter, "criação da janela: {error}"),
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
            Self::WindowCreation(_) => None,
        }
    }
}

/// Dono do event loop Winit e da janela host.
///
/// A janela é criada após Resumed, não no construtor. Isso permite usar a mesma
/// sequência em desktop e Android, onde o NativeWindow só existe após a retomada.
pub struct WindowHost {
    event_loop: Option<EventLoop<()>>,
    application: WindowApplication,
    input: HostInputHandle,
}

impl WindowHost {
    /// Cria o event loop sem criar uma janela antecipadamente.
    ///
    /// # Errors
    ///
    /// Retorna erro quando Winit não consegue inicializar o event loop.
    pub fn new() -> Result<Self, WindowHostError> {
        let event_loop = EventLoop::new().map_err(WindowHostError::EventLoop)?;
        event_loop.set_control_flow(ControlFlow::Wait);

        let input = HostInputHandle::new();
        let application = WindowApplication::new(input.clone());
        Ok(Self {
            event_loop: Some(event_loop),
            application,
            input,
        })
    }

    /// Handle de entrada para conectar o event pump ao runtime.
    #[must_use]
    pub fn input(&self) -> HostInputHandle {
        self.input.clone()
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
    startup_error: Option<WindowHostError>,
}

impl WindowApplication {
    fn new(input: HostInputHandle) -> Self {
        Self {
            window: None,
            input,
            startup_error: None,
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
    }
}

impl ApplicationHandler for WindowApplication {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.set_control_flow(ControlFlow::Wait);
        if self.window.is_none() {
            let attributes = Window::default_attributes()
                .with_title("Arkeon")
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
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        let action = lock_shared(&self.input.shared).surface.suspended();
        lock_shared(&self.input.shared).last_surface_action = Some(action);
        self.window = None;
        self.emit_input(PlatformEvent::AppSuspended);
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
