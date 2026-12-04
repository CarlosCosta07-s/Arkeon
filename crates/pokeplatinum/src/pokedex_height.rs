//! Leitura validada da tabela de alturas da Pokédex de Pokémon Platinum.
//!
//! Na revisão upstream fixada, `Pokedex_Height_Array` carrega o membro 0 do
//! NARC da Pokédex e o interpreta como um array de `int`; a consulta de altura
//! usa diretamente o ID da espécie como índice. O módulo pode extrair o
//! membro zero diretamente de um NARC lido pelo NitroFS.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::io::{Read, Seek};

use arkeon_cartridge::{NarcArchive, NarcError, NitroFs, NitroFsError};

/// Caminho NitroFS padrão de `NARC_INDEX_APPLICATION__ZUKANLIST__ZKN_DATA__ZUKAN_DATA`.
///
/// O caminho corresponde à tabela de arquivos de `src/narc.c` na revisão
/// upstream fixada de Pokémon Platinum.
pub const POKEDEX_DATA_NARC_PATH: &str = "application/zukanlist/zkn_data/zukan_data.narc";

/// Caminho NitroFS da variante selecionada por `Pokedex_SetupGiratina(0)`.
pub const POKEDEX_GIRATINA_DATA_NARC_PATH: &str =
    "application/zukanlist/zkn_data/zukan_data_gira.narc";

/// Tamanho, em bytes, de um elemento `int` na tabela upstream do Nintendo DS.
pub const POKEDEX_HEIGHT_ENTRY_SIZE: usize = 4;

/// Erros ao validar ou consultar o membro de alturas da Pokédex.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PokedexHeightTableError {
    /// O membro NARC está vazio.
    EmptyTable,
    /// O comprimento do membro não contém somente entradas de 32 bits.
    MisalignedLength {
        /// Comprimento recebido em bytes.
        actual_bytes: usize,
    },
    /// O ID da espécie não existe na tabela fornecida.
    SpeciesOutOfRange {
        /// ID solicitado.
        species_id: u16,
        /// Quantidade de entradas presentes.
        entry_count: usize,
    },
}

impl Display for PokedexHeightTableError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyTable => write!(formatter, "tabela de alturas da Pokédex vazia"),
            Self::MisalignedLength { actual_bytes } => write!(
                formatter,
                "membro de alturas da Pokédex tem {actual_bytes} bytes; o tamanho deve ser múltiplo de {POKEDEX_HEIGHT_ENTRY_SIZE}"
            ),
            Self::SpeciesOutOfRange {
                species_id,
                entry_count,
            } => write!(
                formatter,
                "espécie {species_id} fora da tabela de alturas com {entry_count} entradas"
            ),
        }
    }
}

impl Error for PokedexHeightTableError {}

/// Erros ao localizar o NARC de alturas no NitroFS e extrair seu membro zero.
#[derive(Debug)]
pub enum PokedexHeightResourceError {
    /// A leitura do cartucho/NitroFS falhou.
    NitroFs(NitroFsError),
    /// O caminho do NARC não está presente no NitroFS.
    ArchiveNotFound(String),
    /// O contêiner NARC está estruturalmente inválido.
    Narc(NarcError),
    /// O NARC não possui o membro zero usado pela tabela de alturas.
    MissingHeightMemberZero,
    /// O membro zero não corresponde a uma tabela válida de inteiros de 32 bits.
    HeightTable(PokedexHeightTableError),
    /// Não foi possível reservar memória para manter o membro zero vivo.
    AllocationFailed(usize),
}

impl Display for PokedexHeightResourceError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::NitroFs(error) => write!(formatter, "falha ao ler NARC da Pokédex: {error}"),
            Self::ArchiveNotFound(path) => write!(
                formatter,
                "NARC da Pokédex não encontrado no NitroFS: {path}"
            ),
            Self::Narc(error) => write!(formatter, "NARC da Pokédex inválido: {error}"),
            Self::MissingHeightMemberZero => {
                formatter.write_str("NARC da Pokédex não contém o membro zero de alturas")
            }
            Self::HeightTable(error) => {
                write!(formatter, "membro zero de alturas inválido: {error}")
            }
            Self::AllocationFailed(size) => write!(
                formatter,
                "não foi possível reservar {size} bytes para alturas"
            ),
        }
    }
}

impl Error for PokedexHeightResourceError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::NitroFs(error) => Some(error),
            Self::Narc(error) => Some(error),
            Self::HeightTable(error) => Some(error),
            Self::ArchiveNotFound(_)
            | Self::MissingHeightMemberZero
            | Self::AllocationFailed(_) => None,
        }
    }
}

impl From<NitroFsError> for PokedexHeightResourceError {
    fn from(error: NitroFsError) -> Self {
        Self::NitroFs(error)
    }
}

impl From<NarcError> for PokedexHeightResourceError {
    fn from(error: NarcError) -> Self {
        Self::Narc(error)
    }
}

impl From<PokedexHeightTableError> for PokedexHeightResourceError {
    fn from(error: PokedexHeightTableError) -> Self {
        Self::HeightTable(error)
    }
}

/// Dados proprietários do membro zero do NARC de alturas da Pokédex.
///
/// O tipo mantém os bytes extraídos vivos depois que NitroFS fecha a leitura
/// do arquivo; `view` cria a visualização validada sem nova alocação.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PokedexHeightData {
    member_zero: Vec<u8>,
}

impl PokedexHeightData {
    /// Abre o NARC pelo caminho NitroFS e extrai o membro zero de alturas.
    ///
    /// Para a configuração padrão de Platinum use
    /// `POKEDEX_DATA_NARC_PATH`; quando o jogo tiver selecionado a variante
    /// de Giratina, use `POKEDEX_GIRATINA_DATA_NARC_PATH`.
    pub fn from_nitrofs<R: Read + Seek>(
        nitrofs: &mut NitroFs<R>,
        narc_path: &str,
    ) -> Result<Self, PokedexHeightResourceError> {
        let archive_bytes = nitrofs
            .read_file(narc_path)?
            .ok_or_else(|| PokedexHeightResourceError::ArchiveNotFound(narc_path.to_owned()))?;
        Self::from_narc_bytes(&archive_bytes)
    }

    /// Carrega a tabela de alturas padrão de Pokémon Platinum pelo NitroFS.
    pub fn from_platinum_nitrofs<R: Read + Seek>(
        nitrofs: &mut NitroFs<R>,
    ) -> Result<Self, PokedexHeightResourceError> {
        Self::from_nitrofs(nitrofs, POKEDEX_DATA_NARC_PATH)
    }

    /// Carrega a tabela de alturas da variante de Giratina pelo NitroFS.
    pub fn from_giratina_nitrofs<R: Read + Seek>(
        nitrofs: &mut NitroFs<R>,
    ) -> Result<Self, PokedexHeightResourceError> {
        Self::from_nitrofs(nitrofs, POKEDEX_GIRATINA_DATA_NARC_PATH)
    }

    /// Extrai e valida o membro zero de um NARC já lido.
    pub fn from_narc_bytes(narc_bytes: &[u8]) -> Result<Self, PokedexHeightResourceError> {
        let archive = NarcArchive::parse(narc_bytes)?;
        let member = archive
            .member(0)
            .ok_or(PokedexHeightResourceError::MissingHeightMemberZero)?;
        PokedexHeightTableView::new(member)?;

        let mut member_zero = Vec::new();
        member_zero
            .try_reserve_exact(member.len())
            .map_err(|_| PokedexHeightResourceError::AllocationFailed(member.len()))?;
        member_zero.extend_from_slice(member);

        Ok(Self { member_zero })
    }

    /// Retorna uma visualização somente leitura da tabela já validada.
    #[must_use]
    pub fn view(&self) -> PokedexHeightTableView<'_> {
        PokedexHeightTableView {
            bytes: &self.member_zero,
            entry_count: self.member_zero.len() / POKEDEX_HEIGHT_ENTRY_SIZE,
        }
    }

    /// Retorna os bytes do membro zero para APIs que recebem o payload Nitro bruto.
    #[must_use]
    pub fn member_zero(&self) -> &[u8] {
        &self.member_zero
    }
}

/// Visualização somente leitura do membro 0 da tabela de alturas da Pokédex.
#[derive(Debug, Clone, Copy)]
pub struct PokedexHeightTableView<'a> {
    bytes: &'a [u8],
    entry_count: usize,
}

impl<'a> PokedexHeightTableView<'a> {
    /// Valida os bytes de um membro de alturas já extraído de um NARC.
    ///
    /// O membro é interpretado como uma sequência little-endian de inteiros
    /// de 32 bits, conforme o `int *` retornado por `Pokedex_Height_Array`
    /// no alvo Nintendo DS.
    pub fn new(bytes: &'a [u8]) -> Result<Self, PokedexHeightTableError> {
        if bytes.is_empty() {
            return Err(PokedexHeightTableError::EmptyTable);
        }

        if !bytes.len().is_multiple_of(POKEDEX_HEIGHT_ENTRY_SIZE) {
            return Err(PokedexHeightTableError::MisalignedLength {
                actual_bytes: bytes.len(),
            });
        }

        Ok(Self {
            bytes,
            entry_count: bytes.len() / POKEDEX_HEIGHT_ENTRY_SIZE,
        })
    }

    /// Retorna a quantidade de espécies indexáveis no membro.
    #[must_use]
    pub const fn entry_count(&self) -> usize {
        self.entry_count
    }

    /// Lê a altura armazenada no índice igual ao ID da espécie.
    ///
    /// O valor mantém a unidade inteira original da tabela; a conversão para
    /// milímetros é feita posteriormente pela fórmula do concurso de tamanho.
    pub fn height_for_species(&self, species_id: u16) -> Result<u32, PokedexHeightTableError> {
        let index = usize::from(species_id);
        if index >= self.entry_count {
            return Err(PokedexHeightTableError::SpeciesOutOfRange {
                species_id,
                entry_count: self.entry_count,
            });
        }

        let offset = index * POKEDEX_HEIGHT_ENTRY_SIZE;
        Ok(u32::from_le_bytes([
            self.bytes[offset],
            self.bytes[offset + 1],
            self.bytes[offset + 2],
            self.bytes[offset + 3],
        ]))
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use arkeon_cartridge::{NitroFs, crc16_nintendo_ds};

    use super::{
        POKEDEX_DATA_NARC_PATH, POKEDEX_GIRATINA_DATA_NARC_PATH, PokedexHeightData,
        PokedexHeightResourceError, PokedexHeightTableError, PokedexHeightTableView,
    };

    fn encode_heights(heights: &[u32]) -> Vec<u8> {
        heights
            .iter()
            .flat_map(|height| height.to_le_bytes())
            .collect()
    }

    fn synthetic_narc(members: &[&[u8]]) -> Vec<u8> {
        let image_size: usize = members.iter().map(|member| member.len()).sum();
        let fat_size = 12 + members.len() * 8;
        let image_chunk_size = 8 + image_size;
        let file_size = 0x10 + fat_size + image_chunk_size;
        let mut bytes = Vec::with_capacity(file_size);

        bytes.extend_from_slice(b"NARC");
        bytes.extend_from_slice(&0xFFFE_u16.to_le_bytes());
        bytes.extend_from_slice(&0x0100_u16.to_le_bytes());
        bytes.extend_from_slice(&(file_size as u32).to_le_bytes());
        bytes.extend_from_slice(&0x10_u16.to_le_bytes());
        bytes.extend_from_slice(&2_u16.to_le_bytes());

        bytes.extend_from_slice(b"BTAF");
        bytes.extend_from_slice(&(fat_size as u32).to_le_bytes());
        bytes.extend_from_slice(&(members.len() as u16).to_le_bytes());
        bytes.extend_from_slice(&0_u16.to_le_bytes());

        let mut offset = 0_u32;
        for member in members {
            let end = offset + member.len() as u32;
            bytes.extend_from_slice(&offset.to_le_bytes());
            bytes.extend_from_slice(&end.to_le_bytes());
            offset = end;
        }

        bytes.extend_from_slice(b"GMIF");
        bytes.extend_from_slice(&(image_chunk_size as u32).to_le_bytes());
        for member in members {
            bytes.extend_from_slice(member);
        }
        bytes
    }

    fn synthetic_nitrofs_rom(file_name: &str, payload: &[u8]) -> Vec<u8> {
        const FNT_OFFSET: usize = 0x180;
        const FAT_OFFSET: usize = 0x1A0;
        const FILE_OFFSET: usize = 0x200;

        let name = file_name.as_bytes();
        let fnt_size = 8 + 1 + name.len() + 1;
        let file_end = FILE_OFFSET + payload.len();
        let mut image = vec![0_u8; file_end];

        image[..10].copy_from_slice(b"POKEMON PL");
        image[0x0C..0x10].copy_from_slice(b"CPUE");
        image[0x10..0x12].copy_from_slice(b"01");
        image[0x40..0x44].copy_from_slice(&(FNT_OFFSET as u32).to_le_bytes());
        image[0x44..0x48].copy_from_slice(&(fnt_size as u32).to_le_bytes());
        image[0x48..0x4C].copy_from_slice(&(FAT_OFFSET as u32).to_le_bytes());
        image[0x4C..0x50].copy_from_slice(&8_u32.to_le_bytes());
        image[0x80..0x84].copy_from_slice(&(file_end as u32).to_le_bytes());

        image[FNT_OFFSET..FNT_OFFSET + 4].copy_from_slice(&8_u32.to_le_bytes());
        image[FNT_OFFSET + 4..FNT_OFFSET + 6].copy_from_slice(&0_u16.to_le_bytes());
        image[FNT_OFFSET + 6..FNT_OFFSET + 8].copy_from_slice(&1_u16.to_le_bytes());
        image[FNT_OFFSET + 8] = u8::try_from(name.len()).expect("nome cabe no FNT");
        image[FNT_OFFSET + 9..FNT_OFFSET + 9 + name.len()].copy_from_slice(name);
        image[FNT_OFFSET + 9 + name.len()] = 0;

        image[FAT_OFFSET..FAT_OFFSET + 4]
            .copy_from_slice(&(FILE_OFFSET as u32).to_le_bytes());
        image[FAT_OFFSET + 4..FAT_OFFSET + 8]
            .copy_from_slice(&(file_end as u32).to_le_bytes());
        image[FILE_OFFSET..file_end].copy_from_slice(payload);

        let header_crc = crc16_nintendo_ds(&image[..0x15E]);
        image[0x15E..0x160].copy_from_slice(&header_crc.to_le_bytes());
        image
    }

    #[test]
    fn extracts_height_member_zero_from_narc_without_changing_species_indexing() {
        let height_member = encode_heights(&[0, 7, 12, 17, 25]);
        let narc = synthetic_narc(&[&height_member, b"other pokedex data"]);
        let data = PokedexHeightData::from_narc_bytes(&narc).expect("NARC válido");
        let table = data.view();

        assert_eq!(table.entry_count(), 5);
        assert_eq!(table.height_for_species(3), Ok(17));
        assert_eq!(table.height_for_species(4), Ok(25));
        assert_eq!(data.member_zero(), height_member);
    }

    #[test]
    fn loads_height_table_from_a_nitrofs_file() {
        let height_member = encode_heights(&[0, 7, 12, 17, 25]);
        let narc = synthetic_narc(&[&height_member, b"other pokedex data"]);
        let image = synthetic_nitrofs_rom("heights.narc", &narc);
        let mut nitrofs = NitroFs::open(Cursor::new(image)).expect("NitroFS sintético válido");

        let data = PokedexHeightData::from_nitrofs(&mut nitrofs, "heights.narc")
            .expect("ler NARC por caminho NitroFS");
        assert_eq!(data.view().height_for_species(3), Ok(17));
    }

    #[test]
    fn rejects_narc_without_height_member_zero() {
        let narc = synthetic_narc(&[]);
        assert!(matches!(
            PokedexHeightData::from_narc_bytes(&narc),
            Err(PokedexHeightResourceError::MissingHeightMemberZero)
        ));
    }

    #[test]
    fn rejects_invalid_narc_before_accessing_height_member() {
        assert!(matches!(
            PokedexHeightData::from_narc_bytes(b"not a NARC"),
            Err(PokedexHeightResourceError::Narc(_))
        ));
    }

    #[test]
    fn rejects_invalid_height_member_inside_valid_narc() {
        let narc = synthetic_narc(&[&[0x01, 0x02, 0x03]]);
        assert!(matches!(
            PokedexHeightData::from_narc_bytes(&narc),
            Err(PokedexHeightResourceError::HeightTable(
                PokedexHeightTableError::MisalignedLength { actual_bytes: 3 }
            ))
        ));
    }

    #[test]
    fn platinum_archive_paths_match_the_upstream_narc_registry() {
        assert_eq!(
            POKEDEX_DATA_NARC_PATH,
            "application/zukanlist/zkn_data/zukan_data.narc"
        );
        assert_eq!(
            POKEDEX_GIRATINA_DATA_NARC_PATH,
            "application/zukanlist/zkn_data/zukan_data_gira.narc"
        );
    }

    #[test]
    fn reads_height_by_species_id_as_little_endian_u32() {
        let member = encode_heights(&[0, 7, 12, 17, 25]);
        let table = PokedexHeightTableView::new(&member).expect("membro alinhado");

        assert_eq!(table.entry_count(), 5);
        assert_eq!(table.height_for_species(0), Ok(0));
        assert_eq!(table.height_for_species(3), Ok(17));
        assert_eq!(table.height_for_species(4), Ok(25));
    }

    #[test]
    fn rejects_an_empty_height_member() {
        assert_eq!(
            PokedexHeightTableView::new(&[]).err(),
            Some(PokedexHeightTableError::EmptyTable)
        );
    }

    #[test]
    fn rejects_a_member_with_a_partial_int_entry() {
        assert_eq!(
            PokedexHeightTableView::new(&[0x01, 0x02, 0x03]).err(),
            Some(PokedexHeightTableError::MisalignedLength { actual_bytes: 3 })
        );
    }

    #[test]
    fn rejects_species_ids_beyond_the_loaded_table() {
        let member = encode_heights(&[0, 7, 12]);
        let table = PokedexHeightTableView::new(&member).expect("membro alinhado");

        assert_eq!(
            table.height_for_species(3),
            Err(PokedexHeightTableError::SpeciesOutOfRange {
                species_id: 3,
                entry_count: 3,
            })
        );
    }
}
