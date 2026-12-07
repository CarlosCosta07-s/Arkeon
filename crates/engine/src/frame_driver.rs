//! Coordenação headless da ordem de execução de cada frame.
//!
//! A ordem é: lógica do jogo, commit visual no VBlank e renderização da cópia
//! confirmada. Não há janela, GPU, espera ou thread neste módulo.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use arkeon_ds_services::IrqMask;

use crate::{GameRuntime, GameRuntimeError};

/// Contrato das etapas controladas pelo loop de frames hospedeiro.
pub trait FrameCallbacks {
    /// Erro devolvido pela lógica do jogo ou pelo renderer.
    type Error;

    /// Avança a lógica e prepara o estado visual do próximo frame.
    ///
    /// O número recebido é o frame que está sendo construído; o contador de
    /// VBlank do runtime ainda representa o frame anterior.
    fn step(&mut self, frame_number: u64) -> Result<(), Self::Error>;

    /// Confirma o estado de apresentação durante a janela lógica de VBlank.
    ///
    /// O contador do runtime já avançou para frame_number, mas os waiters C
    /// e Rust ainda não foram acordados pelo evento VBlank.
    fn commit_vblank(&mut self, frame_number: u64);

    /// Renderiza somente o estado que foi confirmado no VBlank.
    fn render(&mut self, frame_number: u64) -> Result<(), Self::Error>;}

/// Resultado de um frame concluído pelo driver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameOutcome {
    /// Número do frame concluído.
    pub frame_number: u64,
    /// Tick nominal DS associado ao VBlank que confirmou o frame.
    pub frame_tick: u64,
}

/// Falha em uma das etapas do loop de frame.
#[derive(Debug)]
pub enum FrameDriverError<E> {
    /// Máscara VBlank vazia; a lógica não foi executada.
    EmptyVblankMask,
    /// O contador de frames não pode avançar.
    FrameCounterExhausted,
    /// Falha na lógica do jogo antes do VBlank.
    Step(E),
    /// Falha na entrega do evento VBlank.
    Runtime(GameRuntimeError),
    /// Outro produtor confirmou um frame fora da sequência esperada.
    UnexpectedFrame {
        /// Número que a etapa de lógica preparou.
        expected: u64,
        /// Número realmente confirmado pelo runtime.
        actual: u64,
    },
    /// Falha de renderização depois do commit VBlank.
    Render(E),
}

impl<E: Display> Display for FrameDriverError<E> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyVblankMask => formatter.write_str("máscara VBlank vazia"),
            Self::FrameCounterExhausted => formatter.write_str("contador de frames esgotado"),
            Self::Step(error) => write!(formatter, "falha na lógica do frame: {error}"),
            Self::Runtime(error) => write!(formatter, "falha no runtime durante VBlank: {error}"),
            Self::UnexpectedFrame { expected, actual } => write!(
                formatter,
                "sequência de frames divergente: esperado {expected}, confirmado {actual}"
            ),
            Self::Render(error) => {
                write!(formatter, "falha ao renderizar frame confirmado: {error}")
            }
        }
    }
}

impl<E: Error + 'static> Error for FrameDriverError<E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Step(error) | Self::Render(error) => Some(error),
            Self::Runtime(error) => Some(error),
            Self::EmptyVblankMask | Self::FrameCounterExhausted | Self::UnexpectedFrame { .. } => {
                None
            }
        }
    }
}

/// Executa uma sequência de frame sobre um GameRuntime já inicializado.
///
/// O driver é deliberadamente síncrono e serve a pipelines controlados pelo host,
/// testes headless e tarefas de apresentação. O boot real de Platinum deverá
/// respeitar o loop do jogo e suas chamadas OS_WaitIrq/NitroMain; este driver não
/// substitui esse loop. O adaptador agenda VBlank com FramePacer e deve manter
/// somente um produtor de VBlank por sessão.
#[derive(Debug, Default, Clone, Copy)]
pub struct FrameDriver;

impl FrameDriver {
    /// Executa step -> VBlank/commit -> render uma única vez.
    ///
    /// Se step falhar, nenhum VBlank nem renderização é realizado. Se a
    /// renderização falhar, o VBlank já foi entregue e o frame continua contado,
    /// pois o estado do jogo já foi confirmado.
    pub fn execute<C: FrameCallbacks>(
        runtime: &GameRuntime,
        vblank_mask: IrqMask,
        callbacks: &mut C,
    ) -> Result<FrameOutcome, FrameDriverError<C::Error>> {
        Self::execute_burst(runtime, vblank_mask, callbacks, |_| false)
    }

    /// Executa vários frames de jogo e renderiza somente o último.
    ///
    /// Cada frame passa por step e VBlank/commit; assim o avanço rápido não pula
    /// lógica. O primeiro sempre é executado. Depois de cada frame,
    /// `another_step` recebe a quantidade já concluída e decide se continua
    /// (ver `FastForwardRate::wants_another_step`). Se um step ou VBlank falhar,
    /// os frames anteriores continuam contados e nada é renderizado.
    pub fn execute_burst<C: FrameCallbacks>(
        runtime: &GameRuntime,
        vblank_mask: IrqMask,
        callbacks: &mut C,
        mut another_step: impl FnMut(u32) -> bool,
    ) -> Result<FrameOutcome, FrameDriverError<C::Error>> {
        if vblank_mask.is_empty() {
            return Err(FrameDriverError::EmptyVblankMask);
        }

        let mut completed = 0_u32;
        let committed_frame = loop {
            let frame = Self::advance(runtime, vblank_mask, callbacks)?;
            completed = completed.saturating_add(1);
            if !another_step(completed) {
                break frame;
            }
        };

        callbacks
            .render(committed_frame)
            .map_err(FrameDriverError::Render)?;

        Ok(FrameOutcome {
            frame_number: committed_frame,
            frame_tick: runtime.frame_tick(),
        })
    }

    fn advance<C: FrameCallbacks>(
        runtime: &GameRuntime,
        vblank_mask: IrqMask,
        callbacks: &mut C,
    ) -> Result<u64, FrameDriverError<C::Error>> {
        let expected_frame = runtime
            .completed_frame_count()
            .checked_add(1)
            .ok_or(FrameDriverError::FrameCounterExhausted)?;

        let _ = runtime.publish_ds_input_frame(expected_frame);

        callbacks
            .step(expected_frame)
            .map_err(FrameDriverError::Step)?;

        let committed_frame = runtime
            .signal_vblank_with_commit(vblank_mask, |frame| {
                callbacks.commit_vblank(frame);
            })
            .map_err(FrameDriverError::Runtime)?;

        if committed_frame != expected_frame {
            return Err(FrameDriverError::UnexpectedFrame {
                expected: expected_frame,
                actual: committed_frame,
            });
        }

        Ok(committed_frame)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::{FrameCallbacks, FrameDriver, FrameDriverError};
    use crate::GameRuntime;
    use crate::fast_forward::FastForwardRate;
    use arkeon_ds_services::IrqMask;

    static TOUCH_AUTO_NOTIFICATION_COUNT: AtomicUsize = AtomicUsize::new(0);

    fn record_touch_auto_notification(tag: u8, _data: u32, error: bool) {
        if tag == arkeon_ds_services::TOUCH_PANEL_PXI_FIFO_TAG && !error {
            TOUCH_AUTO_NOTIFICATION_COUNT.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum TestError {
        Step,
        Render,
    }

    struct RecordingCallbacks<'a> {
        runtime: &'a GameRuntime,
        events: Vec<String>,
        fail_step: bool,
        fail_render: bool,
    }

    impl<'a> RecordingCallbacks<'a> {
        fn new(runtime: &'a GameRuntime) -> Self {
            RecordingCallbacks {
                runtime,
                events: Vec::new(),
                fail_step: false,
                fail_render: false,
            }
        }
    }

    impl FrameCallbacks for RecordingCallbacks<'_> {
        type Error = TestError;

        fn step(&mut self, frame_number: u64) -> Result<(), Self::Error> {
            assert_eq!(self.runtime.completed_frame_count() + 1, frame_number);
            self.events.push(format!("step:{frame_number}"));
            if self.fail_step {
                return Err(TestError::Step);
            }
            Ok(())
        }

        fn commit_vblank(&mut self, frame_number: u64) {
            assert_eq!(self.runtime.completed_frame_count(), frame_number);
            self.events.push(format!("vblank-commit:{frame_number}"));
        }

        fn render(&mut self, frame_number: u64) -> Result<(), Self::Error> {
            assert_eq!(self.runtime.completed_frame_count(), frame_number);
            self.events.push(format!("render:{frame_number}"));
            if self.fail_render {
                return Err(TestError::Render);
            }
            Ok(())
        }
    }

    #[test]
    fn executes_logic_then_vblank_commit_then_render() {
        let runtime = GameRuntime::new();
        let mut callbacks = RecordingCallbacks::new(&runtime);
        let outcome = FrameDriver::execute(&runtime, IrqMask::new(1), &mut callbacks)
            .expect("frame completo");

        assert_eq!(
            callbacks.events,
            vec![
                "step:1".to_owned(),
                "vblank-commit:1".to_owned(),
                "render:1".to_owned(),
            ]
        );
        assert_eq!(outcome.frame_number, 1);
        assert_eq!(outcome.frame_tick, runtime.frame_tick());
        assert_eq!(runtime.completed_frame_count(), 1);
    }

    #[test]
    fn failed_step_does_not_advance_vblank_or_render() {
        let runtime = GameRuntime::new();
        let mut callbacks = RecordingCallbacks::new(&runtime);
        callbacks.fail_step = true;

        assert!(matches!(
            FrameDriver::execute(&runtime, IrqMask::new(1), &mut callbacks),
            Err(FrameDriverError::Step(TestError::Step))
        ));
        assert_eq!(callbacks.events, vec!["step:1".to_owned()]);
        assert_eq!(runtime.completed_frame_count(), 0);
    }

    #[test]
    fn failed_render_does_not_rewind_a_committed_frame() {
        let runtime = GameRuntime::new();
        let mut callbacks = RecordingCallbacks::new(&runtime);
        callbacks.fail_render = true;

        assert!(matches!(
            FrameDriver::execute(&runtime, IrqMask::new(1), &mut callbacks),
            Err(FrameDriverError::Render(TestError::Render))
        ));
        assert_eq!(
            callbacks.events,
            vec![
                "step:1".to_owned(),
                "vblank-commit:1".to_owned(),
                "render:1".to_owned(),
            ]
        );
        assert_eq!(runtime.completed_frame_count(), 1);
    }

    #[test]
    fn empty_vblank_mask_is_rejected_before_running_game_logic() {
        let runtime = GameRuntime::new();
        let mut callbacks = RecordingCallbacks::new(&runtime);

        assert!(matches!(
            FrameDriver::execute(&runtime, IrqMask::new(0), &mut callbacks),
            Err(FrameDriverError::EmptyVblankMask)
        ));
        assert!(callbacks.events.is_empty());
        assert_eq!(runtime.completed_frame_count(), 0);
    }

    #[test]
    fn burst_runs_every_logic_frame_and_renders_only_the_last() {
        let runtime = GameRuntime::new();
        let mut callbacks = RecordingCallbacks::new(&runtime);

        let outcome =
            FrameDriver::execute_burst(&runtime, IrqMask::new(1), &mut callbacks, |done| {
                FastForwardRate::TwoX.wants_another_step(done, false)
            })
            .expect("rajada completa");

        assert_eq!(
            callbacks.events,
            vec![
                "step:1".to_owned(),
                "vblank-commit:1".to_owned(),
                "step:2".to_owned(),
                "vblank-commit:2".to_owned(),
                "render:2".to_owned(),
            ]
        );
        assert_eq!(outcome.frame_number, 2);
    }

    #[test]
    fn session_input_is_published_before_frame_logic_and_vblank() {
        use crate::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};
        use arkeon_ds_services::{DS_KEY_A, DsInputState, HW_KEYINPUT_REGISTER_ADDRESS};

        struct InputReadingCallbacks<'a> {
            session: &'a GuestMemorySession,
            committed: bool,
        }

        impl FrameCallbacks for InputReadingCallbacks<'_> {
            type Error = TestError;

            fn step(&mut self, frame_number: u64) -> Result<(), Self::Error> {
                let mut bytes = [0_u8; 2];
                self.session
                    .read(
                        GuestMemoryDomain::Arm9,
                        GuestAddress::new(HW_KEYINPUT_REGISTER_ADDRESS),
                        &mut bytes,
                    )
                    .expect("ler KEYINPUT já publicado");
                assert_eq!(u16::from_le_bytes(bytes), 0x03FE);
                assert_eq!(self.session.input_snapshot().frame_number, frame_number);
                Ok(())
            }

            fn commit_vblank(&mut self, frame_number: u64) {
                assert_eq!(self.session.input_snapshot().frame_number, frame_number);
                self.committed = true;
            }

            fn render(&mut self, _frame_number: u64) -> Result<(), Self::Error> {
                Ok(())
            }
        }

        let runtime = GameRuntime::new();
        let session = GuestMemorySession::new(16 * 1024, 16 * 1024);
        session
            .set_input_state(DsInputState {
                buttons: DS_KEY_A,
                ..DsInputState::released()
            })
            .expect("configurar entrada host");
        assert!(
            runtime
                .install_ds_input_service(session.ds_input_service())
                .is_none()
        );

        let mut callbacks = InputReadingCallbacks {
            session: &session,
            committed: false,
        };
        let outcome = FrameDriver::execute(&runtime, IrqMask::new(1), &mut callbacks)
            .expect("frame com entrada publicada");
        assert!(callbacks.committed);
        assert_eq!(outcome.frame_number, 1);
        assert_eq!(session.input_snapshot().frame_number, 1);
        assert_eq!(runtime.completed_frame_count(), 1);
    }
    #[test]
    fn automatic_touch_sampling_runs_once_per_frame_and_notifies_arm9() {
        use crate::guest_memory::{GuestMemoryDomain, GuestMemorySession};
        use crate::os_irq_ffi::{IRQ_CONTROL_TEST_LOCK, OS_IE_FIFO_RECV, clear_host_irq_requests};
        use arkeon_ds_services::{
            DsInputState, DsTouchPoint, PxiDispatchOutcome, TOUCH_PANEL_PACKET_FIRST,
            TOUCH_PANEL_PACKET_LAST, TOUCH_PANEL_PXI_FIFO_TAG,
        };

        let _irq_guard = IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let pxi_irqs = IrqMask::new(OS_IE_FIFO_RECV);
        clear_host_irq_requests(pxi_irqs);
        TOUCH_AUTO_NOTIFICATION_COUNT.store(0, Ordering::Relaxed);

        let runtime = GameRuntime::new();
        let session = GuestMemorySession::new(16 * 1024, 16 * 1024);
        session
            .set_input_state(DsInputState {
                touch: Some(DsTouchPoint::new(100, 70).expect("ponto dentro da tela")),
                ..DsInputState::released()
            })
            .expect("configurar entrada host");

        let pxi = session.pxi_receive_service();
        assert!(pxi.initialize_endpoint(GuestMemoryDomain::Arm9));
        assert!(pxi.initialize_endpoint(GuestMemoryDomain::Arm7));
        pxi.set_callback(
            GuestMemoryDomain::Arm9,
            TOUCH_PANEL_PXI_FIFO_TAG,
            Some(record_touch_auto_notification),
        )
        .expect("registrar callback ARM9");
        assert_eq!(
            pxi.process_touch_panel_word(TOUCH_PANEL_PACKET_FIRST | 0x0000_0102),
            None,
            "AUTO_ON começa com frequência 2"
        );
        assert_eq!(
            pxi.process_touch_panel_word(TOUCH_PANEL_PACKET_LAST | 0x0001_0064),
            Some(0x0300_0100),
            "AUTO_ON termina com VCOUNT 100"
        );

        assert!(runtime.install_pxi_receive_service(pxi.clone()).is_none());
        assert!(
            runtime
                .install_ds_input_service(session.ds_input_service())
                .is_none()
        );

        struct TouchReadingCallbacks<'a> {
            session: &'a GuestMemorySession,
        }

        impl FrameCallbacks for TouchReadingCallbacks<'_> {
            type Error = TestError;

            fn step(&mut self, frame_number: u64) -> Result<(), Self::Error> {
                let snapshot = self.session.input_snapshot();
                assert_eq!(snapshot.frame_number, frame_number);
                assert_ne!(
                    snapshot.touch_sample, 0,
                    "a amostra automática precisa estar publicada antes da lógica"
                );
                Ok(())
            }

            fn commit_vblank(&mut self, _frame_number: u64) {}

            fn render(&mut self, _frame_number: u64) -> Result<(), Self::Error> {
                Ok(())
            }
        }

        let mut callbacks = TouchReadingCallbacks { session: &session };
        FrameDriver::execute(&runtime, IrqMask::new(1), &mut callbacks)
            .expect("primeiro frame com amostragem automática");
        let first = pxi
            .dispatch_pending(GuestMemoryDomain::Arm9)
            .expect("drenar notificações do primeiro frame");
        assert_eq!(first.len(), 2);
        assert!(first.iter().all(|outcome| matches!(
            outcome,
            PxiDispatchOutcome::CallbackInvoked {
                tag: TOUCH_PANEL_PXI_FIFO_TAG
            }
        )));
        assert_eq!(TOUCH_AUTO_NOTIFICATION_COUNT.load(Ordering::Relaxed), 2);

        // A publicação repetida do mesmo frame não pode gerar amostras extras.
        let _ = runtime.publish_ds_input_frame(1);
        assert!(
            pxi.dispatch_pending(GuestMemoryDomain::Arm9)
                .expect("verificar FIFO idempotente")
                .is_empty()
        );
        assert_eq!(TOUCH_AUTO_NOTIFICATION_COUNT.load(Ordering::Relaxed), 2);

        FrameDriver::execute(&runtime, IrqMask::new(1), &mut callbacks)
            .expect("segundo frame com amostragem automática");
        let second = pxi
            .dispatch_pending(GuestMemoryDomain::Arm9)
            .expect("drenar notificações do segundo frame");
        assert_eq!(second.len(), 2);
        assert_eq!(TOUCH_AUTO_NOTIFICATION_COUNT.load(Ordering::Relaxed), 4);
        assert_eq!(runtime.pxi_touch_panel_notification_drop_count(), 0);

        clear_host_irq_requests(pxi_irqs);
    }
    #[test]
    fn game_runtime_publishes_merged_host_script_and_injected_input() {
        use crate::guest_memory::GuestMemorySession;
        use crate::input_router::InputRouterHandle;
        use arkeon_ds_services::{DS_KEY_A, DS_KEY_B, DS_KEY_X, DsInputState};

        let runtime = GameRuntime::new();
        let session = GuestMemorySession::new(16 * 1024, 16 * 1024);
        let router = InputRouterHandle::new();
        router
            .set_host_state(DsInputState {
                buttons: DS_KEY_B,
                ..DsInputState::released()
            })
            .expect("entrada física host");
        router
            .schedule_press(0, DS_KEY_A, 0)
            .expect("pressionamento de script");
        router.inject(DS_KEY_X, 1).expect("injeção limitada");
        assert!(runtime.install_input_router(router.clone()).is_none());
        assert!(
            runtime
                .install_ds_input_service(session.ds_input_service())
                .is_none()
        );

        let first = runtime
            .publish_ds_input_frame(0)
            .expect("publicar primeiro frame");
        assert_eq!(
            first.keyinput, 0x03FC,
            "host B e script A chegam ao KEYINPUT"
        );
        assert_eq!(first.button_xy, 0x2800, "injeção X chega ao espelho ARM7");

        let second = runtime
            .publish_ds_input_frame(1)
            .expect("publicar segundo frame");
        assert_eq!(
            second.keyinput, 0x03FC,
            "host e script continuam pressionados"
        );
        assert_eq!(second.button_xy, 0x2C00, "injeção termina após um frame");
        assert_eq!(runtime.input_router_error_count(), 0);
    }

}
