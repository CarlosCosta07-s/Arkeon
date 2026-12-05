//! Envelope ADSR de amplitude aplicado a amostras PCM em frames de saída.
//!
//! Os tempos já chegam expressos em frames. A conversão dos bytes SBNK e dos
//! overrides SSEQ para tempos/curvas do driver DS permanece numa camada própria
//! e só deve ser ligada após validação da tabela de conversão correspondente.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Erro ao construir uma configuração ADSR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PcmAdsrError {
    /// O nível de sustentação deve ser finito e estar entre 0 e 1.
    SustainLevelOutOfRange,
}

impl Display for PcmAdsrError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::SustainLevelOutOfRange => {
                formatter.write_str("o nível de sustain ADSR deve estar entre 0 e 1")
            }
        }
    }
}

impl Error for PcmAdsrError {}

/// Tempos e nível de uma envelope ADSR, com tempos expressos em frames.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PcmAdsrConfig {
    attack_frames: u64,
    decay_frames: u64,
    sustain_level: f64,
    release_frames: Option<u64>,
}

impl PcmAdsrConfig {
    /// Cria uma configuração ADSR validada.
    ///
    /// Durações zero representam transições instantâneas. O sustain é uma
    /// fração linear de amplitude entre silêncio (0) e amplitude máxima (1).
    ///
    /// # Errors
    ///
    /// Retorna erro se o sustain não for finito ou não pertencer ao intervalo de 0 a 1.
    pub fn new(
        attack_frames: u64,
        decay_frames: u64,
        sustain_level: f64,
        release_frames: u64,
    ) -> Result<Self, PcmAdsrError> {
        if !sustain_level.is_finite() || !(0.0..=1.0).contains(&sustain_level) {
            return Err(PcmAdsrError::SustainLevelOutOfRange);
        }

        Ok(Self {
            attack_frames,
            decay_frames,
            sustain_level,
            release_frames: Some(release_frames),
        })
    }

    /// Cria uma envelope que não inicia release após key-off.
    pub fn without_release(
        attack_frames: u64,
        decay_frames: u64,
        sustain_level: f64,
    ) -> Result<Self, PcmAdsrError> {
        if !sustain_level.is_finite() || !(0.0..=1.0).contains(&sustain_level) {
            return Err(PcmAdsrError::SustainLevelOutOfRange);
        }
        Ok(Self {
            attack_frames,
            decay_frames,
            sustain_level,
            release_frames: None,
        })
    }

    /// Quantidade de frames da fase de ataque.
    #[must_use]
    pub const fn attack_frames(self) -> u64 {
        self.attack_frames
    }

    /// Quantidade de frames da fase de decaimento.
    #[must_use]
    pub const fn decay_frames(self) -> u64 {
        self.decay_frames
    }

    /// Nível linear mantido durante a sustentação, entre 0 e 1.
    #[must_use]
    pub const fn sustain_level(self) -> f64 {
        self.sustain_level
    }

    /// Quantidade de frames da fase de liberação após key-off.
    #[must_use]
    pub const fn release_frames(self) -> Option<u64> {
        self.release_frames
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum EnvelopeStage {
    Attack { elapsed: u64 },
    Decay { elapsed: u64 },
    Sustain,
    Release { start_level: f64, elapsed: u64 },
    Finished,
}

/// Estado incremental de uma envelope ADSR para uma voz PCM.
///
/// O início da voz é silencioso. Cada chamada de next_gain avança exatamente
/// um frame; note_off inicia release no nível atual e é idempotente. Renderizar
/// em blocos diferentes produz a mesma sequência de ganhos.
#[derive(Debug, Clone, PartialEq)]
pub struct PcmAdsrEnvelope {
    config: PcmAdsrConfig,
    stage: EnvelopeStage,
    current_level: f64,
}

impl PcmAdsrEnvelope {
    /// Nível linear instantâneo da envelope (0..=1).
    #[must_use]
    pub const fn current_level(&self) -> f64 {
        self.current_level
    }

    /// Cria uma envelope no início da fase de ataque.
    #[must_use]
    pub const fn new(config: PcmAdsrConfig) -> Self {
        Self {
            config,
            stage: EnvelopeStage::Attack { elapsed: 0 },
            current_level: 0.0,
        }
    }

    /// Configuração imutável usada pela envelope.
    #[must_use]
    pub const fn config(&self) -> PcmAdsrConfig {
        self.config
    }

    /// Nível linear correspondente ao último frame produzido.
    #[must_use]
    pub const fn current_level(&self) -> f64 {
        self.current_level
    }

    /// Indica se a fase de release terminou e a saída ficou em silêncio.
    #[must_use]
    pub const fn is_finished(&self) -> bool {
        matches!(self.stage, EnvelopeStage::Finished)
    }

    /// Gera o ganho linear do próximo frame e avança uma etapa.
    #[must_use]
    pub fn next_gain(&mut self) -> f64 {
        self.skip_empty_stages();

        match self.stage {
            EnvelopeStage::Attack { elapsed } => {
                let next = elapsed.saturating_add(1).min(self.config.attack_frames);
                self.current_level = next as f64 / self.config.attack_frames as f64;
                self.stage = if next == self.config.attack_frames {
                    EnvelopeStage::Decay { elapsed: 0 }
                } else {
                    EnvelopeStage::Attack { elapsed: next }
                };
            }
            EnvelopeStage::Decay { elapsed } => {
                let next = elapsed.saturating_add(1).min(self.config.decay_frames);
                let progress = next as f64 / self.config.decay_frames as f64;
                self.current_level = 1.0 + (self.config.sustain_level - 1.0) * progress;
                self.stage = if next == self.config.decay_frames {
                    self.current_level = self.config.sustain_level;
                    EnvelopeStage::Sustain
                } else {
                    EnvelopeStage::Decay { elapsed: next }
                };
            }
            EnvelopeStage::Sustain => {
                self.current_level = self.config.sustain_level;
            }
            EnvelopeStage::Release {
                start_level,
                elapsed,
            } => {
                let release_frames = self
                    .config
                    .release_frames
                    .expect("release stage requires a duration");
                let next = elapsed.saturating_add(1).min(release_frames);
                let remaining = 1.0 - next as f64 / release_frames as f64;
                self.current_level = start_level * remaining;
                self.stage = if next == release_frames {
                    self.current_level = 0.0;
                    EnvelopeStage::Finished
                } else {
                    EnvelopeStage::Release {
                        start_level,
                        elapsed: next,
                    }
                };
            }
            EnvelopeStage::Finished => {
                self.current_level = 0.0;
            }
        }

        self.current_level
    }

    /// Inicia a liberação no nível atual.
    ///
    /// Deve ser chamado no frame de key-off calculado pela linha do tempo SSEQ.
    /// Chamadas repetidas não reiniciam nem prolongam a fase de release.
    pub fn note_off(&mut self) {
        if self.config.release_frames.is_none()
            || matches!(
                self.stage,
                EnvelopeStage::Release { .. } | EnvelopeStage::Finished
            )
        {
            return;
        }

        self.skip_empty_stages();
        if self.current_level <= 0.0 || self.config.release_frames == Some(0) {
            self.current_level = 0.0;
            self.stage = EnvelopeStage::Finished;
        } else {
            self.stage = EnvelopeStage::Release {
                start_level: self.current_level,
                elapsed: 0,
            };
        }
    }

    /// Multiplica cada frame do buffer pelo próximo ganho da envelope.
    pub fn apply(&mut self, samples: &mut [f64]) {
        for sample in samples {
            *sample *= self.next_gain();
        }
    }

    fn skip_empty_stages(&mut self) {
        loop {
            match self.stage {
                EnvelopeStage::Attack { .. } if self.config.attack_frames == 0 => {
                    self.current_level = 1.0;
                    self.stage = EnvelopeStage::Decay { elapsed: 0 };
                }
                EnvelopeStage::Decay { .. } if self.config.decay_frames == 0 => {
                    self.current_level = self.config.sustain_level;
                    self.stage = EnvelopeStage::Sustain;
                }
                EnvelopeStage::Release { .. } if self.config.release_frames == Some(0) => {
                    self.current_level = 0.0;
                    self.stage = EnvelopeStage::Finished;
                }
                _ => break,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(attack: u64, decay: u64, sustain: f64, release: u64) -> PcmAdsrConfig {
        PcmAdsrConfig::new(attack, decay, sustain, release).expect("configuração válida")
    }

    #[test]
    fn attack_decay_sustain_and_release_follow_frame_durations() {
        let mut envelope = PcmAdsrEnvelope::new(config(4, 2, 0.5, 4));

        let before_key_off: Vec<f64> = (0..7).map(|_| envelope.next_gain()).collect();
        assert_eq!(before_key_off, [0.25, 0.5, 0.75, 1.0, 0.75, 0.5, 0.5]);
        assert_eq!(envelope.current_level(), 0.5);

        envelope.note_off();
        let after_key_off: Vec<f64> = (0..4).map(|_| envelope.next_gain()).collect();
        assert_eq!(after_key_off, [0.375, 0.25, 0.125, 0.0]);
        assert!(envelope.is_finished());
        assert_eq!(envelope.next_gain(), 0.0);
    }

    #[test]
    fn zero_length_stages_are_immediate_and_keep_sustain_level() {
        let mut envelope = PcmAdsrEnvelope::new(config(0, 0, 0.25, 0));

        assert_eq!(envelope.next_gain(), 0.25);
        envelope.note_off();
        assert!(envelope.is_finished());
        assert_eq!(envelope.next_gain(), 0.0);
    }

    #[test]
    fn key_off_during_attack_releases_from_the_current_level() {
        let mut envelope = PcmAdsrEnvelope::new(config(8, 3, 0.4, 2));

        assert_eq!(envelope.next_gain(), 0.125);
        assert_eq!(envelope.next_gain(), 0.25);
        envelope.note_off();

        assert_eq!(envelope.next_gain(), 0.125);
        assert_eq!(envelope.next_gain(), 0.0);
        assert!(envelope.is_finished());
    }

    #[test]
    fn repeated_key_off_does_not_restart_release() {
        let mut envelope = PcmAdsrEnvelope::new(config(0, 0, 0.75, 4));
        assert_eq!(envelope.next_gain(), 0.75);
        envelope.note_off();
        assert_eq!(envelope.next_gain(), 0.5625);
        envelope.note_off();
        assert_eq!(envelope.next_gain(), 0.375);
    }

    #[test]
    fn block_partition_does_not_change_envelope_gains() {
        let configuration = config(3, 4, 0.35, 5);
        let mut whole_envelope = PcmAdsrEnvelope::new(configuration);
        let mut chunked_envelope = PcmAdsrEnvelope::new(configuration);

        let mut whole = [1.0; 24];
        whole_envelope.apply(&mut whole[..16]);
        whole_envelope.note_off();
        whole_envelope.apply(&mut whole[16..]);

        let mut chunked = [1.0; 24];
        for (start, end) in [(0, 2), (2, 7), (7, 11), (11, 16)] {
            chunked_envelope.apply(&mut chunked[start..end]);
        }
        chunked_envelope.note_off();
        for (start, end) in [(16, 18), (18, 24)] {
            chunked_envelope.apply(&mut chunked[start..end]);
        }
        assert_eq!(chunked, whole);
    }

    #[test]
    fn rejects_non_finite_and_out_of_range_sustain_levels() {
        for sustain in [f64::NAN, f64::INFINITY, -0.01, 1.01] {
            assert_eq!(
                PcmAdsrConfig::new(1, 1, sustain, 1),
                Err(PcmAdsrError::SustainLevelOutOfRange)
            );
        }
    }
    #[test]
    fn disabled_release_keeps_the_envelope_at_its_current_sustain_level() {
        let configuration = PcmAdsrConfig::without_release(0, 0, 0.625).unwrap();
        assert_eq!(configuration.release_frames(), None);

        let mut envelope = PcmAdsrEnvelope::new(configuration);
        assert_eq!(envelope.next_gain(), 0.625);
        envelope.note_off();

        let gains: Vec<f64> = (0..8).map(|_| envelope.next_gain()).collect();
        assert_eq!(gains, [0.625; 8]);
        assert!(!envelope.is_finished());
        assert_eq!(envelope.current_level(), 0.625);
    }
}
