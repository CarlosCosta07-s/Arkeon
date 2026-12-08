//! Estado de entrada Nintendo DS por sessão host.
//!
//! Os botões são mantidos ativos em bits high neste serviço. Ao publicar um
//! frame, o dispositivo os converte para os sinais active-low dos registradores
//! Nitro e atualiza os espelhos compartilhados X/Y/DEBUG/tampa e stylus.

/// KEYINPUT visto pelo ARM9/ARM7: bits A..L, active-low.
pub const HW_KEYINPUT_REGISTER_ADDRESS: u32 = 0x0400_0130;
/// Espelho ARM7 dos botões X, Y, DEBUG e da tampa.
pub const HW_BUTTON_XY_BUFFER_ADDRESS: u32 = 0x02FF_FFA8;
/// Última amostra bruta da tela de toque, em dois halfwords.
pub const HW_TOUCHPANEL_BUFFER_ADDRESS: u32 = 0x02FF_FFAA;
/// Largura lógica da tela inferior, em pixels.
pub const DS_TOUCH_WIDTH: u16 = 256;
/// Altura lógica da tela inferior, em pixels.
pub const DS_TOUCH_HEIGHT: u16 = 192;

/// Botão A.
pub const DS_KEY_A: u16 = 0x0001;
/// Botão B.
pub const DS_KEY_B: u16 = 0x0002;
/// Botão Select.
pub const DS_KEY_SELECT: u16 = 0x0004;
/// Botão Start.
pub const DS_KEY_START: u16 = 0x0008;
/// Direita.
pub const DS_KEY_RIGHT: u16 = 0x0010;
/// Esquerda.
pub const DS_KEY_LEFT: u16 = 0x0020;
/// Cima.
pub const DS_KEY_UP: u16 = 0x0040;
/// Baixo.
pub const DS_KEY_DOWN: u16 = 0x0080;
/// Ombro R.
pub const DS_KEY_R: u16 = 0x0100;
/// Ombro L.
pub const DS_KEY_L: u16 = 0x0200;
/// Botão X.
pub const DS_KEY_X: u16 = 0x0400;
/// Botão Y.
pub const DS_KEY_Y: u16 = 0x0800;
/// Botão de depuração, separado dos doze botões de jogo.
pub const DS_KEY_DEBUG: u16 = 0x2000;
/// Máscara de todos os sinais de botão que o hardware expõe.
pub const DS_KEY_VALID_MASK: u16 = 0x2FFF;
/// Bits do registrador KEYINPUT.
pub const DS_KEY_KEYINPUT_MASK: u16 = 0x03FF;
/// Bits de X, Y e DEBUG publicados no espelho ARM7.
pub const DS_KEY_XY_MASK: u16 = 0x2C00;
/// Bit de tampa fechada no espelho ARM7.
pub const DS_KEY_FOLD_MASK: u16 = 0x8000;

/// Um ponto físico do stylus em pixels da tela inferior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DsTouchPoint {
    /// Coordenada horizontal, entre 0 e 255.
    pub x: u16,
    /// Coordenada vertical, entre 0 e 191.
    pub y: u16,
}

impl DsTouchPoint {
    /// Cria um ponto somente se estiver dentro da tela inferior.
    pub fn new(x: u16, y: u16) -> Result<Self, DsInputError> {
        if x >= DS_TOUCH_WIDTH || y >= DS_TOUCH_HEIGHT {
            return Err(DsInputError::TouchOutOfBounds { x, y });
        }
        Ok(Self { x, y })
    }
}

/// Entrada lógica fornecida pelo host antes da publicação de um frame.
///
/// buttons é active-high: um bit definido significa botão pressionado.
/// touch = None significa stylus levantado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DsInputState {
    /// Máscara de botões pressionados usando DS_KEY_*.
    pub buttons: u16,
    /// Posição do stylus, se estiver encostado.
    pub touch: Option<DsTouchPoint>,
    /// Estado da dobradiça: true significa tampa fechada.
    pub lid_closed: bool,
}

impl DsInputState {
    /// Entrada sem botões, stylus levantado e tampa aberta.
    #[must_use]
    pub const fn released() -> Self {
        Self {
            buttons: 0,
            touch: None,
            lid_closed: false,
        }
    }
}

/// Calibração de dois pontos usada para converter pixels host em leituras ADC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DsTouchCalibration {
    raw_x1: u16,
    raw_y1: u16,
    pixel_x1: u8,
    pixel_y1: u8,
    raw_x2: u16,
    raw_y2: u16,
    pixel_x2: u8,
    pixel_y2: u8,
}

impl DsTouchCalibration {
    /// Calibração padrão de referência, alinhada ao mapeamento do Eidos.
    ///
    /// Pontos: (640, 800) em (32, 32) e (3328, 3104) em (224, 160).
    #[must_use]
    pub const fn default_ds() -> Self {
        Self {
            raw_x1: 640,
            raw_y1: 800,
            pixel_x1: 32,
            pixel_y1: 32,
            raw_x2: 3328,
            raw_y2: 3104,
            pixel_x2: 224,
            pixel_y2: 160,
        }
    }

    /// Cria uma calibração verificando limites ADC e pontos não degenerados.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        raw_x1: u16,
        raw_y1: u16,
        pixel_x1: u8,
        pixel_y1: u8,
        raw_x2: u16,
        raw_y2: u16,
        pixel_x2: u8,
        pixel_y2: u8,
    ) -> Result<Self, DsInputError> {
        if raw_x1 > 0x0FFF
            || raw_y1 > 0x0FFF
            || raw_x2 > 0x0FFF
            || raw_y2 > 0x0FFF
            || pixel_x1 == pixel_x2
            || pixel_y1 == pixel_y2
            || u16::from(pixel_x1) >= DS_TOUCH_WIDTH
            || u16::from(pixel_x2) >= DS_TOUCH_WIDTH
            || u16::from(pixel_y1) >= DS_TOUCH_HEIGHT
            || u16::from(pixel_y2) >= DS_TOUCH_HEIGHT
        {
            return Err(DsInputError::InvalidCalibration);
        }
        Ok(Self {
            raw_x1,
            raw_y1,
            pixel_x1,
            pixel_y1,
            raw_x2,
            raw_y2,
            pixel_x2,
            pixel_y2,
        })
    }

    fn raw_for(&self, point: DsTouchPoint) -> (u16, u16) {
        (
            calibrated_axis(
                point.x,
                self.raw_x1,
                self.pixel_x1,
                self.raw_x2,
                self.pixel_x2,
            ),
            calibrated_axis(
                point.y,
                self.raw_y1,
                self.pixel_y1,
                self.raw_y2,
                self.pixel_y2,
            ),
        )
    }
}

impl Default for DsTouchCalibration {
    fn default() -> Self {
        Self::default_ds()
    }
}

/// Erro ao configurar a origem ou a calibração de entrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DsInputError {
    /// Máscara contém bits que não correspondem a botões DS.
    UnsupportedButtonBits(u16),
    /// Stylus está fora da área lógica da tela inferior.
    TouchOutOfBounds {
        /// Coordenada X solicitada.
        x: u16,
        /// Coordenada Y solicitada.
        y: u16,
    },
    /// Os pontos ADC/pixel não formam uma calibração válida.
    InvalidCalibration,
}

impl std::fmt::Display for DsInputError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedButtonBits(bits) => {
                write!(formatter, "unsupported DS input button bits {bits:#06x}")
            }
            Self::TouchOutOfBounds { x, y } => {
                write!(formatter, "touch point ({x}, {y}) is outside 256x192")
            }
            Self::InvalidCalibration => formatter.write_str("invalid DS touch calibration"),
        }
    }
}

impl std::error::Error for DsInputError {}

/// Sinais de hardware publicados no último limite de frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DsInputSnapshot {
    /// Índice do frame publicado, começando em zero.
    pub frame_number: u64,
    /// Conteúdo active-low do registrador KEYINPUT.
    pub keyinput: u16,
    /// Conteúdo active-low do espelho ARM7 X/Y/DEBUG e bit de tampa.
    pub button_xy: u16,
    /// Palavra ADC: X[11:0], Y[23:12], touch[24], validade[26:25].
    pub touch_sample: u32,
}

impl DsInputSnapshot {
    /// Serializa os seis bytes que o DS expõe em 0x02FFFFA8..0x02FFFFAE.
    #[must_use]
    pub const fn shared_buffer_bytes(self) -> [u8; 6] {
        let xy = self.button_xy.to_le_bytes();
        let touch = self.touch_sample.to_le_bytes();
        [xy[0], xy[1], touch[0], touch[1], touch[2], touch[3]]
    }
}

impl Default for DsInputSnapshot {
    fn default() -> Self {
        Self {
            frame_number: 0,
            keyinput: DS_KEY_KEYINPUT_MASK,
            button_xy: DS_KEY_XY_MASK,
            touch_sample: 0,
        }
    }
}

/// Dispositivo lógico de entrada, sem dependência de SDL ou de uma plataforma.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DsInputDevice {
    pending: DsInputState,
    calibration: DsTouchCalibration,
    published: DsInputSnapshot,
    next_frame: u64,
    has_published_frame: bool,
}

impl Default for DsInputDevice {
    fn default() -> Self {
        Self::new()
    }
}

impl DsInputDevice {
    /// Cria um dispositivo com todos os controles liberados.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            pending: DsInputState::released(),
            calibration: DsTouchCalibration::default_ds(),
            published: DsInputSnapshot {
                frame_number: 0,
                keyinput: DS_KEY_KEYINPUT_MASK,
                button_xy: DS_KEY_XY_MASK,
                touch_sample: 0,
            },
            next_frame: 0,
            has_published_frame: false,
        }
    }

    /// Substitui somente o ponto do stylus, preservando botões e estado da tampa.
    ///
    /// A amostra ADC é publicada separadamente pelo Touch Panel/ARM7 no ciclo normal.
    pub fn set_touch_point(&mut self, point: Option<DsTouchPoint>) -> Result<(), DsInputError> {
        if let Some(point) = point {
            DsTouchPoint::new(point.x, point.y)?;
        }
        self.pending.touch = point;
        Ok(())
    }

    /// Substitui a entrada host pendente; ela só aparece no próximo frame.
    pub fn set_state(&mut self, state: DsInputState) -> Result<(), DsInputError> {
        let unsupported = state.buttons & !DS_KEY_VALID_MASK;
        if unsupported != 0 {
            return Err(DsInputError::UnsupportedButtonBits(unsupported));
        }
        if let Some(point) = state.touch {
            DsTouchPoint::new(point.x, point.y)?;
        }
        self.pending = state;
        Ok(())
    }

    /// Substitui a calibração usada nas próximas amostras do stylus.
    pub fn set_calibration(&mut self, calibration: DsTouchCalibration) -> Result<(), DsInputError> {
        let checked = DsTouchCalibration::new(
            calibration.raw_x1,
            calibration.raw_y1,
            calibration.pixel_x1,
            calibration.pixel_y1,
            calibration.raw_x2,
            calibration.raw_y2,
            calibration.pixel_x2,
            calibration.pixel_y2,
        )?;
        self.calibration = checked;
        Ok(())
    }

    /// Publica os sinais de entrada do próximo frame do dispositivo isolado.
    ///
    /// Este caminho auxilia testes do dispositivo sem um relógio externo.
    /// O runtime deve preferir publish_frame_at para compartilhar seu FrameClock.
    pub fn publish_frame(&mut self) -> DsInputSnapshot {
        self.publish_frame_at(self.next_frame)
    }

    /// Publica os sinais usando o número de frame fornecido pelo runtime.
    ///
    /// Repetir o mesmo número é idempotente: os vários caminhos de VBlank do
    /// runtime não duplicam uma publicação já feita antes da lógica do frame.
    pub fn publish_frame_at(&mut self, frame_number: u64) -> DsInputSnapshot {
        if self.has_published_frame && self.published.frame_number == frame_number {
            return self.published;
        }

        let buttons = self.pending.buttons;
        let keyinput = (!buttons) & DS_KEY_KEYINPUT_MASK;
        let button_xy = ((!buttons) & DS_KEY_XY_MASK)
            | if self.pending.lid_closed {
                DS_KEY_FOLD_MASK
            } else {
                0
            };
        let touch_sample = self.published.touch_sample;

        self.published = DsInputSnapshot {
            frame_number,
            keyinput,
            button_xy,
            touch_sample,
        };
        self.next_frame = frame_number.saturating_add(1);
        self.has_published_frame = true;
        self.published
    }

    /// Realiza uma leitura ADC do stylus e atualiza o buffer compartilhado.
    ///
    /// O Touch Panel Nitro só altera HW_TOUCHPANEL_BUF após solicitação de
    /// amostragem ou uma amostra do modo automático.
    pub fn sample_touch(&mut self) -> u32 {
        let sample = match (self.pending.touch, self.pending.lid_closed) {
            (Some(point), false) => {
                let (raw_x, raw_y) = self.calibration.raw_for(point);
                u32::from(raw_x) | (u32::from(raw_y) << 12) | (1 << 24)
            }
            _ => 0,
        };
        self.published.touch_sample = sample;
        sample
    }

    /// Snapshot imutável do último frame publicado.
    #[must_use]
    pub const fn snapshot(&self) -> DsInputSnapshot {
        self.published
    }

    /// Estado de entrada host pendente, antes da próxima publicação.
    #[must_use]
    pub const fn pending_state(&self) -> DsInputState {
        self.pending
    }
}

fn calibrated_axis(pixel: u16, raw1: u16, pixel1: u8, raw2: u16, pixel2: u8) -> u16 {
    let numerator =
        (2 * (i64::from(pixel) - i64::from(pixel1)) + 1) * (i64::from(raw2) - i64::from(raw1));
    let mut denominator = 2 * (i64::from(pixel2) - i64::from(pixel1));
    let mut adjusted_numerator = numerator;
    if denominator < 0 {
        adjusted_numerator = -adjusted_numerator;
        denominator = -denominator;
    }

    let rounded = floor_div(2 * adjusted_numerator + denominator, 2 * denominator);
    (i64::from(raw1) + rounded).clamp(0, 0x0FFF) as u16
}

fn floor_div(numerator: i64, denominator: i64) -> i64 {
    let quotient = numerator / denominator;
    if numerator % denominator != 0 && numerator < 0 {
        quotient - 1
    } else {
        quotient
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DS_KEY_A, DS_KEY_B, DS_KEY_DEBUG, DS_KEY_FOLD_MASK, DS_KEY_X, DS_KEY_XY_MASK,
        DsInputDevice, DsInputError, DsInputState, DsTouchPoint,
    };

    #[test]
    fn default_state_publishes_all_buttons_released_and_no_touch() {
        let device = DsInputDevice::new();
        let snapshot = device.snapshot();

        assert_eq!(snapshot.keyinput, 0x03FF);
        assert_eq!(snapshot.button_xy, DS_KEY_XY_MASK);
        assert_eq!(snapshot.touch_sample, 0);
        assert_eq!(snapshot.frame_number, 0);
    }

    #[test]
    fn input_bits_are_published_active_low_and_lid_uses_bit_fifteen() {
        let mut device = DsInputDevice::new();
        device
            .set_state(DsInputState {
                buttons: DS_KEY_A | DS_KEY_X | DS_KEY_DEBUG,
                touch: None,
                lid_closed: true,
            })
            .unwrap();
        let snapshot = device.publish_frame();

        assert_eq!(snapshot.keyinput, 0x03FE);
        assert_eq!(snapshot.button_xy, 0x8000 | 0x0800);
        assert_eq!(snapshot.button_xy & DS_KEY_FOLD_MASK, DS_KEY_FOLD_MASK);
    }

    #[test]
    fn touch_sample_uses_the_ds_adc_layout_and_default_calibration() {
        let mut device = DsInputDevice::new();
        device
            .set_state(DsInputState {
                buttons: 0,
                touch: Some(DsTouchPoint::new(32, 32).unwrap()),
                lid_closed: false,
            })
            .unwrap();
        let frame_snapshot = device.publish_frame();
        assert_eq!(frame_snapshot.touch_sample, 0);

        let sample = device.sample_touch();
        assert_eq!(sample & 0x0FFF, 647);
        assert_eq!((sample >> 12) & 0x0FFF, 809);
        assert_eq!(sample & (1 << 24), 1 << 24);
        assert_eq!(sample & (0b11 << 25), 0);
        assert_eq!(device.snapshot().touch_sample, sample);
    }

    #[test]
    fn invalid_host_masks_and_touch_coordinates_are_rejected() {
        let mut device = DsInputDevice::new();
        assert_eq!(
            device.set_state(DsInputState {
                buttons: 0x1000,
                ..DsInputState::released()
            }),
            Err(DsInputError::UnsupportedButtonBits(0x1000))
        );
        assert_eq!(
            DsTouchPoint::new(256, 0),
            Err(DsInputError::TouchOutOfBounds { x: 256, y: 0 })
        );
    }

    #[test]
    fn updating_touch_preserves_pending_buttons_and_lid_state() {
        let mut device = DsInputDevice::new();
        device
            .set_state(DsInputState {
                buttons: DS_KEY_A | DS_KEY_B,
                touch: None,
                lid_closed: true,
            })
            .unwrap();

        let touch = DsTouchPoint::new(128, 96).unwrap();
        device.set_touch_point(Some(touch)).unwrap();
        let pending = device.pending_state();
        assert_eq!(pending.buttons, DS_KEY_A | DS_KEY_B);
        assert!(pending.lid_closed);
        assert_eq!(pending.touch, Some(touch));

        device.set_touch_point(None).unwrap();
        let released = device.pending_state();
        assert_eq!(released.buttons, DS_KEY_A | DS_KEY_B);
        assert!(released.lid_closed);
        assert_eq!(released.touch, None);
    }

    #[test]
    fn closed_lid_suppresses_a_stylus_sample() {
        let mut device = DsInputDevice::new();
        device
            .set_state(DsInputState {
                buttons: 0,
                touch: Some(DsTouchPoint::new(100, 70).unwrap()),
                lid_closed: true,
            })
            .unwrap();
        let snapshot = device.publish_frame();
        assert_eq!(snapshot.touch_sample, 0);
        assert_eq!(device.sample_touch(), 0);
    }

    #[test]
    fn runtime_frame_publication_is_idempotent_for_the_same_frame_number() {
        let mut device = DsInputDevice::new();
        device
            .set_state(DsInputState {
                buttons: DS_KEY_A,
                ..DsInputState::released()
            })
            .unwrap();

        let first = device.publish_frame_at(41);
        assert_eq!(first.frame_number, 41);
        assert_eq!(first.keyinput, 0x03FE);

        device
            .set_state(DsInputState {
                buttons: DS_KEY_B,
                ..DsInputState::released()
            })
            .unwrap();
        assert_eq!(device.publish_frame_at(41), first);

        let next = device.publish_frame_at(42);
        assert_eq!(next.frame_number, 42);
        assert_eq!(next.keyinput, 0x03FD);
    }
}
