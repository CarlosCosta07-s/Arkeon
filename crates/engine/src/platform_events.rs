//! Acúmulo de eventos físicos normalizados antes do mapeamento para DS.
//!
//! Backends SDL, Windows, Linux e Android convertem eventos nativos para
//! PlatformEvent. Este módulo mantém estados pressionados, hot-plug e perda de
//! foco; não depende de uma API gráfica ou de um sistema operacional.

use std::collections::{BTreeMap, BTreeSet};

use crate::display_layout::{Layout, Viewport};
use crate::input_router::{InputRouterError, InputRouterHandle};
use crate::platform_input::{
    GAMEPAD_AXIS_THRESHOLD, GamepadSnapshot, PlatformInputFrame, PlatformInputMapper,
    PlatformInputState, WindowPointer,
};

/// Evento físico normalizado pelo backend da plataforma.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformEvent {
    /// Tecla física pressionada ou liberada.
    Key {
        /// Scancode físico estável, não texto produzido pelo teclado.
        scancode: u32,
        /// Novo estado da tecla.
        pressed: bool,
        /// Indica repetição automática do sistema operacional.
        repeat: bool,
    },
    /// Um gamepad foi conectado.
    GamepadConnected {
        /// Identificador estável durante a conexão.
        device_id: u32,
    },
    /// Um gamepad foi desconectado.
    GamepadDisconnected {
        /// Identificador da conexão encerrada.
        device_id: u32,
    },
    /// Botão digital de gamepad mudou de estado.
    GamepadButton {
        /// Identificador da conexão.
        device_id: u32,
        /// Índice SDL GamepadButton (0..31).
        button: u8,
        /// Novo estado do botão.
        pressed: bool,
    },
    /// Eixo de gamepad mudou de valor.
    GamepadAxis {
        /// Identificador da conexão.
        device_id: u32,
        /// Índice SDL GamepadAxis (0..5).
        axis: u8,
        /// Valor assinado normalizado pelo backend.
        value: i16,
    },
    /// Posição do ponteiro primário mudou.
    PointerMoved {
        /// Coordenada horizontal em pixels da janela.
        x: i32,
        /// Coordenada vertical em pixels da janela.
        y: i32,
    },
    /// Botão primário do ponteiro mudou.
    PointerButton {
        /// Novo estado pressionado.
        pressed: bool,
    },
    /// Janela perdeu foco; todas as entradas momentâneas são liberadas.
    FocusLost,
    /// Aplicativo foi suspenso ou enviado ao background.
    AppSuspended,
}

/// Erros ao receber eventos inconsistentes do backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformEventError {
    /// O evento menciona um dispositivo que não está conectado.
    UnknownGamepad(u32),
    /// Índice de botão fora do intervalo suportado.
    InvalidGamepadButton(u8),
    /// Índice de eixo fora do intervalo suportado.
    InvalidGamepadAxis(u8),
}

impl std::fmt::Display for PlatformEventError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownGamepad(id) => write!(formatter, "gamepad não conectado: {id}"),
            Self::InvalidGamepadButton(button) => {
                write!(formatter, "índice de botão de gamepad inválido: {button}")
            }
            Self::InvalidGamepadAxis(axis) => {
                write!(formatter, "índice de eixo de gamepad inválido: {axis}")
            }
        }
    }
}

impl std::error::Error for PlatformEventError {}

/// Snapshot de entradas host após processar uma fila de eventos.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HostInputSnapshot {
    /// Scancodes atualmente pressionados, ordenados e sem duplicatas.
    pub pressed_scancodes: Vec<u32>,
    /// Gamepad com atividade mais recente, quando disponível.
    pub gamepad: Option<GamepadSnapshot>,
    /// Ponteiro primário em pixels da janela.
    pub pointer: Option<WindowPointer>,
}

impl HostInputSnapshot {
    /// Empacota o snapshot no contrato consumido pelo mapper do Arkeon.
    #[must_use]
    pub fn as_frame(&self, now_ms: u64) -> PlatformInputFrame<'_> {
        PlatformInputFrame {
            pressed_scancodes: &self.pressed_scancodes,
            gamepad: self.gamepad,
            pointer: self.pointer,
            now_ms,
        }
    }
}

/// Estado acumulado de eventos físicos entre ciclos do event pump.
#[derive(Debug, Default)]
pub struct PlatformEventPump {
    keys: BTreeSet<u32>,
    gamepads: BTreeMap<u32, GamepadSnapshot>,
    gamepad_activity: BTreeMap<u32, u64>,
    pointer_position: Option<(i32, i32)>,
    pointer_pressed: bool,
}

impl PlatformEventPump {
    /// Cria um event pump vazio.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Aplica um evento normalizado.
    ///
    /// now_ms deve vir de um relógio monotônico do backend, nunca do horário
    /// civil. Eventos repetidos de teclado são ignorados para não gerar pulsos.
    ///
    /// # Errors
    ///
    /// Retorna erro quando um evento de gamepad usa dispositivo ou índice
    /// inexistente. O estado anterior permanece intacto nesses casos.
    pub fn process_event(
        &mut self,
        event: PlatformEvent,
        now_ms: u64,
    ) -> Result<(), PlatformEventError> {
        match event {
            PlatformEvent::Key {
                scancode,
                pressed,
                repeat,
            } => {
                if scancode != 0 && !repeat {
                    if pressed {
                        self.keys.insert(scancode);
                    } else {
                        self.keys.remove(&scancode);
                    }
                }
            }
            PlatformEvent::GamepadConnected { device_id } => {
                self.gamepads.entry(device_id).or_default();
            }
            PlatformEvent::GamepadDisconnected { device_id } => {
                self.gamepads.remove(&device_id);
                self.gamepad_activity.remove(&device_id);
            }
            PlatformEvent::GamepadButton {
                device_id,
                button,
                pressed,
            } => {
                if button >= 32 {
                    return Err(PlatformEventError::InvalidGamepadButton(button));
                }
                let gamepad = self
                    .gamepads
                    .get_mut(&device_id)
                    .ok_or(PlatformEventError::UnknownGamepad(device_id))?;
                let mask = 1_u32 << button;
                if pressed {
                    gamepad.buttons |= mask;
                    self.gamepad_activity.insert(device_id, now_ms);
                } else {
                    gamepad.buttons &= !mask;
                }
            }
            PlatformEvent::GamepadAxis {
                device_id,
                axis,
                value,
            } => {
                if axis >= 6 {
                    return Err(PlatformEventError::InvalidGamepadAxis(axis));
                }
                let gamepad = self
                    .gamepads
                    .get_mut(&device_id)
                    .ok_or(PlatformEventError::UnknownGamepad(device_id))?;
                gamepad.axes[usize::from(axis)] = value;
                if value.unsigned_abs() > GAMEPAD_AXIS_THRESHOLD as u16 {
                    self.gamepad_activity.insert(device_id, now_ms);
                }
            }
            PlatformEvent::PointerMoved { x, y } => {
                self.pointer_position = Some((x, y));
            }
            PlatformEvent::PointerButton { pressed } => {
                self.pointer_pressed = pressed && self.pointer_position.is_some();
            }
            PlatformEvent::FocusLost | PlatformEvent::AppSuspended => {
                self.keys.clear();
                self.gamepad_activity.clear();
                for gamepad in self.gamepads.values_mut() {
                    *gamepad = GamepadSnapshot::default();
                }
                self.pointer_pressed = false;
            }
        }
        Ok(())
    }

    /// Produz snapshot imutável para um ciclo do mapper.
    #[must_use]
    pub fn snapshot(&self) -> HostInputSnapshot {
        let active_gamepad = self
            .gamepad_activity
            .iter()
            .filter_map(|(device_id, timestamp)| {
                let gamepad = self.gamepads.get(device_id)?;
                let active = gamepad.buttons != 0
                    || gamepad
                        .axes
                        .iter()
                        .any(|axis| axis.unsigned_abs() > GAMEPAD_AXIS_THRESHOLD as u16);
                active.then_some((*timestamp, *device_id, *gamepad))
            })
            .max_by_key(|(timestamp, device_id, _)| (*timestamp, *device_id))
            .map(|(_, _, gamepad)| gamepad);
        let pointer = self.pointer_position.map(|(x, y)| WindowPointer {
            x,
            y,
            pressed: self.pointer_pressed,
        });
        HostInputSnapshot {
            pressed_scancodes: self.keys.iter().copied().collect(),
            gamepad: active_gamepad,
            pointer,
        }
    }

    /// Mapeia o snapshot atual e publica a entrada DS no roteador compartilhado.
    ///
    /// Esse método fecha a fronteira entre o event pump e o runtime. O backend
    /// continua responsável por traduzir os eventos nativos para PlatformEvent.
    pub fn map_and_publish(
        &self,
        mapper: &mut PlatformInputMapper,
        now_ms: u64,
        layout: &Layout,
        viewport: &Viewport,
        router: &InputRouterHandle,
    ) -> Result<PlatformInputState, InputRouterError> {
        let snapshot = self.snapshot();
        mapper.map_and_publish(snapshot.as_frame(now_ms), layout, viewport, router)
    }

    /// Número de gamepads conectados, inclusive os ociosos.
    #[must_use]
    pub fn connected_gamepad_count(&self) -> usize {
        self.gamepads.len()
    }

    /// Quantidade de teclas físicas pressionadas.
    #[must_use]
    pub fn pressed_key_count(&self) -> usize {
        self.keys.len()
    }
}

#[cfg(test)]
mod tests {
    use super::{PlatformEvent, PlatformEventError, PlatformEventPump};
    use crate::platform_input::{gamepad_button, scancode};

    #[test]
    fn keyboard_events_track_physical_keys_and_ignore_repeats() {
        let mut pump = PlatformEventPump::new();
        pump.process_event(
            PlatformEvent::Key {
                scancode: scancode::X,
                pressed: true,
                repeat: false,
            },
            10,
        )
        .unwrap();
        pump.process_event(
            PlatformEvent::Key {
                scancode: scancode::X,
                pressed: false,
                repeat: true,
            },
            11,
        )
        .unwrap();
        assert_eq!(pump.snapshot().pressed_scancodes, vec![scancode::X]);
        pump.process_event(
            PlatformEvent::Key {
                scancode: scancode::X,
                pressed: false,
                repeat: false,
            },
            12,
        )
        .unwrap();
        assert!(pump.snapshot().pressed_scancodes.is_empty());
    }

    #[test]
    fn hotplug_selects_latest_active_pad_and_disconnect_falls_back() {
        let mut pump = PlatformEventPump::new();
        pump.process_event(PlatformEvent::GamepadConnected { device_id: 2 }, 0)
            .unwrap();
        pump.process_event(PlatformEvent::GamepadConnected { device_id: 1 }, 0)
            .unwrap();
        pump.process_event(
            PlatformEvent::GamepadButton {
                device_id: 2,
                button: gamepad_button::SOUTH as u8,
                pressed: true,
            },
            20,
        )
        .unwrap();
        pump.process_event(
            PlatformEvent::GamepadButton {
                device_id: 1,
                button: gamepad_button::EAST as u8,
                pressed: true,
            },
            30,
        )
        .unwrap();
        assert_eq!(
            pump.snapshot().gamepad.unwrap().buttons,
            1 << gamepad_button::EAST
        );
        pump.process_event(
            PlatformEvent::GamepadButton {
                device_id: 1,
                button: gamepad_button::EAST as u8,
                pressed: false,
            },
            35,
        )
        .unwrap();
        assert_eq!(
            pump.snapshot().gamepad.unwrap().buttons,
            1 << gamepad_button::SOUTH,
            "ao liberar o pad mais recente, outro pad ainda pressionado assume"
        );
        pump.process_event(PlatformEvent::GamepadDisconnected { device_id: 1 }, 40)
            .unwrap();
        assert_eq!(
            pump.snapshot().gamepad.unwrap().buttons,
            1 << gamepad_button::SOUTH
        );
        assert_eq!(pump.connected_gamepad_count(), 1);
    }

    #[test]
    fn focus_loss_releases_all_inputs_but_keeps_devices_connected() {
        let mut pump = PlatformEventPump::new();
        pump.process_event(PlatformEvent::GamepadConnected { device_id: 7 }, 0)
            .unwrap();
        pump.process_event(
            PlatformEvent::Key {
                scancode: scancode::Z,
                pressed: true,
                repeat: false,
            },
            1,
        )
        .unwrap();
        pump.process_event(
            PlatformEvent::GamepadButton {
                device_id: 7,
                button: gamepad_button::SOUTH as u8,
                pressed: true,
            },
            2,
        )
        .unwrap();
        pump.process_event(PlatformEvent::FocusLost, 3).unwrap();
        let snapshot = pump.snapshot();
        assert!(snapshot.pressed_scancodes.is_empty());
        assert!(snapshot.gamepad.is_none());
        assert_eq!(pump.connected_gamepad_count(), 1);
    }

    #[test]
    fn normalized_events_publish_through_mapper_into_ds_input_router() {
        use crate::display_layout::{DualArrangement, Layout, Viewport};
        use crate::input_router::InputRouterHandle;
        use crate::platform_input::PlatformInputMapper;
        use arkeon_ds_services::DS_KEY_B;

        let mut pump = PlatformEventPump::new();
        pump.process_event(
            PlatformEvent::Key {
                scancode: scancode::Z,
                pressed: true,
                repeat: false,
            },
            10,
        )
        .unwrap();
        let layout = Layout::dual(DualArrangement::Stacked);
        let viewport = Viewport::fit(
            layout.canvas_width(),
            layout.canvas_height(),
            512,
            768,
            true,
        )
        .unwrap();
        let router = InputRouterHandle::new();
        let mut mapper = PlatformInputMapper::new();
        pump.map_and_publish(&mut mapper, 10, &layout, &viewport, &router)
            .expect("publicar entrada host");
        assert_eq!(router.publish_frame(0).unwrap().buttons, DS_KEY_B);
    }

    #[test]
    fn rejects_unknown_devices_and_out_of_range_controls() {
        let mut pump = PlatformEventPump::new();
        assert_eq!(
            pump.process_event(
                PlatformEvent::GamepadButton {
                    device_id: 9,
                    button: 0,
                    pressed: true,
                },
                0,
            ),
            Err(PlatformEventError::UnknownGamepad(9))
        );
        pump.process_event(PlatformEvent::GamepadConnected { device_id: 9 }, 1)
            .unwrap();
        assert_eq!(
            pump.process_event(
                PlatformEvent::GamepadAxis {
                    device_id: 9,
                    axis: 6,
                    value: 100,
                },
                2,
            ),
            Err(PlatformEventError::InvalidGamepadAxis(6))
        );
        assert_eq!(
            pump.process_event(
                PlatformEvent::GamepadButton {
                    device_id: 9,
                    button: 32,
                    pressed: true,
                },
                3,
            ),
            Err(PlatformEventError::InvalidGamepadButton(32))
        );
    }
}
