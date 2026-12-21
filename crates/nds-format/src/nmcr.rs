//! Leitor seguro de bancos NMCR (Nitro Multi Cell Runtime).
//!
//! O parser valida o contêiner RCMN, a seção MCBK, a tabela de multicélulas
//! e suas propriedades. Os registros de propriedades são decodificados sem
//! transmutação e sem manter ponteiros derivados do arquivo.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::{NitroResourceError, NitroResourceFile, NitroResourceKind};

const MULTI_CELL_BANK_SECTION_MAGIC: [u8; 4] = *b"KBCM";
const MULTI_CELL_BANK_HEADER_SIZE: usize = 0x14;
const MULTI_CELL_RECORD_SIZE: usize = 0x08;
const MULTI_CELL_PROPERTY_SIZE: usize = 0x08;

/// Política de avanço da animação de uma célula carregada temporariamente.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NmcrFrameMode {
    /// Reinicia a sequência quando a multicélula volta a ser exibida.
    ResetOnResume,
    /// Continua contando frames enquanto a multicélula não está em foco.
    ContinueWhileHidden,
    /// Modo ainda não interpretado; o valor original é preservado.
    Other(u8),
}

impl NmcrFrameMode {
    /// Valor bruto armazenado no arquivo NMCR.
    #[must_use]
    pub const fn raw_value(self) -> u8 {
        match self {
            Self::ResetOnResume => 0x20,
            Self::ContinueWhileHidden => 0x21,
            Self::Other(value) => value,
        }
    }
}

/// Propriedade de uma célula animada dentro de uma multicélula.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NmcrMultiCellProperty {
    /// Índice da sequência no banco NANR associado.
    pub sequence_index: u16,
    /// Deslocamento horizontal em pixels.
    pub translate_x: i16,
    /// Deslocamento vertical em pixels.
    pub translate_y: i16,
    /// Política de avanço da sequência quando temporariamente oculta.
    pub frame_mode: NmcrFrameMode,
    /// Identificador local da propriedade dentro da multicélula.
    pub unique_id: u8,
}

/// Uma definição validada de multicélula.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NmcrMultiCell {
    number_displayed_cells: u16,
    number_loaded_cells: u16,
    offset_data: u32,
    properties: Vec<NmcrMultiCellProperty>,
}

impl NmcrMultiCell {
    /// Quantidade de propriedades de células atualmente exibidas.
    #[must_use]
    pub const fn number_displayed_cells(&self) -> u16 {
        self.number_displayed_cells
    }

    /// Quantidade de propriedades de células mantidas no buffer.
    #[must_use]
    pub const fn number_loaded_cells(&self) -> u16 {
        self.number_loaded_cells
    }

    /// Offset original dos dados, relativo ao registro MultiCell.
    #[must_use]
    pub const fn offset_data(&self) -> u32 {
        self.offset_data
    }

    /// Propriedades carregadas, na ordem original do arquivo.
    #[must_use]
    pub fn properties(&self) -> &[NmcrMultiCellProperty] {
        &self.properties
    }

    /// Itera as propriedades carregadas, sem criar cópias.
    pub fn iter_properties(&self) -> impl ExactSizeIterator<Item = &NmcrMultiCellProperty> {
        self.properties.iter()
    }
}

/// Erros ao interpretar o contêiner NMCR/MCBK.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NmcrError {
    /// O cabeçalho Nitro comum ou uma seção está malformada.
    Nitro(NitroResourceError),
    /// A assinatura do contêiner não é RCMN.
    WrongResourceSignature([u8; 4]),
    /// A seção MCBK não existe.
    MissingMultiCellBankSection,
    /// O cabeçalho MCBK não contém os 20 bytes obrigatórios.
    TruncatedMultiCellBankHeader {
        /// Bytes disponíveis no payload MCBK.
        available: usize,
        /// Bytes mínimos exigidos.
        required: usize,
    },
    /// O offset da tabela de multicélulas aponta para o cabeçalho ou além da seção.
    InvalidMultiCellTableOffset {
        /// Offset original relativo ao payload MCBK.
        offset: u32,
        /// Menor offset permitido.
        minimum: usize,
        /// Tamanho do payload MCBK.
        available: usize,
    },
    /// A tabela de multicélulas ultrapassa o payload.
    MultiCellTableOutOfBounds {
        /// Offset original relativo ao payload MCBK.
        offset: u32,
        /// Quantidade de registros.
        count: usize,
        /// Bytes disponíveis no payload.
        available: usize,
    },
    /// O offset global da área de propriedades é inválido.
    InvalidPropertiesOffset {
        /// Offset original relativo ao payload MCBK.
        offset: u32,
        /// Menor offset permitido.
        minimum: usize,
        /// Tamanho do payload MCBK.
        available: usize,
    },
    /// O contador de células exibidas excede o número mantido no buffer.
    DisplayedCountExceedsLoaded {
        /// Índice da multicélula.
        multi_cell_index: usize,
        /// Quantidade declarada como exibida.
        displayed: u16,
        /// Quantidade declarada como carregada.
        loaded: u16,
    },
    /// O offset relativo da área de propriedades aponta antes da área declarada.
    PropertyOffsetBeforeDataArea {
        /// Índice da multicélula.
        multi_cell_index: usize,
        /// Offset calculado dentro do payload MCBK.
        offset: usize,
        /// Início declarado da área de propriedades.
        minimum: usize,
    },
    /// O intervalo de propriedades ultrapassa o payload MCBK.
    PropertyRangeOutOfBounds {
        /// Índice da multicélula.
        multi_cell_index: usize,
        /// Offset calculado dentro do payload MCBK.
        offset: usize,
        /// Quantidade de propriedades solicitadas.
        count: usize,
        /// Bytes disponíveis no payload MCBK.
        available: usize,
    },
    /// O offset de propriedades não está alinhado a um halfword.
    MisalignedPropertyOffset {
        /// Índice da multicélula.
        multi_cell_index: usize,
        /// Offset calculado dentro do payload MCBK.
        offset: usize,
    },
    /// Dois registros da mesma multicélula repetem uniqueID.
    DuplicateUniqueId {
        /// Índice da multicélula.
        multi_cell_index: usize,
        /// Identificador repetido.
        unique_id: u8,
    },
    /// O índice solicitado não existe.
    MultiCellIndexOutOfRange {
        /// Índice solicitado.
        index: usize,
        /// Quantidade total de multicélulas.
        count: usize,
    },
}

impl Display for NmcrError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nitro(error) => write!(formatter, "contêiner Nitro inválido: {error}"),
            Self::WrongResourceSignature(signature) => write!(
                formatter,
                "assinatura NMCR inválida: {}",
                String::from_utf8_lossy(signature)
            ),
            Self::MissingMultiCellBankSection => formatter.write_str("seção MCBK ausente"),
            Self::TruncatedMultiCellBankHeader {
                available,
                required,
            } => write!(
                formatter,
                "cabeçalho MCBK truncado: {available} bytes disponíveis, {required} necessários"
            ),
            Self::InvalidMultiCellTableOffset {
                offset,
                minimum,
                available,
            } => write!(
                formatter,
                "offset da tabela NMCR inválido: {offset:#x}, mínimo {minimum:#x}, payload {available:#x}"
            ),
            Self::MultiCellTableOutOfBounds {
                offset,
                count,
                available,
            } => write!(
                formatter,
                "tabela NMCR fora da seção: offset {offset:#x}, {count} registros, payload {available:#x}"
            ),
            Self::InvalidPropertiesOffset {
                offset,
                minimum,
                available,
            } => write!(
                formatter,
                "offset da área de propriedades NMCR inválido: {offset:#x}, mínimo {minimum:#x}, payload {available:#x}"
            ),
            Self::DisplayedCountExceedsLoaded {
                multi_cell_index,
                displayed,
                loaded,
            } => write!(
                formatter,
                "multicélula {multi_cell_index}: {displayed} células exibidas excedem {loaded} carregadas"
            ),
            Self::PropertyOffsetBeforeDataArea {
                multi_cell_index,
                offset,
                minimum,
            } => write!(
                formatter,
                "multicélula {multi_cell_index}: propriedades em {offset:#x} antes da área declarada {minimum:#x}"
            ),
            Self::PropertyRangeOutOfBounds {
                multi_cell_index,
                offset,
                count,
                available,
            } => write!(
                formatter,
                "propriedades da multicélula {multi_cell_index} em {offset:#x}, quantidade {count}, excedem o payload de {available:#x} bytes"
            ),
            Self::MisalignedPropertyOffset {
                multi_cell_index,
                offset,
            } => write!(
                formatter,
                "offset {offset:#x} das propriedades da multicélula {multi_cell_index} não está alinhado"
            ),
            Self::DuplicateUniqueId {
                multi_cell_index,
                unique_id,
            } => write!(
                formatter,
                "multicélula {multi_cell_index} repete uniqueID {unique_id}"
            ),
            Self::MultiCellIndexOutOfRange { index, count } => write!(
                formatter,
                "índice de multicélula {index} fora do limite de {count}"
            ),
        }
    }
}

impl Error for NmcrError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Nitro(error) => Some(error),
            _ => None,
        }
    }
}

impl From<NitroResourceError> for NmcrError {
    fn from(error: NitroResourceError) -> Self {
        Self::Nitro(error)
    }
}

/// Banco NMCR validado; os dados de origem permanecem emprestados.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NmcrFile<'a> {
    container: NitroResourceFile<'a>,
    multi_cells: Vec<NmcrMultiCell>,
    multi_cell_table_offset: u32,
    properties_offset: u32,
    unknown_header_fields: [u16; 1],
    unknown_header_words: [u32; 2],
}

impl<'a> NmcrFile<'a> {
    /// Valida um NMCR e decodifica seus registros de multicélula.
    pub fn parse(input: &'a [u8]) -> Result<Self, NmcrError> {
        let container = NitroResourceFile::parse(input)?;
        if container.kind() != NitroResourceKind::MultiCell {
            return Err(NmcrError::WrongResourceSignature(container.signature()));
        }

        let section = container
            .sections()
            .iter()
            .find(|section| section.signature() == MULTI_CELL_BANK_SECTION_MAGIC)
            .ok_or(NmcrError::MissingMultiCellBankSection)?;
        let payload = section.payload();
        if payload.len() < MULTI_CELL_BANK_HEADER_SIZE {
            return Err(NmcrError::TruncatedMultiCellBankHeader {
                available: payload.len(),
                required: MULTI_CELL_BANK_HEADER_SIZE,
            });
        }

        let multi_cell_count = usize::from(read_u16_le(payload, 0));
        let unknown_header = read_u16_le(payload, 2);
        let multi_cell_table_offset = read_u32_le(payload, 4);
        let properties_offset = read_u32_le(payload, 8);
        let unknown_header_words = [read_u32_le(payload, 12), read_u32_le(payload, 16)];

        let table_start = usize::try_from(multi_cell_table_offset).unwrap_or(usize::MAX);
        if table_start < MULTI_CELL_BANK_HEADER_SIZE || table_start > payload.len() {
            return Err(NmcrError::InvalidMultiCellTableOffset {
                offset: multi_cell_table_offset,
                minimum: MULTI_CELL_BANK_HEADER_SIZE,
                available: payload.len(),
            });
        }
        let table_size = multi_cell_count.checked_mul(MULTI_CELL_RECORD_SIZE).ok_or(
            NmcrError::MultiCellTableOutOfBounds {
                offset: multi_cell_table_offset,
                count: multi_cell_count,
                available: payload.len(),
            },
        )?;
        let table_end =
            table_start
                .checked_add(table_size)
                .ok_or(NmcrError::MultiCellTableOutOfBounds {
                    offset: multi_cell_table_offset,
                    count: multi_cell_count,
                    available: payload.len(),
                })?;
        if table_end > payload.len() {
            return Err(NmcrError::MultiCellTableOutOfBounds {
                offset: multi_cell_table_offset,
                count: multi_cell_count,
                available: payload.len(),
            });
        }

        let properties_start = usize::try_from(properties_offset).unwrap_or(usize::MAX);
        if properties_start != 0
            && (properties_start < MULTI_CELL_BANK_HEADER_SIZE || properties_start > payload.len())
        {
            return Err(NmcrError::InvalidPropertiesOffset {
                offset: properties_offset,
                minimum: MULTI_CELL_BANK_HEADER_SIZE,
                available: payload.len(),
            });
        }
        if properties_start != 0 && table_end > properties_start {
            return Err(NmcrError::InvalidPropertiesOffset {
                offset: properties_offset,
                minimum: table_end,
                available: payload.len(),
            });
        }

        let mut multi_cells = Vec::new();
        multi_cells
            .try_reserve_exact(multi_cell_count)
            .map_err(|_| NmcrError::MultiCellTableOutOfBounds {
                offset: multi_cell_table_offset,
                count: multi_cell_count,
                available: payload.len(),
            })?;

        for multi_cell_index in 0..multi_cell_count {
            let record_start = table_start + multi_cell_index * MULTI_CELL_RECORD_SIZE;
            let record = &payload[record_start..record_start + MULTI_CELL_RECORD_SIZE];
            let displayed = read_u16_le(record, 0);
            let loaded = read_u16_le(record, 2);
            let relative_properties_offset = read_u32_le(record, 4);

            if displayed > loaded {
                return Err(NmcrError::DisplayedCountExceedsLoaded {
                    multi_cell_index,
                    displayed,
                    loaded,
                });
            }

            let property_count = usize::from(loaded);
            let property_bytes = property_count.checked_mul(MULTI_CELL_PROPERTY_SIZE).ok_or(
                NmcrError::PropertyRangeOutOfBounds {
                    multi_cell_index,
                    offset: record_start,
                    count: property_count,
                    available: payload.len(),
                },
            )?;
            let property_start = record_start
                .checked_add(usize::try_from(relative_properties_offset).unwrap_or(usize::MAX))
                .ok_or(NmcrError::PropertyRangeOutOfBounds {
                    multi_cell_index,
                    offset: record_start,
                    count: property_count,
                    available: payload.len(),
                })?;

            if property_count == 0 {
                multi_cells.push(NmcrMultiCell {
                    number_displayed_cells: displayed,
                    number_loaded_cells: loaded,
                    offset_data: relative_properties_offset,
                    properties: Vec::new(),
                });
                continue;
            }

            if properties_start == 0 {
                return Err(NmcrError::InvalidPropertiesOffset {
                    offset: properties_offset,
                    minimum: MULTI_CELL_BANK_HEADER_SIZE,
                    available: payload.len(),
                });
            }
            if property_start < properties_start {
                return Err(NmcrError::PropertyOffsetBeforeDataArea {
                    multi_cell_index,
                    offset: property_start,
                    minimum: properties_start,
                });
            }
            if !property_start.is_multiple_of(2) {
                return Err(NmcrError::MisalignedPropertyOffset {
                    multi_cell_index,
                    offset: property_start,
                });
            }
            let property_end = property_start.checked_add(property_bytes).ok_or(
                NmcrError::PropertyRangeOutOfBounds {
                    multi_cell_index,
                    offset: property_start,
                    count: property_count,
                    available: payload.len(),
                },
            )?;
            if property_end > payload.len() {
                return Err(NmcrError::PropertyRangeOutOfBounds {
                    multi_cell_index,
                    offset: property_start,
                    count: property_count,
                    available: payload.len(),
                });
            }

            let mut properties = Vec::new();
            properties.try_reserve_exact(property_count).map_err(|_| {
                NmcrError::PropertyRangeOutOfBounds {
                    multi_cell_index,
                    offset: property_start,
                    count: property_count,
                    available: payload.len(),
                }
            })?;
            let mut seen_ids = [false; 256];
            for property in payload[property_start..property_end]
                .as_chunks::<MULTI_CELL_PROPERTY_SIZE>()
                .0
            {
                let unique_id = property[7];
                if seen_ids[usize::from(unique_id)] {
                    return Err(NmcrError::DuplicateUniqueId {
                        multi_cell_index,
                        unique_id,
                    });
                }
                seen_ids[usize::from(unique_id)] = true;
                properties.push(NmcrMultiCellProperty {
                    sequence_index: read_u16_le(property, 0),
                    translate_x: read_i16_le(property, 2),
                    translate_y: read_i16_le(property, 4),
                    frame_mode: match property[6] {
                        0x20 => NmcrFrameMode::ResetOnResume,
                        0x21 => NmcrFrameMode::ContinueWhileHidden,
                        value => NmcrFrameMode::Other(value),
                    },
                    unique_id,
                });
            }

            multi_cells.push(NmcrMultiCell {
                number_displayed_cells: displayed,
                number_loaded_cells: loaded,
                offset_data: relative_properties_offset,
                properties,
            });
        }

        // Campos ainda desconhecidos são preservados como dados brutos.
        Ok(Self {
            container,
            multi_cells,
            multi_cell_table_offset,
            properties_offset,
            unknown_header_fields: [unknown_header],
            unknown_header_words,
        })
    }

    /// Contêiner Nitro validado, incluindo seções opcionais.
    #[must_use]
    pub const fn container(&self) -> &NitroResourceFile<'a> {
        &self.container
    }

    /// Multicélulas na ordem original.
    #[must_use]
    pub fn multi_cells(&self) -> &[NmcrMultiCell] {
        &self.multi_cells
    }

    /// Quantidade de multicélulas disponíveis.
    #[must_use]
    pub fn multi_cell_count(&self) -> usize {
        self.multi_cells.len()
    }

    /// Retorna uma multicélula pelo índice.
    pub fn multi_cell(&self, index: usize) -> Result<&NmcrMultiCell, NmcrError> {
        self.multi_cells
            .get(index)
            .ok_or(NmcrError::MultiCellIndexOutOfRange {
                index,
                count: self.multi_cells.len(),
            })
    }

    /// Offset da tabela de multicélulas relativo ao início do payload MCBK.
    #[must_use]
    pub const fn multi_cell_table_offset(&self) -> u32 {
        self.multi_cell_table_offset
    }

    /// Offset global da área de propriedades relativo ao payload MCBK.
    #[must_use]
    pub const fn properties_offset(&self) -> u32 {
        self.properties_offset
    }

    /// Campo halfword desconhecido do cabeçalho MCBK.
    #[must_use]
    pub const fn unknown_header_fields(&self) -> [u16; 1] {
        self.unknown_header_fields
    }

    /// Words desconhecidos do cabeçalho MCBK, preservados sem interpretação.
    #[must_use]
    pub const fn unknown_header_words(&self) -> [u32; 2] {
        self.unknown_header_words
    }
}

fn read_u16_le(input: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([input[offset], input[offset + 1]])
}

fn read_i16_le(input: &[u8], offset: usize) -> i16 {
    i16::from_le_bytes([input[offset], input[offset + 1]])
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
    use super::{NmcrError, NmcrFile, NmcrFrameMode};
    use crate::NitroResourceKind;

    const FILE_HEADER_SIZE: usize = 0x10;
    const SECTION_HEADER_SIZE: usize = 0x08;
    const BANK_HEADER_SIZE: usize = 0x14;
    const MULTI_CELL_SIZE: usize = 0x08;
    const PROPERTY_SIZE: usize = 0x08;

    fn write_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn sample_nmcr(properties: &[(u16, i16, i16, u8, u8)]) -> Vec<u8> {
        let table_offset = BANK_HEADER_SIZE;
        let properties_offset = table_offset + MULTI_CELL_SIZE;
        let bank_size = properties_offset + properties.len() * PROPERTY_SIZE;
        let section_size = SECTION_HEADER_SIZE + bank_size;
        let file_size = FILE_HEADER_SIZE + section_size;
        let mut bytes = vec![0_u8; file_size];

        bytes[..4].copy_from_slice(b"RCMN");
        bytes[4..6].copy_from_slice(&[0xFF, 0xFE]);
        write_u16(&mut bytes, 6, 0x0100);
        write_u32(&mut bytes, 8, file_size as u32);
        write_u16(&mut bytes, 0x0C, FILE_HEADER_SIZE as u16);
        write_u16(&mut bytes, 0x0E, 1);

        let section = FILE_HEADER_SIZE;
        bytes[section..section + 4].copy_from_slice(b"KBCM");
        write_u32(&mut bytes, section + 4, section_size as u32);
        let bank = section + SECTION_HEADER_SIZE;
        write_u16(&mut bytes, bank, 1);
        write_u16(&mut bytes, bank + 2, 0xBEEF);
        write_u32(&mut bytes, bank + 4, table_offset as u32);
        write_u32(&mut bytes, bank + 8, properties_offset as u32);

        let record = bank + table_offset;
        write_u16(&mut bytes, record, properties.len() as u16);
        write_u16(&mut bytes, record + 2, properties.len() as u16);
        write_u32(
            &mut bytes,
            record + 4,
            (properties_offset - table_offset) as u32,
        );

        for (index, (sequence, x, y, mode, unique_id)) in properties.iter().enumerate() {
            let offset = bank + properties_offset + index * PROPERTY_SIZE;
            write_u16(&mut bytes, offset, *sequence);
            write_u16(&mut bytes, offset + 2, *x as u16);
            write_u16(&mut bytes, offset + 4, *y as u16);
            bytes[offset + 6] = *mode;
            bytes[offset + 7] = *unique_id;
        }

        bytes
    }

    #[test]
    fn parses_nmcr_multicell_properties_and_preserves_unknown_frame_modes() {
        let bytes = sample_nmcr(&[
            (3, -12, 24, 0x20, 0),
            (7, 32, -16, 0x21, 1),
            (9, 0, 0, 0xFE, 2),
        ]);
        let nmcr = NmcrFile::parse(&bytes).expect("NMCR sintético válido");

        assert_eq!(nmcr.container().kind(), NitroResourceKind::MultiCell);
        assert_eq!(nmcr.multi_cell_count(), 1);
        assert_eq!(nmcr.multi_cell_table_offset(), BANK_HEADER_SIZE as u32);
        assert_eq!(
            nmcr.properties_offset(),
            (BANK_HEADER_SIZE + MULTI_CELL_SIZE) as u32
        );
        let multi_cell = nmcr.multi_cell(0).unwrap();
        assert_eq!(multi_cell.number_displayed_cells(), 3);
        assert_eq!(multi_cell.number_loaded_cells(), 3);
        assert_eq!(multi_cell.properties().len(), 3);
        assert_eq!(multi_cell.properties()[0].sequence_index, 3);
        assert_eq!(multi_cell.properties()[0].translate_x, -12);
        assert_eq!(multi_cell.properties()[0].translate_y, 24);
        assert_eq!(
            multi_cell.properties()[0].frame_mode,
            NmcrFrameMode::ResetOnResume
        );
        assert_eq!(
            multi_cell.properties()[1].frame_mode,
            NmcrFrameMode::ContinueWhileHidden
        );
        assert_eq!(
            multi_cell.properties()[2].frame_mode,
            NmcrFrameMode::Other(0xFE)
        );
        assert_eq!(multi_cell.properties()[2].unique_id, 2);
    }

    #[test]
    fn rejects_truncated_multicell_bank_header() {
        let mut bytes = sample_nmcr(&[]);
        bytes.truncate(FILE_HEADER_SIZE + SECTION_HEADER_SIZE + 8);
        let truncated_file_size = bytes.len() as u32;
        write_u32(&mut bytes, 8, truncated_file_size);
        write_u32(
            &mut bytes,
            FILE_HEADER_SIZE + 4,
            (SECTION_HEADER_SIZE + 8) as u32,
        );
        assert!(matches!(
            NmcrFile::parse(&bytes),
            Err(NmcrError::TruncatedMultiCellBankHeader { .. })
        ));
    }

    #[test]
    fn accepts_empty_multicell_without_a_properties_table() {
        let mut bytes = sample_nmcr(&[]);
        let bank = FILE_HEADER_SIZE + SECTION_HEADER_SIZE;
        write_u32(&mut bytes, bank + 8, 0);
        let nmcr = NmcrFile::parse(&bytes).expect("área de propriedades vazia");
        assert_eq!(nmcr.multi_cell_count(), 1);
        assert_eq!(nmcr.multi_cell(0).unwrap().number_loaded_cells(), 0);
        assert!(nmcr.multi_cell(0).unwrap().properties().is_empty());
    }

    #[test]
    fn rejects_multicell_table_offsets_and_counts_outside_section() {
        let mut bad_offset = sample_nmcr(&[(0, 0, 0, 0x20, 0)]);
        let bank = FILE_HEADER_SIZE + SECTION_HEADER_SIZE;
        write_u32(&mut bad_offset, bank + 4, 0x10);
        assert!(matches!(
            NmcrFile::parse(&bad_offset),
            Err(NmcrError::InvalidMultiCellTableOffset { .. })
        ));

        let mut bad_count = sample_nmcr(&[(0, 0, 0, 0x20, 0)]);
        write_u16(&mut bad_count, bank, 2);
        write_u32(&mut bad_count, bank + 4, 0x20);
        assert!(matches!(
            NmcrFile::parse(&bad_count),
            Err(NmcrError::MultiCellTableOutOfBounds { .. })
        ));
    }

    #[test]
    fn rejects_misaligned_and_pre_area_property_offsets() {
        let mut misaligned = sample_nmcr(&[(0, 0, 0, 0x20, 0)]);
        let record = FILE_HEADER_SIZE + SECTION_HEADER_SIZE + BANK_HEADER_SIZE;
        write_u32(&mut misaligned, record + 4, 9);
        assert!(matches!(
            NmcrFile::parse(&misaligned),
            Err(NmcrError::MisalignedPropertyOffset { .. })
        ));

        let mut before_area = sample_nmcr(&[(0, 0, 0, 0x20, 0)]);
        write_u32(&mut before_area, record + 4, 0);
        assert!(matches!(
            NmcrFile::parse(&before_area),
            Err(NmcrError::PropertyOffsetBeforeDataArea { .. })
        ));
    }

    #[test]
    fn rejects_duplicate_unique_ids_within_a_multicell() {
        let bytes = sample_nmcr(&[(0, 0, 0, 0x20, 4), (1, 0, 0, 0x20, 4)]);
        assert!(matches!(
            NmcrFile::parse(&bytes),
            Err(NmcrError::DuplicateUniqueId {
                multi_cell_index: 0,
                unique_id: 4
            })
        ));
    }

    #[test]
    fn rejects_displayed_count_larger_than_loaded_count() {
        let mut bytes = sample_nmcr(&[(0, 0, 0, 0x20, 0)]);
        let record = FILE_HEADER_SIZE + SECTION_HEADER_SIZE + BANK_HEADER_SIZE;
        write_u16(&mut bytes, record, 2);
        write_u16(&mut bytes, record + 2, 1);
        assert!(matches!(
            NmcrFile::parse(&bytes),
            Err(NmcrError::DisplayedCountExceedsLoaded { .. })
        ));
    }

    #[test]
    fn rejects_property_offsets_outside_the_mcbk_payload() {
        let mut bytes = sample_nmcr(&[(0, 0, 0, 0x20, 0)]);
        let bank = FILE_HEADER_SIZE + SECTION_HEADER_SIZE;
        write_u32(&mut bytes, bank + 8, 0xFFFF);
        assert!(matches!(
            NmcrFile::parse(&bytes),
            Err(NmcrError::InvalidPropertiesOffset { .. })
        ));
    }

    #[test]
    fn rejects_property_records_truncated_by_section_end() {
        let mut bytes = sample_nmcr(&[(0, 0, 0, 0x20, 0)]);
        let record = FILE_HEADER_SIZE + SECTION_HEADER_SIZE + BANK_HEADER_SIZE;
        write_u16(&mut bytes, record, 2);
        write_u16(&mut bytes, record + 2, 2);
        assert!(matches!(
            NmcrFile::parse(&bytes),
            Err(NmcrError::PropertyOffsetBeforeDataArea { .. })
                | Err(NmcrError::PropertyRangeOutOfBounds { .. })
        ));
    }

    #[test]
    fn rejects_wrong_signature_and_missing_mcbk_section() {
        let mut wrong = sample_nmcr(&[]);
        wrong[..4].copy_from_slice(b"RNAN");
        assert!(matches!(
            NmcrFile::parse(&wrong),
            Err(NmcrError::WrongResourceSignature(_))
        ));

        let mut missing = sample_nmcr(&[]);
        missing[FILE_HEADER_SIZE..FILE_HEADER_SIZE + 4].copy_from_slice(b"KNBA");
        assert!(matches!(
            NmcrFile::parse(&missing),
            Err(NmcrError::MissingMultiCellBankSection)
        ));
    }

    #[test]
    fn rejects_out_of_range_multicell_index() {
        let bytes = sample_nmcr(&[]);
        let nmcr = NmcrFile::parse(&bytes).unwrap();
        assert!(matches!(
            nmcr.multi_cell(1),
            Err(NmcrError::MultiCellIndexOutOfRange { index: 1, count: 1 })
        ));
    }
}
