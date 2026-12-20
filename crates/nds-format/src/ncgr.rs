//! Leitor de metadados NCGR (Nitro Character Graphic Runtime).
//!
//! O parser expõe dimensões, formato de índice de cor e uma fatia zero-copy
//! dos bytes de pixels. Ele não converte índices em RGBA, não decodifica tiles
//! para bitmap e não aplica paletas; essas etapas pertencem a subsistemas
//! separados de composição gráfica.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::{NitroResourceError, NitroResourceFile, NitroResourceKind, NitroResourceSection};

const CHAR_SECTION_MAGIC: [u8; 4] = *b"RAHC";
const CPOS_SECTION_MAGIC: [u8; 4] = *b"SOPC";
const CHAR_HEADER_SIZE: usize = 0x18;
const TILE_SIDE: u32 = 8;

/// Formato dos índices de cor armazenados no NCGR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NcgrPixelFormat {
    /// 4 bits por pixel, com dois índices por byte.
    Indexed4Bpp,
    /// 8 bits por pixel, com um índice por byte.
    Indexed8Bpp,
    /// Valor de profundidade ainda não interpretado pelo Arkeon.
    Other(u32),
}

impl NcgrPixelFormat {
    /// Retorna a profundidade em bits por pixel quando conhecida.
    #[must_use]
    pub const fn bits_per_pixel(self) -> Option<u8> {
        match self {
            Self::Indexed4Bpp => Some(4),
            Self::Indexed8Bpp => Some(8),
            Self::Other(_) => None,
        }
    }

    /// Retorna o valor bruto armazenado no arquivo.
    #[must_use]
    pub const fn raw_value(self) -> u32 {
        match self {
            Self::Indexed4Bpp => 3,
            Self::Indexed8Bpp => 4,
            Self::Other(value) => value,
        }
    }
}

/// Dimensões de um NCGR expressas em tiles de 8 por 8 pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NcgrTileDimensions {
    /// Número de colunas de tiles.
    pub width: u16,
    /// Número de linhas de tiles.
    pub height: u16,
}

impl NcgrTileDimensions {
    /// Largura em pixels, considerando tiles de oito pixels.
    #[must_use]
    pub const fn pixel_width(self) -> u32 {
        (self.width as u32) * TILE_SIDE
    }

    /// Altura em pixels, considerando tiles de oito pixels.
    #[must_use]
    pub const fn pixel_height(self) -> u32 {
        (self.height as u32) * TILE_SIDE
    }
}

/// Erros ao interpretar a seção de caracteres de um NCGR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NcgrError {
    /// O parser Nitro encontrou um erro no cabeçalho ou nas seções.
    Nitro(NitroResourceError),
    /// A assinatura do contêiner não é RGCN.
    WrongResourceSignature([u8; 4]),
    /// A primeira seção não é CHAR (RAHC), ou não existe.
    MissingCharacterSection,
    /// A seção CHAR não contém seu cabeçalho de 24 bytes.
    TruncatedCharacterHeader {
        /// Número de bytes disponíveis no payload CHAR.
        available: usize,
        /// Número mínimo necessário.
        required: usize,
    },
    /// Apenas uma das dimensões usa o marcador 0xFFFF.
    InconsistentDimensions {
        /// Número de linhas de tiles lido como inteiro assinado.
        height: i16,
        /// Número de colunas de tiles lido como inteiro assinado.
        width: i16,
    },
    /// Uma dimensão declarada é zero ou negativa, mas não usa 0xFFFF.
    InvalidDimensions {
        /// Número de linhas de tiles.
        height: i16,
        /// Número de colunas de tiles.
        width: i16,
    },
    /// O offset da imagem aponta para dentro do cabeçalho CHAR.
    PixelDataOverlapsHeader {
        /// Offset informado, relativo ao início do payload CHAR.
        offset: u32,
        /// Tamanho do cabeçalho CHAR.
        minimum: usize,
    },
    /// O intervalo de pixels excede o payload da seção CHAR.
    PixelDataOutOfBounds {
        /// Offset informado, relativo ao início do payload CHAR.
        offset: u32,
        /// Tamanho informado dos dados de pixels.
        length: u32,
        /// Comprimento disponível do payload CHAR.
        available: usize,
    },
    /// A profundidade de pixels ainda não possui um decodificador de índices.
    UnsupportedPixelFormat(u32),
    /// Não foi possível reservar memória para os índices de cor expandidos.
    PixelIndexAllocationFailed {
        /// Quantidade de índices solicitada.
        count: usize,
    },
}

impl Display for NcgrError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nitro(error) => write!(formatter, "contêiner Nitro inválido: {error}"),
            Self::WrongResourceSignature(signature) => write!(
                formatter,
                "assinatura NCGR inválida: {}",
                String::from_utf8_lossy(signature)
            ),
            Self::MissingCharacterSection => {
                formatter.write_str("seção CHAR (RAHC) ausente ou fora da primeira posição")
            }
            Self::TruncatedCharacterHeader {
                available,
                required,
            } => write!(
                formatter,
                "cabeçalho CHAR truncado: {available} bytes disponíveis, {required} necessários"
            ),
            Self::InconsistentDimensions { height, width } => write!(
                formatter,
                "marcador de dimensão NCGR inconsistente: altura {height}, largura {width}"
            ),
            Self::InvalidDimensions { height, width } => write!(
                formatter,
                "dimensões NCGR inválidas: altura {height}, largura {width}"
            ),
            Self::PixelDataOverlapsHeader { offset, minimum } => write!(
                formatter,
                "offset de pixels NCGR {offset:#x} sobrepõe o cabeçalho CHAR de {minimum} bytes"
            ),
            Self::PixelDataOutOfBounds {
                offset,
                length,
                available,
            } => write!(
                formatter,
                "dados NCGR fora da seção: offset {offset:#x}, tamanho {length}, payload {available}"
            ),
            Self::UnsupportedPixelFormat(format) => {
                write!(formatter, "formato de pixel NCGR não suportado: {format}")
            }
            Self::PixelIndexAllocationFailed { count } => {
                write!(
                    formatter,
                    "não foi possível reservar {count} índices de pixel NCGR"
                )
            }
        }
    }
}

impl Error for NcgrError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Nitro(error) => Some(error),
            _ => None,
        }
    }
}

impl From<NitroResourceError> for NcgrError {
    fn from(error: NitroResourceError) -> Self {
        Self::Nitro(error)
    }
}

/// Metadados NCGR validados com acesso zero-copy aos dados de pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NcgrFile<'a> {
    container: NitroResourceFile<'a>,
    dimensions: Option<NcgrTileDimensions>,
    pixel_format: NcgrPixelFormat,
    mapping_type_0: u16,
    mapping_type_1: u16,
    flags: u32,
    data_offset: u32,
    pixel_data: &'a [u8],
}

impl<'a> NcgrFile<'a> {
    /// Valida um recurso Nitro NCGR e indexa seus dados de pixels.
    pub fn parse(input: &'a [u8]) -> Result<Self, NcgrError> {
        let container = NitroResourceFile::parse(input)?;
        if container.kind() != NitroResourceKind::CharacterGraphic {
            return Err(NcgrError::WrongResourceSignature(container.signature()));
        }

        let Some(character_section) = container.sections().first() else {
            return Err(NcgrError::MissingCharacterSection);
        };
        if character_section.signature() != CHAR_SECTION_MAGIC {
            return Err(NcgrError::MissingCharacterSection);
        }

        let payload = character_section.payload();
        if payload.len() < CHAR_HEADER_SIZE {
            return Err(NcgrError::TruncatedCharacterHeader {
                available: payload.len(),
                required: CHAR_HEADER_SIZE,
            });
        }

        let height = read_i16_le(payload, 0);
        let width = read_i16_le(payload, 2);
        let dimensions = match (height, width) {
            (-1, -1) => None,
            (-1, _) | (_, -1) => {
                return Err(NcgrError::InconsistentDimensions { height, width });
            }
            (height, width) if height > 0 && width > 0 => Some(NcgrTileDimensions {
                width: width as u16,
                height: height as u16,
            }),
            _ => return Err(NcgrError::InvalidDimensions { height, width }),
        };

        let pixel_format = match read_u32_le(payload, 4) {
            3 => NcgrPixelFormat::Indexed4Bpp,
            4 => NcgrPixelFormat::Indexed8Bpp,
            value => NcgrPixelFormat::Other(value),
        };
        let mapping_type_0 = read_u16_le(payload, 8);
        let mapping_type_1 = read_u16_le(payload, 10);
        let flags = read_u32_le(payload, 12);
        let data_length = read_u32_le(payload, 16);
        let data_offset = read_u32_le(payload, 20);

        if usize::try_from(data_offset).unwrap_or(usize::MAX) < CHAR_HEADER_SIZE {
            return Err(NcgrError::PixelDataOverlapsHeader {
                offset: data_offset,
                minimum: CHAR_HEADER_SIZE,
            });
        }

        let data_start =
            usize::try_from(data_offset).map_err(|_| NcgrError::PixelDataOutOfBounds {
                offset: data_offset,
                length: data_length,
                available: payload.len(),
            })?;
        let data_length_usize =
            usize::try_from(data_length).map_err(|_| NcgrError::PixelDataOutOfBounds {
                offset: data_offset,
                length: data_length,
                available: payload.len(),
            })?;
        let data_end =
            data_start
                .checked_add(data_length_usize)
                .ok_or(NcgrError::PixelDataOutOfBounds {
                    offset: data_offset,
                    length: data_length,
                    available: payload.len(),
                })?;
        if data_end > payload.len() {
            return Err(NcgrError::PixelDataOutOfBounds {
                offset: data_offset,
                length: data_length,
                available: payload.len(),
            });
        }

        Ok(Self {
            container,
            dimensions,
            pixel_format,
            mapping_type_0,
            mapping_type_1,
            flags,
            data_offset,
            pixel_data: &payload[data_start..data_end],
        })
    }

    /// Contêiner Nitro comum validado, incluindo seções adicionais.
    #[must_use]
    pub const fn container(&self) -> &NitroResourceFile<'a> {
        &self.container
    }

    /// Dimensões em tiles, ou None quando ambas estão marcadas como 0xFFFF.
    #[must_use]
    pub const fn dimensions(&self) -> Option<NcgrTileDimensions> {
        self.dimensions
    }

    /// Formato dos índices de cor.
    #[must_use]
    pub const fn pixel_format(&self) -> NcgrPixelFormat {
        self.pixel_format
    }

    /// Primeiro campo bruto de tipo de mapeamento.
    #[must_use]
    pub const fn mapping_type_0(&self) -> u16 {
        self.mapping_type_0
    }

    /// Segundo campo bruto de tipo de mapeamento.
    #[must_use]
    pub const fn mapping_type_1(&self) -> u16 {
        self.mapping_type_1
    }

    /// Tamanho de pixels esperado para dimensões explícitas e profundidade conhecida.
    ///
    /// Retorna None para buffers 1D ou profundidades que o Arkeon ainda não interpreta.
    #[must_use]
    pub fn expected_pixel_data_size(&self) -> Option<usize> {
        let dimensions = self.dimensions?;
        let pixels = usize::from(dimensions.width)
            .checked_mul(usize::from(dimensions.height))?
            .checked_mul(64)?;
        match self.pixel_format {
            NcgrPixelFormat::Indexed4Bpp => Some(pixels / 2),
            NcgrPixelFormat::Indexed8Bpp => Some(pixels),
            NcgrPixelFormat::Other(_) => None,
        }
    }

    /// Flags originais do cabeçalho CHAR.
    #[must_use]
    pub const fn flags(&self) -> u32 {
        self.flags
    }

    /// Indica se o bit conhecido de line-buffer está ativo.
    #[must_use]
    pub const fn is_line_buffer(&self) -> bool {
        self.flags & 0x0000_0001 != 0
    }

    /// Offset original dos dados de pixels, relativo ao payload CHAR.
    #[must_use]
    pub const fn data_offset(&self) -> u32 {
        self.data_offset
    }

    /// Dados de pixels como fatia dos bytes originais, sem cópia.
    #[must_use]
    pub fn pixel_data(&self) -> &'a [u8] {
        self.pixel_data
    }

    /// Expande os bytes armazenados em índices de paleta lineares.
    ///
    /// Em 4bpp, cada byte gera dois índices: nibble baixo primeiro e alto
    /// depois. Em 8bpp, cada byte já representa um índice. A disposição final
    /// de tiles, a paleta NCLR e a composição RGBA ficam fora deste método.
    pub fn decode_pixel_indices(&self) -> Result<Vec<u8>, NcgrError> {
        let count = match self.pixel_format {
            NcgrPixelFormat::Indexed4Bpp => self.pixel_data.len().checked_mul(2),
            NcgrPixelFormat::Indexed8Bpp => Some(self.pixel_data.len()),
            NcgrPixelFormat::Other(value) => {
                return Err(NcgrError::UnsupportedPixelFormat(value));
            }
        }
        .ok_or(NcgrError::PixelIndexAllocationFailed { count: usize::MAX })?;

        let mut indices = Vec::new();
        indices
            .try_reserve_exact(count)
            .map_err(|_| NcgrError::PixelIndexAllocationFailed { count })?;

        match self.pixel_format {
            NcgrPixelFormat::Indexed4Bpp => {
                for byte in self.pixel_data {
                    indices.push(byte & 0x0F);
                    indices.push(byte >> 4);
                }
            }
            NcgrPixelFormat::Indexed8Bpp => {
                indices.extend_from_slice(self.pixel_data);
            }
            NcgrPixelFormat::Other(_) => {
                return Err(NcgrError::UnsupportedPixelFormat(
                    self.pixel_format.raw_value(),
                ));
            }
        }

        Ok(indices)
    }

    /// Seção CPOS (SOPC) opcional, quando presente logo após CHAR.
    #[must_use]
    pub fn character_position_section(&self) -> Option<&NitroResourceSection<'a>> {
        self.container
            .sections()
            .get(1)
            .filter(|section| section.signature() == CPOS_SECTION_MAGIC)
    }
}

fn read_i16_le(input: &[u8], offset: usize) -> i16 {
    i16::from_le_bytes([input[offset], input[offset + 1]])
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
    use super::{NcgrError, NcgrFile, NcgrPixelFormat};

    fn write_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn synthetic_ncgr(
        height: i16,
        width: i16,
        depth: u32,
        flags: u32,
        pixels: &[u8],
        with_sopc: bool,
    ) -> Vec<u8> {
        const FILE_HEADER_SIZE: usize = 16;
        const CHAR_HEADER_SIZE: usize = 24;
        const CHAR_SECTION_HEADER_SIZE: usize = 8;
        const SOPC_SIZE: usize = 16;

        let char_section_size = CHAR_SECTION_HEADER_SIZE + CHAR_HEADER_SIZE + pixels.len();
        let file_size =
            FILE_HEADER_SIZE + char_section_size + if with_sopc { SOPC_SIZE } else { 0 };
        let mut bytes = vec![0_u8; file_size];

        bytes[..4].copy_from_slice(b"RGCN");
        bytes[4..6].copy_from_slice(&[0xFF, 0xFE]);
        write_u16(&mut bytes, 6, 0x0100);
        write_u32(&mut bytes, 8, file_size as u32);
        write_u16(&mut bytes, 0x0C, FILE_HEADER_SIZE as u16);
        write_u16(&mut bytes, 0x0E, if with_sopc { 2 } else { 1 });

        let section = FILE_HEADER_SIZE;
        bytes[section..section + 4].copy_from_slice(b"RAHC");
        write_u32(&mut bytes, section + 4, char_section_size as u32);
        let char_data = section + CHAR_SECTION_HEADER_SIZE;
        write_u16(&mut bytes, char_data, height as u16);
        write_u16(&mut bytes, char_data + 2, width as u16);
        write_u32(&mut bytes, char_data + 4, depth);
        write_u16(&mut bytes, char_data + 8, 16);
        write_u16(&mut bytes, char_data + 10, 0);
        write_u32(&mut bytes, char_data + 12, flags);
        write_u32(&mut bytes, char_data + 16, pixels.len() as u32);
        write_u32(&mut bytes, char_data + 20, CHAR_HEADER_SIZE as u32);
        bytes[char_data + CHAR_HEADER_SIZE..char_data + CHAR_HEADER_SIZE + pixels.len()]
            .copy_from_slice(pixels);

        if with_sopc {
            let second = section + char_section_size;
            bytes[second..second + 4].copy_from_slice(b"SOPC");
            write_u32(&mut bytes, second + 4, SOPC_SIZE as u32);
        }

        bytes
    }

    #[test]
    fn parses_4bpp_ncgr_with_explicit_dimensions() {
        let pixels = [0x12; 192];
        let bytes = synthetic_ncgr(2, 3, 3, 0, &pixels, false);
        let ncgr = NcgrFile::parse(&bytes).expect("NCGR 4bpp válido");

        let dimensions = ncgr.dimensions().expect("dimensões explícitas");
        assert_eq!(dimensions.width, 3);
        assert_eq!(dimensions.height, 2);
        assert_eq!(dimensions.pixel_width(), 24);
        assert_eq!(dimensions.pixel_height(), 16);
        assert_eq!(ncgr.pixel_format(), NcgrPixelFormat::Indexed4Bpp);
        assert_eq!(ncgr.expected_pixel_data_size(), Some(192));
        assert_eq!(ncgr.pixel_data(), &pixels);
        assert!(!ncgr.is_line_buffer());
    }

    #[test]
    fn parses_8bpp_ncgr_and_optional_sopc_section() {
        let pixels = [0x7F; 384];
        let bytes = synthetic_ncgr(2, 3, 4, 0x100, &pixels, true);
        let ncgr = NcgrFile::parse(&bytes).expect("NCGR 8bpp com CPOS");

        assert_eq!(ncgr.pixel_format(), NcgrPixelFormat::Indexed8Bpp);
        assert_eq!(ncgr.expected_pixel_data_size(), Some(384));
        assert_eq!(ncgr.pixel_data(), &pixels);
        assert_eq!(
            ncgr.character_position_section()
                .expect("SOPC presente")
                .signature(),
            *b"SOPC"
        );
        assert!(!ncgr.is_line_buffer());
        assert_eq!(ncgr.flags(), 0x100);
    }

    #[test]
    fn expands_4bpp_indices_low_nibble_first() {
        let mut pixels = [0_u8; 32];
        pixels[0] = 0x21;
        pixels[1] = 0x43;
        let bytes = synthetic_ncgr(1, 1, 3, 0, &pixels, false);
        let ncgr = NcgrFile::parse(&bytes).expect("NCGR 4bpp");
        let indices = ncgr.decode_pixel_indices().expect("índices 4bpp");

        assert_eq!(&indices[..4], &[1, 2, 3, 4]);
        assert_eq!(indices.len(), 64);
    }

    #[test]
    fn preserves_8bpp_indices_without_reordering() {
        let pixels: Vec<u8> = (0..64).collect();
        let bytes = synthetic_ncgr(1, 1, 4, 0, &pixels, false);
        let ncgr = NcgrFile::parse(&bytes).expect("NCGR 8bpp");

        assert_eq!(ncgr.decode_pixel_indices().expect("índices 8bpp"), pixels);
    }

    #[test]
    fn rejects_unknown_pixel_format_when_decoding_indices() {
        let bytes = synthetic_ncgr(1, 1, 7, 0, &[0; 8], false);
        let ncgr = NcgrFile::parse(&bytes).expect("NCGR formato desconhecido");

        assert_eq!(
            ncgr.decode_pixel_indices(),
            Err(NcgrError::UnsupportedPixelFormat(7))
        );
    }

    #[test]
    fn accepts_one_dimensional_tile_buffers() {
        let pixels = [0xAB; 288];
        let bytes = synthetic_ncgr(-1, -1, 3, 0, &pixels, false);
        let ncgr = NcgrFile::parse(&bytes).expect("NCGR 1D");

        assert_eq!(ncgr.dimensions(), None);
        assert_eq!(ncgr.expected_pixel_data_size(), None);
        assert_eq!(ncgr.pixel_data().len(), 288);
    }

    #[test]
    fn preserves_unknown_pixel_format() {
        let bytes = synthetic_ncgr(1, 1, 7, 0, &[0; 8], false);
        let ncgr = NcgrFile::parse(&bytes).expect("profundidade desconhecida");
        assert_eq!(ncgr.pixel_format(), NcgrPixelFormat::Other(7));
    }

    #[test]
    fn identifies_line_buffer_flag() {
        let bytes = synthetic_ncgr(1, 1, 4, 1, &[0; 64], false);
        let ncgr = NcgrFile::parse(&bytes).expect("NCGR line buffer");
        assert!(ncgr.is_line_buffer());
    }

    #[test]
    fn rejects_non_ncgr_resource() {
        let mut bytes = synthetic_ncgr(1, 1, 3, 0, &[0; 32], false);
        bytes[..4].copy_from_slice(b"RCSN");

        assert!(matches!(
            NcgrFile::parse(&bytes),
            Err(NcgrError::WrongResourceSignature(_))
        ));
    }

    #[test]
    fn rejects_invalid_character_section_tag() {
        let mut bytes = synthetic_ncgr(1, 1, 3, 0, &[0; 32], false);
        bytes[16..20].copy_from_slice(b"BAD!");

        assert!(matches!(
            NcgrFile::parse(&bytes),
            Err(NcgrError::MissingCharacterSection)
        ));
    }

    #[test]
    fn rejects_truncated_character_header() {
        let mut bytes = synthetic_ncgr(1, 1, 3, 0, &[0; 32], false);
        write_u32(&mut bytes, 20, 20);

        assert!(matches!(
            NcgrFile::parse(&bytes),
            Err(NcgrError::TruncatedCharacterHeader { .. })
        ));
    }

    #[test]
    fn rejects_mismatched_dimension_sentinel() {
        let bytes = synthetic_ncgr(-1, 8, 3, 0, &[0; 32], false);
        assert!(matches!(
            NcgrFile::parse(&bytes),
            Err(NcgrError::InconsistentDimensions { .. })
        ));
    }

    #[test]
    fn rejects_pixel_data_outside_char_section() {
        let mut bytes = synthetic_ncgr(1, 1, 3, 0, &[0; 32], false);
        write_u32(&mut bytes, 0x2C, 0x1000);

        assert!(matches!(
            NcgrFile::parse(&bytes),
            Err(NcgrError::PixelDataOutOfBounds { .. })
        ));
    }
}
