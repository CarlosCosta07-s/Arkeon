//! Responder ARM7 do Touch Panel (PXI tag 6).

use crate::input::DsInputDevice;

/// Tag PXI do Touch Panel.
pub const TOUCH_PANEL_PXI_FIFO_TAG: u8 = 6;
/// Bit FIRST do pacote SPI/PXI.
pub const TOUCH_PANEL_PACKET_FIRST: u32 = 0x0200_0000;
/// Bit LAST do pacote SPI/PXI.
pub const TOUCH_PANEL_PACKET_LAST: u32 = 0x0100_0000;
/// Máximo de palavras de um pacote SPI contínuo.
pub const TOUCH_PANEL_PACKET_CAPACITY: usize = 16;
/// Frequência máxima de amostragem automática por frame.
pub const TOUCH_PANEL_MAX_SAMPLES_PER_FRAME: u8 = 4;
/// Número de linhas do LCD DS usado para validar vCount.
pub const TOUCH_PANEL_LCD_LINES: u16 = 263;
/// Comando Nitro TP_SAMPLING.
pub const TOUCH_PANEL_COMMAND_SAMPLING: u8 = 0;
/// Comando Nitro TP_AUTO_ON.
pub const TOUCH_PANEL_COMMAND_AUTO_ON: u8 = 1;
/// Comando Nitro TP_AUTO_OFF.
pub const TOUCH_PANEL_COMMAND_AUTO_OFF: u8 = 2;
/// Comando Nitro TP_SETUP_STABILITY.
pub const TOUCH_PANEL_COMMAND_SETUP_STABILITY: u8 = 3;
/// Comando de notificação automática TP_AUTO_SAMPLING.
pub const TOUCH_PANEL_COMMAND_AUTO_SAMPLING: u8 = 0x10;
/// Resultado SPI/PXI: sucesso.
pub const TOUCH_PANEL_RESULT_SUCCESS: u8 = 0;
/// Resultado SPI/PXI: comando desconhecido.
pub const TOUCH_PANEL_RESULT_INVALID_COMMAND: u8 = 1;
/// Resultado SPI/PXI: parâmetro inválido.
pub const TOUCH_PANEL_RESULT_INVALID_PARAMETER: u8 = 2;
/// Resultado SPI/PXI: estado ilegal.
pub const TOUCH_PANEL_RESULT_ILLEGAL_STATUS: u8 = 3;
/// Resultado SPI/PXI: dispositivo ocupado/exclusivo.
pub const TOUCH_PANEL_RESULT_EXCLUSIVE: u8 = 4;

/// Estado atual do Touch Panel ARM7.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TouchPanelState {
    /// Informa se a amostragem automática está ativa.
    pub auto_sampling: bool,
    /// Quantidade de amostras automáticas por frame.
    pub frequency: u8,
    /// Linha inicial solicitada pelo jogo.
    pub vcount: u16,
    /// Faixa de estabilidade configurada pelo SDK.
    pub stability: u8,
    /// Último comando completo recebido.
    pub last_command: Option<u8>,
}

impl Default for TouchPanelState {
    fn default() -> Self {
        Self {
            auto_sampling: false,
            frequency: 0,
            vcount: 0,
            stability: 20,
            last_command: None,
        }
    }
}

/// Responder Touch Panel independente de plataforma.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TouchPanelArm7Device {
    packet: [u16; TOUCH_PANEL_PACKET_CAPACITY],
    next_index: usize,
    packet_open: bool,
    state: TouchPanelState,
    last_auto_frame: Option<u64>,
}

impl Default for TouchPanelArm7Device {
    fn default() -> Self {
        Self::new()
    }
}

impl TouchPanelArm7Device {
    /// Cria um Touch Panel pronto, com estabilidade padrão Nitro igual a 20.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            packet: [0; TOUCH_PANEL_PACKET_CAPACITY],
            next_index: 0,
            packet_open: false,
            state: TouchPanelState {
                auto_sampling: false,
                frequency: 0,
                vcount: 0,
                stability: 20,
                last_command: None,
            },
            last_auto_frame: None,
        }
    }

    /// Estado público do responder para diagnóstico e testes.
    #[must_use]
    pub const fn state(&self) -> TouchPanelState {
        self.state
    }

    /// Consome uma palavra PXI e retorna uma resposta completa quando houver.
    ///
    /// FIRST reinicia o pacote; continuations precisam apresentar índices
    /// consecutivos. Mensagens incompletas ou fora de ordem são descartadas.
    pub fn process_word(&mut self, data: u32, input: &mut DsInputDevice) -> Option<u32> {
        if data & TOUCH_PANEL_PACKET_FIRST != 0 {
            self.packet = [0; TOUCH_PANEL_PACKET_CAPACITY];
            self.next_index = 0;
            self.packet_open = true;
        }

        if !self.packet_open {
            return None;
        }

        let index = ((data & 0x000F_0000) >> 16) as usize;
        if index != self.next_index || index >= TOUCH_PANEL_PACKET_CAPACITY {
            self.packet_open = false;
            self.next_index = 0;
            return None;
        }

        self.packet[index] = (data & 0xFFFF) as u16;
        self.next_index += 1;
        if data & TOUCH_PANEL_PACKET_LAST == 0 {
            return None;
        }

        self.packet_open = false;
        let word_count = self.next_index;
        self.next_index = 0;
        let first = self.packet[0];
        let command = ((first & 0xFF00) >> 8) as u8;
        let parameter = (first & 0x00FF) as u8;
        self.state.last_command = Some(command);

        let result = match command {
            TOUCH_PANEL_COMMAND_SAMPLING => {
                if word_count != 1 {
                    TOUCH_PANEL_RESULT_INVALID_PARAMETER
                } else {
                    input.sample_touch();
                    TOUCH_PANEL_RESULT_SUCCESS
                }
            }
            TOUCH_PANEL_COMMAND_AUTO_ON => {
                if self.state.auto_sampling {
                    TOUCH_PANEL_RESULT_ILLEGAL_STATUS
                } else if word_count != 2
                    || parameter == 0
                    || parameter > TOUCH_PANEL_MAX_SAMPLES_PER_FRAME
                    || self.packet[1] >= TOUCH_PANEL_LCD_LINES
                {
                    TOUCH_PANEL_RESULT_INVALID_PARAMETER
                } else {
                    self.state.frequency = parameter;
                    self.state.vcount = self.packet[1];
                    self.state.auto_sampling = true;
                    TOUCH_PANEL_RESULT_SUCCESS
                }
            }
            TOUCH_PANEL_COMMAND_AUTO_OFF => {
                if self.state.auto_sampling {
                    self.state.auto_sampling = false;
                    self.state.frequency = 0;
                    TOUCH_PANEL_RESULT_SUCCESS
                } else {
                    TOUCH_PANEL_RESULT_ILLEGAL_STATUS
                }
            }
            TOUCH_PANEL_COMMAND_SETUP_STABILITY => {
                if word_count != 1 || parameter == 0 {
                    TOUCH_PANEL_RESULT_INVALID_PARAMETER
                } else {
                    self.state.stability = parameter;
                    TOUCH_PANEL_RESULT_SUCCESS
                }
            }
            _ => TOUCH_PANEL_RESULT_INVALID_COMMAND,
        };

        Some(response_word(command, result))
    }

    /// Realiza até quatro amostras automáticas no frame especificado.
    ///
    /// Repetir o mesmo identificador de frame não gera novas amostras. O buffer
    /// é atualizado mesmo se a FIFO ARM9 estiver cheia; o transporte descarta
    /// apenas as notificações que não conseguiu enfileirar.
    pub fn advance_frame(&mut self, frame_number: u64, input: &mut DsInputDevice) -> Vec<u32> {
        if !self.state.auto_sampling || self.last_auto_frame == Some(frame_number) {
            return Vec::new();
        }

        self.last_auto_frame = Some(frame_number);
        let mut notifications = Vec::with_capacity(usize::from(self.state.frequency));
        for index in 0..self.state.frequency {
            input.sample_touch();
            notifications.push(response_word(
                TOUCH_PANEL_COMMAND_AUTO_SAMPLING,
                index,
            ));
        }
        notifications
    }
}

const fn response_word(command: u8, result: u8) -> u32 {
    TOUCH_PANEL_PACKET_FIRST
        | TOUCH_PANEL_PACKET_LAST
        | ((command as u32) << 8)
        | (result as u32)
}

#[cfg(test)]
mod tests {
    use super::{
        TOUCH_PANEL_COMMAND_AUTO_OFF, TOUCH_PANEL_COMMAND_AUTO_ON,
        TOUCH_PANEL_COMMAND_AUTO_SAMPLING, TOUCH_PANEL_COMMAND_SAMPLING,
        TOUCH_PANEL_COMMAND_SETUP_STABILITY, TOUCH_PANEL_LCD_LINES,
        TOUCH_PANEL_PACKET_FIRST, TOUCH_PANEL_PACKET_LAST,
        TOUCH_PANEL_RESULT_ILLEGAL_STATUS, TOUCH_PANEL_RESULT_INVALID_COMMAND,
        TOUCH_PANEL_RESULT_INVALID_PARAMETER, TOUCH_PANEL_RESULT_SUCCESS,
        TouchPanelArm7Device,
    };
    use crate::input::{DsInputDevice, DsInputState, DsTouchPoint};

    #[test]
    fn single_sampling_updates_adc_buffer_only_when_requested() {
        let mut input = DsInputDevice::new();
        input
            .set_state(DsInputState {
                touch: Some(DsTouchPoint::new(32, 32).unwrap()),
                ..DsInputState::released()
            })
            .unwrap();
        input.publish_frame_at(1);
        assert_eq!(input.snapshot().touch_sample, 0);

        let mut tp = TouchPanelArm7Device::new();
        assert_eq!(
            tp.process_word(TOUCH_PANEL_PACKET_FIRST | TOUCH_PANEL_PACKET_LAST, &mut input),
            Some(0x0300_0000)
        );
        assert_eq!(input.snapshot().touch_sample, 0x0132_9287);
        assert_eq!(tp.state().last_command, Some(TOUCH_PANEL_COMMAND_SAMPLING));
    }

    #[test]
    fn auto_sampling_requires_two_ordered_words_and_samples_once_per_frame() {
        let mut input = DsInputDevice::new();
        input
            .set_state(DsInputState {
                touch: Some(DsTouchPoint::new(100, 70).unwrap()),
                ..DsInputState::released()
            })
            .unwrap();
        let mut tp = TouchPanelArm7Device::new();

        assert_eq!(
            tp.process_word(TOUCH_PANEL_PACKET_FIRST | 0x0000_0102, &mut input),
            None
        );
        assert_eq!(
            tp.process_word(TOUCH_PANEL_PACKET_LAST | 0x0001_0064, &mut input),
            Some(0x0300_0100)
        );
        assert!(tp.state().auto_sampling);
        assert_eq!(tp.state().frequency, 2);
        assert_eq!(tp.state().vcount, 100);

        assert_eq!(
            tp.advance_frame(7, &mut input),
            vec![0x0300_1000, 0x0300_1001]
        );
        let sampled = input.snapshot().touch_sample;
        assert_ne!(sampled, 0);
        assert!(tp.advance_frame(7, &mut input).is_empty());
        assert_eq!(input.snapshot().touch_sample, sampled);
        assert_eq!(
            tp.advance_frame(8, &mut input),
            vec![0x0300_1000, 0x0300_1001]
        );

        assert_eq!(
            tp.process_word(
                TOUCH_PANEL_PACKET_FIRST | TOUCH_PANEL_PACKET_LAST | 0x0000_0200,
                &mut input
            ),
            Some(0x0300_0200)
        );
        assert!(!tp.state().auto_sampling);
        assert!(tp.advance_frame(9, &mut input).is_empty());
    }

    #[test]
    fn invalid_touch_commands_return_nitro_result_codes() {
        let mut input = DsInputDevice::new();
        let mut tp = TouchPanelArm7Device::new();

        assert_eq!(
            tp.process_word(
                TOUCH_PANEL_PACKET_FIRST | TOUCH_PANEL_PACKET_LAST | 0x0000_0100,
                &mut input
            ),
            Some(0x0300_0100 | u32::from(TOUCH_PANEL_RESULT_INVALID_PARAMETER))
        );

        assert_eq!(
            tp.process_word(
                TOUCH_PANEL_PACKET_FIRST | 0x0000_0101,
                &mut input
            ),
            None
        );
        assert_eq!(
            tp.process_word(
                TOUCH_PANEL_PACKET_LAST | (1 << 16) | u32::from(TOUCH_PANEL_LCD_LINES),
                &mut input
            ),
            Some(0x0300_0100 | u32::from(TOUCH_PANEL_RESULT_INVALID_PARAMETER))
        );
        assert_eq!(
            tp.process_word(
                TOUCH_PANEL_PACKET_FIRST | TOUCH_PANEL_PACKET_LAST | 0x0000_0200,
                &mut input
            ),
            Some(0x0300_0200 | u32::from(TOUCH_PANEL_RESULT_ILLEGAL_STATUS))
        );
        assert_eq!(
            tp.process_word(
                TOUCH_PANEL_PACKET_FIRST | TOUCH_PANEL_PACKET_LAST | 0x0000_0400,
                &mut input
            ),
            Some(0x0300_0400 | u32::from(TOUCH_PANEL_RESULT_INVALID_COMMAND))
        );
        assert_eq!(
            tp.process_word(
                TOUCH_PANEL_PACKET_FIRST | TOUCH_PANEL_PACKET_LAST | 0x0000_0300,
                &mut input
            ),
            Some(0x0300_0300 | u32::from(TOUCH_PANEL_RESULT_INVALID_PARAMETER))
        );
        assert_eq!(
            tp.process_word(
                TOUCH_PANEL_PACKET_FIRST | TOUCH_PANEL_PACKET_LAST | 0x0000_0308,
                &mut input
            ),
            Some(0x0300_0300 | u32::from(TOUCH_PANEL_RESULT_SUCCESS))
        );
        assert_eq!(tp.state().stability, 8);
    }

    #[test]
    fn first_word_restarts_incomplete_packet_and_invalid_indices_are_dropped() {
        let mut input = DsInputDevice::new();
        let mut tp = TouchPanelArm7Device::new();
        assert_eq!(
            tp.process_word(TOUCH_PANEL_PACKET_FIRST | 0x0000_0102, &mut input),
            None
        );
        assert_eq!(
            tp.process_word(
                TOUCH_PANEL_PACKET_FIRST | TOUCH_PANEL_PACKET_LAST,
                &mut input
            ),
            Some(0x0300_0000)
        );
        assert_eq!(
            tp.process_word(
                TOUCH_PANEL_PACKET_FIRST | TOUCH_PANEL_PACKET_LAST | (2 << 16),
                &mut input
            ),
            None
        );
        assert_eq!(tp.state().last_command, Some(TOUCH_PANEL_COMMAND_SAMPLING));
    }
}
