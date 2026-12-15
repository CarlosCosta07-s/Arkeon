//! Preparação completa de uma sequência SDAT para a saída de áudio do host.
//!
//! Toda a leitura, execução SSEQ, resolução SBNK/SWAR/SWAV e criação das vozes
//! acontece antes do callback. O resultado mantém empréstimos somente aos
//! bytes SDAT fornecidos pelo chamador; nenhum recurso de jogo é copiado ao repo.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use arkeon_cartridge::{
    SdatArchive, SdatAudioEngine, SdatAudioEngineError, SdatAudioError, SdatError,
    SdatInfo, SdatMetadataError, SdatPlayerError, SdatRecordKind, SdatSequencePlayer, SseqError,
    SseqFile,
    SseqFrameError, SseqFrameTimeline, SseqRunLimits, SseqTimeline, SseqTimelineError,
};

use crate::audio_output::{AudioEngineOutputSession, AudioOutputSession};

/// Falha ao preparar uma sequência SDAT para reprodução no host.
#[derive(Debug)]
pub enum AudioSequencePreparationError {
    /// A taxa de saída precisa ser positiva.
    ZeroOutputSampleRate,
    /// O contêiner SDAT não pôde ser lido.
    Archive(SdatError),
    /// As tabelas INFO não puderam ser indexadas.
    Metadata(SdatMetadataError),
    /// O registro SEQ não existe ou não aponta para um arquivo.
    MissingSequenceEntry {
        /// Índice da sequência ausente na tabela INFO SEQ.
        sequence_index: usize,
    },
    /// A entrada SEQ não possui File ID.
    MissingSequenceFileId {
        /// Índice da sequência sem File ID.
        sequence_index: usize,
    },
    /// O File ID da sequência não existe na FAT.
    MissingSequenceResource {
        /// Índice da sequência na tabela INFO.
        sequence_index: usize,
        /// File ID que não foi encontrado na FAT.
        file_id: u16,
    },
    /// Os comandos SSEQ não puderam ser decodificados.
    Sequence(SseqError),
    /// A execução das trilhas SSEQ falhou.
    Timeline(SseqTimelineError),
    /// Os ticks musicais não puderam ser convertidos em frames.
    Frames(SseqFrameError),
    /// Uma nota não pôde ser resolvida pelo banco e pelos arquivos de ondas.
    Resolve(SdatAudioError),
    /// O player incremental não pôde ser construído.
    Player(SdatPlayerError),
    /// A sequência não pôde ser registrada no runtime compartilhado.
    Engine(SdatAudioEngineError),
    /// O índice da sequência não cabe no identificador INFO SEQ de 16 bits.
    SequenceIndexOutOfRange(usize),
}

impl Display for AudioSequencePreparationError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroOutputSampleRate => {
                formatter.write_str("taxa de áudio deve ser maior que zero")
            }
            Self::Archive(error) => write!(formatter, "SDAT inválido: {error}"),
            Self::Metadata(error) => write!(formatter, "metadados SDAT inválidos: {error}"),
            Self::MissingSequenceEntry { sequence_index } => {
                write!(formatter, "entrada INFO SEQ #{sequence_index} ausente")
            }
            Self::MissingSequenceFileId { sequence_index } => {
                write!(formatter, "entrada INFO SEQ #{sequence_index} sem File ID")
            }
            Self::MissingSequenceResource {
                sequence_index,
                file_id,
            } => {
                write!(
                    formatter,
                    "recurso SEQ #{sequence_index}, File ID {file_id}, ausente na FAT"
                )
            }
            Self::Sequence(error) => write!(formatter, "SSEQ inválido: {error}"),
            Self::Timeline(error) => write!(formatter, "falha ao executar SSEQ: {error}"),
            Self::Frames(error) => write!(formatter, "falha ao converter tempo SSEQ: {error}"),
            Self::Resolve(error) => write!(
                formatter,
                "falha ao resolver instrumentos/amostras: {error}"
            ),
            Self::Player(error) => write!(formatter, "falha ao preparar player: {error}"),
            Self::Engine(error) => {
                write!(formatter, "falha ao registrar sequência no engine: {error}")
            }
            Self::SequenceIndexOutOfRange(index) => {
                write!(formatter, "índice INFO SEQ fora de 0..=65535: {index}")
            }
        }
    }
}

impl Error for AudioSequencePreparationError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Archive(error) => Some(error),
            Self::Metadata(error) => Some(error),
            Self::Sequence(error) => Some(error),
            Self::Timeline(error) => Some(error),
            Self::Frames(error) => Some(error),
            Self::Resolve(error) => Some(error),
            Self::Player(error) => Some(error),
            Self::Engine(error) => Some(error),
            Self::ZeroOutputSampleRate
            | Self::SequenceIndexOutOfRange(_)
            | Self::MissingSequenceEntry { .. }
            | Self::MissingSequenceFileId { .. }
            | Self::MissingSequenceResource { .. } => None,
        }
    }
}

impl From<SdatError> for AudioSequencePreparationError {
    fn from(error: SdatError) -> Self {
        Self::Archive(error)
    }
}
impl From<SdatMetadataError> for AudioSequencePreparationError {
    fn from(error: SdatMetadataError) -> Self {
        Self::Metadata(error)
    }
}
impl From<SseqError> for AudioSequencePreparationError {
    fn from(error: SseqError) -> Self {
        Self::Sequence(error)
    }
}
impl From<SseqTimelineError> for AudioSequencePreparationError {
    fn from(error: SseqTimelineError) -> Self {
        Self::Timeline(error)
    }
}
impl From<SseqFrameError> for AudioSequencePreparationError {
    fn from(error: SseqFrameError) -> Self {
        Self::Frames(error)
    }
}
impl From<SdatAudioError> for AudioSequencePreparationError {
    fn from(error: SdatAudioError) -> Self {
        Self::Resolve(error)
    }
}
impl From<SdatPlayerError> for AudioSequencePreparationError {
    fn from(error: SdatPlayerError) -> Self {
        Self::Player(error)
    }
}
impl From<SdatAudioEngineError> for AudioSequencePreparationError {
    fn from(error: SdatAudioEngineError) -> Self {
        Self::Engine(error)
    }
}

/// Prepara uma sequência do SDAT completo sem copiar recursos de áudio.
///
/// A função percorre INFO SEQ -> FAT/SSEQ -> trilhas/eventos -> INFO BANK/SBNK
/// -> WAVEARC/SWAR/SWAV (ou PSG), converte os ticks para frames e prepara o
/// player de 16 canais. O retorno pode ser entregue ao adaptador de dispositivo
/// de áudio. Todo o trabalho potencialmente alocador ocorre antes do callback.
///
/// O chamador deve manter `sdat_bytes` vivo enquanto a sessão existir.
///
/// # Errors
///
/// Retorna erro explícito para cada etapa de parsing, execução, resolução ou
/// preparação; não substitui recursos ausentes por silêncio ou sucesso falso.
pub fn prepare_sdat_sequence<'a>(
    sdat_bytes: &'a [u8],
    sequence_index: usize,
    output_sample_rate: u32,
) -> Result<AudioOutputSession<'a>, AudioSequencePreparationError> {
    if output_sample_rate == 0 {
        return Err(AudioSequencePreparationError::ZeroOutputSampleRate);
    }

    let archive = SdatArchive::parse(sdat_bytes)?;
    let info = archive.parse_info()?;
    let sequence_info = info
        .entry(SdatRecordKind::Sequence, sequence_index)
        .ok_or(AudioSequencePreparationError::MissingSequenceEntry { sequence_index })?;
    let file_id = sequence_info
        .file_id()
        .ok_or(AudioSequencePreparationError::MissingSequenceFileId { sequence_index })?;
    let sequence_bytes = archive.file(usize::from(file_id)).ok_or(
        AudioSequencePreparationError::MissingSequenceResource {
            sequence_index,
            file_id,
        },
    )?;

    let sequence = SseqFile::parse(sequence_bytes)?;
    let timeline = SseqTimeline::run(sequence, SseqRunLimits::default())?;
    let frame_timeline = SseqFrameTimeline::new(&timeline, output_sample_rate)?;
    let resolved_notes = archive.resolve_timeline_notes(&info, sequence_index, &timeline)?;
    let player = SdatSequencePlayer::new(
        &timeline,
        &frame_timeline,
        resolved_notes,
        output_sample_rate,
    )?;

    Ok(AudioOutputSession::new(player))
}

/// Prepara e registra uma sequência no engine compartilhado.
///
/// A reserva das trilhas SSEQ acontece dentro de SdatAudioEngine::add_sequence;
/// o owner retornado é exclusivo da instância, mesmo se o mesmo INFO SEQ ou
/// número de player for iniciado novamente.
pub fn prepare_sdat_sequence_managed<'a>(
    engine: &mut SdatAudioEngine<'a>,
    sdat_bytes: &'a [u8],
    sequence_index: usize,
    player_no: u8,
    output_sample_rate: u32,
) -> Result<u64, AudioSequencePreparationError> {
    if output_sample_rate == 0 {
        return Err(AudioSequencePreparationError::ZeroOutputSampleRate);
    }
    let archive = SdatArchive::parse(sdat_bytes)?;
    let info = archive.parse_info()?;
    prepare_sdat_sequence_managed_from_archive(
        engine,
        &archive,
        &info,
        sequence_index,
        player_no,
        output_sample_rate,
    )
}

/// Prepara uma sequência usando um SDAT e metadados INFO já validados.
///
/// O chamador pode reutilizar as mesmas tabelas entre vários BGM/SFX sem
/// revalidar o contêiner inteiro a cada início de sequência.
pub fn prepare_sdat_sequence_managed_from_archive<'a>(
    engine: &mut SdatAudioEngine<'a>,
    archive: &SdatArchive<'a>,
    info: &SdatInfo<'a>,
    sequence_index: usize,
    player_no: u8,
    output_sample_rate: u32,
) -> Result<u64, AudioSequencePreparationError> {
    if output_sample_rate == 0 {
        return Err(AudioSequencePreparationError::ZeroOutputSampleRate);
    }
    let sequence_id = u16::try_from(sequence_index)
        .map_err(|_| AudioSequencePreparationError::SequenceIndexOutOfRange(sequence_index))?;
    let sequence_info = info
        .entry(SdatRecordKind::Sequence, sequence_index)
        .ok_or(AudioSequencePreparationError::MissingSequenceEntry { sequence_index })?;
    let file_id = sequence_info
        .file_id()
        .ok_or(AudioSequencePreparationError::MissingSequenceFileId { sequence_index })?;
    let sequence_bytes = archive.file(usize::from(file_id)).ok_or(
        AudioSequencePreparationError::MissingSequenceResource {
            sequence_index,
            file_id,
        },
    )?;
    let sequence = SseqFile::parse(sequence_bytes)?;
    let timeline = SseqTimeline::run(sequence, SseqRunLimits::default())?;
    let frame_timeline = SseqFrameTimeline::new(&timeline, output_sample_rate)?;
    let resolved_notes = archive.resolve_timeline_notes(info, sequence_index, &timeline)?;
    let player = SdatSequencePlayer::new(
        &timeline,
        &frame_timeline,
        resolved_notes,
        output_sample_rate,
    )?;
    Ok(engine.add_sequence(sequence_id, player_no, player)?)
}
/// Prepara e registra uma sequência diretamente em uma sessão de saída gerenciada.
pub fn prepare_sdat_sequence_into_output<'a>(
    output: &mut AudioEngineOutputSession<'a>,
    sdat_bytes: &'a [u8],
    sequence_index: usize,
    player_no: u8,
    output_sample_rate: u32,
) -> Result<u64, AudioSequencePreparationError> {
    prepare_sdat_sequence_managed(
        output.engine_mut(),
        sdat_bytes,
        sequence_index,
        player_no,
        output_sample_rate,
    )
}
/// Prepara uma sequência a partir de tabelas SDAT previamente validadas.
pub fn prepare_sdat_sequence_into_output_from_archive<'a>(
    output: &mut AudioEngineOutputSession<'a>,
    archive: &SdatArchive<'a>,
    info: &SdatInfo<'a>,
    sequence_index: usize,
    player_no: u8,
    output_sample_rate: u32,
) -> Result<u64, AudioSequencePreparationError> {
    prepare_sdat_sequence_managed_from_archive(
        output.engine_mut(),
        archive,
        info,
        sequence_index,
        player_no,
        output_sample_rate,
    )
}

#[cfg(test)]
mod tests {
    use super::{AudioSequencePreparationError, prepare_sdat_sequence};

    #[test]
    fn rejects_zero_sample_rate_before_parsing_archive() {
        assert!(matches!(
            prepare_sdat_sequence(&[], 0, 0),
            Err(AudioSequencePreparationError::ZeroOutputSampleRate)
        ));
    }

    #[test]
    fn reports_invalid_sdat_instead_of_silently_creating_a_session() {
        assert!(matches!(
            prepare_sdat_sequence(&[], 0, 32_768),
            Err(AudioSequencePreparationError::Archive(_))
        ));
    }
}
