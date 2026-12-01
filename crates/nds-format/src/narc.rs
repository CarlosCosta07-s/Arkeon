//! Leitor independente de arquivos NARC.
//!
//! O parser valida a estrutura do contêiner e mantém os membros como fatias
//! dos bytes recebidos. Ele não interpreta formatos internos dos membros.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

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

        let file_size = usize::try_from(read_u32_le(bytes, 8))
            .unwrap_or(usize::MAX);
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
        let mut image_range: Option<std::ops::Range<usize>> = None;

        for _ in 0..chunk_count {
            if cursor.checked_add(CHUNK_HEADER_SIZE).map_or(true, |end| end > file_size) {
                return Err(NarcError::InvalidChunk {
                    magic: [0; 4],
                    size: 0,
                });
            }

            let magic: [u8; 4] = bytes[cursor..cursor + 4]
                .try_into()
                .expect("chunk header has four magic bytes");
            let chunk_size = read_u32_le(bytes, cursor + 4);
            let chunk_size_usize =
                usize::try_from(chunk_size).unwrap_or(usize::MAX);
            let chunk_end = cursor.checked_add(chunk_size_usize);
            if chunk_size_usize < CHUNK_HEADER_SIZE
                || chunk_end.map_or(true, |end| end > file_size)
            {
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
                    if required_size.map_or(true, |size| size > chunk_size_usize) {
                        return Err(NarcError::InvalidFatTable);
                    }

                    let mut entries = Vec::with_capacity(member_count);
                    for member_index in 0..member_count {
                        let entry = cursor + 12 + member_index * 8;
                        entries.push((
                            read_u32_le(bytes, entry),
                            read_u32_le(bytes, entry + 4),
                        ));
                    }
                    fat_members = Some(entries);
                }
                b"GMIF" => {
                    if image_range.is_some() {
                        return Err(NarcError::DuplicateImageChunk);
                    }
                    image_range = Some(cursor + CHUNK_HEADER_SIZE..chunk_end);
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
    use super::{NarcArchive, NarcError};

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
    fn rejects_invalid_magic() {
        let mut data = synthetic_narc();
        data[..4].copy_from_slice(b"NOPE");

        assert!(matches!(NarcArchive::parse(&data), Err(NarcError::InvalidMagic)));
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
