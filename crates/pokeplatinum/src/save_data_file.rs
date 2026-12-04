//! Leitura e seleção das cópias Normal/Boxes do arquivo de save de Platinum.
//!
//! O formato é derivado da revisão autorizada de pret/pokeplatinum documentada
//! em docs/UPSTREAM_ATTRIBUTION.md. O módulo não acessa arquivos do usuário:
//! recebe bytes já lidos e usa somente os contratos SaveData medidos pelo crate.

use std::cmp::Ordering;
use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::{
    ExtraSaveMirrorKeyState, SaveBlockFooter, SaveBlockFooterError, SaveDataBlockRegion,
    SaveDataPageMap, crc16_ccitt, read_u32_le, save_data_layout,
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

/// Campos do footer usado pelos arquivos SaveData extras de Platinum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveCheckFooter {
    /// Assinatura de setor `SECTOR_SIGNATURE` do NitroSDK.
    pub signature: u32,
    /// Contador de gravações usado para comparar as cópias.
    pub save_counter: u32,
    /// Tamanho do payload, sem o footer.
    pub size: u32,
    /// ID da entrada em `gExtraSaveTable`.
    pub id: u16,
    /// CRC16 do payload seguido pelos 14 primeiros bytes do footer.
    pub checksum: u16,
}

/// Erros estruturais e de integridade de um SaveCheckFooter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveCheckFooterError {
    /// O layout C medido divergiu da representação Rust do footer.
    LayoutMismatch {
        /// Tamanho do footer medido pelo compilador C.
        c_size: usize,
        /// Alinhamento do footer medido pelo compilador C.
        c_alignment: usize,
        /// Tamanho do layout Rust.
        rust_size: usize,
        /// Alinhamento do layout Rust.
        rust_alignment: usize,
    },
    /// O payload mais o footer estão truncados.
    BufferTooShort {
        /// Bytes recebidos.
        actual: usize,
        /// Bytes mínimos necessários.
        required: usize,
    },
    /// O payload não cabe no campo size u32.
    PayloadTooLarge {
        /// Tamanho do payload recebido.
        actual: usize,
    },
    /// O campo size não corresponde ao tamanho real do payload.
    SizeMismatch {
        /// Tamanho declarado no footer.
        declared: u32,
        /// Tamanho calculado a partir da posição do footer.
        actual: u32,
    },
    /// A assinatura do footer não corresponde à assinatura upstream.
    SignatureMismatch {
        /// Assinatura encontrada.
        found: u32,
        /// Assinatura esperada.
        expected: u32,
    },
    /// O ID da entrada extra não corresponde ao esperado.
    IdMismatch {
        /// ID armazenado.
        found: u16,
        /// ID esperado.
        expected: u16,
    },
    /// Um campo ultrapassou os limites do footer medido.
    InvalidFieldOffset {
        /// Offset do campo.
        offset: usize,
        /// Largura do campo.
        width: usize,
        /// Tamanho medido do footer.
        footer_size: usize,
    },
    /// O CRC16 armazenado não corresponde ao payload e aos campos iniciais do footer.
    ChecksumMismatch {
        /// CRC16 armazenado.
        stored: u16,
        /// CRC16 recalculado.
        computed: u16,
    },
}

impl Display for SaveCheckFooterError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::LayoutMismatch {
                c_size,
                c_alignment,
                rust_size,
                rust_alignment,
            } => write!(
                formatter,
                "layout SaveCheckFooter incompatível: C {c_size}/{c_alignment}, Rust {rust_size}/{rust_alignment}"
            ),
            Self::BufferTooShort { actual, required } => write!(
                formatter,
                "SaveCheckFooter truncado: {actual} bytes disponíveis, {required} necessários"
            ),
            Self::PayloadTooLarge { actual } => write!(
                formatter,
                "payload SaveData extra excede u32: {actual} bytes"
            ),
            Self::SizeMismatch { declared, actual } => write!(
                formatter,
                "tamanho SaveCheckFooter divergente: declarado {declared}, recebido {actual}"
            ),
            Self::SignatureMismatch { found, expected } => write!(
                formatter,
                "assinatura SaveCheckFooter inválida: {found:#010x}, esperada {expected:#010x}"
            ),
            Self::IdMismatch { found, expected } => write!(
                formatter,
                "ID SaveData extra inválido: {found}, esperado {expected}"
            ),
            Self::InvalidFieldOffset {
                offset,
                width,
                footer_size,
            } => write!(
                formatter,
                "campo SaveCheckFooter fora dos limites: offset {offset}, largura {width}, footer {footer_size}"
            ),
            Self::ChecksumMismatch { stored, computed } => write!(
                formatter,
                "CRC16 SaveCheckFooter inválido: armazenado {stored:#06x}, calculado {computed:#06x}"
            ),
        }
    }
}

impl Error for SaveCheckFooterError {}

impl SaveCheckFooter {
    /// Valida um payload extra já concatenado com seu footer original.
    ///
    /// A fatia deve conter exatamente `payload_size + sizeof(SaveCheckFooter)`
    /// bytes. O checksum segue `SaveCheckFooter_Validate` de Platinum:
    /// CRC16 sobre o payload e os primeiros 14 bytes do footer, sem o campo
    /// checksum final. Nenhum arquivo é aberto ou alterado.
    pub fn parse(extra_save_bytes: &[u8], expected_id: u16) -> Result<Self, SaveCheckFooterError> {
        let layout = save_data_layout();
        let rust_layout = crate::SaveDataLayoutInfo::rust_struct_layouts().3;
        if layout.check_footer != rust_layout {
            return Err(SaveCheckFooterError::LayoutMismatch {
                c_size: layout.check_footer.size,
                c_alignment: layout.check_footer.alignment,
                rust_size: rust_layout.size,
                rust_alignment: rust_layout.alignment,
            });
        }

        let footer_size = layout.check_footer.size;
        if extra_save_bytes.len() < footer_size {
            return Err(SaveCheckFooterError::BufferTooShort {
                actual: extra_save_bytes.len(),
                required: footer_size,
            });
        }

        let footer_start = extra_save_bytes.len() - footer_size;
        let actual_size =
            u32::try_from(footer_start).map_err(|_| SaveCheckFooterError::PayloadTooLarge {
                actual: footer_start,
            })?;
        let footer = &extra_save_bytes[footer_start..];

        let signature = read_footer_u32(footer, layout.check_footer.signature_offset, footer_size)?;
        let save_counter =
            read_footer_u32(footer, layout.check_footer.save_counter_offset, footer_size)?;
        let declared_size = read_footer_u32(footer, layout.check_footer.size_offset, footer_size)?;
        let id = read_footer_u16(footer, layout.check_footer.id_offset, footer_size)?;
        let checksum = read_footer_u16(footer, layout.check_footer.checksum_offset, footer_size)?;

        if declared_size != actual_size {
            return Err(SaveCheckFooterError::SizeMismatch {
                declared: declared_size,
                actual: actual_size,
            });
        }
        if signature != layout.constants.sector_signature {
            return Err(SaveCheckFooterError::SignatureMismatch {
                found: signature,
                expected: layout.constants.sector_signature,
            });
        }
        if id != expected_id {
            return Err(SaveCheckFooterError::IdMismatch {
                found: id,
                expected: expected_id,
            });
        }

        let checksum_start = footer_start
            .checked_add(layout.check_footer.checksum_offset)
            .ok_or(SaveCheckFooterError::InvalidFieldOffset {
                offset: layout.check_footer.checksum_offset,
                width: 2,
                footer_size,
            })?;
        if checksum_start.checked_add(2) != Some(extra_save_bytes.len()) {
            return Err(SaveCheckFooterError::InvalidFieldOffset {
                offset: layout.check_footer.checksum_offset,
                width: 2,
                footer_size,
            });
        }
        let computed = crc16_ccitt(&extra_save_bytes[..checksum_start]);
        if checksum != computed {
            return Err(SaveCheckFooterError::ChecksumMismatch {
                stored: checksum,
                computed,
            });
        }

        Ok(Self {
            signature,
            save_counter,
            size: declared_size,
            id,
            checksum,
        })
    }

    /// Cria um buffer payload+footer usando o mesmo contrato de Platinum.
    ///
    /// A função é útil para testes e para a futura etapa de persistência; ela
    /// não escreve no arquivo bruto nem escolhe a cópia primária/backup.
    pub fn seal(
        payload: &[u8],
        save_counter: u32,
        id: u16,
    ) -> Result<Vec<u8>, SaveCheckFooterError> {
        let layout = save_data_layout();
        let rust_layout = crate::SaveDataLayoutInfo::rust_struct_layouts().3;
        if layout.check_footer != rust_layout {
            return Err(SaveCheckFooterError::LayoutMismatch {
                c_size: layout.check_footer.size,
                c_alignment: layout.check_footer.alignment,
                rust_size: rust_layout.size,
                rust_alignment: rust_layout.alignment,
            });
        }

        let payload_size =
            u32::try_from(payload.len()).map_err(|_| SaveCheckFooterError::PayloadTooLarge {
                actual: payload.len(),
            })?;
        let footer_size = layout.check_footer.size;
        let total_size = payload.len().checked_add(footer_size).ok_or(
            SaveCheckFooterError::PayloadTooLarge {
                actual: payload.len(),
            },
        )?;
        let mut bytes = vec![0_u8; total_size];
        bytes[..payload.len()].copy_from_slice(payload);
        let footer_start = payload.len();

        {
            let footer = &mut bytes[footer_start..];
            write_footer_u32(
                footer,
                layout.check_footer.signature_offset,
                layout.constants.sector_signature,
                footer_size,
            )?;
            write_footer_u32(
                footer,
                layout.check_footer.save_counter_offset,
                save_counter,
                footer_size,
            )?;
            write_footer_u32(
                footer,
                layout.check_footer.size_offset,
                payload_size,
                footer_size,
            )?;
            write_footer_u16(footer, layout.check_footer.id_offset, id, footer_size)?;
        }

        let checksum_start = footer_start
            .checked_add(layout.check_footer.checksum_offset)
            .ok_or(SaveCheckFooterError::InvalidFieldOffset {
                offset: layout.check_footer.checksum_offset,
                width: 2,
                footer_size,
            })?;
        if checksum_start.checked_add(2) != Some(bytes.len()) {
            return Err(SaveCheckFooterError::InvalidFieldOffset {
                offset: layout.check_footer.checksum_offset,
                width: 2,
                footer_size,
            });
        }
        let checksum = crc16_ccitt(&bytes[..checksum_start]);
        write_footer_u16(
            &mut bytes[footer_start..],
            layout.check_footer.checksum_offset,
            checksum,
            footer_size,
        )?;

        Ok(bytes)
    }
}

fn read_footer_u16(
    footer: &[u8],
    offset: usize,
    footer_size: usize,
) -> Result<u16, SaveCheckFooterError> {
    let end = offset
        .checked_add(2)
        .ok_or(SaveCheckFooterError::InvalidFieldOffset {
            offset,
            width: 2,
            footer_size,
        })?;
    let field = footer
        .get(offset..end)
        .ok_or(SaveCheckFooterError::InvalidFieldOffset {
            offset,
            width: 2,
            footer_size,
        })?;
    Ok(u16::from_le_bytes([field[0], field[1]]))
}

fn read_footer_u32(
    footer: &[u8],
    offset: usize,
    footer_size: usize,
) -> Result<u32, SaveCheckFooterError> {
    let end = offset
        .checked_add(4)
        .ok_or(SaveCheckFooterError::InvalidFieldOffset {
            offset,
            width: 4,
            footer_size,
        })?;
    let field = footer
        .get(offset..end)
        .ok_or(SaveCheckFooterError::InvalidFieldOffset {
            offset,
            width: 4,
            footer_size,
        })?;
    Ok(u32::from_le_bytes([field[0], field[1], field[2], field[3]]))
}

fn write_footer_u16(
    footer: &mut [u8],
    offset: usize,
    value: u16,
    footer_size: usize,
) -> Result<(), SaveCheckFooterError> {
    let end = offset
        .checked_add(2)
        .ok_or(SaveCheckFooterError::InvalidFieldOffset {
            offset,
            width: 2,
            footer_size,
        })?;
    let field = footer
        .get_mut(offset..end)
        .ok_or(SaveCheckFooterError::InvalidFieldOffset {
            offset,
            width: 2,
            footer_size,
        })?;
    field.copy_from_slice(&value.to_le_bytes());
    Ok(())
}

fn write_footer_u32(
    footer: &mut [u8],
    offset: usize,
    value: u32,
    footer_size: usize,
) -> Result<(), SaveCheckFooterError> {
    let end = offset
        .checked_add(4)
        .ok_or(SaveCheckFooterError::InvalidFieldOffset {
            offset,
            width: 4,
            footer_size,
        })?;
    let field = footer
        .get_mut(offset..end)
        .ok_or(SaveCheckFooterError::InvalidFieldOffset {
            offset,
            width: 4,
            footer_size,
        })?;
    field.copy_from_slice(&value.to_le_bytes());
    Ok(())
}

/// Resultado equivalente a `LOAD_RESULT_OK` ou `LOAD_RESULT_CORRUPT` de SaveDataExtra_Get.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveExtraLoadResult {
    /// Pelo menos uma cópia passou no SaveCheckFooter e foi selecionada.
    Ok,
    /// Nenhuma cópia passou na validação do footer.
    Corrupt,
}

/// Diagnóstico de uma cópia de um arquivo SaveData extra.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveExtraCopyDiagnostic {
    /// Cópia inspecionada.
    pub copy: SaveCopyId,
    /// Footer validado quando a cópia é íntegra.
    pub footer: Option<SaveCheckFooter>,
    /// Motivo da rejeição quando o footer é inválido.
    pub error: Option<SaveCheckFooterError>,
}

/// Seleção das cópias primária/backup de uma entrada de gExtraSaveTable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveExtraLoadReport {
    /// Resultado equivalente ao retorno do SaveDataExtra_Get.
    pub result: SaveExtraLoadResult,
    /// Cópia escolhida pela regra dos contadores de Platinum.
    pub selected_copy: Option<SaveCopyId>,
    /// Footer da cópia escolhida.
    pub footer: Option<SaveCheckFooter>,
    /// Diagnóstico de ambas as cópias, na ordem primária e backup.
    pub diagnostics: Vec<SaveExtraCopyDiagnostic>,
}

/// Payload extra escolhido, separado do footer persistido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReconstructedExtraSave {
    /// Relatório de integridade e seleção.
    pub report: SaveExtraLoadReport,
    /// Payload sem o footer, ausente quando ambas as cópias são inválidas.
    pub payload: Option<Vec<u8>>,
}

/// Relatório da seleção de uma entrada que usa SaveDataExtra_Mirror.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveExtraMirrorLoadReport {
    /// Resultado LOAD_RESULT_OK ou LOAD_RESULT_CORRUPT.
    pub result: SaveExtraLoadResult,
    /// Cópia escolhida por chave, ou None quando nenhuma corresponde.
    pub selected_copy: Option<SaveCopyId>,
    /// Indica se a seleção recuperou a versão anterior indicada por oldKey.
    pub is_old: bool,
    /// Chaves persistidas após aplicar as regras de recuperação originais.
    pub key_state: ExtraSaveMirrorKeyState,
    /// Chave lida do início do payload primário, somente quando o footer é válido.
    pub primary_key: Option<u32>,
    /// Chave lida do início do payload backup, somente quando o footer é válido.
    pub backup_key: Option<u32>,
    /// Diagnóstico da validação de ambas as cópias.
    pub diagnostics: Vec<SaveExtraCopyDiagnostic>,
}

/// Payload espelhado escolhido, incluindo seus quatro bytes iniciais de chave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReconstructedMirrorExtraSave {
    /// Resultado, decisão e estado pós-recuperação.
    pub report: SaveExtraMirrorLoadReport,
    /// Payload inteiro da cópia escolhida, ausente quando nenhuma corresponde.
    pub payload: Option<Vec<u8>>,
}

/// Resultado em memória de uma atualização de SaveDataExtra_SaveMirror.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedMirrorExtraSaveImage {
    /// Imagem completa com somente a cópia-alvo atualizada.
    pub image: Vec<u8>,
    /// Footer validado que será persistido junto com o payload.
    pub footer: SaveCheckFooter,
    /// Nova chave escrita nos primeiros quatro bytes do payload.
    pub new_key: u32,
    /// Novas chaves que o MiscSaveBlock deverá persistir.
    pub key_state: ExtraSaveMirrorKeyState,
    /// SaveDataExtra_SaveMirror escreve uma só cópia, determinada pelo keyFlag anterior.
    pub target_copy: SaveCopyId,
}

/// Erros de faixa ao localizar uma entrada extra na imagem bruta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveExtraFileError {
    /// A soma de payload e footer ou o cálculo de setor excedeu usize.
    CapacityOverflow,
    /// Uma das cópias fornecidas não contém o payload e o footer completos.
    CopyTooShort {
        /// Cópia que está incompleta.
        copy: SaveCopyId,
        /// Bytes fornecidos.
        actual: usize,
        /// Bytes mínimos necessários.
        required: usize,
    },
    /// A imagem não contém os bytes da entrada em ambos os offsets.
    RawImageTooShort {
        /// Comprimento total da imagem recebida.
        actual: usize,
        /// Comprimento mínimo necessário.
        required: usize,
    },
    /// O payload não cabe no campo size u32 do footer.
    PayloadTooLarge {
        /// Tamanho do payload recebido.
        actual: usize,
    },
    /// SaveDataExtra_Mirror só aceita IDs de 1 a 5; ID 0 é Hall of Fame.
    InvalidMirrorEntryId {
        /// ID recebido.
        actual: u16,
    },
    /// O payload espelhado precisa iniciar com um u32 de chave.
    MirrorPayloadTooShort {
        /// Tamanho recebido.
        actual: usize,
        /// Tamanho mínimo.
        required: usize,
    },
    /// O payload fornecido não corresponde ao tamanho da sizeFunc original.
    PayloadSizeMismatch {
        /// Tamanho do payload fornecido.
        actual: usize,
        /// Tamanho medido pela sizeFunc original.
        expected: usize,
    },
    /// O footer não pôde ser construído com o layout medido.
    Footer(SaveCheckFooterError),
}

impl Display for SaveExtraFileError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::CapacityOverflow => {
                formatter.write_str("offset/tamanho de SaveData extra excede usize")
            }
            Self::CopyTooShort {
                copy,
                actual,
                required,
            } => write!(
                formatter,
                "cópia extra {copy:?} contém {actual} bytes; são necessários {required}"
            ),
            Self::RawImageTooShort { actual, required } => write!(
                formatter,
                "imagem de save contém {actual} bytes; são necessários {required} para a entrada extra"
            ),
            Self::PayloadTooLarge { actual } => {
                write!(
                    formatter,
                    "payload SaveData extra excede u32: {actual} bytes"
                )
            }
            Self::PayloadSizeMismatch { actual, expected } => write!(
                formatter,
                "payload SaveData extra contém {actual} bytes; sizeFunc original exige {expected}"
            ),
            Self::InvalidMirrorEntryId { actual } => write!(
                formatter,
                "ID extra {actual} não é uma entrada espelhada válida (1..=5)"
            ),
            Self::MirrorPayloadTooShort { actual, required } => write!(
                formatter,
                "payload espelhado contém {actual} bytes; são necessários ao menos {required}"
            ),
            Self::Footer(error) => Display::fmt(error, formatter),
        }
    }
}

impl Error for SaveExtraFileError {}

/// Seleciona as cópias de uma entrada extra já isoladas pelo setor de origem.
///
/// A API recebe os buffers primário e backup começando no offset da entrada
/// `(SECTOR_START + gExtraSaveTable[id].blockID) * SAVE_SECTOR_SIZE`.
/// `payload_size` deve vir da `sizeFunc` original da entrada, não de um
/// tamanho estimado. A comparação de contadores segue SaveDataExtra_Get:
/// em empate ou quando o contador primário é mais recente, vence a primária.
pub fn load_save_extra_copies(
    primary_copy: &[u8],
    backup_copy: &[u8],
    payload_size: usize,
    expected_id: u16,
) -> Result<ReconstructedExtraSave, SaveExtraFileError> {
    let footer_size = save_data_layout().check_footer.size;
    let required = payload_size
        .checked_add(footer_size)
        .ok_or(SaveExtraFileError::CapacityOverflow)?;
    u32::try_from(payload_size).map_err(|_| SaveExtraFileError::PayloadTooLarge {
        actual: payload_size,
    })?;

    for (copy, bytes) in [
        (SaveCopyId::Primary, primary_copy),
        (SaveCopyId::Backup, backup_copy),
    ] {
        if bytes.len() < required {
            return Err(SaveExtraFileError::CopyTooShort {
                copy,
                actual: bytes.len(),
                required,
            });
        }
    }

    let primary_bytes = &primary_copy[..required];
    let backup_bytes = &backup_copy[..required];
    let primary = SaveCheckFooter::parse(primary_bytes, expected_id);
    let backup = SaveCheckFooter::parse(backup_bytes, expected_id);

    let primary_footer = primary.as_ref().ok().copied();
    let backup_footer = backup.as_ref().ok().copied();
    let diagnostics = vec![
        SaveExtraCopyDiagnostic {
            copy: SaveCopyId::Primary,
            footer: primary_footer,
            error: primary.err(),
        },
        SaveExtraCopyDiagnostic {
            copy: SaveCopyId::Backup,
            footer: backup_footer,
            error: backup.err(),
        },
    ];

    let selected_copy = match (primary_footer, backup_footer) {
        (Some(_), None) => Some(SaveCopyId::Primary),
        (None, Some(_)) => Some(SaveCopyId::Backup),
        (Some(primary_footer), Some(backup_footer)) => Some(
            match compare_counters(primary_footer.save_counter, backup_footer.save_counter) {
                Ordering::Less => SaveCopyId::Backup,
                Ordering::Equal | Ordering::Greater => SaveCopyId::Primary,
            },
        ),
        (None, None) => None,
    };

    let (result, footer, payload) = match selected_copy {
        Some(SaveCopyId::Primary) => (
            SaveExtraLoadResult::Ok,
            primary_footer,
            Some(primary_bytes[..payload_size].to_vec()),
        ),
        Some(SaveCopyId::Backup) => (
            SaveExtraLoadResult::Ok,
            backup_footer,
            Some(backup_bytes[..payload_size].to_vec()),
        ),
        None => (SaveExtraLoadResult::Corrupt, None, None),
    };

    Ok(ReconstructedExtraSave {
        report: SaveExtraLoadReport {
            result,
            selected_copy,
            footer,
            diagnostics,
        },
        payload,
    })
}

/// Localiza e seleciona uma entrada extra dentro de uma imagem .sav bruta.
///
/// `block_id` é o valor de `gExtraSaveTable[id].blockID` (não o ID da
/// entrada); `payload_size` deve vir da função `sizeFunc` original.
pub fn load_save_extra_image(
    raw_image: &[u8],
    block_id: u32,
    payload_size: usize,
    expected_id: u16,
) -> Result<ReconstructedExtraSave, SaveExtraFileError> {
    let layout = save_data_layout();
    let sector_size = layout.constants.sector_size;
    let entry_size = payload_size
        .checked_add(layout.check_footer.size)
        .ok_or(SaveExtraFileError::CapacityOverflow)?;
    u32::try_from(payload_size).map_err(|_| SaveExtraFileError::PayloadTooLarge {
        actual: payload_size,
    })?;

    let primary_sector = layout
        .constants
        .primary_sector_start
        .checked_add(block_id as usize)
        .ok_or(SaveExtraFileError::CapacityOverflow)?;
    let backup_sector = layout
        .constants
        .backup_sector_start
        .checked_add(block_id as usize)
        .ok_or(SaveExtraFileError::CapacityOverflow)?;
    let primary_start = primary_sector
        .checked_mul(sector_size)
        .ok_or(SaveExtraFileError::CapacityOverflow)?;
    let backup_start = backup_sector
        .checked_mul(sector_size)
        .ok_or(SaveExtraFileError::CapacityOverflow)?;
    let primary_end = primary_start
        .checked_add(entry_size)
        .ok_or(SaveExtraFileError::CapacityOverflow)?;
    let backup_end = backup_start
        .checked_add(entry_size)
        .ok_or(SaveExtraFileError::CapacityOverflow)?;
    let required = primary_end.max(backup_end);

    if raw_image.len() < required {
        return Err(SaveExtraFileError::RawImageTooShort {
            actual: raw_image.len(),
            required,
        });
    }

    load_save_extra_copies(
        &raw_image[primary_start..primary_end],
        &raw_image[backup_start..backup_end],
        payload_size,
        expected_id,
    )
}

/// Seleciona uma cópia segundo o protocolo de chaves de SaveDataExtra_Mirror.
///
/// Diferente de SaveDataExtra_Get, este caminho não compara saveCounter.
/// Ele compara o u32 que inicia cada payload com currKey/oldKey e considera
/// keyFlag para identificar a cópia ativa. IDs aceitos são 1..=5.
pub fn load_save_extra_mirror_copies(
    primary_copy: &[u8],
    backup_copy: &[u8],
    payload_size: usize,
    expected_id: u16,
    key_state: ExtraSaveMirrorKeyState,
) -> Result<ReconstructedMirrorExtraSave, SaveExtraFileError> {
    if !(1..=5).contains(&expected_id) {
        return Err(SaveExtraFileError::InvalidMirrorEntryId {
            actual: expected_id,
        });
    }
    if payload_size < 4 {
        return Err(SaveExtraFileError::MirrorPayloadTooShort {
            actual: payload_size,
            required: 4,
        });
    }
    u32::try_from(payload_size).map_err(|_| SaveExtraFileError::PayloadTooLarge {
        actual: payload_size,
    })?;

    let footer_size = save_data_layout().check_footer.size;
    let required = payload_size
        .checked_add(footer_size)
        .ok_or(SaveExtraFileError::CapacityOverflow)?;
    for (copy, bytes) in [
        (SaveCopyId::Primary, primary_copy),
        (SaveCopyId::Backup, backup_copy),
    ] {
        if bytes.len() < required {
            return Err(SaveExtraFileError::CopyTooShort {
                copy,
                actual: bytes.len(),
                required,
            });
        }
    }

    let primary_bytes = &primary_copy[..required];
    let backup_bytes = &backup_copy[..required];
    let primary_result = SaveCheckFooter::parse(primary_bytes, expected_id);
    let backup_result = SaveCheckFooter::parse(backup_bytes, expected_id);
    let primary_footer = primary_result.as_ref().ok().copied();
    let backup_footer = backup_result.as_ref().ok().copied();
    let primary_key = primary_footer.and_then(|_| read_u32_le(primary_bytes, 0));
    let backup_key = backup_footer.and_then(|_| read_u32_le(backup_bytes, 0));
    let diagnostics = vec![
        SaveExtraCopyDiagnostic {
            copy: SaveCopyId::Primary,
            footer: primary_footer,
            error: primary_result.err(),
        },
        SaveExtraCopyDiagnostic {
            copy: SaveCopyId::Backup,
            footer: backup_footer,
            error: backup_result.err(),
        },
    ];

    let invalid_state = ExtraSaveMirrorKeyState {
        current_key: u32::MAX,
        old_key: u32::MAX,
        key_flag: 0,
    };
    let mut post_key_state = key_state;
    let mut selected_copy = None;
    let mut is_old = false;

    match (primary_key, backup_key) {
        (Some(primary_key), None) if key_state.current_key == primary_key => {
            selected_copy = Some(SaveCopyId::Primary);
            if key_state.key_flag == 1 {
                post_key_state = ExtraSaveMirrorKeyState {
                    current_key: key_state.old_key,
                    old_key: key_state.old_key,
                    key_flag: 0,
                };
                is_old = true;
            }
        }
        (None, Some(backup_key)) if key_state.current_key == backup_key => {
            selected_copy = Some(SaveCopyId::Backup);
            if key_state.key_flag == 0 {
                post_key_state = ExtraSaveMirrorKeyState {
                    current_key: key_state.old_key,
                    old_key: key_state.old_key,
                    key_flag: 1,
                };
                is_old = true;
            }
        }
        (Some(primary_key), Some(backup_key)) => {
            if key_state.key_flag == 0 {
                if key_state.current_key == primary_key {
                    selected_copy = Some(SaveCopyId::Primary);
                } else if key_state.old_key == backup_key {
                    selected_copy = Some(SaveCopyId::Backup);
                    post_key_state = ExtraSaveMirrorKeyState {
                        current_key: key_state.old_key,
                        old_key: key_state.old_key,
                        key_flag: key_state.key_flag ^ 1,
                    };
                    is_old = true;
                }
            } else if key_state.current_key == backup_key {
                selected_copy = Some(SaveCopyId::Backup);
            } else if key_state.old_key == primary_key {
                selected_copy = Some(SaveCopyId::Primary);
                post_key_state = ExtraSaveMirrorKeyState {
                    current_key: key_state.old_key,
                    old_key: key_state.old_key,
                    key_flag: key_state.key_flag ^ 1,
                };
                is_old = true;
            }
        }
        (None, None) | (Some(_), None) | (None, Some(_)) => {}
    }

    let (result, payload) = match selected_copy {
        Some(SaveCopyId::Primary) => (
            SaveExtraLoadResult::Ok,
            Some(primary_bytes[..payload_size].to_vec()),
        ),
        Some(SaveCopyId::Backup) => (
            SaveExtraLoadResult::Ok,
            Some(backup_bytes[..payload_size].to_vec()),
        ),
        None => {
            post_key_state = invalid_state;
            (SaveExtraLoadResult::Corrupt, None)
        }
    };

    Ok(ReconstructedMirrorExtraSave {
        report: SaveExtraMirrorLoadReport {
            result,
            selected_copy,
            is_old,
            key_state: post_key_state,
            primary_key,
            backup_key,
            diagnostics,
        },
        payload,
    })
}

/// Lê uma entrada espelhada dos setores calculados a partir de gExtraSaveTable.
pub fn load_save_extra_mirror_image(
    raw_image: &[u8],
    block_id: u32,
    payload_size: usize,
    expected_id: u16,
    key_state: ExtraSaveMirrorKeyState,
) -> Result<ReconstructedMirrorExtraSave, SaveExtraFileError> {
    if !(1..=5).contains(&expected_id) {
        return Err(SaveExtraFileError::InvalidMirrorEntryId {
            actual: expected_id,
        });
    }
    if payload_size < 4 {
        return Err(SaveExtraFileError::MirrorPayloadTooShort {
            actual: payload_size,
            required: 4,
        });
    }
    let layout = save_data_layout();
    let entry_size = payload_size
        .checked_add(layout.check_footer.size)
        .ok_or(SaveExtraFileError::CapacityOverflow)?;
    let block_index =
        usize::try_from(block_id).map_err(|_| SaveExtraFileError::CapacityOverflow)?;
    let primary_sector = layout
        .constants
        .primary_sector_start
        .checked_add(block_index)
        .ok_or(SaveExtraFileError::CapacityOverflow)?;
    let backup_sector = layout
        .constants
        .backup_sector_start
        .checked_add(block_index)
        .ok_or(SaveExtraFileError::CapacityOverflow)?;
    let primary_start = primary_sector
        .checked_mul(layout.constants.sector_size)
        .ok_or(SaveExtraFileError::CapacityOverflow)?;
    let backup_start = backup_sector
        .checked_mul(layout.constants.sector_size)
        .ok_or(SaveExtraFileError::CapacityOverflow)?;
    let primary_end = primary_start
        .checked_add(entry_size)
        .ok_or(SaveExtraFileError::CapacityOverflow)?;
    let backup_end = backup_start
        .checked_add(entry_size)
        .ok_or(SaveExtraFileError::CapacityOverflow)?;
    let required = primary_end.max(backup_end);
    if raw_image.len() < required {
        return Err(SaveExtraFileError::RawImageTooShort {
            actual: raw_image.len(),
            required,
        });
    }

    load_save_extra_mirror_copies(
        &raw_image[primary_start..primary_end],
        &raw_image[backup_start..backup_end],
        payload_size,
        expected_id,
        key_state,
    )
}

/// Prepara SaveDataExtra_SaveMirror em memória, atualizando somente a cópia inativa.
///
/// O contrato original deriva a nova chave de ARNG_Next(currKey), grava essa
/// chave no início do payload, salva uma cópia e alterna keyFlag. O arquivo
/// original permanece intacto e o estado atualizado do MiscSaveBlock é
/// devolvido ao chamador para persistência coordenada.
pub fn stage_save_extra_mirror_image(
    raw_image: &[u8],
    block_id: u32,
    payload: &[u8],
    current_save_counter: u32,
    key_state: ExtraSaveMirrorKeyState,
    expected_id: u16,
) -> Result<StagedMirrorExtraSaveImage, SaveExtraFileError> {
    if !(1..=5).contains(&expected_id) {
        return Err(SaveExtraFileError::InvalidMirrorEntryId {
            actual: expected_id,
        });
    }
    if payload.len() < 4 {
        return Err(SaveExtraFileError::MirrorPayloadTooShort {
            actual: payload.len(),
            required: 4,
        });
    }
    u32::try_from(payload.len()).map_err(|_| SaveExtraFileError::PayloadTooLarge {
        actual: payload.len(),
    })?;

    let mut new_key = key_state.current_key;
    loop {
        new_key = new_key.wrapping_mul(1_812_433_253).wrapping_add(1);
        if new_key != u32::MAX {
            break;
        }
    }

    let mut next_payload = payload.to_vec();
    next_payload[..4].copy_from_slice(&new_key.to_le_bytes());
    let sealed = SaveCheckFooter::seal(
        &next_payload,
        current_save_counter.wrapping_add(1),
        expected_id,
    )
    .map_err(SaveExtraFileError::Footer)?;
    let footer =
        SaveCheckFooter::parse(&sealed, expected_id).map_err(SaveExtraFileError::Footer)?;

    let layout = save_data_layout();
    let block_index =
        usize::try_from(block_id).map_err(|_| SaveExtraFileError::CapacityOverflow)?;
    let entry_size = sealed.len();
    let target_copy = if key_state.key_flag == 1 {
        SaveCopyId::Primary
    } else {
        SaveCopyId::Backup
    };
    let target_sector = match target_copy {
        SaveCopyId::Primary => layout.constants.primary_sector_start,
        SaveCopyId::Backup => layout.constants.backup_sector_start,
    }
    .checked_add(block_index)
    .ok_or(SaveExtraFileError::CapacityOverflow)?;
    let target_start = target_sector
        .checked_mul(layout.constants.sector_size)
        .ok_or(SaveExtraFileError::CapacityOverflow)?;
    let target_end = target_start
        .checked_add(entry_size)
        .ok_or(SaveExtraFileError::CapacityOverflow)?;

    if raw_image.len() < target_end {
        return Err(SaveExtraFileError::RawImageTooShort {
            actual: raw_image.len(),
            required: target_end,
        });
    }

    let key_state = ExtraSaveMirrorKeyState {
        current_key: new_key,
        old_key: key_state.current_key,
        key_flag: key_state.key_flag ^ 1,
    };
    let mut image = raw_image.to_vec();
    image[target_start..target_end].copy_from_slice(&sealed);

    Ok(StagedMirrorExtraSaveImage {
        image,
        footer,
        new_key,
        key_state,
        target_copy,
    })
}

/// Resultado em memória da preparação de uma gravação SaveData extra.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedExtraSaveImage {
    /// Imagem completa com as duas cópias do extra atualizadas.
    ///
    /// Este buffer ainda não foi persistido. A camada de arquivo deverá
    /// gravá-lo por substituição transacional, sem sobrescrever o original.
    pub image: Vec<u8>,
    /// Footer idêntico colocado nas duas cópias.
    pub footer: SaveCheckFooter,
    /// Ordem de escrita exigida por SaveDataExtra_Save: cópia antiga primeiro,
    /// cópia ativa por último.
    pub write_order: [SaveCopyId; 2],
}

/// Prepara uma gravação extra em memória, preservando a ordem de SaveDataExtra_Save.
///
/// block_id é o setor relativo de gExtraSaveTable, current_save_counter é
/// SaveData.sectorCounter, e active_copy corresponde a sectorSwitch. O
/// contador gravado é o próximo contador u32 com wrap natural. O footer é
/// gerado uma única vez e os mesmos bytes são aplicados à cópia antiga e à
/// ativa. A função não grava disco nem altera a imagem recebida.
pub fn stage_save_extra_image(
    raw_image: &[u8],
    block_id: u32,
    payload: &[u8],
    current_save_counter: u32,
    active_copy: SaveCopyId,
    expected_id: u16,
) -> Result<StagedExtraSaveImage, SaveExtraFileError> {
    let layout = save_data_layout();
    let footer_size = layout.check_footer.size;
    let entry_size = payload
        .len()
        .checked_add(footer_size)
        .ok_or(SaveExtraFileError::CapacityOverflow)?;
    let block_index =
        usize::try_from(block_id).map_err(|_| SaveExtraFileError::CapacityOverflow)?;
    let primary_sector = layout
        .constants
        .primary_sector_start
        .checked_add(block_index)
        .ok_or(SaveExtraFileError::CapacityOverflow)?;
    let backup_sector = layout
        .constants
        .backup_sector_start
        .checked_add(block_index)
        .ok_or(SaveExtraFileError::CapacityOverflow)?;
    let primary_start = primary_sector
        .checked_mul(layout.constants.sector_size)
        .ok_or(SaveExtraFileError::CapacityOverflow)?;
    let backup_start = backup_sector
        .checked_mul(layout.constants.sector_size)
        .ok_or(SaveExtraFileError::CapacityOverflow)?;
    let primary_end = primary_start
        .checked_add(entry_size)
        .ok_or(SaveExtraFileError::CapacityOverflow)?;
    let backup_end = backup_start
        .checked_add(entry_size)
        .ok_or(SaveExtraFileError::CapacityOverflow)?;
    let required = primary_end.max(backup_end);

    if raw_image.len() < required {
        return Err(SaveExtraFileError::RawImageTooShort {
            actual: raw_image.len(),
            required,
        });
    }

    let sealed = SaveCheckFooter::seal(payload, current_save_counter.wrapping_add(1), expected_id)
        .map_err(SaveExtraFileError::Footer)?;
    let footer =
        SaveCheckFooter::parse(&sealed, expected_id).map_err(SaveExtraFileError::Footer)?;
    let mut image = raw_image.to_vec();
    image[primary_start..primary_end].copy_from_slice(&sealed);
    image[backup_start..backup_end].copy_from_slice(&sealed);
    let write_order = match active_copy {
        SaveCopyId::Primary => [SaveCopyId::Backup, SaveCopyId::Primary],
        SaveCopyId::Backup => [SaveCopyId::Primary, SaveCopyId::Backup],
    };

    Ok(StagedExtraSaveImage {
        image,
        footer,
        write_order,
    })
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
    /// O corpo recebido não veio de um SaveData íntegro.
    SourceNotHealthy {
        /// Resultado do leitor original.
        result: SaveDataLoadResult,
    },
    /// A reconstrução não contém um corpo de SaveData.
    MissingBody,
    /// O ID solicitado não é Normal (0) nem Boxes (1).
    UnknownBlockId {
        /// ID solicitado.
        block_id: u8,
    },
    /// Uma cópia/fonte reconstruída não corresponde ao arquivo atual.
    SourceSnapshotMismatch,
    /// O bloco reconstruído não contém a região esperada do footer.
    FooterFieldOutOfBounds {
        /// Offset dentro do footer.
        offset: usize,
        /// Largura em bytes do campo.
        width: usize,
    },
    /// Falha ao validar o footer já serializado.
    Footer(SaveBlockFooterError),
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
            Self::SourceNotHealthy { result } => {
                write!(formatter, "SaveData de origem não está íntegro: {result:?}")
            }
            Self::MissingBody => formatter.write_str("corpo SaveData reconstruído ausente"),
            Self::UnknownBlockId { block_id } => {
                write!(formatter, "ID de bloco SaveData desconhecido: {block_id}")
            }
            Self::SourceSnapshotMismatch => formatter.write_str(
                "a reconstrução não corresponde mais às cópias selecionadas no arquivo atual",
            ),
            Self::FooterFieldOutOfBounds { offset, width } => write!(
                formatter,
                "campo de footer fora dos limites: offset {offset}, largura {width}"
            ),
            Self::Footer(error) => Display::fmt(error, formatter),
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

/// Resultado em memória de uma atualização incremental de Normal ou Boxes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedSaveDataBlockImage {
    /// Imagem completa com somente o bloco escolhido escrito na cópia inativa.
    pub image: Vec<u8>,
    /// Footer validado que será persistido junto com o bloco.
    pub footer: SaveBlockFooter,
    /// Bloco atualizado: 0 Normal ou 1 Boxes.
    pub block_id: u8,
    /// Cópia que continha a versão selecionada antes da atualização.
    pub source_copy: SaveCopyId,
    /// Cópia inativa que recebe a nova versão.
    pub target_copy: SaveCopyId,
}

/// Prepara uma gravação incremental de um bloco já existente do SaveData.
///
/// Reproduz a operação de SaveData_SaveBlock para um estado íntegro já carregado:
/// mantém o contador global, incrementa com wrap o contador do bloco escolhido,
/// grava somente esse bloco na cópia inativa e recalcula o footer/CRC16. O
/// restante da imagem, inclusive o outro bloco e os saves extras, permanece
/// byte a byte idêntico. A imagem de entrada nunca é modificada.
///
/// A função exige que `reconstructed` corresponda às cópias ainda presentes
/// em `raw_image`; um snapshot obsoleto é recusado para não sobrescrever
/// silenciosamente uma gravação mais recente. O salvamento inicial de dados
/// novos (fullSaveRequired) é um fluxo distinto e não é abrangido aqui.
pub fn stage_save_data_block_image(
    raw_image: &[u8],
    map: &SaveDataPageMap,
    reconstructed: &ReconstructedSaveData,
    block_id: u8,
) -> Result<StagedSaveDataBlockImage, SaveDataFileError> {
    if block_id > 1 {
        return Err(SaveDataFileError::UnknownBlockId { block_id });
    }

    let layout = save_data_layout();
    let capacity = layout
        .constants
        .sector_size
        .checked_mul(layout.constants.page_max)
        .ok_or(SaveDataFileError::CapacityOverflow)?;
    validate_map(map, capacity)?;

    if reconstructed.report.result != SaveDataLoadResult::Ok {
        return Err(SaveDataFileError::SourceNotHealthy {
            result: reconstructed.report.result,
        });
    }
    let body = reconstructed
        .body
        .as_ref()
        .ok_or(SaveDataFileError::MissingBody)?;

    // Releia o arquivo para garantir que o snapshot ainda aponta para as mesmas
    // cópias. Isso evita aplicar uma alteração sobre um save que mudou em disco.
    let current = load_save_image(raw_image, map)?;
    if current.report.result != SaveDataLoadResult::Ok {
        return Err(SaveDataFileError::SourceNotHealthy {
            result: current.report.result,
        });
    }
    if current.report.global_counter != reconstructed.report.global_counter
        || current.report.normal != reconstructed.report.normal
        || current.report.boxes != reconstructed.report.boxes
    {
        return Err(SaveDataFileError::SourceSnapshotMismatch);
    }

    if reconstructed.pages.len() != map.pages.len()
        || !reconstructed
            .pages
            .iter()
            .zip(&map.pages)
            .all(|(page, mapped)| {
                page.page_id == mapped.page_id
                    && page.size == mapped.size
                    && page.location == mapped.location
                    && page.block_id == mapped.block_id
            })
    {
        return Err(SaveDataFileError::SourceSnapshotMismatch);
    }

    let block = map
        .blocks
        .get(usize::from(block_id))
        .filter(|block| block.block_id == block_id)
        .ok_or(SaveDataFileError::UnknownBlockId { block_id })?;
    let decision = match block_id {
        0 => current.report.normal,
        1 => current.report.boxes,
        _ => unreachable!("block_id já foi limitado a Normal/Boxes"),
    };
    let source_copy = decision
        .selected_copy
        .ok_or(SaveDataFileError::SourceSnapshotMismatch)?;
    let current_footer = decision
        .footer
        .ok_or(SaveDataFileError::SourceSnapshotMismatch)?;
    let global_counter = current
        .report
        .global_counter
        .ok_or(SaveDataFileError::SourceSnapshotMismatch)?;
    if current_footer.save_counter != global_counter {
        return Err(SaveDataFileError::SourceSnapshotMismatch);
    }

    let block_start = usize::try_from(block.offset)
        .map_err(|_| SaveDataFileError::InvalidBlockRange { block_id })?;
    let block_size = usize::try_from(block.size)
        .map_err(|_| SaveDataFileError::InvalidBlockRange { block_id })?;
    let block_end = block_start
        .checked_add(block_size)
        .ok_or(SaveDataFileError::InvalidBlockRange { block_id })?;
    let mut block_bytes = body
        .get(block_start..block_end)
        .ok_or(SaveDataFileError::InvalidBlockRange { block_id })?
        .to_vec();

    // O footer original já foi validado pelo leitor sobre a imagem em disco.
    // Como o corpo pode ter sido modificado em memória, não valide seu CRC antigo.
    let footer_layout = layout.block_footer;
    if block_size < footer_layout.size {
        return Err(SaveDataFileError::FooterFieldOutOfBounds {
            offset: 0,
            width: footer_layout.size,
        });
    }
    let footer_start = block_size - footer_layout.size;
    let checksum = crc16_ccitt(&block_bytes[..footer_start]);
    let footer = &mut block_bytes[footer_start..];

    write_save_footer_field(
        footer,
        footer_layout.save_counter_offset,
        &global_counter.to_le_bytes(),
    )?;
    let next_block_counter = current_footer.block_counter.wrapping_add(1);
    write_save_footer_field(
        footer,
        footer_layout.block_counter_offset,
        &next_block_counter.to_le_bytes(),
    )?;
    write_save_footer_field(footer, footer_layout.size_offset, &block.size.to_le_bytes())?;
    write_save_footer_field(
        footer,
        footer_layout.signature_offset,
        &layout.constants.sector_signature.to_le_bytes(),
    )?;
    write_save_footer_field(footer, footer_layout.save_block_id_offset, &[block_id])?;
    write_save_footer_field(
        footer,
        footer_layout.checksum_offset,
        &checksum.to_le_bytes(),
    )?;

    let footer =
        SaveBlockFooter::parse(&block_bytes, block_id).map_err(SaveDataFileError::Footer)?;
    let target_copy = source_copy.other();

    let copy_base_sector = match target_copy {
        SaveCopyId::Primary => layout.constants.primary_sector_start,
        SaveCopyId::Backup => layout.constants.backup_sector_start,
    };
    let copy_base = copy_base_sector
        .checked_mul(layout.constants.sector_size)
        .ok_or(SaveDataFileError::CapacityOverflow)?;
    let target_start_usize = copy_base
        .checked_add(block_start)
        .ok_or(SaveDataFileError::CapacityOverflow)?;
    let target_end_usize = target_start_usize
        .checked_add(block_size)
        .ok_or(SaveDataFileError::CapacityOverflow)?;
    if target_end_usize > raw_image.len() {
        return Err(SaveDataFileError::RawImageTooShort {
            actual: raw_image.len(),
            required: target_end_usize,
        });
    }

    let mut image = raw_image.to_vec();
    image[target_start_usize..target_end_usize].copy_from_slice(&block_bytes);

    // O candidato precisa ser aceito pela mesma rotina de leitura antes de
    // chegar à camada de arquivo. O bloco escrito deve ser o selecionado.
    let verified = load_save_image(&image, map)?;
    let verified_decision = match block_id {
        0 => verified.report.normal,
        1 => verified.report.boxes,
        _ => unreachable!("block_id já foi limitado a Normal/Boxes"),
    };
    if verified.report.result != SaveDataLoadResult::Ok
        || verified_decision.selected_copy != Some(target_copy)
        || verified_decision.footer != Some(footer)
    {
        return Err(SaveDataFileError::SourceSnapshotMismatch);
    }

    Ok(StagedSaveDataBlockImage {
        image,
        footer,
        block_id,
        source_copy,
        target_copy,
    })
}

/// Resultado de uma gravação completa de recuperação dos blocos Normal e Boxes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedFullSaveImage {
    /// Imagem completa com os dois blocos regravados em suas cópias inativas.
    pub image: Vec<u8>,
    /// Contador global comum gravado nos dois footers.
    pub global_counter: u32,
    /// Cópias selecionadas antes da recuperação, na ordem Normal/Boxes.
    pub source_copies: [SaveCopyId; 2],
    /// Cópias que recebem a geração reconciliada, na ordem Normal/Boxes.
    pub target_copies: [SaveCopyId; 2],
    /// Footers recalculados, na ordem Normal/Boxes.
    pub footers: [SaveBlockFooter; 2],
}

/// Prepara o caminho de gravação completa usado quando Platinum exige
/// fullSaveRequired para um save existente que ainda pode ser reconstruído.
///
/// Reproduz a parte de SaveDataState_Init/SaveDataState_Main que incrementa
/// o contador global e os dois contadores de bloco, grava Normal e Boxes nas
/// cópias opostas às selecionadas e recalcula ambos os footers. Aceita apenas
/// reconstruções Ok ou Corrupt que ainda tenham os dois blocos selecionados
/// e um corpo recuperável. O caso Empty de um jogo realmente novo exige as
/// initFunc originais de cada uma das 38 entradas e não é tratado por esta API.
///
/// A imagem candidata é relida com load_save_image; ela só é devolvida se
/// Normal e Boxes forem selecionados novamente com o mesmo novo contador global.
/// A origem nunca é modificada.
pub fn stage_full_save_recovery_image(
    raw_image: &[u8],
    map: &SaveDataPageMap,
    reconstructed: &ReconstructedSaveData,
) -> Result<StagedFullSaveImage, SaveDataFileError> {
    let layout = save_data_layout();
    let capacity = layout
        .constants
        .sector_size
        .checked_mul(layout.constants.page_max)
        .ok_or(SaveDataFileError::CapacityOverflow)?;
    validate_map(map, capacity)?;

    if !matches!(
        reconstructed.report.result,
        SaveDataLoadResult::Ok | SaveDataLoadResult::Corrupt
    ) {
        return Err(SaveDataFileError::SourceNotHealthy {
            result: reconstructed.report.result,
        });
    }
    let body = reconstructed
        .body
        .as_ref()
        .ok_or(SaveDataFileError::MissingBody)?;

    // Confirma que o diagnóstico e as cópias selecionadas ainda pertencem
    // exatamente à imagem recebida para staging.
    let current = load_save_image(raw_image, map)?;
    if current.report.result != reconstructed.report.result
        || current.report.global_counter != reconstructed.report.global_counter
        || current.report.normal != reconstructed.report.normal
        || current.report.boxes != reconstructed.report.boxes
    {
        return Err(SaveDataFileError::SourceSnapshotMismatch);
    }
    if reconstructed.pages.len() != map.pages.len()
        || !reconstructed
            .pages
            .iter()
            .zip(&map.pages)
            .all(|(page, mapped)| {
                page.page_id == mapped.page_id
                    && page.size == mapped.size
                    && page.location == mapped.location
                    && page.block_id == mapped.block_id
            })
    {
        return Err(SaveDataFileError::SourceSnapshotMismatch);
    }

    let previous_global_counter = current
        .report
        .global_counter
        .ok_or(SaveDataFileError::SourceSnapshotMismatch)?;
    let global_counter = previous_global_counter.wrapping_add(1);
    let mut image = raw_image.to_vec();
    let mut source_copies = [SaveCopyId::Primary; 2];
    let mut target_copies = [SaveCopyId::Backup; 2];
    let mut footers = [
        SaveBlockFooter {
            save_counter: 0,
            block_counter: 0,
            size: 0,
            signature: 0,
            save_block_id: 0,
            checksum: 0,
        };
        2
    ];
    let mut next_block_counters = [0_u32; 2];

    for block in &map.blocks {
        let block_id = block.block_id;
        let index = usize::from(block_id);
        let decision = match block_id {
            0 => current.report.normal,
            1 => current.report.boxes,
            _ => return Err(SaveDataFileError::UnknownBlockId { block_id }),
        };
        let source_copy = decision
            .selected_copy
            .ok_or(SaveDataFileError::SourceSnapshotMismatch)?;
        let previous_footer = decision
            .footer
            .ok_or(SaveDataFileError::SourceSnapshotMismatch)?;
        let next_block_counter = previous_footer.block_counter.wrapping_add(1);

        let block_start = usize::try_from(block.offset)
            .map_err(|_| SaveDataFileError::InvalidBlockRange { block_id })?;
        let block_size = usize::try_from(block.size)
            .map_err(|_| SaveDataFileError::InvalidBlockRange { block_id })?;
        let block_end = block_start
            .checked_add(block_size)
            .ok_or(SaveDataFileError::InvalidBlockRange { block_id })?;
        let mut block_bytes = body
            .get(block_start..block_end)
            .ok_or(SaveDataFileError::InvalidBlockRange { block_id })?
            .to_vec();

        let footer_layout = layout.block_footer;
        if block_size < footer_layout.size {
            return Err(SaveDataFileError::FooterFieldOutOfBounds {
                offset: 0,
                width: footer_layout.size,
            });
        }
        let footer_start = block_size - footer_layout.size;
        let checksum = crc16_ccitt(&block_bytes[..footer_start]);
        let footer = &mut block_bytes[footer_start..];

        write_save_footer_field(
            footer,
            footer_layout.save_counter_offset,
            &global_counter.to_le_bytes(),
        )?;
        write_save_footer_field(
            footer,
            footer_layout.block_counter_offset,
            &next_block_counter.to_le_bytes(),
        )?;
        write_save_footer_field(footer, footer_layout.size_offset, &block.size.to_le_bytes())?;
        write_save_footer_field(
            footer,
            footer_layout.signature_offset,
            &layout.constants.sector_signature.to_le_bytes(),
        )?;
        write_save_footer_field(footer, footer_layout.save_block_id_offset, &[block_id])?;
        write_save_footer_field(
            footer,
            footer_layout.checksum_offset,
            &checksum.to_le_bytes(),
        )?;

        let footer =
            SaveBlockFooter::parse(&block_bytes, block_id).map_err(SaveDataFileError::Footer)?;
        let target_copy = source_copy.other();
        let copy_base_sector = match target_copy {
            SaveCopyId::Primary => layout.constants.primary_sector_start,
            SaveCopyId::Backup => layout.constants.backup_sector_start,
        };
        let copy_base = copy_base_sector
            .checked_mul(layout.constants.sector_size)
            .ok_or(SaveDataFileError::CapacityOverflow)?;
        let target_start = copy_base
            .checked_add(block_start)
            .ok_or(SaveDataFileError::CapacityOverflow)?;
        let target_end = target_start
            .checked_add(block_size)
            .ok_or(SaveDataFileError::CapacityOverflow)?;
        if target_end > image.len() {
            return Err(SaveDataFileError::RawImageTooShort {
                actual: image.len(),
                required: target_end,
            });
        }
        image[target_start..target_end].copy_from_slice(&block_bytes);

        source_copies[index] = source_copy;
        target_copies[index] = target_copy;
        footers[index] = footer;
        next_block_counters[index] = next_block_counter;
    }

    // O leitor original deve escolher os dois blocos novos e confirmar
    // uma geração completa coerente antes da imagem chegar ao armazenamento.
    let verified = load_save_image(&image, map)?;
    if verified.report.result != SaveDataLoadResult::Ok
        || verified.report.global_counter != Some(global_counter)
    {
        return Err(SaveDataFileError::SourceSnapshotMismatch);
    }
    for block_id in 0..2 {
        let decision = if block_id == 0 {
            verified.report.normal
        } else {
            verified.report.boxes
        };
        if decision.selected_copy != Some(target_copies[block_id])
            || decision.footer != Some(footers[block_id])
            || decision.footer.map(|footer| footer.block_counter)
                != Some(next_block_counters[block_id])
        {
            return Err(SaveDataFileError::SourceSnapshotMismatch);
        }
    }

    let verified_body = verified
        .body
        .as_ref()
        .ok_or(SaveDataFileError::MissingBody)?;
    for page in &map.pages {
        let start = usize::try_from(page.location)
            .map_err(|_| SaveDataFileError::InvalidPageRange {
                page_id: page.page_id,
            })?;
        let size =
            usize::try_from(page.size).map_err(|_| SaveDataFileError::InvalidPageRange {
                page_id: page.page_id,
            })?;
        let end = start
            .checked_add(size)
            .ok_or(SaveDataFileError::InvalidPageRange {
                page_id: page.page_id,
            })?;
        if verified_body.get(start..end) != body.get(start..end) {
            return Err(SaveDataFileError::SourceSnapshotMismatch);
        }
    }

    Ok(StagedFullSaveImage {
        image,
        global_counter,
        source_copies,
        target_copies,
        footers,
    })
}

fn write_save_footer_field(
    footer: &mut [u8],
    offset: usize,
    value: &[u8],
) -> Result<(), SaveDataFileError> {
    let end = offset
        .checked_add(value.len())
        .ok_or(SaveDataFileError::FooterFieldOutOfBounds {
            offset,
            width: value.len(),
        })?;
    let field = footer
        .get_mut(offset..end)
        .ok_or(SaveDataFileError::FooterFieldOutOfBounds {
            offset,
            width: value.len(),
        })?;
    field.copy_from_slice(value);
    Ok(())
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
    fn stages_full_save_recovery_after_a_single_block_save_was_interrupted() {
        let map = test_map();
        let layout = save_data_layout();
        let sector_size = layout.constants.sector_size;
        let page_max = layout.constants.page_max;
        let copy_size = sector_size * page_max;
        let primary = make_copy(&map, [(12, 3, 0x11), (12, 3, 0x22)]);
        let backup = make_copy(&map, [(13, 4, 0x33), (12, 3, 0x44)]);
        let required = (layout.constants.backup_sector_start + page_max) * sector_size;
        let mut raw = vec![0_u8; required];
        let primary_start = layout.constants.primary_sector_start * sector_size;
        let backup_start = layout.constants.backup_sector_start * sector_size;
        raw[primary_start..primary_start + copy_size].copy_from_slice(&primary);
        raw[backup_start..backup_start + copy_size].copy_from_slice(&backup);

        let mut reconstructed = load_save_image(&raw, &map).expect("imagem parcialmente salva");
        assert_eq!(reconstructed.report.result, SaveDataLoadResult::Corrupt);
        assert_eq!(
            reconstructed.report.normal.selected_copy,
            Some(SaveCopyId::Primary),
            "a recuperação seleciona a cópia Normal anterior à operação interrompida"
        );
        assert_eq!(
            reconstructed.report.boxes.selected_copy,
            Some(SaveCopyId::Primary)
        );

        reconstructed
            .with_page_mut(0, |page| page[0] = 0xA5)
            .expect("alterar página Normal");
        reconstructed
            .with_page_mut(1, |page| page[0] = 0xB6)
            .expect("alterar página Boxes");

        let staged = stage_full_save_recovery_image(&raw, &map, &reconstructed)
            .expect("preparar recuperação fullSaveRequired");
        assert_eq!(staged.global_counter, 13);
        assert_eq!(staged.source_copies, [SaveCopyId::Primary; 2]);
        assert_eq!(staged.target_copies, [SaveCopyId::Backup; 2]);
        assert_eq!(staged.footers[0].save_counter, 13);
        assert_eq!(staged.footers[1].save_counter, 13);
        assert_eq!(staged.footers[0].block_counter, 4);
        assert_eq!(staged.footers[1].block_counter, 4);
        assert_ne!(staged.image, raw);
        assert_eq!(
            &raw[backup_start..backup_start + copy_size],
            backup.as_slice(),
            "a imagem de origem não pode ser modificada"
        );

        let verified = load_save_image(&staged.image, &map).expect("reler full save");
        assert_eq!(verified.report.result, SaveDataLoadResult::Ok);
        assert_eq!(verified.report.global_counter, Some(13));
        assert_eq!(verified.report.normal.selected_copy, Some(SaveCopyId::Backup));
        assert_eq!(verified.report.boxes.selected_copy, Some(SaveCopyId::Backup));
        let body = verified.body.expect("corpo após recuperação");
        assert_eq!(body[map.pages[0].location as usize], 0xA5);
        assert_eq!(body[map.pages[1].location as usize], 0xB6);
    }

    #[test]
    fn full_save_recovery_rejects_empty_images_without_a_reconstructed_body() {
        let map = test_map();
        let layout = save_data_layout();
        let capacity = layout.constants.sector_size * layout.constants.page_max;
        let empty_copy = vec![0_u8; capacity];
        let raw = {
            let backup_start =
                layout.constants.backup_sector_start * layout.constants.sector_size;
            let mut image = vec![0_u8; backup_start + capacity];
            image[..capacity].copy_from_slice(&empty_copy);
            image[backup_start..backup_start + capacity].copy_from_slice(&empty_copy);
            image
        };
        let reconstructed = load_save_image(&raw, &map).expect("inspecionar imagem vazia");

        assert_eq!(reconstructed.report.result, SaveDataLoadResult::Empty);
        assert!(matches!(
            stage_full_save_recovery_image(&raw, &map, &reconstructed),
            Err(SaveDataFileError::SourceNotHealthy {
                result: SaveDataLoadResult::Empty
            })
        ));
    }

    #[test]
    fn stages_one_modified_block_into_its_inactive_copy_and_reloads_it() {
        let map = test_map();
        let layout = save_data_layout();
        let sector_size = layout.constants.sector_size;
        let page_max = layout.constants.page_max;
        let copy_size = sector_size * page_max;
        let primary = make_copy(&map, [(7, 3, 0x11), (7, 3, 0x22)]);
        let backup = make_copy(&map, [(7, 3, 0x33), (7, 3, 0x44)]);
        let required = (layout.constants.backup_sector_start + page_max) * sector_size;
        let mut raw = vec![0_u8; required];
        let primary_start = layout.constants.primary_sector_start * sector_size;
        let backup_start = layout.constants.backup_sector_start * sector_size;
        raw[primary_start..primary_start + copy_size].copy_from_slice(&primary);
        raw[backup_start..backup_start + copy_size].copy_from_slice(&backup);

        let mut reconstructed = load_save_image(&raw, &map).expect("imagem inicial íntegra");
        reconstructed
            .with_page_mut(0, |page| page[0] = 0xA5)
            .expect("página SaveTable mutável");

        let staged =
            stage_save_data_block_image(&raw, &map, &reconstructed, 0).expect("stage Normal");
        assert_eq!(staged.block_id, 0);
        assert_eq!(staged.source_copy, SaveCopyId::Primary);
        assert_eq!(staged.target_copy, SaveCopyId::Backup);
        assert_eq!(staged.footer.save_counter, 7);
        assert_eq!(staged.footer.block_counter, 4);
        assert_eq!(
            raw[backup_start], 0x33,
            "a imagem de origem permanece intacta"
        );
        assert_ne!(staged.image, raw);

        let reloaded = load_save_image(&staged.image, &map).expect("reler imagem staged");
        assert_eq!(reloaded.report.result, SaveDataLoadResult::Ok);
        assert_eq!(
            reloaded.report.normal.selected_copy,
            Some(SaveCopyId::Backup)
        );
        assert_eq!(
            reloaded.report.boxes.selected_copy,
            Some(SaveCopyId::Primary)
        );
        assert_eq!(reloaded.body.as_ref().expect("corpo")[0], 0xA5);
    }

    #[test]
    fn staging_rejects_a_reconstruction_from_a_different_file_snapshot() {
        let map = test_map();
        let layout = save_data_layout();
        let sector_size = layout.constants.sector_size;
        let page_max = layout.constants.page_max;
        let copy_size = sector_size * page_max;
        let primary = make_copy(&map, [(7, 3, 0x11), (7, 3, 0x22)]);
        let backup = make_copy(&map, [(7, 3, 0x33), (7, 3, 0x44)]);
        let required = (layout.constants.backup_sector_start + page_max) * sector_size;
        let mut raw = vec![0_u8; required];
        let primary_start = layout.constants.primary_sector_start * sector_size;
        let backup_start = layout.constants.backup_sector_start * sector_size;
        raw[primary_start..primary_start + copy_size].copy_from_slice(&primary);
        raw[backup_start..backup_start + copy_size].copy_from_slice(&backup);

        let reconstructed = load_save_image(&raw, &map).expect("snapshot original");
        let mut changed_source = raw.clone();
        changed_source[primary_start] ^= 0x01;

        assert!(matches!(
            stage_save_data_block_image(&changed_source, &map, &reconstructed, 0),
            Err(SaveDataFileError::SourceNotHealthy { .. })
                | Err(SaveDataFileError::SourceSnapshotMismatch)
        ));
        assert_eq!(changed_source[primary_start], raw[primary_start] ^ 0x01);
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
    fn save_check_footer_round_trips_with_upstream_crc_coverage() {
        let payload = b"synthetic Platinum extra-save payload";
        let sealed = SaveCheckFooter::seal(payload, 0x1234_5678, 3).expect("footer sintético");
        let parsed = SaveCheckFooter::parse(&sealed, 3).expect("footer válido");

        assert_eq!(
            parsed.signature,
            save_data_layout().constants.sector_signature
        );
        assert_eq!(parsed.save_counter, 0x1234_5678);
        assert_eq!(parsed.size as usize, payload.len());
        assert_eq!(parsed.id, 3);
        assert_eq!(parsed.checksum, crc16_ccitt(&sealed[..sealed.len() - 2]));
        assert_eq!(&sealed[..payload.len()], payload);
    }

    #[test]
    fn save_check_footer_rejects_wrong_id_signature_size_and_checksum() {
        let payload = b"extra-save data";
        let sealed = SaveCheckFooter::seal(payload, 8, 2).expect("footer sintético");
        assert!(matches!(
            SaveCheckFooter::parse(&sealed, 4),
            Err(SaveCheckFooterError::IdMismatch {
                found: 2,
                expected: 4
            })
        ));

        let layout = save_data_layout();
        let mut bad_signature = sealed.clone();
        let signature_offset = payload.len() + layout.check_footer.signature_offset;
        bad_signature[signature_offset] ^= 0x01;
        assert!(matches!(
            SaveCheckFooter::parse(&bad_signature, 2),
            Err(SaveCheckFooterError::SignatureMismatch { .. })
        ));

        let mut bad_size = sealed.clone();
        let size_offset = payload.len() + layout.check_footer.size_offset;
        bad_size[size_offset..size_offset + 4].copy_from_slice(&99_u32.to_le_bytes());
        assert!(matches!(
            SaveCheckFooter::parse(&bad_size, 2),
            Err(SaveCheckFooterError::SizeMismatch { .. })
        ));

        let mut bad_checksum = sealed;
        bad_checksum[0] ^= 0x80;
        assert!(matches!(
            SaveCheckFooter::parse(&bad_checksum, 2),
            Err(SaveCheckFooterError::ChecksumMismatch { .. })
        ));
    }

    #[test]
    fn save_check_footer_rejects_truncated_buffers_and_supports_empty_payloads() {
        let empty = SaveCheckFooter::seal(&[], 0, 0).expect("footer vazio");
        let parsed = SaveCheckFooter::parse(&empty, 0).expect("footer vazio válido");
        assert_eq!(parsed.size, 0);
        assert!(matches!(
            SaveCheckFooter::parse(&empty[..empty.len() - 1], 0),
            Err(SaveCheckFooterError::BufferTooShort { .. })
        ));
    }

    #[test]
    fn extra_save_selects_the_newest_valid_footer_and_returns_payload_only() {
        let primary_payload = vec![0x11; 64];
        let backup_payload = vec![0x22; 64];
        let primary = SaveCheckFooter::seal(&primary_payload, 8, 1).expect("footer primário");
        let backup = SaveCheckFooter::seal(&backup_payload, 7, 1).expect("footer backup");

        let loaded = load_save_extra_copies(&primary, &backup, 64, 1).expect("ler extra");
        assert_eq!(loaded.report.result, SaveExtraLoadResult::Ok);
        assert_eq!(loaded.report.selected_copy, Some(SaveCopyId::Primary));
        assert_eq!(
            loaded.report.footer.map(|footer| footer.save_counter),
            Some(8)
        );
        assert_eq!(loaded.payload, Some(primary_payload));
        assert_eq!(loaded.report.diagnostics.len(), 2);
    }

    #[test]
    fn extra_save_uses_backup_if_primary_is_invalid_and_handles_counter_wrap() {
        let primary_payload = vec![0x31; 40];
        let backup_payload = vec![0x42; 40];
        let mut invalid_primary =
            SaveCheckFooter::seal(&primary_payload, 99, 2).expect("footer primário");
        invalid_primary[0] ^= 0x80;
        let valid_backup = SaveCheckFooter::seal(&backup_payload, 1, 2).expect("footer backup");

        let recovered =
            load_save_extra_copies(&invalid_primary, &valid_backup, 40, 2).expect("recuperação");
        assert_eq!(recovered.report.result, SaveExtraLoadResult::Ok);
        assert_eq!(recovered.report.selected_copy, Some(SaveCopyId::Backup));
        assert_eq!(
            recovered.payload.as_deref(),
            Some(backup_payload.as_slice())
        );

        let wrapped_primary =
            SaveCheckFooter::seal(&primary_payload, u32::MAX, 2).expect("footer wrap primário");
        let wrapped_backup =
            SaveCheckFooter::seal(&backup_payload, 0, 2).expect("footer wrap backup");
        let wrapped =
            load_save_extra_copies(&wrapped_primary, &wrapped_backup, 40, 2).expect("wrap");
        assert_eq!(wrapped.report.selected_copy, Some(SaveCopyId::Backup));
        assert_eq!(wrapped.payload.as_deref(), Some(backup_payload.as_slice()));
    }

    #[test]
    fn extra_save_reports_corrupt_when_both_copies_fail_validation() {
        let primary_payload = vec![0x51; 24];
        let backup_payload = vec![0x62; 24];
        let mut primary = SaveCheckFooter::seal(&primary_payload, 4, 5).expect("footer primário");
        let mut backup = SaveCheckFooter::seal(&backup_payload, 5, 5).expect("footer backup");
        primary[0] ^= 0x40;
        backup[1] ^= 0x20;

        let loaded = load_save_extra_copies(&primary, &backup, 24, 5).expect("inspecionar");
        assert_eq!(loaded.report.result, SaveExtraLoadResult::Corrupt);
        assert_eq!(loaded.report.selected_copy, None);
        assert!(loaded.payload.is_none());
        assert!(
            loaded
                .report
                .diagnostics
                .iter()
                .all(|item| item.error.is_some())
        );
    }

    #[test]
    fn extra_save_reads_from_upstream_sector_offsets_in_a_raw_image() {
        let payload_size = 48;
        let block_id = 35_u32;
        let extra_id = 1_u16;
        let primary_payload = vec![0xA1; payload_size];
        let backup_payload = vec![0xB2; payload_size];
        let primary =
            SaveCheckFooter::seal(&primary_payload, 11, extra_id).expect("footer primário");
        let backup = SaveCheckFooter::seal(&backup_payload, 10, extra_id).expect("footer backup");
        let layout = save_data_layout();
        let entry_size = payload_size + layout.check_footer.size;
        let block_index = usize::try_from(block_id).expect("offset do setor cabe em usize");
        let primary_start =
            (layout.constants.primary_sector_start + block_index) * layout.constants.sector_size;
        let backup_start =
            (layout.constants.backup_sector_start + block_index) * layout.constants.sector_size;
        let required = (primary_start + entry_size).max(backup_start + entry_size);
        let mut raw = vec![0_u8; required];
        raw[primary_start..primary_start + entry_size].copy_from_slice(&primary);
        raw[backup_start..backup_start + entry_size].copy_from_slice(&backup);

        let loaded =
            load_save_extra_image(&raw, block_id, payload_size, extra_id).expect("imagem bruta");
        assert_eq!(loaded.report.result, SaveExtraLoadResult::Ok);
        assert_eq!(loaded.report.selected_copy, Some(SaveCopyId::Primary));
        assert_eq!(loaded.payload, Some(primary_payload));
    }

    #[test]
    fn stages_extra_save_copies_with_upstream_counter_and_write_order() {
        let payload = vec![0xC7; 48];
        let block_id = 35_u32;
        let extra_id = 1_u16;
        let layout = save_data_layout();
        let entry_size = payload.len() + layout.check_footer.size;
        let block_index = usize::try_from(block_id).expect("índice de setor");
        let primary_start =
            (layout.constants.primary_sector_start + block_index) * layout.constants.sector_size;
        let backup_start =
            (layout.constants.backup_sector_start + block_index) * layout.constants.sector_size;
        let required = (primary_start + entry_size).max(backup_start + entry_size);
        let original = vec![0xEE; required];

        let staged = stage_save_extra_image(
            &original,
            block_id,
            &payload,
            41,
            SaveCopyId::Backup,
            extra_id,
        )
        .expect("estágio de gravação extra");

        assert_eq!(
            staged.write_order,
            [SaveCopyId::Primary, SaveCopyId::Backup]
        );
        assert_eq!(staged.footer.save_counter, 42);
        assert_eq!(staged.footer.id, extra_id);
        assert_eq!(original[primary_start], 0xEE);
        assert_eq!(original[backup_start], 0xEE);
        assert_eq!(
            &staged.image[primary_start..primary_start + payload.len()],
            payload.as_slice()
        );
        assert_eq!(
            &staged.image[backup_start..backup_start + payload.len()],
            payload.as_slice()
        );
        let primary = SaveCheckFooter::parse(
            &staged.image[primary_start..primary_start + entry_size],
            extra_id,
        )
        .expect("cópia primária após estágio");
        let backup = SaveCheckFooter::parse(
            &staged.image[backup_start..backup_start + entry_size],
            extra_id,
        )
        .expect("cópia backup após estágio");
        assert_eq!(primary, backup);
        assert_eq!(primary, staged.footer);
    }

    #[test]
    fn stages_active_primary_last_and_wraps_the_save_counter() {
        let payload = vec![0xD8; 16];
        let block_id = 32_u32;
        let extra_id = 0_u16;
        let layout = save_data_layout();
        let entry_size = payload.len() + layout.check_footer.size;
        let block_index = usize::try_from(block_id).expect("índice de setor");
        let primary_start =
            (layout.constants.primary_sector_start + block_index) * layout.constants.sector_size;
        let backup_start =
            (layout.constants.backup_sector_start + block_index) * layout.constants.sector_size;
        let required = (primary_start + entry_size).max(backup_start + entry_size);
        let original = vec![0xAB; required];

        let staged = stage_save_extra_image(
            &original,
            block_id,
            &payload,
            u32::MAX,
            SaveCopyId::Primary,
            extra_id,
        )
        .expect("estágio com wrap");
        assert_eq!(
            staged.write_order,
            [SaveCopyId::Backup, SaveCopyId::Primary]
        );
        assert_eq!(staged.footer.save_counter, 0);
    }

    #[test]
    fn staging_rejects_images_that_cannot_hold_both_extra_copies() {
        let payload = vec![0xF1; 24];
        assert!(matches!(
            stage_save_extra_image(&[], 32, &payload, 0, SaveCopyId::Primary, 0),
            Err(SaveExtraFileError::RawImageTooShort { .. })
        ));
    }

    fn mirror_copy(key: u32, payload_size: usize, extra_id: u16, counter: u32) -> Vec<u8> {
        let mut payload = vec![0x5A; payload_size];
        payload[..4].copy_from_slice(&key.to_le_bytes());
        SaveCheckFooter::seal(&payload, counter, extra_id).expect("footer espelhado")
    }

    fn initial_mirror_key_state(
        current_key: u32,
        old_key: u32,
        key_flag: u8,
    ) -> ExtraSaveMirrorKeyState {
        ExtraSaveMirrorKeyState {
            current_key,
            old_key,
            key_flag,
        }
    }

    #[test]
    fn mirror_load_recovers_primary_only_copy_when_backup_is_invalid() {
        let payload_size = 32;
        let primary = mirror_copy(0x1111_2222, payload_size, 2, 8);
        let backup = vec![0_u8; primary.len()];
        let keys = initial_mirror_key_state(0x1111_2222, 0x3333_4444, 1);

        let loaded = load_save_extra_mirror_copies(&primary, &backup, payload_size, 2, keys)
            .expect("seleção mirror primária");

        assert_eq!(loaded.report.result, SaveExtraLoadResult::Ok);
        assert_eq!(loaded.report.selected_copy, Some(SaveCopyId::Primary));
        assert!(loaded.report.is_old);
        assert_eq!(
            loaded.report.key_state,
            initial_mirror_key_state(0x3333_4444, 0x3333_4444, 0)
        );
        assert_eq!(
            loaded.payload.as_deref().map(|bytes| read_u32_le(bytes, 0)),
            Some(Some(0x1111_2222))
        );
    }

    #[test]
    fn mirror_load_recovers_backup_only_copy_when_primary_is_invalid() {
        let payload_size = 32;
        let primary = vec![0_u8; payload_size + save_data_layout().check_footer.size];
        let backup = mirror_copy(0xAAAA_BBBB, payload_size, 3, 4);
        let keys = initial_mirror_key_state(0xAAAA_BBBB, 0xCCCC_DDDD, 0);

        let loaded = load_save_extra_mirror_copies(&primary, &backup, payload_size, 3, keys)
            .expect("seleção mirror backup");

        assert_eq!(loaded.report.result, SaveExtraLoadResult::Ok);
        assert_eq!(loaded.report.selected_copy, Some(SaveCopyId::Backup));
        assert!(loaded.report.is_old);
        assert_eq!(
            loaded.report.key_state,
            initial_mirror_key_state(0xCCCC_DDDD, 0xCCCC_DDDD, 1)
        );
    }

    #[test]
    fn mirror_load_prefers_current_key_when_both_copies_are_valid() {
        let payload_size = 32;
        let primary = mirror_copy(0x0102_0304, payload_size, 1, 2);
        let backup = mirror_copy(0x0506_0708, payload_size, 1, 99);
        let keys = initial_mirror_key_state(0x0102_0304, 0x0506_0708, 0);

        let loaded = load_save_extra_mirror_copies(&primary, &backup, payload_size, 1, keys)
            .expect("seleção pela chave corrente");

        assert_eq!(loaded.report.selected_copy, Some(SaveCopyId::Primary));
        assert!(!loaded.report.is_old);
        assert_eq!(loaded.report.key_state, keys);
    }

    #[test]
    fn mirror_load_uses_old_key_on_backup_and_flips_the_key_flag() {
        let payload_size = 32;
        let primary = mirror_copy(0x1111_0000, payload_size, 4, 100);
        let backup = mirror_copy(0x2222_0000, payload_size, 4, 1);
        let keys = initial_mirror_key_state(0x3333_0000, 0x2222_0000, 0);

        let loaded = load_save_extra_mirror_copies(&primary, &backup, payload_size, 4, keys)
            .expect("recuperação da chave anterior no backup");

        assert_eq!(loaded.report.selected_copy, Some(SaveCopyId::Backup));
        assert!(loaded.report.is_old);
        assert_eq!(
            loaded.report.key_state,
            initial_mirror_key_state(0x2222_0000, 0x2222_0000, 1)
        );
    }

    #[test]
    fn mirror_load_uses_old_key_on_primary_when_key_flag_is_set() {
        let payload_size = 32;
        let primary = mirror_copy(0x4444_0000, payload_size, 5, 1);
        let backup = mirror_copy(0x5555_0000, payload_size, 5, 100);
        let keys = initial_mirror_key_state(0x6666_0000, 0x4444_0000, 1);

        let loaded = load_save_extra_mirror_copies(&primary, &backup, payload_size, 5, keys)
            .expect("recuperação da chave anterior na primária");

        assert_eq!(loaded.report.selected_copy, Some(SaveCopyId::Primary));
        assert!(loaded.report.is_old);
        assert_eq!(
            loaded.report.key_state,
            initial_mirror_key_state(0x4444_0000, 0x4444_0000, 0)
        );
    }

    #[test]
    fn mirror_load_rejects_unmatched_keys_and_resets_misc_key_state() {
        let payload_size = 32;
        let primary = mirror_copy(0x1111_1111, payload_size, 1, 10);
        let backup = mirror_copy(0x2222_2222, payload_size, 1, 11);
        let keys = initial_mirror_key_state(0x3333_3333, 0x4444_4444, 0);

        let loaded = load_save_extra_mirror_copies(&primary, &backup, payload_size, 1, keys)
            .expect("diagnóstico de chaves divergentes");

        assert_eq!(loaded.report.result, SaveExtraLoadResult::Corrupt);
        assert_eq!(loaded.report.selected_copy, None);
        assert!(!loaded.report.is_old);
        assert!(loaded.payload.is_none());
        assert_eq!(
            loaded.report.key_state,
            initial_mirror_key_state(u32::MAX, u32::MAX, 0)
        );
    }

    #[test]
    fn mirror_loader_rejects_hall_of_fame_and_payloads_without_a_key() {
        let keys = initial_mirror_key_state(1, 2, 0);
        assert!(matches!(
            load_save_extra_mirror_copies(&[], &[], 32, 0, keys),
            Err(SaveExtraFileError::InvalidMirrorEntryId { actual: 0 })
        ));
        assert!(matches!(
            load_save_extra_mirror_copies(&[], &[], 3, 1, keys),
            Err(SaveExtraFileError::MirrorPayloadTooShort {
                actual: 3,
                required: 4
            })
        ));
    }

    #[test]
    fn stages_mirror_save_with_arng_key_on_the_inactive_copy() {
        let payload_size = 48;
        let extra_id = 2;
        let block_id = 36_u32;
        let payload = vec![0x6B; payload_size];
        let key_state = initial_mirror_key_state(0x1234_5678, 0x8765_4321, 0);
        let layout = save_data_layout();
        let entry_size = payload_size + layout.check_footer.size;
        let block_index = usize::try_from(block_id).expect("setor extra");
        let primary_start =
            (layout.constants.primary_sector_start + block_index) * layout.constants.sector_size;
        let backup_start =
            (layout.constants.backup_sector_start + block_index) * layout.constants.sector_size;
        let required = (primary_start + entry_size).max(backup_start + entry_size);
        let original = vec![0xE7; required];

        let staged =
            stage_save_extra_mirror_image(&original, block_id, &payload, 19, key_state, extra_id)
                .expect("estágio mirror");
        let expected_key = 0x1234_5678_u32.wrapping_mul(1_812_433_253).wrapping_add(1);

        assert_eq!(staged.new_key, expected_key);
        assert_eq!(staged.target_copy, SaveCopyId::Backup);
        assert_eq!(
            staged.key_state,
            initial_mirror_key_state(expected_key, 0x1234_5678, 1)
        );
        assert_eq!(staged.footer.save_counter, 20);
        assert_eq!(staged.footer.id, extra_id);
        assert_eq!(original[backup_start], 0xE7);
        assert_eq!(
            read_u32_le(&staged.image[backup_start..backup_start + entry_size], 0),
            Some(expected_key)
        );
        assert_eq!(staged.image[primary_start], 0xE7);
        let parsed = SaveCheckFooter::parse(
            &staged.image[backup_start..backup_start + entry_size],
            extra_id,
        )
        .expect("footer válido");
        assert_eq!(parsed, staged.footer);
    }

    #[test]
    fn stages_mirror_save_to_primary_when_previous_key_flag_is_one() {
        let payload = vec![0x7C; 40];
        let key_state = initial_mirror_key_state(0x0BAD_F00D, 0xCAFE_BABE, 1);
        let layout = save_data_layout();
        let block_id = 38_u32;
        let entry_size = payload.len() + layout.check_footer.size;
        let block_index = usize::try_from(block_id).expect("setor extra");
        let primary_start =
            (layout.constants.primary_sector_start + block_index) * layout.constants.sector_size;
        let backup_start =
            (layout.constants.backup_sector_start + block_index) * layout.constants.sector_size;
        let required = (primary_start + entry_size).max(backup_start + entry_size);
        let original = vec![0xD4; required];

        let staged =
            stage_save_extra_mirror_image(&original, block_id, &payload, u32::MAX, key_state, 3)
                .expect("estágio mirror na primária");

        assert_eq!(staged.target_copy, SaveCopyId::Primary);
        assert_eq!(staged.footer.save_counter, 0);
        assert_eq!(staged.key_state.old_key, key_state.current_key);
        assert_eq!(staged.key_state.key_flag, 0);
        assert_eq!(staged.image[backup_start], 0xD4);
        assert_eq!(original[primary_start], 0xD4);
    }

    #[test]
    fn mirror_stage_rejects_invalid_ids_and_payloads_without_keys() {
        let key_state = initial_mirror_key_state(0, 0, 0);
        assert!(matches!(
            stage_save_extra_mirror_image(&[], 36, &[1, 2, 3], 0, key_state, 1),
            Err(SaveExtraFileError::MirrorPayloadTooShort { .. })
        ));
        assert!(matches!(
            stage_save_extra_mirror_image(&[], 36, &[1, 2, 3, 4], 0, key_state, 0),
            Err(SaveExtraFileError::InvalidMirrorEntryId { actual: 0 })
        ));
    }

    #[test]
    fn extra_save_rejects_short_buffers_and_overflowing_payloads() {
        assert!(matches!(
            load_save_extra_copies(&[], &[], 4, 0),
            Err(SaveExtraFileError::CopyTooShort { .. })
        ));
        assert!(matches!(
            load_save_extra_image(&[], 32, 4, 0),
            Err(SaveExtraFileError::RawImageTooShort { .. })
        ));
        assert!(matches!(
            load_save_extra_copies(&[], &[], usize::MAX, 0),
            Err(SaveExtraFileError::CapacityOverflow)
        ));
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
