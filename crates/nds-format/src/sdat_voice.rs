//! Criação de vozes renderizáveis a partir das notas resolvidas em SDAT.
//!
//! Esta camada aplica a transposição da trilha antes da criação da fonte.
//! PCM usa o original_key do NoteInfo como raiz da amostra; PSG usa a tecla
//! efetiva para calcular o timer quantizado de 16 bits do canal DS.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::{
    PcmAdsrEnvelope, PsgNoiseVoice, PsgSquareVoice, PsgVoiceError, SdatPsgKind, SdatResolvedNote,
    SdatTimelineNote, SwavPcmVoice, SwavVoiceError,
};

/// Tipo de fonte da voz criada para uma nota SDAT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SdatAudioVoiceKind {
    /// Amostra PCM decodificada incrementalmente de SWAV.
    Pcm,
    /// Oscilador retangular PSG.
    PsgSquare,
    /// Oscilador de ruído PSG.
    PsgNoise,
}

/// Erro ao converter uma nota SDAT resolvida em uma voz.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SdatVoiceError {
    /// A taxa de saída precisa ser maior que zero.
    ZeroOutputSampleRate,
    /// A soma da tecla SSEQ com a transposição saiu do intervalo 0..=127.
    EffectiveKeyOutOfRange {
        /// Tecla MIDI original do evento SSEQ.
        key: u8,
        /// Transposição da trilha no instante da nota.
        transpose: i16,
    },
    /// Uma nota SBNK quadrada não forneceu o seletor de duty.
    MissingSquareDuty,
    /// O cursor/voz PCM não pôde ser criado.
    Pcm(SwavVoiceError),
    /// O timer/voz PSG não pôde ser criado.
    Psg(PsgVoiceError),
}

impl Display for SdatVoiceError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroOutputSampleRate => {
                formatter.write_str("a taxa de saída da voz deve ser maior que zero")
            }
            Self::EffectiveKeyOutOfRange { key, transpose } => write!(
                formatter,
                "tecla SSEQ {key} com transposição {transpose} resulta fora de 0..=127"
            ),
            Self::MissingSquareDuty => {
                formatter.write_str("a definição SBNK PSG square não contém duty selector")
            }
            Self::Pcm(error) => write!(formatter, "não foi possível criar a voz PCM: {error}"),
            Self::Psg(error) => write!(formatter, "não foi possível criar a voz PSG: {error}"),
        }
    }
}

impl Error for SdatVoiceError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Pcm(error) => Some(error),
            Self::Psg(error) => Some(error),
            Self::ZeroOutputSampleRate
            | Self::EffectiveKeyOutOfRange { .. }
            | Self::MissingSquareDuty => None,
        }
    }
}

impl From<SwavVoiceError> for SdatVoiceError {
    fn from(error: SwavVoiceError) -> Self {
        Self::Pcm(error)
    }
}

impl From<PsgVoiceError> for SdatVoiceError {
    fn from(error: PsgVoiceError) -> Self {
        Self::Psg(error)
    }
}

/// Fonte de áudio incremental criada a partir de uma nota SSEQ resolvida.
#[derive(Debug, Clone)]
pub enum SdatAudioVoice<'a> {
    /// Voz PCM mono reamostrada de um sample SWAV.
    Pcm(SwavPcmVoice<'a>),
    /// Voz quadrada PSG mono, com timer de canal quantizado.
    Square(PsgSquareVoice),
    /// Voz de ruído PSG mono, com estado LFSR persistente.
    Noise(PsgNoiseVoice),
}

impl SdatAudioVoice<'_> {
    /// Tipo de fonte da voz.
    #[must_use]
    pub const fn kind(&self) -> SdatAudioVoiceKind {
        match self {
            Self::Pcm(_) => SdatAudioVoiceKind::Pcm,
            Self::Square(_) => SdatAudioVoiceKind::PsgSquare,
            Self::Noise(_) => SdatAudioVoiceKind::PsgNoise,
        }
    }

    /// Indica se a fonte chegou ao fim natural.
    ///
    /// PSG é uma fonte contínua e retorna false; seu término depende do
    /// sequenciador/envelope que ainda será integrado ao mixer.
    #[must_use]
    pub const fn is_finished(&self) -> bool {
        match self {
            Self::Pcm(voice) => voice.is_finished(),
            Self::Square(_) | Self::Noise(_) => false,
        }
    }

    /// Indica se a fonte é um dos geradores PSG contínuos.
    #[must_use]
    pub const fn is_psg(&self) -> bool {
        matches!(self, Self::Square(_) | Self::Noise(_))
    }

    /// Indica se a fonte permanece ativa até um key-off explícito.
    ///
    /// PSG é um gerador contínuo; PCM depende do flag loop do SWAV.
    #[must_use]
    pub const fn is_looping_source(&self) -> bool {
        match self {
            Self::Pcm(voice) => voice.is_looping(),
            Self::Square(_) | Self::Noise(_) => true,
        }
    }

    /// Duração natural em frames de saída para um sample PCM one-shot.
    ///
    /// PSG e PCM com loop não têm duração natural finita para este cálculo.
    #[must_use]
    pub fn natural_duration_frames(&self) -> Option<u64> {
        match self {
            Self::Pcm(voice) => voice.natural_duration_frames(),
            Self::Square(_) | Self::Noise(_) => None,
        }
    }

    /// Última amostra PCM depois que o cursor one-shot termina.
    #[must_use]
    pub const fn last_sample_value(&self) -> Option<f64> {
        match self {
            Self::Pcm(voice) => voice.last_sample_value(),
            Self::Square(_) | Self::Noise(_) => None,
        }
    }

    /// Renderiza frames mono na escala PCM16 representada por f64.
    ///
    /// O buffer não é limpo nem alterado depois do último frame one-shot PCM.
    /// A chamada não aloca memória; todo o estado permanece dentro da voz.
    pub fn render(&mut self, output: &mut [f64]) -> usize {
        match self {
            Self::Pcm(voice) => voice.render(output),
            Self::Square(voice) => voice.render(output),
            Self::Noise(voice) => voice.render(output),
        }
    }

    /// Retuna a fonte preservando o cursor, fase, envelope e estado do gerador.
    ///
    /// O mixer usa esta operação para Tie, no qual a próxima nota altera a
    /// tecla/velocidade da voz corrente sem iniciar outro ataque.
    pub fn set_midi_note(&mut self, midi_note: u8) -> Result<(), SdatVoiceError> {
        self.set_pitch_64(i32::from(midi_note) * 64)
    }

    /// Retuna a fonte em unidades de 1/64 de semitom, preservando seu estado.
    pub fn set_pitch_64(&mut self, pitch_64: i32) -> Result<(), SdatVoiceError> {
        match self {
            Self::Pcm(voice) => voice.set_pitch_64(pitch_64)?,
            Self::Square(voice) => voice.set_pitch_64(pitch_64)?,
            Self::Noise(voice) => voice.set_pitch_64(pitch_64)?,
        }
        Ok(())
    }

    /// Aplica uma envelope incremental à fonte PCM.
    ///
    /// Para PSG, o mixer futuro precisará aplicar o envelope por multiplicação
    /// do nível digital; este método retorna None para esses tipos.
    pub fn render_pcm_with_envelope(
        &mut self,
        output: &mut [f64],
        envelope: &mut PcmAdsrEnvelope,
    ) -> Option<usize> {
        match self {
            Self::Pcm(voice) => Some(voice.render_with_envelope(output, envelope)),
            Self::Square(_) | Self::Noise(_) => None,
        }
    }
}

impl<'a> SdatTimelineNote<'a> {
    /// Cria a fonte PCM/PSG correspondente à nota resolvida.
    ///
    /// A tecla efetiva é key + transpose e precisa continuar em 0..=127.
    /// PCM usa o original_key do NoteInfo como raiz da amostra. PSG deriva o
    /// timer da tecla efetiva e mantém a seleção de duty somente para Square.
    /// Os metadados de volume, pan, velocidade, ADSR e duração continuam na
    /// nota de origem para o mixer/sequenciador.
    ///
    /// # Errors
    ///
    /// Retorna erro para taxa zero, tecla efetiva fora do intervalo,
    /// metadados PSG inconsistentes, sample PCM inválido ou timer não
    /// representável pelo canal de som DS.
    pub fn create_voice(
        self,
        output_sample_rate: u32,
    ) -> Result<SdatAudioVoice<'a>, SdatVoiceError> {
        if output_sample_rate == 0 {
            return Err(SdatVoiceError::ZeroOutputSampleRate);
        }

        let effective_key = i16::from(self.key) + self.transpose;
        if !(0..=127).contains(&effective_key) {
            return Err(SdatVoiceError::EffectiveKeyOutOfRange {
                key: self.key,
                transpose: self.transpose,
            });
        }

        match self.resolved {
            SdatResolvedNote::Pcm {
                selection, sample, ..
            } => {
                let voice = SwavPcmVoice::new(
                    sample,
                    selection.note().base_note(),
                    effective_key as u8,
                    output_sample_rate,
                )?;
                Ok(SdatAudioVoice::Pcm(voice))
            }
            SdatResolvedNote::Psg { kind, duty, .. } => match kind {
                SdatPsgKind::Square => {
                    let duty_selector = duty.ok_or(SdatVoiceError::MissingSquareDuty)? & 0x0007;
                    let voice = PsgSquareVoice::for_midi_note(
                        output_sample_rate,
                        effective_key,
                        duty_selector,
                    )?;
                    Ok(SdatAudioVoice::Square(voice))
                }
                SdatPsgKind::Noise => {
                    let voice = PsgNoiseVoice::for_midi_note(output_sample_rate, effective_key)?;
                    Ok(SdatAudioVoice::Noise(voice))
                }
            },
        }
    }
}
