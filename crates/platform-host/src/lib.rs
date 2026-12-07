//! Adaptador de janela e eventos do host para o Arkeon.
//!
//! O event loop pertence ao host. O engine continua recebendo eventos
//! normalizados e não conhece tipos de Winit nem detalhes do ciclo de vida nativo.

mod window_host;
mod wgpu_presenter;

pub use wgpu_presenter::{PresentStatus, WgpuPresenter, WgpuPresenterError, aspect_fit_scale};

pub use window_host::{
    HostInputHandle, HostSurfaceSnapshot, WindowHost, WindowHostError, keycode_to_scancode,
};
