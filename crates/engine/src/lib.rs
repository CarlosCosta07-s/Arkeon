//! Coordenação de alto nível do motor Arkeon.
//!
//! A máquina de estados é independente da janela, do renderer e da plataforma.
//! Os sistemas de jogo serão adicionados em módulos próprios conforme o plano.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Etapas válidas do ciclo de vida do aplicativo e do motor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnginePhase {
    /// Nenhum cartucho foi selecionado.
    AwaitingCartridge,
    /// A identidade do cartucho foi validada.
    CartridgeValidated,
    /// Os dados locais do jogo estão sendo preparados.
    LoadingGameData,
    /// O motor está pronto para iniciar uma sessão.
    Ready,
    /// Uma sessão está em execução.
    Running,
    /// A sessão está pausada.
    Paused,
    /// O motor foi encerrado.
    Stopped,
}

/// Transições não permitidas entre etapas do motor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidTransition {
    /// Etapa atual do motor.
    pub from: EnginePhase,
    /// Etapa solicitada.
    pub to: EnginePhase,
}

impl Display for InvalidTransition {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "transição não permitida: {:?} -> {:?}",
            self.from, self.to
        )
    }
}

impl Error for InvalidTransition {}

/// Estado mínimo do ciclo de vida do Arkeon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineLifecycle {
    phase: EnginePhase,
}

impl Default for EngineLifecycle {
    fn default() -> Self {
        Self::new()
    }
}

impl EngineLifecycle {
    /// Cria o motor aguardando a seleção de um cartucho.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            phase: EnginePhase::AwaitingCartridge,
        }
    }

    /// Retorna a etapa atual.
    #[must_use]
    pub const fn phase(&self) -> EnginePhase {
        self.phase
    }

    /// Solicita uma transição e rejeita sequências inválidas.
    pub fn transition_to(&mut self, next: EnginePhase) -> Result<(), InvalidTransition> {
        let allowed = matches!(
            (self.phase, next),
            (
                EnginePhase::AwaitingCartridge,
                EnginePhase::CartridgeValidated
            ) | (
                EnginePhase::CartridgeValidated,
                EnginePhase::LoadingGameData
            ) | (EnginePhase::LoadingGameData, EnginePhase::Ready)
                | (EnginePhase::Ready, EnginePhase::Running)
                | (EnginePhase::Running, EnginePhase::Paused)
                | (EnginePhase::Paused, EnginePhase::Running)
                | (EnginePhase::Running, EnginePhase::Stopped)
                | (EnginePhase::Paused, EnginePhase::Stopped)
                | (EnginePhase::Ready, EnginePhase::Stopped)
                | (EnginePhase::AwaitingCartridge, EnginePhase::Stopped)
        );

        if !allowed {
            return Err(InvalidTransition {
                from: self.phase,
                to: next,
            });
        }

        self.phase = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{EngineLifecycle, EnginePhase, InvalidTransition};

    #[test]
    fn follows_the_initialization_path() {
        let mut engine = EngineLifecycle::new();
        engine
            .transition_to(EnginePhase::CartridgeValidated)
            .expect("cartucho validado");
        engine
            .transition_to(EnginePhase::LoadingGameData)
            .expect("preparação de dados");
        engine
            .transition_to(EnginePhase::Ready)
            .expect("motor pronto");
        engine
            .transition_to(EnginePhase::Running)
            .expect("sessão iniciada");
        assert_eq!(engine.phase(), EnginePhase::Running);
    }

    #[test]
    fn rejects_skipping_required_steps() {
        let mut engine = EngineLifecycle::new();
        assert_eq!(
            engine.transition_to(EnginePhase::Running),
            Err(InvalidTransition {
                from: EnginePhase::AwaitingCartridge,
                to: EnginePhase::Running,
            })
        );
    }

    #[test]
    fn supports_pause_resume_and_stop() {
        let mut engine = EngineLifecycle::new();
        for phase in [
            EnginePhase::CartridgeValidated,
            EnginePhase::LoadingGameData,
            EnginePhase::Ready,
            EnginePhase::Running,
            EnginePhase::Paused,
            EnginePhase::Running,
            EnginePhase::Stopped,
        ] {
            engine.transition_to(phase).expect("transição válida");
        }
        assert_eq!(engine.phase(), EnginePhase::Stopped);
    }
}
