//! Adaptador de janela e eventos do host para o Arkeon.
//!
//! O event loop pertence ao host. O engine continua recebendo eventos
//! normalizados e não conhece tipos de Winit nem detalhes do ciclo de vida nativo.

mod eidos_model_host;
mod gx_geometry_host;
mod hardware_2d_host;
mod platinum_audio_frame_clock;
mod platinum_frame_driver;
mod platinum_frame_host;
mod platinum_idle_frame_callbacks;
#[cfg(feature = "sdl3-host")]
mod sdl3_host;
mod wgpu_presenter;
mod window_host;

pub use arkeon_eidos_native::EidosAudioSession;
pub use eidos_model_host::{
    EidosMapPropAnimationListEntry, EidosMapPropAnimationSpec, EidosMapPropAnimationVfsError,
    EidosMapPropNsbmdPlayer, EidosMapPropPlayerLoadError, EidosMapPropPlayerResources,
    EidosModelVfsError, EidosNsbcaVfsError, EidosNsbmdPlayer, EidosNsbmdPlayerError,
    EidosNsbmdPlayerResources, EidosNsbmdPlayerUpdate, MAP_PROP_ANIMATION_LIST_NARC_PATH,
    MAP_PROP_ANIMATION_NARC_PATH, MAP_PROP_ANIMATION_SLOTS,
    load_eidos_map_prop_nsbmd_player_from_vfs, load_eidos_nsbca_archive_from_vfs,
    load_eidos_nsbmd_scene_from_vfs, parse_map_prop_animation_list_entry,
    resolve_map_prop_animation_from_vfs,
};
pub use gx_geometry_host::{GxGeometryDrainReport, GxGeometryHostError, GxGeometryHostSession};
pub use hardware_2d_host::{
    EidosNsbmdFrameUpdate, Hardware2dEidosPlayerFrame, Hardware2dHostError, Hardware2dHostSession,
    Hardware2dUnifiedFrame, UnifiedSceneRequest,
};
pub use platinum_audio_frame_clock::{
    PLATINUM_AUDIO_SAMPLE_RATE_HZ, PLATINUM_CLOCKS_PER_VBLANK, PLATINUM_SYSTEM_CLOCK_HZ,
    PlatinumAudioFrameClock,
};
pub use platinum_frame_driver::{
    PlatinumFrameCallbackError, PlatinumFrameCallbacks, execute_platinum_frame,
};
pub use platinum_frame_host::{
    PlatinumFrameHostError, PlatinumFrameHostOutput, PlatinumFrameHostRequest,
    PlatinumFrameHostSession,
};
pub use platinum_idle_frame_callbacks::{PlatinumFrameRenderQueue, PlatinumIdleFrameCallbacks};
pub use wgpu_presenter::{PresentStatus, WgpuPresenter, WgpuPresenterError, aspect_fit_scale};

#[cfg(target_os = "android")]
pub use winit::platform::android::activity::AndroidApp;

pub use window_host::{
    HostInputHandle, HostRenderError, HostRenderHandle, HostSurfaceSnapshot, WindowHost,
    WindowHostError, keycode_to_scancode,
};

#[cfg(feature = "sdl3-host")]
pub use sdl3_host::{Sdl3Host, Sdl3HostError, Sdl3InputSnapshot};
