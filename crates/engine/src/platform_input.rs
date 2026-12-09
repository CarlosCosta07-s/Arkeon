//! Mapeamento independente de backend dos controles host para entrada DS.
//!
//! Um backend (SDL, Android ou outro) entrega scancodes, estado pad, relógio
//! monotônico e ponteiro em pixels da janela. Este módulo aplica os mapas e
//! devolve somente controles DS; não possui janela nem faz polling de sistema.

use arkeon_ds_services::{
    DS_KEY_A, DS_KEY_B, DS_KEY_DOWN, DS_KEY_L, DS_KEY_LEFT, DS_KEY_R, DS_KEY_RIGHT, DS_KEY_SELECT,
    DS_KEY_START, DS_KEY_UP, DS_KEY_X, DS_KEY_Y, DsInputState, DsTouchPoint,
};

use crate::display_layout::{Layout, Viewport};
use crate::input_router::{InputRouterError, InputRouterHandle};

/// SDL scancode do controle host; valores seguem o contrato físico SDL.
pub mod scancode {
    /// Tecla A.
    pub const A: u32 = 4;
    /// Tecla E.
    pub const E: u32 = 8;
    /// Tecla Q.
    pub const Q: u32 = 20;
    /// Tecla R.
    pub const R: u32 = 21;
    /// Tecla S.
    pub const S: u32 = 22;
    /// Tecla X.
    pub const X: u32 = 27;
    /// Tecla Z.
    pub const Z: u32 = 29;
    /// Enter.
    pub const RETURN: u32 = 40;
    /// Backspace.
    pub const BACKSPACE: u32 = 42;
    /// Tab.
    pub const TAB: u32 = 43;
    /// Seta direita.
    pub const RIGHT: u32 = 79;
    /// Seta esquerda.
    pub const LEFT: u32 = 80;
    /// Seta para baixo.
    pub const DOWN: u32 = 81;
    /// Seta para cima.
    pub const UP: u32 = 82;
    /// Shift direito.
    pub const RIGHT_SHIFT: u32 = 229;
}

/// Botões pad no índice SDL GamepadButton.
pub mod gamepad_button {
    /// Botão sul.
    pub const SOUTH: u32 = 0;
    /// Botão leste.
    pub const EAST: u32 = 1;
    /// Botão oeste.
    pub const WEST: u32 = 2;
    /// Botão norte.
    pub const NORTH: u32 = 3;
    /// Select/Back.
    pub const BACK: u32 = 4;
    /// Start.
    pub const START: u32 = 6;
    /// Stick direito pressionado (controle de avanço rápido).
    pub const RIGHT_STICK: u32 = 8;
    /// Ombro esquerdo.
    pub const LEFT_SHOULDER: u32 = 9;
    /// Ombro direito.
    pub const RIGHT_SHOULDER: u32 = 10;
    /// Direcional para cima.
    pub const DPAD_UP: u32 = 11;
    /// Direcional para baixo.
    pub const DPAD_DOWN: u32 = 12;
    /// Direcional para esquerda.
    pub const DPAD_LEFT: u32 = 13;
    /// Direcional para direita.
    pub const DPAD_RIGHT: u32 = 14;
}

/// Eixos pad no índice SDL GamepadAxis.
pub mod gamepad_axis {
    /// Eixo horizontal do stick esquerdo.
    pub const LEFT_X: usize = 0;
    /// Eixo vertical do stick esquerdo.
    pub const LEFT_Y: usize = 1;
    /// Gatilho esquerdo.
    pub const LEFT_TRIGGER: usize = 4;
    /// Gatilho direito.
    pub const RIGHT_TRIGGER: usize = 5;
}

/// Janela temporal em que um gamepad ativo tem prioridade sobre o teclado.
pub const GAMEPAD_OWNERSHIP_MS: u64 = 400;
/// Limiar de metade do curso do eixo analógico.
pub const GAMEPAD_AXIS_THRESHOLD: i16 = 16_384;

/// Snapshot do estado de um gamepad já normalizado pelo backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GamepadSnapshot {
    /// Máscara dos botões SDL (bit N representa o botão N).
    pub buttons: u32,
    /// Eixos SDL na ordem horizontal/vertical esquerda, direita, gatilhos.
    pub axes: [i16; 6],
}

/// Posição do mouse ou do toque sintetizado pelo backend em pixels de janela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowPointer {
    /// Coordenada horizontal em pixels da janela.
    pub x: i32,
    /// Coordenada vertical em pixels da janela.
    pub y: i32,
    /// Botão esquerdo ou contato primário está pressionado.
    pub pressed: bool,
}

/// Máximo de regiões de controle exibidas ao mesmo tempo.
pub const TOUCH_CONTROL_MAX_REGIONS: usize = 12;
/// Máximo de dedos rastreados simultaneamente.
pub const TOUCH_CONTROL_MAX_FINGERS: usize = 10;
/// Mínimo de ciclos de pump para preservar um toque rápido.
pub const TOUCH_TAP_MIN_PUMPS: u64 = 4;

/// Retângulo de uma região de controle, em pixels de saída.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TouchControlRect {
    /// Origem horizontal.
    pub x: i32,
    /// Origem vertical.
    pub y: i32,
    /// Largura positiva.
    pub width: i32,
    /// Altura positiva.
    pub height: i32,
}

/// Tipo de região de controle na tela sensível ao toque.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchControlKind {
    /// Direcional analógico virtual de oito direções.
    Dpad,
    /// Botão DS individual.
    Button(u16),
}

/// Região de um controle virtual, compartilhada com a camada visual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TouchControlRegion {
    /// Área interativa em pixels de saída.
    pub rect: TouchControlRect,
    /// Tipo de controle.
    pub kind: TouchControlKind,
}

/// Erros de configuração do controle virtual multitoque.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchControlError {
    /// Retângulo sem área positiva.
    InvalidRect,
    /// Botão não é um dos doze controles de jogo.
    InvalidButton(u16),
    /// Quantidade de regiões acima do limite.
    TooManyRegions(usize),
}

impl std::fmt::Display for TouchControlError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidRect => formatter.write_str("retângulo de controle inválido"),
            Self::InvalidButton(button) => {
                write!(formatter, "botão virtual inválido: {button:#06x}")
            }
            Self::TooManyRegions(count) => {
                write!(formatter, "{count} regiões excedem o limite de controles")
            }
        }
    }
}

impl std::error::Error for TouchControlError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ActiveTouchFinger {
    id: u64,
    control: usize,
    down_at_pump: u64,
    released_at_pump: Option<u64>,
    buttons: u16,
}

/// Rastreia dedos sobre um layout de controles virtuais, sem SDL.
#[derive(Debug, Clone, Default)]
pub struct TouchControlMapper {
    controls: Vec<TouchControlRegion>,
    fingers: Vec<ActiveTouchFinger>,
    pump_number: u64,
}

impl TouchControlMapper {
    /// Substitui as regiões; qualquer dedo ativo é liberado quando o layout muda.
    pub fn set_controls(
        &mut self,
        controls: &[TouchControlRegion],
    ) -> Result<(), TouchControlError> {
        if controls.len() > TOUCH_CONTROL_MAX_REGIONS {
            return Err(TouchControlError::TooManyRegions(controls.len()));
        }
        for control in controls {
            if control.rect.width <= 0
                || control.rect.height <= 0
                || control.rect.x.checked_add(control.rect.width).is_none()
                || control.rect.y.checked_add(control.rect.height).is_none()
            {
                return Err(TouchControlError::InvalidRect);
            }
            if let TouchControlKind::Button(button) = control.kind
                && (button == 0 || button & !0x0FFF != 0 || button.count_ones() != 1)
            {
                return Err(TouchControlError::InvalidButton(button));
            }
        }
        self.controls = controls.to_vec();
        self.fingers.clear();
        Ok(())
    }

    /// Inicia um dedo; retorna true quando ele pertence a um controle virtual.
    pub fn finger_down(&mut self, id: u64, x: i32, y: i32) -> bool {
        if let Some(existing) = self.fingers.iter().position(|finger| finger.id == id) {
            self.fingers.remove(existing);
        }
        let Some(control) = self.control_at(x, y) else {
            return false;
        };
        if self.fingers.len() >= TOUCH_CONTROL_MAX_FINGERS {
            return false;
        }
        let buttons = self.buttons_at(control, x, y);
        self.fingers.push(ActiveTouchFinger {
            id,
            control,
            down_at_pump: self.pump_number,
            released_at_pump: None,
            buttons,
        });
        true
    }

    /// Atualiza a posição de um dedo já capturado.
    pub fn finger_move(&mut self, id: u64, x: i32, y: i32) -> bool {
        let Some(index) = self.fingers.iter().position(|finger| finger.id == id) else {
            return false;
        };
        if self.fingers[index].released_at_pump.is_some() {
            return false;
        }
        let control = self.fingers[index].control;
        self.fingers[index].buttons = self.buttons_at(control, x, y);
        true
    }

    /// Solta o dedo; um toque rápido permanece ativo até completar quatro pumps.
    pub fn finger_up(&mut self, id: u64) -> bool {
        let Some(index) = self.fingers.iter().position(|finger| finger.id == id) else {
            return false;
        };
        let down_at = self.fingers[index].down_at_pump;
        if self.pump_number.saturating_sub(down_at) >= TOUCH_TAP_MIN_PUMPS {
            self.fingers.remove(index);
        } else {
            self.fingers[index].released_at_pump = Some(self.pump_number);
        }
        true
    }

    /// Avança o ciclo de eventos e encerra retenções de toque rápido vencidas.
    pub fn advance_pump(&mut self) {
        self.pump_number = self.pump_number.saturating_add(1);
        self.fingers.retain(|finger| {
            finger.released_at_pump.is_none()
                || self.pump_number.saturating_sub(finger.down_at_pump) < TOUCH_TAP_MIN_PUMPS
        });
    }

    /// Botões atualmente mantidos por todos os dedos.
    #[must_use]
    pub fn buttons(&self) -> u16 {
        self.fingers
            .iter()
            .fold(0, |mask, finger| mask | finger.buttons)
    }

    /// Informa se uma região deve ser desenhada como pressionada.
    #[must_use]
    pub fn is_control_pressed(&self, control: usize) -> bool {
        self.fingers.iter().any(|finger| finger.control == control)
    }

    fn control_at(&self, x: i32, y: i32) -> Option<usize> {
        let mut best: Option<(usize, i64)> = None;
        for (index, control) in self.controls.iter().enumerate() {
            let rect = control.rect;
            if x < rect.x
                || y < rect.y
                || x >= rect.x.saturating_add(rect.width)
                || y >= rect.y.saturating_add(rect.height)
            {
                continue;
            }
            let dx = i64::from(x) - (i64::from(rect.x) + i64::from(rect.width) / 2);
            let dy = i64::from(y) - (i64::from(rect.y) + i64::from(rect.height) / 2);
            let distance = dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy));
            if best.is_none_or(|(_, current)| distance < current) {
                best = Some((index, distance));
            }
        }
        best.map(|(index, _)| index)
    }

    fn buttons_at(&self, original_control: usize, x: i32, y: i32) -> u16 {
        match self
            .controls
            .get(original_control)
            .map(|control| control.kind)
        {
            Some(TouchControlKind::Dpad) => {
                let rect = self.controls[original_control].rect;
                let dx = i64::from(x) - (i64::from(rect.x) + i64::from(rect.width) / 2);
                let dy = i64::from(y) - (i64::from(rect.y) + i64::from(rect.height) / 2);
                let dead = i64::from(rect.width / 12);
                let ax = dx.abs();
                let ay = dy.abs();
                let mut buttons = 0;
                if ax > dead && ax * 1000 > ay * 577 {
                    buttons |= if dx < 0 { DS_KEY_LEFT } else { DS_KEY_RIGHT };
                }
                if ay > dead && ay * 1000 > ax * 577 {
                    buttons |= if dy < 0 { DS_KEY_UP } else { DS_KEY_DOWN };
                }
                buttons
            }
            Some(TouchControlKind::Button(_)) => self
                .control_at(x, y)
                .and_then(|index| match self.controls[index].kind {
                    TouchControlKind::Button(button) => Some(button),
                    TouchControlKind::Dpad => None,
                })
                .unwrap_or(0),
            None => 0,
        }
    }
}

/// Dados amostrados pelo backend em um ciclo de eventos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlatformInputFrame<'a> {
    /// Scancodes físicos atualmente pressionados.
    pub pressed_scancodes: &'a [u32],
    /// Estado do gamepad principal, se houver.
    pub gamepad: Option<GamepadSnapshot>,
    /// Ponteiro primário, se houver.
    pub pointer: Option<WindowPointer>,
    /// Tempo monotônico em milissegundos, sem relação com horário civil.
    pub now_ms: u64,
}

/// Entrada mapeada para o jogo e controles host reservados.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatformInputState {
    /// Estado que será enviado ao roteador DS.
    pub ds: DsInputState,
    /// Avanço rápido solicitado pelo teclado/pad, não enviado ao jogo.
    pub fast_forward: bool,
}

/// Conversor de eventos host para controles DS, sem dependência de SDL.
#[derive(Debug, Clone)]
pub struct PlatformInputMapper {
    key_bindings: Vec<(u32, u16)>,
    pad_owns_until_ms: u64,
    pad_has_owned: bool,
    touch_controls: TouchControlMapper,
}

impl Default for PlatformInputMapper {
    fn default() -> Self {
        Self::new()
    }
}

impl PlatformInputMapper {
    /// Mapeamento padrão alinhado aos controles documentados pelo Eidos.
    #[must_use]
    pub fn new() -> Self {
        use scancode as key;
        Self {
            key_bindings: vec![
                (key::UP, DS_KEY_UP),
                (key::DOWN, DS_KEY_DOWN),
                (key::LEFT, DS_KEY_LEFT),
                (key::RIGHT, DS_KEY_RIGHT),
                (key::X, DS_KEY_A),
                (key::Z, DS_KEY_B),
                (key::S, DS_KEY_X),
                (key::A, DS_KEY_Y),
                (key::Q, DS_KEY_L),
                (key::E, DS_KEY_R),
                (key::RETURN, DS_KEY_START),
                (key::RIGHT_SHIFT, DS_KEY_SELECT),
                (key::BACKSPACE, DS_KEY_SELECT),
            ],
            pad_owns_until_ms: 0,
            pad_has_owned: false,
            touch_controls: TouchControlMapper::default(),
        }
    }

    /// Substitui o mapa de teclado; um scancode e um botão só podem aparecer uma vez.
    pub fn set_key_bindings(&mut self, bindings: &[(u32, u16)]) -> Result<(), PlatformInputError> {
        let mut keys = Vec::with_capacity(bindings.len());
        let mut buttons = Vec::with_capacity(bindings.len());
        for (key, button) in bindings {
            if *key == 0 || *button == 0 || *button & !0x0FFF != 0 {
                return Err(PlatformInputError::InvalidKeyBinding {
                    key: *key,
                    button: *button,
                });
            }
            if keys.contains(key) || buttons.contains(button) {
                return Err(PlatformInputError::DuplicateKeyBinding);
            }
            keys.push(*key);
            buttons.push(*button);
        }
        self.key_bindings = bindings.to_vec();
        Ok(())
    }

    /// Configura o controle virtual multitoque.
    pub fn set_touch_controls(
        &mut self,
        controls: &[TouchControlRegion],
    ) -> Result<(), TouchControlError> {
        self.touch_controls.set_controls(controls)
    }

    /// Registra início de um dedo sobre o controle virtual.
    pub fn touch_finger_down(&mut self, id: u64, x: i32, y: i32) -> bool {
        self.touch_controls.finger_down(id, x, y)
    }

    /// Atualiza um dedo capturado pelo controle virtual.
    pub fn touch_finger_move(&mut self, id: u64, x: i32, y: i32) -> bool {
        self.touch_controls.finger_move(id, x, y)
    }

    /// Registra o levantamento de um dedo.
    pub fn touch_finger_up(&mut self, id: u64) -> bool {
        self.touch_controls.finger_up(id)
    }

    /// Avança o pump de eventos para expirar taps curtos.
    pub fn advance_touch_pump(&mut self) {
        self.touch_controls.advance_pump();
    }

    /// Mapeia um snapshot host para controles DS e aplica prioridade pad/teclado.
    pub fn map_frame(
        &mut self,
        frame: PlatformInputFrame<'_>,
        layout: &Layout,
        viewport: &Viewport,
    ) -> PlatformInputState {
        let keyboard = self.read_keyboard(frame.pressed_scancodes);
        let (pad, pad_active, fast_from_pad) =
            frame.gamepad.map(map_gamepad).unwrap_or((0, false, false));

        if pad_active {
            self.pad_has_owned = true;
            self.pad_owns_until_ms = frame.now_ms.saturating_add(GAMEPAD_OWNERSHIP_MS);
        }
        let pad_owns = self.pad_has_owned && frame.now_ms < self.pad_owns_until_ms;
        if !pad_owns {
            self.pad_has_owned = false;
        }
        let buttons = (if pad_owns { pad } else { keyboard }) | self.touch_controls.buttons();

        let touch = frame.pointer.and_then(|pointer| {
            if !pointer.pressed {
                return None;
            }
            viewport
                .window_to_touch(layout, pointer.x, pointer.y)
                .and_then(|point| DsTouchPoint::new(point.x, point.y).ok())
        });

        let fast_from_keyboard = frame.pressed_scancodes.contains(&scancode::TAB);
        PlatformInputState {
            ds: DsInputState {
                buttons,
                touch,
                lid_closed: false,
            },
            fast_forward: fast_from_keyboard || fast_from_pad,
        }
    }

    /// Mapeia o snapshot e publica a parte DS no roteador compartilhado.
    ///
    /// O backend continua responsável por coletar eventos e chamar este método
    /// no pump da plataforma. O sinal de avanço rápido permanece separado.
    pub fn map_and_publish(
        &mut self,
        frame: PlatformInputFrame<'_>,
        layout: &Layout,
        viewport: &Viewport,
        router: &InputRouterHandle,
    ) -> Result<PlatformInputState, InputRouterError> {
        let state = self.map_frame(frame, layout, viewport);
        router.set_host_state(state.ds)?;

        let (stylus_down, stylus_x, stylus_y) = match state.ds.touch {
            Some(point) => (true, point.x, point.y),
            None => (false, 0, 0),
        };
        // A validação do DsInputState e o mapper garantem o intervalo 256×192.
        // O mesmo snapshot alimenta PAD_Read/TP_* no código original de Platinum.
        let _ = crate::platinum_boot_ffi::publish_platinum_input_snapshot(
            state.ds.buttons,
            state.ds.lid_closed,
            stylus_down,
            stylus_x,
            stylus_y,
        );
        Ok(state)
    }

    fn read_keyboard(&self, pressed: &[u32]) -> u16 {
        self.key_bindings.iter().fold(0, |buttons, (key, button)| {
            if pressed.contains(key) {
                buttons | button
            } else {
                buttons
            }
        })
    }
}

/// Erros de configuração de mapeamento físico.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformInputError {
    /// Scancode ou botão não é válido.
    InvalidKeyBinding {
        /// Scancode físico recusado.
        key: u32,
        /// Máscara de botão DS recusada.
        button: u16,
    },
    /// Um scancode ou botão foi mapeado mais de uma vez.
    DuplicateKeyBinding,
}

impl std::fmt::Display for PlatformInputError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidKeyBinding { key, button } => {
                write!(
                    formatter,
                    "mapeamento inválido: scancode {key}, botão {button:#06x}"
                )
            }
            Self::DuplicateKeyBinding => formatter.write_str("mapeamento físico duplicado"),
        }
    }
}

impl std::error::Error for PlatformInputError {}

fn map_gamepad(gamepad: GamepadSnapshot) -> (u16, bool, bool) {
    use gamepad_axis as axis;
    use gamepad_button as button;

    let has_button = |index: u32| gamepad.buttons & (1_u32 << index) != 0;
    let axis_active =
        |index: usize| gamepad.axes[index].unsigned_abs() > GAMEPAD_AXIS_THRESHOLD as u16;

    let mut buttons = 0_u16;
    for (index, ds_button) in [
        (button::EAST, DS_KEY_A),
        (button::SOUTH, DS_KEY_B),
        (button::NORTH, DS_KEY_X),
        (button::WEST, DS_KEY_Y),
        (button::LEFT_SHOULDER, DS_KEY_L),
        (button::RIGHT_SHOULDER, DS_KEY_R),
        (button::START, DS_KEY_START),
        (button::BACK, DS_KEY_SELECT),
        (button::DPAD_UP, DS_KEY_UP),
        (button::DPAD_DOWN, DS_KEY_DOWN),
        (button::DPAD_LEFT, DS_KEY_LEFT),
        (button::DPAD_RIGHT, DS_KEY_RIGHT),
    ] {
        if has_button(index) {
            buttons |= ds_button;
        }
    }

    let left_x = gamepad.axes[axis::LEFT_X];
    let left_y = gamepad.axes[axis::LEFT_Y];
    if left_x < -GAMEPAD_AXIS_THRESHOLD {
        buttons |= DS_KEY_LEFT;
    } else if left_x > GAMEPAD_AXIS_THRESHOLD {
        buttons |= DS_KEY_RIGHT;
    }
    if left_y < -GAMEPAD_AXIS_THRESHOLD {
        buttons |= DS_KEY_UP;
    } else if left_y > GAMEPAD_AXIS_THRESHOLD {
        buttons |= DS_KEY_DOWN;
    }
    if gamepad.axes[axis::LEFT_TRIGGER] > GAMEPAD_AXIS_THRESHOLD {
        buttons |= DS_KEY_L;
    }
    if gamepad.axes[axis::RIGHT_TRIGGER] > GAMEPAD_AXIS_THRESHOLD {
        buttons |= DS_KEY_R;
    }

    let fast = has_button(button::RIGHT_STICK);
    let active = buttons != 0
        || fast
        || axis_active(axis::LEFT_X)
        || axis_active(axis::LEFT_Y)
        || axis_active(axis::LEFT_TRIGGER)
        || axis_active(axis::RIGHT_TRIGGER);
    (buttons, active, fast)
}

#[cfg(test)]
mod tests {
    use super::{
        GAMEPAD_OWNERSHIP_MS, GamepadSnapshot, PlatformInputFrame, PlatformInputMapper,
        WindowPointer, gamepad_button, scancode,
    };
    use crate::display_layout::{DualArrangement, Layout, Viewport};
    use arkeon_ds_services::{DS_KEY_A, DS_KEY_B, DS_KEY_L, DS_KEY_LEFT, DS_KEY_RIGHT, DS_KEY_UP};

    fn stacked() -> (Layout, Viewport) {
        let layout = Layout::dual(DualArrangement::Stacked);
        let viewport = Viewport::fit(
            layout.canvas_width(),
            layout.canvas_height(),
            512,
            768,
            true,
        )
        .unwrap();
        (layout, viewport)
    }

    #[test]
    fn default_keyboard_map_matches_the_reference_layout() {
        let (layout, viewport) = stacked();
        let mut mapper = PlatformInputMapper::new();
        let result = mapper.map_frame(
            PlatformInputFrame {
                pressed_scancodes: &[scancode::X, scancode::UP, scancode::TAB],
                ..PlatformInputFrame::default()
            },
            &layout,
            &viewport,
        );
        assert_eq!(result.ds.buttons, DS_KEY_A | DS_KEY_UP);
        assert!(result.fast_forward);
    }

    #[test]
    fn gamepad_owns_input_and_keyboard_returns_after_idle_window() {
        let (layout, viewport) = stacked();
        let mut mapper = PlatformInputMapper::new();
        let pad = GamepadSnapshot {
            buttons: 1 << gamepad_button::EAST,
            ..GamepadSnapshot::default()
        };
        let first = mapper.map_frame(
            PlatformInputFrame {
                pressed_scancodes: &[scancode::UP],
                gamepad: Some(pad),
                now_ms: 100,
                ..PlatformInputFrame::default()
            },
            &layout,
            &viewport,
        );
        assert_eq!(first.ds.buttons, DS_KEY_A);

        let still_owned = mapper.map_frame(
            PlatformInputFrame {
                pressed_scancodes: &[scancode::UP],
                now_ms: 100 + GAMEPAD_OWNERSHIP_MS - 1,
                ..PlatformInputFrame::default()
            },
            &layout,
            &viewport,
        );
        assert_eq!(still_owned.ds.buttons, 0);

        let keyboard_again = mapper.map_frame(
            PlatformInputFrame {
                pressed_scancodes: &[scancode::UP],
                now_ms: 100 + GAMEPAD_OWNERSHIP_MS,
                ..PlatformInputFrame::default()
            },
            &layout,
            &viewport,
        );
        assert_eq!(keyboard_again.ds.buttons, DS_KEY_UP);
    }

    #[test]
    fn gamepad_buttons_and_triggers_follow_ds_semantics() {
        let (layout, viewport) = stacked();
        let mut mapper = PlatformInputMapper::new();
        let state = mapper.map_frame(
            PlatformInputFrame {
                gamepad: Some(GamepadSnapshot {
                    buttons: (1 << gamepad_button::EAST) | (1 << gamepad_button::DPAD_UP),
                    axes: [0, 0, 0, 0, 20_000, 0],
                }),
                now_ms: 10,
                ..PlatformInputFrame::default()
            },
            &layout,
            &viewport,
        );
        assert_eq!(state.ds.buttons, DS_KEY_A | DS_KEY_UP | DS_KEY_L);
    }

    #[test]
    fn pointer_only_becomes_stylus_inside_bottom_screen() {
        let (layout, viewport) = stacked();
        let mut mapper = PlatformInputMapper::new();
        let touch = mapper.map_frame(
            PlatformInputFrame {
                pointer: Some(WindowPointer {
                    x: 200,
                    y: 500,
                    pressed: true,
                }),
                ..PlatformInputFrame::default()
            },
            &layout,
            &viewport,
        );
        assert!(touch.ds.touch.is_some());
        let outside = mapper.map_frame(
            PlatformInputFrame {
                pointer: Some(WindowPointer {
                    x: 200,
                    y: 100,
                    pressed: true,
                }),
                ..PlatformInputFrame::default()
            },
            &layout,
            &viewport,
        );
        assert_eq!(outside.ds.touch, None);
    }

    #[test]
    fn virtual_touch_controls_support_multitouch_and_keep_quick_taps_visible() {
        use super::{
            TOUCH_TAP_MIN_PUMPS, TouchControlKind, TouchControlMapper, TouchControlRect,
            TouchControlRegion,
        };
        let mut touch = TouchControlMapper::default();
        touch
            .set_controls(&[
                TouchControlRegion {
                    rect: TouchControlRect {
                        x: 0,
                        y: 0,
                        width: 120,
                        height: 120,
                    },
                    kind: TouchControlKind::Dpad,
                },
                TouchControlRegion {
                    rect: TouchControlRect {
                        x: 180,
                        y: 20,
                        width: 60,
                        height: 60,
                    },
                    kind: TouchControlKind::Button(DS_KEY_A),
                },
            ])
            .unwrap();

        assert!(touch.finger_down(1, 90, 60));
        assert!(touch.finger_down(2, 210, 50));
        assert_eq!(touch.buttons(), DS_KEY_RIGHT | DS_KEY_A);
        assert!(touch.is_control_pressed(0));
        assert!(touch.is_control_pressed(1));

        assert!(touch.finger_up(2));
        assert_eq!(touch.buttons(), DS_KEY_RIGHT | DS_KEY_A);
        for _ in 0..TOUCH_TAP_MIN_PUMPS {
            touch.advance_pump();
        }
        assert_eq!(touch.buttons(), DS_KEY_RIGHT);
        assert!(touch.finger_move(1, 10, 60));
        assert_eq!(touch.buttons(), DS_KEY_LEFT);
    }

    #[test]
    fn gamepad_priority_does_not_lose_keyboard_when_pad_is_absent() {
        let (layout, viewport) = stacked();
        let mut mapper = PlatformInputMapper::new();
        let state = mapper.map_frame(
            PlatformInputFrame {
                pressed_scancodes: &[scancode::Z],
                ..PlatformInputFrame::default()
            },
            &layout,
            &viewport,
        );
        assert_eq!(state.ds.buttons, DS_KEY_B);
        assert_eq!(state.ds.buttons & DS_KEY_L, 0);
    }
}
