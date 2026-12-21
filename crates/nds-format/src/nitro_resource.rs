//! Leitor genérico de contêineres Nitro de recursos.
//!
//! Indexa o cabeçalho comum e as seções sem copiar seus payloads.
//! Não decodifica pixels, células, animações ou paletas: cada formato específico
//! deve ganhar um parser próprio depois que seu contrato de seção for validado.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

const HEADER_SIZE: usize = 16;
const SECTION_HEADER_SIZE: usize = 8;
const MAX_SECTION_COUNT: usize = 64;

/// Tipo lógico identificado pela assinatura invertida de um recurso Nitro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NitroResourceKind {
    /// NCGR: dados de caracteres/gráficos em tiles (RGCN).
    CharacterGraphic,
    /// NSCR: mapa de tiles (RCSN).
    Screen,
    /// NCER: arranjo de células/OAM (RECN).
    Cell,
    /// NANR: animações (RNAN).
    Animation,
    /// NMCR: bancos de multicélulas (RCMN).
    MultiCell,
    /// NCLR: paletas (RLCN).
    Palette,
    /// Assinatura ainda não classificada pelo Arkeon.
    Unknown([u8; 4]),
}

impl NitroResourceKind {
    /// Assinatura de quatro bytes armazenada no arquivo.
    #[must_use]
    pub const fn signature(self) -> [u8; 4] {
        match self {
            Self::CharacterGraphic => *b"RGCN",
            Self::Screen => *b"RCSN",
            Self::Cell => *b"RECN",
            Self::Animation => *b"RNAN",
            Self::MultiCell => *b"RCMN",
            Self::Palette => *b"RLCN",
            Self::Unknown(signature) => signature,
        }
    }
}

impl Display for NitroResourceKind {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::CharacterGraphic => formatter.write_str("NCGR (gráficos/tile data)"),
            Self::Screen => formatter.write_str("NSCR (mapa de tiles)"),
            Self::Cell => formatter.write_str("NCER (células/OAM)"),
            Self::Animation => formatter.write_str("NANR (animações)"),
            Self::MultiCell => formatter.write_str("NMCR (multicélulas)"),
            Self::Palette => formatter.write_str("NCLR (paletas)"),
            Self::Unknown(signature) => write!(
                formatter,
                "desconhecido ({})",
                String::from_utf8_lossy(signature)
            ),
        }
    }
}

/// Erros ao validar um contêiner Nitro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NitroResourceError {
    /// O buffer não contém o cabeçalho mínimo.
    TooShort {
        /// Número real de bytes disponíveis.
        actual: usize,
        /// Número mínimo necessário.
        required: usize,
    },
    /// O marcador de byte order não é o marcador Nitro little-endian esperado.
    InvalidByteOrder([u8; 2]),
    /// O tamanho declarado do arquivo está fora dos bytes disponíveis.
    InvalidFileSize {
        /// Tamanho declarado no cabeçalho.
        declared: u32,
        /// Tamanho real do buffer.
        available: usize,
    },
    /// O cabeçalho é menor que o cabeçalho Nitro comum ou maior que o arquivo.
    InvalidHeaderSize {
        /// Tamanho declarado do cabeçalho.
        header_size: u16,
        /// Tamanho declarado do arquivo.
        file_size: u32,
    },
    /// O contador de seções excede o limite defensivo.
    TooManySections {
        /// Número de seções declarado.
        declared: u16,
        /// Número máximo aceito.
        maximum: usize,
    },
    /// Não há bytes suficientes para o cabeçalho de uma seção.
    TruncatedSectionHeader {
        /// Índice da seção.
        section_index: usize,
        /// Offset em que a seção deveria começar.
        offset: usize,
    },
    /// O tamanho declarado de uma seção é menor que seu cabeçalho.
    InvalidSectionSize {
        /// Índice da seção.
        section_index: usize,
        /// Assinatura da seção.
        signature: [u8; 4],
        /// Tamanho declarado pela seção.
        declared: u32,
    },
    /// Uma seção ultrapassa o tamanho declarado do contêiner.
    SectionOutOfBounds {
        /// Índice da seção.
        section_index: usize,
        /// Assinatura da seção.
        signature: [u8; 4],
        /// Offset inicial da seção.
        offset: usize,
        /// Tamanho declarado pela seção.
        size: usize,
        /// Tamanho total declarado do arquivo.
        file_size: usize,
    },
    /// Não foi possível reservar memória para o índice de seções.
    AllocationFailed {
        /// Quantidade de seções solicitada.
        count: usize,
    },
}

impl Display for NitroResourceError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort { actual, required } => write!(
                formatter,
                "recurso Nitro truncado: {actual} bytes disponíveis, {required} necessários"
            ),
            Self::InvalidByteOrder(marker) => write!(
                formatter,
                "marcador de byte order Nitro inválido: {:02X} {:02X}",
                marker[0], marker[1]
            ),
            Self::InvalidFileSize {
                declared,
                available,
            } => write!(
                formatter,
                "tamanho Nitro inválido: declarado {declared}, disponível {available}"
            ),
            Self::InvalidHeaderSize {
                header_size,
                file_size,
            } => write!(
                formatter,
                "tamanho de cabeçalho Nitro inválido: header {header_size}, arquivo {file_size}"
            ),
            Self::TooManySections { declared, maximum } => write!(
                formatter,
                "recurso Nitro declara {declared} seções; limite de segurança é {maximum}"
            ),
            Self::TruncatedSectionHeader {
                section_index,
                offset,
            } => write!(
                formatter,
                "cabeçalho da seção Nitro {section_index} truncado no offset {offset:#x}"
            ),
            Self::InvalidSectionSize {
                section_index,
                signature,
                declared,
            } => write!(
                formatter,
                "tamanho inválido na seção {section_index} ({:?}): {declared}",
                String::from_utf8_lossy(signature)
            ),
            Self::SectionOutOfBounds {
                section_index,
                signature,
                offset,
                size,
                file_size,
            } => write!(
                formatter,
                "seção Nitro {section_index} ({:?}) em {offset:#x} com {size} bytes ultrapassa o arquivo de {file_size} bytes",
                String::from_utf8_lossy(signature)
            ),
            Self::AllocationFailed { count } => {
                write!(
                    formatter,
                    "não foi possível reservar índice para {count} seções Nitro"
                )
            }
        }
    }
}

impl Error for NitroResourceError {}

/// Uma seção Nitro indexada sem cópia de seu payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NitroResourceSection<'a> {
    signature: [u8; 4],
    offset: usize,
    size: usize,
    payload: &'a [u8],
}

impl<'a> NitroResourceSection<'a> {
    /// Assinatura de quatro bytes armazenada no cabeçalho da seção.
    #[must_use]
    pub const fn signature(&self) -> [u8; 4] {
        self.signature
    }

    /// Offset da seção em relação ao início do contêiner.
    #[must_use]
    pub const fn offset(&self) -> usize {
        self.offset
    }

    /// Tamanho total da seção, incluindo seus oito bytes de cabeçalho.
    #[must_use]
    pub const fn size(&self) -> usize {
        self.size
    }

    /// Payload da seção, excluindo assinatura e campo de tamanho.
    #[must_use]
    pub fn payload(&self) -> &'a [u8] {
        self.payload
    }
}

/// Contêiner Nitro validado com índice zero-copy das seções.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NitroResourceFile<'a> {
    kind: NitroResourceKind,
    version: u16,
    file_size: usize,
    header_size: usize,
    sections: Vec<NitroResourceSection<'a>>,
    unclaimed_file_bytes: usize,
    input_padding_bytes: usize,
}

impl<'a> NitroResourceFile<'a> {
    /// Valida o cabeçalho Nitro comum e indexa cada seção.
    ///
    /// Os bytes devem estar em little-endian com marcador armazenado FF FE.
    /// Bytes após o tamanho declarado e bytes não associados a seções são
    /// contabilizados separadamente em vez de serem descartados silenciosamente.
    pub fn parse(input: &'a [u8]) -> Result<Self, NitroResourceError> {
        if input.len() < HEADER_SIZE {
            return Err(NitroResourceError::TooShort {
                actual: input.len(),
                required: HEADER_SIZE,
            });
        }

        let signature = [input[0], input[1], input[2], input[3]];
        if input[4..6] != [0xFF, 0xFE] {
            return Err(NitroResourceError::InvalidByteOrder([input[4], input[5]]));
        }

        let version = read_u16_le(input, 6);
        let declared_file_size = read_u32_le(input, 8);
        let file_size = usize::try_from(declared_file_size).map_err(|_| {
            NitroResourceError::InvalidFileSize {
                declared: declared_file_size,
                available: input.len(),
            }
        })?;
        if file_size < HEADER_SIZE || file_size > input.len() {
            return Err(NitroResourceError::InvalidFileSize {
                declared: declared_file_size,
                available: input.len(),
            });
        }

        let header_size = usize::from(read_u16_le(input, 0x0C));
        if header_size < HEADER_SIZE || header_size > file_size {
            return Err(NitroResourceError::InvalidHeaderSize {
                header_size: u16::try_from(header_size).unwrap_or(u16::MAX),
                file_size: declared_file_size,
            });
        }

        let section_count = usize::from(read_u16_le(input, 0x0E));
        if section_count > MAX_SECTION_COUNT {
            return Err(NitroResourceError::TooManySections {
                declared: u16::try_from(section_count).unwrap_or(u16::MAX),
                maximum: MAX_SECTION_COUNT,
            });
        }

        let mut sections = Vec::new();
        sections.try_reserve_exact(section_count).map_err(|_| {
            NitroResourceError::AllocationFailed {
                count: section_count,
            }
        })?;

        let mut cursor = header_size;
        for section_index in 0..section_count {
            if cursor
                .checked_add(SECTION_HEADER_SIZE)
                .is_none_or(|end| end > file_size)
            {
                return Err(NitroResourceError::TruncatedSectionHeader {
                    section_index,
                    offset: cursor,
                });
            }

            let section_signature = [
                input[cursor],
                input[cursor + 1],
                input[cursor + 2],
                input[cursor + 3],
            ];
            let section_size_u32 = read_u32_le(input, cursor + 4);
            let section_size = usize::try_from(section_size_u32).map_err(|_| {
                NitroResourceError::InvalidSectionSize {
                    section_index,
                    signature: section_signature,
                    declared: section_size_u32,
                }
            })?;

            if section_size < SECTION_HEADER_SIZE {
                return Err(NitroResourceError::InvalidSectionSize {
                    section_index,
                    signature: section_signature,
                    declared: section_size_u32,
                });
            }

            let section_end =
                cursor
                    .checked_add(section_size)
                    .ok_or(NitroResourceError::SectionOutOfBounds {
                        section_index,
                        signature: section_signature,
                        offset: cursor,
                        size: section_size,
                        file_size,
                    })?;
            if section_end > file_size {
                return Err(NitroResourceError::SectionOutOfBounds {
                    section_index,
                    signature: section_signature,
                    offset: cursor,
                    size: section_size,
                    file_size,
                });
            }

            sections.push(NitroResourceSection {
                signature: section_signature,
                offset: cursor,
                size: section_size,
                payload: &input[cursor + SECTION_HEADER_SIZE..section_end],
            });
            cursor = section_end;
        }

        Ok(Self {
            kind: resource_kind(signature),
            version,
            file_size,
            header_size,
            sections,
            unclaimed_file_bytes: file_size - cursor,
            input_padding_bytes: input.len() - file_size,
        })
    }

    /// Tipo lógico inferido pela assinatura armazenada.
    #[must_use]
    pub const fn kind(&self) -> NitroResourceKind {
        self.kind
    }

    /// Assinatura de quatro bytes armazenada no cabeçalho.
    #[must_use]
    pub const fn signature(&self) -> [u8; 4] {
        self.kind.signature()
    }

    /// Versão declarada no cabeçalho.
    #[must_use]
    pub const fn version(&self) -> u16 {
        self.version
    }

    /// Tamanho declarado do contêiner em bytes.
    #[must_use]
    pub const fn file_size(&self) -> usize {
        self.file_size
    }

    /// Tamanho declarado do cabeçalho em bytes.
    #[must_use]
    pub const fn header_size(&self) -> usize {
        self.header_size
    }

    /// Seções encontradas, na ordem original do arquivo.
    #[must_use]
    pub fn sections(&self) -> &[NitroResourceSection<'a>] {
        &self.sections
    }

    /// Bytes declarados no arquivo, mas não cobertos pelas seções.
    #[must_use]
    pub const fn unclaimed_file_bytes(&self) -> usize {
        self.unclaimed_file_bytes
    }

    /// Bytes após o tamanho declarado do contêiner.
    #[must_use]
    pub const fn input_padding_bytes(&self) -> usize {
        self.input_padding_bytes
    }
}

fn resource_kind(signature: [u8; 4]) -> NitroResourceKind {
    match &signature {
        b"RGCN" => NitroResourceKind::CharacterGraphic,
        b"RCSN" => NitroResourceKind::Screen,
        b"RECN" => NitroResourceKind::Cell,
        b"RNAN" => NitroResourceKind::Animation,
        b"RCMN" => NitroResourceKind::MultiCell,
        b"RLCN" => NitroResourceKind::Palette,
        _ => NitroResourceKind::Unknown(signature),
    }
}

fn read_u16_le(input: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([input[offset], input[offset + 1]])
}

fn read_u32_le(input: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        input[offset],
        input[offset + 1],
        input[offset + 2],
        input[offset + 3],
    ])
}

#[cfg(test)]
mod tests {
    use super::{NitroResourceError, NitroResourceFile, NitroResourceKind};

    fn write_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn synthetic_resource(signature: &[u8; 4], section_magic: &[u8; 4]) -> Vec<u8> {
        const HEADER_SIZE: usize = 16;
        const SECTION_SIZE: usize = 11;

        let file_size = HEADER_SIZE + SECTION_SIZE;
        let mut bytes = vec![0_u8; file_size];
        bytes[..4].copy_from_slice(signature);
        bytes[4..6].copy_from_slice(&[0xFF, 0xFE]);
        write_u16(&mut bytes, 6, 0x0100);
        write_u32(&mut bytes, 8, file_size as u32);
        write_u16(&mut bytes, 0x0C, HEADER_SIZE as u16);
        write_u16(&mut bytes, 0x0E, 1);
        bytes[HEADER_SIZE..HEADER_SIZE + 4].copy_from_slice(section_magic);
        write_u32(&mut bytes, HEADER_SIZE + 4, SECTION_SIZE as u32);
        bytes[HEADER_SIZE + 8..].copy_from_slice(b"ABC");
        bytes
    }

    #[test]
    fn parses_nitro_animation_container_and_section_zero_copy() {
        let bytes = synthetic_resource(b"RNAN", b"KNBA");
        let resource = NitroResourceFile::parse(&bytes).expect("contêiner RNAN válido");

        assert_eq!(resource.kind(), NitroResourceKind::Animation);
        assert_eq!(resource.signature(), *b"RNAN");
        assert_eq!(resource.version(), 0x0100);
        assert_eq!(resource.file_size(), bytes.len());
        assert_eq!(resource.header_size(), 16);
        assert_eq!(resource.sections().len(), 1);
        assert_eq!(resource.sections()[0].signature(), *b"KNBA");
        assert_eq!(resource.sections()[0].size(), 11);
        assert_eq!(resource.sections()[0].payload(), b"ABC");
        assert_eq!(resource.unclaimed_file_bytes(), 0);
        assert_eq!(resource.input_padding_bytes(), 0);
    }

    #[test]
    fn recognizes_the_four_observed_graphics_resource_signatures() {
        for (signature, expected) in [
            (b"RGCN", NitroResourceKind::CharacterGraphic),
            (b"RCSN", NitroResourceKind::Screen),
            (b"RECN", NitroResourceKind::Cell),
            (b"RNAN", NitroResourceKind::Animation),
            (b"RCMN", NitroResourceKind::MultiCell),
        ] {
            let bytes = synthetic_resource(signature, b"TEST");
            let parsed = NitroResourceFile::parse(&bytes).expect("assinatura Nitro válida");
            assert_eq!(parsed.kind(), expected);
        }
    }

    #[test]
    fn preserves_unclaimed_and_input_padding_lengths() {
        let mut bytes = synthetic_resource(b"RGCN", b"RAHC");
        write_u32(&mut bytes, 20, 9);
        bytes.extend_from_slice(&[0xCC, 0xDD]);

        let parsed = NitroResourceFile::parse(&bytes).expect("padding permitido");
        assert_eq!(parsed.unclaimed_file_bytes(), 2);
        assert_eq!(parsed.input_padding_bytes(), 2);
    }

    #[test]
    fn rejects_wrong_byte_order_marker() {
        let mut bytes = synthetic_resource(b"RNAN", b"KNBA");
        bytes[4..6].copy_from_slice(&[0xFE, 0xFF]);

        assert!(matches!(
            NitroResourceFile::parse(&bytes),
            Err(NitroResourceError::InvalidByteOrder(_))
        ));
    }

    #[test]
    fn rejects_section_outside_declared_file() {
        let mut bytes = synthetic_resource(b"RNAN", b"KNBA");
        write_u32(&mut bytes, 20, 0x1000);

        assert!(matches!(
            NitroResourceFile::parse(&bytes),
            Err(NitroResourceError::SectionOutOfBounds { .. })
        ));
    }

    #[test]
    fn rejects_truncated_section_header() {
        let mut bytes = synthetic_resource(b"RNAN", b"KNBA");
        bytes.truncate(20);
        let declared_size = bytes.len() as u32;
        write_u32(&mut bytes, 8, declared_size);

        assert!(matches!(
            NitroResourceFile::parse(&bytes),
            Err(NitroResourceError::TruncatedSectionHeader { .. })
        ));
    }

    #[test]
    fn rejects_section_size_smaller_than_header() {
        let mut bytes = synthetic_resource(b"RNAN", b"KNBA");
        write_u32(&mut bytes, 20, 7);

        assert!(matches!(
            NitroResourceFile::parse(&bytes),
            Err(NitroResourceError::InvalidSectionSize { .. })
        ));
    }
}
