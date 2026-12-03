//! Mixer estéreo host para vozes SDAT PCM e PSG.
//!
//! Os controles recebidos são valores normalizados do host. A conversão dos
//! bytes de volume/pan/ADSR Nitro para esses controles permanece separada e
//! não é inferida aqui sem uma tabela de compatibilidade validada.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::{PcmAdsrEnvelope, SdatAudioVoice};

/// Quantidade máxima de vozes simultâneas mantidas pelo mixer host.
pub const SDAT_MIXER_MAX_VOICES: usize = 16;

/// Erros de configuração e renderização do mixer SDAT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SdatMixerError {
    /// O ganho linear precisa ser finito e pertencer a 0..=1.
    GainOutOfRange,
    /// Pan precisa pertencer ao intervalo 0..=127.
    PanOutOfRange(u8),
    /// A saída estéreo intercalada precisa conter pares de amostras.
    OddStereoBufferLength,
    /// O mixer já contém o limite de vozes.
    VoiceCapacityReached,
}

impl Display for SdatMixerError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::GainOutOfRange => formatter.write_str("ganho linear deve estar entre 0 e 1"),
            Self::PanOutOfRange(pan) => {
                write!(formatter, "pan {pan} fora do intervalo 0..=127")
            }
            Self::OddStereoBufferLength => {
                formatter.write_str("o buffer estéreo deve conter pares de amostras")
            }
            Self::VoiceCapacityReached => {
                write!(formatter, "o mixer atingiu {SDAT_MIXER_MAX_VOICES} vozes")
            }
        }
    }
}

impl Error for SdatMixerError {}

/// Ganho linear e pan normalizados para uma voz do host.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SdatMixParameters {
    gain: f64,
    pan: u8,
}

impl SdatMixParameters {
    /// Cria parâmetros explícitos de ganho e pan.
    ///
    /// Ganho 0 silencia a voz; ganho 1 preserva sua amplitude. Pan 0 é
    /// totalmente esquerdo, 64 é aproximadamente central e 127 é direito.
    ///
    /// # Errors
    ///
    /// Retorna erro para ganho não finito/fora de 0..=1 ou pan acima de 127.
    pub fn new(gain: f64, pan: u8) -> Result<Self, SdatMixerError> {
        if !gain.is_finite() || !(0.0..=1.0).contains(&gain) {
            return Err(SdatMixerError::GainOutOfRange);
        }
        if pan > 127 {
            return Err(SdatMixerError::PanOutOfRange(pan));
        }
        Ok(Self { gain, pan })
    }

    /// Ganho linear validado.
    #[must_use]
    pub const fn gain(self) -> f64 {
        self.gain
    }

    /// Pan validado no intervalo 0..=127.
    #[must_use]
    pub const fn pan(self) -> u8 {
        self.pan
    }
}

#[derive(Debug, Clone)]
struct MixerVoice<'a> {
    source: SdatAudioVoice<'a>,
    parameters: SdatMixParameters,
    envelope: Option<PcmAdsrEnvelope>,
}

/// Mixer estéreo incremental de até 16 vozes PCM/PSG.
///
/// O buffer de saída é intercalado L/R em escala PCM16 representada por f64.
/// O mixer soma as vozes em ordem de inserção e limita o resultado ao domínio
/// PCM16. Não aloca durante render; a alocação de capacidade ocorre ao inserir
/// uma voz. A arbitragem por prioridade do driver Nitro ainda é uma etapa
/// separada: quando cheio, este mixer rejeita novas vozes explicitamente.
#[derive(Debug, Clone, Default)]
pub struct SdatStereoMixer<'a> {
    voices: Vec<MixerVoice<'a>>,
}

impl<'a> SdatStereoMixer<'a> {
    /// Cria um mixer vazio.
    #[must_use]
    pub fn new() -> Self {
        Self {
            voices: Vec::with_capacity(SDAT_MIXER_MAX_VOICES),
        }
    }

    /// Quantidade atual de vozes ativas.
    #[must_use]
    pub fn voice_count(&self) -> usize {
        self.voices.len()
    }

    /// Insere uma voz com controles host explícitos e sem envelope.
    ///
    /// # Errors
    ///
    /// Retorna erro quando o limite de 16 vozes foi atingido.
    pub fn push_voice(
        &mut self,
        source: SdatAudioVoice<'a>,
        parameters: SdatMixParameters,
    ) -> Result<(), SdatMixerError> {
        self.push_voice_with_envelope(source, parameters, None)
    }

    /// Insere uma voz com envelope host opcional.
    ///
    /// A envelope é aplicada igualmente a PCM e PSG. Ela deve ser criada a
    /// partir de tempos já convertidos para frames; os bytes ADSR Nitro brutos
    /// não são convertidos automaticamente por esta API.
    ///
    /// # Errors
    ///
    /// Retorna erro quando o limite de 16 vozes foi atingido.
    pub fn push_voice_with_envelope(
        &mut self,
        source: SdatAudioVoice<'a>,
        parameters: SdatMixParameters,
        envelope: Option<PcmAdsrEnvelope>,
    ) -> Result<(), SdatMixerError> {
        if self.voices.len() == SDAT_MIXER_MAX_VOICES {
            return Err(SdatMixerError::VoiceCapacityReached);
        }
        self.voices.push(MixerVoice {
            source,
            parameters,
            envelope,
        });
        Ok(())
    }

    /// Envia key-off a todas as envelopes das vozes ativas.
    ///
    /// O sequenciador pode dividir o render exatamente no frame de key-off e
    /// chamar este método antes do bloco seguinte.
    pub fn note_off_all(&mut self) {
        for voice in &mut self.voices {
            if let Some(envelope) = &mut voice.envelope {
                envelope.note_off();
            }
        }
    }

    /// Renderiza frames estéreo intercalados e devolve a quantidade de frames.
    ///
    /// O buffer é limpo antes da soma. A saída é saturada em PCM16; vozes PCM
    /// one-shot que terminam são removidas depois de contribuir com seu último
    /// frame. A ordem de soma é a ordem de inserção, para manter determinismo.
    ///
    /// # Errors
    ///
    /// Retorna erro se o buffer tiver comprimento ímpar.
    pub fn render(&mut self, output_stereo: &mut [f64]) -> Result<usize, SdatMixerError> {
        if output_stereo.len() % 2 != 0 {
            return Err(SdatMixerError::OddStereoBufferLength);
        }

        output_stereo.fill(0.0);
        let frames = output_stereo.len() / 2;
        let mut mono = [0.0_f64; 1];

        for frame in 0..frames {
            let mut left = 0.0;
            let mut right = 0.0;

            for voice in &mut self.voices {
                mono[0] = 0.0;
                if voice.source.render(&mut mono) == 0 {
                    continue;
                }

                let envelope_gain = voice
                    .envelope
                    .as_mut()
                    .map_or(1.0, PcmAdsrEnvelope::next_gain);
                let sample = mono[0] * voice.parameters.gain * envelope_gain;
                let pan = f64::from(voice.parameters.pan) / 127.0;
                left += sample * (1.0 - pan);
                right += sample * pan;
            }

            output_stereo[frame * 2] = left.clamp(-32_768.0, 32_767.0);
            output_stereo[frame * 2 + 1] = right.clamp(-32_768.0, 32_767.0);
            self.voices.retain(|voice| !voice.source.is_finished());
        }

        Ok(frames)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PcmAdsrConfig, PsgSquareVoice};

    fn constant_low_voice() -> SdatAudioVoice<'static> {
        SdatAudioVoice::Square(
            PsgSquareVoice::new(32_768, 440.0 * 8.0, 7).expect("PSG válido"),
        )
    }

    #[test]
    fn pans_a_voice_to_the_left_and_right_channels() {
        let mut left = SdatStereoMixer::new();
        left.push_voice(
            constant_low_voice(),
            SdatMixParameters::new(1.0, 0).unwrap(),
        )
        .unwrap();
        let mut left_output = [0.0; 4];
        assert_eq!(left.render(&mut left_output), Ok(2));
        assert_eq!(left_output, [-32_767.0, 0.0, -32_767.0, 0.0]);

        let mut right = SdatStereoMixer::new();
        right
            .push_voice(
                constant_low_voice(),
                SdatMixParameters::new(1.0, 127).unwrap(),
            )
            .unwrap();
        let mut right_output = [0.0; 2];
        right.render(&mut right_output).unwrap();
        assert_eq!(right_output, [0.0, -32_767.0]);
    }

    #[test]
    fn applies_host_envelope_to_psg_and_keeps_state_between_blocks() {
        let config = PcmAdsrConfig::new(2, 0, 1.0, 2).unwrap();
        let mut mixer = SdatStereoMixer::new();
        mixer
            .push_voice_with_envelope(
                constant_low_voice(),
                SdatMixParameters::new(1.0, 0).unwrap(),
                Some(PcmAdsrEnvelope::new(config)),
            )
            .unwrap();

        let mut first = [0.0; 2];
        mixer.render(&mut first).unwrap();
        assert_eq!(first, [-16_383.5, 0.0]);

        mixer.note_off_all();
        let mut second = [0.0; 4];
        mixer.render(&mut second).unwrap();
        assert_eq!(second, [-8_191.75, 0.0, 0.0, 0.0]);
        assert_eq!(mixer.voice_count(), 1);
    }

    #[test]
    fn rejects_odd_buffers_invalid_parameters_and_more_than_sixteen_voices() {
        assert_eq!(
            SdatMixParameters::new(f64::NAN, 64),
            Err(SdatMixerError::GainOutOfRange)
        );
        assert_eq!(
            SdatMixParameters::new(1.0, 128),
            Err(SdatMixerError::PanOutOfRange(128))
        );

        let mut mixer = SdatStereoMixer::new();
        let mut odd = [99.0; 3];
        assert_eq!(
            mixer.render(&mut odd),
            Err(SdatMixerError::OddStereoBufferLength)
        );
        assert_eq!(odd, [99.0; 3]);

        for _ in 0..SDAT_MIXER_MAX_VOICES {
            mixer
                .push_voice(
                    constant_low_voice(),
                    SdatMixParameters::new(1.0, 64).unwrap(),
                )
                .unwrap();
        }
        assert_eq!(
            mixer.push_voice(
                constant_low_voice(),
                SdatMixParameters::new(1.0, 64).unwrap()
            ),
            Err(SdatMixerError::VoiceCapacityReached)
        );
    }

    #[test]
    fn clips_the_sum_of_multiple_voices_to_pcm16() {
        let mut mixer = SdatStereoMixer::new();
        for _ in 0..2 {
            mixer
                .push_voice(
                    constant_low_voice(),
                    SdatMixParameters::new(1.0, 0).unwrap(),
                )
                .unwrap();
        }
        let mut output = [0.0; 2];
        mixer.render(&mut output).unwrap();
        assert_eq!(output, [-32_768.0, 0.0]);
    }
}
