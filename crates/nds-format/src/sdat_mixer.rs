//! Mixer estéreo host para vozes SDAT PCM e PSG.
//!
//! O pan usa a curva linear centralizada em 64 do perfil de compatibilidade
//! DS: o centro preserva o nível nos dois canais e os extremos deslocam a voz.
//! A conversão do volume e dos bytes ADSR Nitro pertence à camada SDAT.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::{PcmAdsrEnvelope, SdatAudioVoice};

/// Capacidade inicial reservada para vozes do mixer host.
///
/// Não é um limite de polifonia: o driver DS possui 16 canais físicos,
/// mas o mixer host mantém uma voz por nota e pode ultrapassar esse número.
pub const SDAT_MIXER_INITIAL_VOICE_CAPACITY: usize = 16;

/// Erros de configuração e renderização do mixer SDAT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SdatMixerError {
    /// O ganho linear precisa ser finito e pertencer a 0..=1.
    GainOutOfRange,
    /// Pan precisa pertencer ao intervalo 0..=127.
    PanOutOfRange(u8),
    /// A saída estéreo intercalada precisa conter pares de amostras.
    OddStereoBufferLength,
    /// Não foi possível reservar espaço para uma nova voz.
    VoiceStorageAllocationFailed,
    /// O contador monotônico de handles esgotou seu domínio.
    VoiceHandleExhausted,
    /// Não foi possível retunar a fonte da voz ativa.
    VoiceRetuneFailed,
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
            Self::VoiceStorageAllocationFailed => {
                formatter.write_str("não foi possível reservar espaço para uma nova voz")
            }
            Self::VoiceHandleExhausted => {
                formatter.write_str("o contador de handles de voz foi esgotado")
            }
            Self::VoiceRetuneFailed => {
                formatter.write_str("não foi possível alterar a tecla da voz ativa")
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
    left_gain: f64,
    right_gain: f64,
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
        let pan_offset = (f64::from(pan) - 64.0) / 64.0;
        let left_gain = (1.0 - pan_offset).clamp(0.0, 1.0);
        let right_gain = (1.0 + pan_offset).clamp(0.0, 1.0);
        Ok(Self {
            gain,
            pan,
            left_gain,
            right_gain,
        })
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

    /// Retorna os mesmos parâmetros com o ganho multiplicado por um fator.
    ///
    /// O fator deve permanecer em 0..=1; valores fora do domínio são
    /// limitados para permitir controles de volume sem reconstruir a voz.
    #[must_use]
    pub fn scaled_gain(self, factor: f64) -> Self {
        let gain = self.gain * factor.clamp(0.0, 1.0);
        Self {
            gain,
            pan: self.pan,
            left_gain: self.left_gain,
            right_gain: self.right_gain,
        }
    }

    /// Ganho do canal esquerdo derivado do pan centralizado.
    #[must_use]
    pub const fn left_gain(self) -> f64 {
        self.left_gain
    }

    /// Ganho do canal direito derivado do pan centralizado.
    #[must_use]
    pub const fn right_gain(self) -> f64 {
        self.right_gain
    }
}

/// Identificador opaco e estável de uma voz enquanto ela pertence ao mixer.
///
/// Os identificadores são monotônicos e não são reutilizados durante a vida
/// do mixer. Um handle deixa de localizar uma voz depois que ela termina.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SdatVoiceHandle(u64);

#[cfg(test)]
impl SdatVoiceHandle {
    pub(crate) const fn for_test(value: u64) -> Self {
        Self(value)
    }
}

#[derive(Debug, Clone)]
struct MixerVoice<'a> {
    handle: SdatVoiceHandle,
    source: SdatAudioVoice<'a>,
    parameters: SdatMixParameters,
    envelope: Option<PcmAdsrEnvelope>,
    hold_pcm_tail: bool,
}

impl MixerVoice<'_> {
    fn is_finished(&self) -> bool {
        let source_finished = self.source.is_finished();
        let envelope_finished = self
            .envelope
            .as_ref()
            .is_some_and(PcmAdsrEnvelope::is_finished);
        if self.hold_pcm_tail {
            source_finished && envelope_finished
        } else {
            source_finished || envelope_finished
        }
    }
}

/// Mixer estéreo incremental de polifonia host expansível para vozes PCM/PSG.
///
/// O buffer de saída é intercalado L/R em escala PCM16 representada por f64.
/// O mixer soma as vozes em ordem de inserção e limita o resultado ao domínio
/// PCM16. Não aloca durante render; a alocação de capacidade ocorre ao inserir
/// uma voz. A arbitragem por prioridade do driver Nitro é separada e pertence
/// ao alocador dos canais físicos, não a este mixer host.
#[derive(Debug, Clone)]
pub struct SdatStereoMixer<'a> {
    voices: Vec<MixerVoice<'a>>,
    next_voice_id: u64,
}

impl Default for SdatStereoMixer<'_> {
    fn default() -> Self {
        Self {
            voices: Vec::with_capacity(SDAT_MIXER_INITIAL_VOICE_CAPACITY),
            next_voice_id: 1,
        }
    }
}

impl<'a> SdatStereoMixer<'a> {
    /// Cria um mixer vazio com capacidade inicial reservada para 16 vozes.
    ///
    /// O vetor cresce sob demanda; 16 é a quantidade de canais físicos do
    /// hardware DS, não um teto para a polifonia do mixer host.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Quantidade atual de vozes ativas.
    #[must_use]
    pub fn voice_count(&self) -> usize {
        self.voices.len()
    }

    /// Indica se um handle ainda está presente no mixer, inclusive durante release.
    #[must_use]
    pub fn contains_voice(&self, handle: SdatVoiceHandle) -> bool {
        self.voices.iter().any(|voice| voice.handle == handle)
    }

    /// Reserva antecipadamente espaço para vozes que serão iniciadas no render.
    ///
    /// O sequenciador chama este método durante a preparação da faixa, evitando
    /// alocações quando eventos SSEQ ativarem novas vozes no callback de áudio.
    ///
    /// # Errors
    ///
    /// Retorna erro se a reserva de memória falhar.
    pub fn reserve_additional_voices(&mut self, additional: usize) -> Result<(), SdatMixerError> {
        self.voices
            .try_reserve(additional)
            .map_err(|_| SdatMixerError::VoiceStorageAllocationFailed)
    }

    /// Atualiza ganho/pan de uma voz que continua ativa.
    ///
    /// O handle é validado para impedir que controles atrasados atinjam uma
    /// voz que reutilizou o mesmo slot lógico.
    pub fn set_voice_parameters(
        &mut self,
        handle: SdatVoiceHandle,
        parameters: SdatMixParameters,
    ) -> bool {
        let Some(voice) = self.voices.iter_mut().find(|voice| voice.handle == handle) else {
            return false;
        };
        voice.parameters = parameters;
        true
    }

    /// Retuna uma voz existente sem substituir seu handle ou reiniciar sua envelope.
    ///
    /// Retorna false quando o handle não pertence mais ao mixer. A fonte
    /// preserva o cursor/fase e só altera o passo de reprodução ou timer PSG.
    pub fn retune_voice(
        &mut self,
        handle: SdatVoiceHandle,
        midi_note: u8,
    ) -> Result<bool, SdatMixerError> {
        self.retune_pitch_64(handle, i32::from(midi_note) * 64)
    }

    /// Retuna uma fonte usando pitch em unidades de 1/64 de semitom.
    ///
    /// O handle, cursor, fase e envelope permanecem os mesmos.
    pub fn retune_pitch_64(
        &mut self,
        handle: SdatVoiceHandle,
        pitch_64: i32,
    ) -> Result<bool, SdatMixerError> {
        let Some(voice) = self.voices.iter_mut().find(|voice| voice.handle == handle) else {
            return Ok(false);
        };
        voice
            .source
            .set_pitch_64(pitch_64)
            .map_err(|_| SdatMixerError::VoiceRetuneFailed)?;
        Ok(true)
    }

    /// Fonte da voz para inspeção nos testes de integração do player.
    #[cfg(test)]
    pub(crate) fn voice_source(&self, handle: SdatVoiceHandle) -> Option<&SdatAudioVoice<'a>> {
        self.voices
            .iter()
            .find(|voice| voice.handle == handle)
            .map(|voice| &voice.source)
    }

    /// Ganho instantâneo da envelope da voz; 1.0 quando não há envelope.
    #[must_use]
    pub fn voice_envelope_gain(&self, handle: SdatVoiceHandle) -> Option<f64> {
        self.voices
            .iter()
            .find(|voice| voice.handle == handle)
            .map(|voice| {
                voice
                    .envelope
                    .as_ref()
                    .map_or(1.0, PcmAdsrEnvelope::current_level)
            })
    }

    /// Consulta os parâmetros efetivos de uma voz ativa.
    #[must_use]
    pub fn voice_parameters(&self, handle: SdatVoiceHandle) -> Option<SdatMixParameters> {
        self.voices
            .iter()
            .find(|voice| voice.handle == handle)
            .map(|voice| voice.parameters)
    }

    /// Interrompe imediatamente uma voz, sem iniciar a fase ADSR de release.
    ///
    /// É usado por notas cujo NoteInfo desabilita release e por desligamentos
    /// explícitos do player. Retorna false se o handle já não estiver ativo.
    pub fn stop_voice(&mut self, handle: SdatVoiceHandle) -> bool {
        let Some(index) = self.voices.iter().position(|voice| voice.handle == handle) else {
            return false;
        };
        self.voices.remove(index);
        true
    }

    /// Insere uma voz com controles host explícitos e sem envelope.
    ///
    /// Retorna apenas o resultado da inserção; use push_voice_with_handle
    /// quando o sequenciador precisar endereçar o key-off individualmente.
    ///
    /// # Errors
    ///
    /// Retorna erro se a reserva de memória falhar ou os handles se esgotarem.
    pub fn push_voice(
        &mut self,
        source: SdatAudioVoice<'a>,
        parameters: SdatMixParameters,
    ) -> Result<(), SdatMixerError> {
        self.push_voice_with_handle(source, parameters).map(|_| ())
    }

    /// Insere uma voz e devolve seu handle estável.
    ///
    /// A voz não recebe envelope; seu fim natural depende da fonte.
    pub fn push_voice_with_handle(
        &mut self,
        source: SdatAudioVoice<'a>,
        parameters: SdatMixParameters,
    ) -> Result<SdatVoiceHandle, SdatMixerError> {
        self.push_voice_with_envelope_and_handle(source, parameters, None)
    }

    /// Insere uma voz com envelope host opcional, sem expor seu handle.
    ///
    /// A envelope é aplicada igualmente a PCM e PSG. Ela deve ser criada a
    /// partir de tempos já convertidos para frames; os bytes ADSR Nitro brutos
    /// não são convertidos automaticamente por esta API.
    pub fn push_voice_with_envelope(
        &mut self,
        source: SdatAudioVoice<'a>,
        parameters: SdatMixParameters,
        envelope: Option<PcmAdsrEnvelope>,
    ) -> Result<(), SdatMixerError> {
        self.push_voice_with_envelope_and_handle(source, parameters, envelope)
            .map(|_| ())
    }

    /// Insere uma voz com envelope e devolve o handle para controlar seu key-off.
    ///
    /// A reserva de memória acontece somente durante a inserção, nunca no render.
    ///
    /// # Errors
    ///
    /// Retorna erro se a reserva de memória falhar ou os handles se esgotarem.
    pub fn push_voice_with_envelope_and_handle(
        &mut self,
        source: SdatAudioVoice<'a>,
        parameters: SdatMixParameters,
        envelope: Option<PcmAdsrEnvelope>,
    ) -> Result<SdatVoiceHandle, SdatMixerError> {
        self.voices
            .try_reserve(1)
            .map_err(|_| SdatMixerError::VoiceStorageAllocationFailed)?;
        let next_voice_id = self
            .next_voice_id
            .checked_add(1)
            .ok_or(SdatMixerError::VoiceHandleExhausted)?;
        let handle = SdatVoiceHandle(self.next_voice_id);
        self.next_voice_id = next_voice_id;
        let hold_pcm_tail = source.natural_duration_frames().is_some() && envelope.is_some();
        self.voices.push(MixerVoice {
            handle,
            source,
            parameters,
            envelope,
            hold_pcm_tail,
        });
        Ok(handle)
    }

    /// Envia key-off somente à envelope da voz identificada.
    ///
    /// Retorna false quando o handle já terminou ou não pertence a este mixer.
    /// Uma voz sem envelope permanece contínua; o chamador precisa criar a
    /// envelope quando deseja controlar sua liberação.
    pub fn note_off(&mut self, handle: SdatVoiceHandle) -> bool {
        let Some(voice) = self.voices.iter_mut().find(|voice| voice.handle == handle) else {
            return false;
        };
        if let Some(envelope) = &mut voice.envelope {
            envelope.note_off();
        }
        true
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

    /// Renderiza e substitui o buffer, saturando a saída ao domínio PCM16.
    ///
    /// Este é o modo standalone: limpa o buffer antes da soma e limita cada
    /// frame depois de misturar as vozes deste mixer.
    pub fn render(&mut self, output_stereo: &mut [f64]) -> Result<usize, SdatMixerError> {
        self.render_internal(output_stereo, true, true)
    }

    /// Soma as vozes deste mixer ao buffer existente, sem limpar nem saturar.
    ///
    /// Permite que um agregador renderize vários mixers no mesmo buffer e faça
    /// uma única saturação PCM16 depois da soma global. O chamador deve limpar
    /// o buffer antes do primeiro mixer e limitar os valores ao finalizar.
    ///
    /// O buffer contém amostras estéreo intercaladas em escala PCM16/f64.
    /// Não aloca durante a renderização.
    ///
    /// # Errors
    ///
    /// Retorna erro se o buffer estéreo tiver comprimento ímpar.
    pub fn render_accumulate(
        &mut self,
        output_stereo: &mut [f64],
    ) -> Result<usize, SdatMixerError> {
        self.render_internal(output_stereo, false, false)
    }

    fn render_internal(
        &mut self,
        output_stereo: &mut [f64],
        clear_output: bool,
        clip_output: bool,
    ) -> Result<usize, SdatMixerError> {
        if !output_stereo.len().is_multiple_of(2) {
            return Err(SdatMixerError::OddStereoBufferLength);
        }

        self.voices.retain(|voice| !voice.is_finished());
        if clear_output {
            output_stereo.fill(0.0);
        }
        let frames = output_stereo.len() / 2;
        let mut mono = [0.0_f64; 1];

        for frame in 0..frames {
            let mut left = output_stereo[frame * 2];
            let mut right = output_stereo[frame * 2 + 1];

            for voice in &mut self.voices {
                mono[0] = 0.0;
                if voice.source.render(&mut mono) == 0 {
                    if !voice.hold_pcm_tail {
                        continue;
                    }
                    mono[0] = voice.source.last_sample_value().unwrap_or(0.0);
                }

                let envelope_gain = voice
                    .envelope
                    .as_mut()
                    .map_or(1.0, PcmAdsrEnvelope::next_gain);
                // Mesmo em silêncio, a fonte e a envelope avançam para que
                // o relógio da voz permaneça sincronizado com o sequenciador.
                if voice.parameters.gain == 0.0 || envelope_gain == 0.0 {
                    continue;
                }
                let sample = mono[0] * voice.parameters.gain * envelope_gain;
                if sample != 0.0 {
                    left += sample * voice.parameters.left_gain;
                    right += sample * voice.parameters.right_gain;
                }
            }

            if clip_output {
                left = left.clamp(-32_768.0, 32_767.0);
                right = right.clamp(-32_768.0, 32_767.0);
            }
            output_stereo[frame * 2] = left;
            output_stereo[frame * 2 + 1] = right;
        }

        self.voices.retain(|voice| !voice.is_finished());
        Ok(frames)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PcmAdsrConfig, PsgSquareVoice};

    fn constant_low_voice() -> SdatAudioVoice<'static> {
        SdatAudioVoice::Square(PsgSquareVoice::new(32_768, 440.0 * 8.0, 7).expect("PSG válido"))
    }

    #[test]
    fn retunes_an_existing_voice_without_changing_its_handle() {
        let source = SdatAudioVoice::Square(PsgSquareVoice::for_midi_note(32_768, 69, 3).unwrap());
        let mut mixer = SdatStereoMixer::new();
        let handle = mixer
            .push_voice_with_handle(source, SdatMixParameters::new(1.0, 64).unwrap())
            .unwrap();

        assert!(mixer.retune_voice(handle, 81).unwrap());
        assert!(mixer.contains_voice(handle));
        assert!(
            !mixer
                .retune_voice(SdatVoiceHandle::for_test(u64::MAX), 81)
                .unwrap()
        );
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
        assert_eq!(right_output, [-32_767.0 / 64.0, -32_767.0]);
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
        assert_eq!(mixer.voice_count(), 0);
    }

    #[test]
    fn key_off_targets_one_voice_and_finished_envelopes_release_their_slots() {
        let envelope =
            || PcmAdsrEnvelope::new(PcmAdsrConfig::new(0, 0, 1.0, 1).expect("ADSR válida"));
        let mut mixer = SdatStereoMixer::new();
        let parameters = SdatMixParameters::new(1.0, 0).unwrap();
        let first = mixer
            .push_voice_with_envelope_and_handle(constant_low_voice(), parameters, Some(envelope()))
            .unwrap();
        let second = mixer
            .push_voice_with_envelope_and_handle(constant_low_voice(), parameters, Some(envelope()))
            .unwrap();

        assert_ne!(first, second);
        assert!(mixer.note_off(first));
        assert!(!mixer.note_off(SdatVoiceHandle(u64::MAX)));

        let mut first_frame = [0.0; 2];
        mixer.render(&mut first_frame).unwrap();
        assert_eq!(first_frame, [-32_767.0, 0.0]);
        assert_eq!(mixer.voice_count(), 1);
        assert!(!mixer.note_off(first));
        assert!(mixer.note_off(second));

        let mut second_frame = [1.0; 2];
        mixer.render(&mut second_frame).unwrap();
        assert_eq!(second_frame, [0.0, 0.0]);
        assert_eq!(mixer.voice_count(), 0);
    }

    #[test]
    fn rejects_odd_buffers_and_invalid_parameters_but_allows_more_than_sixteen_voices() {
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

        for _ in 0..19 {
            mixer
                .push_voice(
                    constant_low_voice(),
                    SdatMixParameters::new(1.0, 64).unwrap(),
                )
                .unwrap();
        }
        assert_eq!(mixer.voice_count(), 19);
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

#[cfg(test)]
mod centered_pan_tests {
    use super::*;
    use crate::PsgSquareVoice;

    #[test]
    fn center_pan_preserves_full_level_on_both_channels() {
        let parameters = SdatMixParameters::new(1.0, 64).unwrap();
        assert_eq!(parameters.left_gain(), 1.0);
        assert_eq!(parameters.right_gain(), 1.0);

        let source = SdatAudioVoice::Square(PsgSquareVoice::new(32_768, 440.0 * 8.0, 7).unwrap());
        let mut mixer = SdatStereoMixer::new();
        mixer.push_voice(source, parameters).unwrap();
        let mut output = [0.0; 2];
        mixer.render(&mut output).unwrap();
        assert_eq!(output, [-32_767.0, -32_767.0]);
    }

    #[test]
    fn pan_extremes_follow_centered_hardware_curve() {
        let left = SdatMixParameters::new(1.0, 0).unwrap();
        let center = SdatMixParameters::new(1.0, 64).unwrap();
        let right = SdatMixParameters::new(1.0, 127).unwrap();
        assert_eq!((left.left_gain(), left.right_gain()), (1.0, 0.0));
        assert_eq!((center.left_gain(), center.right_gain()), (1.0, 1.0));
        assert_eq!((right.left_gain(), right.right_gain()), (1.0 / 64.0, 1.0));
    }
}

#[cfg(test)]
mod accumulation_tests {
    use super::*;
    use crate::PsgSquareVoice;

    fn constant_voice() -> SdatAudioVoice<'static> {
        SdatAudioVoice::Square(PsgSquareVoice::new(32_768, 440.0 * 8.0, 7).unwrap())
    }

    #[test]
    fn accumulation_preserves_existing_samples_and_does_not_clip() {
        let mut mixer = SdatStereoMixer::new();
        let parameters = SdatMixParameters::new(1.0, 64).unwrap();
        mixer.push_voice(constant_voice(), parameters).unwrap();
        mixer.push_voice(constant_voice(), parameters).unwrap();

        let mut output = [100.0, 200.0];
        assert_eq!(mixer.render_accumulate(&mut output), Ok(1));
        assert_eq!(output, [-65_434.0, -65_334.0]);
    }

    #[test]
    fn accumulation_rejects_odd_buffers_without_mutating_them() {
        let mut mixer = SdatStereoMixer::new();
        let mut output = [12.0, 34.0, 56.0];
        assert_eq!(
            mixer.render_accumulate(&mut output),
            Err(SdatMixerError::OddStereoBufferLength)
        );
        assert_eq!(output, [12.0, 34.0, 56.0]);
    }
}
