//! Resolução dos membros INFO GROUP até os recursos internos SDAT.
//!
//! Os índices GROUP são índices das tabelas INFO, não File IDs FAT. Este
//! módulo faz a conversão explícita INFO -> FAT e valida a assinatura do
//! recurso antes de entregá-lo ao chamador. Os bytes permanecem emprestados
//! do arquivo SDAT original.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::{SdatArchive, SdatInfo, SdatRecordKind, SdatResourceKind};

/// Categoria de recurso referenciada por um membro GROUP conhecido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SdatGroupResourceKind {
    /// Sequência SSEQ (tipo GROUP 0x0700).
    Sequence,
    /// Arquivo de sequências SSAR (tipo GROUP 0x0803).
    SequenceArchive,
    /// Banco de instrumentos SBNK (tipo GROUP 0x0601).
    Bank,
    /// Arquivo de ondas SWAR (tipo GROUP 0x0402).
    WaveArchive,
}

impl SdatGroupResourceKind {
    const fn from_group_type(value: u32) -> Option<Self> {
        match value {
            0x0700 => Some(Self::Sequence),
            0x0803 => Some(Self::SequenceArchive),
            0x0601 => Some(Self::Bank),
            0x0402 => Some(Self::WaveArchive),
            _ => None,
        }
    }

    const fn info_record(self) -> SdatRecordKind {
        match self {
            Self::Sequence => SdatRecordKind::Sequence,
            Self::SequenceArchive => SdatRecordKind::SequenceArchive,
            Self::Bank => SdatRecordKind::Bank,
            Self::WaveArchive => SdatRecordKind::WaveArchive,
        }
    }

    const fn expected_resource(self) -> SdatResourceKind {
        match self {
            Self::Sequence => SdatResourceKind::Sequence,
            Self::SequenceArchive => SdatResourceKind::SequenceArchive,
            Self::Bank => SdatResourceKind::Bank,
            Self::WaveArchive => SdatResourceKind::WaveArchive,
        }
    }
}

/// Recurso de um grupo resolvido até os bytes da entrada FAT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SdatGroupResource<'a> {
    group_index: usize,
    member_index: usize,
    kind: SdatGroupResourceKind,
    info_index: usize,
    file_id: u16,
    bytes: &'a [u8],
}

impl<'a> SdatGroupResource<'a> {
    /// Índice do grupo na tabela INFO GROUP.
    #[must_use]
    pub const fn group_index(self) -> usize {
        self.group_index
    }

    /// Posição do membro dentro do grupo.
    #[must_use]
    pub const fn member_index(self) -> usize {
        self.member_index
    }

    /// Categoria do recurso.
    #[must_use]
    pub const fn kind(self) -> SdatGroupResourceKind {
        self.kind
    }

    /// Índice da entrada na tabela INFO correspondente.
    #[must_use]
    pub const fn info_index(self) -> usize {
        self.info_index
    }

    /// File ID FAT obtido da entrada INFO.
    #[must_use]
    pub const fn file_id(self) -> u16 {
        self.file_id
    }

    /// Bytes do recurso, emprestados do SDAT.
    #[must_use]
    pub const fn bytes(self) -> &'a [u8] {
        self.bytes
    }
}

/// Falha ao resolver um membro de INFO GROUP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SdatGroupError {
    /// A tabela INFO GROUP ou o índice solicitado não existe.
    MissingGroup {
        /// Índice do grupo INFO solicitado.
        group_index: usize,
    },
    /// Um membro usa um tipo GROUP ainda não mapeado pelo leitor.
    UnsupportedMemberType {
        /// Índice do grupo INFO.
        group_index: usize,
        /// Posição do membro dentro do grupo.
        member_index: usize,
        /// Valor bruto do tipo GROUP não reconhecido.
        group_type: u32,
    },
    /// A entrada INFO referenciada pelo membro não existe ou está vazia.
    MissingInfoEntry {
        /// Índice do grupo INFO.
        group_index: usize,
        /// Posição do membro dentro do grupo.
        member_index: usize,
        /// Tabela INFO esperada para o membro.
        record: SdatRecordKind,
        /// Índice ausente na tabela INFO.
        info_index: usize,
    },
    /// A entrada INFO não fornece File ID.
    MissingFileId {
        /// Índice do grupo INFO.
        group_index: usize,
        /// Posição do membro dentro do grupo.
        member_index: usize,
        /// Tabela INFO que contém o registro.
        record: SdatRecordKind,
        /// Índice do registro INFO sem File ID.
        info_index: usize,
    },
    /// O File ID indicado não existe na FAT.
    MissingFatFile {
        /// Índice do grupo INFO.
        group_index: usize,
        /// Posição do membro dentro do grupo.
        member_index: usize,
        /// File ID ausente na tabela FAT.
        file_id: u16,
    },
    /// A assinatura do recurso não corresponde ao tipo declarado no GROUP.
    ResourceKindMismatch {
        /// Índice do grupo INFO.
        group_index: usize,
        /// Posição do membro dentro do grupo.
        member_index: usize,
        /// File ID cuja assinatura foi verificada.
        file_id: u16,
        /// Tipo de recurso esperado pelo tipo GROUP.
        expected: SdatResourceKind,
        /// Tipo identificado nos bytes FAT, ou `None` se inválido.
        actual: Option<SdatResourceKind>,
    },
    /// Não foi possível reservar a lista de membros.
    AllocationFailed {
        /// Quantidade de membros para a qual a reserva foi solicitada.
        count: usize,
    },
}

impl Display for SdatGroupError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingGroup { group_index } => {
                write!(f, "grupo SDAT INFO #{group_index} ausente")
            }
            Self::UnsupportedMemberType {
                group_index,
                member_index,
                group_type,
            } => write!(
                f,
                "tipo GROUP {group_type:#06x} não suportado no grupo #{group_index}, membro #{member_index}"
            ),
            Self::MissingInfoEntry {
                group_index,
                member_index,
                record,
                info_index,
            } => write!(
                f,
                "grupo #{group_index}, membro #{member_index}: entrada INFO {record} #{info_index} ausente"
            ),
            Self::MissingFileId {
                group_index,
                member_index,
                record,
                info_index,
            } => write!(
                f,
                "grupo #{group_index}, membro #{member_index}: entrada INFO {record} #{info_index} sem File ID"
            ),
            Self::MissingFatFile {
                group_index,
                member_index,
                file_id,
            } => write!(
                f,
                "grupo #{group_index}, membro #{member_index}: File ID {file_id} ausente na FAT"
            ),
            Self::ResourceKindMismatch {
                group_index,
                member_index,
                file_id,
                expected,
                actual,
            } => write!(
                f,
                "grupo #{group_index}, membro #{member_index}: File ID {file_id} deveria ser {expected:?}, encontrado {actual:?}"
            ),
            Self::AllocationFailed { count } => write!(
                f,
                "não foi possível reservar {count} recursos do grupo SDAT"
            ),
        }
    }
}

impl Error for SdatGroupError {}

impl<'a> SdatArchive<'a> {
    /// Resolve todos os membros de um grupo INFO para seus arquivos FAT.
    ///
    /// Os pares armazenados no GROUP referenciam índices de tabelas INFO.
    /// Esta função não confunde esses índices com File IDs e verifica a
    /// assinatura SSEQ/SSAR/SBNK/SWAR antes de devolver cada recurso.
    ///
    /// # Errors
    ///
    /// Retorna erro se o grupo, algum membro, a entrada INFO, o File ID ou a
    /// assinatura do recurso estiver ausente, inválido ou não for suportado.
    pub fn resolve_group(
        &self,
        info: &SdatInfo<'a>,
        group_index: usize,
    ) -> Result<Vec<SdatGroupResource<'a>>, SdatGroupError> {
        let group = info
            .entry(SdatRecordKind::Group, group_index)
            .ok_or(SdatGroupError::MissingGroup { group_index })?;
        let count = group
            .group_member_count()
            .ok_or(SdatGroupError::MissingGroup { group_index })?;
        let mut resources = Vec::new();
        resources
            .try_reserve_exact(count)
            .map_err(|_| SdatGroupError::AllocationFailed { count })?;

        for member_index in 0..count {
            let (group_type, info_index_raw) = group
                .group_member(member_index)
                .ok_or(SdatGroupError::MissingGroup { group_index })?;
            let kind = SdatGroupResourceKind::from_group_type(group_type).ok_or(
                SdatGroupError::UnsupportedMemberType {
                    group_index,
                    member_index,
                    group_type,
                },
            )?;
            let info_index = usize::try_from(info_index_raw).unwrap_or(usize::MAX);
            let record = kind.info_record();
            let entry = info
                .entry(record, info_index)
                .ok_or(SdatGroupError::MissingInfoEntry {
                    group_index,
                    member_index,
                    record,
                    info_index,
                })?;
            let file_id = entry.file_id().ok_or(SdatGroupError::MissingFileId {
                group_index,
                member_index,
                record,
                info_index,
            })?;
            let bytes = self
                .file(usize::from(file_id))
                .ok_or(SdatGroupError::MissingFatFile {
                    group_index,
                    member_index,
                    file_id,
                })?;
            let actual = self.resource_kind(usize::from(file_id));
            let expected = kind.expected_resource();
            if actual != Some(expected) {
                return Err(SdatGroupError::ResourceKindMismatch {
                    group_index,
                    member_index,
                    file_id,
                    expected,
                    actual,
                });
            }
            resources.push(SdatGroupResource {
                group_index,
                member_index,
                kind,
                info_index,
                file_id,
                bytes,
            });
        }
        Ok(resources)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_only_documented_group_resource_types() {
        assert_eq!(
            SdatGroupResourceKind::from_group_type(0x0700),
            Some(SdatGroupResourceKind::Sequence)
        );
        assert_eq!(
            SdatGroupResourceKind::from_group_type(0x0803),
            Some(SdatGroupResourceKind::SequenceArchive)
        );
        assert_eq!(
            SdatGroupResourceKind::from_group_type(0x0601),
            Some(SdatGroupResourceKind::Bank)
        );
        assert_eq!(
            SdatGroupResourceKind::from_group_type(0x0402),
            Some(SdatGroupResourceKind::WaveArchive)
        );
        assert_eq!(SdatGroupResourceKind::from_group_type(0xFFFF), None);
    }

    #[test]
    fn resource_types_map_to_their_own_info_tables() {
        assert_eq!(
            SdatGroupResourceKind::Sequence.info_record(),
            SdatRecordKind::Sequence
        );
        assert_eq!(
            SdatGroupResourceKind::SequenceArchive.info_record(),
            SdatRecordKind::SequenceArchive
        );
        assert_eq!(
            SdatGroupResourceKind::Bank.info_record(),
            SdatRecordKind::Bank
        );
        assert_eq!(
            SdatGroupResourceKind::WaveArchive.info_record(),
            SdatRecordKind::WaveArchive
        );
    }
}
