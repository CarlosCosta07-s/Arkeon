//! Geradores host independentes para as vozes PSG do Nintendo DS.
//!
//! Cada clock avança uma das oito posições da onda quadrada ou um passo do
//! LFSR de ruído. A conversão de tecla SSEQ/SBNK em taxa de timer e a mistura
//! pertencem a camadas superiores.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Limite superior do clock de canal derivado do clock DS dividido por dois.
pub const MAX_PSG_CHANNEL_TIMER_RATE_HZ: f64 = 16_756_991.0;

const MAX_PSG_TICKS_PER_OUTPUT_FRAME: f64 = 4_096.0;
const PSG_HIGH_LEVEL: f64 = 32_767.0;
const PSG_LOW_LEVEL: f64 = -32_767.0;
const NOISE_INITIAL_LFSR: u16 = 0x7FFF;
const NOISE_FEEDBACK_MASK: u16 = 0x6000;

/// Erro ao configurar um gerador PSG.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PsgVoiceError {
    /// A taxa de amostragem de saída precisa ser maior que zero.
    ZeroOutputSampleRate,
    /// A taxa do timer não é finita, positiva ou excede o clock DS suportado.
    InvalidChannelTimerRate,
    /// A quantidade de clocks por frame excederia o limite de custo do host.
    TimerRateExceedsOutputBudget,
    /// Duty selector não representável pelo campo de três bits do DS.
    InvalidDutySelector(u16),
}

impl Display for PsgVoiceError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroOutputSampleRate => {
                formatter.write_str("a taxa de saída PSG deve ser maior que zero")
            }
            Self::InvalidChannelTimerRate => write!(
                formatter,
                "a taxa do timer PSG deve estar entre 0 e {MAX_PSG_CHANNEL_TIMER_RATE_HZ} Hz"
            ),
            Self::TimerRateExceedsOutputBudget => formatter.write_str(
                "a taxa do timer PSG excede 4096 clocks por frame de saída",
            ),
            Self::InvalidDutySelector(value) => write!(
                formatter,
                "duty selector PSG inválido: {value} (esperado 0..=7)"
            ),
        }
    }
}

impl Error for PsgVoiceError {}

/// Acumulador fracionário do timer, preservado entre blocos.
#[derive(Debug, Clone)]
struct PsgTimer {
    channel_rate_hz: f64,
    ticks_per_output_frame: f64,
    fractional_phase: f64,
}

impl PsgTimer {
    fn new(
        output_sample_rate: u32,
        channel_rate_hz: f64,
    ) -> Result<Self, PsgVoiceError> {
        if output_sample_rate == 0 {
            return Err(PsgVoiceError::ZeroOutputSampleRate);
        }
        if !channel_rate_hz.is_finite()
            || channel_rate_hz <= 0.0
            || channel_rate_hz > MAX_PSG_CHANNEL_TIMER_RATE_HZ
        {
            return Err(PsgVoiceError::InvalidChannelTimerRate);
        }

        let ticks_per_output_frame = channel_rate_hz / f64::from(output_sample_rate);
        if ticks_per_output_frame > MAX_PSG_TICKS_PER_OUTPUT_FRAME {
            return Err(PsgVoiceError::TimerRateExceedsOutputBudget);
        }

        Ok(Self {
            channel_rate_hz,
            ticks_per_output_frame,
            fractional_phase: 0.0,
        })
    }

    fn take_ticks_for_frame(&mut self) -> u32 {
        self.fractional_phase += self.ticks_per_output_frame;
        let ticks = self.fractional_phase.floor() as u32;
        self.fractional_phase -= f64::from(ticks);
        ticks
    }
}

/// Voz PSG de onda quadrada com oito posições por ciclo.
///
/// A frequência fundamental é channel_timer_rate_hz / 8. A fase inicia na
/// região baixa e permanece entre chamadas a render. O sinal é mono bipolar
/// em escala PCM16; volume, pan e ADSR ficam para camadas posteriores.
#[derive(Debug, Clone)]
pub struct PsgSquareVoice {
    timer: PsgTimer,
    duty_selector: u8,
    sample_index: u8,
}

impl PsgSquareVoice {
    /// Cria uma voz quadrada para o timer de canal e duty selector informados.
    ///
    /// Os seletores 0..=6 geram de 1/8 a 7/8 de nível alto. O seletor 7 é
    /// representado como nível sempre baixo, conforme a tabela GBATEK.
    ///
    /// # Errors
    ///
    /// Retorna erro para taxa inválida, custo de clock acima do limite por
    /// frame ou duty selector fora de 0..=7.
    pub fn new(
        output_sample_rate: u32,
        channel_timer_rate_hz: f64,
        duty_selector: u16,
    ) -> Result<Self, PsgVoiceError> {
        if duty_selector > 7 {
            return Err(PsgVoiceError::InvalidDutySelector(duty_selector));
        }

        Ok(Self {
            timer: PsgTimer::new(output_sample_rate, channel_timer_rate_hz)?,
            duty_selector: duty_selector as u8,
            sample_index: 0,
        })
    }

    /// Retorna o duty selector no intervalo 0..=7.
    #[must_use]
    pub const fn duty_selector(&self) -> u8 {
        self.duty_selector
    }

    /// Retorna a frequência fundamental da onda quadrada em hertz.
    #[must_use]
    pub fn frequency_hz(&self) -> f64 {
        self.timer.channel_rate_hz / 8.0
    }

    /// Escreve frames mono sem alocar memória e devolve a quantidade escrita.
    ///
    /// Cada frame recebe o nível digital vigente; depois dele, o acumulador
    /// avança zero ou mais clocks do canal. A fase não reinicia entre blocos.
    pub fn render(&mut self, output: &mut [f64]) -> usize {
        let high_samples = if self.duty_selector == 7 {
            0
        } else {
            u32::from(self.duty_selector) + 1
        };
        let first_high_sample = 8 - high_samples;

        for sample in output.iter_mut() {
            *sample = if u32::from(self.sample_index) >= first_high_sample {
                PSG_HIGH_LEVEL
            } else {
                PSG_LOW_LEVEL
            };

            let ticks = self.timer.take_ticks_for_frame();
            self.sample_index = ((u32::from(self.sample_index) + ticks) % 8) as u8;
        }

        output.len()
    }
}

/// Voz PSG de ruído com registrador Galois LFSR de 15 bits.
///
/// O registrador inicia em 0x7FFF. A cada clock, o bit menos significativo é
/// deslocado para fora; se era 1, o estado deslocado recebe XOR com 0x6000 e
/// a saída fica baixa. Caso contrário, a saída fica alta. O nível é retido
/// entre clocks do canal (sample-and-hold).
#[derive(Debug, Clone)]
pub struct PsgNoiseVoice {
    timer: PsgTimer,
    lfsr: u16,
    output_high: bool,
}

impl PsgNoiseVoice {
    /// Cria uma voz de ruído para a taxa de timer do canal.
    ///
    /// # Errors
    ///
    /// Retorna erro para taxa inválida ou custo de clock acima do limite por
    /// frame.
    pub fn new(
        output_sample_rate: u32,
        channel_timer_rate_hz: f64,
    ) -> Result<Self, PsgVoiceError> {
        Ok(Self {
            timer: PsgTimer::new(output_sample_rate, channel_timer_rate_hz)?,
            lfsr: NOISE_INITIAL_LFSR,
            output_high: false,
        })
    }

    /// Retorna o estado atual de 15 bits, útil para diagnóstico e persistência.
    #[must_use]
    pub const fn lfsr_state(&self) -> u16 {
        self.lfsr
    }

    /// Escreve frames mono sem alocar memória e devolve a quantidade escrita.
    ///
    /// O LFSR avança somente nos clocks do canal; a sequência é contínua entre
    /// blocos de tamanhos diferentes.
    pub fn render(&mut self, output: &mut [f64]) -> usize {
        for sample in output.iter_mut() {
            *sample = if self.output_high {
                PSG_HIGH_LEVEL
            } else {
                PSG_LOW_LEVEL
            };

            let ticks = self.timer.take_ticks_for_frame();
            for _ in 0..ticks {
                self.clock_lfsr();
            }
        }

        output.len()
    }

    fn clock_lfsr(&mut self) {
        let carry = self.lfsr & 1 != 0;
        self.lfsr >>= 1;

        if carry {
            self.lfsr ^= NOISE_FEEDBACK_MASK;
            self.output_high = false;
        } else {
            self.output_high = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn square_duty_zero_starts_low_and_has_one_high_step() {
        let mut voice = PsgSquareVoice::new(8, 8.0, 0).unwrap();
        let mut output = [0.0; 8];

        assert_eq!(voice.frequency_hz(), 1.0);
        assert_eq!(voice.render(&mut output), output.len());
        assert_eq!(&output[..7], &[-32_767.0; 7]);
        assert_eq!(output[7], 32_767.0);
    }

    #[test]
    fn square_duty_selectors_cover_the_eight_documented_patterns() {
        for duty_selector in 0..=7 {
            let mut voice = PsgSquareVoice::new(8, 8.0, duty_selector).unwrap();
            let mut output = [0.0; 8];
            voice.render(&mut output);

            let high_samples = output.iter().filter(|&&value| value > 0.0).count();
            let expected_high_samples = if duty_selector == 7 {
                0
            } else {
                usize::from(duty_selector) + 1
            };

            assert_eq!(high_samples, expected_high_samples);
        }
    }

    #[test]
    fn square_rendering_is_identical_across_different_chunk_sizes() {
        let mut whole_voice = PsgSquareVoice::new(32_768, 13_107.2, 3).unwrap();
        let mut chunked_voice = PsgSquareVoice::new(32_768, 13_107.2, 3).unwrap();
        let mut whole = [0.0; 257];
        whole_voice.render(&mut whole);

        let mut chunked = Vec::with_capacity(whole.len());
        for chunk_size in [3, 1, 16, 2, 31, 47, 53, 104] {
            let mut chunk = vec![0.0; chunk_size];
            chunked_voice.render(&mut chunk);
            chunked.extend_from_slice(&chunk);
        }

        assert_eq!(chunked, whole);
    }

    #[test]
    fn noise_uses_the_documented_15_bit_galois_feedback() {
        let mut voice = PsgNoiseVoice::new(32_768, 32_768.0).unwrap();
        let mut output = [0.0; 1];

        for expected_state in [0x5FFF, 0x4FFF, 0x47FF, 0x43FF] {
            voice.render(&mut output);
            assert_eq!(voice.lfsr_state(), expected_state);
        }

        assert_eq!(output[0], -32_767.0);
    }

    #[test]
    fn noise_is_sample_and_held_between_channel_timer_clocks() {
        let mut voice = PsgNoiseVoice::new(2_000, 1_000.0).unwrap();
        let mut output = [0.0; 4];

        voice.render(&mut output);

        assert_eq!(output, [-32_767.0; 4]);
        assert_eq!(voice.lfsr_state(), 0x5FFF);
    }

    #[test]
    fn noise_rendering_is_identical_across_different_chunk_sizes() {
        let mut whole_voice = PsgNoiseVoice::new(32_768, 44_100.0).unwrap();
        let mut chunked_voice = PsgNoiseVoice::new(32_768, 44_100.0).unwrap();
        let mut whole = [0.0; 257];
        whole_voice.render(&mut whole);

        let mut chunked = Vec::with_capacity(whole.len());
        for chunk_size in [3, 1, 16, 2, 31, 47, 53, 104] {
            let mut chunk = vec![0.0; chunk_size];
            chunked_voice.render(&mut chunk);
            chunked.extend_from_slice(&chunk);
        }

        assert_eq!(chunked, whole);
        assert_eq!(chunked_voice.lfsr_state(), whole_voice.lfsr_state());
    }

    #[test]
    fn noise_reaches_both_digital_levels() {
        let mut voice = PsgNoiseVoice::new(32_768, 32_768.0).unwrap();
        let mut output = [0.0; 1];
        let mut saw_high = false;
        let mut saw_low = false;

        for _ in 0..64 {
            voice.render(&mut output);
            saw_high |= output[0] == PSG_HIGH_LEVEL;
            saw_low |= output[0] == PSG_LOW_LEVEL;
        }

        assert!(saw_high);
        assert!(saw_low);
    }

    #[test]
    fn rejects_invalid_sample_timer_and_duty_values() {
        assert_eq!(
            PsgSquareVoice::new(0, 1.0, 0).unwrap_err(),
            PsgVoiceError::ZeroOutputSampleRate
        );
        assert_eq!(
            PsgNoiseVoice::new(32_768, 0.0).unwrap_err(),
            PsgVoiceError::InvalidChannelTimerRate
        );
        assert_eq!(
            PsgNoiseVoice::new(1, 10_000.0).unwrap_err(),
            PsgVoiceError::TimerRateExceedsOutputBudget
        );
        assert_eq!(
            PsgSquareVoice::new(32_768, 1_000.0, 8).unwrap_err(),
            PsgVoiceError::InvalidDutySelector(8)
        );
    }
}
