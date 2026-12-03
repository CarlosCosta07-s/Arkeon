//! Leitor zero-copy de arquivos SWAR (Nintendo DS).
//!
//! A tabela de offsets é interpretada em relação ao início do arquivo SWAR.
//! Cada entrada delimita um registro SWAVINFO e seus dados dentro da seção DATA.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::{NitroResourceError, NitroResourceFile, SwavError, SwavSample};

const SWAR_SIGNATURE: [u8; 4] = *b"SWAR";
const DATA_SIGNATURE: [u8; 4] = *b"DATA";
const SWAR_VERSION: u16 = 0x0100;
const SWAR_HEADER_SIZE: usize = 0x10;
const DATA_RESERVED_SIZE: usize = 0x20;
const DATA_FIXED_PAYLOAD_SIZE: usize = DATA_RESERVED_SIZE + 4;
const OFFSET_ENTRY_SIZE: usize = 4;

/// Limite defensivo de amostras indexadas por um único SWAR.
pub const MAX_SWAR_SAMPLES: usize = 65_536;

/// Erro estrutural encontrado ao interpretar um arquivo SWAR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwarError {
    /// O contêiner Nitro não pôde ser interpretado.
    Nitro(NitroResourceError),
    /// A assinatura principal não corresponde a SWAR.
    WrongFileSignature([u8; 4]),
    /// A versão SWAR não é a versão 1.0 esperada.
    UnsupportedVersion(u16),
    /// O cabeçalho principal não possui 16 bytes.
    InvalidHeaderSize(u16),
    /// SWAR deve declarar exatamente um bloco DATA.
    InvalidBlockCount(u16),
    /// O arquivo não contém um bloco DATA.
    MissingDataBlock,
    /// A assinatura do bloco único não é DATA.
    WrongDataSignature([u8; 4]),
    /// O payload DATA não contém os campos fixos e a contagem de amostras.
    TruncatedDataHeader {
        /// Bytes de payload disponíveis.
        available: usize,
        /// Bytes mínimos necessários.
        required: usize,
    },
    /// A quantidade declarada excede o limite defensivo.
    TooManySamples {
        /// Quantidade declarada no arquivo.
        declared: u32,
        /// Limite permitido.
        maximum: usize,
    },
    /// A tabela não contém todos os offsets declarados.
    TruncatedOffsetTable {
        /// Quantidade de offsets declarada.
        declared: u32,
        /// Quantidade máxima que cabe no payload.
        available: usize,
    },
    /// Um offset não aponta para a região de amostras dentro de DATA.
    InvalidSampleOffset {
        /// Índice da entrada.
        index: usize,
        /// Offset absoluto declarado no SWAR.
        offset: u32,
        /// Primeiro offset permitido, após a tabela.
        minimum: usize,
        /// Primeiro byte após a seção DATA.
        section_end: usize,
    },
    /// Os offsets não estão em ordem estritamente crescente.
    NonIncreasingSampleOffsets {
        /// Índice da entrada atual.
        index: usize,
        /// Offset da entrada anterior.
        previous: u32,
        /// Offset da entrada atual.
        current: u32,
    },
    /// Os bytes delimitados para uma amostra não formam um SWAVINFO válido.
    InvalidSample {
        /// Índice da entrada.
        index: usize,
        /// Erro do parser SWAVINFO.
        source: SwavError,
    },
    /// Não foi possível reservar memória para indexar as amostras.
    AllocationFailed {
        /// Quantidade solicitada.
        count: usize,
    },
}

impl Display for SwarError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nitro(error) => write!(formatter, "contêiner Nitro inválido: {error}"),
            Self::WrongFileSignature(signature) => write!(
                formatter,
                "assinatura SWAR inválida: {}",
                String::from_utf8_lossy(signature)
            ),
            Self::UnsupportedVersion(version) => {
                write!(formatter, "versão SWAR não suportada: {version:#06x}")
            }
            Self::InvalidHeaderSize(size) => {
                write!(
                    formatter,
                    "cabeçalho SWAR deve ter 0x10 bytes, recebeu {size:#x}"
                )
            }
            Self::InvalidBlockCount(count) => {
                write!(formatter, "SWAR deve conter um bloco DATA, recebeu {count}")
            }
            Self::MissingDataBlock => formatter.write_str("bloco DATA ausente no arquivo SWAR"),
            Self::WrongDataSignature(signature) => write!(
                formatter,
                "assinatura do bloco SWAR inválida: {}",
                String::from_utf8_lossy(signature)
            ),
            Self::TruncatedDataHeader {
                available,
                required,
            } => write!(
                formatter,
                "cabeçalho DATA de SWAR truncado: {available} bytes disponíveis, {required} necessários"
            ),
            Self::TooManySamples { declared, maximum } => write!(
                formatter,
                "SWAR declara {declared} amostras; limite de segurança é {maximum}"
            ),
            Self::TruncatedOffsetTable {
                declared,
                available,
            } => write!(
                formatter,
                "tabela SWAR declara {declared} offsets, mas só cabem {available} entradas"
            ),
            Self::InvalidSampleOffset {
                index,
                offset,
                minimum,
                section_end,
            } => write!(
                formatter,
                "offset SWAR #{index} inválido: {offset:#x}; a região de amostras é [{minimum:#x}, {section_end:#x})"
            ),
            Self::NonIncreasingSampleOffsets {
                index,
                previous,
                current,
            } => write!(
                formatter,
                "offsets SWAR fora de ordem na entrada {index}: {current:#x} não sucede {previous:#x}"
            ),
            Self::InvalidSample { index, source } => {
                write!(formatter, "amostra SWAR #{index} inválida: {source}")
            }
            Self::AllocationFailed { count } => {
                write!(formatter, "não foi possível indexar {count} amostras SWAR")
            }
        }
    }
}

impl Error for SwarError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Nitro(error) => Some(error),
            Self::InvalidSample { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<NitroResourceError> for SwarError {
    fn from(error: NitroResourceError) -> Self {
        Self::Nitro(error)
    }
}

/// Uma amostra SWAV extraída logicamente, sem copiar seus bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SwarSampleEntry<'a> {
    offset: usize,
    sample: SwavSample<'a>,
}

impl<'a> SwarSampleEntry<'a> {
    /// Offset absoluto da entrada no arquivo SWAR.
    #[must_use]
    pub const fn offset(self) -> usize {
        self.offset
    }

    /// Metadados e dados codificados da amostra.
    #[must_use]
    pub const fn sample(self) -> SwavSample<'a> {
        self.sample
    }
}

/// Arquivo SWAR validado com índice zero-copy das amostras SWAV.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwarArchive<'a> {
    file_size: usize,
    samples: Vec<SwarSampleEntry<'a>>,
}

impl<'a> SwarArchive<'a> {
    /// Valida o contêiner SWAR e indexa seus registros SWAVINFO.
    ///
    /// Os offsets da tabela são absolutos em relação ao byte zero do SWAR.
    /// Cada registro é limitado pelo offset seguinte; o último termina no fim
    /// da seção DATA. Assim, uma amostra truncada não pode consumir a próxima.
    pub fn parse(input: &'a [u8]) -> Result<Self, SwarError> {
        if input.len() >= SWAR_HEADER_SIZE
            && input[..4] == SWAR_SIGNATURE
            && input[4..6] == [0xFF, 0xFE]
        {
            let declared_blocks = read_u16_le(input, 0x0E);
            if declared_blocks != 1 {
                return Err(SwarError::InvalidBlockCount(declared_blocks));
            }
        }

        let resource = NitroResourceFile::parse(input)?;
        let signature = resource.signature();
        if signature != SWAR_SIGNATURE {
            return Err(SwarError::WrongFileSignature(signature));
        }
        if resource.version() != SWAR_VERSION {
            return Err(SwarError::UnsupportedVersion(resource.version()));
        }
        if resource.header_size() != SWAR_HEADER_SIZE {
            return Err(SwarError::InvalidHeaderSize(
                u16::try_from(resource.header_size()).unwrap_or(u16::MAX),
            ));
        }
        if resource.sections().len() != 1 {
            return Err(SwarError::InvalidBlockCount(
                u16::try_from(resource.sections().len()).unwrap_or(u16::MAX),
            ));
        }

        let section = resource
            .sections()
            .first()
            .ok_or(SwarError::MissingDataBlock)?;
        if section.signature() != DATA_SIGNATURE {
            return Err(SwarError::WrongDataSignature(section.signature()));
        }

        let payload = section.payload();
        if payload.len() < DATA_FIXED_PAYLOAD_SIZE {
            return Err(SwarError::TruncatedDataHeader {
                available: payload.len(),
                required: DATA_FIXED_PAYLOAD_SIZE,
            });
        }

        // Os 0x20 bytes iniciais são reservados pelo formato. A contagem
        // ocupa os quatro bytes seguintes; a tabela começa logo depois.
        let declared_count = read_u32_le(payload, DATA_RESERVED_SIZE);
        let count = usize::try_from(declared_count).map_err(|_| SwarError::TooManySamples {
            declared: declared_count,
            maximum: MAX_SWAR_SAMPLES,
        })?;
        if count > MAX_SWAR_SAMPLES {
            return Err(SwarError::TooManySamples {
                declared: declared_count,
                maximum: MAX_SWAR_SAMPLES,
            });
        }

        let table_bytes =
            count
                .checked_mul(OFFSET_ENTRY_SIZE)
                .ok_or(SwarError::TruncatedOffsetTable {
                    declared: declared_count,
                    available: payload.len().saturating_sub(DATA_FIXED_PAYLOAD_SIZE)
                        / OFFSET_ENTRY_SIZE,
                })?;
        let table_end = DATA_FIXED_PAYLOAD_SIZE.checked_add(table_bytes).ok_or(
            SwarError::TruncatedOffsetTable {
                declared: declared_count,
                available: payload.len().saturating_sub(DATA_FIXED_PAYLOAD_SIZE)
                    / OFFSET_ENTRY_SIZE,
            },
        )?;
        if table_end > payload.len() {
            return Err(SwarError::TruncatedOffsetTable {
                declared: declared_count,
                available: payload.len().saturating_sub(DATA_FIXED_PAYLOAD_SIZE)
                    / OFFSET_ENTRY_SIZE,
            });
        }

        let section_start = section.offset();
        let section_end = section_start + section.size();
        let minimum_sample_offset = section_start + 8 + table_end;

        let mut offsets = Vec::new();
        offsets
            .try_reserve_exact(count)
            .map_err(|_| SwarError::AllocationFailed { count })?;

        for index in 0..count {
            let table_offset = DATA_FIXED_PAYLOAD_SIZE + index * OFFSET_ENTRY_SIZE;
            let offset = read_u32_le(payload, table_offset);
            let absolute = offset as usize;
            if absolute < minimum_sample_offset || absolute >= section_end {
                return Err(SwarError::InvalidSampleOffset {
                    index,
                    offset,
                    minimum: minimum_sample_offset,
                    section_end,
                });
            }
            if let Some(previous) = offsets.last().copied() {
                if absolute <= previous {
                    return Err(SwarError::NonIncreasingSampleOffsets {
                        index,
                        previous: u32::try_from(previous).unwrap_or(u32::MAX),
                        current: offset,
                    });
                }
            }
            offsets.push(absolute);
        }

        let mut samples = Vec::new();
        samples
            .try_reserve_exact(count)
            .map_err(|_| SwarError::AllocationFailed { count })?;

        for (index, offset) in offsets.iter().copied().enumerate() {
            let end = offsets.get(index + 1).copied().unwrap_or(section_end);
            let bytes = input
                .get(offset..end)
                .ok_or(SwarError::InvalidSampleOffset {
                    index,
                    offset: u32::try_from(offset).unwrap_or(u32::MAX),
                    minimum: minimum_sample_offset,
                    section_end,
                })?;
            let sample = SwavSample::parse(bytes)
                .map_err(|source| SwarError::InvalidSample { index, source })?;
            samples.push(SwarSampleEntry { offset, sample });
        }

        Ok(Self {
            file_size: resource.file_size(),
            samples,
        })
    }

    /// Tamanho declarado pelo cabeçalho Nitro.
    #[must_use]
    pub const fn file_size(&self) -> usize {
        self.file_size
    }

    /// Quantidade de amostras indexadas.
    #[must_use]
    pub fn sample_count(&self) -> usize {
        self.samples.len()
    }

    /// Retorna a entrada SWAV pelo índice declarado no arquivo.
    #[must_use]
    pub fn entry(&self, index: usize) -> Option<SwarSampleEntry<'a>> {
        self.samples.get(index).copied()
    }

    /// Retorna somente os metadados e os bytes codificados da amostra.
    #[must_use]
    pub fn sample(&self, index: usize) -> Option<SwavSample<'a>> {
        self.entry(index).map(SwarSampleEntry::sample)
    }

    /// Entradas em sua ordem original na tabela SWAR.
    #[must_use]
    pub fn samples(&self) -> &[SwarSampleEntry<'a>] {
        &self.samples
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
    use crate::SwavEncoding;

    fn put_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn put_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn sample_info(data: &[u8]) -> Vec<u8> {
        let mut bytes = vec![0; 12 + data.len()];
        bytes[0] = SwavEncoding::Pcm8.raw_value();
        bytes[1] = 0;
        put_u16(&mut bytes, 2, 22_050);
        put_u16(&mut bytes, 4, 760);
        put_u32(&mut bytes, 8, u32::try_from(data.len() / 4).unwrap());
        bytes[12..].copy_from_slice(data);
        bytes
    }

    fn make_swar(samples: &[Vec<u8>]) -> Vec<u8> {
        let count = samples.len();
        let sample_start = 0x10 + 8 + DATA_FIXED_PAYLOAD_SIZE + count * OFFSET_ENTRY_SIZE;
        let data_size = 8
            + DATA_FIXED_PAYLOAD_SIZE
            + count * OFFSET_ENTRY_SIZE
            + samples.iter().map(Vec::len).sum::<usize>();
        let file_size = 0x10 + data_size;
        let mut bytes = vec![0; file_size];

        bytes[..4].copy_from_slice(b"SWAR");
        put_u16(&mut bytes, 4, 0xFEFF);
        put_u16(&mut bytes, 6, SWAR_VERSION);
        put_u32(&mut bytes, 8, u32::try_from(file_size).unwrap());
        put_u16(&mut bytes, 0x0C, SWAR_HEADER_SIZE as u16);
        put_u16(&mut bytes, 0x0E, 1);

        bytes[0x10..0x14].copy_from_slice(b"DATA");
        put_u32(&mut bytes, 0x14, u32::try_from(data_size).unwrap());
        let count_offset = 0x10 + 8 + DATA_RESERVED_SIZE;
        put_u32(&mut bytes, count_offset, u32::try_from(count).unwrap());

        let mut cursor = sample_start;
        for (index, sample) in samples.iter().enumerate() {
            put_u32(
                &mut bytes,
                count_offset + 4 + index * OFFSET_ENTRY_SIZE,
                u32::try_from(cursor).unwrap(),
            );
            bytes[cursor..cursor + sample.len()].copy_from_slice(sample);
            cursor += sample.len();
        }
        bytes
    }

    #[test]
    fn parses_samples_from_absolute_file_offsets_without_copying() {
        let first = sample_info(&[0x80, 0xFF, 0x00, 0x7F]);
        let second = sample_info(&[0x11, 0x22, 0x33, 0x44]);
        let bytes = make_swar(&[first, second]);
        let archive = SwarArchive::parse(&bytes).unwrap();

        assert_eq!(archive.file_size(), bytes.len());
        assert_eq!(archive.sample_count(), 2);
        assert_eq!(archive.entry(0).unwrap().offset(), 0x44);
        assert_eq!(archive.sample(0).unwrap().data(), &[0x80, 0xFF, 0x00, 0x7F]);
        assert_eq!(archive.sample(1).unwrap().data(), &[0x11, 0x22, 0x33, 0x44]);
        assert!(std::ptr::eq(
            archive.sample(0).unwrap().data().as_ptr(),
            bytes[0x44 + 12..].as_ptr()
        ));
    }

    #[test]
    fn supports_an_empty_archive() {
        let bytes = make_swar(&[]);
        let archive = SwarArchive::parse(&bytes).unwrap();
        assert_eq!(archive.sample_count(), 0);
        assert!(archive.entry(0).is_none());
    }

    #[test]
    fn preserves_sample_padding_up_to_the_next_offset() {
        let mut first = sample_info(&[1, 2, 3, 4]);
        first.extend_from_slice(&[0xAA, 0xBB]);
        let second = sample_info(&[5, 6, 7, 8]);
        let bytes = make_swar(&[first, second]);
        let archive = SwarArchive::parse(&bytes).unwrap();
        assert_eq!(archive.sample(0).unwrap().padding(), &[0xAA, 0xBB]);
    }

    #[test]
    fn rejects_bad_signature_version_and_header_layout() {
        let mut bytes = make_swar(&[]);
        bytes[..4].copy_from_slice(b"NOPE");
        assert!(matches!(
            SwarArchive::parse(&bytes),
            Err(SwarError::WrongFileSignature(_))
        ));

        let mut bytes = make_swar(&[]);
        put_u16(&mut bytes, 6, 0x0200);
        assert!(matches!(
            SwarArchive::parse(&bytes),
            Err(SwarError::UnsupportedVersion(0x0200))
        ));

        let mut bytes = make_swar(&[]);
        bytes.splice(0x10..0x10, [0; 8]);
        let shifted_file_size = u32::try_from(bytes.len()).unwrap();
        put_u32(&mut bytes, 8, shifted_file_size);
        put_u16(&mut bytes, 0x0C, 0x18);
        assert!(matches!(
            SwarArchive::parse(&bytes),
            Err(SwarError::InvalidHeaderSize(0x18))
        ));
    }

    #[test]
    fn rejects_missing_or_multiple_data_blocks() {
        let mut bytes = make_swar(&[]);
        bytes[0x10..0x14].copy_from_slice(b"JUNK");
        assert!(matches!(
            SwarArchive::parse(&bytes),
            Err(SwarError::WrongDataSignature(_))
        ));

        let mut bytes = make_swar(&[]);
        put_u16(&mut bytes, 0x0E, 2);
        assert!(matches!(
            SwarArchive::parse(&bytes),
            Err(SwarError::InvalidBlockCount(2))
        ));
    }

    #[test]
    fn rejects_a_truncated_count_or_offset_table() {
        let mut bytes = make_swar(&[sample_info(&[1, 2, 3, 4])]);
        bytes.truncate(0x10 + 8 + DATA_FIXED_PAYLOAD_SIZE + OFFSET_ENTRY_SIZE - 1);
        let truncated_file_size = u32::try_from(bytes.len()).unwrap();
        let truncated_section_size = u32::try_from(bytes.len() - 0x10).unwrap();
        put_u32(&mut bytes, 8, truncated_file_size);
        put_u32(&mut bytes, 0x14, truncated_section_size);
        assert!(matches!(
            SwarArchive::parse(&bytes),
            Err(SwarError::TruncatedOffsetTable { .. })
        ));
    }

    #[test]
    fn rejects_offsets_that_point_inside_the_header_or_outside_data() {
        let sample = sample_info(&[1, 2, 3, 4]);
        let mut bytes = make_swar(&[sample]);

        put_u32(&mut bytes, 0x10 + 8 + DATA_FIXED_PAYLOAD_SIZE, 0x10);
        assert!(matches!(
            SwarArchive::parse(&bytes),
            Err(SwarError::InvalidSampleOffset { .. })
        ));

        let mut bytes = make_swar(&[sample_info(&[1, 2, 3, 4])]);
        let section_end = bytes.len();
        put_u32(
            &mut bytes,
            0x10 + 8 + DATA_FIXED_PAYLOAD_SIZE,
            u32::try_from(section_end).unwrap(),
        );
        assert!(matches!(
            SwarArchive::parse(&bytes),
            Err(SwarError::InvalidSampleOffset { .. })
        ));
    }

    #[test]
    fn rejects_duplicate_or_descending_offsets() {
        let samples = [sample_info(&[1, 2, 3, 4]), sample_info(&[5, 6, 7, 8])];
        let mut bytes = make_swar(&samples);
        let first_offset = 0x10 + 8 + DATA_FIXED_PAYLOAD_SIZE;
        let second_offset = first_offset + OFFSET_ENTRY_SIZE;
        let first = read_u32_le(&bytes, first_offset);
        put_u32(&mut bytes, second_offset, first);
        assert!(matches!(
            SwarArchive::parse(&bytes),
            Err(SwarError::NonIncreasingSampleOffsets { .. })
        ));
    }

    #[test]
    fn bounds_each_sample_by_the_following_offset() {
        let first = sample_info(&[1, 2, 3, 4]);
        let second = sample_info(&[5, 6, 7, 8]);
        let mut bytes = make_swar(&[first, second]);
        let table = 0x10 + 8 + DATA_FIXED_PAYLOAD_SIZE;
        let second_offset = read_u32_le(&bytes, table + OFFSET_ENTRY_SIZE);
        // Make the first sample claim more data than fits before the next one.
        put_u32(
            &mut bytes,
            0x10 + 8 + DATA_FIXED_PAYLOAD_SIZE,
            second_offset - 1,
        );
        assert!(matches!(
            SwarArchive::parse(&bytes),
            Err(SwarError::InvalidSample { index: 0, .. })
        ));
    }

    #[test]
    fn rejects_a_sample_with_truncated_info_or_encoded_data() {
        let mut bytes = make_swar(&[vec![0; 11]]);
        assert!(matches!(
            SwarArchive::parse(&bytes),
            Err(SwarError::InvalidSample {
                index: 0,
                source: SwavError::TruncatedSampleInfo { .. }
            })
        ));

        let mut truncated = sample_info(&[1, 2, 3, 4]);
        truncated.truncate(14);
        let bytes = make_swar(&[truncated]);
        assert!(matches!(
            SwarArchive::parse(&bytes),
            Err(SwarError::InvalidSample {
                index: 0,
                source: SwavError::TruncatedSampleData { .. }
            })
        ));
    }

    #[test]
    fn rejects_sample_counts_above_the_defensive_limit() {
        let mut bytes = make_swar(&[]);
        put_u32(
            &mut bytes,
            0x10 + 8 + DATA_RESERVED_SIZE,
            u32::try_from(MAX_SWAR_SAMPLES + 1).unwrap(),
        );
        assert!(matches!(
            SwarArchive::parse(&bytes),
            Err(SwarError::TooManySamples { .. })
        ));
    }
}
