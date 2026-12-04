//! Leitura e escrita seguras da página VarsFlags de Pokémon Platinum.
//!
//! O chamador deve fornecer os bytes da página VarsFlags já isolada pelo
//! leitor de SaveData. Este módulo não procura a página no arquivo bruto,
//! não valida os footers do save e não converte offsets guest em ponteiros.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

mod generated_layout {
    include!(concat!(env!("OUT_DIR"), "/size_contest_save_layout.rs"));
}

/// Layout da página VarsFlags derivado dos headers e enums upstream fixados.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VarsFlagsLayoutInfo {
    /// Primeiro identificador da faixa de variáveis globais.
    pub vars_start: u16,
    /// Limite exclusivo da faixa de variáveis globais.
    pub vars_end: u16,
    /// Identificador original de `VAR_SIZE_CONTEST_RECORD`.
    pub size_contest_record_id: u16,
    /// Quantidade de elementos u16 no array `VarsFlags.vars`.
    pub variable_count: usize,
    /// Quantidade de flags declaradas pelo upstream.
    pub flags_count: usize,
    /// Tamanho em bytes do array `VarsFlags.vars`.
    pub variables_bytes: usize,
    /// Tamanho em bytes do array `VarsFlags.flags`.
    pub flags_bytes: usize,
    /// Tamanho total da página VarsFlags.
    pub page_size: usize,
    /// Índice da variável do recorde dentro de `VarsFlags.vars`.
    pub size_contest_record_index: usize,
    /// Offset em bytes do recorde dentro da página VarsFlags.
    pub size_contest_record_offset: usize,
}

/// Retorna o layout gerado a partir da revisão upstream fixada.
#[must_use]
pub const fn vars_flags_layout() -> VarsFlagsLayoutInfo {
    VarsFlagsLayoutInfo {
        vars_start: generated_layout::VARS_START,
        vars_end: generated_layout::VARS_END,
        size_contest_record_id: generated_layout::SIZE_CONTEST_RECORD_ID,
        variable_count: generated_layout::VARIABLE_COUNT,
        flags_count: generated_layout::FLAGS_COUNT,
        variables_bytes: generated_layout::VARIABLES_BYTES,
        flags_bytes: generated_layout::FLAGS_BYTES,
        page_size: generated_layout::PAGE_BYTES,
        size_contest_record_index: generated_layout::RECORD_INDEX,
        size_contest_record_offset: generated_layout::RECORD_OFFSET,
    }
}

/// Falha ao acessar uma página ou variável VarsFlags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VarsFlagsViewError {
    /// O buffer não contém a página VarsFlags completa.
    PageTooShort {
        /// Quantidade de bytes recebidos.
        actual: usize,
        /// Quantidade mínima de bytes exigida pelo layout upstream.
        required: usize,
    },
    /// O identificador não pertence à faixa de variáveis globais.
    VariableOutOfRange {
        /// Identificador solicitado.
        variable_id: u16,
        /// Primeiro identificador aceito.
        vars_start: u16,
        /// Limite exclusivo da faixa aceita.
        vars_end: u16,
    },
}

impl Display for VarsFlagsViewError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::PageTooShort { actual, required } => write!(
                formatter,
                "página VarsFlags truncada: {actual} bytes disponíveis, {required} necessários"
            ),
            Self::VariableOutOfRange {
                variable_id,
                vars_start,
                vars_end,
            } => write!(
                formatter,
                "variável {variable_id} fora do intervalo VarsFlags {vars_start}..{vars_end}"
            ),
        }
    }
}

impl Error for VarsFlagsViewError {}

/// Visualização mutável e limitada de uma página VarsFlags já isolada.
pub struct VarsFlagsView<'a> {
    bytes: &'a mut [u8],
}

impl<'a> VarsFlagsView<'a> {
    /// Cria uma visualização após validar o tamanho da página upstream.
    pub fn new(bytes: &'a mut [u8]) -> Result<Self, VarsFlagsViewError> {
        let required = vars_flags_layout().page_size;
        if bytes.len() < required {
            return Err(VarsFlagsViewError::PageTooShort {
                actual: bytes.len(),
                required,
            });
        }

        Ok(Self { bytes })
    }

    /// Lê uma variável global pelo identificador upstream.
    ///
    /// A operação reproduz o endereçamento `vars[varID - VARS_START]` e a
    /// representação little-endian de 16 bits do Nintendo DS.
    pub fn get_var(&self, variable_id: u16) -> Result<u16, VarsFlagsViewError> {
        let offset = variable_offset(variable_id)?;
        Ok(self.read_u16(offset))
    }

    /// Atualiza uma variável global sem modificar qualquer outro campo.
    pub fn set_var(
        &mut self,
        variable_id: u16,
        value: u16,
    ) -> Result<(), VarsFlagsViewError> {
        let offset = variable_offset(variable_id)?;
        self.write_u16(offset, value);
        Ok(())
    }

    /// Lê o fator de tamanho guardado em `VAR_SIZE_CONTEST_RECORD`.
    #[must_use]
    pub fn size_contest_record(&self) -> u16 {
        self.read_u16(generated_layout::RECORD_OFFSET)
    }

    /// Atualiza somente o fator salvo do recorde do concurso de tamanho.
    pub fn set_size_contest_record(&mut self, value: u16) {
        self.write_u16(generated_layout::RECORD_OFFSET, value);
    }

    fn read_u16(&self, offset: usize) -> u16 {
        u16::from_le_bytes([self.bytes[offset], self.bytes[offset + 1]])
    }

    fn write_u16(&mut self, offset: usize, value: u16) {
        self.bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }
}

fn variable_offset(variable_id: u16) -> Result<usize, VarsFlagsViewError> {
    let layout = vars_flags_layout();
    if variable_id < layout.vars_start || variable_id >= layout.vars_end {
        return Err(VarsFlagsViewError::VariableOutOfRange {
            variable_id,
            vars_start: layout.vars_start,
            vars_end: layout.vars_end,
        });
    }

    let index = usize::from(variable_id - layout.vars_start);
    Ok(index * std::mem::size_of::<u16>())
}

#[cfg(test)]
mod tests {
    use super::{VarsFlagsView, VarsFlagsViewError, vars_flags_layout};

    #[test]
    fn generated_layout_places_the_record_inside_the_vars_array() {
        let layout = vars_flags_layout();

        assert!(layout.vars_start < layout.size_contest_record_id);
        assert!(layout.size_contest_record_id < layout.vars_end);
        assert_eq!(
            layout.size_contest_record_index,
            usize::from(layout.size_contest_record_id - layout.vars_start)
        );
        assert_eq!(
            layout.size_contest_record_offset,
            layout.size_contest_record_index * 2
        );
        assert_eq!(layout.variables_bytes, layout.variable_count * 2);
        assert_eq!(layout.flags_bytes, layout.flags_count / 8);
        assert_eq!(layout.page_size, layout.variables_bytes + layout.flags_bytes);
        assert!(layout.size_contest_record_offset + 2 <= layout.variables_bytes);
    }

    #[test]
    fn rejects_a_truncated_vars_flags_page() {
        let required = vars_flags_layout().page_size;
        let mut page = vec![0_u8; required - 1];

        assert_eq!(
            VarsFlagsView::new(&mut page).err(),
            Some(VarsFlagsViewError::PageTooShort {
                actual: required - 1,
                required,
            })
        );
    }

    #[test]
    fn reads_and_updates_the_size_contest_record_in_little_endian() {
        let layout = vars_flags_layout();
        let mut page = vec![0xA5; layout.page_size];
        let offset = layout.size_contest_record_offset;
        page[offset..offset + 2].copy_from_slice(&0x1234_u16.to_le_bytes());

        {
            let mut view = VarsFlagsView::new(&mut page).expect("página VarsFlags completa");
            assert_eq!(view.size_contest_record(), 0x1234);
            view.set_size_contest_record(0xBEEF);
            assert_eq!(view.size_contest_record(), 0xBEEF);
        }

        assert_eq!(&page[offset..offset + 2], &[0xEF, 0xBE]);
        assert_eq!(page[0], 0xA5);
        assert_eq!(page[layout.variables_bytes], 0xA5);
    }

    #[test]
    fn generic_variable_access_uses_the_upstream_identifier_range() {
        let layout = vars_flags_layout();
        let mut page = vec![0_u8; layout.page_size];
        let variable_id = layout.size_contest_record_id;
        let mut view = VarsFlagsView::new(&mut page).expect("página VarsFlags completa");

        view.set_var(variable_id, 0xCAFE)
            .expect("identificador global válido");
        assert_eq!(view.get_var(variable_id), Ok(0xCAFE));
        assert_eq!(view.size_contest_record(), 0xCAFE);
    }

    #[test]
    fn rejects_ids_outside_the_global_variable_range_without_mutation() {
        let layout = vars_flags_layout();
        let mut page = vec![0xA5; layout.page_size];
        let before = page.clone();
        let mut view = VarsFlagsView::new(&mut page).expect("página VarsFlags completa");
        let invalid_id = layout.vars_end;

        assert_eq!(
            view.set_var(invalid_id, 1),
            Err(VarsFlagsViewError::VariableOutOfRange {
                variable_id: invalid_id,
                vars_start: layout.vars_start,
                vars_end: layout.vars_end,
            })
        );
        assert_eq!(view.get_var(invalid_id), Err(VarsFlagsViewError::VariableOutOfRange {
            variable_id: invalid_id,
            vars_start: layout.vars_start,
            vars_end: layout.vars_end,
        }));
        drop(view);
        assert_eq!(page, before);
    }
}
