//! Ponte sem alocação entre o player SDAT/SSEQ e callbacks de áudio host.
//!
//! O sequenciador continua independente do dispositivo. Esta camada converte
//! PCM16 em f64 produzido pelo crate de formatos para PCM float normalizado,
//! processando blocos pequenos em memória de stack e sem alocar no callback.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use arkeon_cartridge::{
    SdatAudioEngine, SdatAudioEngineError, SdatPlayerControlState, SdatPlayerError,
    SdatPlayerMuteMode, SdatSequencePlayer,
};
use arkeon_ds_services::{
    PlatinumAudioError, PlatinumAudioMuteMode, PlatinumAudioPlayerState, PlatinumAudioService,
};

/// Número máximo de frames processados por iteração do adaptador.
pub const AUDIO_OUTPUT_MAX_CHUNK_FRAMES: usize = 256;

/// Erros possíveis ao adaptar a saída do player para PCM float estéreo.
#[derive(Debug)]
pub enum AudioOutputError {
    /// Um frame estéreo exige dois samples por frame.
    OddInterleavedSampleCount(usize),
    /// O player SDAT encontrou uma falha durante a renderização.
    Player(SdatPlayerError),
    /// O runtime compartilhado encontrou uma falha de sequência/canais.
    Engine(SdatAudioEngineError),
    /// O serviço de áudio Platinum não pôde fornecer o estado do player.
    Service(PlatinumAudioError),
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
            Self::Engine(error) => write!(formatter, "falha no engine global de áudio: {error}"),
            Self::Service(error) => write!(formatter, "falha no serviço Platinum: {error}"),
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
            Self::Engine(error) => Some(error),
            Self::Service(error) => Some(error),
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

/// Sessão de saída que agrega várias sequências sobre o runtime global DS.
///
/// Diferentemente de AudioOutputSession, esta sessão impõe o limite global
/// de 16 canais, arbitra roubos entre mixers e expõe os controles do serviço
/// Platinum para as vozes já ativas.
pub struct AudioEngineOutputSession<'a> {
    engine: SdatAudioEngine<'a>,
}

impl<'a> AudioEngineOutputSession<'a> {
    /// Cria uma sessão compartilhada vazia.
    #[must_use]
    pub fn new() -> Self {
        Self {
            engine: SdatAudioEngine::new(),
        }
    }

    /// Envolve um engine compartilhado já criado.
    #[must_use]
    pub fn from_engine(engine: SdatAudioEngine<'a>) -> Self {
        Self { engine }
    }

    /// Acesso ao engine para registrar sequências preparadas pelo pipeline SDAT.
    pub fn engine_mut(&mut self) -> &mut SdatAudioEngine<'a> {
        &mut self.engine
    }

    /// Registra um player já preparado e reserva suas trilhas automaticamente.
    pub fn add_sequence(
        &mut self,
        sequence_id: u16,
        player_no: u8,
        player: SdatSequencePlayer<'a>,
    ) -> Result<u64, AudioOutputError> {
        self.engine
            .add_sequence(sequence_id, player_no, player)
            .map_err(AudioOutputError::Engine)
    }

    /// Retorna a máscara SSEQ da sequência registrada pelo owner exclusivo.
    #[must_use]
    pub fn sequence_track_mask(&self, owner_id: u64) -> Option<u16> {
        self.engine.sequence_track_mask(owner_id)
    }

    /// Aplica controles do driver Platinum às vozes reais do runtime.
    pub fn set_player_controls(
        &mut self,
        player_no: u8,
        state: PlatinumAudioPlayerState,
    ) -> Result<(), AudioOutputError> {
        let mute_mode = match state.mute_mode {
            PlatinumAudioMuteMode::Off => SdatPlayerMuteMode::Off,
            PlatinumAudioMuteMode::NoStop => SdatPlayerMuteMode::NoStop,
            PlatinumAudioMuteMode::Release => SdatPlayerMuteMode::Release,
            PlatinumAudioMuteMode::Stop => SdatPlayerMuteMode::Stop,
        };
        self.engine
            .set_player_controls(
                player_no,
                SdatPlayerControlState {
                    paused: state.paused,
                    priority: state.priority,
                    volume: state.volume,
                    allocatable_channels: state.allocatable_channels,
                    muted_tracks: state.muted_tracks,
                    mute_mode,
                },
            )
            .map_err(AudioOutputError::Engine)
    }

    /// Sincroniza o estado atual do PlatinumAudioService com os mixers ativos.
    pub fn sync_player_controls(
        &mut self,
        service: &PlatinumAudioService,
        player_no: u8,
    ) -> Result<(), AudioOutputError> {
        let state = service
            .player_state(player_no)
            .map_err(AudioOutputError::Service)?;
        self.set_player_controls(player_no, state)
    }

    /// Bloqueia os canais físicos indicados, interrompendo as vozes que os usam.
    pub fn lock_channels(&mut self, channels: u16) -> usize {
        self.engine.lock_channels(channels)
    }

    /// Remove o bloqueio dos canais indicados.
    pub fn unlock_channels(&mut self, channels: u16) {
        self.engine.unlock_channels(channels);
    }

    /// Interrompe somente canais que não estejam bloqueados.
    pub fn stop_unlocked_channels(&mut self, channels: u16) -> usize {
        self.engine.stop_unlocked_channels(channels)
    }

    /// Avança as sequências de um player em ticks SSEQ sem emitir seu áudio.
    pub fn skip_player_ticks(
        &mut self,
        player_no: u8,
        ticks: u64,
    ) -> Result<usize, AudioOutputError> {
        self.engine
            .skip_player_ticks(player_no, ticks)
            .map_err(AudioOutputError::Engine)
    }

    /// Atualiza o serviço Platinum e aplica os mesmos controles aos mixers.
    ///
    /// O estado é validado pelo serviço antes de ser sincronizado no engine;
    /// assim, futuras chamadas do jogo e as vozes host observam o mesmo player.
    pub fn update_player_controls(
        &mut self,
        service: &mut PlatinumAudioService,
        player_no: u8,
        state: PlatinumAudioPlayerState,
    ) -> Result<(), AudioOutputError> {
        service
            .set_player_paused(player_no, state.paused)
            .map_err(AudioOutputError::Service)?;
        service
            .set_player_priority(player_no, state.priority)
            .map_err(AudioOutputError::Service)?;
        service
            .set_player_volume(player_no, state.volume)
            .map_err(AudioOutputError::Service)?;
        service
            .set_player_allocatable_channels(player_no, state.allocatable_channels)
            .map_err(AudioOutputError::Service)?;
        service
            .set_player_mute(player_no, state.muted_tracks, state.mute_mode)
            .map_err(AudioOutputError::Service)?;
        self.sync_player_controls(service, player_no)
    }

    /// Consulta o estado efetivo de controles aplicado ao player.
    #[must_use]
    pub fn player_controls(&self, player_no: u8) -> Option<SdatPlayerControlState> {
        self.engine.player_controls(player_no)
    }

    /// Consulta quantas sequências estão registradas no engine.
    #[must_use]
    pub fn active_sequence_count(&self) -> usize {
        self.engine.active_sequence_count()
    }

    /// Consulta a ocupação física global dos 16 canais.
    #[must_use]
    pub fn occupied_channel_count(&self) -> usize {
        self.engine.occupied_channel_count()
    }

    /// Encerra uma instância identificada pelo owner exclusivo.
    pub fn stop_sequence(&mut self, owner_id: u64) -> bool {
        self.engine.stop_sequence(owner_id)
    }

    /// Renderiza PCM float estéreo normalizado sem alocação no callback.
    pub fn render_f32(&mut self, output_stereo: &mut [f32]) -> Result<usize, AudioOutputError> {
        if !output_stereo.len().is_multiple_of(2) {
            return Err(AudioOutputError::OddInterleavedSampleCount(
                output_stereo.len(),
            ));
        }
        output_stereo.fill(0.0);
        let mut scratch = [0.0_f64; AUDIO_OUTPUT_MAX_CHUNK_FRAMES * 2];
        let requested_frames = output_stereo.len() / 2;
        let mut rendered_frames = 0_usize;
        while rendered_frames < requested_frames {
            let chunk_frames =
                (requested_frames - rendered_frames).min(AUDIO_OUTPUT_MAX_CHUNK_FRAMES);
            let chunk_samples = chunk_frames * 2;
            let rendered = self
                .engine
                .render(&mut scratch[..chunk_samples])
                .map_err(AudioOutputError::Engine)?;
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
            if rendered < chunk_frames {
                break;
            }
        }
        Ok(rendered_frames)
    }
}

impl Default for AudioEngineOutputSession<'_> {
    fn default() -> Self {
        Self::new()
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
    fn syncs_platinum_player_controls_into_the_shared_audio_engine() {
        use arkeon_ds_services::{PlatinumAudioMuteMode, PlatinumAudioService};

        use super::AudioEngineOutputSession;

        let mut service = PlatinumAudioService::new();
        service.initialize();
        service.set_player_paused(4, true).unwrap();
        service.set_player_priority(4, 93).unwrap();
        service.set_player_volume(4, 61).unwrap();
        service.set_player_allocatable_channels(4, 0x00F0).unwrap();
        service
            .set_player_mute(4, 0b1010, PlatinumAudioMuteMode::Release)
            .unwrap();

        let mut output = AudioEngineOutputSession::new();
        output.sync_player_controls(&service, 4).unwrap();

        let state = output.player_controls(4).unwrap();
        assert!(state.paused);
        assert_eq!(state.priority, 93);
        assert_eq!(state.volume, 61);
        assert_eq!(state.allocatable_channels, 0x00F0);
        assert_eq!(state.muted_tracks, 0b1010);
        assert_eq!(
            state.mute_mode,
            arkeon_cartridge::SdatPlayerMuteMode::Release
        );
    }

    #[test]
    fn reports_odd_interleaved_buffer_lengths() {
        let error = AudioOutputError::OddInterleavedSampleCount(3);
        assert!(error.to_string().contains("3"));
    }
}
