//! Roteador determinístico de entrada do host, scripts e injeções.
//!
//! A camada não conhece SDL, teclado, mouse ou APIs de gamepad. Adaptadores de
//! plataforma convertem seus eventos em DsInputState; esta camada mescla as
//! fontes no limite de frame, mantendo a mesma fronteira de hardware do DS.

use std::sync::{Arc, Mutex, PoisonError};

use arkeon_ds_services::{
    DS_KEY_A, DS_KEY_B, DS_KEY_DEBUG, DS_KEY_DOWN, DS_KEY_L, DS_KEY_LEFT, DS_KEY_R, DS_KEY_RIGHT,
    DS_KEY_SELECT, DS_KEY_START, DS_KEY_UP, DS_KEY_VALID_MASK, DS_KEY_X, DS_KEY_Y, DsInputError,
    DsInputState, DsTouchPoint,
};

/// Limite máximo de uma injeção, em frames DS (60 segundos nominais).
pub const INPUT_INJECT_MAX_FRAMES: u32 = 3_600;
const GAME_BUTTON_MASK: u16 = 0x0FFF;
const GAME_BUTTON_COUNT: usize = 12;

/// Evento de entrada programado para um frame absoluto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScheduledInputKind {
    Press(u16),
    Release(u16),
    Touch(DsTouchPoint),
    Untouch,
    Lid(bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ScheduledInputEvent {
    frame: u64,
    sequence: u64,
    kind: ScheduledInputKind,
}

/// Erros ao programar ou mesclar entrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputRouterError {
    /// A máscara não contém botões DS válidos ou está vazia.
    InvalidButtons(u16),
    /// Coordenadas de toque fora de 256x192.
    InvalidTouch {
        /// Coordenada horizontal inválida.
        x: u16,
        /// Coordenada vertical inválida.
        y: u16,
    },
    /// O frame de soltura excederia o contador de 64 bits.
    FrameOverflow,
    /// A duração solicitada excede o limite de injeção.
    InjectionTooLong {
        /// Duração solicitada em frames.
        requested: u32,
        /// Duração máxima permitida em frames.
        maximum: u32,
    },
    /// O número de frame retrocedeu.
    FrameWentBackwards {
        /// Último frame publicado.
        previous: u64,
        /// Frame solicitado que retrocedeu.
        requested: u64,
    },
    /// O contador interno de sequência de eventos esgotou.
    EventSequenceExhausted,
    /// A sessão ainda não instalou um roteador de entrada.
    RouterNotInstalled,
    /// Uma calibração host inválida foi recusada.
    InvalidCalibration,
}

impl std::fmt::Display for InputRouterError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidButtons(bits) => {
                write!(formatter, "máscara de botões inválida: {bits:#06x}")
            }
            Self::InvalidTouch { x, y } => write!(formatter, "toque fora da tela DS: ({x}, {y})"),
            Self::FrameOverflow => formatter.write_str("frame de soltura excede u64"),
            Self::InjectionTooLong { requested, maximum } => {
                write!(
                    formatter,
                    "injeção de {requested} frames excede o limite {maximum}"
                )
            }
            Self::FrameWentBackwards {
                previous,
                requested,
            } => {
                write!(formatter, "frame retrocedeu de {previous} para {requested}")
            }
            Self::EventSequenceExhausted => formatter.write_str("sequência de eventos esgotada"),
            Self::RouterNotInstalled => formatter.write_str("roteador de entrada não instalado"),
            Self::InvalidCalibration => formatter.write_str("calibração de toque inválida"),
        }
    }
}

impl std::error::Error for InputRouterError {}

impl From<DsInputError> for InputRouterError {
    fn from(value: DsInputError) -> Self {
        match value {
            DsInputError::TouchOutOfBounds { x, y } => Self::InvalidTouch { x, y },
            DsInputError::UnsupportedButtonBits(bits) => Self::InvalidButtons(bits),
            DsInputError::InvalidCalibration => Self::InvalidCalibration,
        }
    }
}

/// Erro ao interpretar um roteiro textual de entrada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputScriptParseError {
    /// Linha de origem, começando em 1.
    pub line: usize,
    /// Explicação estável do problema.
    pub message: String,
}

impl std::fmt::Display for InputScriptParseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "linha {}: {}", self.line, self.message)
    }
}

impl std::error::Error for InputScriptParseError {}

/// Roteador de entrada com fontes host, script e injeção.
///
/// Botões são active-high. Host e script são mascaráveis; injeções permanecem
/// visíveis ao jogo. Um stylus de script pressionado tem precedência sobre o
/// stylus host. A tampa fica fechada se qualquer fonte solicitar isso.
#[derive(Debug, Clone)]
pub struct InputRouter {
    host: DsInputState,
    script_buttons: u16,
    script_touch: Option<DsTouchPoint>,
    script_lid_closed: bool,
    events: Vec<ScheduledInputEvent>,
    next_sequence: u64,
    injected_frames: [u32; GAME_BUTTON_COUNT],
    host_mask: u16,
    maximum_injection_frames: u32,
    current: DsInputState,
    last_frame: Option<u64>,
}

impl Default for InputRouter {
    fn default() -> Self {
        Self::new()
    }
}

impl InputRouter {
    /// Cria o roteador com todas as fontes liberadas.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            host: DsInputState::released(),
            script_buttons: 0,
            script_touch: None,
            script_lid_closed: false,
            events: Vec::new(),
            next_sequence: 0,
            injected_frames: [0; GAME_BUTTON_COUNT],
            host_mask: 0,
            maximum_injection_frames: INPUT_INJECT_MAX_FRAMES,
            current: DsInputState::released(),
            last_frame: None,
        }
    }

    /// Atualiza o estado completo fornecido pelo adaptador de plataforma.
    pub fn set_host_state(&mut self, state: DsInputState) -> Result<(), InputRouterError> {
        validate_state(state)?;
        self.host = state;
        Ok(())
    }

    /// Impede que botões host/script escolhidos cheguem ao jogo.
    ///
    /// As injeções não são mascaradas, permitindo que uma interface de uma
    /// tela consuma controles físicos e gere comandos virtuais ao jogo.
    pub fn set_host_mask(&mut self, mask: u16) -> Result<(), InputRouterError> {
        validate_buttons(mask, true)?;
        self.host_mask = mask;
        Ok(())
    }

    /// Botões físicos e de script antes da máscara, para interfaces internas.
    #[must_use]
    pub const fn player_buttons(&self) -> u16 {
        (self.host.buttons | self.script_buttons) & DS_KEY_VALID_MASK
    }

    /// Agenda pressionamento; hold > 0 agenda soltura após N frames.
    pub fn schedule_press(
        &mut self,
        frame: u64,
        buttons: u16,
        hold: u64,
    ) -> Result<(), InputRouterError> {
        validate_buttons(buttons, false)?;
        let release_frame = if hold != 0 {
            Some(
                frame
                    .checked_add(hold)
                    .ok_or(InputRouterError::FrameOverflow)?,
            )
        } else {
            None
        };
        self.push_event(frame, ScheduledInputKind::Press(buttons))?;
        if let Some(release_frame) = release_frame {
            self.push_event(release_frame, ScheduledInputKind::Release(buttons))?;
        }
        Ok(())
    }

    /// Agenda soltura de botões mantidos pelo script.
    pub fn schedule_release(&mut self, frame: u64, buttons: u16) -> Result<(), InputRouterError> {
        validate_buttons(buttons, false)?;
        self.push_event(frame, ScheduledInputKind::Release(buttons))
    }

    /// Agenda o stylus sobre a tela inferior; hold > 0 agenda a soltura.
    pub fn schedule_touch(
        &mut self,
        frame: u64,
        x: u16,
        y: u16,
        hold: u64,
    ) -> Result<(), InputRouterError> {
        let point = DsTouchPoint::new(x, y).map_err(InputRouterError::from)?;
        let release_frame = if hold != 0 {
            Some(
                frame
                    .checked_add(hold)
                    .ok_or(InputRouterError::FrameOverflow)?,
            )
        } else {
            None
        };
        self.push_event(frame, ScheduledInputKind::Touch(point))?;
        if let Some(release_frame) = release_frame {
            self.push_event(release_frame, ScheduledInputKind::Untouch)?;
        }
        Ok(())
    }

    /// Agenda o levantamento do stylus de script.
    pub fn schedule_untouch(&mut self, frame: u64) -> Result<(), InputRouterError> {
        self.push_event(frame, ScheduledInputKind::Untouch)
    }

    /// Agenda a abertura ou o fechamento da tampa.
    pub fn schedule_lid(&mut self, frame: u64, closed: bool) -> Result<(), InputRouterError> {
        self.push_event(frame, ScheduledInputKind::Lid(closed))
    }

    /// Carrega um roteiro textual no formato frame/ação do Eidos.
    ///
    /// Formatos: `N press A+UP [hold]`, `N release A+UP`,
    /// `N touch X Y [hold]`, `N untouch`, `N lid open|closed`.
    /// A carga é atômica: uma linha inválida não altera eventos existentes.
    pub fn load_script(&mut self, source: &str) -> Result<(), InputScriptParseError> {
        let mut parsed = Vec::new();
        for (line_index, raw_line) in source.lines().enumerate() {
            let line_number = line_index + 1;
            let line = raw_line.split('#').next().unwrap_or_default().trim();
            if line.is_empty() {
                continue;
            }
            let words: Vec<&str> = line.split_whitespace().collect();
            let fail = |message: &str| InputScriptParseError {
                line: line_number,
                message: message.to_owned(),
            };
            let frame = words[0]
                .parse::<u64>()
                .map_err(|_| fail("esperado número de frame decimal"))?;
            let action = *words.get(1).ok_or_else(|| fail("ação ausente"))?;
            match action.to_ascii_lowercase().as_str() {
                "press" => {
                    if !(3..=4).contains(&words.len()) {
                        return Err(fail("uso: frame press A+UP [hold]"));
                    }
                    let buttons =
                        parse_button_names(words[2]).ok_or_else(|| fail("botão inválido"))?;
                    let hold = parse_optional_hold(&words, 3).map_err(&fail)?;
                    let release = if hold != 0 {
                        Some(
                            frame
                                .checked_add(hold)
                                .ok_or_else(|| fail("frame de soltura excede u64"))?,
                        )
                    } else {
                        None
                    };
                    parsed.push((frame, ScheduledInputKind::Press(buttons)));
                    if let Some(release_frame) = release {
                        parsed.push((release_frame, ScheduledInputKind::Release(buttons)));
                    }
                }
                "release" => {
                    if words.len() != 3 {
                        return Err(fail("uso: frame release A+UP"));
                    }
                    let buttons =
                        parse_button_names(words[2]).ok_or_else(|| fail("botão inválido"))?;
                    parsed.push((frame, ScheduledInputKind::Release(buttons)));
                }
                "touch" => {
                    if !(4..=5).contains(&words.len()) {
                        return Err(fail("uso: frame touch X Y [hold]"));
                    }
                    let x = words[2].parse::<u16>().map_err(|_| fail("X inválido"))?;
                    let y = words[3].parse::<u16>().map_err(|_| fail("Y inválido"))?;
                    let point =
                        DsTouchPoint::new(x, y).map_err(|_| fail("toque fora da tela 256x192"))?;
                    let hold = parse_optional_hold(&words, 4).map_err(&fail)?;
                    let release = if hold != 0 {
                        Some(
                            frame
                                .checked_add(hold)
                                .ok_or_else(|| fail("frame de soltura excede u64"))?,
                        )
                    } else {
                        None
                    };
                    parsed.push((frame, ScheduledInputKind::Touch(point)));
                    if let Some(release_frame) = release {
                        parsed.push((release_frame, ScheduledInputKind::Untouch));
                    }
                }
                "untouch" => {
                    if words.len() != 2 {
                        return Err(fail("uso: frame untouch"));
                    }
                    parsed.push((frame, ScheduledInputKind::Untouch));
                }
                "lid" => {
                    if words.len() != 3 {
                        return Err(fail("uso: frame lid open|closed"));
                    }
                    let closed = match words[2].to_ascii_lowercase().as_str() {
                        "open" => false,
                        "closed" => true,
                        _ => return Err(fail("tampa deve ser open ou closed")),
                    };
                    parsed.push((frame, ScheduledInputKind::Lid(closed)));
                }
                _ => {
                    return Err(fail(
                        "ação desconhecida (press, release, touch, untouch, lid)",
                    ));
                }
            }
        }

        let additional = u64::try_from(parsed.len()).map_err(|_| InputScriptParseError {
            line: 0,
            message: "muitos eventos".to_owned(),
        })?;
        self.next_sequence
            .checked_add(additional)
            .ok_or_else(|| InputScriptParseError {
                line: 0,
                message: "sequência de eventos esgotada".to_owned(),
            })?;
        for (frame, kind) in parsed {
            self.push_event(frame, kind)
                .map_err(|error| InputScriptParseError {
                    line: 0,
                    message: error.to_string(),
                })?;
        }
        Ok(())
    }

    /// Remove eventos futuros e libera estado mantido pelo script.
    pub fn clear_script(&mut self) {
        self.events.clear();
        self.script_buttons = 0;
        self.script_touch = None;
        self.script_lid_closed = false;
    }

    /// Quantidade de eventos que ainda aguardam aplicação.
    #[must_use]
    pub fn pending_event_count(&self) -> usize {
        self.events.len()
    }

    /// Solicita que o jogo veja botões pressionados por N frames.
    ///
    /// Pressões simultâneas do mesmo botão duram até o prazo mais longo.
    pub fn inject(&mut self, buttons: u16, frames: u32) -> Result<(), InputRouterError> {
        validate_game_buttons(buttons)?;
        if frames == 0 {
            return Ok(());
        }
        if frames > self.maximum_injection_frames {
            return Err(InputRouterError::InjectionTooLong {
                requested: frames,
                maximum: self.maximum_injection_frames,
            });
        }
        for (bit, remaining) in self
            .injected_frames
            .iter_mut()
            .enumerate()
            .take(GAME_BUTTON_COUNT)
        {
            if buttons & (1 << bit) != 0 {
                *remaining = (*remaining).max(frames);
            }
        }
        Ok(())
    }

    /// Libera todas as injeções ativas.
    pub fn clear_injections(&mut self) {
        self.injected_frames = [0; GAME_BUTTON_COUNT];
    }

    /// Altera o limite de injeção sem ultrapassar o máximo do port.
    pub fn set_maximum_injection_frames(&mut self, frames: u32) {
        self.maximum_injection_frames = frames.min(INPUT_INJECT_MAX_FRAMES);
    }

    /// Máscara dos botões que estão sendo injetados neste instante.
    #[must_use]
    pub fn injected_buttons(&self) -> u16 {
        self.injected_frames
            .iter()
            .enumerate()
            .fold(0, |mask, (bit, frames)| {
                if *frames != 0 {
                    mask | (1 << bit)
                } else {
                    mask
                }
            })
    }

    /// Aplica eventos vencidos e mescla as fontes exatamente uma vez por frame.
    pub fn publish_frame(&mut self, frame: u64) -> Result<DsInputState, InputRouterError> {
        if let Some(previous) = self.last_frame {
            if frame == previous {
                return Ok(self.current);
            }
            if frame < previous {
                return Err(InputRouterError::FrameWentBackwards {
                    previous,
                    requested: frame,
                });
            }
        }

        while self
            .events
            .first()
            .is_some_and(|event| event.frame <= frame)
        {
            let event = self.events.remove(0);
            match event.kind {
                ScheduledInputKind::Press(buttons) => self.script_buttons |= buttons,
                ScheduledInputKind::Release(buttons) => self.script_buttons &= !buttons,
                ScheduledInputKind::Touch(point) => self.script_touch = Some(point),
                ScheduledInputKind::Untouch => self.script_touch = None,
                ScheduledInputKind::Lid(closed) => self.script_lid_closed = closed,
            }
        }

        let injected = self.injected_buttons();
        let buttons = (((self.host.buttons | self.script_buttons) & !self.host_mask) | injected)
            & DS_KEY_VALID_MASK;
        let touch = self.script_touch.or(self.host.touch);
        let lid_closed = self.host.lid_closed || self.script_lid_closed;
        self.current = DsInputState {
            buttons,
            touch,
            lid_closed,
        };

        for frames in &mut self.injected_frames {
            *frames = frames.saturating_sub(1);
        }
        self.last_frame = Some(frame);
        Ok(self.current)
    }

    /// Último estado mesclado publicado ao dispositivo DS.
    #[must_use]
    pub const fn current_state(&self) -> DsInputState {
        self.current
    }

    fn push_event(&mut self, frame: u64, kind: ScheduledInputKind) -> Result<(), InputRouterError> {
        let sequence = self.next_sequence;
        self.next_sequence = self
            .next_sequence
            .checked_add(1)
            .ok_or(InputRouterError::EventSequenceExhausted)?;
        let event = ScheduledInputEvent {
            frame,
            sequence,
            kind,
        };
        let position = self
            .events
            .partition_point(|existing| (existing.frame, existing.sequence) <= (frame, sequence));
        self.events.insert(position, event);
        Ok(())
    }
}

/// Handle clonável do roteador, compartilhado entre runtime e adaptador host.
#[derive(Debug, Clone)]
pub struct InputRouterHandle {
    inner: Arc<Mutex<InputRouter>>,
}

impl Default for InputRouterHandle {
    fn default() -> Self {
        Self::new()
    }
}

impl InputRouterHandle {
    /// Cria um roteador compartilhado ainda não instalado em um runtime.
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(InputRouter::new())),
        }
    }

    /// Atualiza a entrada física do host.
    pub fn set_host_state(&self, state: DsInputState) -> Result<(), InputRouterError> {
        self.lock().set_host_state(state)
    }

    /// Agenda uma pressão de script.
    pub fn schedule_press(
        &self,
        frame: u64,
        buttons: u16,
        hold: u64,
    ) -> Result<(), InputRouterError> {
        self.lock().schedule_press(frame, buttons, hold)
    }

    /// Agenda o stylus de script.
    pub fn schedule_touch(
        &self,
        frame: u64,
        x: u16,
        y: u16,
        hold: u64,
    ) -> Result<(), InputRouterError> {
        self.lock().schedule_touch(frame, x, y, hold)
    }

    /// Agenda uma alteração da tampa.
    pub fn schedule_lid(&self, frame: u64, closed: bool) -> Result<(), InputRouterError> {
        self.lock().schedule_lid(frame, closed)
    }

    /// Configura quais botões host/script são consumidos por uma interface.
    pub fn set_host_mask(&self, mask: u16) -> Result<(), InputRouterError> {
        self.lock().set_host_mask(mask)
    }

    /// Carrega um roteiro textual de forma atômica.
    pub fn load_script(&self, source: &str) -> Result<(), InputScriptParseError> {
        self.lock().load_script(source)
    }

    /// Libera os eventos e estados mantidos pelo script.
    pub fn clear_script(&self) {
        self.lock().clear_script();
    }

    /// Libera todas as injeções ativas.
    pub fn clear_injections(&self) {
        self.lock().clear_injections();
    }

    /// Agenda a soltura de botões.
    pub fn schedule_release(&self, frame: u64, buttons: u16) -> Result<(), InputRouterError> {
        self.lock().schedule_release(frame, buttons)
    }

    /// Agenda o levantamento do stylus.
    pub fn schedule_untouch(&self, frame: u64) -> Result<(), InputRouterError> {
        self.lock().schedule_untouch(frame)
    }

    /// Injeta botões por uma quantidade limitada de frames.
    pub fn inject(&self, buttons: u16, frames: u32) -> Result<(), InputRouterError> {
        self.lock().inject(buttons, frames)
    }

    /// Publica a entrada mesclada no limite do frame.
    pub fn publish_frame(&self, frame: u64) -> Result<DsInputState, InputRouterError> {
        self.lock().publish_frame(frame)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, InputRouter> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn parse_optional_hold(words: &[&str], index: usize) -> Result<u64, &'static str> {
    match words.get(index) {
        Some(value) => value.parse::<u64>().map_err(|_| "duração inválida"),
        None => Ok(0),
    }
}

fn parse_button_names(names: &str) -> Option<u16> {
    let mut buttons = 0_u16;
    for name in names.split('+') {
        let bit = match name.to_ascii_uppercase().as_str() {
            "A" => DS_KEY_A,
            "B" => DS_KEY_B,
            "SELECT" => DS_KEY_SELECT,
            "START" => DS_KEY_START,
            "RIGHT" => DS_KEY_RIGHT,
            "LEFT" => DS_KEY_LEFT,
            "UP" => DS_KEY_UP,
            "DOWN" => DS_KEY_DOWN,
            "R" => DS_KEY_R,
            "L" => DS_KEY_L,
            "X" => DS_KEY_X,
            "Y" => DS_KEY_Y,
            "DEBUG" => DS_KEY_DEBUG,
            _ => return None,
        };
        if buttons & bit != 0 {
            return None;
        }
        buttons |= bit;
    }
    (buttons != 0).then_some(buttons)
}

fn validate_state(state: DsInputState) -> Result<(), InputRouterError> {
    if state.buttons & !DS_KEY_VALID_MASK != 0 {
        return Err(InputRouterError::InvalidButtons(
            state.buttons & !DS_KEY_VALID_MASK,
        ));
    }
    if let Some(point) = state.touch {
        DsTouchPoint::new(point.x, point.y).map_err(InputRouterError::from)?;
    }
    Ok(())
}

fn validate_buttons(buttons: u16, allow_empty: bool) -> Result<(), InputRouterError> {
    if (!allow_empty && buttons == 0) || buttons & !DS_KEY_VALID_MASK != 0 {
        return Err(InputRouterError::InvalidButtons(buttons));
    }
    Ok(())
}

fn validate_game_buttons(buttons: u16) -> Result<(), InputRouterError> {
    if buttons == 0 || buttons & !GAME_BUTTON_MASK != 0 {
        return Err(InputRouterError::InvalidButtons(buttons));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{InputRouter, InputRouterError};
    use arkeon_ds_services::{DS_KEY_A, DS_KEY_B, DS_KEY_DEBUG, DsInputState, DsTouchPoint};

    #[test]
    fn merges_host_script_and_injection_without_losing_player_input() {
        let mut router = InputRouter::new();
        router
            .set_host_state(DsInputState {
                buttons: DS_KEY_A,
                ..DsInputState::released()
            })
            .unwrap();
        router.schedule_press(0, DS_KEY_B, 0).unwrap();
        router.inject(DS_KEY_A, 2).unwrap();

        let state = router.publish_frame(0).unwrap();
        assert_eq!(state.buttons, DS_KEY_A | DS_KEY_B);
        assert_eq!(router.injected_buttons(), DS_KEY_A);
        assert_eq!(router.publish_frame(0).unwrap(), state);
        assert_eq!(router.injected_buttons(), DS_KEY_A);
        assert_eq!(
            router.publish_frame(1).unwrap().buttons,
            DS_KEY_A | DS_KEY_B
        );
        assert_eq!(router.injected_buttons(), 0);
    }

    #[test]
    fn script_touch_overrides_host_and_lid_is_merged() {
        let mut router = InputRouter::new();
        router
            .set_host_state(DsInputState {
                touch: Some(DsTouchPoint::new(10, 20).unwrap()),
                lid_closed: true,
                ..DsInputState::released()
            })
            .unwrap();
        router.schedule_touch(4, 100, 80, 1).unwrap();
        assert_eq!(
            router.publish_frame(4).unwrap().touch,
            Some(DsTouchPoint::new(100, 80).unwrap())
        );
        assert_eq!(
            router.publish_frame(5).unwrap().touch,
            Some(DsTouchPoint::new(10, 20).unwrap())
        );
        assert!(router.current_state().lid_closed);
    }

    #[test]
    fn host_mask_hides_host_and_script_but_not_injection() {
        let mut router = InputRouter::new();
        router
            .set_host_state(DsInputState {
                buttons: DS_KEY_A,
                ..DsInputState::released()
            })
            .unwrap();
        router.schedule_press(0, DS_KEY_B, 0).unwrap();
        router.set_host_mask(DS_KEY_A | DS_KEY_B).unwrap();
        router.inject(DS_KEY_A, 1).unwrap();
        assert_eq!(router.publish_frame(0).unwrap().buttons, DS_KEY_A);
        assert_eq!(router.player_buttons(), DS_KEY_A | DS_KEY_B);
    }

    #[test]
    fn events_apply_in_insertion_order_and_late_events_apply_next_frame() {
        let mut router = InputRouter::new();
        router.schedule_press(8, DS_KEY_A, 0).unwrap();
        router.schedule_release(8, DS_KEY_A).unwrap();
        router.publish_frame(9).unwrap();
        assert_eq!(router.current_state().buttons & DS_KEY_A, 0);
        router.schedule_press(3, DS_KEY_B, 0).unwrap();
        assert_eq!(
            router.publish_frame(10).unwrap().buttons & DS_KEY_B,
            DS_KEY_B
        );
    }

    #[test]
    fn text_script_load_is_atomic_and_supports_eidos_event_forms() {
        let mut router = InputRouter::new();
        router
            .load_script("# deterministic input\n0 press A+UP 2\n3 touch 128 96 2\n7 lid closed")
            .unwrap();
        assert_eq!(router.pending_event_count(), 5);
        assert_eq!(
            router.publish_frame(0).unwrap().buttons,
            DS_KEY_A | arkeon_ds_services::DS_KEY_UP
        );
        assert_eq!(router.publish_frame(2).unwrap().buttons, 0);
        assert_eq!(
            router.publish_frame(3).unwrap().touch,
            Some(DsTouchPoint::new(128, 96).unwrap())
        );
        assert_eq!(router.publish_frame(5).unwrap().touch, None);
        assert!(router.publish_frame(7).unwrap().lid_closed);

        let pending = router.pending_event_count();
        assert!(router.load_script("8 press A\n9 touch 256 0").is_err());
        assert_eq!(router.pending_event_count(), pending);
    }

    #[test]
    fn rejects_debug_button_for_injection_and_long_press() {
        let mut router = InputRouter::new();
        assert_eq!(
            router.inject(DS_KEY_DEBUG, 1),
            Err(InputRouterError::InvalidButtons(DS_KEY_DEBUG))
        );
        assert!(matches!(
            router.inject(DS_KEY_A, 3_601),
            Err(InputRouterError::InjectionTooLong { .. })
        ));
    }

    #[test]
    fn repeated_frames_do_not_age_injections_and_time_cannot_go_backwards() {
        let mut router = InputRouter::new();
        router.inject(DS_KEY_A, 1).unwrap();
        router.publish_frame(12).unwrap();
        assert_eq!(router.injected_buttons(), 0);
        assert_eq!(router.publish_frame(12).unwrap().buttons, DS_KEY_A);
        assert_eq!(
            router.publish_frame(11),
            Err(InputRouterError::FrameWentBackwards {
                previous: 12,
                requested: 11
            })
        );
    }
}
