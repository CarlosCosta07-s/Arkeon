//! Renderizador 2D por software do Arkeon, no modelo do hardware do DS.
//!
//! Esta camada é independente de janela, GPU, plataforma e dados do jogo. Ela
//! recebe o estado que o jogo escreveria (mapas de tiles, tiles e paletas) e
//! produz camadas, para que o compositor do modo Remaster possa usar camadas
//! separadas. A implementação é própria do Arkeon, escrita a partir dos fatos
//! documentados do hardware; o Eidos é a referência de arquitetura.

pub mod affine_bg;
pub mod background_builder;
pub mod bg_text;
pub mod bitmap_bg;
pub mod color_effects;
pub mod compose;
pub mod display;
pub mod extended_affine_bg;
pub mod g3d;
pub mod g3d_texture;
pub mod gx_fifo;
pub mod gx_matrix;
pub mod gx_vertex;
pub mod hardware_2d;
pub mod mosaic;
pub mod obj;
pub mod palette;
pub mod windows;

pub mod present;
pub mod unified_present;
pub mod upload;
pub mod vram;
