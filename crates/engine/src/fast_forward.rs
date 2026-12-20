//! Política de avanço rápido: quando está ativo e a qual velocidade.
//!
//! O módulo recebe, uma vez por apresentação, o estado já normalizado dos
//! comandos e devolve quantos frames de jogo cabem naquela apresentação. Ele
//! não lê teclado, controle ou janela: isso cabe ao adaptador de plataforma.
//! A janela mantém a própria cadência; o avanço rápido executa mais frames de
//! lógica por imagem mostrada. Ver `docs/FAST_FORWARD.md`.

use std::num::NonZeroU32;

use crate::settings::{FastForwardMode, FastForwardSpeed, PerformanceSettings};

/// Teto de frames por apresentação no modo sem limite.
///
/// Garante que a janela continue processando eventos em um host muito rápido.
pub const UNLIMITED_STEP_CEILING: u32 = 64;

/// Estado dos comandos relevantes amostrado pelo adaptador de plataforma.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FastForwardInput {
    /// O comando de avanço rápido (tecla ou botão associado) está pressionado.
    pub action_held: bool,
    /// Modificador de teclado que pede pelo menos 4×.
    pub four_x_modifier: bool,
    /// Modificador de teclado que pede velocidade sem limite.
    pub unlimited_modifier: bool,
    /// A janela do jogo tem o foco.
    pub window_focused: bool,
    /// Alt, Ctrl ou Super pressionado: a tecla pertence a um atalho do sistema.
    pub desktop_shortcut_modifier: bool,
}

/// Velocidade efetiva de uma apresentação.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FastForwardRate {
    /// Um frame de jogo por apresentação.
    #[default]
    Normal,
    /// Dois frames de jogo por apresentação.
    TwoX,
    /// Quatro frames de jogo por apresentação.
    FourX,
    /// Tantos frames quanto o host conseguir antes do próximo prazo.
    Unlimited,
}

impl FastForwardRate {
    /// Multiplicador fixo, ou `None` quando a velocidade é sem limite.
    #[must_use]
    pub const fn multiplier(self) -> Option<NonZeroU32> {
        match self {
            Self::Normal => Some(NonZeroU32::MIN),
            Self::TwoX => NonZeroU32::new(2),
            Self::FourX => NonZeroU32::new(4),
            Self::Unlimited => None,
        }
    }

    /// Decide se mais um frame de jogo cabe nesta apresentação.
    ///
    /// `completed` é a quantidade de frames já executados nela e
    /// `deadline_reached` informa se o prazo de apresentação venceu. O prazo só
    /// limita o modo sem limite, que também respeita
    /// [`UNLIMITED_STEP_CEILING`].
    #[must_use]
    pub const fn wants_another_step(self, completed: u32, deadline_reached: bool) -> bool {
        match self.multiplier() {
            Some(steps) => completed < steps.get(),
            None => !deadline_reached && completed < UNLIMITED_STEP_CEILING,
        }
    }
}

/// Mantém o estado do comando entre apresentações.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FastForwardController {
    was_held: bool,
    toggled_on: bool,
    locked: bool,
}

impl FastForwardController {
    /// Bloqueia o avanço rápido, por exemplo durante uma sessão multiplayer.
    ///
    /// Bloquear desliga o modo alternado, que não volta sozinho ao desbloquear.
    pub fn set_locked(&mut self, locked: bool) {
        self.locked = locked;
        if locked {
            self.toggled_on = false;
        }
    }

    /// Informa se o avanço rápido está bloqueado.
    #[must_use]
    pub const fn is_locked(&self) -> bool {
        self.locked
    }

    /// Processa uma amostra e devolve a velocidade desta apresentação.
    ///
    /// No modo alternado, o estado ligado persiste quando a janela perde o
    /// foco; apenas novos acionamentos são ignorados.
    pub fn update(
        &mut self,
        input: FastForwardInput,
        preferences: &PerformanceSettings,
    ) -> FastForwardRate {
        let held = input.action_held && input.window_focused && !input.desktop_shortcut_modifier;
        let pressed = held && !self.was_held;
        // Registrado mesmo bloqueado: uma tecla mantida não conta como novo
        // acionamento quando o bloqueio termina.
        self.was_held = held;

        if self.locked {
            return FastForwardRate::Normal;
        }

        let active = match preferences.fast_forward_mode {
            FastForwardMode::Hold => {
                self.toggled_on = false;
                held
            }
            FastForwardMode::Toggle => {
                self.toggled_on ^= pressed;
                self.toggled_on
            }
        };
        if !active {
            return FastForwardRate::Normal;
        }

        if input.window_focused && input.unlimited_modifier {
            return FastForwardRate::Unlimited;
        }
        let four_x = input.window_focused && input.four_x_modifier;
        match preferences.fast_forward_speed {
            FastForwardSpeed::TwoX if four_x => FastForwardRate::FourX,
            FastForwardSpeed::TwoX => FastForwardRate::TwoX,
            FastForwardSpeed::FourX => FastForwardRate::FourX,
            FastForwardSpeed::Unlimited => FastForwardRate::Unlimited,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{FastForwardController, FastForwardInput, FastForwardRate, UNLIMITED_STEP_CEILING};
    use crate::settings::{FastForwardMode, FastForwardSpeed, PerformanceSettings};

    const IDLE: FastForwardInput = FastForwardInput {
        action_held: false,
        four_x_modifier: false,
        unlimited_modifier: false,
        window_focused: true,
        desktop_shortcut_modifier: false,
    };
    const HELD: FastForwardInput = FastForwardInput {
        action_held: true,
        ..IDLE
    };

    fn preferences(mode: FastForwardMode, speed: FastForwardSpeed) -> PerformanceSettings {
        PerformanceSettings {
            fast_forward_mode: mode,
            fast_forward_speed: speed,
            ..PerformanceSettings::default()
        }
    }

    #[test]
    fn hold_mode_follows_the_control() {
        let prefs = PerformanceSettings::default();
        let mut controller = FastForwardController::default();

        assert_eq!(controller.update(IDLE, &prefs), FastForwardRate::Normal);
        assert_eq!(controller.update(HELD, &prefs), FastForwardRate::TwoX);
        assert_eq!(controller.update(HELD, &prefs), FastForwardRate::TwoX);
        assert_eq!(controller.update(IDLE, &prefs), FastForwardRate::Normal);
    }

    #[test]
    fn toggle_mode_flips_only_on_a_new_press() {
        let prefs = preferences(FastForwardMode::Toggle, FastForwardSpeed::FourX);
        let mut controller = FastForwardController::default();

        assert_eq!(controller.update(HELD, &prefs), FastForwardRate::FourX);
        assert_eq!(controller.update(HELD, &prefs), FastForwardRate::FourX);
        assert_eq!(controller.update(IDLE, &prefs), FastForwardRate::FourX);
        assert_eq!(controller.update(HELD, &prefs), FastForwardRate::Normal);
    }

    #[test]
    fn keyboard_modifiers_raise_but_never_lower_the_speed() {
        let mut controller = FastForwardController::default();
        let four = FastForwardInput {
            four_x_modifier: true,
            ..HELD
        };
        let max = FastForwardInput {
            unlimited_modifier: true,
            ..four
        };
        let two_x = PerformanceSettings::default();
        let unlimited = preferences(FastForwardMode::Hold, FastForwardSpeed::Unlimited);

        assert_eq!(controller.update(four, &two_x), FastForwardRate::FourX);
        assert_eq!(controller.update(max, &two_x), FastForwardRate::Unlimited);
        assert_eq!(
            controller.update(four, &unlimited),
            FastForwardRate::Unlimited
        );
    }

    #[test]
    fn modifiers_alone_do_not_start_fast_forward() {
        let mut controller = FastForwardController::default();
        let modifiers = FastForwardInput {
            four_x_modifier: true,
            unlimited_modifier: true,
            ..IDLE
        };

        assert_eq!(
            controller.update(modifiers, &PerformanceSettings::default()),
            FastForwardRate::Normal
        );
    }

    #[test]
    fn desktop_shortcuts_and_unfocused_window_are_ignored() {
        let prefs = PerformanceSettings::default();
        let mut controller = FastForwardController::default();
        let alt_tab = FastForwardInput {
            desktop_shortcut_modifier: true,
            ..HELD
        };
        let background = FastForwardInput {
            window_focused: false,
            ..HELD
        };

        assert_eq!(controller.update(alt_tab, &prefs), FastForwardRate::Normal);
        assert_eq!(
            controller.update(background, &prefs),
            FastForwardRate::Normal
        );
    }

    #[test]
    fn toggled_state_survives_focus_loss() {
        let prefs = preferences(FastForwardMode::Toggle, FastForwardSpeed::TwoX);
        let mut controller = FastForwardController::default();
        controller.update(HELD, &prefs);
        let background = FastForwardInput {
            window_focused: false,
            ..IDLE
        };

        assert_eq!(controller.update(background, &prefs), FastForwardRate::TwoX);
    }

    #[test]
    fn lock_ends_a_toggle_and_a_held_key_does_not_restart_it() {
        let prefs = preferences(FastForwardMode::Toggle, FastForwardSpeed::TwoX);
        let mut controller = FastForwardController::default();
        controller.update(HELD, &prefs);

        controller.set_locked(true);
        assert!(controller.is_locked());
        assert_eq!(controller.update(HELD, &prefs), FastForwardRate::Normal);
        controller.set_locked(false);
        assert_eq!(controller.update(HELD, &prefs), FastForwardRate::Normal);
        controller.update(IDLE, &prefs);
        assert_eq!(controller.update(HELD, &prefs), FastForwardRate::TwoX);
    }

    #[test]
    fn changing_from_toggle_to_hold_forgets_the_toggle() {
        let toggle = preferences(FastForwardMode::Toggle, FastForwardSpeed::TwoX);
        let mut controller = FastForwardController::default();
        controller.update(HELD, &toggle);

        assert_eq!(
            controller.update(IDLE, &PerformanceSettings::default()),
            FastForwardRate::Normal
        );
        assert_eq!(controller.update(IDLE, &toggle), FastForwardRate::Normal);
    }

    #[test]
    fn step_budget_matches_each_rate() {
        assert!(FastForwardRate::TwoX.wants_another_step(1, true));
        assert!(!FastForwardRate::TwoX.wants_another_step(2, false));
        assert!(FastForwardRate::Unlimited.wants_another_step(1, false));
        assert!(!FastForwardRate::Unlimited.wants_another_step(1, true));
        assert!(!FastForwardRate::Unlimited.wants_another_step(UNLIMITED_STEP_CEILING, false));
    }
}
