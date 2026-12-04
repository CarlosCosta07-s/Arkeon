//! Leitura e seleção das cópias Normal/Boxes do arquivo de save de Platinum.
//!
//! O formato é derivado da revisão autorizada de pret/pokeplatinum documentada
//! em docs/UPSTREAM_ATTRIBUTION.md. O módulo não acessa arquivos do usuário:
//! recebe bytes já lidos e usa somente os contratos SaveData medidos pelo crate.

use std::cmp::Ordering;
use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::{
    SaveBlockFooter, SaveBlockFooterError, SaveDataBlockRegion, SaveDataPageMap, crc16_ccitt,
    save_data_layout,
};

/// Qual cópia do bloco foi escolhida pelo SaveData_LoadCheck original.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveCopyId {
    /// Cópia primária, iniciada em PRIMARY_SECTOR_START.
    Primary,
    /// Cópia de backup, iniciada em BACKUP_SECTOR_START.
    Backup,
}

impl SaveCopyId {
    const fn other(self) -> Self {
        match self {
            Self::Primary => Self::Backup,
            Self::Backup => Self::Primary,
        }
    }
}

/// Resultado compatível com LOAD_RESULT_EMPTY/OK/CORRUPT/ERROR de Platinum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveDataLoadResult {
    /// Nenhum dos dois blocos possui footer válido nas duas cópias.
    Empty,
    /// Os blocos selecionados têm contadores globais consistentes.
    Ok,
    /// Platinum selecionaria dados recuperáveis, mas os blocos/cópias divergem.
    Corrupt,
    /// A combinação de cópias não permite uma seleção coerente.
    Error,
}

/// Estado de validade das cópias de um bloco, como SECTOR_RESULT_*.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveSectorComparison {
    /// Nenhuma cópia passou pela validação do footer.
    Invalid,
    /// Exatamente uma cópia passou pela validação.
    PartialValid,
    /// As duas cópias passaram pela validação.
    Valid,
}

/// Diagnóstico individual de uma cópia de bloco.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveBlockCopyDiagnostic {
    /// Cópia inspecionada.
    pub copy: SaveCopyId,
    /// ID do bloco Normal (0) ou Boxes (1).
    pub block_id: u8,
    /// Footer válido, quando a cópia passou em todas as verificações.
    pub footer: Option<SaveBlockFooter>,
    /// Motivo da rejeição. É None quando o footer é válido.
    pub error: Option<SaveBlockFooterError>,
}

/// Decisão final de uma das entradas de SaveBlockInfo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveBlockDecision {
    /// ID do bloco Normal (0) ou Boxes (1).
    pub block_id: u8,
    /// Resultado da comparação original entre cópia primária e backup.
    pub comparison: SaveSectorComparison,
    /// Cópia efetivamente usada na reconstrução.
    pub selected_copy: Option<SaveCopyId>,
    /// Footer validado da cópia escolhida.
    pub footer: Option<SaveBlockFooter>,
}

/// Diagnóstico da decisão de leitura do SaveData.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveDataLoadReport {
    /// Resultado equivalente ao retorno de SaveData_LoadCheck.
    pub result: SaveDataLoadResult,
    /// Contador global escolhido a partir do bloco Normal.
    pub global_counter: Option<u32>,
    /// Seleção do bloco Normal.
    pub normal: SaveBlockDecision,
    /// Seleção do bloco Boxes.
    pub boxes: SaveBlockDecision,
    /// Resultado da validação de cada cópia, útil para diagnóstico.
    pub diagnostics: Vec<SaveBlockCopyDiagnostic>,
}

/// Dados reconstruídos e checksums das páginas SaveTable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReconstructedSaveData {
    /// Relatório da seleção entre as cópias primária e backup.
    pub report: SaveDataLoadReport,
    /// Corpo SaveData reconstruído, quando o upstream escolheu uma combinação.
    ///
    /// O buffer tem SAVE_SECTOR_SIZE * SAVE_PAGE_MAX bytes; páginas e blocos
    /// ocupam apenas os intervalos descritos pelo mapa.
    pub body: Option<Vec<u8>>,
    /// Páginas da tabela original, preservando ID, tamanho, offset e bloco.
    pub pages: Vec<crate::SaveTablePage>,
    /// CRC16 de cada página SaveTable, na ordem de `pages`.
    ///
    /// Os valores são calculados somente quando existe um corpo reconstruído.
    pub page_checksums: Option<Vec<u16>>,
}

impl ReconstructedSaveData {
    /// Acessa uma página pelo ID original de `gSaveTable` e atualiza seu CRC16.
    ///
    /// Retorna None quando não há corpo/checksums reconstruídos ou quando o ID
    /// não existe. O callback recebe exatamente os bytes da página, sem footer
    /// do bloco. Depois que ele retorna, o checksum correspondente é recalculado.
    ///
    /// Esta fronteira permite passar a página Player ao `GameRuntime` sem
    /// duplicar offsets ou permitir que chamadores calculem CRCs manualmente.
    pub fn with_page_mut<R>(
        &mut self,
        page_id: u32,
        update: impl FnOnce(&mut [u8]) -> R,
    ) -> Option<R> {
        let index = self.pages.iter().position(|page| page.page_id == page_id)?;
        let page = self.pages[index];
        let checksum_slot = self.page_checksums.as_mut()?.get_mut(index)?;
        let body = self.body.as_mut()?;
        let start = usize::try_from(page.location).ok()?;
        let size = usize::try_from(page.size).ok()?;
        let end = start.checked_add(size)?;
        let bytes = body.get_mut(start..end)?;

        let result = update(bytes);
        let checksum = crc16_ccitt(bytes);
        *checksum_slot = checksum;
        self.pages[index].checksum = checksum;
        Some(result)
    }
}

/// Erros de estrutura ao ler o contêiner bruto de SaveData.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveDataFileError {
    /// O mapa precisa conter exatamente Normal e Boxes, na ordem de IDs 0 e 1.
    InvalidBlockCount {
        /// Quantidade de regiões encontrada.
        actual: usize,
    },
    /// O ID do bloco não corresponde à posição esperada no mapa.
    InvalidBlockId {
        /// Índice da região no vetor de blocos.
        index: usize,
        /// ID encontrado.
        actual: u8,
        /// ID exigido para essa posição.
        expected: u8,
    },
    /// O intervalo de um bloco ultrapassa a capacidade ou sofre overflow.
    InvalidBlockRange {
        /// ID do bloco com intervalo inválido.
        block_id: u8,
    },
    /// Os intervalos de bloco não são crescentes e não se sobrepõem.
    OverlappingBlocks {
        /// ID do bloco que se sobrepõe ao anterior.
        block_id: u8,
    },
    /// Uma página não cabe no corpo definido por SaveData.
    InvalidPageRange {
        /// ID da página SaveTable com intervalo inválido.
        page_id: u32,
    },
    /// A capacidade sector_size * page_max excedeu o intervalo representável.
    CapacityOverflow,
    /// Uma das cópias fornecidas não contém todos os bytes da região SaveData.
    CopyTooShort {
        /// Cópia que está incompleta.
        copy: SaveCopyId,
        /// Quantidade de bytes recebida.
        actual: usize,
        /// Quantidade mínima de bytes necessária.
        required: usize,
    },
    /// A imagem não contém a região primária ou a região de backup completa.
    RawImageTooShort {
        /// Comprimento total da imagem recebida.
        actual: usize,
        /// Comprimento mínimo necessário para ler ambas as cópias.
        required: usize,
    },
}

impl Display for SaveDataFileError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidBlockCount { actual } => {
                write!(
                    formatter,
                    "mapa SaveData contém {actual} blocos; eram esperados 2"
                )
            }
            Self::InvalidBlockId {
                index,
                actual,
                expected,
            } => write!(
                formatter,
                "bloco na posição {index} tem ID {actual}; esperado {expected}"
            ),
            Self::InvalidBlockRange { block_id } => {
                write!(
                    formatter,
                    "intervalo do bloco {block_id} excede o corpo SaveData"
                )
            }
            Self::OverlappingBlocks { block_id } => {
                write!(
                    formatter,
                    "intervalo do bloco {block_id} se sobrepõe ao anterior"
                )
            }
            Self::InvalidPageRange { page_id } => {
                write!(
                    formatter,
                    "intervalo da página SaveTable {page_id} excede o corpo"
                )
            }
            Self::CapacityOverflow => formatter.write_str("capacidade SaveData excede usize"),
            Self::CopyTooShort {
                copy,
                actual,
                required,
            } => write!(
                formatter,
                "cópia {copy:?} contém {actual} bytes; são necessários {required}"
            ),
            Self::RawImageTooShort { actual, required } => write!(
                formatter,
                "imagem SaveData contém {actual} bytes; são necessários {required}"
            ),
        }
    }
}

impl Error for SaveDataFileError {}

#[derive(Debug, Clone, Copy)]
struct SectorComparison {
    status: SaveSectorComparison,
    current: Option<SaveCopyId>,
    stale: Option<SaveCopyId>,
}

fn compare_counters(primary: u32, backup: u32) -> Ordering {
    // SaveCheckInfo_CompareCounters considera 0xFFFFFFFF imediatamente
    // anterior a zero para preservar a ordenação durante o wrap do contador.
    if primary == u32::MAX && backup == 0 {
        Ordering::Less
    } else if primary == 0 && backup == u32::MAX {
        Ordering::Greater
    } else {
        primary.cmp(&backup)
    }
}

fn compare_sector_footers(
    primary: Option<SaveBlockFooter>,
    backup: Option<SaveBlockFooter>,
) -> SectorComparison {
    match (primary, backup) {
        (Some(primary_footer), Some(backup_footer)) => {
            let global = compare_counters(primary_footer.save_counter, backup_footer.save_counter);
            let block = compare_counters(primary_footer.block_counter, backup_footer.block_counter);
            let current = match global {
                Ordering::Greater => SaveCopyId::Primary,
                Ordering::Less => SaveCopyId::Backup,
                Ordering::Equal => match block {
                    Ordering::Greater | Ordering::Equal => SaveCopyId::Primary,
                    Ordering::Less => SaveCopyId::Backup,
                },
            };
            SectorComparison {
                status: SaveSectorComparison::Valid,
                current: Some(current),
                stale: Some(current.other()),
            }
        }
        (Some(_), None) => SectorComparison {
            status: SaveSectorComparison::PartialValid,
            current: Some(SaveCopyId::Primary),
            stale: None,
        },
        (None, Some(_)) => SectorComparison {
            status: SaveSectorComparison::PartialValid,
            current: Some(SaveCopyId::Backup),
            stale: None,
        },
        (None, None) => SectorComparison {
            status: SaveSectorComparison::Invalid,
            current: None,
            stale: None,
        },
    }
}

fn footer_from(
    diagnostics: &[SaveBlockCopyDiagnostic],
    block_id: u8,
    copy: SaveCopyId,
) -> Option<SaveBlockFooter> {
    diagnostics
        .iter()
        .find(|item| item.block_id == block_id && item.copy == copy)
        .and_then(|item| item.footer)
}

fn validate_map(map: &SaveDataPageMap, capacity: usize) -> Result<(), SaveDataFileError> {
    if map.blocks.len() != 2 {
        return Err(SaveDataFileError::InvalidBlockCount {
            actual: map.blocks.len(),
        });
    }

    let mut previous_end = 0_usize;
    for (index, block) in map.blocks.iter().enumerate() {
        let expected = index as u8;
        if block.block_id != expected {
            return Err(SaveDataFileError::InvalidBlockId {
                index,
                actual: block.block_id,
                expected,
            });
        }

        let start =
            usize::try_from(block.offset).map_err(|_| SaveDataFileError::InvalidBlockRange {
                block_id: block.block_id,
            })?;
        let size =
            usize::try_from(block.size).map_err(|_| SaveDataFileError::InvalidBlockRange {
                block_id: block.block_id,
            })?;
        let end = start
            .checked_add(size)
            .ok_or(SaveDataFileError::InvalidBlockRange {
                block_id: block.block_id,
            })?;

        if size == 0 || end > capacity {
            return Err(SaveDataFileError::InvalidBlockRange {
                block_id: block.block_id,
            });
        }
        if index > 0 && start < previous_end {
            return Err(SaveDataFileError::OverlappingBlocks {
                block_id: block.block_id,
            });
        }
        previous_end = end;
    }

    if map.total_size as usize > capacity {
        return Err(SaveDataFileError::InvalidBlockRange { block_id: 1 });
    }

    for page in &map.pages {
        let start =
            usize::try_from(page.location).map_err(|_| SaveDataFileError::InvalidPageRange {
                page_id: page.page_id,
            })?;
        let size = usize::try_from(page.size).map_err(|_| SaveDataFileError::InvalidPageRange {
            page_id: page.page_id,
        })?;
        let end = start
            .checked_add(size)
            .ok_or(SaveDataFileError::InvalidPageRange {
                page_id: page.page_id,
            })?;
        if size == 0 || end > capacity {
            return Err(SaveDataFileError::InvalidPageRange {
                page_id: page.page_id,
            });
        }
    }

    Ok(())
}

fn read_copy_footers(
    copy_bytes: &[u8],
    copy: SaveCopyId,
    blocks: &[SaveDataBlockRegion],
    diagnostics: &mut Vec<SaveBlockCopyDiagnostic>,
) -> Vec<Option<SaveBlockFooter>> {
    let mut footers = Vec::with_capacity(blocks.len());
    for block in blocks {
        let start = block.offset as usize;
        let end = start + block.size as usize;
        let bytes = &copy_bytes[start..end];
        match SaveBlockFooter::parse(bytes, block.block_id) {
            Ok(footer) => {
                footers.push(Some(footer));
                diagnostics.push(SaveBlockCopyDiagnostic {
                    copy,
                    block_id: block.block_id,
                    footer: Some(footer),
                    error: None,
                });
            }
            Err(error) => {
                footers.push(None);
                diagnostics.push(SaveBlockCopyDiagnostic {
                    copy,
                    block_id: block.block_id,
                    footer: None,
                    error: Some(error),
                });
            }
        }
    }
    footers
}

/// Lê a imagem bruta de save e aplica o algoritmo de seleção de cópias de Platinum.
///
/// O contrato reproduz a leitura de SAVE_SECTOR_SIZE * SAVE_PAGE_MAX bytes
/// a partir de PRIMARY_SECTOR_START e BACKUP_SECTOR_START, a validação dos
/// footers Normal/Boxes e as regras de SaveCheckInfo_CompareSectors /
/// SaveData_LoadCheck da revisão upstream fixada.
///
/// O resultado não lê nem grava arquivos no disco, não interpreta saves extras
/// e não altera o buffer de entrada. Use um mapa construído a partir das
/// 38 sizeFunc originais; não forneça offsets estimados manualmente.
pub fn load_save_image(
    raw_image: &[u8],
    map: &SaveDataPageMap,
) -> Result<ReconstructedSaveData, SaveDataFileError> {
    let layout = save_data_layout();
    let sector_size = layout.constants.sector_size;
    let page_max = layout.constants.page_max;
    let primary_sector = layout.constants.primary_sector_start;
    let backup_sector = layout.constants.backup_sector_start;

    let copy_size = sector_size
        .checked_mul(page_max)
        .ok_or(SaveDataFileError::CapacityOverflow)?;
    let primary_start = primary_sector
        .checked_mul(sector_size)
        .ok_or(SaveDataFileError::CapacityOverflow)?;
    let backup_start = backup_sector
        .checked_mul(sector_size)
        .ok_or(SaveDataFileError::CapacityOverflow)?;
    let primary_end = primary_start
        .checked_add(copy_size)
        .ok_or(SaveDataFileError::CapacityOverflow)?;
    let backup_end = backup_start
        .checked_add(copy_size)
        .ok_or(SaveDataFileError::CapacityOverflow)?;

    if raw_image.len() < primary_end.max(backup_end) {
        return Err(SaveDataFileError::RawImageTooShort {
            actual: raw_image.len(),
            required: primary_end.max(backup_end),
        });
    }

    load_save_copies(
        &raw_image[primary_start..primary_end],
        &raw_image[backup_start..backup_end],
        map,
    )
}

/// Inspeciona diretamente as duas regiões de 32 setores lidas pelo SaveData original.
///
/// Cada fatia deve conter pelo menos SAVE_SECTOR_SIZE * SAVE_PAGE_MAX bytes.
/// Esta função é útil para testes ou para hosts que já separam as regiões.
pub fn load_save_copies(
    primary_copy: &[u8],
    backup_copy: &[u8],
    map: &SaveDataPageMap,
) -> Result<ReconstructedSaveData, SaveDataFileError> {
    let layout = save_data_layout();
    let capacity = layout
        .constants
        .sector_size
        .checked_mul(layout.constants.page_max)
        .ok_or(SaveDataFileError::CapacityOverflow)?;

    validate_map(map, capacity)?;

    for (copy, bytes) in [
        (SaveCopyId::Primary, primary_copy),
        (SaveCopyId::Backup, backup_copy),
    ] {
        if bytes.len() < capacity {
            return Err(SaveDataFileError::CopyTooShort {
                copy,
                actual: bytes.len(),
                required: capacity,
            });
        }
    }

    let mut diagnostics = Vec::with_capacity(map.blocks.len() * 2);
    let primary_footers = read_copy_footers(
        primary_copy,
        SaveCopyId::Primary,
        &map.blocks,
        &mut diagnostics,
    );
    let backup_footers = read_copy_footers(
        backup_copy,
        SaveCopyId::Backup,
        &map.blocks,
        &mut diagnostics,
    );

    let normal_comparison = compare_sector_footers(primary_footers[0], backup_footers[0]);
    let boxes_comparison = compare_sector_footers(primary_footers[1], backup_footers[1]);

    let (result, normal_copy, boxes_copy) =
        match (normal_comparison.status, boxes_comparison.status) {
            (SaveSectorComparison::Invalid, SaveSectorComparison::Invalid) => {
                (SaveDataLoadResult::Empty, None, None)
            }
            (SaveSectorComparison::Invalid, _) | (_, SaveSectorComparison::Invalid) => {
                (SaveDataLoadResult::Error, None, None)
            }
            (SaveSectorComparison::Valid, SaveSectorComparison::Valid) => {
                let normal_current = normal_comparison.current.expect("valid normal comparison");
                let boxes_current = boxes_comparison.current.expect("valid boxes comparison");
                let normal_footer = footer_from(&diagnostics, 0, normal_current)
                    .expect("selected normal footer was validated");
                let boxes_footer = footer_from(&diagnostics, 1, boxes_current)
                    .expect("selected boxes footer was validated");
                if normal_footer.save_counter == boxes_footer.save_counter {
                    (
                        SaveDataLoadResult::Ok,
                        Some(normal_current),
                        Some(boxes_current),
                    )
                } else {
                    (
                        SaveDataLoadResult::Corrupt,
                        normal_comparison.stale,
                        Some(boxes_current),
                    )
                }
            }
            (SaveSectorComparison::PartialValid, SaveSectorComparison::Valid) => {
                let normal_current = normal_comparison
                    .current
                    .expect("partial normal has one copy");
                let boxes_current = boxes_comparison.current.expect("valid boxes comparison");
                let normal_footer = footer_from(&diagnostics, 0, normal_current)
                    .expect("selected normal footer was validated");
                let boxes_current_footer = footer_from(&diagnostics, 1, boxes_current)
                    .expect("selected boxes footer was validated");

                if normal_footer.save_counter == boxes_current_footer.save_counter {
                    (
                        SaveDataLoadResult::Corrupt,
                        Some(normal_current),
                        Some(boxes_current),
                    )
                } else {
                    let boxes_stale = boxes_comparison.stale.expect("valid boxes has stale copy");
                    let boxes_stale_footer = footer_from(&diagnostics, 1, boxes_stale)
                        .expect("stale boxes footer was validated");
                    if normal_footer.save_counter == boxes_stale_footer.save_counter {
                        (
                            SaveDataLoadResult::Corrupt,
                            Some(normal_current),
                            Some(boxes_stale),
                        )
                    } else {
                        (SaveDataLoadResult::Error, None, None)
                    }
                }
            }
            (SaveSectorComparison::Valid, SaveSectorComparison::PartialValid) => {
                let normal_current = normal_comparison.current.expect("valid normal comparison");
                let boxes_current = boxes_comparison
                    .current
                    .expect("partial boxes has one copy");
                let normal_current_footer = footer_from(&diagnostics, 0, normal_current)
                    .expect("selected normal footer was validated");
                let boxes_footer = footer_from(&diagnostics, 1, boxes_current)
                    .expect("selected boxes footer was validated");

                if normal_current_footer.save_counter == boxes_footer.save_counter {
                    (
                        SaveDataLoadResult::Ok,
                        Some(normal_current),
                        Some(boxes_current),
                    )
                } else {
                    (
                        SaveDataLoadResult::Corrupt,
                        normal_comparison.stale,
                        Some(boxes_current),
                    )
                }
            }
            (SaveSectorComparison::PartialValid, SaveSectorComparison::PartialValid) => {
                let normal_current = normal_comparison
                    .current
                    .expect("partial normal has one copy");
                let boxes_current = boxes_comparison
                    .current
                    .expect("partial boxes has one copy");
                if normal_current == boxes_current {
                    (
                        SaveDataLoadResult::Ok,
                        Some(normal_current),
                        Some(boxes_current),
                    )
                } else {
                    (
                        SaveDataLoadResult::Corrupt,
                        Some(normal_current),
                        Some(boxes_current),
                    )
                }
            }
        };

    let normal_footer = normal_copy.and_then(|copy| footer_from(&diagnostics, 0, copy));
    let boxes_footer = boxes_copy.and_then(|copy| footer_from(&diagnostics, 1, copy));
    let report = SaveDataLoadReport {
        result,
        global_counter: normal_footer.map(|footer| footer.save_counter),
        normal: SaveBlockDecision {
            block_id: 0,
            comparison: normal_comparison.status,
            selected_copy: normal_copy,
            footer: normal_footer,
        },
        boxes: SaveBlockDecision {
            block_id: 1,
            comparison: boxes_comparison.status,
            selected_copy: boxes_copy,
            footer: boxes_footer,
        },
        diagnostics,
    };

    let (Some(normal_copy), Some(boxes_copy)) = (normal_copy, boxes_copy) else {
        return Ok(ReconstructedSaveData {
            report,
            body: None,
            pages: map.pages.clone(),
            page_checksums: None,
        });
    };

    let mut body = vec![0_u8; capacity];
    for (block, selected_copy) in map.blocks.iter().zip([normal_copy, boxes_copy]) {
        let copy_bytes = match selected_copy {
            SaveCopyId::Primary => primary_copy,
            SaveCopyId::Backup => backup_copy,
        };
        let start = block.offset as usize;
        let end = start + block.size as usize;
        body[start..end].copy_from_slice(&copy_bytes[start..end]);
    }

    let mut pages = map.pages.clone();
    let mut page_checksums = Vec::with_capacity(pages.len());
    for page in &mut pages {
        let start = page.location as usize;
        let end = start + page.size as usize;
        let checksum = crc16_ccitt(&body[start..end]);
        page.checksum = checksum;
        page_checksums.push(checksum);
    }

    Ok(ReconstructedSaveData {
        report,
        body: Some(body),
        pages,
        page_checksums: Some(page_checksums),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SaveTableEntrySpec, build_save_data_page_map};

    fn test_map() -> SaveDataPageMap {
        build_save_data_page_map(
            &[
                SaveTableEntrySpec {
                    data_id: 0,
                    block_id: 0,
                    raw_size: 12,
                },
                SaveTableEntrySpec {
                    data_id: 1,
                    block_id: 1,
                    raw_size: 12,
                },
            ],
            2,
            0x1000,
            32,
            20,
        )
        .expect("mapa sintético de SaveTable")
    }

    fn make_block(
        block: &SaveDataBlockRegion,
        save_counter: u32,
        block_counter: u32,
        payload_byte: u8,
    ) -> Vec<u8> {
        let mut bytes = vec![payload_byte; block.size as usize];
        let footer_start = bytes.len() - 20;
        let checksum = crc16_ccitt(&bytes[..footer_start]);

        bytes[footer_start..footer_start + 4].copy_from_slice(&save_counter.to_le_bytes());
        bytes[footer_start + 4..footer_start + 8].copy_from_slice(&block_counter.to_le_bytes());
        bytes[footer_start + 8..footer_start + 12].copy_from_slice(&(block.size).to_le_bytes());
        bytes[footer_start + 12..footer_start + 16].copy_from_slice(&0x2006_0623_u32.to_le_bytes());
        bytes[footer_start + 16] = block.block_id;
        bytes[footer_start + 18..footer_start + 20].copy_from_slice(&checksum.to_le_bytes());
        bytes
    }

    fn make_copy(map: &SaveDataPageMap, counters: [(u32, u32, u8); 2]) -> Vec<u8> {
        let layout = save_data_layout();
        let capacity = layout.constants.sector_size * layout.constants.page_max;
        let mut bytes = vec![0_u8; capacity];
        for block in &map.blocks {
            let (save_counter, block_counter, payload) = counters[block.block_id as usize];
            let contents = make_block(block, save_counter, block_counter, payload);
            let start = block.offset as usize;
            let end = start + block.size as usize;
            bytes[start..end].copy_from_slice(&contents);
        }
        bytes
    }

    #[test]
    fn selects_primary_when_valid_copies_have_equal_counters() {
        let map = test_map();
        let primary = make_copy(&map, [(7, 3, 0x11), (7, 3, 0x22)]);
        let backup = make_copy(&map, [(7, 3, 0x33), (7, 3, 0x44)]);

        let loaded = load_save_copies(&primary, &backup, &map).expect("leitura");
        assert_eq!(loaded.report.result, SaveDataLoadResult::Ok);
        assert_eq!(
            loaded.report.normal.selected_copy,
            Some(SaveCopyId::Primary)
        );
        assert_eq!(loaded.report.boxes.selected_copy, Some(SaveCopyId::Primary));
        assert_eq!(loaded.body.as_ref().expect("corpo")[0], 0x11);
        assert_eq!(loaded.page_checksums.as_ref().expect("checksums").len(), 2);
    }

    #[test]
    fn selects_stale_normal_when_valid_block_global_counters_diverge() {
        let map = test_map();
        let primary = make_copy(&map, [(4, 2, 0x11), (4, 2, 0x22)]);
        let backup = make_copy(&map, [(5, 3, 0x33), (6, 4, 0x44)]);

        let loaded = load_save_copies(&primary, &backup, &map).expect("leitura");
        assert_eq!(loaded.report.result, SaveDataLoadResult::Corrupt);
        assert_eq!(
            loaded.report.normal.selected_copy,
            Some(SaveCopyId::Primary)
        );
        assert_eq!(loaded.report.boxes.selected_copy, Some(SaveCopyId::Backup));
        let body = loaded.body.expect("corpo recuperável");
        assert_eq!(body[0], 0x11);
        assert_eq!(body[map.blocks[1].offset as usize], 0x44);
    }

    #[test]
    fn handles_partial_copies_and_the_upstream_counter_wrap() {
        let map = test_map();
        let primary = make_copy(&map, [(u32::MAX, 9, 0x11), (u32::MAX, 9, 0x22)]);
        let backup = make_copy(&map, [(0, 0, 0x33), (0, 0, 0x44)]);

        let loaded = load_save_copies(&primary, &backup, &map).expect("leitura");
        assert_eq!(loaded.report.normal.selected_copy, Some(SaveCopyId::Backup));
        assert_eq!(loaded.report.boxes.selected_copy, Some(SaveCopyId::Backup));
        assert_eq!(loaded.report.result, SaveDataLoadResult::Ok);
    }

    #[test]
    fn rejects_a_pair_with_only_one_block_valid() {
        let map = test_map();
        let mut primary = make_copy(&map, [(7, 3, 0x11), (7, 3, 0x22)]);
        let mut backup = make_copy(&map, [(7, 3, 0x33), (7, 3, 0x44)]);
        let normal_start = map.blocks[0].offset as usize;
        primary[normal_start + 1] ^= 0x80;
        backup[normal_start + 1] ^= 0x80;

        let loaded = load_save_copies(&primary, &backup, &map).expect("inspeção");
        assert_eq!(loaded.report.result, SaveDataLoadResult::Error);
        assert!(loaded.body.is_none());
    }

    #[test]
    fn distinguishes_empty_save_and_rejects_short_raw_image() {
        let map = test_map();
        let layout = save_data_layout();
        let capacity = layout.constants.sector_size * layout.constants.page_max;
        let empty = vec![0_u8; capacity];

        let loaded = load_save_copies(&empty, &empty, &map).expect("inspeção");
        assert_eq!(loaded.report.result, SaveDataLoadResult::Empty);
        assert!(loaded.body.is_none());

        let required = (layout.constants.backup_sector_start + layout.constants.page_max)
            * layout.constants.sector_size;
        assert!(matches!(
            load_save_image(&vec![0_u8; required - 1], &map),
            Err(SaveDataFileError::RawImageTooShort { .. })
        ));
    }

    #[test]
    fn page_access_uses_table_id_and_refreshes_its_checksum() {
        let map = test_map();
        let primary = make_copy(&map, [(7, 3, 0x11), (7, 3, 0x22)]);
        let backup = make_copy(&map, [(7, 3, 0x33), (7, 3, 0x44)]);
        let mut loaded = load_save_copies(&primary, &backup, &map).expect("leitura");
        let expected_len = map.pages[0].size as usize;

        let modified_len = loaded
            .with_page_mut(0, |page| {
                assert_eq!(page.len(), expected_len);
                page[0] = 0xA5;
                page.len()
            })
            .expect("página 0 disponível");

        assert_eq!(modified_len, expected_len);
        let body = loaded.body.as_ref().expect("corpo reconstruído");
        let page = &body[..expected_len];
        assert_eq!(page[0], 0xA5);
        let checksum = crc16_ccitt(page);
        assert_eq!(
            loaded.page_checksums.as_ref().expect("checksums")[0],
            checksum
        );
        assert_eq!(loaded.pages[0].checksum, checksum);
        assert!(loaded.with_page_mut(99, |_| ()).is_none());
    }

    #[test]
    fn reads_primary_and_backup_from_their_upstream_sector_offsets() {
        let map = test_map();
        let layout = save_data_layout();
        let sector_size = layout.constants.sector_size;
        let page_max = layout.constants.page_max;
        let copy_size = sector_size * page_max;
        let primary = make_copy(&map, [(9, 4, 0x51), (9, 4, 0x52)]);
        let backup = make_copy(&map, [(8, 3, 0x61), (8, 3, 0x62)]);
        let required = (layout.constants.backup_sector_start + page_max) * sector_size;
        let mut raw = vec![0_u8; required];
        let primary_start = layout.constants.primary_sector_start * sector_size;
        let backup_start = layout.constants.backup_sector_start * sector_size;
        raw[primary_start..primary_start + copy_size].copy_from_slice(&primary);
        raw[backup_start..backup_start + copy_size].copy_from_slice(&backup);

        let loaded = load_save_image(&raw, &map).expect("imagem bruta");
        assert_eq!(loaded.report.result, SaveDataLoadResult::Ok);
        assert_eq!(
            loaded.report.normal.selected_copy,
            Some(SaveCopyId::Primary)
        );
        assert_eq!(loaded.body.expect("corpo")[0], 0x51);
    }
}
