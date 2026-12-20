//! Adaptador do ciclo de quadro headless ao host composto de Platinum.
//!
//! FrameDriver controla step -> VBlank/commit -> render. Este adaptador fornece
//! o callback de renderização que drena a FIFO GX e compõe BG0/2D, mantendo a
//! execução da lógica guest como uma função externa até existir um executor ARM
//! real no Arkeon.

use core::fmt::{self, Display, Formatter};
use std::error::Error;

use arkeon_ds_services::IrqMask;
use arkeon_engine::GameRuntime;
use arkeon_engine::frame_driver::{FrameCallbacks, FrameDriver, FrameDriverError, FrameOutcome};
use arkeon_engine::guest_memory::GuestMemorySession;
use arkeon_engine::settings::ApplicationSettings;

use crate::{
    HostRenderHandle, PlatinumFrameHostError, PlatinumFrameHostOutput, PlatinumFrameHostRequest,
    PlatinumFrameHostSession,
};

/// Erro produzido pelo callback do quadro Platinum.
#[derive(Debug)]
pub enum PlatinumFrameCallbackError<E> {
    /// A etapa de lógica guest fornecida pelo runtime falhou.
    Step(E),
    /// O consumidor GX, o compositor ou o presenter WGPU falhou.
    Host(PlatinumFrameHostError),
    /// A apresentação do canvas final pelo host SDL3 falhou.
    #[cfg(feature = "sdl3-host")]
    Sdl3(crate::Sdl3HostError),
}

impl<E: Display> Display for PlatinumFrameCallbackError<E> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Step(error) => write!(formatter, "lógica guest do frame: {error}"),
            Self::Host(error) => write!(formatter, "host de apresentação do frame: {error}"),
            #[cfg(feature = "sdl3-host")]
            Self::Sdl3(error) => write!(formatter, "apresentação SDL3 do frame: {error}"),
        }
    }
}

impl<E: Error + 'static> Error for PlatinumFrameCallbackError<E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Step(error) => Some(error),
            Self::Host(error) => Some(error),
            #[cfg(feature = "sdl3-host")]
            Self::Sdl3(error) => Some(error),
        }
    }
}

/// Callbacks concretos para executar e apresentar um quadro Platinum.
///
/// A função step externa representa a lógica guest que prepara o próximo
/// estado de memória. A função commit externa pode confirmar trabalho visual
/// adicional no VBlank. A renderização, entretanto, é realizada aqui pela
/// PlatinumFrameHostSession após o VBlank que o FrameDriver publicou.
pub struct PlatinumFrameCallbacks<'a, Step, Commit> {
    guest: &'a mut GuestMemorySession,
    host: &'a mut PlatinumFrameHostSession,
    settings: &'a ApplicationSettings,
    request: PlatinumFrameHostRequest,
    step: Step,
    commit: Commit,
    render_handle: Option<HostRenderHandle>,
    #[cfg(feature = "sdl3-host")]
    sdl3_host: Option<&'a mut crate::Sdl3Host>,
    last_output: Option<PlatinumFrameHostOutput>,
    last_rendered_frame: Option<u64>,
}

impl<'a, Step, Commit> PlatinumFrameCallbacks<'a, Step, Commit> {
    /// Cria callbacks que preparam memória guest e compõem o quadro após VBlank.
    #[must_use]
    pub fn new(
        guest: &'a mut GuestMemorySession,
        host: &'a mut PlatinumFrameHostSession,
        settings: &'a ApplicationSettings,
        request: PlatinumFrameHostRequest,
        step: Step,
        commit: Commit,
    ) -> Self {
        Self {
            guest,
            host,
            settings,
            request,
            step,
            commit,
            render_handle: None,
            #[cfg(feature = "sdl3-host")]
            sdl3_host: None,
            last_output: None,
            last_rendered_frame: None,
        }
    }

    /// Configura a submissão do canvas final para a janela WGPU.
    #[must_use]
    pub fn with_render_handle(mut self, output: HostRenderHandle) -> Self {
        self.render_handle = Some(output);
        #[cfg(feature = "sdl3-host")]
        {
            self.sdl3_host = None;
        }
        self
    }

    /// Configura a apresentação do canvas composto por uma janela SDL3.
    ///
    /// Quando usado, este backend substitui a submissão WGPU do callback.
    #[cfg(feature = "sdl3-host")]
    #[must_use]
    pub fn with_sdl3_host(mut self, output: &'a mut crate::Sdl3Host) -> Self {
        self.render_handle = None;
        self.sdl3_host = Some(output);
        self
    }

    /// Resultado do último quadro renderizado.
    #[must_use]
    pub const fn last_output(&self) -> Option<&PlatinumFrameHostOutput> {
        self.last_output.as_ref()
    }

    /// Retira o resultado do último quadro renderizado.
    pub fn take_last_output(&mut self) -> Option<PlatinumFrameHostOutput> {
        self.last_output.take()
    }

    /// Identificador do último quadro que chegou à composição.
    #[must_use]
    pub const fn last_rendered_frame(&self) -> Option<u64> {
        self.last_rendered_frame
    }
}

impl<Step, Commit, StepError> FrameCallbacks for PlatinumFrameCallbacks<'_, Step, Commit>
where
    Step: FnMut(&mut GuestMemorySession, u64) -> Result<(), StepError>,
    Commit: FnMut(&mut GuestMemorySession, u64),
{
    type Error = PlatinumFrameCallbackError<StepError>;

    fn step(&mut self, frame_number: u64) -> Result<(), Self::Error> {
        (self.step)(self.guest, frame_number).map_err(PlatinumFrameCallbackError::Step)
    }

    fn commit_vblank(&mut self, frame_number: u64) {
        (self.commit)(self.guest, frame_number);
    }

    fn render(&mut self, frame_number: u64) -> Result<(), Self::Error> {
        #[cfg(feature = "sdl3-host")]
        if let Some(sdl3_host) = self.sdl3_host.as_mut() {
            let output = self
                .host
                .render_configured(self.guest, self.settings, self.request)
                .map_err(PlatinumFrameCallbackError::Host)?;
            sdl3_host
                .present_platinum_frame(&output)
                .map_err(PlatinumFrameCallbackError::Sdl3)?;
            self.last_output = Some(output);
            self.last_rendered_frame = Some(frame_number);
            return Ok(());
        }

        let output = match self.render_handle.as_ref() {
            Some(render_handle) => self.host.render_configured_and_submit(
                self.guest,
                self.settings,
                self.request,
                render_handle,
            ),
            None => self
                .host
                .render_configured(self.guest, self.settings, self.request),
        }
        .map_err(PlatinumFrameCallbackError::Host)?;

        self.last_output = Some(output);
        self.last_rendered_frame = Some(frame_number);
        Ok(())
    }
}

/// Executa um quadro usando o adaptador Platinum e a ordem do FrameDriver.
///
/// Esta função não executa ARM9/NitroMain. O chamador fornece a etapa guest
/// real por meio de PlatinumFrameCallbacks::new; o FrameDriver controla VBlank
/// e chama a composição somente depois do commit.
///
/// # Errors
///
/// Retorna erro de sequência/VBlank ou da etapa guest/host.
pub fn execute_platinum_frame<Step, Commit, StepError>(
    runtime: &GameRuntime,
    vblank_mask: IrqMask,
    callbacks: &mut PlatinumFrameCallbacks<'_, Step, Commit>,
) -> Result<FrameOutcome, FrameDriverError<PlatinumFrameCallbackError<StepError>>>
where
    Step: FnMut(&mut GuestMemorySession, u64) -> Result<(), StepError>,
    Commit: FnMut(&mut GuestMemorySession, u64),
{
    FrameDriver::execute(runtime, vblank_mask, callbacks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use arkeon_ds_services::geometry_fifo::GX_GXFIFO_ADDRESS_BASE;
    use arkeon_engine::battle_remaster::{BattleFormat, BattleUiPage};
    use arkeon_engine::frame_driver::FrameDriverError;
    use arkeon_engine::guest_memory::{GuestAddress, GuestMemoryDomain};
    use arkeon_engine::unified_view::PlatinumScene;
    use arkeon_renderer::present::{PresentationLayout, ScreenArrangement};
    use std::cell::Cell;
    use std::rc::Rc;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum TestStepError {
        UnexpectedFrame,
    }

    #[test]
    fn frame_driver_steps_commits_vblank_then_drains_and_composes_gx() {
        let runtime = GameRuntime::new();
        let mut guest = GuestMemorySession::new(32, 16);
        let gxfifo = GuestAddress::new(GX_GXFIFO_ADDRESS_BASE);
        let committed = Rc::new(Cell::new(false));
        let commit_signal = Rc::clone(&committed);
        let settings = ApplicationSettings::default();
        let presentation = crate::Hardware2dHostSession::new(PresentationLayout::Dual {
            arrangement: ScreenArrangement::Stacked,
            gap: 0,
            swap_screens: false,
        });
        let mut host = PlatinumFrameHostSession::new(presentation).unwrap();

        let mut callbacks = PlatinumFrameCallbacks::new(
            &mut guest,
            &mut host,
            &settings,
            PlatinumFrameHostRequest::new(
                PlatinumScene::Field,
                BattleFormat::Single,
                BattleUiPage::Action,
                1,
            ),
            move |guest: &mut GuestMemorySession, frame: u64| -> Result<(), TestStepError> {
                if frame != 1 {
                    return Err(TestStepError::UnexpectedFrame);
                }
                guest
                    .write_u32_le(GuestMemoryDomain::Arm9, gxfifo, 0x50)
                    .unwrap();
                guest
                    .write_u32_le(GuestMemoryDomain::Arm9, gxfifo, 0)
                    .unwrap();
                Ok(())
            },
            move |_: &mut GuestMemorySession, frame: u64| commit_signal.set(frame == 1),
        );

        let outcome = execute_platinum_frame(&runtime, IrqMask::new(1), &mut callbacks)
            .expect("executar quadro composto");

        assert_eq!(outcome.frame_number, 1);
        assert!(committed.get());
        assert_eq!(callbacks.last_rendered_frame(), Some(1));
        let output = callbacks.last_output().expect("resultado do host");
        assert_eq!(output.geometry.frame_boundaries, 1);
        assert_eq!(output.geometry.entries_consumed, 1);
        assert_eq!(output.presentation.presented.width, 256);
        assert_eq!(output.presentation.presented.height, 384);
    }

    #[test]
    fn failed_guest_step_prevents_fifo_drain_and_presentation() {
        let runtime = GameRuntime::new();
        let mut guest = GuestMemorySession::new(32, 16);
        let presentation = crate::Hardware2dHostSession::new(PresentationLayout::default());
        let mut host = PlatinumFrameHostSession::new(presentation).unwrap();

        let settings = ApplicationSettings::default();
        let mut callbacks = PlatinumFrameCallbacks::new(
            &mut guest,
            &mut host,
            &settings,
            PlatinumFrameHostRequest::new(
                PlatinumScene::Field,
                BattleFormat::Single,
                BattleUiPage::Action,
                1,
            ),
            |_: &mut GuestMemorySession, _: u64| -> Result<(), TestStepError> {
                Err(TestStepError::UnexpectedFrame)
            },
            |_: &mut GuestMemorySession, _: u64| {},
        );

        assert!(matches!(
            execute_platinum_frame(&runtime, IrqMask::new(1), &mut callbacks),
            Err(FrameDriverError::Step(PlatinumFrameCallbackError::Step(
                TestStepError::UnexpectedFrame
            )))
        ));
        assert_eq!(runtime.completed_frame_count(), 0);
        assert_eq!(callbacks.last_rendered_frame(), None);
    }
}
