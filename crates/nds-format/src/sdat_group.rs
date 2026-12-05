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

    const INFO_OFFSET: usize = 0x40;
    const INFO_SIZE: usize = 0x90;
    const FAT_OFFSET: usize = INFO_OFFSET + INFO_SIZE;
    const FAT_SIZE: usize = 0x1C;
    const FILE_OFFSET: usize = FAT_OFFSET + FAT_SIZE;
    const FILE_SIZE: usize = 0x10;
    const RESOURCE_OFFSET: usize = FILE_OFFSET + 0x0C;
    const GROUP_TABLE_OFFSET: usize = 0x40;
    const GROUP_ENTRY_OFFSET: usize = 0x50;
    const RESOURCE_TABLE_OFFSET: usize = 0x60;
    const RESOURCE_ENTRY_OFFSET: usize = 0x70;

    fn write_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn synthetic_sdat(
        group_type: u32,
        info_index: u32,
        file_id: u16,
        resource_signature: [u8; 4],
    ) -> Vec<u8> {
        let mut bytes = vec![0_u8; RESOURCE_OFFSET + 4];

        let (record_table_index, record_size) = match group_type {
            0x0700 => (0, 12), // SEQ
            0x0803 => (1, 4),  // SEQARC
            0x0601 => (2, 12), // BANK
            0x0402 => (3, 4),  // WAVEARC
            _ => (0, 12),
        };

        bytes[..4].copy_from_slice(b"SDAT");
        bytes[4..6].copy_from_slice(&[0xFF, 0xFE]);
        write_u16(&mut bytes, 6, 0x0100);
        let file_size = u32::try_from(bytes.len()).expect("fixture cabe em u32");
        write_u32(&mut bytes, 8, file_size);
        write_u16(&mut bytes, 0x0C, 0x40);
        write_u16(&mut bytes, 0x0E, 3);
        write_u32(&mut bytes, 0x18, INFO_OFFSET as u32);
        write_u32(&mut bytes, 0x1C, INFO_SIZE as u32);
        write_u32(&mut bytes, 0x20, FAT_OFFSET as u32);
        write_u32(&mut bytes, 0x24, FAT_SIZE as u32);
        write_u32(&mut bytes, 0x28, FILE_OFFSET as u32);
        write_u32(&mut bytes, 0x2C, FILE_SIZE as u32);

        bytes[INFO_OFFSET..INFO_OFFSET + 4].copy_from_slice(b"INFO");
        write_u32(&mut bytes, INFO_OFFSET + 4, INFO_SIZE as u32);

        // GROUP contém o par (tipo, índice INFO), nunca um File ID FAT.
        write_u32(
            &mut bytes,
            INFO_OFFSET + 8 + 5 * 4,
            GROUP_TABLE_OFFSET as u32,
        );
        write_u32(
            &mut bytes,
            INFO_OFFSET + GROUP_TABLE_OFFSET,
            1,
        );
        write_u32(
            &mut bytes,
            INFO_OFFSET + GROUP_TABLE_OFFSET + 4,
            GROUP_ENTRY_OFFSET as u32,
        );
        write_u32(&mut bytes, INFO_OFFSET + GROUP_ENTRY_OFFSET, 1);
        write_u32(
            &mut bytes,
            INFO_OFFSET + GROUP_ENTRY_OFFSET + 4,
            group_type,
        );
        write_u32(
            &mut bytes,
            INFO_OFFSET + GROUP_ENTRY_OFFSET + 8,
            info_index,
        );

        // Cada tipo GROUP aponta para sua própria tabela INFO.
        write_u32(
            &mut bytes,
            INFO_OFFSET + 8 + record_table_index * 4,
            RESOURCE_TABLE_OFFSET as u32,
        );
        write_u32(
            &mut bytes,
            INFO_OFFSET + RESOURCE_TABLE_OFFSET,
            1,
        );
        write_u32(
            &mut bytes,
            INFO_OFFSET + RESOURCE_TABLE_OFFSET + 4,
            RESOURCE_ENTRY_OFFSET as u32,
        );
        write_u16(
            &mut bytes,
            INFO_OFFSET + RESOURCE_ENTRY_OFFSET,
            file_id,
        );
        if record_size == 12 {
            // Campos adicionais de SEQ/BANK permanecem zerados na fixture.
            write_u16(
                &mut bytes,
                INFO_OFFSET + RESOURCE_ENTRY_OFFSET + 4,
                0,
            );
        }

        bytes[FAT_OFFSET..FAT_OFFSET + 4].copy_from_slice(b"FAT ");
        write_u32(&mut bytes, FAT_OFFSET + 4, FAT_SIZE as u32);
        write_u32(&mut bytes, FAT_OFFSET + 8, 1);
        write_u32(&mut bytes, FAT_OFFSET + 12, RESOURCE_OFFSET as u32);
        write_u32(&mut bytes, FAT_OFFSET + 16, 4);

        bytes[FILE_OFFSET..FILE_OFFSET + 4].copy_from_slice(b"FILE");
        write_u32(&mut bytes, FILE_OFFSET + 4, FILE_SIZE as u32);
        write_u32(&mut bytes, FILE_OFFSET + 8, 1);
        bytes[RESOURCE_OFFSET..RESOURCE_OFFSET + 4].copy_from_slice(&resource_signature);
        bytes
    }

    fn resolve_fixture(
        bytes: &[u8],
        group_index: usize,
    ) -> Result<Vec<SdatGroupResource<'_>>, SdatGroupError> {
        let archive = SdatArchive::parse(bytes).expect("SDAT sintético estruturalmente válido");
        let info = archive.parse_info().expect("INFO sintético válido");
        archive.resolve_group(&info, group_index)
    }

    #[test]
    fn resolves_sequence_archive_member_through_its_info_table() {
        let bytes = synthetic_sdat(0x0803, 0, 0, *b"SSAR");
        let resources = resolve_fixture(&bytes, 0).expect("SSAR resolvido");
        assert_eq!(resources.len(), 1);
        assert_eq!(resources[0].kind(), SdatGroupResourceKind::SequenceArchive);
        assert_eq!(resources[0].info_index(), 0);
        assert_eq!(resources[0].file_id(), 0);
        assert_eq!(resources[0].bytes(), b"SSAR");
    }

    #[test]
    fn resolves_bank_member_through_its_info_table() {
        let bytes = synthetic_sdat(0x0601, 0, 0, *b"SBNK");
        let resources = resolve_fixture(&bytes, 0).expect("SBNK resolvido");
        assert_eq!(resources.len(), 1);
        assert_eq!(resources[0].kind(), SdatGroupResourceKind::Bank);
        assert_eq!(resources[0].info_index(), 0);
        assert_eq!(resources[0].file_id(), 0);
        assert_eq!(resources[0].bytes(), b"SBNK");
    }

    #[test]
    fn resolves_wave_archive_member_through_its_info_table() {
        let bytes = synthetic_sdat(0x0402, 0, 0, *b"SWAR");
        let resources = resolve_fixture(&bytes, 0).expect("SWAR resolvido");
        assert_eq!(resources.len(), 1);
        assert_eq!(resources[0].kind(), SdatGroupResourceKind::WaveArchive);
        assert_eq!(resources[0].info_index(), 0);
        assert_eq!(resources[0].file_id(), 0);
        assert_eq!(resources[0].bytes(), b"SWAR");
    }

    #[test]
    fn resolves_group_member_through_info_fat_and_file() {
        let bytes = synthetic_sdat(0x0700, 0, 0, *b"SSEQ");
        let resources = resolve_fixture(&bytes, 0).expect("grupo resolvido");

        assert_eq!(resources.len(), 1);
        assert_eq!(resources[0].group_index(), 0);
        assert_eq!(resources[0].member_index(), 0);
        assert_eq!(resources[0].kind(), SdatGroupResourceKind::Sequence);
        assert_eq!(resources[0].info_index(), 0);
        assert_eq!(resources[0].file_id(), 0);
        assert_eq!(resources[0].bytes(), b"SSEQ");
    }

    #[test]
    fn rejects_group_index_outside_info_table() {
        let bytes = synthetic_sdat(0x0700, 0, 0, *b"SSEQ");
        assert_eq!(
            resolve_fixture(&bytes, 1),
            Err(SdatGroupError::MissingGroup { group_index: 1 })
        );
    }

    #[test]
    fn rejects_member_with_missing_info_entry() {
        let bytes = synthetic_sdat(0x0700, 1, 0, *b"SSEQ");
        assert!(matches!(
            resolve_fixture(&bytes, 0),
            Err(SdatGroupError::MissingInfoEntry {
                group_index: 0,
                member_index: 0,
                record: SdatRecordKind::Sequence,
                info_index: 1,
            })
        ));
    }

    #[test]
    fn rejects_member_with_missing_fat_file() {
        let bytes = synthetic_sdat(0x0700, 0, 7, *b"SSEQ");
        assert!(matches!(
            resolve_fixture(&bytes, 0),
            Err(SdatGroupError::MissingFatFile {
                group_index: 0,
                member_index: 0,
                file_id: 7,
            })
        ));
    }

    #[test]
    fn rejects_resource_signature_that_disagrees_with_group_type() {
        let bytes = synthetic_sdat(0x0700, 0, 0, *b"SBNK");
        assert!(matches!(
            resolve_fixture(&bytes, 0),
            Err(SdatGroupError::ResourceKindMismatch {
                group_index: 0,
                member_index: 0,
                file_id: 0,
                expected: SdatResourceKind::Sequence,
                actual: Some(SdatResourceKind::Bank),
            })
        ));
    }

    #[test]
    fn rejects_unsupported_group_member_type() {
        let bytes = synthetic_sdat(0xFFFF, 0, 0, *b"SSEQ");
        assert!(matches!(
            resolve_fixture(&bytes, 0),
            Err(SdatGroupError::UnsupportedMemberType {
                group_index: 0,
                member_index: 0,
                group_type: 0xFFFF,
            })
        ));
    }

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
