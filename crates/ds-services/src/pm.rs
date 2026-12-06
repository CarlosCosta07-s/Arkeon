//! Modelo host do gerenciador de energia ARM7 acessado pelo PXI.
//!
//! Implementa o protocolo observado pelo SDK ARM9 e pelo Eidos: pacotes de até
//! quatro palavras delimitados pelos bits FIRST/LAST, utilitários de luz,
//! amplificador, LED, bateria e a transição cooperativa de suspensão/despertar.
//! Não controla hardware de energia do computador host.

/// Tag PXI do gerenciador de energia.
pub const PM_PXI_FIFO_TAG: u8 = 8;

const PM_PACKET_FIRST: u32 = 0x0200_0000;
const PM_PACKET_LAST: u32 = 0x0100_0000;
const PM_PACKET_CAPACITY: usize = 4;

/// Estado observável do PM, com os valores compatíveis com o modelo DS/Eidos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PmArm7State {
    /// Estado do amplificador de som (0 desligado, não zero ligado).
    pub amp: u16,
    /// Bit 3 = tela superior; bit 2 = tela inferior.
    pub backlight: u16,
    /// Código selecionado para o LED.
    pub led: u16,
    /// Padrão de LED solicitado pelo jogo.
    pub led_pattern: u16,
    /// Indica bateria baixa; false representa bateria carregada.
    pub battery_low: bool,
    /// Registra que o jogo solicitou desligamento do console.
    pub powered_off: bool,
}

impl Default for PmArm7State {
    fn default() -> Self {
        Self {
            amp: 0,
            backlight: 0x0C,
            led: 0,
            led_pattern: 0,
            battery_low: false,
            powered_off: false,
        }
    }
}

/// Respostas de um pacote PM; suspensão pode produzir duas palavras.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PmArm7Response {
    words: [u32; 2],
    count: usize,
}

impl PmArm7Response {
    const fn empty() -> Self {
        Self {
            words: [0; 2],
            count: 0,
        }
    }

    const fn one(command: u32, result: u32) -> Self {
        Self {
            words: [(command << 8) | (result & 0xFF), 0],
            count: 1,
        }
    }

    const fn sleep_start() -> Self {
        Self {
            words: [0x6200, 0x6300],
            count: 2,
        }
    }

    /// Palavras de resposta prontas para publicação na FIFO ARM7→ARM9.
    #[must_use]
    pub fn words(&self) -> &[u32] {
        &self.words[..self.count]
    }

    /// Quantidade de palavras de resposta.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.count
    }

    /// Informa se o pacote ainda não gerou resposta.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.count == 0
    }
}

/// Responder ARM7 do PM com montagem de pacotes e estado por sessão.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PmArm7Device {
    state: PmArm7State,
    packet: [u32; PM_PACKET_CAPACITY],
    packet_len: usize,
}

impl Default for PmArm7Device {
    fn default() -> Self {
        Self::new()
    }
}

impl PmArm7Device {
    /// Inicializa o modelo com ambas as telas ligadas.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            state: PmArm7State {
                amp: 0,
                backlight: 0x0C,
                led: 0,
                led_pattern: 0,
                battery_low: false,
                powered_off: false,
            },
            packet: [0; PM_PACKET_CAPACITY],
            packet_len: 0,
        }
    }

    /// Estado atual do PM, útil para o host e para testes de integração.
    #[must_use]
    pub const fn state(&self) -> PmArm7State {
        self.state
    }

    /// Consome uma palavra PXI; só executa o comando após o marcador LAST.
    ///
    /// O primeiro marcador limpa qualquer pacote parcial anterior. Palavras
    /// acima da capacidade Nitro são ignoradas, como no responder de referência.
    pub fn process_word(&mut self, data: u32) -> PmArm7Response {
        if data & PM_PACKET_FIRST != 0 {
            self.packet = [0; PM_PACKET_CAPACITY];
            self.packet_len = 0;
        }

        if self.packet_len < PM_PACKET_CAPACITY {
            self.packet[self.packet_len] = data;
            self.packet_len += 1;
        }

        if data & PM_PACKET_LAST == 0 {
            return PmArm7Response::empty();
        }

        let first = self.packet[0];
        let parameter = if self.packet_len > 1 {
            self.packet[1] & 0xFFFF
        } else {
            0
        };
        let command = (first >> 8) & 0x7F;
        self.packet = [0; PM_PACKET_CAPACITY];
        self.packet_len = 0;

        match command {
            0x60 => PmArm7Response::one(command, 0),
            0x61 => {
                let utility = first & 0xFF;
                let result = self.run_utility(utility, parameter);
                PmArm7Response::one(command, result)
            }
            0x62 => PmArm7Response::sleep_start(),
            _ => PmArm7Response::one(command, 0),
        }
    }

    fn run_utility(&mut self, number: u32, parameter: u32) -> u32 {
        match number {
            1..=3 => {
                self.state.led = number as u16;
                0
            }
            4 => {
                self.state.backlight |= 4;
                0
            }
            5 => {
                self.state.backlight &= !4;
                0
            }
            6 => {
                self.state.backlight |= 8;
                0
            }
            7 => {
                self.state.backlight &= !8;
                0
            }
            8 => {
                self.state.backlight |= 12;
                0
            }
            9 => {
                self.state.backlight &= !12;
                0
            }
            0x0E => {
                self.state.powered_off = true;
                0
            }
            0x0F => match parameter {
                0 => {
                    if self.state.battery_low {
                        1
                    } else {
                        0
                    }
                }
                3 => u32::from(self.state.backlight),
                6 => {
                    if self.state.amp != 0 {
                        1
                    } else {
                        0
                    }
                }
                8 => u32::from(self.state.led_pattern),
                _ => 0,
            },
            0x10 => {
                self.state.amp = parameter as u16;
                0
            }
            0x12 => {
                self.state.led_pattern = parameter as u16;
                0
            }
            _ => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{PM_PACKET_FIRST, PM_PACKET_LAST, PmArm7Device};

    #[test]
    fn utility_packet_waits_for_last_word_and_reports_backlight_state() {
        let mut pm = PmArm7Device::new();

        let first = pm.process_word(PM_PACKET_FIRST | 0x0000_610F);
        assert!(first.is_empty());

        let reply = pm.process_word(PM_PACKET_LAST | 0x0001_0003);
        assert_eq!(reply.words(), &[0x610C]);
        assert_eq!(reply.len(), 1);
    }

    #[test]
    fn backlight_utilities_update_the_top_and_bottom_bits_independently() {
        let mut pm = PmArm7Device::new();

        let set_top_off = pm.process_word(PM_PACKET_FIRST | PM_PACKET_LAST | 0x0000_6107);
        assert_eq!(set_top_off.words(), &[0x6100]);
        assert_eq!(pm.state().backlight, 4);

        let set_bottom_off = pm.process_word(PM_PACKET_FIRST | PM_PACKET_LAST | 0x0000_6105);
        assert_eq!(set_bottom_off.words(), &[0x6100]);
        assert_eq!(pm.state().backlight, 0);
    }

    #[test]
    fn sleep_start_acknowledges_sleep_then_reports_wake() {
        let mut pm = PmArm7Device::new();

        let reply = pm.process_word(PM_PACKET_FIRST | PM_PACKET_LAST | 0x0000_6200);
        assert_eq!(reply.words(), &[0x6200, 0x6300]);
    }

    #[test]
    fn a_new_first_word_discards_an_incomplete_packet() {
        let mut pm = PmArm7Device::new();

        assert!(pm.process_word(PM_PACKET_FIRST | 0x0000_610F).is_empty());
        let replacement = pm.process_word(PM_PACKET_FIRST | PM_PACKET_LAST | 0x0000_6107);
        assert_eq!(replacement.words(), &[0x6100]);
        assert_eq!(pm.state().backlight, 4);
    }
}
