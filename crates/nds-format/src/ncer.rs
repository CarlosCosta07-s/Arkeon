//! Leitor seguro de células NCER (Nitro Cell Runtime).
//!
//! O parser interpreta o contêiner RECN, a seção CEBK, a tabela de células e
//! os atributos OAM de seis bytes. Os atributos são decodificados por máscaras
//! little-endian, sem transmutar estruturas nem depender do alinhamento do host.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::{NitroResourceError, NitroResourceFile, NitroResourceKind};

const CELL_BANK_SECTION_MAGIC: [u8; 4] = *b"KBEC";
const CELL_BANK_HEADER_SIZE: usize = 0x18;
const CELL_HEADER_SIZE: usize = 0x08;
const CELL_BOUNDS_SIZE: usize = 0x08;
const OBJECT_ATTRIBUTE_SIZE: usize = 0x06;
const TILE_PIXELS: u16 = 8;

const OBJECT_SIZE_TILES: [[u16; 4]; 4] = [[1, 2, 4, 8], [2, 4, 4, 8], [1, 1, 2, 4], [1, 2, 4, 8]];

/// Limites armazenados no registro estendido de uma célula.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NcerCellBounds {
    /// Limite direito inclusivo conforme o arquivo.
    pub right: i16,
    /// Limite inferior conforme o arquivo.
    pub bottom: i16,
    /// Limite esquerdo conforme o arquivo.
    pub left: i16,
    /// Limite superior conforme o arquivo.
    pub top: i16,
}

/// Dimensões de um objeto OAM em tiles e pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NcerObjectDimensions {
    /// Largura em tiles de 8 pixels.
    pub width_tiles: u16,
    /// Altura em tiles de 8 pixels.
    pub height_tiles: u16,
    /// Largura em pixels.
    pub width_pixels: u16,
    /// Altura em pixels.
    pub height_pixels: u16,
}

/// Atributos OAM de um objeto que compõe uma célula.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NcerObjectAttribute {
    /// Primeiro halfword OAM original.
    pub attr0: u16,
    /// Segundo halfword OAM original.
    pub attr1: u16,
    /// Terceiro halfword OAM original.
    pub attr2: u16,
}

impl NcerObjectAttribute {
    /// Coordenada X assinada de 9 bits.
    #[must_use]
    pub const fn position_x(self) -> i16 {
        let value = (self.attr1 & 0x01FF) as i16;
        if (value & 0x0100) != 0 {
            value - 0x0200
        } else {
            value
        }
    }

    /// Coordenada Y assinada de 8 bits.
    #[must_use]
    pub const fn position_y(self) -> i16 {
        (self.attr0 as u8 as i8) as i16
    }

    /// Indica que o objeto usa uma matriz affine.
    #[must_use]
    pub const fn transformable(self) -> bool {
        self.attr0 & (1 << 8) != 0
    }

    /// Indica que o objeto está desabilitado (bit 9 em OBJ não-afim).
    #[must_use]
    pub const fn disabled(self) -> bool {
        !self.transformable() && self.attr0 & (1 << 9) != 0
    }

    /// Indica modo double-size (bit 9 em OBJ afim).
    #[must_use]
    pub const fn double_sized(self) -> bool {
        self.transformable() && self.attr0 & (1 << 9) != 0
    }

    /// Modo OBJ bruto: normal, semitransparente, janela ou reservado.
    #[must_use]
    pub const fn object_mode(self) -> u8 {
        ((self.attr0 >> 10) & 0x03) as u8
    }

    /// Indica que o objeto usa mosaic.
    #[must_use]
    pub const fn mosaic(self) -> bool {
        self.attr0 & (1 << 12) != 0
    }

    /// Indica paleta de 256 cores; false representa paleta de 16 cores.
    #[must_use]
    pub const fn palette_256(self) -> bool {
        self.attr0 & (1 << 13) != 0
    }

    /// Código bruto de forma do objeto.
    #[must_use]
    pub const fn shape(self) -> u8 {
        ((self.attr0 >> 14) & 0x03) as u8
    }

    /// Índice da matriz afim compartilhada (cinco bits), se o objeto for afim.
    #[must_use]
    pub const fn affine_index(self) -> Option<u8> {
        if self.transformable() {
            Some(((self.attr1 >> 9) & 0x1F) as u8)
        } else {
            None
        }
    }

    /// Indica inversão horizontal (somente para OBJ não-afim).
    #[must_use]
    pub const fn horizontal_flip(self) -> bool {
        !self.transformable() && self.attr1 & (1 << 12) != 0
    }

    /// Indica inversão vertical (somente para OBJ não-afim).
    #[must_use]
    pub const fn vertical_flip(self) -> bool {
        !self.transformable() && self.attr1 & (1 << 13) != 0
    }

    /// Código bruto do tamanho do objeto.
    #[must_use]
    pub const fn size(self) -> u8 {
        ((self.attr1 >> 14) & 0x03) as u8
    }

    /// Primeiro tile usado pelo objeto no NCGR.
    #[must_use]
    pub const fn tile_index(self) -> u16 {
        self.attr2 & 0x03FF
    }

    /// Prioridade OAM; valor menor é desenhado à frente.
    #[must_use]
    pub const fn priority(self) -> u8 {
        ((self.attr2 >> 10) & 0x03) as u8
    }

    /// Índice da paleta de 16 cores.
    #[must_use]
    pub const fn palette_index(self) -> u8 {
        ((self.attr2 >> 12) & 0x0F) as u8
    }

    /// Dimensões inferidas dos códigos de forma e tamanho.
    ///
    /// Forma 3 é reservada no formato e retorna None. As dimensões não
    /// substituem a validação do mapeamento de tiles do NCGR.
    #[must_use]
    pub const fn dimensions(self) -> Option<NcerObjectDimensions> {
        let shape = self.shape() as usize;
        if shape == 3 {
            return None;
        }
        let size = self.size() as usize;
        let width_tiles = OBJECT_SIZE_TILES[shape][size];
        let height_tiles = OBJECT_SIZE_TILES[3 - shape][size];
        Some(NcerObjectDimensions {
            width_tiles,
            height_tiles,
            width_pixels: width_tiles * TILE_PIXELS,
            height_pixels: height_tiles * TILE_PIXELS,
        })
    }
}

/// Registro da tabela CEBK que descreve uma célula.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NcerCell {
    number_objects: usize,
    offset_objects: usize,
    unknown: [u8; 2],
    bounds: Option<NcerCellBounds>,
}

impl NcerCell {
    /// Quantidade de atributos OAM que compõem a célula.
    #[must_use]
    pub const fn number_objects(self) -> usize {
        self.number_objects
    }

    /// Offset original dos atributos relativo à área de objetos.
    #[must_use]
    pub const fn offset_objects(self) -> usize {
        self.offset_objects
    }

    /// Dois bytes ainda não interpretados do cabeçalho da célula.
    #[must_use]
    pub const fn unknown_fields(self) -> [u8; 2] {
        self.unknown
    }

    /// Limites opcionais incluídos quando CEBK.useBounds é 1.
    #[must_use]
    pub const fn bounds(self) -> Option<NcerCellBounds> {
        self.bounds
    }
}

/// Erros ao interpretar um banco NCER/CEBK.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NcerError {
    /// O cabeçalho Nitro comum ou uma seção está malformada.
    Nitro(NitroResourceError),
    /// A assinatura do contêiner não é RECN.
    WrongResourceSignature([u8; 4]),
    /// A seção CEBK não existe.
    MissingCellBankSection,
    /// A seção CEBK não contém seu cabeçalho fixo de 24 bytes.
    TruncatedCellBankHeader {
        /// Bytes disponíveis no payload CEBK.
        available: usize,
        /// Bytes mínimos necessários.
        required: usize,
    },
    /// O campo useBounds só aceita 0 ou 1.
    InvalidUseBounds(u16),
    /// O offset da tabela de células aponta para dentro do cabeçalho ou além.
    InvalidCellTableOffset {
        /// Offset relativo ao payload CEBK.
        offset: u32,
        /// Mínimo permitido.
        minimum: usize,
        /// Bytes disponíveis.
        available: usize,
    },
    /// A tabela de células excede o payload CEBK.
    CellTableOutOfBounds {
        /// Offset relativo ao payload CEBK.
        offset: u32,
        /// Número de células.
        count: usize,
        /// Tamanho de cada registro.
        entry_size: usize,
        /// Bytes disponíveis.
        available: usize,
    },
    /// O offset de atributos de uma célula está desalinhado.
    MisalignedObjectOffset {
        /// Índice da célula.
        cell_index: usize,
        /// Offset relativo à área de atributos.
        offset: u32,
    },
    /// A faixa de atributos de uma célula excede a área de objetos.
    ObjectRangeOutOfBounds {
        /// Índice da célula.
        cell_index: usize,
        /// Offset relativo à área de atributos.
        offset: u32,
        /// Número de atributos solicitados.
        count: usize,
        /// Bytes disponíveis na área de objetos.
        available: usize,
    },
    /// O índice de célula solicitado não existe.
    CellIndexOutOfRange {
        /// Índice solicitado.
        index: usize,
        /// Quantidade de células no banco.
        count: usize,
    },
}

impl Display for NcerError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nitro(error) => write!(formatter, "contêiner Nitro inválido: {error}"),
            Self::WrongResourceSignature(signature) => write!(
                formatter,
                "assinatura NCER inválida: {}",
                String::from_utf8_lossy(signature)
            ),
            Self::MissingCellBankSection => formatter.write_str("seção CEBK (Cell Bank) ausente"),
            Self::TruncatedCellBankHeader {
                available,
                required,
            } => write!(
                formatter,
                "cabeçalho CEBK truncado: {available} bytes disponíveis, {required} necessários"
            ),
            Self::InvalidUseBounds(value) => {
                write!(formatter, "CEBK.useBounds inválido: {value}")
            }
            Self::InvalidCellTableOffset {
                offset,
                minimum,
                available,
            } => write!(
                formatter,
                "offset da tabela CEBK inválido: {offset:#x}, mínimo {minimum:#x}, payload {available:#x}"
            ),
            Self::CellTableOutOfBounds {
                offset,
                count,
                entry_size,
                available,
            } => write!(
                formatter,
                "tabela CEBK fora da seção: offset {offset:#x}, {count} células de {entry_size} bytes, payload {available:#x}"
            ),
            Self::MisalignedObjectOffset { cell_index, offset } => write!(
                formatter,
                "offset de atributos {offset:#x} desalinhado na célula NCER {cell_index}"
            ),
            Self::ObjectRangeOutOfBounds {
                cell_index,
                offset,
                count,
                available,
            } => write!(
                formatter,
                "atributos da célula NCER {cell_index} em {offset:#x}, quantidade {count}, excedem a área de {available} bytes"
            ),
            Self::CellIndexOutOfRange { index, count } => {
                write!(formatter, "célula NCER {index} fora do limite de {count}")
            }
        }
    }
}

impl Error for NcerError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Nitro(error) => Some(error),
            _ => None,
        }
    }
}

impl From<NitroResourceError> for NcerError {
    fn from(error: NitroResourceError) -> Self {
        Self::Nitro(error)
    }
}

/// Iterador de atributos OAM de uma célula, sem cópia prévia do payload.
#[derive(Debug, Clone)]
pub struct NcerObjectIter<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl Iterator for NcerObjectIter<'_> {
    type Item = NcerObjectAttribute;

    fn next(&mut self) -> Option<Self::Item> {
        let end = self.offset.checked_add(OBJECT_ATTRIBUTE_SIZE)?;
        let bytes = self.bytes.get(self.offset..end)?;
        self.offset = end;
        Some(NcerObjectAttribute {
            attr0: read_u16_le(bytes, 0),
            attr1: read_u16_le(bytes, 2),
            attr2: read_u16_le(bytes, 4),
        })
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = (self.bytes.len().saturating_sub(self.offset)) / OBJECT_ATTRIBUTE_SIZE;
        (remaining, Some(remaining))
    }
}

impl ExactSizeIterator for NcerObjectIter<'_> {}

/// Banco NCER validado com registros de célula e atributos emprestados.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NcerFile<'a> {
    container: NitroResourceFile<'a>,
    cells: Vec<NcerCell>,
    object_data: &'a [u8],
    use_bounds: bool,
    size_boundary: u32,
    unknown_header_fields: [u32; 3],
}

impl<'a> NcerFile<'a> {
    /// Valida um NCER e indexa células e atributos OAM.
    pub fn parse(input: &'a [u8]) -> Result<Self, NcerError> {
        let container = NitroResourceFile::parse(input)?;
        if container.kind() != NitroResourceKind::Cell {
            return Err(NcerError::WrongResourceSignature(container.signature()));
        }

        let section = container
            .sections()
            .iter()
            .find(|section| section.signature() == CELL_BANK_SECTION_MAGIC)
            .ok_or(NcerError::MissingCellBankSection)?;
        let payload = section.payload();
        if payload.len() < CELL_BANK_HEADER_SIZE {
            return Err(NcerError::TruncatedCellBankHeader {
                available: payload.len(),
                required: CELL_BANK_HEADER_SIZE,
            });
        }

        let cell_count = usize::from(read_u16_le(payload, 0));
        let use_bounds_raw = read_u16_le(payload, 2);
        if use_bounds_raw > 1 {
            return Err(NcerError::InvalidUseBounds(use_bounds_raw));
        }
        let use_bounds = use_bounds_raw == 1;
        let cell_offset = read_u32_le(payload, 4);
        let size_boundary = read_u32_le(payload, 8);
        let unknown_header_fields = [
            read_u32_le(payload, 12),
            read_u32_le(payload, 16),
            read_u32_le(payload, 20),
        ];

        let cell_entry_size = if use_bounds {
            CELL_HEADER_SIZE + CELL_BOUNDS_SIZE
        } else {
            CELL_HEADER_SIZE
        };
        let cell_start = usize::try_from(cell_offset).unwrap_or(usize::MAX);
        if cell_start < CELL_BANK_HEADER_SIZE || cell_start > payload.len() {
            return Err(NcerError::InvalidCellTableOffset {
                offset: cell_offset,
                minimum: CELL_BANK_HEADER_SIZE,
                available: payload.len(),
            });
        }
        let cell_table_size =
            cell_count
                .checked_mul(cell_entry_size)
                .ok_or(NcerError::CellTableOutOfBounds {
                    offset: cell_offset,
                    count: cell_count,
                    entry_size: cell_entry_size,
                    available: payload.len(),
                })?;
        let cell_table_end =
            cell_start
                .checked_add(cell_table_size)
                .ok_or(NcerError::CellTableOutOfBounds {
                    offset: cell_offset,
                    count: cell_count,
                    entry_size: cell_entry_size,
                    available: payload.len(),
                })?;
        if cell_table_end > payload.len() {
            return Err(NcerError::CellTableOutOfBounds {
                offset: cell_offset,
                count: cell_count,
                entry_size: cell_entry_size,
                available: payload.len(),
            });
        }

        let object_data = &payload[cell_table_end..];
        let mut cells = Vec::new();
        cells
            .try_reserve_exact(cell_count)
            .map_err(|_| NcerError::CellTableOutOfBounds {
                offset: cell_offset,
                count: cell_count,
                entry_size: cell_entry_size,
                available: payload.len(),
            })?;

        for cell_index in 0..cell_count {
            let start = cell_start + cell_index * cell_entry_size;
            let entry = &payload[start..start + cell_entry_size];
            let number_objects = usize::from(read_u16_le(entry, 0));
            let unknown = [entry[2], entry[3]];
            let offset_objects_raw = read_u32_le(entry, 4);
            let offset_objects = usize::try_from(offset_objects_raw).unwrap_or(usize::MAX);
            if !offset_objects.is_multiple_of(2) {
                return Err(NcerError::MisalignedObjectOffset {
                    cell_index,
                    offset: offset_objects_raw,
                });
            }
            let object_bytes = number_objects.checked_mul(OBJECT_ATTRIBUTE_SIZE).ok_or(
                NcerError::ObjectRangeOutOfBounds {
                    cell_index,
                    offset: offset_objects_raw,
                    count: number_objects,
                    available: object_data.len(),
                },
            )?;
            let object_end = offset_objects.checked_add(object_bytes).ok_or(
                NcerError::ObjectRangeOutOfBounds {
                    cell_index,
                    offset: offset_objects_raw,
                    count: number_objects,
                    available: object_data.len(),
                },
            )?;
            if object_end > object_data.len() {
                return Err(NcerError::ObjectRangeOutOfBounds {
                    cell_index,
                    offset: offset_objects_raw,
                    count: number_objects,
                    available: object_data.len(),
                });
            }

            let bounds = if use_bounds {
                Some(NcerCellBounds {
                    right: read_i16_le(entry, 8),
                    bottom: read_i16_le(entry, 10),
                    left: read_i16_le(entry, 12),
                    top: read_i16_le(entry, 14),
                })
            } else {
                None
            };
            cells.push(NcerCell {
                number_objects,
                offset_objects,
                unknown,
                bounds,
            });
        }

        Ok(Self {
            container,
            cells,
            object_data,
            use_bounds,
            size_boundary,
            unknown_header_fields,
        })
    }

    /// Contêiner Nitro validado, incluindo seções LABL/UEXT opcionais.
    #[must_use]
    pub const fn container(&self) -> &NitroResourceFile<'a> {
        &self.container
    }

    /// Células na ordem original do banco.
    #[must_use]
    pub fn cells(&self) -> &[NcerCell] {
        &self.cells
    }

    /// Quantidade de células.
    #[must_use]
    pub fn cell_count(&self) -> usize {
        self.cells.len()
    }

    /// Indica se os registros incluem bounds de célula.
    #[must_use]
    pub const fn uses_bounds(&self) -> bool {
        self.use_bounds
    }

    /// Valor bruto de sizeBoundary do CEBK.
    #[must_use]
    pub const fn size_boundary(&self) -> u32 {
        self.size_boundary
    }

    /// Size boundary convertido para pixels, conforme a unidade de 64 bytes.
    #[must_use]
    pub const fn size_boundary_pixels(&self) -> u64 {
        (self.size_boundary as u64) << 6
    }

    /// Campos de cabeçalho ainda não interpretados.
    #[must_use]
    pub const fn unknown_header_fields(&self) -> [u32; 3] {
        self.unknown_header_fields
    }

    /// Retorna uma célula pelo índice.
    pub fn cell(&self, index: usize) -> Result<&NcerCell, NcerError> {
        self.cells.get(index).ok_or(NcerError::CellIndexOutOfRange {
            index,
            count: self.cells.len(),
        })
    }

    /// Itera os atributos OAM da célula, sem copiar o payload.
    pub fn objects(&self, cell_index: usize) -> Result<NcerObjectIter<'a>, NcerError> {
        let cell = self.cell(cell_index)?;
        let byte_count = cell.number_objects * OBJECT_ATTRIBUTE_SIZE;
        let end = cell.offset_objects + byte_count;
        Ok(NcerObjectIter {
            bytes: &self.object_data[cell.offset_objects..end],
            offset: 0,
        })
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

fn read_i16_le(input: &[u8], offset: usize) -> i16 {
    i16::from_le_bytes([input[offset], input[offset + 1]])
}

#[cfg(test)]
mod tests {
    use super::{NcerError, NcerFile};

    const FILE_HEADER_SIZE: usize = 0x10;
    const SECTION_HEADER_SIZE: usize = 0x08;
    const CEBK_HEADER_SIZE: usize = 0x18;
    const CELL_ENTRY_SIZE: usize = 0x10;
    const OBJECT_SIZE: usize = 0x06;

    fn write_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn write_i16(bytes: &mut [u8], offset: usize, value: i16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn sample_ncer(use_bounds: bool) -> Vec<u8> {
        let cell_count = 2_usize;
        let cell_entry_size = if use_bounds { CELL_ENTRY_SIZE } else { 8 };
        let cell_offset = CEBK_HEADER_SIZE;
        let object_offset = cell_offset + cell_count * cell_entry_size;
        let object_size = 3 * OBJECT_SIZE;
        let bank_size = object_offset + object_size;
        let section_size = SECTION_HEADER_SIZE + bank_size;
        let file_size = FILE_HEADER_SIZE + section_size;
        let mut bytes = vec![0_u8; file_size];

        bytes[0..4].copy_from_slice(b"RECN");
        bytes[4..6].copy_from_slice(&[0xFF, 0xFE]);
        write_u16(&mut bytes, 6, 0x0100);
        write_u32(&mut bytes, 8, file_size as u32);
        write_u16(&mut bytes, 0x0C, FILE_HEADER_SIZE as u16);
        write_u16(&mut bytes, 0x0E, 1);

        let section = FILE_HEADER_SIZE;
        bytes[section..section + 4].copy_from_slice(b"KBEC");
        write_u32(&mut bytes, section + 4, section_size as u32);
        let bank = section + SECTION_HEADER_SIZE;
        write_u16(&mut bytes, bank, cell_count as u16);
        write_u16(&mut bytes, bank + 2, if use_bounds { 1 } else { 0 });
        write_u32(&mut bytes, bank + 4, cell_offset as u32);
        write_u32(&mut bytes, bank + 8, 0x20);
        write_u32(&mut bytes, bank + 12, 0x1122_3344);
        write_u32(&mut bytes, bank + 16, 0x5566_7788);
        write_u32(&mut bytes, bank + 20, 0x99AA_BBCC);

        let cell0 = bank + cell_offset;
        write_u16(&mut bytes, cell0, 2);
        bytes[cell0 + 2] = 0x12;
        bytes[cell0 + 3] = 0x34;
        write_u32(&mut bytes, cell0 + 4, 0);
        let cell1 = cell0 + cell_entry_size;
        write_u16(&mut bytes, cell1, 1);
        bytes[cell1 + 2] = 0x56;
        bytes[cell1 + 3] = 0x78;
        write_u32(&mut bytes, cell1 + 4, (2 * OBJECT_SIZE) as u32);

        if use_bounds {
            write_i16(&mut bytes, cell0 + 8, 16);
            write_i16(&mut bytes, cell0 + 10, 32);
            write_i16(&mut bytes, cell0 + 12, -16);
            write_i16(&mut bytes, cell0 + 14, -32);
            write_i16(&mut bytes, cell1 + 8, 8);
            write_i16(&mut bytes, cell1 + 10, 12);
            write_i16(&mut bytes, cell1 + 12, -8);
            write_i16(&mut bytes, cell1 + 14, -12);
        }

        let object_data = bank + object_offset;
        // Object 0: x=-1, y=-6, affine, both flips, square 8x8 tiles.
        write_u16(&mut bytes, object_data, 0x01FA);
        write_u16(&mut bytes, object_data + 2, 0xF5FF);
        write_u16(&mut bytes, object_data + 4, 0x3417);
        // Object 1: horizontal 8x4 tiles, 256-color palette.
        write_u16(&mut bytes, object_data + OBJECT_SIZE, 0x6005);
        write_u16(&mut bytes, object_data + OBJECT_SIZE + 2, 0xC000);
        write_u16(&mut bytes, object_data + OBJECT_SIZE + 4, 0x2C03);
        // Object 2: vertical 1x4 tiles, no affine transform.
        write_u16(&mut bytes, object_data + 2 * OBJECT_SIZE, 0x8007);
        write_u16(&mut bytes, object_data + 2 * OBJECT_SIZE + 2, 0x400A);
        write_u16(&mut bytes, object_data + 2 * OBJECT_SIZE + 4, 0x1009);

        bytes
    }

    #[test]
    fn parses_bounds_cells_and_decodes_oam_attributes() {
        let bytes = sample_ncer(true);
        let bank = NcerFile::parse(&bytes).expect("NCER sintético válido");
        assert_eq!(bank.cell_count(), 2);
        assert!(bank.uses_bounds());
        assert_eq!(bank.size_boundary(), 0x20);
        assert_eq!(bank.size_boundary_pixels(), 0x800);
        assert_eq!(
            bank.unknown_header_fields(),
            [0x1122_3344, 0x5566_7788, 0x99AA_BBCC]
        );
        assert_eq!(
            bank.cell(0).unwrap().bounds(),
            Some(super::NcerCellBounds {
                right: 16,
                bottom: 32,
                left: -16,
                top: -32,
            })
        );
        assert_eq!(bank.cell(0).unwrap().unknown_fields(), [0x12, 0x34]);

        let objects: Vec<_> = bank.objects(0).unwrap().collect();
        assert_eq!(objects.len(), 2);
        let first = objects[0];
        assert_eq!((first.position_x(), first.position_y()), (-1, -6));
        assert!(first.transformable());
        assert!(!first.double_sized());
        assert_eq!(first.object_mode(), 0);
        assert!(!first.mosaic());
        assert!(!first.palette_256());
        assert_eq!(first.shape(), 0);
        assert_eq!(first.affine_index(), Some(26));
        assert!(!first.horizontal_flip());
        assert!(!first.vertical_flip());
        assert_eq!(first.size(), 3);
        assert_eq!(first.tile_index(), 0x017);
        assert_eq!(first.priority(), 1);
        assert_eq!(first.palette_index(), 3);
        assert_eq!(
            first.dimensions(),
            Some(super::NcerObjectDimensions {
                width_tiles: 8,
                height_tiles: 8,
                width_pixels: 64,
                height_pixels: 64,
            })
        );
        let second = objects[1];
        assert!(second.palette_256());
        assert_eq!(second.shape(), 1);
        assert_eq!(
            second.dimensions().unwrap(),
            super::NcerObjectDimensions {
                width_tiles: 8,
                height_tiles: 4,
                width_pixels: 64,
                height_pixels: 32,
            }
        );
    }

    #[test]
    fn parses_cells_without_bounds_and_reads_second_cell_objects() {
        let bytes = sample_ncer(false);
        let bank = NcerFile::parse(&bytes).expect("NCER sem bounds válido");
        assert!(!bank.uses_bounds());
        assert_eq!(bank.cell(0).unwrap().bounds(), None);
        assert_eq!(bank.cell(1).unwrap().unknown_fields(), [0x56, 0x78]);
        let second = bank.objects(1).unwrap().next().unwrap();
        assert_eq!(second.position_y(), 7);
        assert_eq!(second.position_x(), 10);
        assert_eq!(second.dimensions().unwrap().width_tiles, 1);
        assert_eq!(second.dimensions().unwrap().height_tiles, 4);
    }

    #[test]
    fn affine_and_non_affine_reuse_attr1_bits_with_contextual_meanings() {
        use super::NcerObjectAttribute;

        let affine = NcerObjectAttribute {
            attr0: 0x0300,
            attr1: 0xF5FF,
            attr2: 0,
        };
        assert!(affine.transformable());
        assert!(affine.double_sized());
        assert!(!affine.disabled());
        assert_eq!(affine.affine_index(), Some(26));
        assert!(!affine.horizontal_flip());
        assert!(!affine.vertical_flip());

        let flipped = NcerObjectAttribute {
            attr0: 0,
            attr1: 0x3000,
            attr2: 0,
        };
        assert!(!flipped.transformable());
        assert!(!flipped.double_sized());
        assert!(!flipped.disabled());
        assert_eq!(flipped.affine_index(), None);
        assert!(flipped.horizontal_flip());
        assert!(flipped.vertical_flip());

        let disabled = NcerObjectAttribute {
            attr0: 0x0200,
            attr1: 0,
            attr2: 0,
        };
        assert!(disabled.disabled());
        assert!(!disabled.double_sized());
    }

    #[test]
    fn preserves_reserved_shape_and_checks_cell_indices() {
        let mut bytes = sample_ncer(false);
        let section = FILE_HEADER_SIZE;
        let bank = section + SECTION_HEADER_SIZE;
        let object_data = bank + CEBK_HEADER_SIZE + 2 * 8;
        write_u16(&mut bytes, object_data + OBJECT_SIZE * 2, 0xC000);
        let parsed = NcerFile::parse(&bytes).unwrap();
        assert_eq!(
            parsed.objects(1).unwrap().next().unwrap().dimensions(),
            None
        );
        assert!(matches!(
            parsed.cell(99),
            Err(NcerError::CellIndexOutOfRange {
                index: 99,
                count: 2
            })
        ));
    }

    #[test]
    fn rejects_invalid_cell_table_and_object_ranges() {
        let mut bad_cell_table = sample_ncer(false);
        let bank = FILE_HEADER_SIZE + SECTION_HEADER_SIZE;
        write_u32(&mut bad_cell_table, bank + 4, 0xFFFF_FFF0);
        assert!(matches!(
            NcerFile::parse(&bad_cell_table),
            Err(NcerError::InvalidCellTableOffset { .. })
        ));

        let mut bad_object = sample_ncer(false);
        let first_cell = bank + CEBK_HEADER_SIZE;
        write_u32(&mut bad_object, first_cell + 4, 0xFFFF_FFF0);
        assert!(matches!(
            NcerFile::parse(&bad_object),
            Err(NcerError::MisalignedObjectOffset { .. })
                | Err(NcerError::ObjectRangeOutOfBounds { .. })
        ));
    }

    #[test]
    fn rejects_wrong_signature_invalid_bounds_and_misaligned_objects() {
        let mut wrong_signature = sample_ncer(false);
        wrong_signature[0..4].copy_from_slice(b"RGCN");
        assert!(matches!(
            NcerFile::parse(&wrong_signature),
            Err(NcerError::WrongResourceSignature(signature)) if signature == *b"RGCN"
        ));

        let mut invalid_bounds = sample_ncer(false);
        let bank = FILE_HEADER_SIZE + SECTION_HEADER_SIZE;
        write_u16(&mut invalid_bounds, bank + 2, 2);
        assert!(matches!(
            NcerFile::parse(&invalid_bounds),
            Err(NcerError::InvalidUseBounds(2))
        ));

        let mut misaligned = sample_ncer(false);
        let first_cell = bank + CEBK_HEADER_SIZE;
        write_u32(&mut misaligned, first_cell + 4, 1);
        assert!(matches!(
            NcerFile::parse(&misaligned),
            Err(NcerError::MisalignedObjectOffset {
                cell_index: 0,
                offset: 1
            })
        ));
    }
}
