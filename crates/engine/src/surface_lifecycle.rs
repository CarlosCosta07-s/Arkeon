//! Máquina de estados independente do backend para o ciclo de vida da superfície.
//!
//! O adaptador Winit deve chamar resumed/suspended e resize conforme os eventos
//! da janela. Em Android, uma superfície WGPU só pode existir enquanto a
//! aplicação estiver na fase Resumed; transições repetidas são idempotentes.

/// Dimensão física não vazia da superfície em pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceExtent {
    /// Largura em pixels físicos.
    pub width: u32,
    /// Altura em pixels físicos.
    pub height: u32,
}

impl SurfaceExtent {
    /// Cria uma dimensão válida; retorna None para janelas minimizadas/vazias.
    #[must_use]
    pub const fn new(width: u32, height: u32) -> Option<Self> {
        if width == 0 || height == 0 {
            None
        } else {
            Some(Self { width, height })
        }
    }
}

/// Ação que o adaptador gráfico deve executar após um evento de plataforma.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceAction {
    /// Não há alteração necessária.
    Unchanged,
    /// Criar uma superfície e configurá-la com a dimensão indicada.
    Create {
        /// Tamanho da superfície.
        extent: SurfaceExtent,
        /// Geração única da superfície.
        generation: u64,
    },
    /// Reconfigurar a superfície existente após resize.
    Reconfigure {
        /// Novo tamanho físico.
        extent: SurfaceExtent,
        /// Geração da superfície que permanece válida.
        generation: u64,
    },
    /// Descartar a superfície invalidada pela suspensão.
    Drop {
        /// Geração descartada.
        generation: u64,
    },
    /// Recriar a superfície após perda reportada pelo backend.
    Recreate {
        /// Tamanho físico atual.
        extent: SurfaceExtent,
        /// Geração que foi perdida, se havia uma.
        previous_generation: Option<u64>,
        /// Nova geração atribuída à superfície.
        generation: u64,
    },
    /// Não renderizar até a janela voltar a ter dimensões não nulas.
    SkipRendering,
    /// Guardar o tamanho; criar/reconfigurar a superfície após resumed.
    DeferUntilResumed,
}

/// Erro ao avançar a identidade monotônica das superfícies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceLifecycleError {
    /// O contador de gerações atingiu u64::MAX.
    GenerationExhausted,
}

impl std::fmt::Display for SurfaceLifecycleError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::GenerationExhausted => {
                formatter.write_str("contador de gerações da superfície esgotado")
            }
        }
    }
}

impl std::error::Error for SurfaceLifecycleError {}

/// Estado de vida da superfície sem dependência de Winit ou wgpu.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceLifecycle {
    resumed: bool,
    window_extent: Option<SurfaceExtent>,
    configured_extent: Option<SurfaceExtent>,
    active_generation: Option<u64>,
    next_generation: u64,
}

impl SurfaceLifecycle {
    /// Processa o evento Resumed da plataforma.
    ///
    /// Repetições do evento com o mesmo tamanho não recriam a superfície.
    pub fn resumed(
        &mut self,
        width: u32,
        height: u32,
    ) -> Result<SurfaceAction, SurfaceLifecycleError> {
        self.resumed = true;
        self.window_extent = SurfaceExtent::new(width, height);
        match self.window_extent {
            Some(extent) => self.ensure_surface(extent),
            None => Ok(SurfaceAction::SkipRendering),
        }
    }

    /// Processa o evento Suspended e invalida a identidade atual da superfície.
    ///
    /// Chamadas repetidas são seguras e não emitem múltiplos descartes.
    pub fn suspended(&mut self) -> SurfaceAction {
        self.resumed = false;
        self.window_extent = None;
        self.configured_extent = None;
        match self.active_generation.take() {
            Some(generation) => SurfaceAction::Drop { generation },
            None => SurfaceAction::Unchanged,
        }
    }

    /// Atualiza o tamanho físico da janela.
    ///
    /// Dimensões zero suspendem a apresentação temporariamente, mas não
    /// descartam por si só a superfície; o próximo resize válido a reconfigura.
    pub fn resized(
        &mut self,
        width: u32,
        height: u32,
    ) -> Result<SurfaceAction, SurfaceLifecycleError> {
        self.window_extent = SurfaceExtent::new(width, height);
        if !self.resumed {
            return Ok(SurfaceAction::DeferUntilResumed);
        }
        match self.window_extent {
            Some(extent) => self.ensure_surface(extent),
            None => Ok(SurfaceAction::SkipRendering),
        }
    }

    /// Processa uma perda de superfície reportada por wgpu.
    ///
    /// A identidade anterior é substituída para que recursos dependentes da
    /// superfície possam ser recriados e recursos antigos não sejam reutilizados.
    pub fn surface_lost(&mut self) -> Result<SurfaceAction, SurfaceLifecycleError> {
        let previous_generation = self.active_generation.take();
        self.configured_extent = None;
        if !self.resumed {
            return Ok(match previous_generation {
                Some(generation) => SurfaceAction::Drop { generation },
                None => SurfaceAction::SkipRendering,
            });
        }
        let Some(extent) = self.window_extent else {
            return Ok(match previous_generation {
                Some(generation) => SurfaceAction::Drop { generation },
                None => SurfaceAction::SkipRendering,
            });
        };
        let generation = self.next_generation()?;
        self.active_generation = Some(generation);
        self.configured_extent = Some(extent);
        Ok(SurfaceAction::Recreate {
            extent,
            previous_generation,
            generation,
        })
    }

    /// Indica se a janela está em fase que permite apresentar frames.
    #[must_use]
    pub const fn can_render(&self) -> bool {
        self.resumed && self.window_extent.is_some() && self.active_generation.is_some()
    }

    /// Geração atual da superfície, se alguma estiver ativa.
    #[must_use]
    pub const fn active_generation(&self) -> Option<u64> {
        self.active_generation
    }

    /// Dimensão física reportada mais recentemente pela janela.
    #[must_use]
    pub const fn window_extent(&self) -> Option<SurfaceExtent> {
        self.window_extent
    }

    fn ensure_surface(
        &mut self,
        extent: SurfaceExtent,
    ) -> Result<SurfaceAction, SurfaceLifecycleError> {
        match self.active_generation {
            None => {
                let generation = self.next_generation()?;
                self.active_generation = Some(generation);
                self.configured_extent = Some(extent);
                Ok(SurfaceAction::Create {
                    extent,
                    generation,
                })
            }
            Some(generation) if self.configured_extent != Some(extent) => {
                self.configured_extent = Some(extent);
                Ok(SurfaceAction::Reconfigure {
                    extent,
                    generation,
                })
            }
            Some(_) => Ok(SurfaceAction::Unchanged),
        }
    }

    fn next_generation(&mut self) -> Result<u64, SurfaceLifecycleError> {
        self.next_generation = self
            .next_generation
            .checked_add(1)
            .ok_or(SurfaceLifecycleError::GenerationExhausted)?;
        Ok(self.next_generation)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        SurfaceAction, SurfaceExtent, SurfaceLifecycle, SurfaceLifecycleError,
    };

    #[test]
    fn resumed_creates_surface_and_duplicate_resume_is_idempotent() {
        let mut lifecycle = SurfaceLifecycle::default();
        let expected_extent = SurfaceExtent::new(1280, 720).unwrap();

        assert_eq!(
            lifecycle.resumed(1280, 720),
            Ok(SurfaceAction::Create {
                extent: expected_extent,
                generation: 1,
            })
        );
        assert_eq!(lifecycle.resumed(1280, 720), Ok(SurfaceAction::Unchanged));
        assert!(lifecycle.can_render());
        assert_eq!(lifecycle.active_generation(), Some(1));
    }

    #[test]
    fn suspension_drops_surface_once_and_resume_creates_new_generation() {
        let mut lifecycle = SurfaceLifecycle::default();
        lifecycle.resumed(800, 600).unwrap();

        assert_eq!(lifecycle.suspended(), SurfaceAction::Drop { generation: 1 });
        assert_eq!(lifecycle.suspended(), SurfaceAction::Unchanged);
        assert!(!lifecycle.can_render());

        assert_eq!(
            lifecycle.resumed(800, 600),
            Ok(SurfaceAction::Create {
                extent: SurfaceExtent::new(800, 600).unwrap(),
                generation: 2,
            })
        );
    }

    #[test]
    fn resize_reconfigures_only_after_a_valid_nonzero_extent() {
        let mut lifecycle = SurfaceLifecycle::default();
        lifecycle.resumed(256, 384).unwrap();

        assert_eq!(lifecycle.resized(0, 0), Ok(SurfaceAction::SkipRendering));
        assert!(!lifecycle.can_render());
        assert_eq!(
            lifecycle.resized(512, 384),
            Ok(SurfaceAction::Reconfigure {
                extent: SurfaceExtent::new(512, 384).unwrap(),
                generation: 1,
            })
        );
        assert!(lifecycle.can_render());
    }

    #[test]
    fn resize_while_suspended_is_deferred_until_resume() {
        let mut lifecycle = SurfaceLifecycle::default();
        assert_eq!(
            lifecycle.resized(1280, 720),
            Ok(SurfaceAction::DeferUntilResumed)
        );
        assert_eq!(
            lifecycle.resumed(1280, 720),
            Ok(SurfaceAction::Create {
                extent: SurfaceExtent::new(1280, 720).unwrap(),
                generation: 1,
            })
        );
    }

    #[test]
    fn lost_surface_gets_a_new_generation() {
        let mut lifecycle = SurfaceLifecycle::default();
        lifecycle.resumed(1920, 1080).unwrap();

        assert_eq!(
            lifecycle.surface_lost(),
            Ok(SurfaceAction::Recreate {
                extent: SurfaceExtent::new(1920, 1080).unwrap(),
                previous_generation: Some(1),
                generation: 2,
            })
        );
        assert_eq!(lifecycle.active_generation(), Some(2));
    }

    #[test]
    fn surface_loss_while_suspended_does_not_create_a_surface() {
        let mut lifecycle = SurfaceLifecycle::default();
        lifecycle.resumed(640, 480).unwrap();
        lifecycle.suspended();

        assert_eq!(lifecycle.surface_lost(), Ok(SurfaceAction::SkipRendering));
        assert!(!lifecycle.can_render());
    }

    #[test]
    fn reports_surface_generation_exhaustion() {
        let mut lifecycle = SurfaceLifecycle {
            next_generation: u64::MAX,
            ..SurfaceLifecycle::default()
        };

        assert_eq!(
            lifecycle.resumed(1, 1),
            Err(SurfaceLifecycleError::GenerationExhausted)
        );
    }
}
