//! Indexação zero-copy das tabelas INFO e SYMB de SDAT.
//!
//! Todos os offsets destas tabelas são relativos ao início do respectivo bloco.
//! O parser valida os limites e preserva os registros/nome originais por empréstimo.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::{SdatBlock, SdatBlockKind};

const SDAT_METADATA_HEADER_SIZE: usize = 0x40;
const MAX_METADATA_ENTRIES: usize = 65_536;
const INFO_TABLE_COUNT: usize = 8;

/// Tipo de lista compartilhado pelas tabelas INFO e SYMB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SdatRecordKind {
    /// Arquivos de sequência musical SSEQ.
    Sequence = 0,
    /// Arquivos de efeitos/coleções SSAR.
    SequenceArchive = 1,
    /// Bancos de instrumentos SBNK.
    Bank = 2,
    /// Arquivos de onda SWAR.
    WaveArchive = 3,
    /// Configurações de players de sequência.
    Player = 4,
    /// Grupos que reúnem sequências, bancos e wave archives.
    Group = 5,
    /// Configurações de players de stream.
    StreamPlayer = 6,
    /// Arquivos de áudio stream STRM.
    Stream = 7,
}

impl SdatRecordKind {
    /// Ordem do registro nos oito offsets do cabeçalho INFO/SYMB.
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    const fn info_entry_size(self) -> Option<usize> {
        match self {
            Self::Sequence => Some(12),
            Self::SequenceArchive | Self::WaveArchive => Some(4),
            Self::Bank => Some(12),
            Self::Player => Some(8),
            Self::Group => None,
            Self::StreamPlayer => Some(24),
            Self::Stream => Some(12),
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Sequence => "SEQ",
            Self::SequenceArchive => "SEQARC",
            Self::Bank => "BANK",
            Self::WaveArchive => "WAVEARC",
            Self::Player => "PLAYER",
            Self::Group => "GROUP",
            Self::StreamPlayer => "PLAYER2",
            Self::Stream => "STRM",
        }
    }
}

impl Display for SdatRecordKind {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.label())
    }
}

/// Erro ao indexar INFO ou SYMB de um SDAT.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SdatMetadataError {
    /// O bloco recebido não corresponde ao parser solicitado.
    WrongBlockKind {
        /// Tipo esperado.
        expected: SdatBlockKind,
        /// Tipo recebido.
        actual: SdatBlockKind,
    },
    /// O cabeçalho fixo de 0x40 bytes está incompleto.
    TruncatedHeader {
        /// Bytes efetivamente disponíveis.
        available: usize,
        /// Tamanho mínimo.
        required: usize,
    },
    /// Um offset de tabela aponta para o cabeçalho fixo ou além do bloco.
    InvalidTableOffset {
        /// Tipo de registro.
        record: SdatRecordKind,
        /// Offset relativo ao bloco.
        offset: u32,
    },
    /// Uma tabela declara mais entradas que o limite defensivo.
    TooManyEntries {
        /// Tipo de registro.
        record: SdatRecordKind,
        /// Quantidade declarada.
        declared: u32,
        /// Limite.
        maximum: usize,
    },
    /// A matriz de offsets de uma tabela não cabe no bloco.
    TruncatedTable {
        /// Tipo de registro.
        record: SdatRecordKind,
        /// Quantidade declarada.
        declared: u32,
        /// Quantidade máxima que cabe.
        available: usize,
    },
    /// Um offset de registro não aponta para uma região válida.
    InvalidEntryOffset {
        /// Tipo de registro.
        record: SdatRecordKind,
        /// Índice da entrada.
        index: usize,
        /// Offset relativo ao bloco.
        offset: u32,
    },
    /// O registro não contém todos os campos exigidos pelo formato.
    TruncatedEntry {
        /// Tipo de registro.
        record: SdatRecordKind,
        /// Índice da entrada.
        index: usize,
        /// Offset relativo ao bloco.
        offset: u32,
        /// Bytes necessários.
        required: usize,
        /// Bytes disponíveis a partir do offset.
        available: usize,
    },
    /// Uma string SYMB não tem terminador NUL antes do fim do bloco.
    UnterminatedSymbol {
        /// Tipo da lista.
        record: SdatRecordKind,
        /// Índice do nome.
        index: usize,
        /// Offset relativo ao bloco.
        offset: u32,
    },
    /// Não foi possível reservar memória para o índice de metadados.
    AllocationFailed {
        /// Quantidade solicitada.
        count: usize,
    },
}

impl Display for SdatMetadataError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongBlockKind { expected, actual } => {
                write!(formatter, "parser SDAT esperava {expected}, recebeu {actual}")
            }
            Self::TruncatedHeader { available, required } => write!(
                formatter,
                "cabeçalho INFO/SYMB truncado: {available} bytes disponíveis, {required} necessários"
            ),
            Self::InvalidTableOffset { record, offset } => write!(
                formatter,
                "offset da tabela {record} inválido: {offset:#x}"
            ),
            Self::TooManyEntries { record, declared, maximum } => write!(
                formatter,
                "tabela {record} declara {declared} entradas; limite de segurança é {maximum}"
            ),
            Self::TruncatedTable { record, declared, available } => write!(
                formatter,
                "tabela {record} declara {declared} entradas, mas só cabem {available}"
            ),
            Self::InvalidEntryOffset { record, index, offset } => write!(
                formatter,
                "offset da entrada {record} #{index} inválido: {offset:#x}"
            ),
            Self::TruncatedEntry { record, index, offset, required, available } => write!(
                formatter,
                "registro {record} #{index} truncado em {offset:#x}: {available} bytes disponíveis, {required} necessários"
            ),
            Self::UnterminatedSymbol { record, index, offset } => write!(
                formatter,
                "nome SYMB {record} #{index} em {offset:#x} não termina em NUL"
            ),
            Self::AllocationFailed { count } => {
                write!(formatter, "não foi possível indexar {count} metadados SDAT")
            }
        }
    }
}

impl Error for SdatMetadataError {}

/// Uma tabela INFO, com slots vazios preservados como `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SdatInfoTable<'a> {
    kind: SdatRecordKind,
    entries: Vec<Option<SdatInfoEntry<'a>>>,
}

impl<'a> SdatInfoTable<'a> {
    /// Tipo de recurso desta tabela.
    #[must_use]
    pub const fn kind(&self) -> SdatRecordKind {
        self.kind
    }

    /// Quantidade de slots, incluindo slots vazios.
    #[must_use]
    pub fn slot_count(&self) -> usize {
        self.entries.len()
    }

    /// Registro no índice informado; retorna `None` para slot vazio ou índice fora da tabela.
    #[must_use]
    pub fn entry(&self, index: usize) -> Option<SdatInfoEntry<'a>> {
        self.entries.get(index).copied().flatten()
    }

    /// Indica se o slot existe e está vazio.
    #[must_use]
    pub fn is_slot_empty(&self, index: usize) -> bool {
        self.entries.get(index).is_some_and(Option::is_none)
    }
}

/// Registro INFO validado e preservado como fatia do bloco original.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SdatInfoEntry<'a> {
    kind: SdatRecordKind,
    offset: usize,
    bytes: &'a [u8],
}

impl<'a> SdatInfoEntry<'a> {
    /// Tipo do registro.
    #[must_use]
    pub const fn kind(self) -> SdatRecordKind {
        self.kind
    }

    /// Offset relativo ao início do bloco INFO.
    #[must_use]
    pub const fn offset(self) -> usize {
        self.offset
    }

    /// Bytes do registro, sem cópia.
    #[must_use]
    pub const fn bytes(self) -> &'a [u8] {
        self.bytes
    }

    /// ID na FAT para SEQ, SSAR, BANK, WAVEARC e STRM.
    #[must_use]
    pub fn file_id(self) -> Option<u16> {
        matches!(
            self.kind,
            SdatRecordKind::Sequence
                | SdatRecordKind::SequenceArchive
                | SdatRecordKind::Bank
                | SdatRecordKind::WaveArchive
                | SdatRecordKind::Stream
        )
        .then(|| read_u16_le(self.bytes, 0))
    }

    /// Índice direto da tabela BANK associado a um registro SEQ.
    ///
    /// O campo ocupa os bytes +4..+6; ele não é um ID FAT nem um byte de PLAYER.
    #[must_use]
    pub fn sequence_bank_index(self) -> Option<u16> {
        (self.kind == SdatRecordKind::Sequence).then(|| read_u16_le(self.bytes, 4))
    }

    /// Índice de um dos quatro WAVEARC associados a um registro BANK.
    ///
    /// O valor `0xFFFF` representa um slot não utilizado.
    #[must_use]
    pub fn bank_wave_archive_index(self, slot: usize) -> Option<Option<u16>> {
        if self.kind != SdatRecordKind::Bank || slot >= 4 {
            return None;
        }
        let value = read_u16_le(self.bytes, 4 + slot * 2);
        Some((value != u16::MAX).then_some(value))
    }

    /// Número de membros de um registro GROUP.
    #[must_use]
    pub fn group_member_count(self) -> Option<usize> {
        (self.kind == SdatRecordKind::Group)
            .then(|| usize::try_from(read_u32_le(self.bytes, 0)).unwrap_or(usize::MAX))
    }

    /// Par `(tipo, índice)` de um membro GROUP.
    ///
    /// Tipos conhecidos: 0x0700 SEQ, 0x0803 SEQARC, 0x0601 BANK e 0x0402 WAVEARC.
    #[must_use]
    pub fn group_member(self, index: usize) -> Option<(u32, u32)> {
        if self.kind != SdatRecordKind::Group {
            return None;
        }
        let count = self.group_member_count()?;
        if index >= count {
            return None;
        }
        let offset = 4usize.checked_add(index.checked_mul(8)?)?;
        Some((
            read_u32_le(self.bytes, offset),
            read_u32_le(self.bytes, offset + 4),
        ))
    }

    /// Volume de SEQ ou STRM; outros tipos não possuem este campo neste registro.
    #[must_use]
    pub fn volume(self) -> Option<u8> {
        match self.kind {
            SdatRecordKind::Sequence => Some(self.bytes[6]),
            SdatRecordKind::Stream => Some(self.bytes[4]),
            _ => None,
        }
    }
}

/// Índice das oito tabelas do bloco INFO.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SdatInfo<'a> {
    tables: [Option<SdatInfoTable<'a>>; INFO_TABLE_COUNT],
}

impl<'a> SdatInfo<'a> {
    /// Valida os oito offsets e indexa todos os slots do bloco INFO.
    pub fn parse(block: SdatBlock<'a>) -> Result<Self, SdatMetadataError> {
        if block.kind() != SdatBlockKind::Information {
            return Err(SdatMetadataError::WrongBlockKind {
                expected: SdatBlockKind::Information,
                actual: block.kind(),
            });
        }
        validate_fixed_header(block)?;

        let bytes = block.bytes();
        let block_size = block.content_size();
        let mut tables = std::array::from_fn(|_| None);

        for kind_index in 0..INFO_TABLE_COUNT {
            let kind = record_kind(kind_index);
            let table_offset = read_u32_le(bytes, 8 + kind_index * 4);
            if table_offset == 0 {
                continue;
            }

            let offset = validate_table_offset(kind, table_offset, block_size)?;
            let count = read_u32_le(bytes, offset);
            let count_usize = checked_entry_count(kind, count)?;
            let table_bytes = count_usize
                .checked_mul(4)
                .and_then(|size| size.checked_add(4))
                .ok_or(SdatMetadataError::TruncatedTable {
                    record: kind,
                    declared: count,
                    available: block_size.saturating_sub(offset + 4) / 4,
                })?;
            ensure_range(bytes, block_size, offset, table_bytes).map_err(|available| {
                SdatMetadataError::TruncatedTable {
                    record: kind,
                    declared: count,
                    available: available.saturating_sub(4) / 4,
                }
            })?;

            let mut entries = Vec::new();
            entries
                .try_reserve_exact(count_usize)
                .map_err(|_| SdatMetadataError::AllocationFailed { count: count_usize })?;

            for index in 0..count_usize {
                let entry_offset_u32 = read_u32_le(bytes, offset + 4 + index * 4);
                if entry_offset_u32 == 0 {
                    entries.push(None);
                    continue;
                }

                let entry_offset =
                    validate_entry_offset(kind, index, entry_offset_u32, block_size)?;
                let required = info_entry_size(bytes, block_size, kind, index, entry_offset)?;
                let available = block_size - entry_offset;
                if available < required {
                    return Err(SdatMetadataError::TruncatedEntry {
                        record: kind,
                        index,
                        offset: entry_offset_u32 as usize,
                        required,
                        available,
                    });
                }

                entries.push(Some(SdatInfoEntry {
                    kind,
                    offset: entry_offset,
                    bytes: &bytes[entry_offset..entry_offset + required],
                }));
            }

            tables[kind_index] = Some(SdatInfoTable { kind, entries });
        }

        Ok(Self { tables })
    }

    /// Retorna uma tabela pelo seu tipo.
    #[must_use]
    pub fn table(&self, kind: SdatRecordKind) -> Option<&SdatInfoTable<'a>> {
        self.tables[kind.index()].as_ref()
    }

    /// Retorna a entrada de uma tabela pelo índice, ignorando slots vazios.
    #[must_use]
    pub fn entry(&self, kind: SdatRecordKind, index: usize) -> Option<SdatInfoEntry<'a>> {
        self.table(kind)?.entry(index)
    }
}

/// Um nome de recurso SYMB, emprestado do bloco original.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SdatSymbolEntry<'a> {
    bytes: &'a [u8],
}

impl<'a> SdatSymbolEntry<'a> {
    /// Bytes do nome, sem o terminador NUL e sem cópia.
    #[must_use]
    pub const fn name_bytes(self) -> &'a [u8] {
        self.bytes
    }

    /// Nome UTF-8, quando os bytes do símbolo formam uma string UTF-8 válida.
    #[must_use]
    pub fn name(self) -> Option<&'a str> {
        std::str::from_utf8(self.bytes).ok()
    }
}

/// Lista simples de nomes SYMB, preservando slots vazios.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SdatSymbolTable<'a> {
    kind: SdatRecordKind,
    entries: Vec<Option<SdatSymbolEntry<'a>>>,
}

impl<'a> SdatSymbolTable<'a> {
    /// Tipo da lista.
    #[must_use]
    pub const fn kind(&self) -> SdatRecordKind {
        self.kind
    }

    /// Quantidade de slots, incluindo slots vazios.
    #[must_use]
    pub fn slot_count(&self) -> usize {
        self.entries.len()
    }

    /// Nome no índice informado.
    #[must_use]
    pub fn entry(&self, index: usize) -> Option<SdatSymbolEntry<'a>> {
        self.entries.get(index).copied().flatten()
    }

    /// Indica se um slot existente não possui nome.
    #[must_use]
    pub fn is_slot_empty(&self, index: usize) -> bool {
        self.entries.get(index).is_some_and(Option::is_none)
    }
}

/// Entrada SYMB para uma sequência arquivada em SSAR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SdatSequenceArchiveSymbol<'a> {
    name: Option<SdatSymbolEntry<'a>>,
    sequences: Option<SdatSymbolTable<'a>>,
}

impl<'a> SdatSequenceArchiveSymbol<'a> {
    /// Nome do arquivo SSAR.
    #[must_use]
    pub const fn name(&self) -> Option<SdatSymbolEntry<'a>> {
        self.name
    }

    /// Nomes das sequências contidas no arquivo, quando fornecidos pelo bloco.
    #[must_use]
    pub const fn sequences(&self) -> Option<&SdatSymbolTable<'a>> {
        self.sequences.as_ref()
    }
}

/// Índice do bloco SYMB, incluindo as listas aninhadas de SSAR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SdatSymbols<'a> {
    tables: [Option<SdatSymbolTable<'a>>; INFO_TABLE_COUNT],
    sequence_archives: Vec<Option<SdatSequenceArchiveSymbol<'a>>>,
}

impl<'a> SdatSymbols<'a> {
    /// Valida e indexa os oito offsets de lista do bloco SYMB.
    pub fn parse(block: SdatBlock<'a>) -> Result<Self, SdatMetadataError> {
        if block.kind() != SdatBlockKind::Symbols {
            return Err(SdatMetadataError::WrongBlockKind {
                expected: SdatBlockKind::Symbols,
                actual: block.kind(),
            });
        }
        validate_fixed_header(block)?;

        let bytes = block.bytes();
        let block_size = block.content_size();
        let mut tables = std::array::from_fn(|_| None);
        let mut sequence_archives = Vec::new();

        for kind_index in 0..INFO_TABLE_COUNT {
            let kind = record_kind(kind_index);
            let table_offset = read_u32_le(bytes, 8 + kind_index * 4);
            if table_offset == 0 {
                continue;
            }

            let offset = validate_table_offset(kind, table_offset, block_size)?;
            if kind == SdatRecordKind::SequenceArchive {
                sequence_archives = parse_sequence_archive_symbols(bytes, block_size, offset)?;
            } else {
                tables[kind_index] = Some(parse_simple_symbol_table(
                    bytes,
                    block_size,
                    kind,
                    offset,
                )?);
            }
        }

        Ok(Self {
            tables,
            sequence_archives,
        })
    }

    /// Lista simples para SEQ, BANK, WAVEARC, PLAYER, GROUP, PLAYER2 ou STRM.
    #[must_use]
    pub fn table(&self, kind: SdatRecordKind) -> Option<&SdatSymbolTable<'a>> {
        if kind == SdatRecordKind::SequenceArchive {
            return None;
        }
        self.tables[kind.index()].as_ref()
    }

    /// Entrada da lista simples por índice.
    #[must_use]
    pub fn entry(
        &self,
        kind: SdatRecordKind,
        index: usize,
    ) -> Option<SdatSymbolEntry<'a>> {
        self.table(kind)?.entry(index)
    }

    /// Lista especial que associa o nome de um SSAR aos nomes de suas sequências.
    #[must_use]
    pub fn sequence_archive(&self, index: usize) -> Option<&SdatSequenceArchiveSymbol<'a>> {
        self.sequence_archives.get(index)?.as_ref()
    }

    /// Quantidade de slots declarados na lista especial de SSAR.
    #[must_use]
    pub fn sequence_archive_count(&self) -> usize {
        self.sequence_archives.len()
    }
}

fn validate_fixed_header(block: SdatBlock<'_>) -> Result<(), SdatMetadataError> {
    if block.content_size() < SDAT_METADATA_HEADER_SIZE {
        return Err(SdatMetadataError::TruncatedHeader {
            available: block.content_size(),
            required: SDAT_METADATA_HEADER_SIZE,
        });
    }
    Ok(())
}

fn record_kind(index: usize) -> SdatRecordKind {
    match index {
        0 => SdatRecordKind::Sequence,
        1 => SdatRecordKind::SequenceArchive,
        2 => SdatRecordKind::Bank,
        3 => SdatRecordKind::WaveArchive,
        4 => SdatRecordKind::Player,
        5 => SdatRecordKind::Group,
        6 => SdatRecordKind::StreamPlayer,
        _ => SdatRecordKind::Stream,
    }
}

fn checked_entry_count(
    record: SdatRecordKind,
    count: u32,
) -> Result<usize, SdatMetadataError> {
    let count_usize = usize::try_from(count).unwrap_or(usize::MAX);
    if count_usize > MAX_METADATA_ENTRIES {
        return Err(SdatMetadataError::TooManyEntries {
            record,
            declared: count,
            maximum: MAX_METADATA_ENTRIES,
        });
    }
    Ok(count_usize)
}

fn validate_table_offset(
    record: SdatRecordKind,
    offset: u32,
    block_size: usize,
) -> Result<usize, SdatMetadataError> {
    let offset_usize = usize::try_from(offset).unwrap_or(usize::MAX);
    if offset_usize < SDAT_METADATA_HEADER_SIZE
        || offset_usize
            .checked_add(4)
            .is_none_or(|end| end > block_size)
    {
        return Err(SdatMetadataError::InvalidTableOffset { record, offset });
    }
    Ok(offset_usize)
}

fn validate_entry_offset(
    record: SdatRecordKind,
    index: usize,
    offset: u32,
    block_size: usize,
) -> Result<usize, SdatMetadataError> {
    let offset_usize = usize::try_from(offset).unwrap_or(usize::MAX);
    if offset_usize < SDAT_METADATA_HEADER_SIZE || offset_usize >= block_size {
        return Err(SdatMetadataError::InvalidEntryOffset {
            record,
            index,
            offset,
        });
    }
    Ok(offset_usize)
}

fn info_entry_size(
    bytes: &[u8],
    block_size: usize,
    record: SdatRecordKind,
    index: usize,
    offset: usize,
) -> Result<usize, SdatMetadataError> {
    if let Some(size) = record.info_entry_size() {
        return Ok(size);
    }

    let available = block_size - offset;
    if available < 4 {
        return Err(SdatMetadataError::TruncatedEntry {
            record,
            index,
            offset,
            required: 4,
            available,
        });
    }
    let member_count = read_u32_le(bytes, offset);
    let members = checked_entry_count(record, member_count)?;
    members
        .checked_mul(8)
        .and_then(|size| size.checked_add(4))
        .ok_or(SdatMetadataError::TruncatedEntry {
            record,
            index,
            offset,
            required: usize::MAX,
            available,
        })
}

fn parse_simple_symbol_table<'a>(
    bytes: &'a [u8],
    block_size: usize,
    record: SdatRecordKind,
    offset: usize,
) -> Result<SdatSymbolTable<'a>, SdatMetadataError> {
    let count = read_u32_le(bytes, offset);
    let count_usize = checked_entry_count(record, count)?;
    let required = count_usize
        .checked_mul(4)
        .and_then(|size| size.checked_add(4))
        .ok_or(SdatMetadataError::TruncatedTable {
            record,
            declared: count,
            available: block_size.saturating_sub(offset + 4) / 4,
        })?;
    ensure_range(bytes, block_size, offset, required).map_err(|available| {
        SdatMetadataError::TruncatedTable {
            record,
            declared: count,
            available: available.saturating_sub(4) / 4,
        }
    })?;

    let mut entries = Vec::new();
    entries
        .try_reserve_exact(count_usize)
        .map_err(|_| SdatMetadataError::AllocationFailed { count: count_usize })?;
    for index in 0..count_usize {
        let name_offset = read_u32_le(bytes, offset + 4 + index * 4);
        if name_offset == 0 {
            entries.push(None);
            continue;
        }
        let name = parse_symbol_name(bytes, block_size, record, index, name_offset)?;
        entries.push(Some(SdatSymbolEntry { bytes: name }));
    }

    Ok(SdatSymbolTable { kind: record, entries })
}

fn parse_sequence_archive_symbols<'a>(
    bytes: &'a [u8],
    block_size: usize,
    offset: usize,
) -> Result<Vec<Option<SdatSequenceArchiveSymbol<'a>>>, SdatMetadataError> {
    let record = SdatRecordKind::SequenceArchive;
    let count = read_u32_le(bytes, offset);
    let count_usize = checked_entry_count(record, count)?;
    let required = count_usize
        .checked_mul(8)
        .and_then(|size| size.checked_add(4))
        .ok_or(SdatMetadataError::TruncatedTable {
            record,
            declared: count,
            available: block_size.saturating_sub(offset + 4) / 8,
        })?;
    ensure_range(bytes, block_size, offset, required).map_err(|available| {
        SdatMetadataError::TruncatedTable {
            record,
            declared: count,
            available: available.saturating_sub(4) / 8,
        }
    })?;

    let mut entries = Vec::new();
    entries
        .try_reserve_exact(count_usize)
        .map_err(|_| SdatMetadataError::AllocationFailed { count: count_usize })?;

    for index in 0..count_usize {
        let entry_offset = offset + 4 + index * 8;
        let name_offset = read_u32_le(bytes, entry_offset);
        let sub_table_offset = read_u32_le(bytes, entry_offset + 4);

        if name_offset == 0 && sub_table_offset == 0 {
            entries.push(None);
            continue;
        }

        let name = if name_offset == 0 {
            None
        } else {
            Some(SdatSymbolEntry {
                bytes: parse_symbol_name(bytes, block_size, record, index, name_offset)?,
            })
        };

        let sequences = if sub_table_offset == 0 {
            None
        } else {
            let sub_offset =
                validate_table_offset(record, sub_table_offset, block_size)?;
            Some(parse_simple_symbol_table(
                bytes,
                block_size,
                record,
                sub_offset,
            )?)
        };

        entries.push(Some(SdatSequenceArchiveSymbol { name, sequences }));
    }

    Ok(entries)
}

fn parse_symbol_name<'a>(
    bytes: &'a [u8],
    block_size: usize,
    record: SdatRecordKind,
    index: usize,
    offset: u32,
) -> Result<&'a [u8], SdatMetadataError> {
    let start = validate_entry_offset(record, index, offset, block_size)?;
    let tail = &bytes[start..block_size];
    let Some(end) = tail.iter().position(|byte| *byte == 0) else {
        return Err(SdatMetadataError::UnterminatedSymbol {
            record,
            index,
            offset,
        });
    };
    Ok(&tail[..end])
}

fn ensure_range(
    bytes: &[u8],
    block_size: usize,
    offset: usize,
    size: usize,
) -> Result<(), usize> {
    let Some(end) = offset.checked_add(size) else {
        return Err(block_size.saturating_sub(offset));
    };
    if end > block_size || end > bytes.len() {
        return Err(block_size.min(bytes.len()).saturating_sub(offset));
    }
    Ok(())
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
