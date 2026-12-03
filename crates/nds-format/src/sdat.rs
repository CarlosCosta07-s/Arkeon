//! Leitor zero-copy do contêiner SDAT de áudio Nintendo DS.
//!
//! Esta camada valida o arquivo externo, os blocos SYMB/INFO/FAT/FILE e as
//! faixas dos recursos embutidos. SSEQ, SBNK, SWAR, SWAV e STRM recebem parsers
//! próprios em etapas posteriores; este módulo não tenta reproduzir áudio.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

const SDAT_HEADER_SIZE: usize = 0x40;
const BLOCK_HEADER_SIZE: usize = 8;
const FAT_HEADER_SIZE: usize = 12;
const FAT_ENTRY_SIZE: usize = 16;
const MAX_SDAT_FILES: usize = 65_536;

/// Um dos quatro blocos de um arquivo SDAT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SdatBlockKind {
    /// Nomes simbólicos dos recursos (opcional).
    Symbols,
    /// Registros que relacionam sequências, bancos, players e grupos.
    Information,
    /// Tabela de alocação dos arquivos internos.
    FileAllocation,
    /// Bytes dos arquivos internos.
    Files,
}

impl SdatBlockKind {
    /// Assinatura de quatro bytes do bloco.
    #[must_use]
    pub const fn signature(self) -> [u8; 4] {
        match self {
            Self::Symbols => *b"SYMB",
            Self::Information => *b"INFO",
            Self::FileAllocation => *b"FAT ",
            Self::Files => *b"FILE",
        }
    }

    const fn minimum_size(self) -> usize {
        match self {
            Self::Symbols | Self::Information => 0x40,
            Self::FileAllocation | Self::Files => FAT_HEADER_SIZE,
        }
    }
}

impl Display for SdatBlockKind {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Symbols => "SYMB",
            Self::Information => "INFO",
            Self::FileAllocation => "FAT ",
            Self::Files => "FILE",
        })
    }
}

/// Categoria identificada pela assinatura de um recurso interno SDAT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SdatResourceKind {
    /// Sequência musical SSEQ.
    Sequence,
    /// Arquivo de sequências SSAR.
    SequenceArchive,
    /// Banco de instrumentos SBNK.
    Bank,
    /// Arquivo de ondas SWAR.
    WaveArchive,
    /// Stream de áudio STRM.
    Stream,
    /// Recurso interno ainda não classificado.
    Unknown([u8; 4]),
}

impl SdatResourceKind {
    /// Identifica uma assinatura de recurso Nitro de áudio.
    #[must_use]
    pub const fn from_signature(signature: [u8; 4]) -> Self {
        match signature {
            [b'S', b'S', b'E', b'Q'] => Self::Sequence,
            [b'S', b'S', b'A', b'R'] => Self::SequenceArchive,
            [b'S', b'B', b'N', b'K'] => Self::Bank,
            [b'S', b'W', b'A', b'R'] => Self::WaveArchive,
            [b'S', b'T', b'R', b'M'] => Self::Stream,
            _ => Self::Unknown(signature),
        }
    }
}

/// Falha estrutural encontrada ao interpretar um arquivo SDAT.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SdatError {
    /// O arquivo não contém o cabeçalho fixo de 0x40 bytes.
    TooShort {
        /// Quantidade de bytes recebidos.
        actual: usize,
        /// Quantidade mínima exigida.
        required: usize,
    },
    /// A assinatura não é SDAT.
    InvalidMagic,
    /// O marcador little-endian é inválido.
    InvalidByteOrder([u8; 2]),
    /// A versão SDAT não é suportada pelo leitor atual.
    UnsupportedVersion(u16),
    /// O tamanho total declarado não cabe nos bytes fornecidos.
    InvalidFileSize {
        /// Tamanho declarado no cabeçalho.
        declared: u32,
        /// Quantidade de bytes disponíveis.
        available: usize,
    },
    /// O cabeçalho SDAT não possui o tamanho fixo esperado.
    InvalidHeaderSize(u16),
    /// O número de blocos não corresponde à presença do bloco SYMB.
    InvalidBlockCount {
        /// Número de blocos declarado.
        declared: u16,
        /// Número de blocos esperado.
        expected: u16,
    },
    /// A presença opcional de SYMB tem offset e tamanho inconsistentes.
    InvalidSymbolBlockPresence {
        /// Offset de SYMB declarado.
        offset: u32,
        /// Tamanho de SYMB declarado.
        size: u32,
    },
    /// Um dos blocos obrigatórios não foi declarado.
    MissingBlock(SdatBlockKind),
    /// O bloco não cabe no arquivo ou invade o cabeçalho.
    InvalidBlockExtent {
        /// Tipo do bloco.
        kind: SdatBlockKind,
        /// Offset absoluto declarado.
        offset: u32,
        /// Tamanho declarado no cabeçalho SDAT.
        size: u32,
        /// Tamanho total declarado do arquivo.
        file_size: usize,
    },
    /// A assinatura gravada no início do bloco não corresponde ao seu tipo.
    InvalidBlockSignature {
        /// Tipo esperado.
        kind: SdatBlockKind,
        /// Assinatura encontrada.
        found: [u8; 4],
    },
    /// O tamanho interno do bloco é menor que o mínimo ou maior que sua extensão.
    InvalidBlockSize {
        /// Tipo do bloco.
        kind: SdatBlockKind,
        /// Tamanho informado pelo próprio bloco.
        declared: u32,
        /// Tamanho mínimo exigido.
        minimum: usize,
        /// Extensão reservada ao bloco no cabeçalho SDAT.
        available: usize,
    },
    /// Dois blocos ocupam bytes em comum.
    OverlappingBlocks {
        /// Primeiro bloco pela ordem de offset.
        first: SdatBlockKind,
        /// Segundo bloco pela ordem de offset.
        second: SdatBlockKind,
    },
    /// O número de arquivos da FAT ultrapassa o limite defensivo.
    TooManyFiles {
        /// Quantidade declarada.
        declared: u32,
        /// Limite permitido.
        maximum: usize,
    },
    /// A tabela FAT não contém todas as entradas declaradas.
    InvalidFatTable {
        /// Quantidade de entradas declarada.
        declared: u32,
        /// Quantidade máxima de entradas que cabe no bloco.
        available: usize,
    },
    /// A contagem de FAT diverge da contagem declarada pelo bloco FILE.
    FileCountMismatch {
        /// Quantidade de entradas FAT.
        fat_count: u32,
        /// Quantidade de arquivos indicada por FILE.
        file_count: u32,
    },
    /// Um arquivo interno aponta para fora da área de dados de FILE.
    InvalidFileExtent {
        /// Índice da entrada FAT.
        index: usize,
        /// Offset absoluto do recurso.
        offset: u32,
        /// Tamanho do recurso.
        size: u32,
        /// Primeiro offset de dados válido.
        file_start: usize,
        /// Primeiro offset após os dados de FILE.
        file_end: usize,
    },
    /// Não foi possível reservar memória para as entradas FAT.
    AllocationFailed {
        /// Quantidade solicitada.
        count: usize,
    },
}

impl Display for SdatError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort { actual, required } => write!(
                formatter,
                "SDAT truncado: {actual} bytes disponíveis; {required} necessários"
            ),
            Self::InvalidMagic => formatter.write_str("assinatura SDAT inválida"),
            Self::InvalidByteOrder(value) => write!(
                formatter,
                "marcador endian SDAT inválido: {:02X} {:02X}",
                value[0], value[1]
            ),
            Self::UnsupportedVersion(value) => {
                write!(formatter, "versão SDAT não suportada: {value:#06x}")
            }
            Self::InvalidFileSize {
                declared,
                available,
            } => write!(
                formatter,
                "tamanho SDAT inválido: declarado {declared}, disponível {available}"
            ),
            Self::InvalidHeaderSize(value) => {
                write!(
                    formatter,
                    "cabeçalho SDAT deve ter 0x40 bytes, recebeu {value:#x}"
                )
            }
            Self::InvalidBlockCount { declared, expected } => write!(
                formatter,
                "SDAT declara {declared} blocos; {expected} esperados"
            ),
            Self::InvalidSymbolBlockPresence { offset, size } => write!(
                formatter,
                "bloco SYMB inconsistente: offset {offset:#x}, tamanho {size:#x}"
            ),
            Self::MissingBlock(kind) => write!(formatter, "bloco SDAT obrigatório ausente: {kind}"),
            Self::InvalidBlockExtent {
                kind,
                offset,
                size,
                file_size,
            } => write!(
                formatter,
                "bloco {kind} inválido: offset {offset:#x}, tamanho {size:#x}, arquivo {file_size:#x}"
            ),
            Self::InvalidBlockSignature { kind, found } => write!(
                formatter,
                "assinatura do bloco {kind} inválida: {}",
                String::from_utf8_lossy(found)
            ),
            Self::InvalidBlockSize {
                kind,
                declared,
                minimum,
                available,
            } => write!(
                formatter,
                "tamanho interno do bloco {kind} inválido: {declared}, mínimo {minimum}, extensão {available}"
            ),
            Self::OverlappingBlocks { first, second } => {
                write!(formatter, "blocos SDAT {first} e {second} se sobrepõem")
            }
            Self::TooManyFiles { declared, maximum } => write!(
                formatter,
                "SDAT declara {declared} arquivos; limite de segurança é {maximum}"
            ),
            Self::InvalidFatTable {
                declared,
                available,
            } => write!(
                formatter,
                "FAT declara {declared} arquivos, mas só cabem {available} entradas"
            ),
            Self::FileCountMismatch {
                fat_count,
                file_count,
            } => write!(
                formatter,
                "contagem FAT ({fat_count}) diverge da contagem FILE ({file_count})"
            ),
            Self::InvalidFileExtent {
                index,
                offset,
                size,
                file_start,
                file_end,
            } => write!(
                formatter,
                "arquivo SDAT {index} inválido: [{offset:#x}, {:#x}) fora de [{file_start:#x}, {file_end:#x})",
                usize::try_from(*offset)
                    .unwrap_or(usize::MAX)
                    .saturating_add(usize::try_from(*size).unwrap_or(usize::MAX))
            ),
            Self::AllocationFailed { count } => {
                write!(formatter, "não foi possível indexar {count} arquivos SDAT")
            }
        }
    }
}

impl Error for SdatError {}

/// Bloco SDAT validado, preservado como uma fatia dos bytes de entrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SdatBlock<'a> {
    kind: SdatBlockKind,
    offset: usize,
    extent_size: usize,
    content_size: usize,
    bytes: &'a [u8],
}

impl<'a> SdatBlock<'a> {
    /// Tipo do bloco.
    #[must_use]
    pub const fn kind(self) -> SdatBlockKind {
        self.kind
    }

    /// Offset absoluto do bloco no arquivo SDAT.
    #[must_use]
    pub const fn offset(self) -> usize {
        self.offset
    }

    /// Tamanho da extensão declarada pelo cabeçalho SDAT.
    #[must_use]
    pub const fn extent_size(self) -> usize {
        self.extent_size
    }

    /// Tamanho informado pelo próprio cabeçalho do bloco, sem padding externo.
    #[must_use]
    pub const fn content_size(self) -> usize {
        self.content_size
    }

    /// Bytes da extensão completa reservada ao bloco.
    #[must_use]
    pub const fn bytes(self) -> &'a [u8] {
        self.bytes
    }

    /// Conteúdo após a assinatura e o tamanho de oito bytes.
    #[must_use]
    pub fn payload(self) -> &'a [u8] {
        &self.bytes[BLOCK_HEADER_SIZE..self.content_size]
    }
}

/// Uma entrada da FAT, com offset absoluto no arquivo SDAT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SdatFileEntry {
    offset: usize,
    size: usize,
}

impl SdatFileEntry {
    /// Offset absoluto do recurso interno.
    #[must_use]
    pub const fn offset(self) -> usize {
        self.offset
    }

    /// Tamanho em bytes do recurso interno.
    #[must_use]
    pub const fn size(self) -> usize {
        self.size
    }

    /// Indica uma entrada FAT vazia.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.size == 0
    }
}

/// Arquivo SDAT validado, com blocos e recursos indexados sem cópia.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SdatArchive<'a> {
    file_size: usize,
    version: u16,
    block_count: u16,
    symbols: Option<SdatBlock<'a>>,
    information: SdatBlock<'a>,
    file_allocation: SdatBlock<'a>,
    files: SdatBlock<'a>,
    entries: Vec<SdatFileEntry>,
}

impl<'a> SdatArchive<'a> {
    /// Valida e indexa um arquivo SDAT em little-endian.
    ///
    /// O bloco SYMB é opcional. INFO, FAT e FILE são obrigatórios. Os offsets
    /// FAT são absolutos em relação ao início do arquivo SDAT.
    pub fn parse(input: &'a [u8]) -> Result<Self, SdatError> {
        if input.len() < SDAT_HEADER_SIZE {
            return Err(SdatError::TooShort {
                actual: input.len(),
                required: SDAT_HEADER_SIZE,
            });
        }
        if &input[..4] != b"SDAT" {
            return Err(SdatError::InvalidMagic);
        }
        if input[4..6] != [0xFF, 0xFE] {
            return Err(SdatError::InvalidByteOrder([input[4], input[5]]));
        }

        let version = read_u16_le(input, 6);
        if version != 0x0100 {
            return Err(SdatError::UnsupportedVersion(version));
        }

        let declared_file_size = read_u32_le(input, 8);
        let file_size = usize::try_from(declared_file_size).unwrap_or(usize::MAX);
        if file_size < SDAT_HEADER_SIZE || file_size > input.len() {
            return Err(SdatError::InvalidFileSize {
                declared: declared_file_size,
                available: input.len(),
            });
        }

        let header_size = read_u16_le(input, 0x0C);
        if usize::from(header_size) != SDAT_HEADER_SIZE {
            return Err(SdatError::InvalidHeaderSize(header_size));
        }

        let block_count = read_u16_le(input, 0x0E);
        let symbol_offset = read_u32_le(input, 0x10);
        let symbol_size = read_u32_le(input, 0x14);
        let has_symbols = symbol_offset != 0 || symbol_size != 0;
        if (symbol_offset == 0) != (symbol_size == 0) {
            return Err(SdatError::InvalidSymbolBlockPresence {
                offset: symbol_offset,
                size: symbol_size,
            });
        }
        let expected_block_count = if has_symbols { 4 } else { 3 };
        if block_count != expected_block_count {
            return Err(SdatError::InvalidBlockCount {
                declared: block_count,
                expected: expected_block_count,
            });
        }

        let symbols = if has_symbols {
            Some(parse_block(
                input,
                file_size,
                SdatBlockKind::Symbols,
                symbol_offset,
                symbol_size,
            )?)
        } else {
            None
        };
        let information = parse_block(
            input,
            file_size,
            SdatBlockKind::Information,
            read_u32_le(input, 0x18),
            read_u32_le(input, 0x1C),
        )?;
        let file_allocation = parse_block(
            input,
            file_size,
            SdatBlockKind::FileAllocation,
            read_u32_le(input, 0x20),
            read_u32_le(input, 0x24),
        )?;
        let files = parse_block(
            input,
            file_size,
            SdatBlockKind::Files,
            read_u32_le(input, 0x28),
            read_u32_le(input, 0x2C),
        )?;

        validate_block_order(symbols, information, file_allocation, files)?;

        let fat_count = read_u32_le(file_allocation.bytes, BLOCK_HEADER_SIZE);
        let fat_count_usize = usize::try_from(fat_count).unwrap_or(usize::MAX);
        if fat_count_usize > MAX_SDAT_FILES {
            return Err(SdatError::TooManyFiles {
                declared: fat_count,
                maximum: MAX_SDAT_FILES,
            });
        }
        let table_bytes = fat_count_usize.checked_mul(FAT_ENTRY_SIZE);
        let required_table_size = table_bytes.and_then(|size| size.checked_add(FAT_HEADER_SIZE));
        if required_table_size.is_none_or(|size| size > file_allocation.content_size) {
            let available =
                file_allocation.content_size.saturating_sub(FAT_HEADER_SIZE) / FAT_ENTRY_SIZE;
            return Err(SdatError::InvalidFatTable {
                declared: fat_count,
                available,
            });
        }

        let file_count = read_u32_le(files.bytes, BLOCK_HEADER_SIZE);
        if fat_count != file_count {
            return Err(SdatError::FileCountMismatch {
                fat_count,
                file_count,
            });
        }

        let file_data_start =
            files
                .offset
                .checked_add(FAT_HEADER_SIZE)
                .ok_or(SdatError::InvalidBlockExtent {
                    kind: SdatBlockKind::Files,
                    offset: u32::try_from(files.offset).unwrap_or(u32::MAX),
                    size: u32::try_from(files.extent_size).unwrap_or(u32::MAX),
                    file_size,
                })?;
        let file_data_end =
            files
                .offset
                .checked_add(files.content_size)
                .ok_or(SdatError::InvalidBlockExtent {
                    kind: SdatBlockKind::Files,
                    offset: u32::try_from(files.offset).unwrap_or(u32::MAX),
                    size: u32::try_from(files.extent_size).unwrap_or(u32::MAX),
                    file_size,
                })?;

        let mut entries = Vec::new();
        entries
            .try_reserve_exact(fat_count_usize)
            .map_err(|_| SdatError::AllocationFailed {
                count: fat_count_usize,
            })?;

        let table_offset = BLOCK_HEADER_SIZE + 4;
        for index in 0..fat_count_usize {
            let entry_offset = table_offset + index * FAT_ENTRY_SIZE;
            let offset_u32 = read_u32_le(file_allocation.bytes, entry_offset);
            let size_u32 = read_u32_le(file_allocation.bytes, entry_offset + 4);
            let offset = usize::try_from(offset_u32).unwrap_or(usize::MAX);
            let size = usize::try_from(size_u32).unwrap_or(usize::MAX);
            let end = offset.checked_add(size);

            if size > 0 && (offset < file_data_start || end.is_none_or(|end| end > file_data_end)) {
                return Err(SdatError::InvalidFileExtent {
                    index,
                    offset: offset_u32,
                    size: size_u32,
                    file_start: file_data_start,
                    file_end: file_data_end,
                });
            }
            entries.push(SdatFileEntry { offset, size });
        }

        Ok(Self {
            file_size,
            version,
            block_count,
            symbols,
            information,
            file_allocation,
            files,
            entries,
        })
    }

    /// Tamanho total declarado pelo cabeçalho SDAT.
    #[must_use]
    pub const fn file_size(&self) -> usize {
        self.file_size
    }

    /// Versão do formato.
    #[must_use]
    pub const fn version(&self) -> u16 {
        self.version
    }

    /// Quantidade de blocos declarada no cabeçalho.
    #[must_use]
    pub const fn block_count(&self) -> u16 {
        self.block_count
    }

    /// Bloco de nomes simbólicos, quando presente.
    #[must_use]
    pub const fn symbols(&self) -> Option<SdatBlock<'a>> {
        self.symbols
    }

    /// Bloco INFO.
    #[must_use]
    pub const fn information(&self) -> SdatBlock<'a> {
        self.information
    }

    /// Bloco FAT.
    #[must_use]
    pub const fn file_allocation(&self) -> SdatBlock<'a> {
        self.file_allocation
    }

    /// Bloco FILE.
    #[must_use]
    pub const fn files(&self) -> SdatBlock<'a> {
        self.files
    }

    /// Quantidade de entradas FAT.
    #[must_use]
    pub fn file_count(&self) -> usize {
        self.entries.len()
    }

    /// Retorna a entrada FAT pelo índice do recurso.
    #[must_use]
    pub fn entry(&self, index: usize) -> Option<SdatFileEntry> {
        self.entries.get(index).copied()
    }

    /// Retorna os bytes do recurso sem copiá-los.
    #[must_use]
    pub fn file(&self, index: usize) -> Option<&'a [u8]> {
        let entry = self.entries.get(index)?;
        if entry.size == 0 {
            return Some(&[]);
        }
        let end = entry.offset.checked_add(entry.size)?;
        self.files
            .bytes
            .get(entry.offset - self.files.offset..end - self.files.offset)
    }

    /// Interpreta e indexa as oito tabelas INFO, sem copiar seus registros.
    pub fn parse_info(
        &self,
    ) -> Result<crate::SdatInfo<'a>, crate::SdatMetadataError> {
        crate::SdatInfo::parse(self.information)
    }

    /// Interpreta as listas de nomes SYMB, quando o bloco opcional existe.
    pub fn parse_symbols(
        &self,
    ) -> Result<Option<crate::SdatSymbols<'a>>, crate::SdatMetadataError> {
        self.symbols
            .map(crate::SdatSymbols::parse)
            .transpose()
    }

    /// Identifica a assinatura do recurso, sem interpretar seu conteúdo.
    #[must_use]
    pub fn resource_kind(&self, index: usize) -> Option<SdatResourceKind> {
        let bytes = self.file(index)?;
        if bytes.len() < 4 {
            return None;
        }
        Some(SdatResourceKind::from_signature([
            bytes[0], bytes[1], bytes[2], bytes[3],
        ]))
    }
}

fn parse_block<'a>(
    input: &'a [u8],
    file_size: usize,
    kind: SdatBlockKind,
    offset_u32: u32,
    extent_u32: u32,
) -> Result<SdatBlock<'a>, SdatError> {
    if offset_u32 == 0 || extent_u32 == 0 {
        return Err(SdatError::MissingBlock(kind));
    }

    let offset = usize::try_from(offset_u32).unwrap_or(usize::MAX);
    let extent_size = usize::try_from(extent_u32).unwrap_or(usize::MAX);
    let end = offset.checked_add(extent_size);
    if offset < SDAT_HEADER_SIZE || end.is_none_or(|end| end > file_size) {
        return Err(SdatError::InvalidBlockExtent {
            kind,
            offset: offset_u32,
            size: extent_u32,
            file_size,
        });
    }
    if extent_size < BLOCK_HEADER_SIZE {
        return Err(SdatError::InvalidBlockSize {
            kind,
            declared: extent_u32,
            minimum: kind.minimum_size(),
            available: extent_size,
        });
    }

    let bytes = &input[offset..end.expect("validated SDAT block extent")];
    let found = [bytes[0], bytes[1], bytes[2], bytes[3]];
    if found != kind.signature() {
        return Err(SdatError::InvalidBlockSignature { kind, found });
    }

    let content_size_u32 = read_u32_le(bytes, 4);
    let content_size = usize::try_from(content_size_u32).unwrap_or(usize::MAX);
    if content_size < kind.minimum_size() || content_size > extent_size {
        return Err(SdatError::InvalidBlockSize {
            kind,
            declared: content_size_u32,
            minimum: kind.minimum_size(),
            available: extent_size,
        });
    }

    Ok(SdatBlock {
        kind,
        offset,
        extent_size,
        content_size,
        bytes,
    })
}

fn validate_block_order(
    symbols: Option<SdatBlock<'_>>,
    information: SdatBlock<'_>,
    file_allocation: SdatBlock<'_>,
    files: SdatBlock<'_>,
) -> Result<(), SdatError> {
    let mut blocks = Vec::with_capacity(4);
    if let Some(block) = symbols {
        blocks.push(block);
    }
    blocks.push(information);
    blocks.push(file_allocation);
    blocks.push(files);
    blocks.sort_by_key(|block| block.offset);

    for pair in blocks.windows(2) {
        let previous_end = pair[0].offset + pair[0].extent_size;
        if previous_end > pair[1].offset {
            return Err(SdatError::OverlappingBlocks {
                first: pair[0].kind,
                second: pair[1].kind,
            });
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn put_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn put_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn make_sdat(with_symbols: bool) -> Vec<u8> {
        let symbol_size = if with_symbols { 0x40 } else { 0 };
        let symbol_offset = if with_symbols { SDAT_HEADER_SIZE } else { 0 };
        let info_offset = SDAT_HEADER_SIZE + symbol_size;
        let info_size = 0x40;
        let fat_offset = info_offset + info_size;
        let fat_size = FAT_HEADER_SIZE + 2 * FAT_ENTRY_SIZE;
        let files_offset = fat_offset + fat_size;
        let resource_size = 8;
        let files_size = FAT_HEADER_SIZE + resource_size * 2;
        let total_size = files_offset + files_size;
        let mut bytes = vec![0; total_size];

        bytes[..4].copy_from_slice(b"SDAT");
        put_u16(&mut bytes, 4, 0xFEFF);
        put_u16(&mut bytes, 6, 0x0100);
        put_u32(&mut bytes, 8, u32::try_from(total_size).unwrap());
        put_u16(&mut bytes, 0x0C, SDAT_HEADER_SIZE as u16);
        put_u16(&mut bytes, 0x0E, if with_symbols { 4 } else { 3 });

        if with_symbols {
            put_u32(&mut bytes, 0x10, symbol_offset as u32);
            put_u32(&mut bytes, 0x14, symbol_size as u32);
            bytes[symbol_offset..symbol_offset + 4].copy_from_slice(b"SYMB");
            put_u32(&mut bytes, symbol_offset + 4, symbol_size as u32);
        }

        put_u32(&mut bytes, 0x18, info_offset as u32);
        put_u32(&mut bytes, 0x1C, info_size as u32);
        bytes[info_offset..info_offset + 4].copy_from_slice(b"INFO");
        put_u32(&mut bytes, info_offset + 4, info_size as u32);

        put_u32(&mut bytes, 0x20, fat_offset as u32);
        put_u32(&mut bytes, 0x24, fat_size as u32);
        bytes[fat_offset..fat_offset + 4].copy_from_slice(b"FAT ");
        put_u32(&mut bytes, fat_offset + 4, fat_size as u32);
        put_u32(&mut bytes, fat_offset + 8, 2);

        put_u32(&mut bytes, 0x28, files_offset as u32);
        put_u32(&mut bytes, 0x2C, files_size as u32);
        bytes[files_offset..files_offset + 4].copy_from_slice(b"FILE");
        put_u32(&mut bytes, files_offset + 4, files_size as u32);
        put_u32(&mut bytes, files_offset + 8, 2);

        let first_file = files_offset + FAT_HEADER_SIZE;
        let second_file = first_file + resource_size;
        let first_fat = fat_offset + FAT_HEADER_SIZE;
        put_u32(&mut bytes, first_fat, first_file as u32);
        put_u32(&mut bytes, first_fat + 4, resource_size as u32);
        put_u32(&mut bytes, first_fat + FAT_ENTRY_SIZE, second_file as u32);
        put_u32(
            &mut bytes,
            first_fat + FAT_ENTRY_SIZE + 4,
            resource_size as u32,
        );
        bytes[first_file..first_file + 4].copy_from_slice(b"SSEQ");
        bytes[first_file + 4..first_file + resource_size].copy_from_slice(b"DATA");
        bytes[second_file..second_file + 4].copy_from_slice(b"SBNK");
        bytes[second_file + 4..second_file + resource_size].copy_from_slice(b"DATA");

        bytes
    }

    #[test]
    fn parses_four_block_archive_and_indexes_resources() {
        let bytes = make_sdat(true);
        let archive = SdatArchive::parse(&bytes).unwrap();

        assert_eq!(archive.file_size(), bytes.len());
        assert_eq!(archive.version(), 0x0100);
        assert_eq!(archive.block_count(), 4);
        assert_eq!(archive.symbols().unwrap().kind(), SdatBlockKind::Symbols);
        assert_eq!(archive.file_count(), 2);
        assert_eq!(archive.file(0).unwrap(), b"SSEQDATA");
        assert_eq!(archive.file(1).unwrap(), b"SBNKDATA");
        assert_eq!(archive.resource_kind(0), Some(SdatResourceKind::Sequence));
        assert_eq!(archive.resource_kind(1), Some(SdatResourceKind::Bank));
    }

    #[test]
    fn parses_three_block_archive_without_symbols() {
        let bytes = make_sdat(false);
        let archive = SdatArchive::parse(&bytes).unwrap();

        assert_eq!(archive.block_count(), 3);
        assert!(archive.symbols().is_none());
        assert_eq!(archive.file_count(), 2);
    }

    #[test]
    fn accepts_trailing_input_bytes_outside_declared_file() {
        let mut bytes = make_sdat(false);
        bytes.extend_from_slice(b"trailing");
        let archive = SdatArchive::parse(&bytes).unwrap();
        assert_eq!(archive.file_size(), bytes.len() - 8);
    }

    #[test]
    fn rejects_short_header() {
        assert!(matches!(
            SdatArchive::parse(b"SDAT"),
            Err(SdatError::TooShort {
                actual: 4,
                required: SDAT_HEADER_SIZE
            })
        ));
    }

    #[test]
    fn rejects_wrong_signature_and_endian() {
        let mut bytes = make_sdat(false);
        bytes[..4].copy_from_slice(b"NOPE");
        assert!(matches!(
            SdatArchive::parse(&bytes),
            Err(SdatError::InvalidMagic)
        ));

        let mut bytes = make_sdat(false);
        bytes[4] = 0;
        assert!(matches!(
            SdatArchive::parse(&bytes),
            Err(SdatError::InvalidByteOrder(_))
        ));
    }

    #[test]
    fn rejects_inconsistent_symbol_presence() {
        let mut bytes = make_sdat(false);
        put_u32(&mut bytes, 0x10, SDAT_HEADER_SIZE as u32);
        assert!(matches!(
            SdatArchive::parse(&bytes),
            Err(SdatError::InvalidSymbolBlockPresence { .. })
        ));
    }

    #[test]
    fn rejects_missing_required_block() {
        let mut bytes = make_sdat(false);
        put_u32(&mut bytes, 0x20, 0);
        put_u32(&mut bytes, 0x24, 0);
        assert!(matches!(
            SdatArchive::parse(&bytes),
            Err(SdatError::MissingBlock(SdatBlockKind::FileAllocation))
        ));
    }

    #[test]
    fn rejects_overlapping_blocks() {
        let mut bytes = make_sdat(false);
        let info_size = read_u32_le(&bytes, 0x1C);
        put_u32(&mut bytes, 0x1C, info_size + 4);
        assert!(matches!(
            SdatArchive::parse(&bytes),
            Err(SdatError::OverlappingBlocks { .. })
        ));
    }

    #[test]
    fn rejects_fat_count_that_does_not_fit() {
        let mut bytes = make_sdat(false);
        let fat_offset = read_u32_le(&bytes, 0x20) as usize;
        put_u32(&mut bytes, fat_offset + 8, u32::MAX);
        assert!(matches!(
            SdatArchive::parse(&bytes),
            Err(SdatError::TooManyFiles { .. })
        ));
    }

    #[test]
    fn rejects_file_count_mismatch() {
        let mut bytes = make_sdat(false);
        let file_offset = read_u32_le(&bytes, 0x28) as usize;
        put_u32(&mut bytes, file_offset + 8, 1);
        assert!(matches!(
            SdatArchive::parse(&bytes),
            Err(SdatError::FileCountMismatch {
                fat_count: 2,
                file_count: 1
            })
        ));
    }

    #[test]
    fn rejects_fat_entry_outside_file_data() {
        let mut bytes = make_sdat(false);
        let fat_offset = read_u32_le(&bytes, 0x20) as usize;
        put_u32(&mut bytes, fat_offset + FAT_HEADER_SIZE, 0xFFFFFFF0);
        assert!(matches!(
            SdatArchive::parse(&bytes),
            Err(SdatError::InvalidFileExtent { index: 0, .. })
        ));
    }

    #[test]
    fn empty_fat_entry_is_preserved() {
        let mut bytes = make_sdat(false);
        let fat_offset = read_u32_le(&bytes, 0x20) as usize;
        put_u32(&mut bytes, fat_offset + FAT_HEADER_SIZE, 0);
        put_u32(&mut bytes, fat_offset + FAT_HEADER_SIZE + 4, 0);
        let archive = SdatArchive::parse(&bytes).unwrap();
        assert!(archive.entry(0).unwrap().is_empty());
        assert_eq!(archive.file(0), Some(&[][..]));
    }

    #[test]
    fn identifies_unrecognized_internal_resource() {
        let mut bytes = make_sdat(false);
        let file_offset = read_u32_le(&bytes, 0x28) as usize + FAT_HEADER_SIZE;
        bytes[file_offset..file_offset + 4].copy_from_slice(b"????");
        let archive = SdatArchive::parse(&bytes).unwrap();
        assert_eq!(
            archive.resource_kind(0),
            Some(SdatResourceKind::Unknown(*b"????"))
        );
    }
}
