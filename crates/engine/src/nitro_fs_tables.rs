//! Armazenamento e carregamento das tabelas FAT/FNT no contrato FS_LoadTable.
//!
//! O parser NitroFS usa metadados próprios para acesso seguro. Platinum também
//! espera que FS_GetTableSize/FS_LoadTable reservem e preencham uma cópia bruta
//! das tabelas no heap do jogo. Este módulo mantém essa cópia separada da ABI C.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;

use arkeon_cartridge::{HeaderError, MAX_NDS_OVERLAY_TABLE_SIZE, NDS_HEADER_LENGTH, NdsHeader};

const TABLE_ALIGNMENT: usize = 32;
const TABLE_ALIGNMENT_PADDING: u32 = 32;
const MAX_FNT_SIZE: u32 = 16 * 1024 * 1024;
const MAX_FAT_SIZE: u32 = 8 * 65_536;

/// Falhas ao validar ou carregar as tabelas NitroFS brutas.
#[derive(Debug)]
pub enum NitroFsTableError {
    /// Falha ao ler o arquivo do cartucho.
    Io(io::Error),
    /// Cabeçalho NDS inválido ou imagem truncada.
    Header(HeaderError),
    /// FNT/FAT/overlay aponta para uma região inválida da imagem.
    InvalidTableRange {
        /// Nome da região.
        table: &'static str,
        /// Offset absoluto declarado.
        offset: u32,
        /// Comprimento declarado.
        size: u32,
        /// Comprimento real da imagem.
        image_size: u64,
    },
    /// FNT ou FAT excede o limite de leitura seguro.
    TableTooLarge {
        /// Nome da tabela.
        table: &'static str,
        /// Comprimento encontrado.
        size: u32,
        /// Limite permitido.
        maximum: u32,
    },
    /// A FAT não contém um número inteiro de entradas de oito bytes.
    InvalidFatSize(u32),
    /// Duas tabelas ocupam a mesma região da imagem.
    OverlappingTables {
        /// Primeira tabela.
        first: &'static str,
        /// Segunda tabela.
        second: &'static str,
    },
    /// O tamanho total, incluindo alinhamento, excede u32.
    RequiredSizeOverflow,
    /// Não foi possível reservar espaço para os bytes da tabela.
    AllocationFailed(u32),
}

impl Display for NitroFsTableError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "erro de leitura das tabelas NitroFS: {error}"),
            Self::Header(error) => write!(formatter, "cabeçalho NDS inválido: {error}"),
            Self::InvalidTableRange {
                table,
                offset,
                size,
                image_size,
            } => write!(
                formatter,
                "tabela {table} fora da ROM: offset {offset:#x}, tamanho {size:#x}, ROM {image_size:#x}"
            ),
            Self::TableTooLarge {
                table,
                size,
                maximum,
            } => write!(
                formatter,
                "tabela {table} tem {size} bytes; limite seguro {maximum}"
            ),
            Self::InvalidFatSize(size) => {
                write!(
                    formatter,
                    "tamanho FAT inválido para entradas de 8 bytes: {size}"
                )
            }
            Self::OverlappingTables { first, second } => {
                write!(formatter, "tabelas {first} e {second} se sobrepõem")
            }
            Self::RequiredSizeOverflow => {
                formatter.write_str("tamanho FAT/FNT alinhado excede o limite u32")
            }
            Self::AllocationFailed(size) => {
                write!(
                    formatter,
                    "não foi possível reservar {size} bytes de tabelas"
                )
            }
        }
    }
}

impl Error for NitroFsTableError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Header(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for NitroFsTableError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<HeaderError> for NitroFsTableError {
    fn from(error: HeaderError) -> Self {
        Self::Header(error)
    }
}

/// Resultado do FS_LoadTable, com posições relativas ao buffer fornecido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NitroFsLoadedTables {
    /// Byte inicial da FAT dentro do buffer do jogo.
    pub fat_offset: usize,
    /// Comprimento da FAT em bytes.
    pub fat_size: usize,
    /// Byte inicial da FNT dentro do buffer do jogo.
    pub fnt_offset: usize,
    /// Comprimento da FNT em bytes.
    pub fnt_size: usize,
    /// Espaço total exigido pelo contrato FS_GetTableSize.
    pub required_size: usize,
}

impl NitroFsLoadedTables {
    /// Intervalo da FAT no buffer carregado.
    #[must_use]
    pub fn fat_range(self) -> Range<usize> {
        self.fat_offset..self.fat_offset + self.fat_size
    }

    /// Intervalo da FNT no buffer carregado.
    #[must_use]
    pub fn fnt_range(self) -> Range<usize> {
        self.fnt_offset..self.fnt_offset + self.fnt_size
    }
}

/// Visão somente leitura das tabelas carregadas num buffer emprestado.
///
/// O empréstimo mantém a memória viva e impede que o chamador a reutilize ou
/// modifique enquanto a sessão consulta FAT/FNT por esta visão.
#[derive(Debug, Clone, Copy)]
pub struct NitroFsTableView<'a> {
    memory: &'a [u8],
    layout: NitroFsLoadedTables,
}

impl<'a> NitroFsTableView<'a> {
    /// Metadados de posição, comprimento e tamanho requerido.
    #[must_use]
    pub const fn layout(&self) -> NitroFsLoadedTables {
        self.layout
    }

    /// Bytes FAT alinhados, preservando todos os offsets originais.
    #[must_use]
    pub fn fat(&self) -> &'a [u8] {
        &self.memory[self.layout.fat_range()]
    }

    /// Bytes FNT colocados imediatamente após a FAT.
    #[must_use]
    pub fn fnt(&self) -> &'a [u8] {
        &self.memory[self.layout.fnt_range()]
    }

    /// Buffer completo emprestado, incluindo deslocamento de alinhamento e margem.
    #[must_use]
    pub const fn buffer(&self) -> &'a [u8] {
        self.memory
    }
}

/// Cópia imutável das regiões FAT/FNT e tamanho exigido pelo NitroSDK.
///
/// A construção valida limites e interseções das tabelas do cabeçalho, limita
/// alocações e mantém a ordem FAT-antes-de-FNT usada por FS_LoadArchiveTables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NitroFsTableImage {
    fat_image_offset: u32,
    fnt_image_offset: u32,
    fat: Vec<u8>,
    fnt: Vec<u8>,
    required_size: u32,
}

impl NitroFsTableImage {
    /// Lê as tabelas brutas de um cartucho já selecionado pelo usuário.
    pub fn read_from<R: Read + Seek>(mut reader: R) -> Result<Self, NitroFsTableError> {
        let image_size = reader.seek(SeekFrom::End(0))?;
        if image_size < NDS_HEADER_LENGTH as u64 {
            return Err(HeaderError::TooShort {
                actual: usize::try_from(image_size).unwrap_or(usize::MAX),
                required: NDS_HEADER_LENGTH,
            }
            .into());
        }

        reader.seek(SeekFrom::Start(0))?;
        let mut header_bytes = [0_u8; NDS_HEADER_LENGTH];
        reader.read_exact(&mut header_bytes)?;
        let header = NdsHeader::parse(&header_bytes)?;
        header.validate_image_length(image_size)?;

        let fnt_offset = header.fnt_offset();
        let fnt_size = header.fnt_size();
        let fat_offset = header.fat_offset();
        let fat_size = header.fat_size();

        if fnt_size > MAX_FNT_SIZE {
            return Err(NitroFsTableError::TableTooLarge {
                table: "FNT",
                size: fnt_size,
                maximum: MAX_FNT_SIZE,
            });
        }
        if fat_size > MAX_FAT_SIZE {
            return Err(NitroFsTableError::TableTooLarge {
                table: "FAT",
                size: fat_size,
                maximum: MAX_FAT_SIZE,
            });
        }
        if fat_size == 0 || fat_size % 8 != 0 {
            return Err(NitroFsTableError::InvalidFatSize(fat_size));
        }

        let fnt_range = validate_table_range("FNT", fnt_offset, fnt_size, image_size)?;
        let fat_range = validate_table_range("FAT", fat_offset, fat_size, image_size)?;
        let arm9_range = optional_overlay_range(
            "ARM9 overlays",
            header.arm9_overlay_offset(),
            header.arm9_overlay_size(),
            image_size,
        )?;
        let arm7_range = optional_overlay_range(
            "ARM7 overlays",
            header.arm7_overlay_offset(),
            header.arm7_overlay_size(),
            image_size,
        )?;

        let mut ranges = vec![("FNT", fnt_range), ("FAT", fat_range)];
        if let Some(range) = arm9_range {
            ranges.push(("ARM9 overlays", range));
        }
        if let Some(range) = arm7_range {
            ranges.push(("ARM7 overlays", range));
        }
        for first in 0..ranges.len() {
            for second in (first + 1)..ranges.len() {
                if ranges_overlap(&ranges[first].1, &ranges[second].1) {
                    return Err(NitroFsTableError::OverlappingTables {
                        first: ranges[first].0,
                        second: ranges[second].0,
                    });
                }
            }
        }

        let fat = read_region(&mut reader, fat_offset, fat_size)?;
        let fnt = read_region(&mut reader, fnt_offset, fnt_size)?;
        let required_size = required_table_size(fat_size, fnt_size)?;

        Ok(Self {
            fat_image_offset: fat_offset,
            fnt_image_offset: fnt_offset,
            fat,
            fnt,
            required_size,
        })
    }

    /// Offset original da FAT dentro da imagem de cartucho.
    #[must_use]
    pub const fn fat_image_offset(&self) -> u32 {
        self.fat_image_offset
    }

    /// Offset original da FNT dentro da imagem de cartucho.
    #[must_use]
    pub const fn fnt_image_offset(&self) -> u32 {
        self.fnt_image_offset
    }

    /// Tamanho retornado pelo equivalente a FS_GetTableSize/FS_TryLoadTable(NULL, 0).
    #[must_use]
    pub const fn required_size(&self) -> u32 {
        self.required_size
    }

    /// Tamanho bruto da tabela FAT.
    #[must_use]
    pub fn fat_size(&self) -> usize {
        self.fat.len()
    }

    /// Tamanho bruto da tabela FNT.
    #[must_use]
    pub fn fnt_size(&self) -> usize {
        self.fnt.len()
    }

    /// Preenche a memória recebida com FAT alinhada seguida pela FNT alinhada.
    ///
    /// O endereço interno é alinhado a 32 bytes, exatamente como
    /// FS_LoadArchiveTables. Se o buffer for menor que FS_GetTableSize, retorna
    /// None sem modificar qualquer byte. Um buffer suficientemente grande
    /// sempre reserva espaço para o pior deslocamento de alinhamento.
    pub fn load_into(&self, memory: &mut [u8]) -> Option<NitroFsLoadedTables> {
        let required_size = usize::try_from(self.required_size).ok()?;
        if memory.len() < required_size {
            return None;
        }

        let base_address = memory.as_ptr() as usize;
        let alignment_offset =
            (TABLE_ALIGNMENT - (base_address % TABLE_ALIGNMENT)) % TABLE_ALIGNMENT;
        let fat_offset = alignment_offset;
        let fnt_offset = fat_offset.checked_add(self.fat.len())?;
        let end_offset = fnt_offset.checked_add(self.fnt.len())?;
        if end_offset > memory.len() {
            return None;
        }

        memory[fat_offset..fnt_offset].copy_from_slice(&self.fat);
        memory[fnt_offset..end_offset].copy_from_slice(&self.fnt);

        Some(NitroFsLoadedTables {
            fat_offset,
            fat_size: self.fat.len(),
            fnt_offset,
            fnt_size: self.fnt.len(),
            required_size,
        })
    }

    /// Carrega FAT/FNT e devolve uma visão que mantém o buffer emprestado.
    ///
    /// A visão impede o chamador de modificar ou liberar a memória enquanto
    /// estiver lendo as tabelas. Retorna None quando o buffer é insuficiente.
    pub fn load_view_into<'a>(&self, memory: &'a mut [u8]) -> Option<NitroFsTableView<'a>> {
        let layout = self.load_into(memory)?;
        let memory: &'a [u8] = memory;
        Some(NitroFsTableView { memory, layout })
    }
}

fn required_table_size(fat_size: u32, fnt_size: u32) -> Result<u32, NitroFsTableError> {
    let raw_size = fat_size
        .checked_add(fnt_size)
        .and_then(|size| size.checked_add(TABLE_ALIGNMENT_PADDING))
        .ok_or(NitroFsTableError::RequiredSizeOverflow)?;
    let aligned = raw_size
        .checked_add((TABLE_ALIGNMENT as u32) - 1)
        .ok_or(NitroFsTableError::RequiredSizeOverflow)?
        & !((TABLE_ALIGNMENT as u32) - 1);
    Ok(aligned)
}

fn validate_table_range(
    table: &'static str,
    offset: u32,
    size: u32,
    image_size: u64,
) -> Result<Range<u64>, NitroFsTableError> {
    let start = u64::from(offset);
    let end = start.checked_add(u64::from(size));
    if size == 0 || start < NDS_HEADER_LENGTH as u64 || end.is_none_or(|end| end > image_size) {
        return Err(NitroFsTableError::InvalidTableRange {
            table,
            offset,
            size,
            image_size,
        });
    }
    Ok(start..end.expect("intervalo validado"))
}

fn optional_overlay_range(
    table: &'static str,
    offset: u32,
    size: u32,
    image_size: u64,
) -> Result<Option<Range<u64>>, NitroFsTableError> {
    if size == 0 {
        return Ok(None);
    }
    let maximum = MAX_NDS_OVERLAY_TABLE_SIZE;
    if size > maximum || !(size as usize).is_multiple_of(32) {
        return Err(NitroFsTableError::TableTooLarge {
            table,
            size,
            maximum,
        });
    }
    validate_table_range(table, offset, size, image_size).map(Some)
}

fn ranges_overlap(first: &Range<u64>, second: &Range<u64>) -> bool {
    first.start < second.end && second.start < first.end
}

fn read_region<R: Read + Seek>(
    reader: &mut R,
    offset: u32,
    size: u32,
) -> Result<Vec<u8>, NitroFsTableError> {
    let capacity = usize::try_from(size).map_err(|_| NitroFsTableError::AllocationFailed(size))?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(capacity)
        .map_err(|_| NitroFsTableError::AllocationFailed(size))?;
    bytes.resize(capacity, 0);
    reader.seek(SeekFrom::Start(u64::from(offset)))?;
    reader.read_exact(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use arkeon_cartridge::crc16_nintendo_ds;

    use super::{NitroFsTableError, NitroFsTableImage, required_table_size};

    const FNT_OFFSET: usize = 0x180;
    const FAT_OFFSET: usize = 0x194;
    const FILE_OFFSET: usize = 0x200;
    const FILE_END: usize = 0x204;

    fn write_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn synthetic_rom() -> Vec<u8> {
        let mut image = vec![0_u8; FILE_END];
        image[..10].copy_from_slice(b"POKEMON PL");
        image[0x0C..0x10].copy_from_slice(b"CPUE");
        image[0x10..0x12].copy_from_slice(b"01");
        write_u32(&mut image, 0x40, FNT_OFFSET as u32);
        write_u32(&mut image, 0x44, 13);
        write_u32(&mut image, 0x48, FAT_OFFSET as u32);
        write_u32(&mut image, 0x4C, 8);
        write_u32(&mut image, 0x80, FILE_END as u32);

        write_u32(&mut image, FNT_OFFSET, 8);
        write_u16(&mut image, FNT_OFFSET + 4, 0);
        write_u16(&mut image, FNT_OFFSET + 6, 1);
        image[FNT_OFFSET + 8..FNT_OFFSET + 13].copy_from_slice(&[3, b'a', b'.', b'b', 0]);

        write_u32(&mut image, FAT_OFFSET, FILE_OFFSET as u32);
        write_u32(&mut image, FAT_OFFSET + 4, FILE_END as u32);
        image[FILE_OFFSET..FILE_END].copy_from_slice(b"DATA");

        let crc = crc16_nintendo_ds(&image[..0x15E]);
        write_u16(&mut image, 0x15E, crc);
        image
    }

    #[test]
    fn size_matches_nitro_sdk_alignment_rule() {
        assert_eq!(required_table_size(8, 13).unwrap(), 64);
        assert!(matches!(
            required_table_size(u32::MAX, 1),
            Err(NitroFsTableError::RequiredSizeOverflow)
        ));
    }

    #[test]
    fn loads_fat_then_fnt_at_a_32_byte_aligned_address() {
        let rom = synthetic_rom();
        let image = NitroFsTableImage::read_from(Cursor::new(rom.clone())).unwrap();
        assert_eq!(image.required_size(), 64);
        assert_eq!(image.fat_image_offset(), FAT_OFFSET as u32);
        assert_eq!(image.fnt_image_offset(), FNT_OFFSET as u32);
        assert_eq!(image.fat_size(), 8);
        assert_eq!(image.fnt_size(), 13);

        let mut memory = vec![0xAA; 128];
        let loaded = image.load_into(&mut memory).expect("buffer suficiente");
        let base = memory.as_ptr() as usize;
        assert_eq!((base + loaded.fat_offset) % 32, 0);
        assert_eq!(loaded.fnt_offset, loaded.fat_offset + loaded.fat_size);
        assert_eq!(
            &memory[loaded.fat_range()],
            &rom[FAT_OFFSET..FAT_OFFSET + 8]
        );
        assert_eq!(
            &memory[loaded.fnt_range()],
            &rom[FNT_OFFSET..FNT_OFFSET + 13]
        );
    }

    #[test]
    fn loader_handles_every_possible_buffer_alignment_without_overrun() {
        let rom = synthetic_rom();
        let image = NitroFsTableImage::read_from(Cursor::new(rom.clone())).unwrap();
        let required = usize::try_from(image.required_size()).unwrap();
        let mut storage = vec![0xA5; required + 31];
        let mut tested_alignments = [false; 32];

        for offset in 0..32 {
            let buffer = &mut storage[offset..offset + required];
            let loaded = image
                .load_into(buffer)
                .expect("o espaço calculado deve comportar qualquer alinhamento");
            let actual_alignment = buffer.as_ptr() as usize % 32;
            tested_alignments[actual_alignment] = true;

            assert_eq!((buffer.as_ptr() as usize + loaded.fat_offset) % 32, 0);
            assert_eq!(loaded.fnt_offset, loaded.fat_offset + loaded.fat_size);
            assert!(loaded.fnt_offset + loaded.fnt_size <= buffer.len());
            assert_eq!(
                &buffer[loaded.fat_range()],
                &rom[FAT_OFFSET..FAT_OFFSET + 8]
            );
            assert_eq!(
                &buffer[loaded.fnt_range()],
                &rom[FNT_OFFSET..FNT_OFFSET + 13]
            );
        }

        assert!(tested_alignments.into_iter().all(|tested| tested));
    }

    #[test]
    fn read_only_table_view_keeps_the_loaded_memory_borrowed() {
        let rom = synthetic_rom();
        let image = NitroFsTableImage::read_from(Cursor::new(rom.clone())).unwrap();
        let mut memory = vec![0xCC; 64];

        let view = image.load_view_into(&mut memory).expect("visão carregada");
        let layout = view.layout();
        assert_eq!(
            (view.buffer().as_ptr() as usize + layout.fat_offset) % 32,
            0
        );
        assert_eq!(view.fat(), &rom[FAT_OFFSET..FAT_OFFSET + 8]);
        assert_eq!(view.fnt(), &rom[FNT_OFFSET..FNT_OFFSET + 13]);
    }

    #[test]
    fn too_small_buffer_is_unchanged_and_reports_failure() {
        let image = NitroFsTableImage::read_from(Cursor::new(synthetic_rom())).unwrap();
        let mut memory = vec![0x5A; 63];
        let before = memory.clone();

        assert!(image.load_into(&mut memory).is_none());
        assert_eq!(memory, before);
    }

    #[test]
    fn rejects_overlapping_fnt_and_fat_tables() {
        let mut bytes = synthetic_rom();
        write_u32(&mut bytes, 0x48, (FNT_OFFSET + 4) as u32);
        let crc = crc16_nintendo_ds(&bytes[..0x15E]);
        write_u16(&mut bytes, 0x15E, crc);

        assert!(matches!(
            NitroFsTableImage::read_from(Cursor::new(bytes)),
            Err(NitroFsTableError::OverlappingTables { .. })
        ));
    }

    #[test]
    fn rejects_table_ranges_outside_the_rom_image() {
        let mut bytes = synthetic_rom();
        write_u32(&mut bytes, 0x48, 0xFFFF_FFF0);
        let crc = crc16_nintendo_ds(&bytes[..0x15E]);
        write_u16(&mut bytes, 0x15E, crc);

        assert!(matches!(
            NitroFsTableImage::read_from(Cursor::new(bytes)),
            Err(NitroFsTableError::InvalidTableRange { table: "FAT", .. })
        ));
    }

    #[test]
    fn rejects_a_bad_header_crc_before_reading_tables() {
        let mut bytes = synthetic_rom();
        bytes[0x32] ^= 1;

        assert!(matches!(
            NitroFsTableImage::read_from(Cursor::new(bytes)),
            Err(NitroFsTableError::Header(_))
        ));
    }
}
