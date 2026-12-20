//! Inicialização C original do estado de troca de buffers de Platinum.
//!
//! A função importada prepara o estado usado posteriormente por
//! G3_RequestSwapBuffers/sub_020241CC. Ela não implementa as operações GX 3D.

unsafe extern "C" {
    fn sub_0202419C();
    fn G3_ResetG3X();
    fn G3_RequestSwapBuffers(sort_mode: core::ffi::c_int, buffer_mode: core::ffi::c_int);
    fn sub_020241CC();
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

/// Executa G3_ResetG3X original; o SDK encaminha para G3X_Reset.
///
/// O shim GX reconhece GXSTAT.W1C e deixa o pedido de reset matricial na
/// sessão. O consumidor GxGeometryHostSession o aplica ao Eidos no próximo
/// drain, antes de executar comandos subsequentes.
#[allow(unsafe_code)]
pub fn run_original_platinum_g3x_reset() -> bool {
    let failures_before = crate::platinum_gx_ffi::gx_api_failure_count();
    // SAFETY: símbolo C original do módulo Platinum e nenhuma entrada de ponteiro.
    unsafe { G3_ResetG3X() };
    crate::platinum_gx_ffi::gx_api_failure_count() == failures_before
}

/// Executa o fluxo original G3_RequestSwapBuffers → sub_020241CC.
///
/// Valores Nitro: sort AUTO/MANUAL = 0/1; buffer Z/W = 0/1. A rotina C mantém
/// o estado estático original e só publica G3_SwapBuffers quando o pedido
/// está pendente. A escrita 0x04000540 passa pela mesma FIFO guest consumida
/// pelo hw3d Eidos.
#[allow(unsafe_code)]
pub fn run_original_platinum_scene_swap_request(sort_mode: i32, buffer_mode: i32) -> bool {
    if !(0..=1).contains(&sort_mode) || !(0..=1).contains(&buffer_mode) {
        return false;
    }

    let failures_before = crate::platinum_gx_ffi::gx_api_failure_count();
    // SAFETY: os valores foram validados contra os enums Nitro de 32 bits;
    // as funções originais só alteram estado estático e a FIFO da sessão ativa.
    unsafe {
        G3_RequestSwapBuffers(sort_mode, buffer_mode);
        sub_020241CC();
    }
    crate::platinum_gx_ffi::gx_api_failure_count() == failures_before
        && !platinum_scene_swap_is_pending()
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
    use super::{
        platinum_scene_swap_is_pending, run_original_platinum_g3x_reset,
        run_original_platinum_scene_state_init, run_original_platinum_scene_swap_request,
    };
    use crate::guest_memory::GuestMemorySession;
    use crate::platinum_boot_ffi::{bind_platinum_boot_api, with_active_session_mut};

    #[test]
    fn original_platinum_scene_initializer_clears_pending_swap_state() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        run_original_platinum_scene_state_init();
        assert!(!platinum_scene_swap_is_pending());
    }

    #[test]
    fn original_platinum_gx_reset_and_scene_swap_use_the_session_geometry_device() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_platinum_boot_api(&mut session);
        let failures_before = crate::platinum_gx_ffi::gx_api_failure_count();

        run_original_platinum_scene_state_init();
        assert!(run_original_platinum_g3x_reset());
        assert_eq!(
            with_active_session_mut(|active| active.take_geometry_matrix_stack_reset_request()),
            Some(true),
            "G3X_Reset deve publicar o acknowledge W1C para o consumidor Eidos"
        );
        for (opcode, parameter) in [(0x29, 0x001F_0080), (0x2A, 0), (0x2B, 0)] {
            let entry = with_active_session_mut(|active| active.take_geometry_fifo_pipe_entry())
                .flatten()
                .expect("G3X_Reset deve restaurar POLYGON_ATTR/TEXIMAGE/TEXPLTT");
            assert_eq!(entry.opcode, opcode);
            assert_eq!(entry.parameter, parameter);
        }

        assert!(run_original_platinum_scene_swap_request(0, 1));
        assert!(!platinum_scene_swap_is_pending());
        let entry = with_active_session_mut(|active| active.take_geometry_fifo_pipe_entry())
            .flatten()
            .expect("sub_020241CC deve publicar SWAP_BUFFERS no PIPE");
        assert_eq!(entry.opcode, 0x50);
        assert_eq!(entry.parameter, 0x02);
        assert_eq!(
            crate::platinum_gx_ffi::gx_api_failure_count(),
            failures_before
        );
    }
}
