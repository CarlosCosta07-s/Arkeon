//! Ponte sem alocação entre o player SDAT/SSEQ e callbacks de áudio host.
//!
//! O sequenciador continua independente do dispositivo. Esta camada converte
//! PCM16 em f64 produzido pelo crate de formatos para PCM float normalizado,
//! processando blocos pequenos em memória de stack e sem alocar no callback.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use arkeon_cartridge::{SdatPlayerError, SdatSequencePlayer};

/// Número máximo de frames processados por iteração do adaptador.
pub const AUDIO_OUTPUT_MAX_CHUNK_FRAMES: usize = 256;

/// Erros possíveis ao adaptar a saída do player para PCM float estéreo.
#[derive(Debug)]
pub enum AudioOutputError {
    /// Um frame estéreo exige dois samples por frame.
    OddInterleavedSampleCount(usize),
    /// O player SDAT encontrou uma falha durante a renderização.
    Player(SdatPlayerError),
    /// O player informou mais frames do que o bloco solicitado.
    InvalidRenderedFrameCount {
        /// Frames solicitados ao player.
        requested: usize,
        /// Frames informados pelo player.
        rendered: usize,
    },
}

impl Display for AudioOutputError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::OddInterleavedSampleCount(samples) => write!(
                formatter,
                "buffer estéreo intercalado possui quantidade ímpar de samples: {samples}"
            ),
            Self::Player(error) => write!(formatter, "falha no player de áudio: {error}"),
            Self::InvalidRenderedFrameCount {
                requested,
                rendered,
            } => write!(
                formatter,
                "player de áudio informou {rendered} frames para um bloco de {requested}"
            ),
        }
    }
}

impl Error for AudioOutputError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::OddInterleavedSampleCount(_) | Self::InvalidRenderedFrameCount { .. } => None,
            Self::Player(error) => Some(error),
        }
    }
}

impl From<SdatPlayerError> for AudioOutputError {
    fn from(error: SdatPlayerError) -> Self {
        Self::Player(error)
    }
}

/// Sessão de áudio host que entrega PCM float normalizado a um dispositivo.
///
/// A sessão recebe um player já preparado; parsing, resolução SDAT e criação
/// de vozes devem ocorrer antes do callback. render_f32 não aloca memória,
/// não acessa arquivos e não depende de uma API específica de áudio.
pub struct AudioOutputSession<'a> {
    player: SdatSequencePlayer<'a>,
}

impl<'a> AudioOutputSession<'a> {
    /// Envolve um player SDAT/SSEQ previamente preparado.
    #[must_use]
    pub const fn new(player: SdatSequencePlayer<'a>) -> Self {
        Self { player }
    }

    /// Taxa de amostragem exigida pelo player encapsulado.
    #[must_use]
    pub const fn sample_rate(&self) -> u32 {
        self.player.output_sample_rate()
    }

    /// Posição atual da sequência em frames de saída.
    #[must_use]
    pub const fn rendered_frames(&self) -> u64 {
        self.player.current_frame()
    }

    /// Indica se a sequência e todas as caudas de release terminaram.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.player.is_finished()
    }

    /// Quantidade de canais físicos ocupados no momento.
    #[must_use]
    pub fn occupied_channel_count(&self) -> usize {
        self.player.occupied_channel_count()
    }

    /// Máscara dos 16 canais físicos ocupados.
    #[must_use]
    pub fn active_channel_mask(&self) -> u16 {
        self.player.active_channel_mask()
    }

    /// Renderiza PCM float estéreo intercalado no intervalo normalizado [-1, 1].
    ///
    /// O buffer deve conter pares L/R. A função usa um scratch fixo de stack e
    /// divide buffers grandes em blocos de até 256 frames, sem alocação.
    /// Retorna a quantidade de frames renderizados.
    pub fn render_f32(&mut self, output_stereo: &mut [f32]) -> Result<usize, AudioOutputError> {
        if !output_stereo.len().is_multiple_of(2) {
            return Err(AudioOutputError::OddInterleavedSampleCount(
                output_stereo.len(),
            ));
        }

        // Um callback precisa receber um buffer inteiramente definido, mesmo
        // quando a sequência termina no meio do bloco solicitado.
        output_stereo.fill(0.0);
        let mut scratch = [0.0_f64; AUDIO_OUTPUT_MAX_CHUNK_FRAMES * 2];
        let requested_frames = output_stereo.len() / 2;
        let mut rendered_frames = 0_usize;

        while rendered_frames < requested_frames {
            let chunk_frames =
                (requested_frames - rendered_frames).min(AUDIO_OUTPUT_MAX_CHUNK_FRAMES);
            let chunk_samples = chunk_frames * 2;
            let rendered = self.player.render(&mut scratch[..chunk_samples])?;
            if rendered > chunk_frames {
                return Err(AudioOutputError::InvalidRenderedFrameCount {
                    requested: chunk_frames,
                    rendered,
                });
            }

            let rendered_samples = rendered * 2;
            let output_start = rendered_frames * 2;
            for (destination, source) in output_stereo
                [output_start..output_start + rendered_samples]
                .iter_mut()
                .zip(scratch[..rendered_samples].iter().copied())
            {
                *destination = pcm16_to_normalized_f32(source);
            }
            rendered_frames += rendered;
            // Um bloco parcial significa que o player não tem mais áudio
            // disponível agora; o restante permanece em silêncio.
            if rendered < chunk_frames {
                break;
            }
        }

        Ok(rendered_frames)
    }
}

fn pcm16_to_normalized_f32(sample: f64) -> f32 {
    (sample / 32_768.0).clamp(-1.0, 1.0) as f32
}

#[cfg(test)]
mod tests {
    use super::{AudioOutputError, pcm16_to_normalized_f32};

    #[test]
    fn converts_pcm16_scale_to_normalized_float() {
        assert_eq!(pcm16_to_normalized_f32(0.0), 0.0);
        assert_eq!(pcm16_to_normalized_f32(16_384.0), 0.5);
        assert_eq!(pcm16_to_normalized_f32(-16_384.0), -0.5);
        assert_eq!(pcm16_to_normalized_f32(32_767.0), 32_767.0 / 32_768.0);
    }

    #[test]
    fn clamps_samples_outside_pcm16_full_scale() {
        assert_eq!(pcm16_to_normalized_f32(40_000.0), 1.0);
        assert_eq!(pcm16_to_normalized_f32(-40_000.0), -1.0);
    }

    #[test]
    fn reports_odd_interleaved_buffer_lengths() {
        let error = AudioOutputError::OddInterleavedSampleCount(3);
        assert!(error.to_string().contains("3"));
    }
}
