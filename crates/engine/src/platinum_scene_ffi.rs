//! Inicialização C original do estado de troca de buffers de Platinum.
//!
//! A função importada prepara o estado usado posteriormente por
//! G3_RequestSwapBuffers/sub_020241CC. Ela não implementa as operações GX 3D.

unsafe extern "C" {
    fn sub_0202419C();
    fn Arkeon_PlatinumSceneSwapIsPending() -> core::ffi::c_int;
}

/// Executa a rotina original sub_0202419C de Pokémon Platinum.
///
/// # Safety
///
/// A função original só altera estado estático do módulo; não recebe ponteiros
/// nem chama operações GX externas.
#[allow(unsafe_code)]
pub fn run_original_platinum_scene_state_init() {
    // SAFETY: o símbolo vem do objeto C original extraído e não recebe dados.
    unsafe { sub_0202419C() };
}

/// Informa se há uma solicitação pendente de troca de buffers.
///
/// É um probe diagnóstico do estado estático inicializado pela função original.
#[must_use]
#[allow(unsafe_code)]
pub fn platinum_scene_swap_is_pending() -> bool {
    // SAFETY: o probe lê apenas o estado estático do mesmo módulo C.
    unsafe { Arkeon_PlatinumSceneSwapIsPending() != 0 }
}

#[cfg(test)]
mod tests {
    use super::{platinum_scene_swap_is_pending, run_original_platinum_scene_state_init};

    #[test]
    fn original_platinum_scene_initializer_clears_pending_swap_state() {
        run_original_platinum_scene_state_init();
        assert!(!platinum_scene_swap_is_pending());
    }
}
