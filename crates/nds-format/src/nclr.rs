//! Leitor de paletas NCLR (Nitro Color Runtime).
//!
//! Valida PLTT e o mapa opcional PMCP. Os bytes BGR555 permanecem em
//! little-endian e podem ser consultados sem cópia. Quando PMCP existe,
//! o tamanho físico é determinado pelos bytes presentes na seção; o campo
//! lengthDataColor é preservado separadamente, pois alguns arquivos armazenam
//! o complemento do tamanho em vez do comprimento físico.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::{NitroResourceError, NitroResourceFile, NitroResourceKind};

const PLTT_MAGIC: [u8; 4] = *b"TTLP";
const PMCP_MAGIC: [u8; 4] = *b"PMCP";
const PLTT_HEADER_SIZE: usize = 16;
const PMCP_HEADER_SIZE: usize = 8;

/// Configuração de capacidade declarada pelo campo dimensions do PLTT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NclrPaletteLayout {
    /// Uma paleta de 16 cores (valor bruto 0x000A0004).
    SinglePalette16,
    /// Até 16 paletas de 16 cores (valor bruto 0x00000003).
    UpTo16Palettes16,
    /// Uma paleta de 256 cores (valor bruto 0x00000004).
    SinglePalette256,
    /// Até 16 paletas de 256 cores (valor bruto 0x000100000004).
    UpTo16Palettes256,
}

impl NclrPaletteLayout {
    /// Valor bruto de 64 bits armazenado em PLTT.
    #[must_use]
    pub const fn raw_value(self) -> u64 {
        match self {
            Self::SinglePalette16 => 0x000A_0004,
            Self::UpTo16Palettes16 => 0x0000_0003,
            Self::SinglePalette256 => 0x0000_0004,
            Self::UpTo16Palettes256 => 0x0001_0000_0004,
        }
    }

    /// Quantidade máxima de slots de paleta.
    #[must_use]
    pub const fn maximum_palette_count(self) -> u16 {
        match self {
            Self::SinglePalette16 | Self::SinglePalette256 => 1,
            Self::UpTo16Palettes16 | Self::UpTo16Palettes256 => 16,
        }
    }

    /// Número de cores armazenadas em cada paleta.
    #[must_use]
    pub const fn colors_per_palette(self) -> u16 {
        match self {
            Self::SinglePalette16 | Self::UpTo16Palettes16 => 16,
            Self::SinglePalette256 | Self::UpTo16Palettes256 => 256,
        }
    }

    /// Capacidade máxima em bytes para todos os slots.
    #[must_use]
    pub const fn maximum_color_data_size(self) -> usize {
        self.maximum_palette_count() as usize * self.colors_per_palette() as usize * 2
    }
}

/// Interpretação observada do campo lengthDataColor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NclrLengthFieldMeaning {
    /// O campo corresponde ao tamanho físico presente.
    PhysicalLength,
    /// O campo corresponde à capacidade máxima menos o tamanho físico.
    ComplementOfCapacity,
    /// O valor coincide tanto com o tamanho físico quanto com seu complemento.
    AmbiguousPhysicalOrComplement,
}

/// Componentes de uma cor RGB5 codificada em uma palavra BGR555.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NclrColor {
    /// Componente vermelho de cinco bits.
    pub red5: u8,
    /// Componente verde de cinco bits.
    pub green5: u8,
    /// Componente azul de cinco bits.
    pub blue5: u8,
    /// Bit superior bruto, preservado sem lhe atribuir semântica de alpha.
    pub high_bit: bool,
}

impl NclrColor {
    /// Expande cada componente de cinco bits para oito bits por deslocamento.
    #[must_use]
    pub const fn to_rgb8(self) -> [u8; 3] {
        [self.red5 << 3, self.green5 << 3, self.blue5 << 3]
    }
}

/// Erros ao interpretar um recurso NCLR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NclrError {
    /// O cabeçalho ou as seções Nitro são inválidos.
    Nitro(NitroResourceError),
    /// A assinatura do contêiner não é RLCN.
    WrongResourceSignature([u8; 4]),
    /// A primeira seção não é TTLP, ou está ausente.
    MissingPaletteSection,
    /// A seção TTLP não contém seu cabeçalho de 16 bytes.
    TruncatedPaletteHeader {
        /// Quantidade real de bytes no payload PLTT.
        available: usize,
        /// Quantidade mínima de bytes exigida pelo cabeçalho PLTT.
        required: usize,
    },
    /// O valor de configuração de paleta não é reconhecido.
    UnsupportedPaletteLayout(u64),
    /// O offset de dados se sobrepõe ao cabeçalho PLTT ou excede a seção.
    InvalidPaletteDataOffset {
        /// Offset declarado em relação ao início do payload PLTT.
        offset: u32,
        /// Quantidade total de bytes disponíveis no payload PLTT.
        available: usize,
    },
    /// O bloco de cores não contém paletas inteiras.
    InvalidPaletteDataSize {
        /// Quantidade física de bytes encontrada depois do offset de dados.
        actual: usize,
        /// Quantidade de bytes necessária para uma paleta completa.
        bytes_per_palette: usize,
    },
    /// lengthDataColor não corresponde ao tamanho físico nem ao complemento.
    PaletteDataLengthMismatch {
        /// Valor bruto do campo lengthDataColor.
        declared: u32,
        /// Quantidade física de bytes de paleta presentes na seção.
        physical: usize,
        /// Capacidade máxima de bytes permitida pelo layout PLTT.
        capacity: usize,
    },
    /// A seção PMCP não contém seu cabeçalho mínimo.
    TruncatedPaletteCountMap {
        /// Quantidade de bytes no payload PMCP.
        available: usize,
        /// Quantidade mínima de bytes exigida pelo cabeçalho PMCP.
        required: usize,
    },
    /// O mapa PMCP descreve quantidade, offset ou tabela inválidos.
    InvalidPaletteCountMap {
        /// Quantidade de paletas declarada no PMCP.
        count: u16,
        /// Número máximo de paletas permitido pelo layout PLTT.
        maximum: u16,
        /// Offset da tabela de índices em relação ao payload PMCP.
        offset: u32,
        /// Quantidade total de bytes disponíveis no payload PMCP.
        available: usize,
    },
    /// Um índice PMCP ultrapassa o máximo ou duplica outro índice.
    InvalidPaletteSlot {
        /// Slot lógico de destino informado pelo PMCP.
        slot: u16,
        /// Número máximo de slots permitido pelo layout PLTT.
        maximum: u16,
        /// Índice sequencial da paleta na área de armazenamento.
        storage_index: usize,
    },
}

impl Display for NclrError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nitro(error) => write!(formatter, "contêiner Nitro inválido: {error}"),
            Self::WrongResourceSignature(signature) => write!(
                formatter,
                "assinatura NCLR inválida: {}",
                String::from_utf8_lossy(signature)
            ),
            Self::MissingPaletteSection => {
                formatter.write_str("seção de paleta TTLP ausente ou fora da primeira posição")
            }
            Self::TruncatedPaletteHeader {
                available,
                required,
            } => write!(
                formatter,
                "cabeçalho PLTT truncado: {available} bytes disponíveis, {required} necessários"
            ),
            Self::UnsupportedPaletteLayout(layout) => {
                write!(formatter, "layout NCLR não suportado: {layout:#018x}")
            }
            Self::InvalidPaletteDataOffset { offset, available } => write!(
                formatter,
                "offset PLTT inválido: {offset:#x}, payload disponível {available}"
            ),
            Self::InvalidPaletteDataSize {
                actual,
                bytes_per_palette,
            } => write!(
                formatter,
                "bloco de cores contém {actual} bytes, não divisível por {bytes_per_palette} bytes por paleta"
            ),
            Self::PaletteDataLengthMismatch {
                declared,
                physical,
                capacity,
            } => write!(
                formatter,
                "lengthDataColor {declared} não corresponde aos {physical} bytes físicos nem ao complemento da capacidade {capacity}"
            ),
            Self::TruncatedPaletteCountMap {
                available,
                required,
            } => write!(
                formatter,
                "cabeçalho PMCP truncado: {available} bytes disponíveis, {required} necessários"
            ),
            Self::InvalidPaletteCountMap {
                count,
                maximum,
                offset,
                available,
            } => write!(
                formatter,
                "mapa PMCP inválido: {count} paletas, máximo {maximum}, offset {offset:#x}, payload {available}"
            ),
            Self::InvalidPaletteSlot {
                slot,
                maximum,
                storage_index,
            } => write!(
                formatter,
                "slot PMCP inválido {slot} no índice armazenado {storage_index}; máximo {maximum}"
            ),
        }
    }
}

impl Error for NclrError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Nitro(error) => Some(error),
            _ => None,
        }
    }
}

impl From<NitroResourceError> for NclrError {
    fn from(error: NitroResourceError) -> Self {
        Self::Nitro(error)
    }
}

/// Vista zero-copy de uma paleta individual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NclrPalette<'a> {
    slot: u16,
    bytes: &'a [u8],
}

impl<'a> NclrPalette<'a> {
    /// Slot lógico de destino indicado pelo PMCP ou pelo índice sequencial.
    #[must_use]
    pub const fn slot(&self) -> u16 {
        self.slot
    }

    /// Quantidade de cores da paleta.
    #[must_use]
    pub fn color_count(&self) -> usize {
        self.bytes.len() / 2
    }

    /// Bytes BGR555 sem cópia.
    #[must_use]
    pub fn raw_bytes(&self) -> &'a [u8] {
        self.bytes
    }

    /// Palavra BGR555 bruta no índice informado.
    #[must_use]
    pub fn raw_color(&self, color_index: usize) -> Option<u16> {
        let offset = color_index.checked_mul(2)?;
        let bytes = self.bytes.get(offset..offset.checked_add(2)?)?;
        Some(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    /// Componentes RGB5 e bit superior da cor informada.
    #[must_use]
    pub fn color(&self, color_index: usize) -> Option<NclrColor> {
        let raw = self.raw_color(color_index)?;
        Some(NclrColor {
            red5: (raw & 0x001F) as u8,
            green5: ((raw >> 5) & 0x001F) as u8,
            blue5: ((raw >> 10) & 0x001F) as u8,
            high_bit: raw & 0x8000 != 0,
        })
    }
}

/// Recurso NCLR validado, com mapa opcional de slots e paletas zero-copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NclrFile<'a> {
    container: NitroResourceFile<'a>,
    layout: NclrPaletteLayout,
    declared_color_data_length: u32,
    data_offset: u32,
    length_field_meaning: NclrLengthFieldMeaning,
    palette_data: &'a [u8],
    palette_count: u16,
    palette_indices: Option<&'a [u8]>,
    palette_count_map_marker: Option<u16>,
}

impl<'a> NclrFile<'a> {
    /// Valida o contêiner NCLR, a seção PLTT e a seção PMCP opcional.
    pub fn parse(input: &'a [u8]) -> Result<Self, NclrError> {
        let container = NitroResourceFile::parse(input)?;
        if container.kind() != NitroResourceKind::Palette {
            return Err(NclrError::WrongResourceSignature(container.signature()));
        }

        let sections = container.sections();
        let Some(pltt) = sections
            .first()
            .filter(|section| section.signature() == PLTT_MAGIC)
        else {
            return Err(NclrError::MissingPaletteSection);
        };
        if sections.len() > 2 || (sections.len() == 2 && sections[1].signature() != PMCP_MAGIC) {
            return Err(NclrError::MissingPaletteSection);
        }
        let has_pmcp = sections.len() == 2;

        let payload = pltt.payload();
        if payload.len() < PLTT_HEADER_SIZE {
            return Err(NclrError::TruncatedPaletteHeader {
                available: payload.len(),
                required: PLTT_HEADER_SIZE,
            });
        }

        let raw_layout = read_u64_le(payload, 0);
        let layout = match raw_layout {
            0x000A_0004 => NclrPaletteLayout::SinglePalette16,
            0x0000_0003 => NclrPaletteLayout::UpTo16Palettes16,
            0x0000_0004 => NclrPaletteLayout::SinglePalette256,
            0x0001_0000_0004 => NclrPaletteLayout::UpTo16Palettes256,
            value => return Err(NclrError::UnsupportedPaletteLayout(value)),
        };
        let declared_color_data_length = read_u32_le(payload, 8);
        let data_offset = read_u32_le(payload, 12);
        let data_start =
            usize::try_from(data_offset).map_err(|_| NclrError::InvalidPaletteDataOffset {
                offset: data_offset,
                available: payload.len(),
            })?;
        if data_start < PLTT_HEADER_SIZE || data_start > payload.len() {
            return Err(NclrError::InvalidPaletteDataOffset {
                offset: data_offset,
                available: payload.len(),
            });
        }

        let palette_data = &payload[data_start..];
        let bytes_per_palette = usize::from(layout.colors_per_palette()) * 2;
        if palette_data.len() % bytes_per_palette != 0 {
            return Err(NclrError::InvalidPaletteDataSize {
                actual: palette_data.len(),
                bytes_per_palette,
            });
        }

        let physical_count = palette_data.len() / bytes_per_palette;
        let maximum_count = layout.maximum_palette_count();
        if physical_count == 0 || physical_count > usize::from(maximum_count) {
            return Err(NclrError::InvalidPaletteDataSize {
                actual: palette_data.len(),
                bytes_per_palette,
            });
        }

        let capacity = layout.maximum_color_data_size();
        let physical = palette_data.len();
        let declared = usize::try_from(declared_color_data_length).unwrap_or(usize::MAX);
        let length_field_meaning = match (declared == physical, declared == capacity - physical) {
            (true, true) if has_pmcp => NclrLengthFieldMeaning::AmbiguousPhysicalOrComplement,
            (true, _) => NclrLengthFieldMeaning::PhysicalLength,
            (false, true) => NclrLengthFieldMeaning::ComplementOfCapacity,
            (false, false) => {
                return Err(NclrError::PaletteDataLengthMismatch {
                    declared: declared_color_data_length,
                    physical,
                    capacity,
                });
            }
        };

        let (palette_count, palette_indices, palette_count_map_marker) =
            if let Some(pmcp) = sections.get(1) {
                let map = pmcp.payload();
                if map.len() < PMCP_HEADER_SIZE {
                    return Err(NclrError::TruncatedPaletteCountMap {
                        available: map.len(),
                        required: PMCP_HEADER_SIZE,
                    });
                }

                let count = read_u16_le(map, 0);
                let marker = read_u16_le(map, 2);
                let indices_offset = read_u32_le(map, 4);
                let offset = usize::try_from(indices_offset).unwrap_or(usize::MAX);
                let index_bytes = usize::from(count).checked_mul(2);
                let end = index_bytes.and_then(|length| offset.checked_add(length));

                if count == 0
                    || count > maximum_count
                    || offset < PMCP_HEADER_SIZE
                    || end.is_none_or(|end| end > map.len())
                    || usize::from(count) != physical_count
                {
                    return Err(NclrError::InvalidPaletteCountMap {
                        count,
                        maximum: maximum_count,
                        offset: indices_offset,
                        available: map.len(),
                    });
                }

                let end = end.expect("intervalo PMCP já validado");
                let indices = &map[offset..end];
                let mut seen = [false; 16];
                for storage_index in 0..usize::from(count) {
                    let slot = read_u16_le(indices, storage_index * 2);
                    if slot >= maximum_count || seen[usize::from(slot)] {
                        return Err(NclrError::InvalidPaletteSlot {
                            slot,
                            maximum: maximum_count,
                            storage_index,
                        });
                    }
                    seen[usize::from(slot)] = true;
                }
                (count, Some(indices), Some(marker))
            } else {
                (
                    u16::try_from(physical_count).unwrap_or(u16::MAX),
                    None,
                    None,
                )
            };

        Ok(Self {
            container,
            layout,
            declared_color_data_length,
            data_offset,
            length_field_meaning,
            palette_data,
            palette_count,
            palette_indices,
            palette_count_map_marker,
        })
    }

    /// Contêiner Nitro comum validado.
    #[must_use]
    pub const fn container(&self) -> &NitroResourceFile<'a> {
        &self.container
    }

    /// Layout de capacidade do arquivo.
    #[must_use]
    pub const fn layout(&self) -> NclrPaletteLayout {
        self.layout
    }

    /// Quantidade máxima de slots permitidos.
    #[must_use]
    pub const fn maximum_palette_count(&self) -> u16 {
        self.layout.maximum_palette_count()
    }

    /// Quantidade efetiva de paletas armazenadas.
    #[must_use]
    pub const fn palette_count(&self) -> u16 {
        self.palette_count
    }

    /// Quantidade de cores por paleta.
    #[must_use]
    pub const fn colors_per_palette(&self) -> u16 {
        self.layout.colors_per_palette()
    }

    /// Valor original de lengthDataColor.
    #[must_use]
    pub const fn declared_color_data_length(&self) -> u32 {
        self.declared_color_data_length
    }

    /// Interpretação do campo lengthDataColor.
    #[must_use]
    pub const fn length_field_meaning(&self) -> NclrLengthFieldMeaning {
        self.length_field_meaning
    }

    /// Offset original dos dados em relação ao payload PLTT.
    #[must_use]
    pub const fn data_offset(&self) -> u32 {
        self.data_offset
    }

    /// Bloco físico de cores BGR555, sem cópia.
    #[must_use]
    pub fn palette_data(&self) -> &'a [u8] {
        self.palette_data
    }

    /// Marcador bruto preservado do cabeçalho PMCP.
    #[must_use]
    pub const fn palette_count_map_marker(&self) -> Option<u16> {
        self.palette_count_map_marker
    }

    /// Slot lógico associado à paleta armazenada.
    #[must_use]
    pub fn palette_slot(&self, storage_index: usize) -> Option<u16> {
        if storage_index >= usize::from(self.palette_count) {
            return None;
        }
        match self.palette_indices {
            Some(indices) => Some(read_u16_le(indices, storage_index * 2)),
            None => u16::try_from(storage_index).ok(),
        }
    }

    /// Vista zero-copy da paleta pelo índice de armazenamento.
    #[must_use]
    pub fn palette(&self, storage_index: usize) -> Option<NclrPalette<'a>> {
        let slot = self.palette_slot(storage_index)?;
        let bytes_per_palette = usize::from(self.colors_per_palette()) * 2;
        let start = storage_index.checked_mul(bytes_per_palette)?;
        let end = start.checked_add(bytes_per_palette)?;
        Some(NclrPalette {
            slot,
            bytes: self.palette_data.get(start..end)?,
        })
    }

    /// Vista zero-copy da paleta pelo slot lógico de destino.
    #[must_use]
    pub fn palette_by_slot(&self, slot: u16) -> Option<NclrPalette<'a>> {
        (0..usize::from(self.palette_count))
            .filter_map(|index| self.palette(index))
            .find(|palette| palette.slot() == slot)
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

fn read_u64_le(input: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes([
        input[offset],
        input[offset + 1],
        input[offset + 2],
        input[offset + 3],
        input[offset + 4],
        input[offset + 5],
        input[offset + 6],
        input[offset + 7],
    ])
}

#[cfg(test)]
mod tests {
    use super::{NclrError, NclrFile, NclrLengthFieldMeaning, NclrPaletteLayout};

    fn write_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn write_u64(bytes: &mut [u8], offset: usize, value: u64) {
        bytes[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
    }

    fn synthetic_nclr(
        layout: NclrPaletteLayout,
        slots: &[u16],
        use_complement_length: bool,
    ) -> Vec<u8> {
        const FILE_HEADER: usize = 16;
        const SECTION_HEADER: usize = 8;
        const PLTT_HEADER: usize = 16;
        const PMCP_HEADER: usize = 8;

        let maximum = usize::from(layout.maximum_palette_count());
        let colors = usize::from(layout.colors_per_palette());
        let count = if slots.is_empty() {
            maximum
        } else {
            slots.len()
        };
        let palette_bytes = count * colors * 2;
        let pltt_payload_size = PLTT_HEADER + palette_bytes;
        let pltt_section_size = SECTION_HEADER + pltt_payload_size;
        let pmcp_payload_size = if slots.is_empty() {
            0
        } else {
            PMCP_HEADER + slots.len() * 2
        };
        let pmcp_section_size = if slots.is_empty() {
            0
        } else {
            SECTION_HEADER + pmcp_payload_size
        };
        let file_size = FILE_HEADER + pltt_section_size + pmcp_section_size;
        let mut bytes = vec![0_u8; file_size];

        bytes[..4].copy_from_slice(b"RLCN");
        bytes[4..6].copy_from_slice(&[0xFF, 0xFE]);
        write_u16(&mut bytes, 6, 0x0100);
        write_u32(&mut bytes, 8, file_size as u32);
        write_u16(&mut bytes, 0x0C, 16);
        write_u16(&mut bytes, 0x0E, if slots.is_empty() { 1 } else { 2 });

        let pltt = FILE_HEADER;
        bytes[pltt..pltt + 4].copy_from_slice(b"TTLP");
        write_u32(&mut bytes, pltt + 4, pltt_section_size as u32);
        let data = pltt + SECTION_HEADER;
        write_u64(&mut bytes, data, layout.raw_value());
        let capacity = layout.maximum_color_data_size();
        let declared = if use_complement_length {
            capacity - palette_bytes
        } else {
            palette_bytes
        };
        write_u32(&mut bytes, data + 8, declared as u32);
        write_u32(&mut bytes, data + 12, PLTT_HEADER as u32);

        if !slots.is_empty() {
            let pmcp = pltt + pltt_section_size;
            bytes[pmcp..pmcp + 4].copy_from_slice(b"PMCP");
            write_u32(&mut bytes, pmcp + 4, pmcp_section_size as u32);
            let payload = pmcp + SECTION_HEADER;
            write_u16(&mut bytes, payload, slots.len() as u16);
            write_u16(&mut bytes, payload + 2, 0xBEEF);
            write_u32(&mut bytes, payload + 4, PMCP_HEADER as u32);
            for (index, slot) in slots.iter().enumerate() {
                write_u16(&mut bytes, payload + PMCP_HEADER + index * 2, *slot);
            }
        }

        bytes
    }

    #[test]
    fn parses_full_16_color_palettes_without_pmcp() {
        let bytes = synthetic_nclr(NclrPaletteLayout::UpTo16Palettes16, &[], false);
        let nclr = NclrFile::parse(&bytes).expect("NCLR de 16 paletas");
        assert_eq!(nclr.palette_count(), 16);
        assert_eq!(nclr.colors_per_palette(), 16);
        assert_eq!(
            nclr.length_field_meaning(),
            NclrLengthFieldMeaning::PhysicalLength
        );
        assert_eq!(nclr.palette(0).expect("paleta 0").slot(), 0);
        assert_eq!(nclr.palette_data().len(), 512);
    }

    #[test]
    fn parses_single_16_color_palette_layout() {
        let bytes = synthetic_nclr(NclrPaletteLayout::SinglePalette16, &[], false);
        let nclr = NclrFile::parse(&bytes).expect("NCLR de paleta única");
        assert_eq!(nclr.layout(), NclrPaletteLayout::SinglePalette16);
        assert_eq!(nclr.palette_count(), 1);
        assert_eq!(nclr.colors_per_palette(), 16);
        assert_eq!(
            nclr.length_field_meaning(),
            NclrLengthFieldMeaning::PhysicalLength
        );
    }

    #[test]
    fn parses_256_color_palette_layout() {
        let bytes = synthetic_nclr(NclrPaletteLayout::SinglePalette256, &[], false);
        let nclr = NclrFile::parse(&bytes).expect("NCLR de 256 cores");
        assert_eq!(nclr.palette_count(), 1);
        assert_eq!(nclr.colors_per_palette(), 256);
        assert_eq!(nclr.palette_data().len(), 512);
    }

    #[test]
    fn parses_pmcp_and_maps_storage_to_nonsequential_slots() {
        let bytes = synthetic_nclr(NclrPaletteLayout::UpTo16Palettes16, &[3, 9], false);
        let nclr = NclrFile::parse(&bytes).expect("NCLR com PMCP");
        assert_eq!(nclr.palette_count(), 2);
        assert_eq!(nclr.palette_slot(0), Some(3));
        assert_eq!(nclr.palette_slot(1), Some(9));
        assert_eq!(nclr.palette_by_slot(9).expect("slot 9").slot(), 9);
        assert_eq!(nclr.palette_by_slot(2), None);
        assert_eq!(nclr.palette_count_map_marker(), Some(0xBEEF));
    }

    #[test]
    fn accepts_complement_length_when_pmcp_is_present() {
        let bytes = synthetic_nclr(NclrPaletteLayout::UpTo16Palettes16, &[7], true);
        let nclr = NclrFile::parse(&bytes).expect("campo complementar");
        assert_eq!(
            nclr.length_field_meaning(),
            NclrLengthFieldMeaning::ComplementOfCapacity
        );
        assert_eq!(nclr.declared_color_data_length(), 480);
        assert_eq!(nclr.palette_data().len(), 32);
    }

    #[test]
    fn identifies_ambiguous_midpoint_length() {
        let slots = [0, 1, 2, 3, 4, 5, 6, 7];
        let bytes = synthetic_nclr(NclrPaletteLayout::UpTo16Palettes16, &slots, false);
        let nclr = NclrFile::parse(&bytes).expect("comprimento coincidente");
        assert_eq!(
            nclr.length_field_meaning(),
            NclrLengthFieldMeaning::AmbiguousPhysicalOrComplement
        );
    }

    #[test]
    fn decodes_bgr555_components_without_losing_high_bit() {
        let mut bytes = synthetic_nclr(NclrPaletteLayout::SinglePalette16, &[], false);
        // PLTT begins at 0x10; section header is 8 bytes; colors begin at 0x28.
        write_u16(&mut bytes, 0x28, 0xFC1F);
        let nclr = NclrFile::parse(&bytes).expect("NCLR de cor");
        let color = nclr.palette(0).expect("paleta").color(0).expect("cor 0");
        assert_eq!(color.red5, 31);
        assert_eq!(color.green5, 0);
        assert_eq!(color.blue5, 31);
        assert!(color.high_bit);
        assert_eq!(color.to_rgb8(), [248, 0, 248]);
    }

    #[test]
    fn rejects_duplicate_pmcp_slots() {
        let bytes = synthetic_nclr(NclrPaletteLayout::UpTo16Palettes16, &[2, 2], false);
        assert!(matches!(
            NclrFile::parse(&bytes),
            Err(NclrError::InvalidPaletteSlot { .. })
        ));
    }

    #[test]
    fn rejects_pmcp_slot_outside_layout() {
        let bytes = synthetic_nclr(NclrPaletteLayout::UpTo16Palettes16, &[16], false);
        assert!(matches!(
            NclrFile::parse(&bytes),
            Err(NclrError::InvalidPaletteSlot { .. })
        ));
    }

    #[test]
    fn rejects_unknown_palette_dimensions() {
        let mut bytes = synthetic_nclr(NclrPaletteLayout::SinglePalette16, &[], false);
        write_u64(&mut bytes, 0x18, 0x1234);
        assert!(matches!(
            NclrFile::parse(&bytes),
            Err(NclrError::UnsupportedPaletteLayout(0x1234))
        ));
    }
}
