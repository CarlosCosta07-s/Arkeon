//! Leitor independente de arquivos NARC.
//!
//! O parser valida a estrutura do contêiner e mantém os membros como fatias
//! dos bytes recebidos. Ele não interpreta formatos internos dos membros.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::ops::Range;

const NARC_HEADER_SIZE: usize = 0x10;
const CHUNK_HEADER_SIZE: usize = 8;
const MAX_CHUNK_COUNT: u16 = 32;

/// Erros encontrados ao interpretar um arquivo NARC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NarcError {
    /// O buffer não contém o cabeçalho mínimo.
    TooShort(usize),
    /// A assinatura do contêiner não é NARC.
    InvalidMagic,
    /// O marcador de endian não corresponde ao formato Nitro esperado.
    InvalidByteOrder(u16),
    /// A versão do contêiner não é reconhecida.
    UnsupportedVersion(u16),
    /// O tamanho declarado excede os bytes disponíveis ou é pequeno demais.
    InvalidFileSize {
        /// Tamanho indicado no cabeçalho.
        declared: u32,
        /// Tamanho real do buffer.
        available: usize,
    },
    /// O tamanho de cabeçalho não é o tamanho padrão do NARC.
    InvalidHeaderSize(u16),
    /// O número de chunks é zero ou excede o limite de segurança.
    InvalidChunkCount(u16),
    /// Um chunk não cabe dentro do arquivo.
    InvalidChunk {
        /// Identificador textual do chunk.
        magic: [u8; 4],
        /// Tamanho informado pelo chunk.
        size: u32,
    },
    /// O chunk BTAF apareceu mais de uma vez.
    DuplicateFatChunk,
    /// O chunk GMIF apareceu mais de uma vez.
    DuplicateImageChunk,
    /// O chunk BTAF está ausente.
    MissingFatChunk,
    /// O chunk GMIF está ausente.
    MissingImageChunk,
    /// A tabela de arquivos BTAF está truncada.
    InvalidFatTable,
    /// Um membro ultrapassa a região de dados GMIF.
    InvalidMemberExtent {
        /// Índice do membro.
        member: usize,
        /// Offset inicial relativo ao conteúdo GMIF.
        start: u32,
        /// Offset final relativo ao conteúdo GMIF.
        end: u32,
        /// Tamanho do conteúdo GMIF.
        image_size: u32,
    },
}

impl Display for NarcError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort(size) => write!(formatter, "NARC truncado: {size} bytes"),
            Self::InvalidMagic => formatter.write_str("assinatura NARC inválida"),
            Self::InvalidByteOrder(value) => {
                write!(formatter, "marcador endian NARC inválido: {value:#06x}")
            }
            Self::UnsupportedVersion(value) => {
                write!(formatter, "versão NARC não suportada: {value:#06x}")
            }
            Self::InvalidFileSize {
                declared,
                available,
            } => write!(
                formatter,
                "tamanho NARC inválido: declarado {declared}, disponível {available}"
            ),
            Self::InvalidHeaderSize(value) => {
                write!(formatter, "tamanho do cabeçalho NARC inválido: {value}")
            }
            Self::InvalidChunkCount(value) => {
                write!(formatter, "quantidade de chunks NARC inválida: {value}")
            }
            Self::InvalidChunk { magic, size } => write!(
                formatter,
                "chunk {:?} inválido ou truncado: tamanho {size}",
                String::from_utf8_lossy(magic)
            ),
            Self::DuplicateFatChunk => formatter.write_str("chunk BTAF duplicado"),
            Self::DuplicateImageChunk => formatter.write_str("chunk GMIF duplicado"),
            Self::MissingFatChunk => formatter.write_str("chunk BTAF ausente"),
            Self::MissingImageChunk => formatter.write_str("chunk GMIF ausente"),
            Self::InvalidFatTable => formatter.write_str("tabela BTAF truncada"),
            Self::InvalidMemberExtent {
                member,
                start,
                end,
                image_size,
            } => write!(
                formatter,
                "membro NARC {member} inválido: [{start:#x}, {end:#x}) dentro de {image_size:#x} bytes"
            ),
        }
    }
}

impl Error for NarcError {}

/// Erros ao reconstruir um contêiner NARC com membros substituídos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NarcPackError {
    /// O número de membros ultrapassa o campo u16 da tabela BTAF.
    TooManyMembers(usize),
    /// O tamanho de um chunk, offset de membro ou arquivo excede u32.
    SizeOverflow,
    /// A reserva de memória para montar o NARC falhou.
    AllocationFailed,
}

impl Display for NarcPackError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyMembers(count) => write!(
                formatter,
                "NARC tem {count} membros; o limite da tabela BTAF é {}",
                u16::MAX
            ),
            Self::SizeOverflow => formatter.write_str("tamanho ou offset NARC excede u32"),
            Self::AllocationFailed => {
                formatter.write_str("não foi possível reservar memória para reconstruir o NARC")
            }
        }
    }
}

impl Error for NarcPackError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MemberExtent {
    start: usize,
    end: usize,
}

/// Arquivo NARC validado, com acesso aos membros sem cópia adicional.
#[derive(Debug)]
pub struct NarcArchive<'a> {
    bytes: &'a [u8],
    file_size: usize,
    members: Vec<MemberExtent>,
    directory_chunk: Option<Range<usize>>,
}

impl<'a> NarcArchive<'a> {
    /// Valida os chunks do NARC e prepara as faixas de seus membros.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, NarcError> {
        if bytes.len() < NARC_HEADER_SIZE {
            return Err(NarcError::TooShort(bytes.len()));
        }
        if &bytes[..4] != b"NARC" {
            return Err(NarcError::InvalidMagic);
        }

        let byte_order = read_u16_le(bytes, 4);
        if byte_order != 0xFFFE {
            return Err(NarcError::InvalidByteOrder(byte_order));
        }

        let version = read_u16_le(bytes, 6);
        if version != 0x0100 {
            return Err(NarcError::UnsupportedVersion(version));
        }

        let file_size = usize::try_from(read_u32_le(bytes, 8)).unwrap_or(usize::MAX);
        if file_size < NARC_HEADER_SIZE || file_size > bytes.len() {
            return Err(NarcError::InvalidFileSize {
                declared: read_u32_le(bytes, 8),
                available: bytes.len(),
            });
        }

        let header_size = read_u16_le(bytes, 0x0C);
        if usize::from(header_size) != NARC_HEADER_SIZE {
            return Err(NarcError::InvalidHeaderSize(header_size));
        }

        let chunk_count = read_u16_le(bytes, 0x0E);
        if chunk_count == 0 || chunk_count > MAX_CHUNK_COUNT {
            return Err(NarcError::InvalidChunkCount(chunk_count));
        }

        let mut cursor = NARC_HEADER_SIZE;
        let mut fat_members: Option<Vec<(u32, u32)>> = None;
        let mut image_range: Option<Range<usize>> = None;
        let mut directory_chunk: Option<Range<usize>> = None;

        for _ in 0..chunk_count {
            if cursor
                .checked_add(CHUNK_HEADER_SIZE)
                .is_none_or(|end| end > file_size)
            {
                return Err(NarcError::InvalidChunk {
                    magic: [0; 4],
                    size: 0,
                });
            }

            let magic: [u8; 4] = bytes[cursor..cursor + 4]
                .try_into()
                .expect("chunk header has four magic bytes");
            let chunk_size = read_u32_le(bytes, cursor + 4);
            let chunk_size_usize = usize::try_from(chunk_size).unwrap_or(usize::MAX);
            let chunk_end = cursor.checked_add(chunk_size_usize);
            if chunk_size_usize < CHUNK_HEADER_SIZE || chunk_end.is_none_or(|end| end > file_size) {
                return Err(NarcError::InvalidChunk {
                    magic,
                    size: chunk_size,
                });
            }
            let chunk_end = chunk_end.expect("validated chunk end");

            match &magic {
                b"BTAF" => {
                    if fat_members.is_some() {
                        return Err(NarcError::DuplicateFatChunk);
                    }
                    if chunk_size_usize < 12 {
                        return Err(NarcError::InvalidFatTable);
                    }

                    let member_count = usize::from(read_u16_le(bytes, cursor + 8));
                    let entries_size = member_count.checked_mul(8);
                    let required_size = entries_size.and_then(|size| size.checked_add(12));
                    if required_size.is_none_or(|size| size > chunk_size_usize) {
                        return Err(NarcError::InvalidFatTable);
                    }

                    let mut entries = Vec::with_capacity(member_count);
                    for member_index in 0..member_count {
                        let entry = cursor + 12 + member_index * 8;
                        entries.push((read_u32_le(bytes, entry), read_u32_le(bytes, entry + 4)));
                    }
                    fat_members = Some(entries);
                }
                b"GMIF" => {
                    if image_range.is_some() {
                        return Err(NarcError::DuplicateImageChunk);
                    }
                    image_range = Some(cursor + CHUNK_HEADER_SIZE..chunk_end);
                }
                b"BTNF" => {
                    if directory_chunk.is_none() {
                        directory_chunk = Some(cursor..chunk_end);
                    }
                }
                _ => {
                    // BTNF e outros chunks não necessários para abrir membros são preservados por offset.
                }
            }

            cursor = chunk_end;
        }

        if cursor != file_size {
            return Err(NarcError::InvalidFileSize {
                declared: u32::try_from(cursor).unwrap_or(u32::MAX),
                available: file_size,
            });
        }

        let fat_members = fat_members.ok_or(NarcError::MissingFatChunk)?;
        let image_range = image_range.ok_or(NarcError::MissingImageChunk)?;
        let image_size = image_range.end - image_range.start;

        let mut members = Vec::with_capacity(fat_members.len());
        for (member_index, (start, end)) in fat_members.into_iter().enumerate() {
            if start > end || u64::from(end) > image_size as u64 {
                return Err(NarcError::InvalidMemberExtent {
                    member: member_index,
                    start,
                    end,
                    image_size: u32::try_from(image_size).unwrap_or(u32::MAX),
                });
            }

            members.push(MemberExtent {
                start: image_range.start + start as usize,
                end: image_range.start + end as usize,
            });
        }

        Ok(Self {
            bytes: &bytes[..file_size],
            file_size,
            members,
            directory_chunk,
        })
    }

    /// Retorna o tamanho declarado do contêiner.
    #[must_use]
    pub const fn file_size(&self) -> usize {
        self.file_size
    }

    /// Retorna a quantidade de membros descritos pela tabela BTAF.
    #[must_use]
    pub fn member_count(&self) -> usize {
        self.members.len()
    }

    /// Retorna um membro como fatia dos bytes originais, sem copiá-lo.
    #[must_use]
    pub fn member(&self, index: usize) -> Option<&'a [u8]> {
        let extent = self.members.get(index)?;
        Some(&self.bytes[extent.start..extent.end])
    }

    /// Retorna todos os membros em ordem, como iterador sem cópias.
    pub fn members(&self) -> impl Iterator<Item = &'a [u8]> + '_ {
        self.members
            .iter()
            .map(|extent| &self.bytes[extent.start..extent.end])
    }

    /// Retorna os bytes do chunk BTNF original, incluindo seu cabeçalho, se existir.
    #[must_use]
    pub fn directory_chunk(&self) -> Option<&'a [u8]> {
        self.directory_chunk
            .as_ref()
            .map(|range| &self.bytes[range.clone()])
    }

    /// Reconstrói o NARC com uma lista completa de membros e preserva o BTNF original.
    ///
    /// `None` representa um slot vazio. Os dados de cada membro são armazenados
    /// em offsets relativos ao GMIF, com alinhamento de quatro bytes e padding
    /// `0xFF`. A tabela BTAF recebe os offsets antes do padding do membro.
    /// Uma lista maior que a quantidade original permite que mods adicionem
    /// recursos sem alterar o arquivo de base.
    pub fn pack_members(&self, members: &[Option<&[u8]>]) -> Result<Vec<u8>, NarcPackError> {
        if members.len() > usize::from(u16::MAX) {
            return Err(NarcPackError::TooManyMembers(members.len()));
        }

        let mut image = Vec::new();
        let mut entries = Vec::new();
        entries
            .try_reserve_exact(members.len())
            .map_err(|_| NarcPackError::AllocationFailed)?;

        for member in members {
            let start = u32::try_from(image.len()).map_err(|_| NarcPackError::SizeOverflow)?;
            if let Some(bytes) = member {
                image
                    .try_reserve(bytes.len())
                    .map_err(|_| NarcPackError::AllocationFailed)?;
                image.extend_from_slice(bytes);
            }
            let end = u32::try_from(image.len()).map_err(|_| NarcPackError::SizeOverflow)?;
            entries.push((start, end));

            let padding = (4 - (image.len() & 3)) & 3;
            if padding != 0 {
                image
                    .try_reserve(padding)
                    .map_err(|_| NarcPackError::AllocationFailed)?;
                image.resize(image.len() + padding, 0xFF);
            }
        }

        let fat_chunk_size = 12_usize
            .checked_add(
                entries
                    .len()
                    .checked_mul(8)
                    .ok_or(NarcPackError::SizeOverflow)?,
            )
            .ok_or(NarcPackError::SizeOverflow)?;
        let image_chunk_size = CHUNK_HEADER_SIZE
            .checked_add(image.len())
            .ok_or(NarcPackError::SizeOverflow)?;
        let directory_size = self.directory_chunk().map_or(0, |chunk| chunk.len());
        let chunk_count = 2_usize + usize::from(directory_size != 0);
        let file_size = NARC_HEADER_SIZE
            .checked_add(fat_chunk_size)
            .and_then(|size| size.checked_add(directory_size))
            .and_then(|size| size.checked_add(image_chunk_size))
            .ok_or(NarcPackError::SizeOverflow)?;
        let file_size_u32 = u32::try_from(file_size).map_err(|_| NarcPackError::SizeOverflow)?;
        let fat_chunk_u32 =
            u32::try_from(fat_chunk_size).map_err(|_| NarcPackError::SizeOverflow)?;
        let image_chunk_u32 =
            u32::try_from(image_chunk_size).map_err(|_| NarcPackError::SizeOverflow)?;
        let _image_size_u32 =
            u32::try_from(image.len()).map_err(|_| NarcPackError::SizeOverflow)?;

        let mut output = Vec::new();
        output
            .try_reserve_exact(file_size)
            .map_err(|_| NarcPackError::AllocationFailed)?;
        output.resize(NARC_HEADER_SIZE, 0);
        output[..4].copy_from_slice(b"NARC");
        write_u16_le(&mut output, 4, 0xFFFE);
        write_u16_le(&mut output, 6, 0x0100);
        write_u32_le(&mut output, 8, file_size_u32);
        write_u16_le(&mut output, 0x0C, NARC_HEADER_SIZE as u16);
        write_u16_le(
            &mut output,
            0x0E,
            u16::try_from(chunk_count).map_err(|_| NarcPackError::SizeOverflow)?,
        );

        let fat_start = output.len();
        output.extend_from_slice(b"BTAF");
        output.extend_from_slice(&fat_chunk_u32.to_le_bytes());
        output.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        output.extend_from_slice(&0_u16.to_le_bytes());
        for (start, end) in entries {
            output.extend_from_slice(&start.to_le_bytes());
            output.extend_from_slice(&end.to_le_bytes());
        }
        debug_assert_eq!(output.len() - fat_start, fat_chunk_size);

        if let Some(directory) = self.directory_chunk() {
            output.extend_from_slice(directory);
        }

        output.extend_from_slice(b"GMIF");
        output.extend_from_slice(&image_chunk_u32.to_le_bytes());
        output.extend_from_slice(&image);
        debug_assert_eq!(output.len(), file_size);
        Ok(output)
    }
}

fn write_u16_le(bytes: &mut [u8], offset: usize, value: u16) {
    bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn write_u32_le(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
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
    use super::{NarcArchive, NarcError, NarcPackError};

    fn write_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn synthetic_narc() -> Vec<u8> {
        let members = b"ABCDE";
        let fat_chunk_size = 12 + 2 * 8;
        let btnf_chunk_size = 8;
        let gmif_chunk_size = 8 + members.len();
        let file_size = 0x10 + fat_chunk_size + btnf_chunk_size + gmif_chunk_size;
        let mut narc = vec![0_u8; file_size];

        narc[..4].copy_from_slice(b"NARC");
        write_u16(&mut narc, 4, 0xFFFE);
        write_u16(&mut narc, 6, 0x0100);
        write_u32(&mut narc, 8, file_size as u32);
        write_u16(&mut narc, 0x0C, 0x10);
        write_u16(&mut narc, 0x0E, 3);

        let fat = 0x10;
        narc[fat..fat + 4].copy_from_slice(b"BTAF");
        write_u32(&mut narc, fat + 4, fat_chunk_size as u32);
        write_u16(&mut narc, fat + 8, 2);
        write_u16(&mut narc, fat + 12, 0);
        write_u32(&mut narc, fat + 12, 0);
        write_u32(&mut narc, fat + 16, 2);
        write_u32(&mut narc, fat + 20, 2);
        write_u32(&mut narc, fat + 24, 5);

        let btnf = fat + fat_chunk_size;
        narc[btnf..btnf + 4].copy_from_slice(b"BTNF");
        write_u32(&mut narc, btnf + 4, btnf_chunk_size as u32);

        let gmif = btnf + btnf_chunk_size;
        narc[gmif..gmif + 4].copy_from_slice(b"GMIF");
        write_u32(&mut narc, gmif + 4, gmif_chunk_size as u32);
        narc[gmif + 8..].copy_from_slice(members);
        narc
    }

    #[test]
    fn reads_members_without_copying_archive_content() {
        let data = synthetic_narc();
        let narc = NarcArchive::parse(&data).expect("NARC sintético válido");

        assert_eq!(narc.file_size(), data.len());
        assert_eq!(narc.member_count(), 2);
        assert_eq!(narc.member(0), Some(&b"AB"[..]));
        assert_eq!(narc.member(1), Some(&b"CDE"[..]));
        assert_eq!(narc.members().count(), 2);
    }

    #[test]
    fn rebuilds_replaced_added_and_empty_members_with_aligned_gmif_offsets() {
        let source = synthetic_narc();
        let original = NarcArchive::parse(&source).expect("NARC base válido");
        let original_btnf = original.directory_chunk().expect("BTNF presente").to_vec();
        let members = [
            original.member(0).map(Some).unwrap(),
            Some(&b"replacement"[..]),
            None,
            Some(&b"new resource"[..]),
        ];

        let rebuilt = original
            .pack_members(&members)
            .expect("reconstruir NARC com overrides");
        let parsed = NarcArchive::parse(&rebuilt).expect("NARC reconstruído válido");

        assert_eq!(parsed.member_count(), 4);
        assert_eq!(parsed.member(0), Some(&b"AB"[..]));
        assert_eq!(parsed.member(1), Some(&b"replacement"[..]));
        assert_eq!(parsed.member(2), Some(&b""[..]));
        assert_eq!(parsed.member(3), Some(&b"new resource"[..]));
        assert_eq!(parsed.directory_chunk(), Some(original_btnf.as_slice()));

        let first_offset = u32::from_le_bytes(rebuilt[0x1C..0x20].try_into().unwrap());
        let second_offset = u32::from_le_bytes(rebuilt[0x24..0x28].try_into().unwrap());
        assert_eq!(first_offset, 0);
        assert_eq!(second_offset % 4, 0);
    }

    #[test]
    fn refuses_member_count_beyond_the_btaf_u16_limit() {
        let source = synthetic_narc();
        let original = NarcArchive::parse(&source).expect("NARC base válido");
        let members = vec![None; usize::from(u16::MAX) + 1];

        assert_eq!(
            original.pack_members(&members),
            Err(NarcPackError::TooManyMembers(usize::from(u16::MAX) + 1))
        );
    }

    #[test]
    fn rejects_invalid_magic() {
        let mut data = synthetic_narc();
        data[..4].copy_from_slice(b"NOPE");

        assert!(matches!(
            NarcArchive::parse(&data),
            Err(NarcError::InvalidMagic)
        ));
    }

    #[test]
    fn rejects_truncated_chunk() {
        let mut data = synthetic_narc();
        write_u32(&mut data, 0x14, 0xFFFF_FFFF);

        assert!(matches!(
            NarcArchive::parse(&data),
            Err(NarcError::InvalidChunk { .. })
        ));
    }

    #[test]
    fn rejects_member_outside_gmif() {
        let mut data = synthetic_narc();
        write_u32(&mut data, 0x20, 0xFFFF_FFFF);

        assert!(matches!(
            NarcArchive::parse(&data),
            Err(NarcError::InvalidMemberExtent { .. })
        ));
    }

    #[test]
    fn rejects_unknown_version() {
        let mut data = synthetic_narc();
        write_u16(&mut data, 6, 0x0200);

        assert!(matches!(
            NarcArchive::parse(&data),
            Err(NarcError::UnsupportedVersion(0x0200))
        ));
    }
}
