//! Geradores host independentes para as vozes PSG do Nintendo DS.
//!
//! Cada clock avança uma das oito posições da onda quadrada ou um passo do
//! LFSR de ruído. A conversão de tecla SSEQ/SBNK em taxa de timer e a mistura
//! pertencem a camadas superiores.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Clock efetivo do timer de som DS (clock de sistema dividido por dois).
pub const DS_SOUND_TIMER_CLOCK_HZ: u32 = 16_756_991;

/// Limite superior da taxa dos clocks do canal PSG.
pub const MAX_PSG_CHANNEL_TIMER_RATE_HZ: f64 = DS_SOUND_TIMER_CLOCK_HZ as f64;

const MIN_DS_SOUND_TIMER_TICKS: u32 = 0x10;
const MAX_DS_SOUND_TIMER_TICKS: u32 = u16::MAX as u32;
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
    /// Tecla fora do domínio MIDI/SSEQ suportado.
    MidiNoteOutOfRange(i16),
    /// O período calculado não cabe no timer de som de 16 bits.
    TimerPeriodOutOfRange {
        /// Tecla usada no cálculo.
        midi_note: i16,
        /// Ticks calculados por amostra antes da conversão.
        ticks: u32,
    },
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
            Self::TimerRateExceedsOutputBudget => {
                formatter.write_str("a taxa do timer PSG excede 4096 clocks por frame de saída")
            }
            Self::MidiNoteOutOfRange(note) => {
                write!(formatter, "nota MIDI fora de 0..=127: {note}")
            }
            Self::TimerPeriodOutOfRange { midi_note, ticks } => write!(
                formatter,
                "nota MIDI {midi_note} exige {ticks} ticks por amostra; o timer DS aceita 0x10..=0xFFFF"
            ),
            Self::InvalidDutySelector(value) => write!(
                formatter,
                "duty selector PSG inválido: {value} (esperado 0..=7)"
            ),
        }
    }
}

impl Error for PsgVoiceError {}

/// Timer de canal DS quantizado para uma nota musical.
///
/// O timer do canal avança a 16.756.991 ticks/s. A frequência-alvo de amostra
/// é oito vezes a frequência musical; no quadrado, o gerador percorre oito
/// posições por ciclo, enquanto o canal de ruído usa a mesma taxa de clock
/// diretamente. O período inteiro é arredondado ao tick mais próximo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PsgChannelTimer {
    midi_note: u8,
    ticks_per_sample: u16,
    register_reload: u16,
    channel_rate_hz: f64,
    fundamental_frequency_hz: f64,
}

impl PsgChannelTimer {
    /// Calcula o timer a partir de uma nota MIDI/SSEQ em temperamento igual.
    ///
    /// A referência é A4 (nota 69) = 440 Hz. O registrador de hardware recebe
    /// o complemento de dois do período positivo em ticks; ticks_per_sample
    /// mantém também o período que a API de som do SDK descreve.
    ///
    /// # Errors
    ///
    /// Retorna erro quando a nota não está em 0..=127 ou quando seu período
    /// calculado não cabe no timer de 16 bits (0x10..=0xFFFF).
    pub fn for_midi_note(midi_note: i16) -> Result<Self, PsgVoiceError> {
        if !(0..=127).contains(&midi_note) {
            return Err(PsgVoiceError::MidiNoteOutOfRange(midi_note));
        }
        Self::for_pitch_64(i32::from(midi_note) * 64)
    }

    /// Calcula o timer para um pitch fracionário em unidades de 1/64 de semitom.
    ///
    /// Essa representação é usada por pitch bend, sweep e modulação. O período
    /// final continua quantizado ao inteiro mais próximo aceito pelo timer DS.
    pub fn for_pitch_64(pitch_64: i32) -> Result<Self, PsgVoiceError> {
        let semitone = f64::from(pitch_64) / 64.0;
        let fundamental_frequency_hz = 440.0 * 2.0_f64.powf((semitone - 69.0) / 12.0);
        let requested_channel_rate_hz = fundamental_frequency_hz * 8.0;
        let requested_ticks =
            (f64::from(DS_SOUND_TIMER_CLOCK_HZ) / requested_channel_rate_hz).round();
        let diagnostic_note =
            (pitch_64 / 64).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;

        if !requested_ticks.is_finite()
            || requested_ticks < f64::from(MIN_DS_SOUND_TIMER_TICKS)
            || requested_ticks > f64::from(MAX_DS_SOUND_TIMER_TICKS)
        {
            let ticks = if requested_ticks.is_finite() && requested_ticks > 0.0 {
                requested_ticks.min(f64::from(u32::MAX)) as u32
            } else {
                0
            };
            return Err(PsgVoiceError::TimerPeriodOutOfRange {
                midi_note: diagnostic_note,
                ticks,
            });
        }

        let ticks_per_sample = requested_ticks as u16;
        let register_reload = 0_u16.wrapping_sub(ticks_per_sample);
        let channel_rate_hz = f64::from(DS_SOUND_TIMER_CLOCK_HZ) / f64::from(ticks_per_sample);

        Ok(Self {
            midi_note: (pitch_64 / 64).clamp(0, 127) as u8,
            ticks_per_sample,
            register_reload,
            channel_rate_hz,
            fundamental_frequency_hz: channel_rate_hz / 8.0,
        })
    }

    /// Nota MIDI usada na quantização.
    #[must_use]
    pub const fn midi_note(self) -> u8 {
        self.midi_note
    }

    /// Período positivo do timer, em ticks por amostra.
    #[must_use]
    pub const fn ticks_per_sample(self) -> u16 {
        self.ticks_per_sample
    }

    /// Valor de recarga de 16 bits escrito no registrador SOUNDxTMR.
    #[must_use]
    pub const fn register_reload(self) -> u16 {
        self.register_reload
    }

    /// Taxa real do timer depois da quantização inteira.
    #[must_use]
    pub const fn channel_rate_hz(self) -> f64 {
        self.channel_rate_hz
    }

    /// Frequência fundamental obtida após a quantização.
    #[must_use]
    pub const fn fundamental_frequency_hz(self) -> f64 {
        self.fundamental_frequency_hz
    }
}

/// Acumulador fracionário do timer, preservado entre blocos.
#[derive(Debug, Clone)]
struct PsgTimer {
    output_sample_rate: u32,
    channel_rate_hz: f64,
    ticks_per_output_frame: f64,
    fractional_phase: f64,
}

impl PsgTimer {
    fn new(output_sample_rate: u32, channel_rate_hz: f64) -> Result<Self, PsgVoiceError> {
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
            output_sample_rate,
            channel_rate_hz,
            ticks_per_output_frame,
            fractional_phase: 0.0,
        })
    }

    fn set_channel_rate_hz(&mut self, channel_rate_hz: f64) -> Result<(), PsgVoiceError> {
        if !channel_rate_hz.is_finite()
            || channel_rate_hz <= 0.0
            || channel_rate_hz > MAX_PSG_CHANNEL_TIMER_RATE_HZ
        {
            return Err(PsgVoiceError::InvalidChannelTimerRate);
        }
        let ticks_per_output_frame = channel_rate_hz / f64::from(self.output_sample_rate);
        if ticks_per_output_frame > MAX_PSG_TICKS_PER_OUTPUT_FRAME {
            return Err(PsgVoiceError::TimerRateExceedsOutputBudget);
        }
        self.channel_rate_hz = channel_rate_hz;
        self.ticks_per_output_frame = ticks_per_output_frame;
        Ok(())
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

    /// Cria uma voz quadrada diretamente a partir da nota SSEQ/MIDI.
    ///
    /// O cálculo converte a nota em frequência musical e quantiza o timer de
    /// canal para o valor de 16 bits usado pelo hardware DS.
    pub fn for_midi_note(
        output_sample_rate: u32,
        midi_note: i16,
        duty_selector: u16,
    ) -> Result<Self, PsgVoiceError> {
        let timer = PsgChannelTimer::for_midi_note(midi_note)?;
        Self::new(output_sample_rate, timer.channel_rate_hz(), duty_selector)
    }

    /// Retorna o duty selector no intervalo 0..=7.
    #[must_use]
    pub const fn duty_selector(&self) -> u8 {
        self.duty_selector
    }

    /// Altera a tecla MIDI preservando a posição atual do ciclo e o timer fracionário.
    ///
    /// Esta operação é usada por Tie: não recria a voz nem reinicia o duty phase.
    pub fn set_midi_note(&mut self, midi_note: i16) -> Result<(), PsgVoiceError> {
        let timer = PsgChannelTimer::for_midi_note(midi_note)?;
        self.timer.set_channel_rate_hz(timer.channel_rate_hz())
    }

    /// Retuna pitch fracionário sem reiniciar a fase do ciclo.
    pub fn set_pitch_64(&mut self, pitch_64: i32) -> Result<(), PsgVoiceError> {
        let timer = PsgChannelTimer::for_pitch_64(pitch_64)?;
        self.timer.set_channel_rate_hz(timer.channel_rate_hz())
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
    pub fn new(output_sample_rate: u32, channel_timer_rate_hz: f64) -> Result<Self, PsgVoiceError> {
        Ok(Self {
            timer: PsgTimer::new(output_sample_rate, channel_timer_rate_hz)?,
            lfsr: NOISE_INITIAL_LFSR,
            output_high: false,
        })
    }

    /// Cria uma voz de ruído diretamente a partir da nota SSEQ/MIDI.
    ///
    /// Usa o mesmo timer quantizado do SDK para a nota; ao contrário do
    /// quadrado, o ruído muda de estado a cada clock do canal.
    pub fn for_midi_note(output_sample_rate: u32, midi_note: i16) -> Result<Self, PsgVoiceError> {
        let timer = PsgChannelTimer::for_midi_note(midi_note)?;
        Self::new(output_sample_rate, timer.channel_rate_hz())
    }

    /// Altera a tecla MIDI preservando o LFSR e a fase fracionária do timer.
    ///
    /// Esta operação é usada por Tie e não reinicia a sequência de ruído.
    pub fn set_midi_note(&mut self, midi_note: i16) -> Result<(), PsgVoiceError> {
        let timer = PsgChannelTimer::for_midi_note(midi_note)?;
        self.timer.set_channel_rate_hz(timer.channel_rate_hz())
    }

    /// Retuna pitch fracionário sem reiniciar o LFSR ou o timer fracionário.
    pub fn set_pitch_64(&mut self, pitch_64: i32) -> Result<(), PsgVoiceError> {
        let timer = PsgChannelTimer::for_pitch_64(pitch_64)?;
        self.timer.set_channel_rate_hz(timer.channel_rate_hz())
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
    fn fractional_pitch_timer_uses_a_half_semitone_offset() {
        let whole = PsgChannelTimer::for_midi_note(69).unwrap();
        let half = PsgChannelTimer::for_pitch_64(69 * 64 + 32).unwrap();
        assert!(half.fundamental_frequency_hz() > whole.fundamental_frequency_hz());
        assert!(
            half.fundamental_frequency_hz()
                < PsgChannelTimer::for_midi_note(70)
                    .unwrap()
                    .fundamental_frequency_hz()
        );
    }

    #[test]
    fn retunes_square_voice_without_resetting_its_duty_phase() {
        let mut voice = PsgSquareVoice::for_midi_note(32_768, 69, 3).unwrap();
        voice.render(&mut [0.0; 1]);
        let sample_index = voice.sample_index;
        voice.set_midi_note(81).unwrap();
        assert_eq!(voice.sample_index, sample_index);
        assert!((voice.frequency_hz() - 880.0).abs() < 0.2);
    }

    #[test]
    fn retunes_noise_voice_without_resetting_its_lfsr() {
        let mut voice = PsgNoiseVoice::for_midi_note(32_768, 69).unwrap();
        voice.render(&mut [0.0; 1]);
        let lfsr = voice.lfsr_state();
        voice.set_midi_note(81).unwrap();
        assert_eq!(voice.lfsr_state(), lfsr);
    }

    #[test]
    fn midi_note_timer_uses_a4_reference_and_hardware_reload_encoding() {
        let timer = PsgChannelTimer::for_midi_note(69).unwrap();

        assert_eq!(timer.midi_note(), 69);
        assert_eq!(timer.ticks_per_sample(), 4_761);
        assert_eq!(timer.register_reload(), 0xED67);
        assert!((timer.fundamental_frequency_hz() - 440.0).abs() < 0.1);
    }

    #[test]
    fn midi_note_timer_rejects_values_outside_midi_and_hardware_ranges() {
        assert_eq!(
            PsgChannelTimer::for_midi_note(-1),
            Err(PsgVoiceError::MidiNoteOutOfRange(-1))
        );
        assert_eq!(
            PsgChannelTimer::for_midi_note(128),
            Err(PsgVoiceError::MidiNoteOutOfRange(128))
        );
        assert!(matches!(
            PsgChannelTimer::for_midi_note(0),
            Err(PsgVoiceError::TimerPeriodOutOfRange { midi_note: 0, .. })
        ));
    }

    #[test]
    fn psg_voices_can_be_created_from_sseq_notes() {
        let square = PsgSquareVoice::for_midi_note(32_768, 69, 3).unwrap();
        let noise = PsgNoiseVoice::for_midi_note(32_768, 69).unwrap();

        assert!((square.frequency_hz() - 440.0).abs() < 0.1);
        assert_eq!(noise.lfsr_state(), 0x7FFF);
    }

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
        let mut voice = PsgNoiseVoice::new(2_000, 500.0).unwrap();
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
