//! Sessão host que conecta os controles de áudio de Platinum à saída SDAT/SSEQ.
//!
//! A sessão usa implementações Arkeon próprias e dados SDAT fornecidos pelo
//! chamador. Ela não declara compatibilidade ABI Nitro/NNS nem substitui o
//! driver ARM7; os símbolos NNS só poderão ser ligados após essa integração.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::io::{Read, Seek};

use arkeon_cartridge::{SdatArchive, SdatInfo};
use arkeon_ds_services::{
    PlatinumAudioError, PlatinumAudioHandle, PlatinumAudioPlayerState, PlatinumAudioSequence,
    PlatinumAudioService,
};

use crate::nitro_fs_runtime::{NitroFsRuntime, NitroFsRuntimeError};

/// Caminho NitroFS usado por SoundSystem_Init para abrir o SDAT de Platinum.
pub const PLATINUM_SOUND_ARCHIVE_PATH: &str = "data/sound/pl_sound_data.sdat";

/// Limite defensivo de memória para a cópia do SDAT a partir do cartucho.
pub const PLATINUM_SOUND_ARCHIVE_MAX_SIZE: usize = 64 * 1024 * 1024;

/// Lê o SDAT original do ROM para um buffer de propriedade do chamador.
///
/// O buffer retornado deve permanecer vivo enquanto PlatinumAudioRuntime o
/// utilizar. Esta função apenas lê/valida o limite do arquivo NitroFS; ela não
/// simula NNS_SndArcInit, não cria o heap NNS e não inicia a reprodução.
pub fn read_platinum_sound_archive<R>(
    nitro_fs: &NitroFsRuntime<'_, R>,
) -> Result<Vec<u8>, NitroFsRuntimeError>
where
    R: Read + Seek + Send,
{
    nitro_fs.read_rom_file_by_path(PLATINUM_SOUND_ARCHIVE_PATH, PLATINUM_SOUND_ARCHIVE_MAX_SIZE)
}

use crate::audio_output::{AudioEngineOutputSession, AudioOutputError};
use crate::audio_sequence::{
    AudioSequencePreparationError, prepare_sdat_sequence_into_output_from_archive,
};
use crate::platinum_audio_scene::{PlatinumAudioSceneController, PlatinumAudioSceneDecision};

/// Erros da sessão host de áudio Platinum.
#[derive(Debug)]
pub enum PlatinumAudioRuntimeError {
    /// Uma transição de controle de player ou handle foi recusada.
    Service(PlatinumAudioError),
    /// O índice não cabe no identificador INFO SEQ de 16 bits.
    SequenceIndexOutOfRange(usize),
    /// O player foi registrado, mas seu owner não pôde ser consultado.
    SequenceTrackMaskUnavailable {
        /// Identificador exclusivo do owner no mixer host.
        output_owner: u64,
    },
    /// O SDAT/SSEQ ou seus instrumentos não puderam ser preparados.
    Sequence(AudioSequencePreparationError),
    /// Os controles ou a saída PCM falharam.
    Output(AudioOutputError),
}

impl Display for PlatinumAudioRuntimeError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Service(error) => write!(formatter, "controle de áudio Platinum: {error}"),
            Self::SequenceIndexOutOfRange(index) => {
                write!(formatter, "índice INFO SEQ fora de 0..=65535: {index}")
            }
            Self::SequenceTrackMaskUnavailable { output_owner } => write!(
                formatter,
                "máscara de trilhas indisponível para o owner de áudio {output_owner}"
            ),
            Self::Sequence(error) => write!(formatter, "preparação da sequência: {error}"),
            Self::Output(error) => write!(formatter, "saída de áudio Platinum: {error}"),
        }
    }
}

impl Error for PlatinumAudioRuntimeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Service(error) => Some(error),
            Self::Sequence(error) => Some(error),
            Self::Output(error) => Some(error),
            Self::SequenceIndexOutOfRange(_) | Self::SequenceTrackMaskUnavailable { .. } => None,
        }
    }
}

impl From<PlatinumAudioError> for PlatinumAudioRuntimeError {
    fn from(error: PlatinumAudioError) -> Self {
        Self::Service(error)
    }
}

impl From<AudioSequencePreparationError> for PlatinumAudioRuntimeError {
    fn from(error: AudioSequencePreparationError) -> Self {
        Self::Sequence(error)
    }
}

impl From<AudioOutputError> for PlatinumAudioRuntimeError {
    fn from(error: AudioOutputError) -> Self {
        Self::Output(error)
    }
}

#[derive(Debug, Clone, Copy)]
struct ActiveSequence {
    handle: PlatinumAudioHandle,
    output_owner: u64,
}

/// Sessão de áudio por jogo, com estado de controles e mixer compartilhado.
///
/// Os bytes SDAT devem permanecer vivos enquanto a sessão existir. A resolução
/// de recursos ocorre ao iniciar uma sequência, fora do callback de áudio.
pub struct PlatinumAudioRuntime<'a> {
    archive: SdatArchive<'a>,
    info: SdatInfo<'a>,
    sample_rate: u32,
    service: PlatinumAudioService,
    output: AudioEngineOutputSession<'a>,
    sequences: Vec<ActiveSequence>,
    scene_controller: PlatinumAudioSceneController,
}

impl<'a> PlatinumAudioRuntime<'a> {
    /// Valida o SDAT e indexa suas tabelas INFO uma vez para toda a sessão.
    ///
    /// A resolução de SSEQ/SBNK/SWAR/SWAV de cada sequência continua ocorrendo
    /// fora do callback, mas não reinterpreta o contêiner SDAT inteiro.
    pub fn new(sdat_bytes: &'a [u8], sample_rate: u32) -> Result<Self, PlatinumAudioRuntimeError> {
        if sample_rate == 0 {
            return Err(PlatinumAudioRuntimeError::Sequence(
                AudioSequencePreparationError::ZeroOutputSampleRate,
            ));
        }
        let archive = SdatArchive::parse(sdat_bytes)
            .map_err(AudioSequencePreparationError::from)?;
        let info = archive
            .parse_info()
            .map_err(AudioSequencePreparationError::from)?;
        let mut service = PlatinumAudioService::new();
        service.initialize();
        // Estes estados representam disponibilidade no runtime host. Não são
        // handles de heap NNS nem confirmação de inicialização do driver ARM7.
        service.set_heap_ready(true)?;
        service.set_archive_ready(true)?;
        Ok(Self {
            archive,
            info,
            sample_rate,
            service,
            output: AudioEngineOutputSession::new(),
            sequences: Vec::new(),
            scene_controller: PlatinumAudioSceneController::new(),
        })
    }

    /// Registra e inicia uma sequência SDAT no player Platinum solicitado.
    ///
    /// Se parsing, resolução de instrumentos ou registro no mixer falhar, o
    /// handle lógico recém-reservado é liberado antes de retornar o erro.
    pub fn start_sequence(
        &mut self,
        sequence_index: usize,
        player_no: u8,
    ) -> Result<PlatinumAudioHandle, PlatinumAudioRuntimeError> {
        let sequence_id = u16::try_from(sequence_index)
            .map_err(|_| PlatinumAudioRuntimeError::SequenceIndexOutOfRange(sequence_index))?;
        let output_owner = prepare_sdat_sequence_into_output_from_archive(
            &mut self.output,
            &self.archive,
            &self.info,
            sequence_index,
            player_no,
            self.sample_rate,
        )
        .map_err(PlatinumAudioRuntimeError::Sequence)?;

        // O parser SSEQ sabe quais trilhas foram abertas; registrar sempre
        // u16::MAX no plano de controle mascara a ocupação real da sequência.
        let Some(track_mask) = self.output.sequence_track_mask(output_owner) else {
            let _ = self.output.stop_sequence(output_owner);
            return Err(PlatinumAudioRuntimeError::SequenceTrackMaskUnavailable { output_owner });
        };
        let handle = match self
            .service
            .start_sequence(sequence_id, player_no, track_mask)
        {
            Ok(handle) => handle,
            Err(error) => {
                let _ = self.output.stop_sequence(output_owner);
                return Err(PlatinumAudioRuntimeError::Service(error));
            }
        };

        self.sequences.push(ActiveSequence {
            handle,
            output_owner,
        });
        if let Err(error) = self.output.sync_player_controls(&self.service, player_no) {
            let _ = self.service.stop_sequence(handle);
            let _ = self.output.stop_sequence(output_owner);
            let _ = self.sequences.pop();
            return Err(PlatinumAudioRuntimeError::Output(error));
        }
        Ok(handle)
    }

    /// Para uma sequência iniciada por este runtime e libera seu handle.
    ///
    /// Retorna true se o mixer ainda tinha a sequência ativa. O handle lógico
    /// pode continuar válido no serviço após o término PCM natural.
    pub fn stop_sequence(
        &mut self,
        handle: PlatinumAudioHandle,
    ) -> Result<bool, PlatinumAudioRuntimeError> {
        self.service.stop_sequence(handle)?;
        let Some(index) = self
            .sequences
            .iter()
            .position(|active| active.handle == handle)
        else {
            return Ok(false);
        };
        let active = self.sequences.swap_remove(index);
        Ok(self.output.stop_sequence(active.output_owner))
    }

    /// Para todas as instâncias da sequência indicada e libera seus handles.
    pub fn stop_sequence_by_id(
        &mut self,
        sequence_id: u16,
    ) -> Result<usize, PlatinumAudioRuntimeError> {
        self.stop_matching_sequences(|sequence| sequence.sequence_id == sequence_id)
    }

    /// Para todas as sequências associadas ao player indicado.
    pub fn stop_sequences_by_player(
        &mut self,
        player_no: u8,
    ) -> Result<usize, PlatinumAudioRuntimeError> {
        self.stop_matching_sequences(|sequence| sequence.player_no == player_no)
    }

    /// Para todas as sequências ativas nesta sessão.
    pub fn stop_all_sequences(&mut self) -> Result<usize, PlatinumAudioRuntimeError> {
        self.stop_matching_sequences(|_| true)
    }

    fn stop_matching_sequences(
        &mut self,
        mut predicate: impl FnMut(PlatinumAudioSequence) -> bool,
    ) -> Result<usize, PlatinumAudioRuntimeError> {
        let handles = self
            .sequences
            .iter()
            .filter_map(|active| {
                self.service
                    .sequence(active.handle)
                    .filter(|sequence| predicate(*sequence))
                    .map(|_| active.handle)
            })
            .collect::<Vec<_>>();
        let stopped_count = handles.len();
        for handle in handles {
            self.stop_sequence(handle)?;
        }
        Ok(stopped_count)
    }

    /// Aplica o mesmo estado de player ao serviço Platinum e às vozes do mixer.
    pub fn set_player_controls(
        &mut self,
        player_no: u8,
        state: PlatinumAudioPlayerState,
    ) -> Result<(), PlatinumAudioRuntimeError> {
        self.output
            .update_player_controls(&mut self.service, player_no, state)?;
        Ok(())
    }

    /// Renderiza PCM float estéreo normalizado para o dispositivo host.
    ///
    /// O processamento do bloco usa memória de stack e não lê o arquivo SDAT.
    pub fn render_f32(
        &mut self,
        output_stereo: &mut [f32],
    ) -> Result<usize, PlatinumAudioRuntimeError> {
        self.output
            .render_f32(output_stereo)
            .map_err(PlatinumAudioRuntimeError::Output)
    }

    /// Atualiza o estado principal/subcena e devolve a rota Platinum observada.
    ///
    /// A decisão informa se a solicitação é repetida e qual ação de cena o
    /// dispatcher precisa executar. Carregamento SDAT, configuração de canais,
    /// fades e início de BGM ainda são operações explícitas do host.
    pub fn request_scene_transition(
        &mut self,
        scene: u8,
        bgm_id: u16,
    ) -> PlatinumAudioSceneDecision {
        self.scene_controller.request(scene, bgm_id)
    }

    /// Número de sequências atualmente registradas no mixer compartilhado.
    #[must_use]
    pub fn active_sequence_count(&self) -> usize {
        self.output.active_sequence_count()
    }

    /// Taxa de amostragem PCM configurada para esta sessão.
    #[must_use]
    pub const fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Número de canais físicos ocupados no mixer de 16 canais.
    #[must_use]
    pub fn occupied_channel_count(&self) -> usize {
        self.output.occupied_channel_count()
    }
}

#[cfg(test)]
mod tests {
    use super::{PlatinumAudioRuntime, PlatinumAudioRuntimeError};
    use crate::audio_sequence::AudioSequencePreparationError;

    #[test]
    fn rejects_zero_sample_rate_before_reading_sdat() {
        assert!(matches!(
            PlatinumAudioRuntime::new(&[], 0),
            Err(PlatinumAudioRuntimeError::Sequence(
                AudioSequencePreparationError::ZeroOutputSampleRate
            ))
        ));
    }

    #[test]
    fn validates_sdat_before_reporting_the_archive_ready() {
        assert!(matches!(
            PlatinumAudioRuntime::new(&[], 32_768),
            Err(PlatinumAudioRuntimeError::Sequence(
                AudioSequencePreparationError::Archive(_)
            ))
        ));
    }
}
