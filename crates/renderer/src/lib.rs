//! Renderizador 2D/3D do Arkeon e adaptadores para o núcleo nativo Eidos.
//!
//! Os módulos Rust existentes permanecem como implementação host e referência
//! verificável. O crate arkeon-eidos-native compila os motores C99 reutilizados
//! do Eidos, e os adaptadores comparam contratos antes de substituir caminhos
//! duplicados em produção.

pub mod affine_bg;
pub mod background_builder;
pub mod bg_text;
pub mod bitmap_bg;
pub mod color_effects;
pub mod compose;
pub mod display;
pub mod eidos_native;
pub mod extended_affine_bg;
pub mod g3d;
pub mod nsbca;
pub mod nsbta;
pub use nsbca::{
    EidosNsbcaAnimation, EidosNsbcaArchive, EidosNsbcaError, EidosNsbcaPlayback,
    EidosNsbcaPlaybackMode, EidosNsbcaTrs,
};
pub use nsbta::{EidosNsbtaAnimation, EidosNsbtaArchive, EidosNsbtaError, EidosNsbtaTexSrtSample};
pub mod g3d_texture;
pub mod gx_fifo;
pub mod gx_matrix;
pub mod gx_vertex;
pub mod hardware_2d;
pub mod mosaic;
pub mod ncer_obj;
pub mod obj;
pub mod palette;
pub mod windows;

pub mod present;
pub mod unified_present;
pub mod upload;
pub mod vram;
