//! Resolução de notas entre SDAT INFO, SBNK, WAVEARC, SWAR e SWAV.
//!
//! Este módulo liga metadados SDAT a recursos FAT e retorna uma amostra PCM
//! emprestada ou uma definição PSG. Não implementa sequenciador ou mixer.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::{
    PcmAdsrConfig, SbnkError, SbnkFile, SdatArchive, SdatInfo, SdatRecordKind, SseqAdsrOverrides,
    SseqTimeline, SseqTimelineEvent, SwarArchive, SwarError, SwavSample,
};

/// Tipo de voz PSG conhecido em uma definição SBNK.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SdatPsgKind {
    /// O tipo 2 do SBNK, cujo primeiro campo NoteInfo guarda o duty selector.
    Square,
    /// O tipo 3 do SBNK, que não referencia um SWAV.
    Noise,
}

/// Parâmetros ADSR efetivos de uma nota, preservados na escala bruta Nitro.
///
/// Attack/Decay/Release são taxas, Sustain é nível. Estes valores não são
/// tempos em frames nem ganhos lineares normalizados.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SdatAdsrParameters {
    attack_rate: u8,
    decay_rate: u8,
    sustain_level: u8,
    release_rate: u8,
}

impl SdatAdsrParameters {
    fn from_note(note: crate::SbnkNoteInfo, overrides: SseqAdsrOverrides) -> Self {
        Self {
            attack_rate: overrides.attack_rate().unwrap_or(note.attack()),
            decay_rate: overrides.decay_rate().unwrap_or(note.decay()),
            sustain_level: overrides.sustain_level().unwrap_or(note.sustain()),
            release_rate: overrides.release_rate().unwrap_or(note.release()),
        }
    }

    /// Attack Rate efetivo.
    #[must_use]
    pub const fn attack_rate(self) -> u8 {
        self.attack_rate
    }

    /// Decay Rate efetivo.
    #[must_use]
    pub const fn decay_rate(self) -> u8 {
        self.decay_rate
    }

    /// Sustain Level efetivo.
    #[must_use]
    pub const fn sustain_level(self) -> u8 {
        self.sustain_level
    }

    /// Release Rate bruto; 255 representa SND_BANK_DISABLE_RELEASE.
    #[must_use]
    pub const fn release_rate(self) -> u8 {
        self.release_rate
    }

    /// Indica o sentinela oficial SND_BANK_DISABLE_RELEASE (255).
    #[must_use]
    pub const fn release_disabled(self) -> bool {
        self.release_rate == 255
    }

    /// Verifica os domínios documentados 0..127 e o sentinela 255 de Release.
    #[must_use]
    pub const fn values_within_documented_range(self) -> bool {
        self.attack_rate <= 127
            && self.decay_rate <= 127
            && self.sustain_level <= 127
            && (self.release_rate <= 127 || self.release_rate == 255)
    }

    /// Converte os bytes Nitro para uma envelope de frames no perfil de síntese
    /// compatível com a referência comportamental do Eidos.
    ///
    /// O perfil usa Attack máximo de 150 ms, Decay de 300 ms, Release de 400 ms
    /// e um piso de 20 ms; Sustain é o nível linear raw/127. O valor 255 em
    /// Release desativa a liberação. Esta curva é um perfil empírico de
    /// compatibilidade e ainda deve ser validada com recursos locais de Platinum.
    pub fn to_envelope_config(self, sample_rate: u32) -> Result<PcmAdsrConfig, SdatAdsrError> {
        if sample_rate == 0 {
            return Err(SdatAdsrError::ZeroSampleRate);
        }
        if !self.values_within_documented_range() {
            return Err(SdatAdsrError::InvalidNitroParameters);
        }

        let attack_frames =
            seconds_to_frames(sample_rate, f64::from(self.attack_rate) / 127.0 * 0.150);
        let decay_frames =
            seconds_to_frames(sample_rate, f64::from(self.decay_rate) / 127.0 * 0.300);
        let sustain = f64::from(self.sustain_level) / 127.0;
        if self.release_disabled() {
            PcmAdsrConfig::without_release(attack_frames, decay_frames, sustain)
                .map_err(|_| SdatAdsrError::InvalidNitroParameters)
        } else {
            let release_seconds = (f64::from(self.release_rate) / 127.0 * 0.400).max(0.020);
            let release_frames = seconds_to_frames(sample_rate, release_seconds);
            PcmAdsrConfig::new(attack_frames, decay_frames, sustain, release_frames)
                .map_err(|_| SdatAdsrError::InvalidNitroParameters)
        }
    }
}

/// Erro ao converter parâmetros ADSR Nitro para a envelope do mixer host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SdatAdsrError {
    /// Taxa de amostragem de saída igual a zero.
    ZeroSampleRate,
    /// Campos ADSR Nitro fora dos domínios aceitos para síntese.
    InvalidNitroParameters,
}

impl Display for SdatAdsrError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroSampleRate => {
                formatter.write_str("a taxa de amostragem precisa ser positiva")
            }
            Self::InvalidNitroParameters => {
                formatter.write_str("parâmetros ADSR Nitro fora do domínio suportado")
            }
        }
    }
}

impl Error for SdatAdsrError {}

/// Nota resolvida a partir de um registro SEQ até seu instrumento e recurso WAV.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SdatResolvedNote<'a> {
    /// Nota PCM que percorreu BANK → WAVEARC → SWAR → SWAV com sucesso.
    Pcm {
        /// Índice da sequência na tabela INFO.
        sequence_index: usize,
        /// Índice direto de BANK gravado no registro SEQ.
        bank_index: usize,
        /// File ID FAT do SBNK.
        bank_file_id: u16,
        /// Índice do instrumento SBNK escolhido pelo programa SSEQ.
        instrument_index: usize,
        /// Tecla MIDI selecionada.
        key: u8,
        /// ADSR bruto efetivo após combinar SBNK e overrides SSEQ.
        adsr: SdatAdsrParameters,
        /// NoteInfo e tipo da região efetivamente selecionada.
        selection: crate::SbnkNoteSelection,
        /// Índice global da entrada WAVEARC na tabela INFO.
        wave_archive_index: u16,
        /// File ID FAT do SWAR resolvido pela entrada WAVEARC.
        wave_archive_file_id: u16,
        /// Índice SWAV dentro do arquivo SWAR.
        wave_id: u16,
        /// Sample validado, com dados emprestados da imagem SDAT.
        sample: SwavSample<'a>,
    },
    /// Nota PSG. Nenhum SWAR/SWAV é acessado para essa voz.
    Psg {
        /// Índice da sequência na tabela INFO.
        sequence_index: usize,
        /// Índice direto de BANK gravado no registro SEQ.
        bank_index: usize,
        /// File ID FAT do SBNK.
        bank_file_id: u16,
        /// Índice do instrumento SBNK.
        instrument_index: usize,
        /// Tecla MIDI selecionada.
        key: u8,
        /// ADSR bruto efetivo após combinar SBNK e overrides SSEQ.
        adsr: SdatAdsrParameters,
        /// Definição de nota preservada.
        note: crate::SbnkNoteInfo,
        /// Gerador PSG associado ao tipo local 2 ou 3.
        kind: SdatPsgKind,
        /// Duty selector para PSG square; não é um ID de sample.
        duty: Option<u16>,
    },
}

impl SdatResolvedNote<'_> {
    /// Retorna os parâmetros ADSR efetivos associados à nota resolvida.
    #[must_use]
    pub const fn adsr_parameters(&self) -> SdatAdsrParameters {
        match self {
            Self::Pcm { adsr, .. } | Self::Psg { adsr, .. } => *adsr,
        }
    }
}

/// Nota de uma linha do tempo SSEQ com seu recurso de áudio resolvido.
///
/// Os tempos permanecem em ticks SSEQ. A resolução preserva os parâmetros
/// necessários para a etapa posterior de criação de vozes e mistura.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SdatTimelineNote<'a> {
    /// Tick em que a nota começa.
    pub tick: u64,
    /// Trilha que iniciou a nota.
    pub track: u8,
    /// Tecla MIDI original.
    pub key: u8,
    /// Velocidade original.
    pub velocity: u8,
    /// Duração em ticks.
    pub duration: u32,
    /// Tie ativo: a nota seguinte pode reutilizar a voz desta trilha.
    pub tie: bool,
    /// Volume do registro INFO SEQ (0..=127).
    pub sequence_volume: u8,
    /// Volume atual da trilha.
    pub volume: i16,
    /// Segundo volume da trilha (expression).
    pub expression: i16,
    /// Volume principal atual.
    pub main_volume: i16,
    /// Pan atual da trilha.
    pub pan: i16,
    /// Transposição atual em semitons.
    pub transpose: i16,
    /// Pitch bend atual da trilha.
    pub pitch_bend: i16,
    /// Alcance de pitch bend atual da trilha.
    pub bend_range: i16,
    /// Prioridade de canal da sequência, preservada do campo CPR de INFO SEQ.
    pub sequence_channel_priority: u8,
    /// Prioridade do player da sequência, preservada do campo PPR de INFO SEQ.
    pub sequence_player_priority: u8,
    /// Player associado à sequência, preservado do campo PLY de INFO SEQ.
    pub sequence_player_id: u8,
    /// Prioridade explícita desta trilha definida por SSEQ 0xC6.
    pub track_priority: Option<u8>,
    /// Sample PCM ou descritor de voz PSG validado.
    pub resolved: SdatResolvedNote<'a>,
}

/// Erro ao seguir uma referência de áudio entre as tabelas e os arquivos SDAT.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SdatAudioError {
    /// Um comando SSEQ selecionou um banco MIDI não zero sem mapeamento confirmado
    /// para a tabela INFO BANK do SDAT.
    UnsupportedSequenceBankSelect {
        /// Índice da sequência INFO que contém a nota.
        sequence_index: usize,
        /// Seleção MIDI codificada pelo comando SSEQ 0x81.
        bank_select: u32,
    },
    /// A tabela INFO não contém a entrada solicitada.
    MissingInfoEntry {
        /// Tabela INFO consultada.
        record: SdatRecordKind,
        /// Índice procurado.
        index: usize,
    },
    /// O registro INFO não contém o campo esperado.
    MissingInfoField {
        /// Tabela que deveria conter o campo.
        record: SdatRecordKind,
        /// Índice procurado.
        index: usize,
        /// Campo esperado.
        field: &'static str,
    },
    /// O File ID indicado em INFO não existe na FAT.
    MissingResourceFile {
        /// Categoria INFO que referencia o recurso.
        record: SdatRecordKind,
        /// Índice da entrada INFO.
        index: usize,
        /// File ID declarado.
        file_id: u16,
    },
    /// O registro BANK não tem um slot WAVEARC local utilizável.
    InvalidWaveArchiveSlot {
        /// Índice do registro BANK.
        bank_index: usize,
        /// Slot local usado pelo NoteInfo.
        local_slot: u16,
    },
    /// O slot WAVEARC existe, mas foi marcado como não utilizado.
    EmptyWaveArchiveSlot {
        /// Índice do registro BANK.
        bank_index: usize,
        /// Slot local vazio.
        local_slot: u16,
    },
    /// O registro BANK aponta para uma posição sem entrada na tabela WAVEARC.
    MissingWaveArchiveEntry {
        /// Índice global declarado em BANK.
        wave_archive_index: u16,
    },
    /// O instrumento não existe na tabela SBNK.
    MissingInstrument {
        /// Índice direto de BANK.
        bank_index: usize,
        /// Instrumento procurado.
        instrument_index: usize,
    },
    /// O instrumento não contém uma nota para a tecla solicitada.
    NoNoteForKey {
        /// Índice direto de BANK.
        bank_index: usize,
        /// Instrumento SBNK.
        instrument_index: usize,
        /// Tecla MIDI.
        key: u8,
    },
    /// O tipo local da definição não é coberto pelo resolvedor PCM/PSG.
    UnsupportedNoteType {
        /// Código de tipo da entrada ou prefixo regional.
        type_code: u16,
        /// Índice do instrumento.
        instrument_index: usize,
    },
    /// O índice SWAV não existe dentro do SWAR resolvido.
    MissingWaveSample {
        /// Índice global WAVEARC.
        wave_archive_index: u16,
        /// File ID FAT do SWAR.
        file_id: u16,
        /// Índice SWAV procurado.
        wave_id: u16,
    },
    /// O arquivo SBNK existe, mas seu conteúdo não é válido.
    InvalidBank {
        /// File ID FAT do SBNK.
        file_id: u16,
        /// Falha estrutural no SBNK.
        source: SbnkError,
    },
    /// O arquivo SWAR existe, mas seu conteúdo não é válido.
    InvalidWaveArchive {
        /// Índice global WAVEARC.
        wave_archive_index: u16,
        /// File ID FAT do SWAR.
        file_id: u16,
        /// Falha estrutural no SWAR.
        source: SwarError,
    },
}

impl Display for SdatAudioError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedSequenceBankSelect {
                sequence_index,
                bank_select,
            } => write!(
                formatter,
                "seleção MIDI de banco {bank_select} da sequência #{sequence_index} ainda não tem mapeamento confirmado para INFO BANK"
            ),
            Self::MissingInfoEntry { record, index } => {
                write!(formatter, "entrada INFO {record} #{index} ausente")
            }
            Self::MissingInfoField {
                record,
                index,
                field,
            } => write!(
                formatter,
                "campo {field} ausente no registro INFO {record} #{index}"
            ),
            Self::MissingResourceFile {
                record,
                index,
                file_id,
            } => write!(
                formatter,
                "recurso {record} #{index} aponta para File ID {file_id}, ausente na FAT"
            ),
            Self::InvalidWaveArchiveSlot {
                bank_index,
                local_slot,
            } => write!(
                formatter,
                "slot WAVEARC local {local_slot} inválido no BANK #{bank_index}; esperado 0..3"
            ),
            Self::EmptyWaveArchiveSlot {
                bank_index,
                local_slot,
            } => write!(
                formatter,
                "slot WAVEARC local {local_slot} do BANK #{bank_index} está vazio"
            ),
            Self::MissingWaveArchiveEntry { wave_archive_index } => write!(
                formatter,
                "entrada INFO WAVEARC #{wave_archive_index} não existe"
            ),
            Self::MissingInstrument {
                bank_index,
                instrument_index,
            } => write!(
                formatter,
                "instrumento SBNK #{instrument_index} não existe no BANK #{bank_index}"
            ),
            Self::NoNoteForKey {
                bank_index,
                instrument_index,
                key,
            } => write!(
                formatter,
                "instrumento #{instrument_index} do BANK #{bank_index} não define nota para a tecla {key}"
            ),
            Self::UnsupportedNoteType {
                type_code,
                instrument_index,
            } => write!(
                formatter,
                "tipo de nota {type_code} do instrumento #{instrument_index} não pode ser resolvido como PCM ou PSG"
            ),
            Self::MissingWaveSample {
                wave_archive_index,
                file_id,
                wave_id,
            } => write!(
                formatter,
                "SWAV #{wave_id} não existe no WAVEARC #{wave_archive_index} (File ID {file_id})"
            ),
            Self::InvalidBank { file_id, source } => {
                write!(formatter, "SBNK File ID {file_id} inválido: {source}")
            }
            Self::InvalidWaveArchive {
                wave_archive_index,
                file_id,
                source,
            } => write!(
                formatter,
                "SWAR do WAVEARC #{wave_archive_index}, File ID {file_id}, inválido: {source}"
            ),
        }
    }
}

impl Error for SdatAudioError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::InvalidBank { source, .. } => Some(source),
            Self::InvalidWaveArchive { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Resolve a nota selecionada pelo SSEQ até PCM/SWAV ou uma voz PSG.
///
/// O campo BANK de SEQ é tratado como índice direto da tabela BANK. Para PCM,
/// o slot WAVEARC local do NoteInfo seleciona um dos quatro IDs no BANK; a
/// entrada WAVEARC global fornece o File ID FAT do SWAR e o wave ID seleciona
/// o SWAV. Tipos 2 e 3 retornam PSG sem tocar na cadeia de WAVEARC.
#[derive(Debug)]
struct CachedWaveArchive<'a> {
    wave_archive_index: u16,
    file_id: u16,
    archive: SwarArchive<'a>,
}

/// Resolvedor reutilizável de recursos de áudio de uma sequência SDAT.
///
/// O SBNK associado à sequência é interpretado uma única vez. Os arquivos
/// SWAR são carregados sob demanda e mantidos em cache por slot local WAVEARC
/// (no máximo quatro por banco). As amostras continuam emprestadas do SDAT.
pub struct SdatSequenceAudioResolver<'archive, 'info, 'data> {
    archive: &'archive SdatArchive<'data>,
    info: &'info SdatInfo<'data>,
    sequence_index: usize,
    bank_index: usize,
    bank_file_id: u16,
    bank_info: crate::SdatInfoEntry<'data>,
    bank: SbnkFile,
    wave_archives: [Option<CachedWaveArchive<'data>>; 4],
    #[cfg(test)]
    wave_archive_parse_count: usize,
}

impl<'archive, 'info, 'data> SdatSequenceAudioResolver<'archive, 'info, 'data> {
    /// Cria o contexto de resolução e valida o SEQ, BANK e SBNK associados.
    ///
    /// Use a mesma instância para resolver todas as notas de uma sequência.
    /// Os SWAR só serão interpretados quando uma nota PCM utilizar seu slot.
    ///
    /// # Errors
    ///
    /// Retorna erro se os registros INFO SEQ/BANK ou o recurso SBNK estiverem
    /// ausentes ou inválidos.
    pub fn new(
        archive: &'archive SdatArchive<'data>,
        info: &'info SdatInfo<'data>,
        sequence_index: usize,
    ) -> Result<Self, SdatAudioError> {
        let sequence = info.entry(SdatRecordKind::Sequence, sequence_index).ok_or(
            SdatAudioError::MissingInfoEntry {
                record: SdatRecordKind::Sequence,
                index: sequence_index,
            },
        )?;
        let bank_index_u16 =
            sequence
                .sequence_bank_index()
                .ok_or(SdatAudioError::MissingInfoField {
                    record: SdatRecordKind::Sequence,
                    index: sequence_index,
                    field: "bank index",
                })?;
        let bank_index = usize::from(bank_index_u16);
        let bank_info = info.entry(SdatRecordKind::Bank, bank_index).ok_or(
            SdatAudioError::MissingInfoEntry {
                record: SdatRecordKind::Bank,
                index: bank_index,
            },
        )?;
        let bank_file_id = bank_info
            .file_id()
            .ok_or(SdatAudioError::MissingInfoField {
                record: SdatRecordKind::Bank,
                index: bank_index,
                field: "File ID",
            })?;
        let bank_bytes =
            archive
                .file(usize::from(bank_file_id))
                .ok_or(SdatAudioError::MissingResourceFile {
                    record: SdatRecordKind::Bank,
                    index: bank_index,
                    file_id: bank_file_id,
                })?;
        let bank = SbnkFile::parse(bank_bytes).map_err(|source| SdatAudioError::InvalidBank {
            file_id: bank_file_id,
            source,
        })?;

        Ok(Self {
            archive,
            info,
            sequence_index,
            bank_index,
            bank_file_id,
            bank_info,
            bank,
            wave_archives: std::array::from_fn(|_| None),
            #[cfg(test)]
            wave_archive_parse_count: 0,
        })
    }

    /// Resolve um instrumento e uma tecla em PCM/SWAV ou em um descritor PSG.
    ///
    /// O cache de SWAR é específico desta sequência/banco. Tipos PSG não
    /// inicializam entradas WAVEARC. A função não cria voz nem mistura áudio.
    ///
    /// # Errors
    ///
    /// Retorna erro para instrumentos, regiões, slots, arquivos ou samples
    /// ausentes, inválidos ou ainda não suportados.
    pub fn resolve_note(
        &mut self,
        instrument_index: usize,
        key: u8,
    ) -> Result<SdatResolvedNote<'data>, SdatAudioError> {
        self.resolve_note_with_overrides(instrument_index, key, SseqAdsrOverrides::default())
    }

    /// Resolve a nota e combina o NoteInfo com os overrides ADSR da trilha.
    pub fn resolve_note_with_overrides(
        &mut self,
        instrument_index: usize,
        key: u8,
        overrides: SseqAdsrOverrides,
    ) -> Result<SdatResolvedNote<'data>, SdatAudioError> {
        let instrument =
            self.bank
                .entry(instrument_index)
                .ok_or(SdatAudioError::MissingInstrument {
                    bank_index: self.bank_index,
                    instrument_index,
                })?;
        let selection =
            instrument
                .note_selection_for_key(key)
                .ok_or(SdatAudioError::NoNoteForKey {
                    bank_index: self.bank_index,
                    instrument_index,
                    key,
                })?;

        let adsr = SdatAdsrParameters::from_note(selection.note(), overrides);

        match selection.type_code() {
            2 => {
                return Ok(SdatResolvedNote::Psg {
                    sequence_index: self.sequence_index,
                    bank_index: self.bank_index,
                    bank_file_id: self.bank_file_id,
                    instrument_index,
                    key,
                    adsr,
                    note: selection.note(),
                    kind: SdatPsgKind::Square,
                    duty: Some(selection.note().wave_id_or_duty()),
                });
            }
            3 => {
                return Ok(SdatResolvedNote::Psg {
                    sequence_index: self.sequence_index,
                    bank_index: self.bank_index,
                    bank_file_id: self.bank_file_id,
                    instrument_index,
                    key,
                    adsr,
                    note: selection.note(),
                    kind: SdatPsgKind::Noise,
                    duty: None,
                });
            }
            1 => {}
            type_code => {
                return Err(SdatAudioError::UnsupportedNoteType {
                    type_code,
                    instrument_index,
                });
            }
        }

        let note = selection.note();
        let local_slot = usize::from(note.wave_archive_slot());
        if local_slot >= self.wave_archives.len() {
            return Err(SdatAudioError::InvalidWaveArchiveSlot {
                bank_index: self.bank_index,
                local_slot: note.wave_archive_slot(),
            });
        }
        let wave_archive_index = self
            .bank_info
            .bank_wave_archive_index(local_slot)
            .ok_or(SdatAudioError::InvalidWaveArchiveSlot {
                bank_index: self.bank_index,
                local_slot: note.wave_archive_slot(),
            })?
            .ok_or(SdatAudioError::EmptyWaveArchiveSlot {
                bank_index: self.bank_index,
                local_slot: note.wave_archive_slot(),
            })?;

        if self.wave_archives[local_slot].is_none() {
            let wave_archive_info = self
                .info
                .entry(SdatRecordKind::WaveArchive, usize::from(wave_archive_index))
                .ok_or(SdatAudioError::MissingWaveArchiveEntry { wave_archive_index })?;
            let wave_archive_file_id =
                wave_archive_info
                    .file_id()
                    .ok_or(SdatAudioError::MissingInfoField {
                        record: SdatRecordKind::WaveArchive,
                        index: usize::from(wave_archive_index),
                        field: "File ID",
                    })?;
            let wave_archive_bytes = self.archive.file(usize::from(wave_archive_file_id)).ok_or(
                SdatAudioError::MissingResourceFile {
                    record: SdatRecordKind::WaveArchive,
                    index: usize::from(wave_archive_index),
                    file_id: wave_archive_file_id,
                },
            )?;
            let parsed = SwarArchive::parse(wave_archive_bytes).map_err(|source| {
                SdatAudioError::InvalidWaveArchive {
                    wave_archive_index,
                    file_id: wave_archive_file_id,
                    source,
                }
            })?;
            self.wave_archives[local_slot] = Some(CachedWaveArchive {
                wave_archive_index,
                file_id: wave_archive_file_id,
                archive: parsed,
            });
            #[cfg(test)]
            {
                self.wave_archive_parse_count += 1;
            }
        }

        let cached = self.wave_archives[local_slot]
            .as_ref()
            .expect("WAVEARC cache slot is initialized above");
        let wave_id = note.wave_id_or_duty();
        let sample = cached.archive.sample(usize::from(wave_id)).ok_or(
            SdatAudioError::MissingWaveSample {
                wave_archive_index: cached.wave_archive_index,
                file_id: cached.file_id,
                wave_id,
            },
        )?;

        Ok(SdatResolvedNote::Pcm {
            sequence_index: self.sequence_index,
            bank_index: self.bank_index,
            bank_file_id: self.bank_file_id,
            instrument_index,
            key,
            adsr,
            selection,
            wave_archive_index: cached.wave_archive_index,
            wave_archive_file_id: cached.file_id,
            wave_id,
            sample,
        })
    }
}

impl<'a> SdatArchive<'a> {
    /// Resolve todas as notas de uma linha do tempo SSEQ até PCM/SWAV ou PSG.
    ///
    /// Um único resolvedor é reutilizado durante toda a linha do tempo: SBNK
    /// é interpretado uma vez e os SWAR usados são mantidos em cache por slot.
    /// O banco INFO associado ao registro SEQ é usado quando a trilha não
    /// emitiu seleção de banco ou quando o comando SSEQ 0x81 selecionou banco
    /// MIDI zero. Seleções MIDI não zero são recusadas até que seu mapeamento
    /// para a tabela INFO BANK seja confirmado.
    ///
    /// Eventos que não são notas são ignorados. A ordem temporal e a ordem de
    /// desempate já produzidas pela linha do tempo são preservadas.
    ///
    /// # Errors
    ///
    /// Retorna erro se uma nota selecionar banco MIDI não zero ainda não
    /// suportado ou se sua cadeia INFO/BANK/WAVEARC/SWAR/SWAV estiver ausente
    /// ou inválida.
    pub fn resolve_timeline_notes(
        &self,
        info: &SdatInfo<'a>,
        sequence_index: usize,
        timeline: &SseqTimeline,
    ) -> Result<Vec<SdatTimelineNote<'a>>, SdatAudioError> {
        let sequence_info = info.entry(SdatRecordKind::Sequence, sequence_index).ok_or(
            SdatAudioError::MissingInfoEntry {
                record: SdatRecordKind::Sequence,
                index: sequence_index,
            },
        )?;
        let sequence_channel_priority =
            sequence_info
                .sequence_channel_priority()
                .ok_or(SdatAudioError::MissingInfoField {
                    record: SdatRecordKind::Sequence,
                    index: sequence_index,
                    field: "channel priority",
                })?;
        let sequence_player_priority =
            sequence_info
                .sequence_player_priority()
                .ok_or(SdatAudioError::MissingInfoField {
                    record: SdatRecordKind::Sequence,
                    index: sequence_index,
                    field: "player priority",
                })?;
        let sequence_player_id =
            sequence_info
                .sequence_player_id()
                .ok_or(SdatAudioError::MissingInfoField {
                    record: SdatRecordKind::Sequence,
                    index: sequence_index,
                    field: "player ID",
                })?;
        let sequence_volume = sequence_info
            .volume()
            .ok_or(SdatAudioError::MissingInfoField {
                record: SdatRecordKind::Sequence,
                index: sequence_index,
                field: "sequence volume",
            })?;

        let mut resolver = SdatSequenceAudioResolver::new(self, info, sequence_index)?;
        let mut resolved_notes = Vec::new();

        for event in timeline.events() {
            let SseqTimelineEvent::Note {
                tick,
                track,
                key,
                velocity,
                duration,
                bank_id,
                instrument_id,
                volume,
                expression,
                main_volume,
                pan,
                transpose,
                pitch_bend,
                bend_range,
                adsr_overrides,
                track_priority,
                tie,
            } = event
            else {
                continue;
            };

            if let Some(bank_select) = *bank_id
                && bank_select != 0
            {
                return Err(SdatAudioError::UnsupportedSequenceBankSelect {
                    sequence_index,
                    bank_select,
                });
            }

            let resolved = resolver.resolve_note_with_overrides(
                usize::from(*instrument_id),
                *key,
                *adsr_overrides,
            )?;
            resolved_notes.push(SdatTimelineNote {
                tick: *tick,
                track: *track,
                key: *key,
                velocity: *velocity,
                duration: *duration,
                tie: *tie,
                sequence_volume,
                volume: *volume,
                expression: *expression,
                main_volume: *main_volume,
                pan: *pan,
                transpose: *transpose,
                pitch_bend: *pitch_bend,
                bend_range: *bend_range,
                sequence_channel_priority,
                sequence_player_priority,
                sequence_player_id,
                track_priority: *track_priority,
                resolved,
            });
        }

        Ok(resolved_notes)
    }

    /// Resolve uma nota de SSEQ até um sample PCM ou uma voz PSG.
    ///
    /// Este atalho cria um resolvedor temporário. Para resolver várias notas
    /// da mesma sequência com cache de SBNK e SWAR, reutilize
    /// SdatSequenceAudioResolver diretamente.
    ///
    /// # Errors
    ///
    /// Retorna SdatAudioError quando uma tabela, entrada FAT, instrumento,
    /// slot WAVEARC, arquivo SWAR ou sample SWAV está ausente ou inválido.
    pub fn resolve_sequence_note(
        &self,
        info: &SdatInfo<'a>,
        sequence_index: usize,
        instrument_index: usize,
        key: u8,
    ) -> Result<SdatResolvedNote<'a>, SdatAudioError> {
        SdatSequenceAudioResolver::new(self, info, sequence_index)?
            .resolve_note(instrument_index, key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn put_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn align4(bytes: &mut Vec<u8>) {
        while !bytes.len().is_multiple_of(4) {
            bytes.push(0);
        }
    }

    fn make_sseq(commands: &[u8]) -> Vec<u8> {
        let file_size = 0x1C + commands.len();
        let mut bytes = vec![0; file_size];
        bytes[..4].copy_from_slice(b"SSEQ");
        put_u16(&mut bytes, 4, 0xFEFF);
        put_u16(&mut bytes, 6, 0x0100);
        put_u32(&mut bytes, 8, u32::try_from(file_size).unwrap());
        put_u16(&mut bytes, 0x0C, 0x10);
        put_u16(&mut bytes, 0x0E, 1);
        bytes[0x10..0x14].copy_from_slice(b"DATA");
        put_u32(
            &mut bytes,
            0x14,
            u32::try_from(0x0C + commands.len()).unwrap(),
        );
        put_u32(&mut bytes, 0x18, 0x1C);
        bytes[0x1C..].copy_from_slice(commands);
        bytes
    }

    fn run_timeline(commands: &[u8]) -> SseqTimeline {
        let bytes = make_sseq(commands);
        let sequence = crate::SseqFile::parse(&bytes).expect("SSEQ sintético válido");
        SseqTimeline::run(sequence, crate::SseqRunLimits::default())
            .expect("linha do tempo SSEQ válida")
    }

    fn new_info() -> Vec<u8> {
        let mut bytes = vec![0; 0x40];
        bytes[..4].copy_from_slice(b"INFO");
        bytes
    }

    fn add_info_table(block: &mut Vec<u8>, kind: SdatRecordKind, record: Vec<u8>) {
        align4(block);
        let table_offset = block.len();
        put_u32(
            block,
            8 + kind.index() * 4,
            u32::try_from(table_offset).unwrap(),
        );
        block.extend_from_slice(&1u32.to_le_bytes());
        let record_pointer_offset = block.len();
        block.extend_from_slice(&0u32.to_le_bytes());
        align4(block);
        let record_offset = block.len();
        put_u32(
            block,
            record_pointer_offset,
            u32::try_from(record_offset).unwrap(),
        );
        block.extend_from_slice(&record);
    }

    fn finish_info(block: &mut [u8]) {
        let size = u32::try_from(block.len()).unwrap();
        put_u32(block, 4, size);
    }

    fn make_sbnk(
        instrument_type: u8,
        wave_id: u16,
        wave_archive_slot: u16,
        note_parameters: [u8; 6],
    ) -> Vec<u8> {
        let record_offset = 0x40usize;
        let data_size = 8 + 0x24 + 4 + 10;
        let file_size = 0x10 + data_size;
        let mut bytes = vec![0; file_size];
        bytes[..4].copy_from_slice(b"SBNK");
        put_u16(&mut bytes, 4, 0xFEFF);
        put_u16(&mut bytes, 6, 0x0100);
        put_u32(&mut bytes, 8, u32::try_from(file_size).unwrap());
        put_u16(&mut bytes, 0x0C, 0x10);
        put_u16(&mut bytes, 0x0E, 1);
        bytes[0x10..0x14].copy_from_slice(b"DATA");
        put_u32(&mut bytes, 0x14, u32::try_from(data_size).unwrap());
        put_u32(&mut bytes, 0x10 + 8 + 0x20, 1);
        let entry = 0x10 + 8 + 0x24;
        bytes[entry] = instrument_type;
        put_u16(
            &mut bytes,
            entry + 1,
            if instrument_type == 0 || instrument_type == 5 {
                0
            } else {
                u16::try_from(record_offset).unwrap()
            },
        );
        bytes[entry + 3] = 0;
        put_u16(&mut bytes, record_offset, wave_id);
        put_u16(&mut bytes, record_offset + 2, wave_archive_slot);
        bytes[record_offset + 4..record_offset + 10].copy_from_slice(&note_parameters);
        bytes
    }

    fn make_swar() -> Vec<u8> {
        let sample_data = [0x80, 0xFF, 0x00, 0x7F];
        let sample_offset = 0x40usize;
        let data_size = 8 + 0x24 + 4 + 12 + sample_data.len();
        let file_size = 0x10 + data_size;
        let mut bytes = vec![0; file_size];

        bytes[..4].copy_from_slice(b"SWAR");
        put_u16(&mut bytes, 4, 0xFEFF);
        put_u16(&mut bytes, 6, 0x0100);
        put_u32(&mut bytes, 8, u32::try_from(file_size).unwrap());
        put_u16(&mut bytes, 0x0C, 0x10);
        put_u16(&mut bytes, 0x0E, 1);
        bytes[0x10..0x14].copy_from_slice(b"DATA");
        put_u32(&mut bytes, 0x14, u32::try_from(data_size).unwrap());
        put_u32(&mut bytes, 0x10 + 8 + 0x20, 1);
        put_u32(
            &mut bytes,
            0x10 + 8 + 0x24,
            u32::try_from(sample_offset).unwrap(),
        );
        bytes[sample_offset] = 0;
        bytes[sample_offset + 1] = 0;
        put_u16(&mut bytes, sample_offset + 2, 22_050);
        put_u16(&mut bytes, sample_offset + 4, 760);
        put_u16(&mut bytes, sample_offset + 6, 0);
        put_u32(&mut bytes, sample_offset + 8, 1);
        bytes[sample_offset + 12..].copy_from_slice(&sample_data);
        bytes
    }

    fn make_sdat(
        instrument_type: u8,
        wave_id: u16,
        local_slot: u16,
        with_wave_table: bool,
    ) -> Vec<u8> {
        make_sdat_with_note_parameters(
            instrument_type,
            wave_id,
            local_slot,
            with_wave_table,
            [60, 100, 80, 64, 50, 64],
        )
    }

    fn make_sdat_with_note_parameters(
        instrument_type: u8,
        wave_id: u16,
        local_slot: u16,
        with_wave_table: bool,
        note_parameters: [u8; 6],
    ) -> Vec<u8> {
        let mut info = new_info();
        let mut sequence = vec![0; 12];
        put_u16(&mut sequence, 0, 2);
        put_u16(&mut sequence, 4, 0);
        sequence[6] = 100;
        sequence[7] = 64;
        sequence[8] = 32;
        sequence[9] = 3;
        add_info_table(&mut info, SdatRecordKind::Sequence, sequence);

        let mut bank = vec![0; 12];
        put_u16(&mut bank, 0, 0);
        put_u16(&mut bank, 4, if with_wave_table { 0 } else { u16::MAX });
        put_u16(&mut bank, 6, u16::MAX);
        put_u16(&mut bank, 8, u16::MAX);
        put_u16(&mut bank, 10, u16::MAX);
        add_info_table(&mut info, SdatRecordKind::Bank, bank);

        if with_wave_table {
            let mut wave_archive = vec![0; 4];
            put_u16(&mut wave_archive, 0, 1);
            add_info_table(&mut info, SdatRecordKind::WaveArchive, wave_archive);
        }
        finish_info(&mut info);

        let bank_bytes = make_sbnk(instrument_type, wave_id, local_slot, note_parameters);
        let wave_bytes = make_swar();
        let dummy_sequence = vec![0; 4];
        let resources = if with_wave_table {
            vec![bank_bytes, wave_bytes, dummy_sequence]
        } else {
            vec![bank_bytes, dummy_sequence]
        };

        let info_offset = 0x40usize;
        let fat_offset = info_offset + info.len();
        let fat_size = 12 + resources.len() * 16;
        let files_offset = fat_offset + fat_size;
        let files_data_size = resources.iter().map(Vec::len).sum::<usize>();
        let files_size = 12 + files_data_size;
        let file_size = files_offset + files_size;
        let mut bytes = vec![0; file_size];

        bytes[..4].copy_from_slice(b"SDAT");
        put_u16(&mut bytes, 4, 0xFEFF);
        put_u16(&mut bytes, 6, 0x0100);
        put_u32(&mut bytes, 8, u32::try_from(file_size).unwrap());
        put_u16(&mut bytes, 0x0C, 0x40);
        put_u16(&mut bytes, 0x0E, 3);
        put_u32(&mut bytes, 0x18, u32::try_from(info_offset).unwrap());
        put_u32(&mut bytes, 0x1C, u32::try_from(info.len()).unwrap());
        bytes[info_offset..info_offset + info.len()].copy_from_slice(&info);

        put_u32(&mut bytes, 0x20, u32::try_from(fat_offset).unwrap());
        put_u32(&mut bytes, 0x24, u32::try_from(fat_size).unwrap());
        bytes[fat_offset..fat_offset + 4].copy_from_slice(b"FAT ");
        put_u32(&mut bytes, fat_offset + 4, u32::try_from(fat_size).unwrap());
        put_u32(
            &mut bytes,
            fat_offset + 8,
            u32::try_from(resources.len()).unwrap(),
        );

        put_u32(&mut bytes, 0x28, u32::try_from(files_offset).unwrap());
        put_u32(&mut bytes, 0x2C, u32::try_from(files_size).unwrap());
        bytes[files_offset..files_offset + 4].copy_from_slice(b"FILE");
        put_u32(
            &mut bytes,
            files_offset + 4,
            u32::try_from(files_size).unwrap(),
        );
        put_u32(
            &mut bytes,
            files_offset + 8,
            u32::try_from(resources.len()).unwrap(),
        );

        let mut file_cursor = files_offset + 12;
        for (index, resource) in resources.iter().enumerate() {
            let fat_entry = fat_offset + 12 + index * 16;
            put_u32(&mut bytes, fat_entry, u32::try_from(file_cursor).unwrap());
            put_u32(
                &mut bytes,
                fat_entry + 4,
                u32::try_from(resource.len()).unwrap(),
            );
            bytes[file_cursor..file_cursor + resource.len()].copy_from_slice(resource);
            file_cursor += resource.len();
        }
        bytes
    }

    #[test]
    fn resolves_timeline_notes_to_pcm_and_preserves_track_parameters() {
        let bytes = make_sdat(1, 0, 0, true);
        let archive = SdatArchive::parse(&bytes).unwrap();
        let info = archive.parse_info().unwrap();

        for commands in [
            &[0x3C, 0x64, 0x05, 0xFF][..],
            &[0xC6, 0x70, 0x81, 0x00, 0x3C, 0x64, 0x05, 0xFF][..],
        ] {
            let timeline = run_timeline(commands);
            let notes = archive
                .resolve_timeline_notes(&info, 0, &timeline)
                .expect("nota usa o BANK associado à sequência");

            assert_eq!(notes.len(), 1);
            let note = notes[0];
            assert_eq!(note.tick, 0);
            assert_eq!(note.track, 0);
            assert_eq!(note.key, 0x3C);
            assert_eq!(note.velocity, 0x64);
            assert_eq!(note.duration, 5);
            assert_eq!(note.volume, 127);
            assert_eq!(note.main_volume, 127);
            assert_eq!(note.pan, 64);
            assert_eq!(note.transpose, 0);
            assert_eq!(note.sequence_channel_priority, 64);
            assert_eq!(note.sequence_player_priority, 32);
            assert_eq!(note.sequence_player_id, 3);
            assert_eq!(note.track_priority, (commands[0] == 0xC6).then_some(0x70));

            let SdatResolvedNote::Pcm {
                bank_index,
                instrument_index,
                sample,
                ..
            } = note.resolved
            else {
                panic!("esperava sample PCM resolvido");
            };
            assert_eq!(bank_index, 0);
            assert_eq!(instrument_index, 0);
            assert_eq!(sample.data(), &[0x80, 0xFF, 0x00, 0x7F]);
        }
    }

    #[test]
    fn scheduled_player_starts_notes_and_applies_key_off_at_the_exact_frame() {
        let bytes = make_sdat(2, 3, u16::MAX, false);
        let archive = SdatArchive::parse(&bytes).unwrap();
        let info = archive.parse_info().unwrap();
        let timeline = run_timeline(&[
            0xD0, 0x00, // zero attack
            0xD1, 0x00, // zero decay
            0xD2, 0x7F, // full sustain
            0xD3, 0x00, // minimum release rate
            0xD5, 0x40, // expression 64
            0x3C, 0x7F, 0x02, // C4, velocity 127, two ticks
            0xFF,
        ]);
        let frame_timeline = crate::SseqFrameTimeline::new(&timeline, 32_768).unwrap();
        let notes = archive.resolve_timeline_notes(&info, 0, &timeline).unwrap();
        assert_eq!(notes[0].sequence_volume, 100);
        assert_eq!(notes[0].expression, 64);

        let mut player =
            crate::SdatSequencePlayer::new(&timeline, &frame_timeline, notes, 32_768).unwrap();
        assert_eq!(player.current_frame(), 0);
        assert_eq!(player.active_voice_count(), 0);

        let note_off_frame = frame_timeline
            .events()
            .iter()
            .find_map(|event| event.note_end_frame())
            .unwrap();
        assert_eq!(note_off_frame, 683);
        let effective_note_off_frame = 1_638; // gate mínimo PSG de 50 ms em 32768 Hz

        let mut before_key_off = vec![0.0; effective_note_off_frame * 2];
        assert_eq!(
            player.render(&mut before_key_off).unwrap(),
            effective_note_off_frame
        );
        assert!(before_key_off.iter().any(|sample| *sample != 0.0));
        assert_eq!(player.current_frame(), effective_note_off_frame as u64);
        assert_eq!(player.active_voice_count(), 1);
        assert_eq!(player.occupied_channel_count(), 1);
        assert_eq!(player.active_channel_mask(), 1);

        let mut first_release_frame = [0.0; 2];
        assert_eq!(player.render(&mut first_release_frame).unwrap(), 1);
        assert!(first_release_frame.iter().any(|sample| *sample != 0.0));
        assert_eq!(player.active_voice_count(), 1);
        assert_eq!(player.occupied_channel_count(), 1);

        let mut release_tail = vec![0.0; 700 * 2];
        assert_eq!(player.render(&mut release_tail).unwrap(), 700);
        assert_eq!(player.active_voice_count(), 0);
        assert_eq!(player.occupied_channel_count(), 0);
        assert_eq!(player.active_channel_mask(), 0);
        assert!(player.is_finished());
    }

    #[test]
    fn disabled_release_stops_a_continuous_psg_voice_at_key_off() {
        let bytes = make_sdat(2, 3, u16::MAX, false);
        let archive = SdatArchive::parse(&bytes).unwrap();
        let info = archive.parse_info().unwrap();
        let timeline = run_timeline(&[
            0xD0, 0x00, 0xD1, 0x00, 0xD2, 0x7F, 0xD3, 0xFF, // SND_BANK_DISABLE_RELEASE
            0x3C, 0x7F, 0x01, 0xFF,
        ]);
        let frame_timeline = crate::SseqFrameTimeline::new(&timeline, 32_768).unwrap();
        let notes = archive.resolve_timeline_notes(&info, 0, &timeline).unwrap();
        let mut player =
            crate::SdatSequencePlayer::new(&timeline, &frame_timeline, notes, 32_768).unwrap();

        let note_off_frame = frame_timeline
            .events()
            .iter()
            .find_map(|event| event.note_end_frame())
            .unwrap()
            .max(1_638);
        let mut before_key_off = vec![0.0; note_off_frame as usize * 2];
        player.render(&mut before_key_off).unwrap();
        assert_eq!(player.active_voice_count(), 1);

        let mut after_key_off = [1.0; 2];
        player.render(&mut after_key_off).unwrap();
        assert_eq!(after_key_off, [0.0, 0.0]);
        assert_eq!(player.active_voice_count(), 0);
        assert_eq!(player.occupied_channel_count(), 0);
        assert_eq!(player.voice_overflows(), 0);
        assert!(player.is_finished());
    }

    #[test]
    fn scheduled_player_holds_one_shot_pcm_until_gate_and_release_finish() {
        let bytes = make_sdat(1, 0, 0, true);
        let archive = SdatArchive::parse(&bytes).unwrap();
        let info = archive.parse_info().unwrap();
        let timeline = run_timeline(&[
            0xD0, 0x00, // ataque instantâneo
            0xD1, 0x00, // decaimento instantâneo
            0xD2, 0x7F, // sustain máximo
            0xD3, 0x00, // release mínimo
            0xC7, 0x00, // não esperar pela duração da nota
            0x3C, 0x7F, 0x0A, // C4, velocidade máxima, gate de dez ticks
            0xFF,
        ]);
        let frame_timeline = crate::SseqFrameTimeline::new(&timeline, 32_768).unwrap();
        let notes = archive.resolve_timeline_notes(&info, 0, &timeline).unwrap();
        let mut player =
            crate::SdatSequencePlayer::new(&timeline, &frame_timeline, notes, 32_768).unwrap();

        let note_off_frame = frame_timeline
            .events()
            .iter()
            .find_map(|event| event.note_end_frame())
            .unwrap();
        assert!(note_off_frame > 3_000);

        let mut through_gate = vec![0.0; note_off_frame as usize * 2];
        player.render(&mut through_gate).unwrap();
        let final_left = through_gate[through_gate.len() - 2];
        let final_right = through_gate[through_gate.len() - 1];
        assert!(final_left > 20_000.0);
        assert!(final_right > 20_000.0);
        assert_eq!(player.current_frame(), note_off_frame);

        let mut first_release_frame = [0.0; 2];
        player.render(&mut first_release_frame).unwrap();
        assert!(first_release_frame[0] > 0.0);
        assert!(first_release_frame[1] > 0.0);
        assert_eq!(player.occupied_channel_count(), 1);

        let mut release_tail = vec![0.0; 700 * 2];
        player.render(&mut release_tail).unwrap();
        assert_eq!(player.active_voice_count(), 0);
        assert_eq!(player.occupied_channel_count(), 0);
        assert!(player.is_finished());
    }

    #[test]
    fn scheduled_player_uses_sixteen_channels_and_counts_dropped_notes() {
        let bytes = make_sdat(2, 3, u16::MAX, false);
        let archive = SdatArchive::parse(&bytes).unwrap();
        let info = archive.parse_info().unwrap();

        let mut commands = vec![
            0xD0, 0x00, // ataque instantâneo
            0xD1, 0x00, // decaimento instantâneo
            0xD2, 0x7F, // sustain máximo
            0xD3, 0x00, // release mínimo
            0xC7, 0x00, // notas sem espera: mesmo frame inicial
        ];
        for _ in 0..17 {
            commands.extend_from_slice(&[0x3C, 0x7F, 0x0A]); // C4, velocity 127, dez ticks
        }
        commands.extend_from_slice(&[0xFF]);
        let timeline = run_timeline(&commands);
        let frame_timeline = crate::SseqFrameTimeline::new(&timeline, 32_768).unwrap();
        let notes = archive.resolve_timeline_notes(&info, 0, &timeline).unwrap();
        assert_eq!(notes.len(), 17);

        let mut player =
            crate::SdatSequencePlayer::new(&timeline, &frame_timeline, notes, 32_768).unwrap();
        let mut first_frame = [0.0; 2];
        assert_eq!(player.render(&mut first_frame).unwrap(), 1);
        assert_eq!(player.occupied_channel_count(), 16);
        assert_eq!(player.active_voice_count(), 16);
        assert_eq!(player.active_channel_mask(), u16::MAX);
        assert_eq!(player.voice_overflows(), 1);

        let note_off_frame = frame_timeline
            .events()
            .iter()
            .find_map(|event| event.note_end_frame())
            .unwrap();
        assert!(note_off_frame > 1);
        let frames_until_key_off = note_off_frame as usize - 1;
        let mut before_key_off = vec![0.0; frames_until_key_off * 2];
        player.render(&mut before_key_off).unwrap();
        assert_eq!(player.current_frame(), note_off_frame);
        assert_eq!(player.occupied_channel_count(), 16);

        let mut release_frame = [0.0; 2];
        player.render(&mut release_frame).unwrap();
        assert_eq!(player.occupied_channel_count(), 16);
        assert_eq!(player.active_channel_mask(), u16::MAX);

        let mut release_tail = vec![0.0; 700 * 2];
        player.render(&mut release_tail).unwrap();
        assert_eq!(player.occupied_channel_count(), 0);
        assert_eq!(player.active_channel_mask(), 0);
        assert_eq!(player.voice_overflows(), 1);
        assert!(player.is_finished());
    }

    #[test]
    fn scheduled_player_reuses_the_lowest_channel_after_a_voice_stops() {
        let bytes = make_sdat(2, 3, u16::MAX, false);
        let archive = SdatArchive::parse(&bytes).unwrap();
        let info = archive.parse_info().unwrap();

        let mut commands = vec![
            0xD0, 0x00, // ataque instantâneo
            0xD1, 0x00, // decaimento instantâneo
            0xD2, 0x7F, // sustain máximo
            0xD3, 0xFF, // release desativado
            0xC7, 0x00, // notas sem espera
        ];
        for _ in 0..16 {
            commands.extend_from_slice(&[0x3C, 0x7F, 0x01]);
        }
        commands.extend_from_slice(&[
            0x80, 0x05, // espera cinco ticks, depois do gate mínimo PSG
            0x3C, 0x7F, 0x01, // a 17ª nota começa quando os canais são liberados
            0xFF,
        ]);
        let timeline = run_timeline(&commands);
        let frame_timeline = crate::SseqFrameTimeline::new(&timeline, 32_768).unwrap();
        let notes = archive.resolve_timeline_notes(&info, 0, &timeline).unwrap();
        assert_eq!(notes.len(), 17);

        let mut player =
            crate::SdatSequencePlayer::new(&timeline, &frame_timeline, notes, 32_768).unwrap();
        let mut initial_frame = [0.0; 2];
        player.render(&mut initial_frame).unwrap();
        assert_eq!(player.active_channel_mask(), u16::MAX);
        assert_eq!(player.voice_overflows(), 0);

        let first_key_off = frame_timeline
            .events()
            .iter()
            .find_map(|event| event.note_end_frame())
            .unwrap();
        let effective_key_off = first_key_off.max(1_638);
        let later_note_start = frame_timeline
            .events()
            .iter()
            .zip(timeline.events())
            .filter_map(|(frame, event)| {
                matches!(event, crate::SseqTimelineEvent::Note { .. }).then_some(frame.frame())
            })
            .nth(16)
            .unwrap();
        assert!(later_note_start > effective_key_off);

        let frames_until_gate = effective_key_off as usize - player.current_frame() as usize;
        let mut until_release = vec![0.0; frames_until_gate * 2];
        player.render(&mut until_release).unwrap();
        assert_eq!(player.current_frame(), effective_key_off);
        assert_eq!(player.occupied_channel_count(), 16);

        let mut released_frame = [0.0; 2];
        player.render(&mut released_frame).unwrap();
        assert_eq!(player.active_voice_count(), 0);
        assert_eq!(player.occupied_channel_count(), 0);
        assert_eq!(player.active_channel_mask(), 0);

        let frames_until_next_note = later_note_start as usize - player.current_frame() as usize;
        let mut gap = vec![0.0; frames_until_next_note * 2];
        player.render(&mut gap).unwrap();
        let mut next_frame = [0.0; 2];
        player.render(&mut next_frame).unwrap();
        assert_eq!(player.active_voice_count(), 1);
        assert_eq!(player.occupied_channel_count(), 1);
        assert_eq!(player.active_channel_mask(), 1);
        assert_eq!(player.voice_overflows(), 0);
    }

    #[test]
    fn resolves_timeline_psg_notes_without_a_wave_archive() {
        let bytes = make_sdat(2, 3, u16::MAX, false);
        let archive = SdatArchive::parse(&bytes).unwrap();
        let info = archive.parse_info().unwrap();
        let timeline = run_timeline(&[0x3C, 0x64, 0x01, 0xFF]);

        let notes = archive
            .resolve_timeline_notes(&info, 0, &timeline)
            .expect("nota PSG resolve sem WAVEARC");
        assert_eq!(notes.len(), 1);
        assert!(matches!(
            notes[0].resolved,
            SdatResolvedNote::Psg {
                kind: SdatPsgKind::Square,
                duty: Some(3),
                ..
            }
        ));
    }

    #[test]
    fn creates_pcm_voice_from_a_resolved_note_and_applies_track_transpose() {
        let bytes = make_sdat(1, 0, 0, true);
        let archive = SdatArchive::parse(&bytes).unwrap();
        let info = archive.parse_info().unwrap();
        let timeline = run_timeline(&[0x3C, 0x64, 0x05, 0xFF]);
        let mut note = archive.resolve_timeline_notes(&info, 0, &timeline).unwrap()[0];
        note.transpose = 12;

        let mut voice = note.create_voice(32_768).unwrap();
        assert_eq!(voice.kind(), crate::SdatAudioVoiceKind::Pcm);

        let crate::SdatAudioVoice::Pcm(pcm_voice) = &voice else {
            panic!("a nota resolvida PCM deve criar uma voz PCM");
        };
        assert!((pcm_voice.source_step() - 1.3458251953125).abs() < 0.0001);

        let mut output = [f64::NAN; 8];
        assert_eq!(voice.render(&mut output), 3);
        assert!(output[..3].iter().all(|value| value.is_finite()));
        assert!(output[3..].iter().all(|value| value.is_nan()));
        assert!(voice.is_finished());
    }

    #[test]
    fn creates_square_and_noise_voices_from_resolved_sseq_notes() {
        for (instrument_type, expected_kind) in [
            (2, crate::SdatAudioVoiceKind::PsgSquare),
            (3, crate::SdatAudioVoiceKind::PsgNoise),
        ] {
            let bytes = make_sdat(instrument_type, 3, u16::MAX, false);
            let archive = SdatArchive::parse(&bytes).unwrap();
            let info = archive.parse_info().unwrap();
            let timeline = run_timeline(&[0x45, 0x64, 0x04, 0xFF]);
            let note = archive.resolve_timeline_notes(&info, 0, &timeline).unwrap()[0];
            let mut voice = note.create_voice(32_768).unwrap();

            assert_eq!(voice.kind(), expected_kind);
            assert!(!voice.is_finished());

            let mut output = [f64::NAN; 128];
            assert_eq!(voice.render(&mut output), output.len());
            assert!(output.iter().all(|value| value.is_finite()));
        }
    }

    #[test]
    fn rejects_voice_creation_when_track_transpose_moves_key_out_of_range() {
        let bytes = make_sdat(1, 0, 0, true);
        let archive = SdatArchive::parse(&bytes).unwrap();
        let info = archive.parse_info().unwrap();
        let timeline = run_timeline(&[0x3C, 0x64, 0x05, 0xFF]);
        let mut note = archive.resolve_timeline_notes(&info, 0, &timeline).unwrap()[0];
        note.transpose = 68;

        assert!(matches!(
            note.create_voice(32_768),
            Err(crate::SdatVoiceError::EffectiveKeyOutOfRange {
                key: 60,
                transpose: 68,
            })
        ));
    }

    #[test]
    fn refuses_non_zero_sseq_bank_select_without_a_verified_info_mapping() {
        let bytes = make_sdat(1, 0, 0, true);
        let archive = SdatArchive::parse(&bytes).unwrap();
        let info = archive.parse_info().unwrap();
        // VL 128: MIDI bank selector 1, instrument 0.
        let timeline = run_timeline(&[0x81, 0x81, 0x00, 0x3C, 0x64, 0x01, 0xFF]);

        assert!(matches!(
            archive.resolve_timeline_notes(&info, 0, &timeline),
            Err(SdatAudioError::UnsupportedSequenceBankSelect {
                sequence_index: 0,
                bank_select: 1,
            })
        ));
    }

    #[test]
    fn resolves_pcm_sequence_bank_wave_archive_and_sample_zero_copy() {
        let bytes = make_sdat(1, 0, 0, true);
        let archive = SdatArchive::parse(&bytes).unwrap();
        let info = archive.parse_info().unwrap();

        let resolved = archive.resolve_sequence_note(&info, 0, 0, 60).unwrap();
        let SdatResolvedNote::Pcm {
            sequence_index,
            bank_index,
            bank_file_id,
            instrument_index,
            key,
            selection,
            wave_archive_index,
            wave_archive_file_id,
            wave_id,
            sample,
            ..
        } = resolved
        else {
            panic!("expected PCM sample resolution");
        };

        assert_eq!(sequence_index, 0);
        assert_eq!(bank_index, 0);
        assert_eq!(bank_file_id, 0);
        assert_eq!(instrument_index, 0);
        assert_eq!(key, 60);
        assert_eq!(selection.type_code(), 1);
        assert_eq!(wave_archive_index, 0);
        assert_eq!(wave_archive_file_id, 1);
        assert_eq!(wave_id, 0);
        assert_eq!(sample.data(), &[0x80, 0xFF, 0x00, 0x7F]);
    }

    #[test]
    fn returns_psg_square_and_noise_without_resolving_wave_archive() {
        for (instrument_type, expected_kind, expected_duty) in [
            (2, SdatPsgKind::Square, Some(3)),
            (3, SdatPsgKind::Noise, None),
        ] {
            let bytes = make_sdat(instrument_type, 3, u16::MAX, false);
            let archive = SdatArchive::parse(&bytes).unwrap();
            let info = archive.parse_info().unwrap();

            let resolved = archive.resolve_sequence_note(&info, 0, 0, 64).unwrap();
            let SdatResolvedNote::Psg { kind, duty, .. } = resolved else {
                panic!("expected PSG resolution");
            };
            assert_eq!(kind, expected_kind);
            assert_eq!(duty, expected_duty);
        }
    }

    #[test]
    fn reports_empty_wave_archive_slot_for_pcm_notes() {
        let bytes = make_sdat(1, 0, 0, false);
        let archive = SdatArchive::parse(&bytes).unwrap();
        let info = archive.parse_info().unwrap();

        assert!(matches!(
            archive.resolve_sequence_note(&info, 0, 0, 60),
            Err(SdatAudioError::EmptyWaveArchiveSlot {
                bank_index: 0,
                local_slot: 0
            })
        ));
    }

    #[test]
    fn reports_missing_swav_index_without_falling_back_to_another_sample() {
        let bytes = make_sdat(1, 1, 0, true);
        let archive = SdatArchive::parse(&bytes).unwrap();
        let info = archive.parse_info().unwrap();

        assert!(matches!(
            archive.resolve_sequence_note(&info, 0, 0, 60),
            Err(SdatAudioError::MissingWaveSample {
                wave_archive_index: 0,
                file_id: 1,
                wave_id: 1
            })
        ));
    }

    #[test]
    fn reports_missing_sequence_bank_or_instrument_entries() {
        let bytes = make_sdat(1, 0, 0, true);
        let archive = SdatArchive::parse(&bytes).unwrap();
        let info = archive.parse_info().unwrap();

        assert!(matches!(
            archive.resolve_sequence_note(&info, 4, 0, 60),
            Err(SdatAudioError::MissingInfoEntry {
                record: SdatRecordKind::Sequence,
                index: 4
            })
        ));
        assert!(matches!(
            archive.resolve_sequence_note(&info, 0, 3, 60),
            Err(SdatAudioError::MissingInstrument {
                bank_index: 0,
                instrument_index: 3
            })
        ));
    }
    #[test]
    fn reuses_parsed_wave_archive_for_multiple_notes_in_one_sequence() {
        let bytes = make_sdat(1, 0, 0, true);
        let archive = SdatArchive::parse(&bytes).unwrap();
        let info = archive.parse_info().unwrap();
        let mut resolver = SdatSequenceAudioResolver::new(&archive, &info, 0).unwrap();

        let first = resolver.resolve_note(0, 60).unwrap();
        assert_eq!(resolver.wave_archive_parse_count, 1);
        assert!(matches!(first, SdatResolvedNote::Pcm { .. }));

        let second = resolver.resolve_note(0, 61).unwrap();
        assert_eq!(resolver.wave_archive_parse_count, 1);
        let SdatResolvedNote::Pcm {
            wave_archive_index,
            sample,
            ..
        } = second
        else {
            panic!("esperava uma segunda nota PCM");
        };
        assert_eq!(wave_archive_index, 0);
        assert_eq!(sample.data(), &[0x80, 0xFF, 0x00, 0x7F]);
    }
    #[test]
    fn merges_sseq_adsr_overrides_with_sbnk_and_preserves_disable_release() {
        let bytes = make_sdat(1, 0, 0, true);
        let archive = SdatArchive::parse(&bytes).unwrap();
        let info = archive.parse_info().unwrap();
        let timeline = run_timeline(&[
            0xD0, 0x0C, // attack override 12
            0xD2, 0x21, // sustain override 33
            0xD3, 0xFF, // disable release
            0x3C, 0x64, 0x05, 0xFF,
        ]);
        let notes = archive.resolve_timeline_notes(&info, 0, &timeline).unwrap();
        let SdatResolvedNote::Pcm { adsr, .. } = notes[0].resolved else {
            panic!("esperava nota PCM");
        };

        assert_eq!(adsr.attack_rate(), 12);
        assert_eq!(adsr.decay_rate(), 80);
        assert_eq!(adsr.sustain_level(), 33);
        assert_eq!(adsr.release_rate(), 255);
        assert!(adsr.release_disabled());
        assert!(adsr.values_within_documented_range());
    }

    #[test]
    fn preserves_sbnk_disable_release_when_track_has_no_override() {
        let bytes = make_sdat_with_note_parameters(1, 0, 0, true, [60, 100, 80, 64, 255, 64]);
        let archive = SdatArchive::parse(&bytes).unwrap();
        let info = archive.parse_info().unwrap();
        let timeline = run_timeline(&[0x3C, 0x64, 0x05, 0xFF]);
        let notes = archive.resolve_timeline_notes(&info, 0, &timeline).unwrap();
        let SdatResolvedNote::Pcm { adsr, .. } = notes[0].resolved else {
            panic!("esperava nota PCM");
        };

        assert!(adsr.release_disabled());
        assert_eq!(adsr.release_rate(), 255);
        assert!(adsr.values_within_documented_range());
    }
}

fn seconds_to_frames(sample_rate: u32, seconds: f64) -> u64 {
    let exact_frames = f64::from(sample_rate) * seconds;
    let lower = exact_frames.floor();
    let fraction = exact_frames - lower;
    let rounded = if fraction < 0.5 {
        lower
    } else if fraction > 0.5 || !(lower as u64).is_multiple_of(2) {
        lower + 1.0
    } else {
        lower
    };
    rounded as u64
}

#[cfg(test)]
mod adsr_conversion_tests {
    use super::*;

    fn parameters(attack: u8, decay: u8, sustain: u8, release: u8) -> SdatAdsrParameters {
        SdatAdsrParameters {
            attack_rate: attack,
            decay_rate: decay,
            sustain_level: sustain,
            release_rate: release,
        }
    }

    #[test]
    fn maps_full_scale_rates_to_expected_frames() {
        let config = parameters(127, 127, 127, 127)
            .to_envelope_config(44_100)
            .unwrap();
        assert_eq!(config.attack_frames(), 6_615);
        assert_eq!(config.decay_frames(), 13_230);
        assert_eq!(config.sustain_level(), 1.0);
        assert_eq!(config.release_frames(), Some(17_640));
    }

    #[test]
    fn zero_release_rate_observes_the_twenty_millisecond_floor() {
        let config = parameters(0, 0, 64, 0).to_envelope_config(32_768).unwrap();
        assert_eq!(config.attack_frames(), 0);
        assert_eq!(config.decay_frames(), 0);
        assert_eq!(config.release_frames(), Some(655));
        assert!((config.sustain_level() - 64.0 / 127.0).abs() < f64::EPSILON);
    }

    #[test]
    fn release_sentinel_disables_the_release_stage() {
        let config = parameters(127, 127, 127, 255)
            .to_envelope_config(32_768)
            .unwrap();
        assert_eq!(config.release_frames(), None);
    }

    #[test]
    fn rejects_zero_rate_and_invalid_nitro_fields() {
        assert_eq!(
            parameters(0, 0, 0, 0).to_envelope_config(0),
            Err(SdatAdsrError::ZeroSampleRate)
        );
        assert_eq!(
            parameters(128, 0, 0, 0).to_envelope_config(32_768),
            Err(SdatAdsrError::InvalidNitroParameters)
        );
    }
}
