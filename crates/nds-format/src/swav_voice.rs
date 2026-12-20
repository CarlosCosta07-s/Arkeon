//! Voz PCM mono baseada em SWAV, com reamostragem linear incremental.
//!
//! Mantém cursor, fase fracionária e os dois pontos de interpolação entre
//! chamadas de render, sem alocar memória no caminho de renderização.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::{PcmAdsrEnvelope, SwavError, SwavPlaybackCursor, SwavSample};

/// Limite defensivo de avanço da fonte por frame de saída.
pub const MAX_SWAV_VOICE_SOURCE_STEP: f64 = 65_536.0;

/// Falha ao criar uma voz PCM SWAV.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwavVoiceError {
    /// A taxa de saída precisa ser maior que zero.
    ZeroOutputSampleRate,
    /// O avanço calculado da fonte não pertence ao intervalo aceito.
    SourceStepOutOfRange,
    /// O sample SWAV não pôde criar um cursor válido.
    Sample(SwavError),
}

impl Display for SwavVoiceError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroOutputSampleRate => {
                formatter.write_str("a taxa de saída PCM precisa ser maior que zero")
            }
            Self::SourceStepOutOfRange => formatter
                .write_str("o avanço de fonte por frame está fora do limite seguro da voz SWAV"),
            Self::Sample(error) => write!(formatter, "sample SWAV inválido para voz PCM: {error}"),
        }
    }
}

impl Error for SwavVoiceError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Sample(error) => Some(error),
            Self::ZeroOutputSampleRate | Self::SourceStepOutOfRange => None,
        }
    }
}

impl From<SwavError> for SwavVoiceError {
    fn from(error: SwavError) -> Self {
        Self::Sample(error)
    }
}

/// Voz mono que reamostra uma amostra SWAV em uma taxa de saída configurável.
///
/// A saída é f64 na escala numérica PCM16 assinada. Não aplica envelope,
/// volume, pan, normalização, clipping ou soma de canais; essas operações
/// pertencem ao mixer posterior.
#[derive(Debug, Clone)]
pub struct SwavPcmVoice<'a> {
    cursor: SwavPlaybackCursor<'a>,
    sample_count: usize,
    looping: bool,
    source_index: usize,
    source_step: f64,
    source_phase: f64,
    base_note: u8,
    source_sample_rate: u32,
    output_sample_rate: u32,
    current_sample: i16,
    next_sample: i16,
    finished: bool,
}

impl<'a> SwavPcmVoice<'a> {
    /// Cria uma voz usando a nota-base SBNK, a tecla tocada e a taxa de saída.
    ///
    /// O avanço por frame é sampleRate / outputRate multiplicado por
    /// 2 elevado a ((playedNote - baseNote) / 12). sampleRate vem do SWAVINFO;
    /// base_note vem do NoteInfo SBNK. O período de timer SWAV permanece
    /// preservado, mas não é reinterpretado nesta etapa.
    ///
    /// # Errors
    ///
    /// Retorna erro para taxa de saída zero, avanço fora do limite defensivo
    /// ou sample SWAV cuja criação de cursor falhe.
    pub fn new(
        sample: SwavSample<'a>,
        base_note: u8,
        played_note: u8,
        output_sample_rate: u32,
    ) -> Result<Self, SwavVoiceError> {
        if output_sample_rate == 0 {
            return Err(SwavVoiceError::ZeroOutputSampleRate);
        }

        let source_sample_rate = u32::from(sample.sample_rate());
        let semitone_delta = i16::from(played_note) - i16::from(base_note);
        let pitch_ratio = 2.0_f64.powf(f64::from(semitone_delta) / 12.0);
        let source_step =
            f64::from(source_sample_rate) * pitch_ratio / f64::from(output_sample_rate);

        Self::with_source_step(
            sample,
            source_step,
            base_note,
            source_sample_rate,
            output_sample_rate,
        )
    }

    /// Retuna a nota sem reiniciar cursor, fase ou estado de interpolação.
    ///
    /// O NoteInfo SBNK continua sendo a raiz do sample; somente a tecla
    /// efetiva altera o avanço do cursor. Isso permite implementar Tie sem
    /// disparar um novo ataque ou perder a posição atual do sample.
    ///
    /// # Errors
    ///
    /// Retorna SourceStepOutOfRange se o novo pitch exceder o limite seguro.
    pub fn set_played_note(&mut self, played_note: u8) -> Result<(), SwavVoiceError> {
        self.set_pitch_64(i32::from(played_note) * 64)
    }

    /// Define o pitch em unidades de 1/64 de semitom, preservando cursor e fase.
    ///
    /// O formato permite aplicar pitch bend sem arredondar o deslocamento para
    /// uma tecla MIDI inteira.
    pub fn set_pitch_64(&mut self, pitch_64: i32) -> Result<(), SwavVoiceError> {
        let base_pitch_64 = i32::from(self.base_note) * 64;
        let semitone_delta = f64::from(pitch_64 - base_pitch_64) / 64.0;
        let pitch_ratio = 2.0_f64.powf(semitone_delta / 12.0);
        let source_step =
            f64::from(self.source_sample_rate) * pitch_ratio / f64::from(self.output_sample_rate);
        if !source_step.is_finite()
            || source_step <= 0.0
            || source_step > MAX_SWAV_VOICE_SOURCE_STEP
        {
            return Err(SwavVoiceError::SourceStepOutOfRange);
        }
        self.source_step = source_step;
        Ok(())
    }

    /// Avanço fracionário em amostras SWAV por frame de saída.
    #[must_use]
    pub const fn source_step(&self) -> f64 {
        self.source_step
    }

    /// Fase fracionária atual entre a amostra de fonte e a próxima.
    #[must_use]
    pub const fn source_phase(&self) -> f64 {
        self.source_phase
    }

    /// Indica se a amostra de origem faz loop contínuo.
    #[must_use]
    pub const fn is_looping(&self) -> bool {
        self.looping
    }

    /// Indica o término de uma voz one-shot ou de uma amostra vazia.
    #[must_use]
    pub const fn is_finished(&self) -> bool {
        self.finished
    }

    /// Duração natural de uma amostra one-shot em frames de saída.
    ///
    /// Samples com loop não têm término natural e retornam None. A duração
    /// usa o mesmo arredondamento half-to-even do player de referência.
    #[must_use]
    pub fn natural_duration_frames(&self) -> Option<u64> {
        if self.looping {
            None
        } else {
            Some(round_frames_half_to_even(
                self.sample_count as f64 / self.source_step,
            ))
        }
    }

    /// Última amostra de saída, disponível depois do término one-shot.
    ///
    /// O mixer usa esse valor para sustentar o último ponto até o gate e o
    /// release terminarem, em vez de cortar a voz quando o cursor acaba.
    #[must_use]
    pub const fn last_sample_value(&self) -> Option<f64> {
        if self.finished && self.sample_count > 0 {
            Some(self.current_sample as f64)
        } else {
            None
        }
    }

    /// Renderiza até output.len() frames mono e retorna quantos foram escritos.
    ///
    /// Usa interpolação linear entre a amostra atual e a seguinte. No último
    /// intervalo fracionário one-shot, mantém o último valor; depois disso,
    /// termina e deixa o restante do buffer intacto. Em samples com loop, o
    /// cursor fornece como próximo valor o início da região repetida.
    ///
    /// Dividir a chamada em blocos diferentes preserva exatamente a sequência
    /// de valores porque o cursor, a fase e os pontos de interpolação pertencem
    /// ao estado da voz.
    pub fn render(&mut self, output: &mut [f64]) -> usize {
        let mut written = 0;

        while written < output.len() && !self.finished {
            let current = f64::from(self.current_sample);
            let next = f64::from(self.next_sample);
            output[written] = current + (next - current) * self.source_phase;
            written += 1;

            self.source_phase += self.source_step;
            while self.source_phase >= 1.0 && !self.finished {
                self.source_phase -= 1.0;
                self.advance_source_sample();
            }
        }

        written
    }

    /// Renderiza a fonte e aplica uma envelope ADSR incremental ao trecho escrito.
    ///
    /// O chamador deve dividir a renderização no frame de key-off e chamar
    /// PcmAdsrEnvelope::note_off antes de renderizar o bloco seguinte.
    /// O restante do buffer, depois do último frame escrito, não é alterado.
    pub fn render_with_envelope(
        &mut self,
        output: &mut [f64],
        envelope: &mut PcmAdsrEnvelope,
    ) -> usize {
        let written = self.render(output);
        envelope.apply(&mut output[..written]);
        written
    }

    fn with_source_step(
        sample: SwavSample<'a>,
        source_step: f64,
        base_note: u8,
        source_sample_rate: u32,
        output_sample_rate: u32,
    ) -> Result<Self, SwavVoiceError> {
        if !source_step.is_finite()
            || source_step <= 0.0
            || source_step > MAX_SWAV_VOICE_SOURCE_STEP
        {
            return Err(SwavVoiceError::SourceStepOutOfRange);
        }

        let sample_count = sample.decoded_sample_count()?;
        let looping = sample.looping();
        let mut cursor = sample.playback_cursor()?;
        let Some(current_sample) = read_cursor_sample(&mut cursor) else {
            return Ok(Self {
                cursor,
                sample_count,
                looping,
                source_index: 0,
                source_step,
                source_phase: 0.0,
                base_note,
                source_sample_rate,
                output_sample_rate,
                current_sample: 0,
                next_sample: 0,
                finished: true,
            });
        };

        let next_sample = if looping || sample_count > 1 {
            read_cursor_sample(&mut cursor).unwrap_or(current_sample)
        } else {
            current_sample
        };

        Ok(Self {
            cursor,
            sample_count,
            looping,
            source_index: 0,
            source_step,
            source_phase: 0.0,
            base_note,
            source_sample_rate,
            output_sample_rate,
            current_sample,
            next_sample,
            finished: false,
        })
    }

    fn advance_source_sample(&mut self) {
        if !self.looping {
            if self.source_index.saturating_add(1) >= self.sample_count {
                self.finished = true;
                return;
            }
            self.source_index += 1;
        } else {
            self.source_index = self.source_index.saturating_add(1);
        }

        self.current_sample = self.next_sample;
        if self.looping || self.source_index.saturating_add(1) < self.sample_count {
            if let Some(next_sample) = read_cursor_sample(&mut self.cursor) {
                self.next_sample = next_sample;
            } else {
                self.next_sample = self.current_sample;
                self.finished = true;
            }
        } else {
            self.next_sample = self.current_sample;
        }
    }
}

/// Arredonda frames fracionários para o inteiro par mais próximo.
fn round_frames_half_to_even(value: f64) -> u64 {
    let lower = value.floor();
    let fraction = value - lower;
    let lower_integer = lower as u64;
    if fraction < 0.5 {
        lower_integer
    } else if fraction > 0.5 || !lower_integer.is_multiple_of(2) {
        lower_integer.saturating_add(1)
    } else {
        lower_integer
    }
}

fn read_cursor_sample(cursor: &mut SwavPlaybackCursor<'_>) -> Option<i16> {
    let mut sample = [0_i16; 1];
    (cursor.render(&mut sample) == 1).then_some(sample[0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SwavEncoding;

    fn put_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn put_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn make_sample(
        encoding: SwavEncoding,
        looping: bool,
        sample_rate: u16,
        loop_offset_words: u16,
        non_loop_length_words: u32,
        data: &[u8],
    ) -> Vec<u8> {
        let mut bytes = vec![0; 12 + data.len()];
        bytes[0] = encoding.raw_value();
        bytes[1] = u8::from(looping);
        put_u16(&mut bytes, 2, sample_rate);
        put_u16(&mut bytes, 4, 760);
        put_u16(&mut bytes, 6, loop_offset_words);
        put_u32(&mut bytes, 8, non_loop_length_words);
        bytes[12..].copy_from_slice(data);
        bytes
    }

    #[test]
    fn linearly_interpolates_at_half_source_rate_and_clamps_the_one_shot_tail() {
        let bytes = make_sample(
            SwavEncoding::Pcm16,
            false,
            48_000,
            0,
            2,
            &[0x00, 0x00, 0x10, 0x27, 0x20, 0x4E, 0x30, 0x75],
        );
        let sample = SwavSample::parse(&bytes).unwrap();
        let mut voice = SwavPcmVoice::new(sample, 60, 60, 96_000).unwrap();
        let mut output = [f64::NAN; 12];

        assert_eq!(voice.source_step(), 0.5);
        assert_eq!(voice.render(&mut output), 8);
        assert_eq!(
            &output[..8],
            &[
                0.0, 5_000.0, 10_000.0, 15_000.0, 20_000.0, 25_000.0, 30_000.0, 30_000.0
            ]
        );
        assert!(output[8..].iter().all(|value| value.is_nan()));
        assert!(voice.is_finished());
    }

    #[test]
    fn retuning_preserves_the_live_sample_cursor_and_fractional_phase() {
        let bytes = make_sample(
            SwavEncoding::Pcm16,
            false,
            8_000,
            0,
            3,
            &[
                0, 0, 0xE8, 0x03, 0xD0, 0x07, 0xB8, 0x0B, 0xA0, 0x0F, 0x88, 0x13,
            ],
        );
        let sample = SwavSample::parse(&bytes).unwrap();
        let mut voice = SwavPcmVoice::new(sample, 60, 60, 8_000).unwrap();
        let mut first = [0.0; 1];
        voice.render(&mut first);
        let phase_before = voice.source_phase();
        let index_before = voice.source_index;
        voice.set_played_note(72).unwrap();
        assert_eq!(voice.source_phase(), phase_before);
        assert_eq!(voice.source_index, index_before);
        assert_eq!(voice.source_step(), 2.0);
        let mut next = [0.0; 1];
        voice.render(&mut next);
        assert_eq!(next[0], 1_000.0);
    }

    #[test]
    fn octave_pitch_shift_advances_two_source_samples_per_output_frame() {
        let bytes = make_sample(
            SwavEncoding::Pcm16,
            false,
            48_000,
            0,
            2,
            &[0x00, 0x00, 0xE8, 0x03, 0xD0, 0x07, 0xB8, 0x0B],
        );
        let sample = SwavSample::parse(&bytes).unwrap();
        let mut voice = SwavPcmVoice::new(sample, 60, 72, 48_000).unwrap();
        let mut output = [f64::NAN; 8];

        assert_eq!(voice.source_step(), 2.0);
        assert_eq!(voice.render(&mut output), 2);
        assert_eq!(&output[..2], &[0.0, 2_000.0]);
        assert!(voice.is_finished());
    }

    #[test]
    fn loops_interpolate_across_the_loop_boundary() {
        let bytes = make_sample(
            SwavEncoding::Pcm16,
            true,
            48_000,
            1,
            2,
            &[0x00, 0x00, 0xE8, 0x03, 0xD0, 0x07, 0xB8, 0x0B],
        );
        let sample = SwavSample::parse(&bytes).unwrap();
        let mut voice = SwavPcmVoice::new(sample, 60, 60, 96_000).unwrap();
        let mut output = [0.0; 10];

        assert_eq!(voice.render(&mut output), output.len());
        assert_eq!(
            &output[..8],
            &[
                0.0, 500.0, 1_000.0, 1_500.0, 2_000.0, 2_500.0, 3_000.0, 2_500.0
            ]
        );
        assert!(!voice.is_finished());
    }

    #[test]
    fn rendering_pcm_voice_in_different_chunks_is_bit_identical() {
        let bytes = make_sample(
            SwavEncoding::Pcm16,
            true,
            48_000,
            1,
            2,
            &[0x00, 0x00, 0xE8, 0x03, 0xD0, 0x07, 0xB8, 0x0B],
        );
        let first_sample = SwavSample::parse(&bytes).unwrap();
        let second_sample = SwavSample::parse(&bytes).unwrap();
        let mut whole_voice = SwavPcmVoice::new(first_sample, 60, 63, 32_768).unwrap();
        let mut chunked_voice = SwavPcmVoice::new(second_sample, 60, 63, 32_768).unwrap();

        let mut whole = [0.0; 97];
        assert_eq!(whole_voice.render(&mut whole), whole.len());

        let mut chunked = Vec::new();
        for chunk_size in [1, 7, 2, 19, 3, 31, 34] {
            let mut chunk = vec![0.0; chunk_size];
            let written = chunked_voice.render(&mut chunk);
            assert_eq!(written, chunk_size);
            chunked.extend_from_slice(&chunk);
        }

        assert_eq!(chunked, whole);
    }

    #[test]
    fn adpcm_voice_reuses_the_decoder_state_and_stops_at_the_one_shot_end() {
        let bytes = make_sample(
            SwavEncoding::ImaAdpcm,
            false,
            22_050,
            0,
            1,
            &[0xE8, 0x03, 0x00, 0x00, 0x10, 0x00, 0x00, 0x00],
        );
        let first_sample = SwavSample::parse(&bytes).unwrap();
        let second_sample = SwavSample::parse(&bytes).unwrap();
        let mut whole_voice = SwavPcmVoice::new(first_sample, 60, 60, 22_050).unwrap();
        let mut chunked_voice = SwavPcmVoice::new(second_sample, 60, 60, 22_050).unwrap();

        let mut whole = [f64::NAN; 12];
        let written = whole_voice.render(&mut whole);
        assert_eq!(written, 8);
        assert_eq!(
            &whole[..8],
            &[
                1_000.0, 1_001.0, 1_001.0, 1_001.0, 1_001.0, 1_001.0, 1_001.0, 1_001.0
            ]
        );
        assert!(whole[8..].iter().all(|value| value.is_nan()));

        let mut chunked = Vec::new();
        for chunk_size in [3, 2, 7] {
            let mut chunk = [f64::NAN; 7];
            let written = chunked_voice.render(&mut chunk[..chunk_size]);
            chunked.extend_from_slice(&chunk[..written]);
            if written < chunk_size {
                break;
            }
        }
        assert_eq!(chunked, whole[..8]);
        assert!(chunked_voice.is_finished());
    }

    #[test]
    fn pcm8_voice_uses_signed_samples_and_expands_them_to_pcm16_scale() {
        let bytes = make_sample(
            SwavEncoding::Pcm8,
            false,
            22_050,
            0,
            1,
            &[0x80, 0x00, 0x7F, 0x40],
        );
        let sample = SwavSample::parse(&bytes).unwrap();
        let mut voice = SwavPcmVoice::new(sample, 60, 60, 22_050).unwrap();
        let mut output = [f64::NAN; 6];

        assert_eq!(voice.render(&mut output), 4);
        assert_eq!(&output[..4], &[-32_768.0, 0.0, 32_512.0, 16_384.0]);
        assert!(voice.is_finished());
    }

    #[test]
    fn rejects_zero_output_rate_and_excessive_pitch_step() {
        let bytes = make_sample(SwavEncoding::Pcm8, false, u16::MAX, 0, 1, &[0; 4]);
        let sample = SwavSample::parse(&bytes).unwrap();
        assert_eq!(
            SwavPcmVoice::new(sample, 60, 60, 0).unwrap_err(),
            SwavVoiceError::ZeroOutputSampleRate
        );

        let sample = SwavSample::parse(&bytes).unwrap();
        assert_eq!(
            SwavPcmVoice::new(sample, 0, 127, 1).unwrap_err(),
            SwavVoiceError::SourceStepOutOfRange
        );
    }

    #[test]
    fn empty_one_shot_sample_finishes_without_writing_output() {
        let bytes = make_sample(SwavEncoding::Pcm8, false, 22_050, 0, 0, &[]);
        let sample = SwavSample::parse(&bytes).unwrap();
        let mut voice = SwavPcmVoice::new(sample, 60, 60, 22_050).unwrap();
        let mut output = [42.0; 4];

        assert!(voice.is_finished());
        assert_eq!(voice.render(&mut output), 0);
        assert_eq!(output, [42.0; 4]);
    }
    #[test]
    fn pcm_voice_applies_envelope_and_observes_key_off_between_chunks() {
        let bytes = make_sample(
            SwavEncoding::Pcm16,
            false,
            48_000,
            0,
            2,
            &[0xE8, 0x03, 0xD0, 0x07, 0xB8, 0x0B, 0xA0, 0x0F],
        );
        let sample = SwavSample::parse(&bytes).unwrap();
        let mut voice = SwavPcmVoice::new(sample, 60, 60, 48_000).unwrap();
        let configuration = crate::PcmAdsrConfig::new(2, 0, 0.5, 2).unwrap();
        let mut envelope = PcmAdsrEnvelope::new(configuration);
        let mut output = [f64::NAN; 6];

        assert_eq!(
            voice.render_with_envelope(&mut output[..2], &mut envelope),
            2
        );
        assert_eq!(&output[..2], &[500.0, 2_000.0]);
        envelope.note_off();
        assert_eq!(
            voice.render_with_envelope(&mut output[2..], &mut envelope),
            2
        );
        assert_eq!(&output[..4], &[500.0, 2_000.0, 750.0, 0.0]);
        assert!(output[4..].iter().all(|value| value.is_nan()));
        assert!(envelope.is_finished());
        assert!(voice.is_finished());
    }
}
