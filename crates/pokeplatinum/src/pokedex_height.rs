//! Leitura validada da tabela de alturas da Pokédex de Pokémon Platinum.
//!
//! Na revisão upstream fixada, `Pokedex_Height_Array` carrega o membro 0 do
//! NARC da Pokédex e o interpreta como um array de `int`; a consulta de altura
//! usa diretamente o ID da espécie como índice. Esta view recebe os bytes
//! desse membro já extraído pelo leitor NARC do chamador.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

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
    pub fn height_for_species(
        &self,
        species_id: u16,
    ) -> Result<u32, PokedexHeightTableError> {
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
    use super::{PokedexHeightTableError, PokedexHeightTableView};

    fn encode_heights(heights: &[u32]) -> Vec<u8> {
        heights
            .iter()
            .flat_map(|height| height.to_le_bytes())
            .collect()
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
