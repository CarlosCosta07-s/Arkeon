//! Leitor zero-copy de bancos de instrumentos SBNK do Nintendo DS.
//!
//! Indexa a tabela de instrumentos e os registros por offset absoluto,
//! preservando os bytes de entrada e as definições PCM/PSG sem copiar samples.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::{NitroResourceError, NitroResourceFile};

const SBNK_SIGNATURE: [u8; 4] = *b"SBNK";
const DATA_SIGNATURE: [u8; 4] = *b"DATA";
const SBNK_VERSION: u16 = 0x0100;
const SBNK_HEADER_SIZE: usize = 0x10;
const DATA_RESERVED_SIZE: usize = 0x20;
const DATA_FIXED_PAYLOAD_SIZE: usize = DATA_RESERVED_SIZE + 4;
const INSTRUMENT_ENTRY_SIZE: usize = 4;
const NOTE_INFO_SIZE: usize = 10;
const REGION_PREFIX_SIZE: usize = 2;

/// Limite defensivo para entradas de instrumentos num banco.
pub const MAX_SBNK_INSTRUMENTS: usize = 65_536;

/// Tipos de registros de instrumento reconhecidos no SBNK.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SbnkInstrumentType {
    /// Slot vazio, sem registro de instrumento.
    Empty,
    /// Definição única de nota para todo o teclado (tipos 1 a 4).
    SingleNote(u8),
    /// Definição independente para cada tecla do intervalo (tipo 16).
    Range,
    /// Até oito regiões de teclado (tipo 17).
    Regional,
}

impl SbnkInstrumentType {
    /// Converte o byte do registro SBNK em seu tipo estrutural.
    pub const fn from_raw(value: u8) -> Result<Self, SbnkError> {
        match value {
            0 | 5 => Ok(Self::Empty),
            1..=4 => Ok(Self::SingleNote(value)),
            16 => Ok(Self::Range),
            17 => Ok(Self::Regional),
            other => Err(SbnkError::UnsupportedInstrumentType(other)),
        }
    }
}

/// Falha encontrada ao interpretar um arquivo SBNK.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SbnkError {
    /// O contêiner Nitro não pôde ser interpretado.
    Nitro(NitroResourceError),
    /// A assinatura principal não corresponde a SBNK.
    WrongFileSignature([u8; 4]),
    /// A versão SBNK não é a versão 1.0 esperada.
    UnsupportedVersion(u16),
    /// O cabeçalho principal não possui 16 bytes.
    InvalidHeaderSize(u16),
    /// SBNK deve declarar exatamente um bloco DATA.
    InvalidBlockCount(u16),
    /// O arquivo não contém o bloco DATA.
    MissingDataBlock,
    /// A assinatura do bloco único não é DATA.
    WrongDataSignature([u8; 4]),
    /// O payload DATA não contém os campos reservados e a contagem.
    TruncatedDataHeader {
        /// Bytes do payload disponíveis.
        available: usize,
        /// Bytes mínimos necessários.
        required: usize,
    },
    /// A quantidade declarada excede o limite defensivo.
    TooManyInstruments {
        /// Quantidade declarada.
        declared: u32,
        /// Limite permitido.
        maximum: usize,
    },
    /// A tabela de entradas de instrumento não cabe em DATA.
    TruncatedInstrumentTable {
        /// Quantidade declarada.
        declared: u32,
        /// Quantidade máxima de entradas que cabe no bloco.
        available: usize,
    },
    /// Um slot vazio declarou um offset não nulo.
    EmptyInstrumentHasOffset {
        /// Índice do instrumento.
        index: usize,
        /// Offset absoluto declarado.
        offset: u16,
    },
    /// Um instrumento com dados apontou para a tabela ou para fora de DATA.
    InvalidInstrumentOffset {
        /// Índice do instrumento.
        index: usize,
        /// Offset absoluto declarado.
        offset: u16,
        /// Primeiro offset válido.
        minimum: usize,
        /// Primeiro byte após DATA.
        section_end: usize,
    },
    /// Tipo de instrumento não coberto pelo formato conhecido.
    UnsupportedInstrumentType(u8),
    /// Dois tipos diferentes apontam para o mesmo início de registro.
    ConflictingSharedOffset {
        /// Offset compartilhado.
        offset: u16,
        /// Primeiro tipo encontrado.
        first_type: u8,
        /// Segundo tipo encontrado.
        second_type: u8,
    },
    /// O registro termina antes do espaço necessário, antes do próximo registro.
    InstrumentDataOverlapsNext {
        /// Índice do instrumento.
        index: usize,
        /// Início absoluto do registro.
        offset: u16,
        /// Primeiro offset do registro seguinte.
        next_offset: usize,
        /// Bytes necessários pelo formato.
        required: usize,
        /// Bytes disponíveis antes do registro seguinte.
        available: usize,
    },
    /// O último registro termina antes do tamanho exigido.
    TruncatedInstrumentData {
        /// Índice do instrumento.
        index: usize,
        /// Início absoluto do registro.
        offset: u16,
        /// Bytes necessários pelo formato.
        required: usize,
        /// Bytes disponíveis até o fim de DATA.
        available: usize,
    },
    /// O intervalo de teclas de um instrumento tipo 16 é inválido.
    InvalidKeyRange {
        /// Índice do instrumento.
        index: usize,
        /// Tecla inferior declarada.
        lower: u8,
        /// Tecla superior declarada.
        upper: u8,
    },
    /// As regiões tipo 17 não contêm uma sequência de limites crescente até 127.
    InvalidRegionalBoundaries {
        /// Índice do instrumento.
        index: usize,
        /// Limites de tecla brutos.
        boundaries: [u8; 8],
    },
    /// Não foi possível reservar memória para a tabela de instrumentos.
    AllocationFailed {
        /// Quantidade solicitada.
        count: usize,
    },
}

impl Display for SbnkError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nitro(error) => write!(formatter, "contêiner Nitro inválido: {error}"),
            Self::WrongFileSignature(signature) => write!(
                formatter,
                "assinatura SBNK inválida: {}",
                String::from_utf8_lossy(signature)
            ),
            Self::UnsupportedVersion(version) => {
                write!(formatter, "versão SBNK não suportada: {version:#06x}")
            }
            Self::InvalidHeaderSize(size) => {
                write!(
                    formatter,
                    "cabeçalho SBNK deve ter 0x10 bytes, recebeu {size:#x}"
                )
            }
            Self::InvalidBlockCount(count) => {
                write!(formatter, "SBNK deve conter um bloco DATA, recebeu {count}")
            }
            Self::MissingDataBlock => formatter.write_str("bloco DATA ausente no arquivo SBNK"),
            Self::WrongDataSignature(signature) => write!(
                formatter,
                "assinatura do bloco SBNK inválida: {}",
                String::from_utf8_lossy(signature)
            ),
            Self::TruncatedDataHeader {
                available,
                required,
            } => write!(
                formatter,
                "cabeçalho DATA de SBNK truncado: {available} bytes disponíveis, {required} necessários"
            ),
            Self::TooManyInstruments { declared, maximum } => write!(
                formatter,
                "SBNK declara {declared} instrumentos; limite de segurança é {maximum}"
            ),
            Self::TruncatedInstrumentTable {
                declared,
                available,
            } => write!(
                formatter,
                "tabela SBNK declara {declared} instrumentos, mas só cabem {available}"
            ),
            Self::EmptyInstrumentHasOffset { index, offset } => write!(
                formatter,
                "instrumento SBNK vazio #{index} possui offset não nulo {offset:#06x}"
            ),
            Self::InvalidInstrumentOffset {
                index,
                offset,
                minimum,
                section_end,
            } => write!(
                formatter,
                "offset SBNK #{index} inválido: {offset:#06x}; dados válidos em [{minimum:#x}, {section_end:#x})"
            ),
            Self::UnsupportedInstrumentType(value) => {
                write!(formatter, "tipo de instrumento SBNK não suportado: {value}")
            }
            Self::ConflictingSharedOffset {
                offset,
                first_type,
                second_type,
            } => write!(
                formatter,
                "offset SBNK {offset:#06x} é compartilhado por tipos incompatíveis {first_type} e {second_type}"
            ),
            Self::InstrumentDataOverlapsNext {
                index,
                offset,
                next_offset,
                required,
                available,
            } => write!(
                formatter,
                "registro SBNK #{index} em {offset:#06x} exige {required} bytes, mas só há {available} antes do próximo registro em {next_offset:#x}"
            ),
            Self::TruncatedInstrumentData {
                index,
                offset,
                required,
                available,
            } => write!(
                formatter,
                "registro SBNK #{index} em {offset:#06x} truncado: {available} bytes disponíveis, {required} necessários"
            ),
            Self::InvalidKeyRange {
                index,
                lower,
                upper,
            } => write!(
                formatter,
                "intervalo de teclas SBNK #{index} inválido: {lower}..={upper}"
            ),
            Self::InvalidRegionalBoundaries { index, boundaries } => write!(
                formatter,
                "limites de regiões SBNK #{index} inválidos: {boundaries:?}"
            ),
            Self::AllocationFailed { count } => {
                write!(
                    formatter,
                    "não foi possível indexar {count} instrumentos SBNK"
                )
            }
        }
    }
}

impl Error for SbnkError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Nitro(error) => Some(error),
            _ => None,
        }
    }
}

impl From<NitroResourceError> for SbnkError {
    fn from(error: NitroResourceError) -> Self {
        Self::Nitro(error)
    }
}

/// Definição de nota de dez bytes embutida num registro SBNK.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SbnkNoteInfo {
    wave_id_or_duty: u16,
    wave_archive_slot: u16,
    base_note: u8,
    attack: u8,
    decay: u8,
    sustain: u8,
    release: u8,
    pan: u8,
}

impl SbnkNoteInfo {
    /// ID SWAV; em PSG quadrado, o mesmo campo representa o duty cycle.
    #[must_use]
    pub const fn wave_id_or_duty(self) -> u16 {
        self.wave_id_or_duty
    }

    /// Índice local do slot WAVEARC do BANK usado pela sequência.
    #[must_use]
    pub const fn wave_archive_slot(self) -> u16 {
        self.wave_archive_slot
    }

    /// Nota-base usada no ajuste de pitch.
    #[must_use]
    pub const fn base_note(self) -> u8 {
        self.base_note
    }

    /// Parâmetros ADSR brutos, preservados sem transformação.
    #[must_use]
    pub const fn attack(self) -> u8 {
        self.attack
    }

    /// Parâmetros ADSR brutos, preservados sem transformação.
    #[must_use]
    pub const fn decay(self) -> u8 {
        self.decay
    }

    /// Parâmetros ADSR brutos, preservados sem transformação.
    #[must_use]
    pub const fn sustain(self) -> u8 {
        self.sustain
    }

    /// Parâmetros ADSR brutos, preservados sem transformação.
    #[must_use]
    pub const fn release(self) -> u8 {
        self.release
    }

    /// Pan bruto: 0 à esquerda, 64 centralizado, 127 à direita.
    #[must_use]
    pub const fn pan(self) -> u8 {
        self.pan
    }
}

/// Região de teclado com seus limites inclusivos e prefixo bruto de dois bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SbnkNoteRegion {
    lower_key: u8,
    upper_key: u8,
    prefix: u16,
    note: SbnkNoteInfo,
}

impl SbnkNoteRegion {
    /// Primeira tecla atendida pela região, inclusiva.
    #[must_use]
    pub const fn lower_key(self) -> u8 {
        self.lower_key
    }

    /// Última tecla atendida pela região, inclusiva.
    #[must_use]
    pub const fn upper_key(self) -> u8 {
        self.upper_key
    }

    /// Prefixo de tipo de 16 bits presente nas regiões tipo 16 e 17.
    ///
    /// O valor bruto é preservado; a resolução do sub-tipo da região é uma etapa posterior.
    #[must_use]
    pub const fn prefix(self) -> u16 {
        self.prefix
    }

    /// Dados da nota associados à região.
    #[must_use]
    pub const fn note(self) -> SbnkNoteInfo {
        self.note
    }
}

/// Seleção de nota para uma tecla, incluindo o tipo local da região.
///
/// Para instrumentos de nota única, o tipo vem da entrada SBNK. Em tipos 16
/// e 17, o tipo vem do prefixo de 16 bits que precede cada NoteInfo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SbnkNoteSelection {
    type_code: u16,
    note: SbnkNoteInfo,
}

impl SbnkNoteSelection {
    /// Tipo bruto da definição selecionada (u8 promovido ou prefixo u16).
    #[must_use]
    pub const fn type_code(self) -> u16 {
        self.type_code
    }

    /// NoteInfo selecionado.
    #[must_use]
    pub const fn note(self) -> SbnkNoteInfo {
        self.note
    }
}

/// Conteúdo interpretado de um instrumento SBNK.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SbnkInstrument {
    /// Slot vazio.
    Empty,
    /// Nota única aplicável a toda a faixa MIDI.
    SingleNote {
        /// Tipo bruto do instrumento (1 a 15).
        type_code: u8,
        /// Definição de nota.
        note: SbnkNoteInfo,
    },
    /// Um registro de nota para cada tecla de um intervalo.
    Range {
        /// Primeira tecla, inclusiva.
        lower_key: u8,
        /// Última tecla, inclusiva.
        upper_key: u8,
        /// Uma região por tecla do intervalo.
        regions: Vec<SbnkNoteRegion>,
    },
    /// Até oito regiões que cobrem o teclado de 0 a 127.
    Regional {
        /// Último limite de tecla de cada região, preenchido conforme o arquivo.
        boundaries: [u8; 8],
        /// Definições de nota indexadas pelas regiões declaradas.
        regions: Vec<SbnkNoteRegion>,
    },
}

impl SbnkInstrument {
    /// Quantidade de regiões de nota, ou um para instrumento de nota única.
    #[must_use]
    pub fn region_count(&self) -> usize {
        match self {
            Self::Empty => 0,
            Self::SingleNote { .. } => 1,
            Self::Range { regions, .. } | Self::Regional { regions, .. } => regions.len(),
        }
    }

    /// Seleciona a nota e seu tipo para uma tecla MIDI, sem resolver SWAR/SWAV.
    #[must_use]
    pub fn note_selection_for_key(&self, key: u8) -> Option<SbnkNoteSelection> {
        match self {
            Self::Empty => None,
            Self::SingleNote { type_code, note } => (key <= 127).then_some(SbnkNoteSelection {
                type_code: u16::from(*type_code),
                note: *note,
            }),
            Self::Range { regions, .. } | Self::Regional { regions, .. } => {
                regions
                    .iter()
                    .find(|region| (region.lower_key..=region.upper_key).contains(&key))
                    .map(|region| SbnkNoteSelection {
                        type_code: region.prefix,
                        note: region.note,
                    })
            }
        }
    }

    /// Seleciona apenas o NoteInfo para uma tecla MIDI.
    #[must_use]
    pub fn note_for_key(&self, key: u8) -> Option<SbnkNoteInfo> {
        self.note_selection_for_key(key)
            .map(SbnkNoteSelection::note)
    }

    /// Limites brutos de teclado para instrumentos tipo 17.
    #[must_use]
    pub const fn regional_boundaries(&self) -> Option<[u8; 8]> {
        match self {
            Self::Regional { boundaries, .. } => Some(*boundaries),
            _ => None,
        }
    }
}

/// Entrada da tabela SBNK, com o conteúdo resolvido sem copiar a região original.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SbnkInstrumentEntry {
    index: usize,
    type_code: u8,
    offset: u16,
    reserved: u8,
    instrument: SbnkInstrument,
}

impl SbnkInstrumentEntry {
    /// Índice do instrumento na tabela, usado pelo SSEQ.
    #[must_use]
    pub const fn index(&self) -> usize {
        self.index
    }

    /// Código original de tipo armazenado na tabela.
    #[must_use]
    pub const fn type_code(&self) -> u8 {
        self.type_code
    }

    /// Offset absoluto u16 do registro dentro do arquivo SBNK.
    #[must_use]
    pub const fn offset(&self) -> u16 {
        self.offset
    }

    /// Byte reservado da entrada, preservado sem impor valor fixo.
    #[must_use]
    pub const fn reserved(&self) -> u8 {
        self.reserved
    }

    /// Instrumento já indexado.
    #[must_use]
    pub const fn instrument(&self) -> &SbnkInstrument {
        &self.instrument
    }

    /// Retorna a seleção de nota e o tipo local para a tecla indicada.
    #[must_use]
    pub fn note_selection_for_key(&self, key: u8) -> Option<SbnkNoteSelection> {
        self.instrument.note_selection_for_key(key)
    }

    /// Retorna apenas a nota usada para a tecla indicada.
    #[must_use]
    pub fn note_for_key(&self, key: u8) -> Option<SbnkNoteInfo> {
        self.note_selection_for_key(key)
            .map(SbnkNoteSelection::note)
    }
}

/// Arquivo SBNK validado e indexado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SbnkFile {
    file_size: usize,
    unclaimed_file_bytes: usize,
    input_padding_bytes: usize,
    instruments: Vec<SbnkInstrumentEntry>,
}

impl SbnkFile {
    /// Valida o arquivo SBNK, a tabela e os registros de instrumentos.
    pub fn parse(input: &[u8]) -> Result<Self, SbnkError> {
        if input.len() >= SBNK_HEADER_SIZE
            && input[..4] == SBNK_SIGNATURE
            && input[4..6] == [0xFF, 0xFE]
        {
            let declared_blocks = read_u16_le(input, 0x0E);
            if declared_blocks != 1 {
                return Err(SbnkError::InvalidBlockCount(declared_blocks));
            }
        }

        let resource = NitroResourceFile::parse(input)?;
        let signature = resource.signature();
        if signature != SBNK_SIGNATURE {
            return Err(SbnkError::WrongFileSignature(signature));
        }
        if resource.version() != SBNK_VERSION {
            return Err(SbnkError::UnsupportedVersion(resource.version()));
        }
        if resource.header_size() != SBNK_HEADER_SIZE {
            return Err(SbnkError::InvalidHeaderSize(
                u16::try_from(resource.header_size()).unwrap_or(u16::MAX),
            ));
        }
        if resource.sections().len() != 1 {
            return Err(SbnkError::InvalidBlockCount(
                u16::try_from(resource.sections().len()).unwrap_or(u16::MAX),
            ));
        }

        let section = resource
            .sections()
            .first()
            .ok_or(SbnkError::MissingDataBlock)?;
        if section.signature() != DATA_SIGNATURE {
            return Err(SbnkError::WrongDataSignature(section.signature()));
        }

        let payload = section.payload();
        if payload.len() < DATA_FIXED_PAYLOAD_SIZE {
            return Err(SbnkError::TruncatedDataHeader {
                available: payload.len(),
                required: DATA_FIXED_PAYLOAD_SIZE,
            });
        }

        let declared_count = read_u32_le(payload, DATA_RESERVED_SIZE);
        let count = usize::try_from(declared_count).unwrap_or(usize::MAX);
        if count > MAX_SBNK_INSTRUMENTS {
            return Err(SbnkError::TooManyInstruments {
                declared: declared_count,
                maximum: MAX_SBNK_INSTRUMENTS,
            });
        }

        let table_size = count.checked_mul(INSTRUMENT_ENTRY_SIZE).ok_or(
            SbnkError::TruncatedInstrumentTable {
                declared: declared_count,
                available: payload.len().saturating_sub(DATA_FIXED_PAYLOAD_SIZE)
                    / INSTRUMENT_ENTRY_SIZE,
            },
        )?;
        let table_end = DATA_FIXED_PAYLOAD_SIZE.checked_add(table_size).ok_or(
            SbnkError::TruncatedInstrumentTable {
                declared: declared_count,
                available: payload.len().saturating_sub(DATA_FIXED_PAYLOAD_SIZE)
                    / INSTRUMENT_ENTRY_SIZE,
            },
        )?;
        if table_end > payload.len() {
            return Err(SbnkError::TruncatedInstrumentTable {
                declared: declared_count,
                available: payload.len().saturating_sub(DATA_FIXED_PAYLOAD_SIZE)
                    / INSTRUMENT_ENTRY_SIZE,
            });
        }

        let section_end = section.offset() + section.size();
        let minimum_record_offset = section.offset() + 8 + table_end;
        let mut raw_entries = Vec::new();
        raw_entries
            .try_reserve_exact(count)
            .map_err(|_| SbnkError::AllocationFailed { count })?;
        let mut sorted_offsets = Vec::new();
        sorted_offsets
            .try_reserve_exact(count)
            .map_err(|_| SbnkError::AllocationFailed { count })?;

        for index in 0..count {
            let table_offset = DATA_FIXED_PAYLOAD_SIZE + index * INSTRUMENT_ENTRY_SIZE;
            let type_code = payload[table_offset];
            let instrument_type = SbnkInstrumentType::from_raw(type_code)?;
            let offset = read_u16_le(payload, table_offset + 1);
            let reserved = payload[table_offset + 3];

            if instrument_type == SbnkInstrumentType::Empty {
                if offset != 0 {
                    return Err(SbnkError::EmptyInstrumentHasOffset { index, offset });
                }
            } else {
                let absolute = usize::from(offset);
                if absolute < minimum_record_offset || absolute >= section_end {
                    return Err(SbnkError::InvalidInstrumentOffset {
                        index,
                        offset,
                        minimum: minimum_record_offset,
                        section_end,
                    });
                }
                sorted_offsets.push((absolute, type_code));
            }

            raw_entries.push((index, type_code, offset, reserved, instrument_type));
        }

        sorted_offsets.sort_unstable_by_key(|entry| entry.0);
        for pair in sorted_offsets.windows(2) {
            if pair[0].0 == pair[1].0 && pair[0].1 != pair[1].1 {
                return Err(SbnkError::ConflictingSharedOffset {
                    offset: u16::try_from(pair[0].0).unwrap_or(u16::MAX),
                    first_type: pair[0].1,
                    second_type: pair[1].1,
                });
            }
        }

        let mut record_starts = Vec::new();
        record_starts
            .try_reserve_exact(sorted_offsets.len())
            .map_err(|_| SbnkError::AllocationFailed {
                count: sorted_offsets.len(),
            })?;
        for (offset, _) in sorted_offsets {
            if record_starts.last().copied() != Some(offset) {
                record_starts.push(offset);
            }
        }

        let mut instruments = Vec::new();
        instruments
            .try_reserve_exact(count)
            .map_err(|_| SbnkError::AllocationFailed { count })?;

        for (index, type_code, offset, reserved, instrument_type) in raw_entries {
            let instrument = match instrument_type {
                SbnkInstrumentType::Empty => SbnkInstrument::Empty,
                SbnkInstrumentType::SingleNote(type_code) => {
                    let offset = usize::from(offset);
                    let limit = next_record_limit(&record_starts, offset, section_end)?;
                    let data = checked_instrument_slice(
                        input,
                        index,
                        offset,
                        limit,
                        section_end,
                        NOTE_INFO_SIZE,
                    )?;
                    SbnkInstrument::SingleNote {
                        type_code,
                        note: parse_note_info(data),
                    }
                }
                SbnkInstrumentType::Range => parse_range_instrument(
                    input,
                    index,
                    usize::from(offset),
                    &record_starts,
                    section_end,
                )?,
                SbnkInstrumentType::Regional => parse_regional_instrument(
                    input,
                    index,
                    usize::from(offset),
                    &record_starts,
                    section_end,
                )?,
            };

            instruments.push(SbnkInstrumentEntry {
                index,
                type_code,
                offset,
                reserved,
                instrument,
            });
        }

        Ok(Self {
            file_size: resource.file_size(),
            unclaimed_file_bytes: resource.unclaimed_file_bytes(),
            input_padding_bytes: resource.input_padding_bytes(),
            instruments,
        })
    }

    /// Tamanho declarado pelo cabeçalho Nitro.
    #[must_use]
    pub const fn file_size(&self) -> usize {
        self.file_size
    }

    /// Bytes declarados no arquivo que não pertencem a uma seção.
    #[must_use]
    pub const fn unclaimed_file_bytes(&self) -> usize {
        self.unclaimed_file_bytes
    }

    /// Bytes após o tamanho declarado pelo cabeçalho Nitro.
    #[must_use]
    pub const fn input_padding_bytes(&self) -> usize {
        self.input_padding_bytes
    }

    /// Quantidade de slots de instrumento, incluindo slots vazios.
    #[must_use]
    pub fn instrument_count(&self) -> usize {
        self.instruments.len()
    }

    /// Entrada pelo índice usado por SSEQ.
    #[must_use]
    pub fn entry(&self, index: usize) -> Option<&SbnkInstrumentEntry> {
        self.instruments.get(index)
    }

    /// Todas as entradas, na ordem declarada na tabela.
    #[must_use]
    pub fn instruments(&self) -> &[SbnkInstrumentEntry] {
        &self.instruments
    }
}

fn next_record_limit(
    record_starts: &[usize],
    offset: usize,
    section_end: usize,
) -> Result<usize, SbnkError> {
    let position =
        record_starts
            .binary_search(&offset)
            .map_err(|_| SbnkError::InvalidInstrumentOffset {
                index: 0,
                offset: u16::try_from(offset).unwrap_or(u16::MAX),
                minimum: 0,
                section_end,
            })?;
    Ok(record_starts
        .get(position + 1)
        .copied()
        .unwrap_or(section_end))
}

fn checked_instrument_slice(
    input: &[u8],
    index: usize,
    offset: usize,
    limit: usize,
    section_end: usize,
    required: usize,
) -> Result<&[u8], SbnkError> {
    let available = limit.saturating_sub(offset);
    if available < required {
        let offset_u16 = u16::try_from(offset).unwrap_or(u16::MAX);
        return if limit < section_end {
            Err(SbnkError::InstrumentDataOverlapsNext {
                index,
                offset: offset_u16,
                next_offset: limit,
                required,
                available,
            })
        } else {
            Err(SbnkError::TruncatedInstrumentData {
                index,
                offset: offset_u16,
                required,
                available,
            })
        };
    }

    input
        .get(offset..offset + required)
        .ok_or(SbnkError::TruncatedInstrumentData {
            index,
            offset: u16::try_from(offset).unwrap_or(u16::MAX),
            required,
            available,
        })
}

fn parse_range_instrument(
    input: &[u8],
    index: usize,
    offset: usize,
    record_starts: &[usize],
    section_end: usize,
) -> Result<SbnkInstrument, SbnkError> {
    let limit = next_record_limit(record_starts, offset, section_end)?;
    let header = checked_instrument_slice(input, index, offset, limit, section_end, 2)?;
    let lower_key = header[0];
    let upper_key = header[1];
    if lower_key > upper_key || upper_key > 127 {
        return Err(SbnkError::InvalidKeyRange {
            index,
            lower: lower_key,
            upper: upper_key,
        });
    }

    let region_count = usize::from(upper_key - lower_key) + 1;
    let required = region_count
        .checked_mul(REGION_PREFIX_SIZE + NOTE_INFO_SIZE)
        .and_then(|size| size.checked_add(2))
        .ok_or(SbnkError::TruncatedInstrumentData {
            index,
            offset: u16::try_from(offset).unwrap_or(u16::MAX),
            required: usize::MAX,
            available: limit.saturating_sub(offset),
        })?;
    let data = checked_instrument_slice(input, index, offset, limit, section_end, required)?;
    let mut regions = Vec::new();
    regions
        .try_reserve_exact(region_count)
        .map_err(|_| SbnkError::AllocationFailed {
            count: region_count,
        })?;

    for region_index in 0..region_count {
        let record_offset = 2 + region_index * (REGION_PREFIX_SIZE + NOTE_INFO_SIZE);
        let prefix = read_u16_le(data, record_offset);
        let note = parse_note_info(&data[record_offset + REGION_PREFIX_SIZE..]);
        let key = lower_key + u8::try_from(region_index).unwrap_or(u8::MAX);
        regions.push(SbnkNoteRegion {
            lower_key: key,
            upper_key: key,
            prefix,
            note,
        });
    }

    Ok(SbnkInstrument::Range {
        lower_key,
        upper_key,
        regions,
    })
}

fn parse_regional_instrument(
    input: &[u8],
    index: usize,
    offset: usize,
    record_starts: &[usize],
    section_end: usize,
) -> Result<SbnkInstrument, SbnkError> {
    let limit = next_record_limit(record_starts, offset, section_end)?;
    let header = checked_instrument_slice(input, index, offset, limit, section_end, 8)?;
    let boundaries: [u8; 8] = header.try_into().expect("eight-byte slice");
    let region_count = if boundaries.iter().all(|boundary| *boundary == 0) {
        0
    } else {
        let Some(last_region) = boundaries.iter().position(|boundary| *boundary == 127) else {
            return Err(SbnkError::InvalidRegionalBoundaries { index, boundaries });
        };
        last_region + 1
    };

    let used_boundaries = &boundaries[..region_count];
    if used_boundaries.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(SbnkError::InvalidRegionalBoundaries { index, boundaries });
    }

    let required = region_count
        .checked_mul(REGION_PREFIX_SIZE + NOTE_INFO_SIZE)
        .and_then(|size| size.checked_add(8))
        .ok_or(SbnkError::TruncatedInstrumentData {
            index,
            offset: u16::try_from(offset).unwrap_or(u16::MAX),
            required: usize::MAX,
            available: limit.saturating_sub(offset),
        })?;
    let data = checked_instrument_slice(input, index, offset, limit, section_end, required)?;
    let mut regions = Vec::new();
    regions
        .try_reserve_exact(region_count)
        .map_err(|_| SbnkError::AllocationFailed {
            count: region_count,
        })?;

    let mut lower_key = 0u8;
    for (region_index, upper_key) in used_boundaries.iter().copied().enumerate() {
        let record_offset = 8 + region_index * (REGION_PREFIX_SIZE + NOTE_INFO_SIZE);
        let prefix = read_u16_le(data, record_offset);
        let note = parse_note_info(&data[record_offset + REGION_PREFIX_SIZE..]);
        regions.push(SbnkNoteRegion {
            lower_key,
            upper_key,
            prefix,
            note,
        });
        lower_key = upper_key.saturating_add(1);
    }

    Ok(SbnkInstrument::Regional {
        boundaries,
        regions,
    })
}

fn parse_note_info(bytes: &[u8]) -> SbnkNoteInfo {
    SbnkNoteInfo {
        wave_id_or_duty: read_u16_le(bytes, 0),
        wave_archive_slot: read_u16_le(bytes, 2),
        base_note: bytes[4],
        attack: bytes[5],
        decay: bytes[6],
        sustain: bytes[7],
        release: bytes[8],
        pan: bytes[9],
    }
}

fn read_u16_le(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn read_u32_le(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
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

    fn note_info(wave: u16, archive: u16, base_note: u8) -> Vec<u8> {
        vec![
            wave as u8,
            (wave >> 8) as u8,
            archive as u8,
            (archive >> 8) as u8,
            base_note,
            100,
            80,
            64,
            50,
            64,
        ]
    }

    fn region_note(prefix: u16, wave: u16, archive: u16, base_note: u8) -> Vec<u8> {
        let mut bytes = prefix.to_le_bytes().to_vec();
        bytes.extend_from_slice(&note_info(wave, archive, base_note));
        bytes
    }

    fn make_sbnk(records: &[(u8, Vec<u8>)]) -> Vec<u8> {
        let count = records.len();
        let table_end = DATA_FIXED_PAYLOAD_SIZE + count * INSTRUMENT_ENTRY_SIZE;
        let mut record_data = Vec::new();
        let mut offsets = Vec::new();

        for (type_code, data) in records {
            if *type_code == 0 || *type_code == 5 {
                offsets.push(0u16);
                continue;
            }
            while !record_data.len().is_multiple_of(4) {
                record_data.push(0);
            }
            offsets
                .push(u16::try_from(SBNK_HEADER_SIZE + 8 + table_end + record_data.len()).unwrap());
            record_data.extend_from_slice(data);
        }

        let data_size = 8 + table_end + record_data.len();
        let file_size = SBNK_HEADER_SIZE + data_size;
        let mut bytes = vec![0; file_size];

        bytes[..4].copy_from_slice(b"SBNK");
        put_u16(&mut bytes, 4, 0xFEFF);
        put_u16(&mut bytes, 6, SBNK_VERSION);
        put_u32(&mut bytes, 8, u32::try_from(file_size).unwrap());
        put_u16(&mut bytes, 0x0C, SBNK_HEADER_SIZE as u16);
        put_u16(&mut bytes, 0x0E, 1);

        bytes[SBNK_HEADER_SIZE..SBNK_HEADER_SIZE + 4].copy_from_slice(b"DATA");
        put_u32(
            &mut bytes,
            SBNK_HEADER_SIZE + 4,
            u32::try_from(data_size).unwrap(),
        );
        let payload_start = SBNK_HEADER_SIZE + 8;
        put_u32(
            &mut bytes,
            payload_start + DATA_RESERVED_SIZE,
            u32::try_from(count).unwrap(),
        );

        let mut cursor = payload_start + DATA_FIXED_PAYLOAD_SIZE;
        for (index, (type_code, _)) in records.iter().enumerate() {
            bytes[cursor] = *type_code;
            put_u16(&mut bytes, cursor + 1, offsets[index]);
            bytes[cursor + 3] = 0xA5;
            cursor += INSTRUMENT_ENTRY_SIZE;
        }
        bytes[cursor..cursor + record_data.len()].copy_from_slice(&record_data);
        bytes
    }

    #[test]
    fn parses_single_note_and_preserves_bank_entry_fields() {
        let bytes = make_sbnk(&[(1, note_info(7, 2, 60))]);
        let bank = SbnkFile::parse(&bytes).unwrap();
        let entry = bank.entry(0).unwrap();

        assert_eq!(bank.file_size(), bytes.len());
        assert_eq!(bank.instrument_count(), 1);
        assert_eq!(entry.type_code(), 1);
        assert_eq!(entry.offset(), 0x40);
        assert_eq!(entry.reserved(), 0xA5);
        let selection = entry.note_selection_for_key(60).unwrap();
        assert_eq!(selection.type_code(), 1);
        let note = selection.note();
        assert_eq!(note.wave_id_or_duty(), 7);
        assert_eq!(note.wave_archive_slot(), 2);
        assert_eq!(note.base_note(), 60);
        assert_eq!(note.attack(), 100);
        assert_eq!(note.decay(), 80);
        assert_eq!(note.sustain(), 64);
        assert_eq!(note.release(), 50);
        assert_eq!(note.pan(), 64);
    }

    #[test]
    fn supports_psg_note_types_without_claiming_a_swav_sample() {
        let bytes = make_sbnk(&[(2, note_info(3, 0, 64)), (3, note_info(0, 0, 64))]);
        let bank = SbnkFile::parse(&bytes).unwrap();

        assert_eq!(bank.entry(0).unwrap().type_code(), 2);
        assert_eq!(
            bank.entry(0)
                .unwrap()
                .note_for_key(64)
                .unwrap()
                .wave_id_or_duty(),
            3
        );
        assert_eq!(bank.entry(1).unwrap().type_code(), 3);
        assert_eq!(
            bank.entry(1)
                .unwrap()
                .note_for_key(64)
                .unwrap()
                .wave_id_or_duty(),
            0
        );
    }

    #[test]
    fn parses_range_instrument_with_one_definition_per_key() {
        let mut range = vec![36, 38];
        range.extend_from_slice(&region_note(1, 10, 0, 36));
        range.extend_from_slice(&region_note(1, 11, 1, 37));
        range.extend_from_slice(&region_note(1, 12, 2, 38));
        let bytes = make_sbnk(&[(16, range)]);
        let bank = SbnkFile::parse(&bytes).unwrap();
        let instrument = bank.entry(0).unwrap();

        assert_eq!(instrument.instrument().region_count(), 3);
        assert_eq!(instrument.note_for_key(35), None);
        assert_eq!(instrument.note_for_key(36).unwrap().wave_id_or_duty(), 10);
        assert_eq!(instrument.note_for_key(37).unwrap().wave_archive_slot(), 1);
        assert_eq!(instrument.note_for_key(38).unwrap().base_note(), 38);
        assert_eq!(instrument.note_for_key(39), None);
    }

    #[test]
    fn parses_regional_instrument_and_selects_by_last_pitch_boundaries() {
        let mut regional = vec![40, 57, 60, 90, 127, 0, 0, 0];
        let region_types = [1u16, 2, 3, 1, 1];
        for index in 0..5 {
            regional.extend_from_slice(&region_note(
                region_types[usize::from(index)],
                20 + index,
                index,
                36 + u8::try_from(index).unwrap(),
            ));
        }
        let bytes = make_sbnk(&[(17, regional)]);
        let bank = SbnkFile::parse(&bytes).unwrap();
        let instrument = bank.entry(0).unwrap();

        assert_eq!(
            instrument.instrument().regional_boundaries(),
            Some([40, 57, 60, 90, 127, 0, 0, 0])
        );
        assert_eq!(instrument.instrument().region_count(), 5);
        assert_eq!(instrument.note_for_key(0).unwrap().wave_id_or_duty(), 20);
        assert_eq!(instrument.note_for_key(41).unwrap().wave_id_or_duty(), 21);
        assert_eq!(
            instrument.note_selection_for_key(41).unwrap().type_code(),
            2
        );
        assert_eq!(
            instrument.note_selection_for_key(60).unwrap().type_code(),
            3
        );
        assert_eq!(instrument.note_for_key(90).unwrap().wave_id_or_duty(), 23);
        assert_eq!(instrument.note_for_key(91).unwrap().wave_id_or_duty(), 24);
        assert_eq!(instrument.note_for_key(127).unwrap().wave_archive_slot(), 4);
    }

    #[test]
    fn preserves_type_five_null_instrument_as_an_empty_slot() {
        let bank = SbnkFile::parse(&make_sbnk(&[(5, Vec::new())])).unwrap();
        assert_eq!(bank.instrument_count(), 1);
        assert_eq!(bank.entry(0).unwrap().type_code(), 5);
        assert_eq!(bank.entry(0).unwrap().offset(), 0);
        assert_eq!(bank.entry(0).unwrap().instrument(), &SbnkInstrument::Empty);
    }

    #[test]
    fn preserves_empty_slots_and_allows_an_empty_bank() {
        let bank = SbnkFile::parse(&make_sbnk(&[(0, Vec::new())])).unwrap();
        assert_eq!(bank.instrument_count(), 1);
        assert_eq!(bank.entry(0).unwrap().instrument(), &SbnkInstrument::Empty);
        assert_eq!(bank.entry(0).unwrap().offset(), 0);

        let empty = SbnkFile::parse(&make_sbnk(&[])).unwrap();
        assert_eq!(empty.instrument_count(), 0);
    }

    #[test]
    fn permits_shared_offsets_for_identical_instrument_types() {
        let mut bytes = make_sbnk(&[(1, note_info(4, 0, 60)), (1, note_info(5, 0, 61))]);
        let first_offset = read_u16_le(&bytes, SBNK_HEADER_SIZE + 8 + DATA_FIXED_PAYLOAD_SIZE + 1);
        let second_entry_offset =
            SBNK_HEADER_SIZE + 8 + DATA_FIXED_PAYLOAD_SIZE + INSTRUMENT_ENTRY_SIZE;
        put_u16(&mut bytes, second_entry_offset + 1, first_offset);
        let bank = SbnkFile::parse(&bytes).unwrap();

        assert_eq!(
            bank.entry(0)
                .unwrap()
                .note_for_key(60)
                .unwrap()
                .wave_id_or_duty(),
            4
        );
        assert_eq!(
            bank.entry(1)
                .unwrap()
                .note_for_key(60)
                .unwrap()
                .wave_id_or_duty(),
            4
        );
    }

    #[test]
    fn rejects_different_types_that_share_an_instrument_offset() {
        let mut bytes = make_sbnk(&[(1, note_info(4, 0, 60)), (2, note_info(5, 0, 61))]);
        let first_offset = read_u16_le(&bytes, SBNK_HEADER_SIZE + 8 + DATA_FIXED_PAYLOAD_SIZE + 1);
        let second_entry_offset =
            SBNK_HEADER_SIZE + 8 + DATA_FIXED_PAYLOAD_SIZE + INSTRUMENT_ENTRY_SIZE;
        put_u16(&mut bytes, second_entry_offset + 1, first_offset);

        assert!(matches!(
            SbnkFile::parse(&bytes),
            Err(SbnkError::ConflictingSharedOffset { .. })
        ));
    }

    #[test]
    fn rejects_records_that_overlap_the_next_instrument() {
        let mut bytes = make_sbnk(&[(1, note_info(4, 0, 60)), (1, note_info(5, 0, 61))]);
        let first_offset = read_u16_le(&bytes, SBNK_HEADER_SIZE + 8 + DATA_FIXED_PAYLOAD_SIZE + 1);
        let second_entry_offset =
            SBNK_HEADER_SIZE + 8 + DATA_FIXED_PAYLOAD_SIZE + INSTRUMENT_ENTRY_SIZE;
        put_u16(&mut bytes, second_entry_offset + 1, first_offset + 5);

        assert!(matches!(
            SbnkFile::parse(&bytes),
            Err(SbnkError::InstrumentDataOverlapsNext { .. })
        ));
    }

    #[test]
    fn rejects_invalid_header_version_block_and_data_signature() {
        let mut bytes = make_sbnk(&[]);
        bytes[..4].copy_from_slice(b"NOPE");
        assert!(matches!(
            SbnkFile::parse(&bytes),
            Err(SbnkError::WrongFileSignature(_))
        ));

        let mut bytes = make_sbnk(&[]);
        put_u16(&mut bytes, 6, 0x0200);
        assert!(matches!(
            SbnkFile::parse(&bytes),
            Err(SbnkError::UnsupportedVersion(0x0200))
        ));

        let mut bytes = make_sbnk(&[]);
        put_u16(&mut bytes, 0x0E, 2);
        assert!(matches!(
            SbnkFile::parse(&bytes),
            Err(SbnkError::InvalidBlockCount(2))
        ));

        let mut bytes = make_sbnk(&[]);
        bytes[SBNK_HEADER_SIZE..SBNK_HEADER_SIZE + 4].copy_from_slice(b"JUNK");
        assert!(matches!(
            SbnkFile::parse(&bytes),
            Err(SbnkError::WrongDataSignature(_))
        ));
    }

    #[test]
    fn rejects_truncated_data_header_table_and_excessive_count() {
        let mut bytes = make_sbnk(&[]);
        bytes.truncate(SBNK_HEADER_SIZE + 8 + DATA_FIXED_PAYLOAD_SIZE - 1);
        let file_size = u32::try_from(bytes.len()).unwrap();
        let section_size = u32::try_from(bytes.len() - SBNK_HEADER_SIZE).unwrap();
        put_u32(&mut bytes, 8, file_size);
        put_u32(&mut bytes, SBNK_HEADER_SIZE + 4, section_size);
        assert!(matches!(
            SbnkFile::parse(&bytes),
            Err(SbnkError::TruncatedDataHeader { .. })
        ));

        let mut bytes = make_sbnk(&[]);
        put_u32(&mut bytes, SBNK_HEADER_SIZE + 8 + DATA_RESERVED_SIZE, 1);
        assert!(matches!(
            SbnkFile::parse(&bytes),
            Err(SbnkError::TruncatedInstrumentTable { .. })
        ));

        let mut bytes = make_sbnk(&[]);
        put_u32(
            &mut bytes,
            SBNK_HEADER_SIZE + 8 + DATA_RESERVED_SIZE,
            u32::try_from(MAX_SBNK_INSTRUMENTS + 1).unwrap(),
        );
        assert!(matches!(
            SbnkFile::parse(&bytes),
            Err(SbnkError::TooManyInstruments { .. })
        ));
    }

    #[test]
    fn rejects_offsets_into_the_header_and_past_data() {
        let mut bytes = make_sbnk(&[(1, note_info(4, 0, 60))]);
        let entry_offset = SBNK_HEADER_SIZE + 8 + DATA_FIXED_PAYLOAD_SIZE + 1;
        put_u16(&mut bytes, entry_offset, 0x20);
        assert!(matches!(
            SbnkFile::parse(&bytes),
            Err(SbnkError::InvalidInstrumentOffset { .. })
        ));

        let mut bytes = make_sbnk(&[(1, note_info(4, 0, 60))]);
        let section_end = u16::try_from(bytes.len()).unwrap();
        put_u16(&mut bytes, entry_offset, section_end);
        assert!(matches!(
            SbnkFile::parse(&bytes),
            Err(SbnkError::InvalidInstrumentOffset { .. })
        ));
    }

    #[test]
    fn rejects_empty_slots_with_offsets_and_unsupported_types() {
        let mut bytes = make_sbnk(&[(0, Vec::new())]);
        let entry_offset = SBNK_HEADER_SIZE + 8 + DATA_FIXED_PAYLOAD_SIZE + 1;
        put_u16(&mut bytes, entry_offset, 0x40);
        assert!(matches!(
            SbnkFile::parse(&bytes),
            Err(SbnkError::EmptyInstrumentHasOffset { .. })
        ));

        let mut bytes = make_sbnk(&[(1, note_info(4, 0, 60))]);
        let entry_table = SBNK_HEADER_SIZE + 8 + DATA_FIXED_PAYLOAD_SIZE;
        bytes[entry_table] = 6;
        assert!(matches!(
            SbnkFile::parse(&bytes),
            Err(SbnkError::UnsupportedInstrumentType(6))
        ));

        bytes[entry_table] = 18;
        assert!(matches!(
            SbnkFile::parse(&bytes),
            Err(SbnkError::UnsupportedInstrumentType(18))
        ));
    }

    #[test]
    fn rejects_invalid_range_and_regional_instrument_headers() {
        let mut range = vec![80, 40];
        range.extend_from_slice(&region_note(1, 1, 0, 60));
        let bytes = make_sbnk(&[(16, range)]);
        assert!(matches!(
            SbnkFile::parse(&bytes),
            Err(SbnkError::InvalidKeyRange { .. })
        ));

        let regional = vec![40, 57, 60, 90, 120, 0, 0, 0];
        let bytes = make_sbnk(&[(17, regional)]);
        assert!(matches!(
            SbnkFile::parse(&bytes),
            Err(SbnkError::InvalidRegionalBoundaries { .. })
        ));
    }
}
