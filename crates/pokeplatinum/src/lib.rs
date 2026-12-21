//! Unidades de jogo compiladas a partir de pret/pokeplatinum.
//! O C upstream permanece na cópia local ignorada pelo Git. Este crate fornece
//! fronteiras Rust seguras para as funções originais e para páginas PlayerSave.
//!
//! O re-export mantém as rotinas MI C da dependência de compatibilidade no
//! grafo de link quando unidades C originais do jogo referenciam seus símbolos.

/// Primitivas de memória NitroSDK usadas pelas unidades C upstream linkadas.
pub use arkeon_ds_sdk_compat as nitro_memory_services;

#[allow(unsafe_code)]
#[cfg(test)]
mod camera_abi_tests;

#[allow(unsafe_code)]
pub mod dwc_user_data;
pub mod machine_reset;
#[allow(unsafe_code)]
pub mod nitro_overlay;
#[cfg(test)]
mod nitro_overlay_tests;
#[allow(unsafe_code)]
pub mod nns_g3d_animation;
pub mod nns_g3d_global;
#[allow(unsafe_code)]
pub mod nns_g3d_animation;
pub mod nns_g3d_global;
#[cfg(test)]
#[allow(unsafe_code)]
mod nns_g2d_unpack_tests;
#[allow(unsafe_code)]
pub mod nns_g3d_model;
pub mod overlay_catalog;
#[allow(unsafe_code)]
pub mod pc_boxes_session;
pub mod pokedex_height;
#[cfg(test)]
mod rng_tests;
pub mod save_data_file;
#[allow(unsafe_code)]
pub mod save_data_init;
#[allow(unsafe_code)]
pub mod savedata_session;
#[cfg(test)]
#[allow(unsafe_code)]
mod savedata_session_tests;
pub mod size_contest;
#[cfg(test)]
#[allow(unsafe_code)]
mod string_tests;
pub mod system_abi;
pub mod vars_flags;

pub use save_data_file::{
    ReconstructedExtraSave, ReconstructedMirrorExtraSave, ReconstructedSaveData,
    SaveBlockCopyDiagnostic, SaveBlockDecision, SaveCheckFooter, SaveCheckFooterError, SaveCopyId,
    SaveDataFileError, SaveDataLoadReport, SaveDataLoadResult, SaveExtraCopyDiagnostic,
    SaveExtraFileError, SaveExtraLoadReport, SaveExtraLoadResult, SaveExtraMirrorLoadReport,
    SaveSectorComparison, StagedExtraSaveImage, StagedFullSaveImage, StagedMirrorExtraSaveImage,
    StagedSaveDataBlockImage, load_save_extra_copies, load_save_extra_image,
    load_save_extra_mirror_copies, load_save_extra_mirror_image, stage_full_save_recovery_image,
    stage_save_data_block_image, stage_save_extra_image, stage_save_extra_mirror_image,
};

/// ID original de `SAVE_TABLE_ENTRY_PLAYER` em `gSaveTable` de Platinum.
///
/// O valor vem da revisão de `pret/pokeplatinum` fixada em
/// `docs/UPSTREAM_ATTRIBUTION.md`; a entrada Player é o ID 1.
pub const SAVE_TABLE_ENTRY_PLAYER: u32 = 1;

include!(concat!(env!("OUT_DIR"), "/save_table_manifest.rs"));
include!(concat!(env!("OUT_DIR"), "/extra_save_table_manifest.rs"));

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::mem::{align_of, offset_of, size_of};

/// Os quatro bytes alinhados da união nome/valor packed do FSArchive.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C, align(4))]
pub struct FsArchiveNameWire {
    /// Bytes do nome do archive ou representação little-endian packed.
    pub bytes: [u8; 4],
}

impl FsArchiveNameWire {
    /// Retorna a visão numérica little-endian da união nome/pack.
    #[must_use]
    pub const fn packed(self) -> u32 {
        u32::from_le_bytes(self.bytes)
    }
}

/// Token de 32 bits usado no wire model do NitroSDK para campos que são
/// ponteiros ou callbacks no Nintendo DS. Nunca é convertido em ponteiro host.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct FsArchivePointerWire(u32);

impl FsArchivePointerWire {
    /// Cria um token guest sem afirmar que ele esteja mapeado.
    #[must_use]
    pub const fn new(value: u32) -> Self {
        Self(value)
    }

    /// Retorna os 32 bits armazenados no campo wire.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Par de tokens guest head/tail usado por OSThreadQueue.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct FsArchiveThreadQueueWire {
    /// Endereço guest do primeiro elemento.
    pub head: FsArchivePointerWire,
    /// Endereço guest do último elemento.
    pub tail: FsArchivePointerWire,
}

/// Links prev/next da lista de FSFile anexados a um archive.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct FsArchiveFileLinkWire {
    /// Endereço guest do arquivo anterior.
    pub prev: FsArchivePointerWire,
    /// Endereço guest do arquivo seguinte.
    pub next: FsArchivePointerWire,
}

/// Descrição wire da região FAT usada por um archive NitroFS.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct FsArchiveFatWire {
    /// Offset inicial no espaço de imagem do archive.
    pub top: u32,
    /// Offset final exclusivo no espaço de imagem do archive.
    pub bottom: u32,
}

/// Descrição wire da posição FNT usada por um archive NitroFS.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct FsArchiveFntWire {
    /// Endereço/offset guest do início da FNT.
    pub start: u32,
    /// Índice da entrada de diretório.
    pub index: u16,
    /// Identificador do diretório pai.
    pub parent: u16,
}

/// Layout wire original do Arkeon para FSArchive no perfil NitroSDK fixado.
///
/// O campo name preserva os quatro bytes da união nome/pack. Campos de
/// ponteiro e callbacks são tokens guest u32, nunca ponteiros nativos. A ordem
/// corresponde ao NitroSDK fixado por Pokémon Platinum em
/// eaae40f199c0a8827947afbc33227b6ba2f9d45c.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct FsArchiveWire {
    /// Nome curto do archive ou representação packed de quatro bytes.
    pub name: FsArchiveNameWire,
    /// Token guest do próximo archive na lista global.
    pub next: FsArchivePointerWire,
    /// Token guest do archive anterior na lista global.
    pub prev: FsArchivePointerWire,
    /// Fila de espera síncrona.
    pub sync_q: FsArchiveThreadQueueWire,
    /// Fila de espera de status.
    pub stat_q: FsArchiveThreadQueueWire,
    /// Flags de estado do archive.
    pub flag: u32,
    /// Lista de FSFile conectados a este archive.
    pub list: FsArchiveFileLinkWire,
    /// Base do archive no espaço de imagem.
    pub base: u32,
    /// Offset FAT na imagem, ou endereço guest da cópia carregada quando TABLE_LOAD está ativo.
    pub fat: u32,
    /// Comprimento da FAT em bytes.
    pub fat_size: u32,
    /// Offset FNT na imagem, ou endereço guest da cópia carregada quando TABLE_LOAD está ativo.
    pub fnt: u32,
    /// Comprimento da FNT em bytes.
    pub fnt_size: u32,
    /// Offset original da FAT preservado para unload das tabelas.
    pub fat_bak: u32,
    /// Offset original da FNT preservado para unload das tabelas.
    pub fnt_bak: u32,
    /// Token guest da memória usada no carregamento das tabelas.
    pub load_mem: FsArchivePointerWire,
    /// Token guest do callback de leitura.
    pub read_func: FsArchivePointerWire,
    /// Token guest do callback de escrita.
    pub write_func: FsArchivePointerWire,
    /// Token guest do callback de leitura das tabelas.
    pub table_func: FsArchivePointerWire,
    /// Token guest do dispatcher de operações.
    pub proc: FsArchivePointerWire,
    /// Máscara de operações aceitas pelo dispatcher.
    pub proc_flag: u32,
}

/// Máscara de estado de registro do FSArchive no perfil NitroSDK fixado.
pub const FS_ARCHIVE_FLAG_REGISTER: u32 = 0x0000_0001;
/// Máscara que indica que os metadados do archive estão carregados.
pub const FS_ARCHIVE_FLAG_LOADED: u32 = 0x0000_0002;
/// Máscara que indica que FAT/FNT foram copiadas para memória.
pub const FS_ARCHIVE_FLAG_TABLE_LOAD: u32 = 0x0000_0004;
/// Máscara de archive suspenso.
pub const FS_ARCHIVE_FLAG_SUSPEND: u32 = 0x0000_0008;
/// Máscara de processamento ativo.
pub const FS_ARCHIVE_FLAG_RUNNING: u32 = 0x0000_0010;
/// Máscara de cancelamento pendente.
pub const FS_ARCHIVE_FLAG_CANCELING: u32 = 0x0000_0020;
/// Máscara de suspensão em andamento.
pub const FS_ARCHIVE_FLAG_SUSPENDING: u32 = 0x0000_0040;
/// Máscara de descarregamento em andamento.
pub const FS_ARCHIVE_FLAG_UNLOADING: u32 = 0x0000_0080;
/// Máscara de operação assíncrona ativa.
pub const FS_ARCHIVE_FLAG_IS_ASYNC: u32 = 0x0000_0100;
/// Máscara de operação síncrona ativa.
pub const FS_ARCHIVE_FLAG_IS_SYNC: u32 = 0x0000_0200;

/// Tamanho wire fixo de FSArchive no perfil NitroSDK de Platinum.
pub const FS_ARCHIVE_WIRE_SIZE: usize = 0x5C;

/// Falhas ao ler ou codificar bytes do wire model FSArchive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsArchiveWireError {
    /// O buffer recebido não contém a estrutura completa.
    BufferTooSmall {
        /// Tamanho necessário em bytes.
        required: usize,
        /// Capacidade disponível no buffer.
        available: usize,
    },
}

impl Display for FsArchiveWireError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::BufferTooSmall {
                required,
                available,
            } => write!(
                formatter,
                "buffer FSArchive tem {available} bytes; são necessários {required}"
            ),
        }
    }
}

impl Error for FsArchiveWireError {}

impl FsArchiveWire {
    /// Codifica a estrutura em seus 0x5C bytes wire little-endian.
    ///
    /// Endereços e callbacks permanecem tokens u32; nenhum ponteiro é
    /// reinterpretado ou desreferenciado durante a codificação.
    #[must_use]
    pub fn encode(&self) -> [u8; FS_ARCHIVE_WIRE_SIZE] {
        let mut bytes = [0_u8; FS_ARCHIVE_WIRE_SIZE];
        bytes[..4].copy_from_slice(&self.name.bytes);

        Self::write_u32_at(&mut bytes, 0x04, self.next.get());
        Self::write_u32_at(&mut bytes, 0x08, self.prev.get());
        Self::write_u32_at(&mut bytes, 0x0C, self.sync_q.head.get());
        Self::write_u32_at(&mut bytes, 0x10, self.sync_q.tail.get());
        Self::write_u32_at(&mut bytes, 0x14, self.stat_q.head.get());
        Self::write_u32_at(&mut bytes, 0x18, self.stat_q.tail.get());
        Self::write_u32_at(&mut bytes, 0x1C, self.flag);
        Self::write_u32_at(&mut bytes, 0x20, self.list.prev.get());
        Self::write_u32_at(&mut bytes, 0x24, self.list.next.get());
        Self::write_u32_at(&mut bytes, 0x28, self.base);
        Self::write_u32_at(&mut bytes, 0x2C, self.fat);
        Self::write_u32_at(&mut bytes, 0x30, self.fat_size);
        Self::write_u32_at(&mut bytes, 0x34, self.fnt);
        Self::write_u32_at(&mut bytes, 0x38, self.fnt_size);
        Self::write_u32_at(&mut bytes, 0x3C, self.fat_bak);
        Self::write_u32_at(&mut bytes, 0x40, self.fnt_bak);
        Self::write_u32_at(&mut bytes, 0x44, self.load_mem.get());
        Self::write_u32_at(&mut bytes, 0x48, self.read_func.get());
        Self::write_u32_at(&mut bytes, 0x4C, self.write_func.get());
        Self::write_u32_at(&mut bytes, 0x50, self.table_func.get());
        Self::write_u32_at(&mut bytes, 0x54, self.proc.get());
        Self::write_u32_at(&mut bytes, 0x58, self.proc_flag);
        bytes
    }

    /// Decodifica os primeiros 0x5C bytes de um buffer wire little-endian.
    ///
    /// Bytes adicionais são ignorados. A função valida o tamanho antes de
    /// acessar qualquer campo e não interpreta tokens como ponteiros.
    pub fn decode(bytes: &[u8]) -> Result<Self, FsArchiveWireError> {
        if bytes.len() < FS_ARCHIVE_WIRE_SIZE {
            return Err(FsArchiveWireError::BufferTooSmall {
                required: FS_ARCHIVE_WIRE_SIZE,
                available: bytes.len(),
            });
        }

        let pointer = |offset| FsArchivePointerWire::new(Self::read_u32_at(bytes, offset));
        Ok(Self {
            name: FsArchiveNameWire {
                bytes: [bytes[0], bytes[1], bytes[2], bytes[3]],
            },
            next: pointer(0x04),
            prev: pointer(0x08),
            sync_q: FsArchiveThreadQueueWire {
                head: pointer(0x0C),
                tail: pointer(0x10),
            },
            stat_q: FsArchiveThreadQueueWire {
                head: pointer(0x14),
                tail: pointer(0x18),
            },
            flag: Self::read_u32_at(bytes, 0x1C),
            list: FsArchiveFileLinkWire {
                prev: pointer(0x20),
                next: pointer(0x24),
            },
            base: Self::read_u32_at(bytes, 0x28),
            fat: Self::read_u32_at(bytes, 0x2C),
            fat_size: Self::read_u32_at(bytes, 0x30),
            fnt: Self::read_u32_at(bytes, 0x34),
            fnt_size: Self::read_u32_at(bytes, 0x38),
            fat_bak: Self::read_u32_at(bytes, 0x3C),
            fnt_bak: Self::read_u32_at(bytes, 0x40),
            load_mem: pointer(0x44),
            read_func: pointer(0x48),
            write_func: pointer(0x4C),
            table_func: pointer(0x50),
            proc: pointer(0x54),
            proc_flag: Self::read_u32_at(bytes, 0x58),
        })
    }

    fn write_u32_at(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn read_u32_at(bytes: &[u8], offset: usize) -> u32 {
        u32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ])
    }
}

/// Bit de estado BUSY do FSFile.
pub const FS_FILE_STATUS_BUSY: u32 = 0x0000_0001;
/// Bit de cancelamento pendente do FSFile.
pub const FS_FILE_STATUS_CANCEL: u32 = 0x0000_0002;
/// Bit que indica execução síncrona.
pub const FS_FILE_STATUS_SYNC: u32 = 0x0000_0004;
/// Bit que indica execução assíncrona.
pub const FS_FILE_STATUS_ASYNC: u32 = 0x0000_0008;
/// Bit que identifica um arquivo aberto.
pub const FS_FILE_STATUS_IS_FILE: u32 = 0x0000_0010;
/// Bit que identifica um diretório aberto.
pub const FS_FILE_STATUS_IS_DIR: u32 = 0x0000_0020;
/// Bit que indica uma operação em andamento.
pub const FS_FILE_STATUS_OPERATING: u32 = 0x0000_0040;
/// Código de sucesso usado pelo NitroSDK em FSFile.error.
pub const FS_FILE_RESULT_SUCCESS: u32 = 0;
/// Resultado de falha genérica do Nitro FS.
pub const FS_FILE_RESULT_FAILURE: u32 = 1;
/// Resultado de uma operação ainda em andamento.
pub const FS_FILE_RESULT_BUSY: u32 = 2;
/// Resultado de uma operação cancelada.
pub const FS_FILE_RESULT_CANCELED: u32 = 3;
/// Resultado para operação não suportada pelo archive.
pub const FS_FILE_RESULT_UNSUPPORTED: u32 = 4;
/// Resultado de erro de I/O.
pub const FS_FILE_RESULT_ERROR: u32 = 5;

/// Comando síncrono/assíncrono de leitura.
pub const FS_COMMAND_READFILE: u32 = 0;
/// Comando de escrita.
pub const FS_COMMAND_WRITEFILE: u32 = 1;
/// Comando de posicionamento de diretório.
pub const FS_COMMAND_SEEKDIR: u32 = 2;
/// Comando de leitura de diretório.
pub const FS_COMMAND_READDIR: u32 = 3;
/// Comando de resolução de caminho.
pub const FS_COMMAND_FINDPATH: u32 = 4;
/// Comando de consulta de nome/caminho.
pub const FS_COMMAND_GETPATH: u32 = 5;
/// Comando de abertura por FSFileID.
pub const FS_COMMAND_OPENFILEFAST: u32 = 6;
/// Comando de abertura por intervalo de imagem.
pub const FS_COMMAND_OPENFILEDIRECT: u32 = 7;
/// Comando de fechamento.
pub const FS_COMMAND_CLOSEFILE: u32 = 8;
/// Comando de ativação do archive.
pub const FS_COMMAND_ACTIVATE: u32 = 9;
/// Comando de inatividade do archive.
pub const FS_COMMAND_IDLE: u32 = 10;
/// Comando de suspensão do archive.
pub const FS_COMMAND_SUSPEND: u32 = 11;
/// Comando de retomada do archive.
pub const FS_COMMAND_RESUME: u32 = 12;
/// Valor sentinela usado por FS_InitFile e FS_CloseFile.
pub const FS_COMMAND_INVALID: u32 = 14;

/// Origem de seek a partir do início do arquivo.
pub const FS_SEEK_SET: u32 = 0;
/// Origem de seek a partir da posição atual.
pub const FS_SEEK_CUR: u32 = 1;
/// Origem de seek a partir do final do arquivo.
pub const FS_SEEK_END: u32 = 2;

/// Tamanho wire de FSFile no perfil NitroSDK usado por Platinum.
pub const FS_FILE_WIRE_SIZE: usize = 0x48;

/// Links guest prev/next que encadeiam um FSFile ao archive.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct FsFileLinkWire {
    /// Token guest do arquivo anterior.
    pub prev: u32,
    /// Token guest do arquivo seguinte.
    pub next: u32,
}

/// Fila guest de threads associada ao FSFile.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct FsFileThreadQueueWire {
    /// Token guest do primeiro elemento da fila.
    pub head: u32,
    /// Token guest do último elemento da fila.
    pub tail: u32,
}

/// Quatro palavras que ocupam a união de propriedades do FSFile.
///
/// Para arquivos, as palavras são own_id, top, bottom e position.
/// Para diretórios, os mesmos bytes pertencem ao modelo FSDirPos + parent;
/// mantenha-os opacos enquanto o status não indicar um arquivo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct FsFilePropertiesWire {
    /// Primeira palavra da união (own_id para arquivos).
    pub word0: u32,
    /// Segunda palavra da união (top para arquivos).
    pub word1: u32,
    /// Terceira palavra da união (bottom para arquivos).
    pub word2: u32,
    /// Quarta palavra da união (position para arquivos).
    pub word3: u32,
}

impl FsFilePropertiesWire {
    /// Comprimento do arquivo calculado pelo helper inline do NitroSDK.
    #[must_use]
    pub const fn file_length(self) -> u32 {
        self.word2.wrapping_sub(self.word1)
    }

    /// Posição relativa ao início do arquivo, conforme FS_GetPosition.
    #[must_use]
    pub const fn file_position(self) -> u32 {
        self.word3.wrapping_sub(self.word1)
    }
}

/// Seis palavras que ocupam a união de argumentos de comando do FSFile.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct FsFileArgumentsWire {
    /// Argumentos e tokens guest preservados sem interpretação.
    pub words: [u32; 6],
}

/// Modelo wire de 0x48 bytes do FSFile original de Platinum.
///
/// Todos os campos que representam ponteiros, callbacks ou endereços guest
/// permanecem u32. Este tipo não converte nem desreferencia tokens host.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct FsFileWire {
    /// Links na lista de arquivos do archive.
    pub link: FsFileLinkWire,
    /// Token guest do FSArchive anexado.
    pub arc: u32,
    /// Flags de estado do arquivo.
    pub stat: u32,
    /// Tipo de comando atual.
    pub command: u32,
    /// Código de resultado da última operação.
    pub error: u32,
    /// Fila de espera do objeto.
    pub queue: FsFileThreadQueueWire,
    /// Propriedades de arquivo ou diretório.
    pub prop: FsFilePropertiesWire,
    /// Argumentos do comando em andamento.
    pub arg: FsFileArgumentsWire,
}

impl FsFileWire {
    /// Codifica os 0x48 bytes do objeto em little-endian.
    #[must_use]
    pub fn encode(&self) -> [u8; FS_FILE_WIRE_SIZE] {
        let mut bytes = [0_u8; FS_FILE_WIRE_SIZE];
        Self::write_u32_at(&mut bytes, 0x00, self.link.prev);
        Self::write_u32_at(&mut bytes, 0x04, self.link.next);
        Self::write_u32_at(&mut bytes, 0x08, self.arc);
        Self::write_u32_at(&mut bytes, 0x0C, self.stat);
        Self::write_u32_at(&mut bytes, 0x10, self.command);
        Self::write_u32_at(&mut bytes, 0x14, self.error);
        Self::write_u32_at(&mut bytes, 0x18, self.queue.head);
        Self::write_u32_at(&mut bytes, 0x1C, self.queue.tail);
        Self::write_u32_at(&mut bytes, 0x20, self.prop.word0);
        Self::write_u32_at(&mut bytes, 0x24, self.prop.word1);
        Self::write_u32_at(&mut bytes, 0x28, self.prop.word2);
        Self::write_u32_at(&mut bytes, 0x2C, self.prop.word3);
        for (index, value) in self.arg.words.iter().copied().enumerate() {
            Self::write_u32_at(&mut bytes, 0x30 + index * 4, value);
        }
        bytes
    }

    /// Decodifica os primeiros 0x48 bytes de uma região wire.
    ///
    /// Bytes adicionais são ignorados. Endereços e callbacks permanecem
    /// valores u32 e nunca são reinterpretados como ponteiros host.
    pub fn decode(bytes: &[u8]) -> Result<Self, FsFileWireError> {
        if bytes.len() < FS_FILE_WIRE_SIZE {
            return Err(FsFileWireError::BufferTooSmall {
                required: FS_FILE_WIRE_SIZE,
                available: bytes.len(),
            });
        }

        Ok(Self {
            link: FsFileLinkWire {
                prev: Self::read_u32_at(bytes, 0x00),
                next: Self::read_u32_at(bytes, 0x04),
            },
            arc: Self::read_u32_at(bytes, 0x08),
            stat: Self::read_u32_at(bytes, 0x0C),
            command: Self::read_u32_at(bytes, 0x10),
            error: Self::read_u32_at(bytes, 0x14),
            queue: FsFileThreadQueueWire {
                head: Self::read_u32_at(bytes, 0x18),
                tail: Self::read_u32_at(bytes, 0x1C),
            },
            prop: FsFilePropertiesWire {
                word0: Self::read_u32_at(bytes, 0x20),
                word1: Self::read_u32_at(bytes, 0x24),
                word2: Self::read_u32_at(bytes, 0x28),
                word3: Self::read_u32_at(bytes, 0x2C),
            },
            arg: FsFileArgumentsWire {
                words: std::array::from_fn(|index| Self::read_u32_at(bytes, 0x30 + index * 4)),
            },
        })
    }

    fn write_u32_at(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn read_u32_at(bytes: &[u8], offset: usize) -> u32 {
        u32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ])
    }
}

/// Falhas ao decodificar um objeto FSFile incompleto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsFileWireError {
    /// O buffer não contém o objeto wire completo.
    BufferTooSmall {
        /// Quantidade mínima necessária.
        required: usize,
        /// Capacidade fornecida.
        available: usize,
    },
}

impl Display for FsFileWireError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::BufferTooSmall {
                required,
                available,
            } => write!(
                formatter,
                "buffer FSFile tem {available} bytes; são necessários {required}"
            ),
        }
    }
}

impl Error for FsFileWireError {}

/// Offsets e dimensões do FSFile medidos pelo compilador C da fixture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FsFileWireLayoutInfo {
    /// Tamanho da estrutura em bytes.
    pub size: usize,
    /// Alinhamento da estrutura em bytes.
    pub alignment: usize,
    /// Offset dos links prev/next.
    pub link_offset: usize,
    /// Offset do token FSArchive.
    pub archive_offset: usize,
    /// Offset das flags de estado.
    pub status_offset: usize,
    /// Offset do comando.
    pub command_offset: usize,
    /// Offset do resultado.
    pub result_offset: usize,
    /// Offset da fila de espera.
    pub queue_offset: usize,
    /// Offset da união de propriedades.
    pub properties_offset: usize,
    /// Offset da união de argumentos.
    pub arguments_offset: usize,
}

/// Consulta o layout wire de FSFile medido em C, sem receber ponteiros guest.
#[must_use]
pub fn fs_file_wire_layout() -> FsFileWireLayoutInfo {
    let values = ffi::fs_file_wire_layout();
    FsFileWireLayoutInfo {
        size: values[0],
        alignment: values[1],
        link_offset: values[2],
        archive_offset: values[3],
        status_offset: values[4],
        command_offset: values[5],
        result_offset: values[6],
        queue_offset: values[7],
        properties_offset: values[8],
        arguments_offset: values[9],
    }
}

/// Resultados dos helpers inline Nitro FS avaliados pelo probe C do Arkeon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FsFileInlineState {
    /// Comprimento obtido por bottom - top.
    pub length: u32,
    /// Posição relativa obtida por pos - top.
    pub position: u32,
    /// Bit BUSY no status.
    pub busy: bool,
    /// Bit CANCEL no status.
    pub canceling: bool,
    /// O código de resultado é FS_RESULT_SUCCESS.
    pub succeeded: bool,
    /// Bit IS_FILE no status.
    pub is_file: bool,
    /// Bit IS_DIR no status.
    pub is_dir: bool,
    /// Bit SYNC no status.
    pub sync_mode: bool,
    /// Código de resultado preservado.
    pub result_code: u32,
}

/// Avalia a semântica dos helpers inline FSFile sobre um objeto wire local C.
///
/// O probe C constrói um FSFile temporário, escreve os campos escalares e
/// retorna somente resultados numéricos. Nenhum endereço fornecido pelo
/// chamador é desreferenciado.
#[must_use]
pub fn fs_file_inline_state(
    top: u32,
    bottom: u32,
    position: u32,
    status: u32,
    result_code: u32,
) -> FsFileInlineState {
    let values = ffi::fs_file_inline_state(top, bottom, position, status, result_code);
    FsFileInlineState {
        length: values[0],
        position: values[1],
        busy: values[2] != 0,
        canceling: values[3] != 0,
        succeeded: values[4] != 0,
        is_file: values[5] != 0,
        is_dir: values[6] != 0,
        sync_mode: values[7] != 0,
        result_code: values[8],
    }
}

/// Limite de moedas definido pelo código original de Platinum.
pub const MAX_COINS: u16 = 50_000;

/// Layout C medido diretamente pelos headers upstream e pelo compilador C host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerSaveLayoutInfo {
    /// Tamanho total de PlayerSave em bytes.
    pub size: usize,
    /// Alinhamento de PlayerSave em bytes.
    pub alignment: usize,
    /// Offset do campo Options.
    pub options_offset: usize,
    /// Offset da estrutura TrainerInfo.
    pub trainer_info_offset: usize,
    /// Offset do campo de moedas.
    pub coins_offset: usize,
    /// Offset da estrutura PlayTime.
    pub play_time_offset: usize,
    /// Offset dos dois bytes finais de padding.
    pub trailing_padding_offset: usize,
}

#[allow(dead_code)]
#[repr(C)]
struct TrainerInfoAbi {
    name: [u16; 8],
    id: u32,
    money: u32,
    gender: u8,
    language: u8,
    badge_mask: u8,
    appearance: u8,
    game_code: u8,
    story_flags: u8,
}

#[allow(dead_code)]
#[repr(C)]
struct PlayTimeAbi {
    hours: u16,
    minutes: u8,
    seconds: u8,
}

#[allow(dead_code)]
#[repr(C)]
struct PlayerSaveAbi {
    options: u16,
    vanilla_padding_02: [u8; 2],
    info: TrainerInfoAbi,
    coins: u16,
    play_time: PlayTimeAbi,
    padding_2a: [u8; 2],
}

impl PlayerSaveLayoutInfo {
    fn rust() -> Self {
        Self {
            size: size_of::<PlayerSaveAbi>(),
            alignment: align_of::<PlayerSaveAbi>(),
            options_offset: offset_of!(PlayerSaveAbi, options),
            trainer_info_offset: offset_of!(PlayerSaveAbi, info),
            coins_offset: offset_of!(PlayerSaveAbi, coins),
            play_time_offset: offset_of!(PlayerSaveAbi, play_time),
            trailing_padding_offset: offset_of!(PlayerSaveAbi, padding_2a),
        }
    }
}

/// Retorna o layout de PlayerSave medido pelo compilador C no alvo atual.
///
/// O resultado deve coincidir com a representação Rust antes que a visualização
/// segura permita acessar bytes de uma página PlayerSave.
#[must_use]
pub fn player_save_layout() -> PlayerSaveLayoutInfo {
    ffi::player_save_layout()
}

/// Layout ABI do footer de um bloco Normal/Boxes, medido no C upstream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveBlockFooterLayout {
    /// Tamanho total em bytes.
    pub size: usize,
    /// Alinhamento em bytes.
    pub alignment: usize,
    /// Offset de `saveCounter`.
    pub save_counter_offset: usize,
    /// Offset de `blockCounter`.
    pub block_counter_offset: usize,
    /// Offset de `size`.
    pub size_offset: usize,
    /// Offset de `signature`.
    pub signature_offset: usize,
    /// Offset de `saveBlockID`.
    pub save_block_id_offset: usize,
    /// Offset de `checksum`.
    pub checksum_offset: usize,
}

/// Layout ABI dos metadados de bloco usados para agrupar setores.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveBlockInfoLayout {
    /// Tamanho total em bytes.
    pub size: usize,
    /// Alinhamento em bytes.
    pub alignment: usize,
    /// Offset de `saveBlockID`.
    pub save_block_id_offset: usize,
    /// Offset de `sectorStartPos`.
    pub sector_start_pos_offset: usize,
    /// Offset de `sectorsInUse`.
    pub sectors_in_use_offset: usize,
    /// Offset de `offset`.
    pub offset_offset: usize,
    /// Offset de `size`.
    pub size_offset: usize,
}

/// Layout ABI dos metadados de cada página SaveTable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavePageInfoLayout {
    /// Tamanho total em bytes.
    pub size: usize,
    /// Alinhamento em bytes.
    pub alignment: usize,
    /// Offset de `pageID`.
    pub page_id_offset: usize,
    /// Offset de `size`.
    pub size_offset: usize,
    /// Offset de `location`.
    pub location_offset: usize,
    /// Offset de `checksum`.
    pub checksum_offset: usize,
    /// Offset de `blockID`.
    pub block_id_offset: usize,
}

/// Layout ABI do footer das tabelas de save extra.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveCheckFooterLayout {
    /// Tamanho total em bytes.
    pub size: usize,
    /// Alinhamento em bytes.
    pub alignment: usize,
    /// Offset de `signature`.
    pub signature_offset: usize,
    /// Offset de `saveCounter`.
    pub save_counter_offset: usize,
    /// Offset de `size`.
    pub size_offset: usize,
    /// Offset de `id`.
    pub id_offset: usize,
    /// Offset de `checksum`.
    pub checksum_offset: usize,
}

/// Constantes estruturais retiradas diretamente dos headers de SaveData.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveDataConstants {
    /// Tamanho de setor em bytes.
    pub sector_size: usize,
    /// Número máximo de páginas no corpo em memória.
    pub page_max: usize,
    /// Quantidade de blocos Normal/Boxes.
    pub block_id_max: usize,
    /// Quantidade de entradas na tabela SaveTable.
    pub table_entry_max: usize,
    /// Assinatura usada nos footers.
    pub sector_signature: u32,
    /// Extensão secundária do footer.
    pub secondary_footer_size: usize,
    /// Primeiro setor da cópia primária.
    pub primary_sector_start: usize,
    /// Primeiro setor da cópia de backup.
    pub backup_sector_start: usize,
}

/// Layout C medido do MiscSaveBlock e do subcampo ExtraSaveKey.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MiscSaveExtraKeyLayout {
    /// Tamanho em bytes do MiscSaveBlock completo.
    pub misc_save_block_size: usize,
    /// Alinhamento do MiscSaveBlock.
    pub misc_save_block_alignment: usize,
    /// Offset de ExtraSaveKey dentro de MiscSaveBlock.
    pub extra_key_offset: usize,
    /// Tamanho em bytes da estrutura ExtraSaveKey.
    pub extra_key_size: usize,
    /// Alinhamento da estrutura ExtraSaveKey.
    pub extra_key_alignment: usize,
    /// Offset de keys dentro de ExtraSaveKey.
    pub keys_offset: usize,
    /// Offset de oldKeys dentro de ExtraSaveKey.
    pub old_keys_offset: usize,
    /// Offset de keyFlags dentro de ExtraSaveKey.
    pub key_flags_offset: usize,
    /// Offset do padding final de ExtraSaveKey.
    pub padding_offset: usize,
    /// Quantidade de chaves corrente (IDs extras 1 a 5).
    pub key_count: usize,
    /// Quantidade de chaves anteriores (IDs extras 1 a 5).
    pub old_key_count: usize,
    /// Quantidade de sinalizadores (IDs extras 1 a 5).
    pub key_flag_count: usize,
}

/// Estado corrente/anterior usado pelo fluxo SaveDataExtra_Mirror.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtraSaveMirrorKeyState {
    /// Chave associada à cópia ativa.
    pub current_key: u32,
    /// Chave da cópia anterior, usada para recuperação.
    pub old_key: u32,
    /// Sinalizador de qual cópia contém a versão corrente.
    pub key_flag: u8,
}

/// Erros ao acessar o vetor de chaves no MiscSaveBlock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MiscSaveExtraKeyError {
    /// O layout medido dos headers upstream diverge do layout Rust.
    LayoutMismatch,
    /// A página recebida não contém o MiscSaveBlock inteiro.
    PageTooShort {
        /// Bytes recebidos.
        actual: usize,
        /// Bytes necessários.
        required: usize,
    },
    /// SaveDataExtra_Mirror só aceita IDs de 1 a 5; a entrada 0 é Hall of Fame.
    InvalidExtraSaveId {
        /// ID fornecido.
        actual: u16,
    },
    /// Um offset calculado ultrapassou a página recebida.
    FieldOutOfBounds,
}

impl Display for MiscSaveExtraKeyError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::LayoutMismatch => {
                formatter.write_str("layout Rust de ExtraSaveKey diverge da medição C do Platinum")
            }
            Self::PageTooShort { actual, required } => write!(
                formatter,
                "página MiscSaveBlock contém {actual} bytes; são necessários {required}"
            ),
            Self::InvalidExtraSaveId { actual } => write!(
                formatter,
                "ID {actual} não pertence às entradas espelhadas de gExtraSaveTable (1..=5)"
            ),
            Self::FieldOutOfBounds => {
                formatter.write_str("campo ExtraSaveKey ultrapassa os limites do MiscSaveBlock")
            }
        }
    }
}

impl Error for MiscSaveExtraKeyError {}

/// Layouts e constantes de SaveData medidos por código C que inclui os headers upstream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveDataLayoutInfo {
    /// Layout do footer de Normal/Boxes.
    pub block_footer: SaveBlockFooterLayout,
    /// Layout da descrição de um bloco.
    pub block_info: SaveBlockInfoLayout,
    /// Layout de uma página SaveTable.
    pub page_info: SavePageInfoLayout,
    /// Layout do footer SaveCheck usado por saves extras.
    pub check_footer: SaveCheckFooterLayout,
    /// Constantes de formato do upstream.
    pub constants: SaveDataConstants,
}

#[allow(dead_code)]
#[repr(C)]
struct SaveBlockFooterAbi {
    save_counter: u32,
    block_counter: u32,
    size: u32,
    signature: u32,
    save_block_id: u8,
    checksum: u16,
}

#[allow(dead_code)]
#[repr(C)]
struct SaveBlockInfoAbi {
    save_block_id: u8,
    sector_start_pos: u8,
    sectors_in_use: u8,
    offset: u32,
    size: u32,
}

#[allow(dead_code)]
#[repr(C)]
struct SavePageInfoAbi {
    page_id: i32,
    size: u32,
    location: u32,
    checksum: u16,
    block_id: u16,
}

#[allow(dead_code)]
#[repr(C)]
struct SaveCheckFooterAbi {
    signature: u32,
    save_counter: u32,
    size: u32,
    id: u16,
    checksum: u16,
}

#[repr(C)]
struct ExtraSaveKeyAbi {
    keys: [u32; 5],
    old_keys: [u32; 5],
    key_flags: [u8; 5],
    padding: [u8; 3],
}

impl SaveDataLayoutInfo {
    fn rust_struct_layouts() -> (
        SaveBlockFooterLayout,
        SaveBlockInfoLayout,
        SavePageInfoLayout,
        SaveCheckFooterLayout,
    ) {
        (
            SaveBlockFooterLayout {
                size: size_of::<SaveBlockFooterAbi>(),
                alignment: align_of::<SaveBlockFooterAbi>(),
                save_counter_offset: offset_of!(SaveBlockFooterAbi, save_counter),
                block_counter_offset: offset_of!(SaveBlockFooterAbi, block_counter),
                size_offset: offset_of!(SaveBlockFooterAbi, size),
                signature_offset: offset_of!(SaveBlockFooterAbi, signature),
                save_block_id_offset: offset_of!(SaveBlockFooterAbi, save_block_id),
                checksum_offset: offset_of!(SaveBlockFooterAbi, checksum),
            },
            SaveBlockInfoLayout {
                size: size_of::<SaveBlockInfoAbi>(),
                alignment: align_of::<SaveBlockInfoAbi>(),
                save_block_id_offset: offset_of!(SaveBlockInfoAbi, save_block_id),
                sector_start_pos_offset: offset_of!(SaveBlockInfoAbi, sector_start_pos),
                sectors_in_use_offset: offset_of!(SaveBlockInfoAbi, sectors_in_use),
                offset_offset: offset_of!(SaveBlockInfoAbi, offset),
                size_offset: offset_of!(SaveBlockInfoAbi, size),
            },
            SavePageInfoLayout {
                size: size_of::<SavePageInfoAbi>(),
                alignment: align_of::<SavePageInfoAbi>(),
                page_id_offset: offset_of!(SavePageInfoAbi, page_id),
                size_offset: offset_of!(SavePageInfoAbi, size),
                location_offset: offset_of!(SavePageInfoAbi, location),
                checksum_offset: offset_of!(SavePageInfoAbi, checksum),
                block_id_offset: offset_of!(SavePageInfoAbi, block_id),
            },
            SaveCheckFooterLayout {
                size: size_of::<SaveCheckFooterAbi>(),
                alignment: align_of::<SaveCheckFooterAbi>(),
                signature_offset: offset_of!(SaveCheckFooterAbi, signature),
                save_counter_offset: offset_of!(SaveCheckFooterAbi, save_counter),
                size_offset: offset_of!(SaveCheckFooterAbi, size),
                id_offset: offset_of!(SaveCheckFooterAbi, id),
                checksum_offset: offset_of!(SaveCheckFooterAbi, checksum),
            },
        )
    }
}

/// Retorna os layouts e constantes medidos pelos headers reais do save.
#[must_use]
pub fn save_data_layout() -> SaveDataLayoutInfo {
    ffi::save_data_layout()
}

/// Retorna o layout de MiscSaveBlock/ExtraSaveKey medido pelos headers originais.
#[must_use]
pub fn misc_save_extra_key_layout() -> MiscSaveExtraKeyLayout {
    let values = ffi::misc_save_extra_key_layout();
    MiscSaveExtraKeyLayout {
        misc_save_block_size: values[0],
        misc_save_block_alignment: values[1],
        extra_key_offset: values[2],
        extra_key_size: values[3],
        extra_key_alignment: values[4],
        keys_offset: values[5],
        old_keys_offset: values[6],
        key_flags_offset: values[7],
        padding_offset: values[8],
        key_count: values[9],
        old_key_count: values[10],
        key_flag_count: values[11],
    }
}

/// Confere os campos de ExtraSaveKey medidos em C contra sua representação Rust.
#[must_use]
pub fn misc_save_extra_key_layout_matches_rust(layout: &MiscSaveExtraKeyLayout) -> bool {
    layout.extra_key_size == size_of::<ExtraSaveKeyAbi>()
        && layout.extra_key_alignment == align_of::<ExtraSaveKeyAbi>()
        && layout.keys_offset == offset_of!(ExtraSaveKeyAbi, keys)
        && layout.old_keys_offset == offset_of!(ExtraSaveKeyAbi, old_keys)
        && layout.key_flags_offset == offset_of!(ExtraSaveKeyAbi, key_flags)
        && layout.padding_offset == offset_of!(ExtraSaveKeyAbi, padding)
        && layout.key_count == 5
        && layout.old_key_count == 5
        && layout.key_flag_count == 5
}

/// Visão Rust delimitada do vetor ExtraSaveKey dentro da página MiscSaveBlock.
pub struct MiscSaveExtraKeyView<'a> {
    page: &'a mut [u8],
    layout: MiscSaveExtraKeyLayout,
}

impl<'a> MiscSaveExtraKeyView<'a> {
    /// Cria uma visão depois de validar o layout C/Rust e o tamanho da página.
    pub fn new(page: &'a mut [u8]) -> Result<Self, MiscSaveExtraKeyError> {
        let layout = misc_save_extra_key_layout();
        if !misc_save_extra_key_layout_matches_rust(&layout) {
            return Err(MiscSaveExtraKeyError::LayoutMismatch);
        }
        if page.len() < layout.misc_save_block_size {
            return Err(MiscSaveExtraKeyError::PageTooShort {
                actual: page.len(),
                required: layout.misc_save_block_size,
            });
        }
        let extra_key_end = layout
            .extra_key_offset
            .checked_add(layout.extra_key_size)
            .ok_or(MiscSaveExtraKeyError::FieldOutOfBounds)?;
        if extra_key_end > page.len() {
            return Err(MiscSaveExtraKeyError::FieldOutOfBounds);
        }

        Ok(Self { page, layout })
    }

    /// Lê as chaves e o sinalizador para um ID espelhado (1 a 5).
    pub fn get(
        &self,
        extra_save_id: u16,
    ) -> Result<ExtraSaveMirrorKeyState, MiscSaveExtraKeyError> {
        let index = mirror_extra_save_index(extra_save_id)?;
        let current_key = self.read_u32_field(self.layout.keys_offset, index)?;
        let old_key = self.read_u32_field(self.layout.old_keys_offset, index)?;
        let flag_offset = self
            .layout
            .extra_key_offset
            .checked_add(self.layout.key_flags_offset)
            .and_then(|offset| offset.checked_add(index))
            .ok_or(MiscSaveExtraKeyError::FieldOutOfBounds)?;
        let key_flag = *self
            .page
            .get(flag_offset)
            .ok_or(MiscSaveExtraKeyError::FieldOutOfBounds)?;

        Ok(ExtraSaveMirrorKeyState {
            current_key,
            old_key,
            key_flag,
        })
    }

    /// Atualiza as chaves e o sinalizador para um ID espelhado (1 a 5).
    pub fn set(
        &mut self,
        extra_save_id: u16,
        state: ExtraSaveMirrorKeyState,
    ) -> Result<(), MiscSaveExtraKeyError> {
        let index = mirror_extra_save_index(extra_save_id)?;
        self.write_u32_field(self.layout.keys_offset, index, state.current_key)?;
        self.write_u32_field(self.layout.old_keys_offset, index, state.old_key)?;
        let flag_offset = self
            .layout
            .extra_key_offset
            .checked_add(self.layout.key_flags_offset)
            .and_then(|offset| offset.checked_add(index))
            .ok_or(MiscSaveExtraKeyError::FieldOutOfBounds)?;
        *self
            .page
            .get_mut(flag_offset)
            .ok_or(MiscSaveExtraKeyError::FieldOutOfBounds)? = state.key_flag;
        Ok(())
    }

    fn read_u32_field(
        &self,
        field_offset: usize,
        index: usize,
    ) -> Result<u32, MiscSaveExtraKeyError> {
        let offset = self
            .layout
            .extra_key_offset
            .checked_add(field_offset)
            .and_then(|value| value.checked_add(index.checked_mul(4)?))
            .ok_or(MiscSaveExtraKeyError::FieldOutOfBounds)?;
        let end = offset
            .checked_add(4)
            .ok_or(MiscSaveExtraKeyError::FieldOutOfBounds)?;
        let field = self
            .page
            .get(offset..end)
            .ok_or(MiscSaveExtraKeyError::FieldOutOfBounds)?;
        Ok(u32::from_le_bytes([field[0], field[1], field[2], field[3]]))
    }

    fn write_u32_field(
        &mut self,
        field_offset: usize,
        index: usize,
        value: u32,
    ) -> Result<(), MiscSaveExtraKeyError> {
        let offset = self
            .layout
            .extra_key_offset
            .checked_add(field_offset)
            .and_then(|value_offset| value_offset.checked_add(index.checked_mul(4)?))
            .ok_or(MiscSaveExtraKeyError::FieldOutOfBounds)?;
        let end = offset
            .checked_add(4)
            .ok_or(MiscSaveExtraKeyError::FieldOutOfBounds)?;
        let field = self
            .page
            .get_mut(offset..end)
            .ok_or(MiscSaveExtraKeyError::FieldOutOfBounds)?;
        field.copy_from_slice(&value.to_le_bytes());
        Ok(())
    }
}

fn mirror_extra_save_index(extra_save_id: u16) -> Result<usize, MiscSaveExtraKeyError> {
    if !(1..=5).contains(&extra_save_id) {
        return Err(MiscSaveExtraKeyError::InvalidExtraSaveId {
            actual: extra_save_id,
        });
    }
    Ok(usize::from(extra_save_id - 1))
}

/// Confere se os layouts C medidos coincidem com as estruturas Rust.
#[must_use]
pub fn save_data_layout_matches_rust(layout: &SaveDataLayoutInfo) -> bool {
    let (footer, block, page, check_footer) = SaveDataLayoutInfo::rust_struct_layouts();
    layout.block_footer == footer
        && layout.block_info == block
        && layout.page_info == page
        && layout.check_footer == check_footer
}

/// Descrição mínima de uma entrada da tabela de save.
///
/// `raw_size` deve vir da função `sizeFunc` correspondente do upstream;
/// este tipo não inventa nem substitui os tamanhos das 38 entradas reais.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveTableEntrySpec {
    /// ID da entrada, igual à posição na tabela.
    pub data_id: u32,
    /// Bloco ao qual a entrada pertence.
    pub block_id: u8,
    /// Tamanho retornado pela função `sizeFunc`, antes do alinhamento.
    pub raw_size: u32,
}

/// Entrada de SaveTable cuja função de tamanho original foi chamada no host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpstreamSaveTableEntry {
    /// ID definido pelo enum original SaveTableEntryID.
    pub data_id: u32,
    /// Bloco definido pelo enum original SaveBlockID.
    pub block_id: u8,
    /// Nome da função original sizeFunc.
    pub size_function: &'static str,
    /// Nome da função initFunc original chamada por SaveTable_Clear.
    pub init_function: &'static str,
    /// Tamanho retornado pela sizeFunc original compilada para o host.
    pub raw_size: u32,
}

/// Entrada persistida na tabela extra original de Platinum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpstreamExtraSaveTableEntry {
    /// ID da entrada em ExtraSaveTableEntryID, também gravado no footer extra.
    pub data_id: u16,
    /// Offset de setor relativo ao início da região primária/backup, como gExtraSaveTable.blockID.
    pub sector_offset: u32,
    /// Nome da função sizeFunc original.
    pub size_function: &'static str,
    /// Nome da função initFunc original chamada por SaveDataExtra_Init.
    pub init_function: &'static str,
    /// Payload em bytes, medido chamando a sizeFunc original no host.
    pub raw_size: u32,
}

/// Erro ao medir ou interpretar uma entrada da tabela extra original.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpstreamExtraSaveTableError {
    /// Uma função sizeFunc retornou mais bytes do que o tipo do mapa representa.
    SizeDoesNotFitU32 {
        /// ID da entrada da tabela extra.
        data_id: u16,
        /// Tamanho retornado por C.
        raw_size: usize,
    },
    /// O manifesto gerado apontou para uma sizeFunc inexistente no probe C.
    SizeFunctionIndexOutOfRange {
        /// ID da entrada da tabela extra.
        data_id: u16,
        /// Índice de sizeFunc solicitado.
        size_index: usize,
        /// Quantidade de sizeFunc compiladas.
        available: usize,
    },
}

impl Display for UpstreamExtraSaveTableError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::SizeDoesNotFitU32 { data_id, raw_size } => write!(
                formatter,
                "sizeFunc da entrada extra {data_id} retornou {raw_size} bytes, acima de u32"
            ),
            Self::SizeFunctionIndexOutOfRange {
                data_id,
                size_index,
                available,
            } => write!(
                formatter,
                "entrada extra {data_id} referencia sizeFunc {size_index}, mas só há {available} medidas"
            ),
        }
    }
}

impl Error for UpstreamExtraSaveTableError {}

/// Erro ao localizar ou carregar uma entrada extra usando o manifesto medido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpstreamExtraSaveLoadError {
    /// Falha na medição das funções sizeFunc originais.
    Metadata(UpstreamExtraSaveTableError),
    /// O ID solicitado não existe em gExtraSaveTable.
    UnknownEntryId {
        /// ID solicitado.
        requested: u16,
    },
    /// Falha de tamanho, offset ou integridade ao ler as cópias.
    File(SaveExtraFileError),
    /// Falha ao acessar o vetor ExtraSaveKey do MiscSaveBlock.
    MiscKey(MiscSaveExtraKeyError),
}

impl Display for UpstreamExtraSaveLoadError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Metadata(error) => Display::fmt(error, formatter),
            Self::UnknownEntryId { requested } => {
                write!(formatter, "ID {requested} não existe em gExtraSaveTable")
            }
            Self::File(error) => Display::fmt(error, formatter),
            Self::MiscKey(error) => Display::fmt(error, formatter),
        }
    }
}

impl Error for UpstreamExtraSaveLoadError {}

/// Falha ao converter um tamanho retornado pelo upstream para o tipo usado pelo mapa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpstreamSaveTableError {
    /// Uma sizeFunc retornou um tamanho maior do que o mapa u32 pode representar.
    SizeDoesNotFitU32 {
        /// ID da entrada da tabela.
        data_id: u32,
        /// Tamanho retornado em size_t.
        raw_size: usize,
    },
}

impl Display for UpstreamSaveTableError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::SizeDoesNotFitU32 { data_id, raw_size } => write!(
                formatter,
                "sizeFunc da entrada {data_id} retornou {raw_size} bytes, acima de u32"
            ),
        }
    }
}

impl Error for UpstreamSaveTableError {}

/// Erro ao executar uma initFunc original da SaveTable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpstreamSaveTableInitError {
    /// Falha ao obter os tamanhos originais da tabela.
    Metadata(UpstreamSaveTableError),
    /// O ID solicitado não existe na gSaveTable original.
    UnknownEntryId {
        /// ID solicitado pelo chamador.
        requested: u32,
    },
    /// A função original ainda depende de serviços não ligados ao host.
    UnsupportedInitializer {
        /// ID original da entrada.
        data_id: u32,
        /// Nome exato da initFunc upstream.
        init_function: &'static str,
    },
    /// A página recebida é menor que o tamanho retornado pela sizeFunc original.
    BufferTooSmall {
        /// ID original da entrada.
        data_id: u32,
        /// Tamanho mínimo em bytes.
        required: usize,
        /// Tamanho real do buffer.
        actual: usize,
    },
    /// O endereço da página não satisfaz o alinhamento da estrutura C original.
    MisalignedBuffer {
        /// ID original da entrada.
        data_id: u32,
        /// Alinhamento exigido em bytes.
        required_alignment: usize,
    },
}

impl Display for UpstreamSaveTableInitError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Metadata(error) => Display::fmt(error, formatter),
            Self::UnknownEntryId { requested } => {
                write!(formatter, "ID {requested} não existe em gSaveTable")
            }
            Self::UnsupportedInitializer {
                data_id,
                init_function,
            } => write!(
                formatter,
                "initFunc {init_function} da entrada {data_id} ainda não está ligada ao host"
            ),
            Self::BufferTooSmall {
                data_id,
                required,
                actual,
            } => write!(
                formatter,
                "buffer da entrada {data_id} tem {actual} bytes; {required} são necessários"
            ),
            Self::MisalignedBuffer {
                data_id,
                required_alignment,
            } => write!(
                formatter,
                "buffer da entrada {data_id} precisa estar alinhado a {required_alignment} bytes"
            ),
        }
    }
}

impl Error for UpstreamSaveTableInitError {}

/// Executa uma initFunc original quando sua dependência foi auditada e ligada.
///
/// Trinta e oito inicializadores originais estão ligados ao host.
/// `WiFiList_Init` (ID 29) usa apenas o subconjunto local offline do contrato
/// Nitro-DWC para criar/validar DWCUserData; não fornece autenticação nem WFC.
/// `PCBoxes_Init` (ID 37) usa o corpo original e requer heap Platinum, NitroFS
/// e SaveData vinculado à thread chamadora. A sequência SaveTable_Clear e
/// SaveData_Init ainda não está integrada.
fn upstream_save_table_init_required_alignment(init_function: &str) -> usize {
    match init_function {
        "VarsFlags_Init" | "RegulationBattles_Init" => 2,
        "Party_Init"
        | "Bag_Init"
        | "PalPad_Init"
        | "Journal_Init10"
        | "ChatotCry_Init"
        | "GlobalTrade_Init"
        | "Pokedex_Init"
        | "RecordMixedRNG_Init"
        | "Poketch_Init"
        | "Daycare_Init"
        | "ImageClips_Init"
        | "FieldOverworldState_Init"
        | "Underground_Init" => 4,
        "PalParkTransfer_Init" => 8,
        "TrainerCaseSaveData_Init"
        | "Player_Init"
        | "Mailbox_Init"
        | "WiFiList_Init"
        | "PCBoxes_Init" => 4,
        "SystemData_Clear" => 8,
        _ => 1,
    }
}

/// Executa uma initFunc original quando sua dependência foi auditada e ligada.
///
/// O chamador precisa entregar uma página alinhada conforme a estrutura C
/// original; isso é validado antes da chamada FFI.
pub fn initialize_supported_upstream_save_table_entry(
    data_id: u32,
    page: &mut [u8],
) -> Result<(), UpstreamSaveTableInitError> {
    let entries = upstream_save_table_entries().map_err(UpstreamSaveTableInitError::Metadata)?;
    let entry = entries
        .iter()
        .find(|entry| entry.data_id == data_id)
        .ok_or(UpstreamSaveTableInitError::UnknownEntryId { requested: data_id })?;
    let required = entry.raw_size as usize;
    if page.len() < required {
        return Err(UpstreamSaveTableInitError::BufferTooSmall {
            data_id,
            required,
            actual: page.len(),
        });
    }
    let required_alignment = upstream_save_table_init_required_alignment(entry.init_function);
    if !(page.as_ptr() as usize).is_multiple_of(required_alignment) {
        return Err(UpstreamSaveTableInitError::MisalignedBuffer {
            data_id,
            required_alignment,
        });
    }

    match ffi::save_table_initialize_supported(data_id, page.as_mut_ptr()) {
        1 => Ok(()),
        _ => Err(UpstreamSaveTableInitError::UnsupportedInitializer {
            data_id,
            init_function: entry.init_function,
        }),
    }
}

/// Chama as 38 funções sizeFunc originais compiladas para a arquitetura host.
///
/// IDs, ordem, blocos e nomes vêm de gSaveTable e dos enums da revisão
/// fixada de pret/pokeplatinum. Os tamanhos são medidos em execução por C
/// usando as funções originais, não copiados de uma tabela calculada à mão.
pub fn upstream_save_table_entries() -> Result<Vec<UpstreamSaveTableEntry>, UpstreamSaveTableError>
{
    let raw_sizes = ffi::save_table_raw_sizes();
    let mut entries = Vec::with_capacity(UPSTREAM_SAVE_TABLE_ENTRY_COUNT);

    for (index, ((data_id, block_id, size_function, init_function), raw_size)) in
        UPSTREAM_SAVE_TABLE_METADATA
            .iter()
            .copied()
            .zip(raw_sizes)
            .enumerate()
    {
        let raw_size = u32::try_from(raw_size)
            .map_err(|_| UpstreamSaveTableError::SizeDoesNotFitU32 { data_id, raw_size })?;
        entries.push(UpstreamSaveTableEntry {
            data_id,
            block_id,
            size_function,
            init_function,
            raw_size,
        });
        debug_assert_eq!(data_id as usize, index);
    }

    Ok(entries)
}

/// Executa as três sizeFunc distintas usadas pelas seis entradas de gExtraSaveTable.
pub fn upstream_extra_save_table_entries()
-> Result<Vec<UpstreamExtraSaveTableEntry>, UpstreamExtraSaveTableError> {
    let raw_sizes = ffi::extra_save_table_raw_sizes();
    let mut entries = Vec::with_capacity(UPSTREAM_EXTRA_SAVE_TABLE_ENTRY_COUNT);

    for (data_id, sector_offset, size_index, size_function, init_function) in
        UPSTREAM_EXTRA_SAVE_TABLE_METADATA.iter().copied()
    {
        let raw_size = raw_sizes.get(size_index).copied().ok_or(
            UpstreamExtraSaveTableError::SizeFunctionIndexOutOfRange {
                data_id,
                size_index,
                available: raw_sizes.len(),
            },
        )?;
        let raw_size = u32::try_from(raw_size)
            .map_err(|_| UpstreamExtraSaveTableError::SizeDoesNotFitU32 { data_id, raw_size })?;
        entries.push(UpstreamExtraSaveTableEntry {
            data_id,
            sector_offset,
            size_function,
            init_function,
            raw_size,
        });
    }

    Ok(entries)
}

/// Carrega uma entrada extra pelo ID, medindo tamanho e setor da gExtraSaveTable.
///
/// O leitor escolhe a cópia primária/backup e valida o footer original. O
/// arquivo permanece somente em memória; esta função não persiste alterações.
pub fn load_upstream_extra_save_image(
    raw_image: &[u8],
    extra_save_id: u16,
) -> Result<ReconstructedExtraSave, UpstreamExtraSaveLoadError> {
    let entries =
        upstream_extra_save_table_entries().map_err(UpstreamExtraSaveLoadError::Metadata)?;
    let entry = entries
        .into_iter()
        .find(|entry| entry.data_id == extra_save_id)
        .ok_or(UpstreamExtraSaveLoadError::UnknownEntryId {
            requested: extra_save_id,
        })?;

    load_save_extra_image(
        raw_image,
        entry.sector_offset,
        entry.raw_size as usize,
        entry.data_id,
    )
    .map_err(UpstreamExtraSaveLoadError::File)
}

/// Carrega uma entrada espelhada e aplica a recuperação das chaves no MiscSaveBlock.
///
/// Os offsets, o tamanho da entrada e o ID vêm do manifesto gerado a partir de
/// gExtraSaveTable e das sizeFunc C originais. Quando o upstream recupera a
/// cópia antiga ou invalida as chaves, a mesma atualização é aplicada à página
/// MiscSaveBlock fornecida. Nenhum arquivo é gravado.
pub fn load_upstream_extra_save_mirror_image(
    raw_image: &[u8],
    extra_save_id: u16,
    misc_save_page: &mut [u8],
) -> Result<ReconstructedMirrorExtraSave, UpstreamExtraSaveLoadError> {
    let entries =
        upstream_extra_save_table_entries().map_err(UpstreamExtraSaveLoadError::Metadata)?;
    let entry = entries
        .into_iter()
        .find(|entry| entry.data_id == extra_save_id)
        .ok_or(UpstreamExtraSaveLoadError::UnknownEntryId {
            requested: extra_save_id,
        })?;

    let key_state = MiscSaveExtraKeyView::new(misc_save_page)
        .and_then(|view| view.get(extra_save_id))
        .map_err(UpstreamExtraSaveLoadError::MiscKey)?;
    let loaded = load_save_extra_mirror_image(
        raw_image,
        entry.sector_offset,
        entry.raw_size as usize,
        entry.data_id,
        key_state,
    )
    .map_err(UpstreamExtraSaveLoadError::File)?;

    MiscSaveExtraKeyView::new(misc_save_page)
        .and_then(|mut view| view.set(extra_save_id, loaded.report.key_state))
        .map_err(UpstreamExtraSaveLoadError::MiscKey)?;

    Ok(loaded)
}

/// Prepara uma gravação espelhada usando setor e tamanho medidos de gExtraSaveTable.
///
/// O payload precisa ter o tamanho retornado pela sizeFunc C original. A chave
/// nova e o keyFlag são atualizados na página MiscSaveBlock e a imagem retornada
/// contém somente a cópia de destino. A camada de arquivo ainda deve persistir
/// o buffer de forma transacional.
pub fn stage_upstream_extra_save_mirror_image(
    raw_image: &[u8],
    extra_save_id: u16,
    payload: &[u8],
    current_save_counter: u32,
    misc_save_page: &mut [u8],
) -> Result<StagedMirrorExtraSaveImage, UpstreamExtraSaveLoadError> {
    let entries =
        upstream_extra_save_table_entries().map_err(UpstreamExtraSaveLoadError::Metadata)?;
    let entry = entries
        .into_iter()
        .find(|entry| entry.data_id == extra_save_id)
        .ok_or(UpstreamExtraSaveLoadError::UnknownEntryId {
            requested: extra_save_id,
        })?;
    let expected_size = entry.raw_size as usize;
    if payload.len() != expected_size {
        return Err(UpstreamExtraSaveLoadError::File(
            SaveExtraFileError::PayloadSizeMismatch {
                actual: payload.len(),
                expected: expected_size,
            },
        ));
    }

    let key_state = MiscSaveExtraKeyView::new(misc_save_page)
        .and_then(|view| view.get(extra_save_id))
        .map_err(UpstreamExtraSaveLoadError::MiscKey)?;
    let staged = stage_save_extra_mirror_image(
        raw_image,
        entry.sector_offset,
        payload,
        current_save_counter,
        key_state,
        entry.data_id,
    )
    .map_err(UpstreamExtraSaveLoadError::File)?;

    MiscSaveExtraKeyView::new(misc_save_page)
        .and_then(|mut view| view.set(extra_save_id, staged.key_state))
        .map_err(UpstreamExtraSaveLoadError::MiscKey)?;

    Ok(staged)
}

/// Prepara uma entrada extra usando setor e tamanho medidos de gExtraSaveTable.
///
/// O payload precisa ter exatamente o tamanho retornado pela sizeFunc original.
/// A função devolve uma imagem em memória e a ordem de cópias que a camada de
/// arquivo deverá persistir. Ela não altera o arquivo original nem escreve em
/// disco.
pub fn stage_upstream_extra_save_image(
    raw_image: &[u8],
    extra_save_id: u16,
    payload: &[u8],
    current_save_counter: u32,
    active_copy: SaveCopyId,
) -> Result<StagedExtraSaveImage, UpstreamExtraSaveLoadError> {
    let entries =
        upstream_extra_save_table_entries().map_err(UpstreamExtraSaveLoadError::Metadata)?;
    let entry = entries
        .into_iter()
        .find(|entry| entry.data_id == extra_save_id)
        .ok_or(UpstreamExtraSaveLoadError::UnknownEntryId {
            requested: extra_save_id,
        })?;
    let expected_size = entry.raw_size as usize;
    if payload.len() != expected_size {
        return Err(UpstreamExtraSaveLoadError::File(
            SaveExtraFileError::PayloadSizeMismatch {
                actual: payload.len(),
                expected: expected_size,
            },
        ));
    }

    stage_save_extra_image(
        raw_image,
        entry.sector_offset,
        payload,
        current_save_counter,
        active_copy,
        entry.data_id,
    )
    .map_err(UpstreamExtraSaveLoadError::File)
}

/// Constrói o mapa completo de páginas usando os tamanhos das sizeFunc originais.
pub fn build_upstream_save_data_page_map() -> Result<SaveDataPageMap, UpstreamSaveDataPageMapError>
{
    let entries = upstream_save_table_entries().map_err(UpstreamSaveDataPageMapError::Size)?;
    let layout = save_data_layout();
    let specs: Vec<_> = entries
        .iter()
        .map(|entry| SaveTableEntrySpec {
            data_id: entry.data_id,
            block_id: entry.block_id,
            raw_size: entry.raw_size,
        })
        .collect();

    let block_id_count = u8::try_from(layout.constants.block_id_max)
        .map_err(|_| UpstreamSaveDataPageMapError::InvalidConstants)?;
    let sector_size = u32::try_from(layout.constants.sector_size)
        .map_err(|_| UpstreamSaveDataPageMapError::InvalidConstants)?;
    let page_max = u32::try_from(layout.constants.page_max)
        .map_err(|_| UpstreamSaveDataPageMapError::InvalidConstants)?;
    let footer_size = u32::try_from(layout.block_footer.size)
        .map_err(|_| UpstreamSaveDataPageMapError::InvalidConstants)?;

    build_save_data_page_map(&specs, block_id_count, sector_size, page_max, footer_size)
        .map_err(UpstreamSaveDataPageMapError::Map)
}

/// Falhas ao medir a SaveTable real ou calcular seu mapa de páginas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpstreamSaveDataPageMapError {
    /// Uma função sizeFunc não pôde ser representada.
    Size(UpstreamSaveTableError),
    /// Um valor de configuração C medido não cabe no tipo esperado.
    InvalidConstants,
    /// O mapa retornou um erro de validação ou capacidade.
    Map(SaveDataPageMapError),
}

impl Display for UpstreamSaveDataPageMapError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Size(error) => Display::fmt(error, formatter),
            Self::InvalidConstants => {
                formatter.write_str("constantes SaveData medidas fora do intervalo esperado")
            }
            Self::Map(error) => Display::fmt(error, formatter),
        }
    }
}

impl Error for UpstreamSaveDataPageMapError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Size(error) => Some(error),
            Self::Map(error) => Some(error),
            Self::InvalidConstants => None,
        }
    }
}

/// Página com localização relativa ao corpo SaveData em memória.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveTablePage {
    /// ID da entrada na tabela.
    pub page_id: u32,
    /// Tamanho com alinhamento e reserva extra de quatro bytes.
    pub size: u32,
    /// Offset no corpo SaveData.
    pub location: u32,
    /// Checksum da página; inicia em zero como no upstream.
    pub checksum: u16,
    /// Bloco proprietário da página.
    pub block_id: u8,
}

/// Região lógica de um bloco Normal/Boxes no corpo SaveData.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveDataBlockRegion {
    /// ID do bloco.
    pub block_id: u8,
    /// Primeiro setor relativo dentro do conjunto de setores da cópia.
    pub sector_start_pos: u8,
    /// Quantidade de setores ocupados pelo bloco.
    pub sectors_in_use: u8,
    /// Offset lógico do bloco dentro do corpo SaveData.
    pub offset: u32,
    /// Tamanho lógico do bloco, incluindo o footer.
    pub size: u32,
}

/// Mapa de páginas e blocos calculado a partir de tamanhos upstream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveDataPageMap {
    /// Entradas de página ordenadas como em `gSaveTable`.
    pub pages: Vec<SaveTablePage>,
    /// Regiões de bloco ordenadas pelo ID.
    pub blocks: Vec<SaveDataBlockRegion>,
    /// Tamanho lógico combinado de todos os blocos.
    pub total_size: u32,
    /// Total de setores ocupados arredondando cada bloco separadamente.
    pub total_sectors: u32,
    /// Limite usado pela asserção de depuração do upstream.
    pub debug_sector_assertion_limit: u32,
    /// Verdadeiro quando total_sectors excede o limite de GF_ASSERT em builds
    /// com PM_KEEP_ASSERTS. O corpo lógico ainda precisa caber em 32 setores.
    pub debug_sector_assertion_exceeded: bool,
}

/// Constrói `pageInfo` e `blockInfo` seguindo as fórmulas upstream.
///
/// A operação reproduz `SaveTableEntry_BodySize`, `SavePageInfo_Init` e
/// `SaveBlockInfo_Init`. Os tamanhos brutos das funções `sizeFunc` precisam
/// ser fornecidos pelo chamador e verificados contra a revisão de Platinum.
/// Não são estimados pelo Arkeon.
pub fn build_save_data_page_map(
    entries: &[SaveTableEntrySpec],
    block_id_count: u8,
    sector_size: u32,
    page_max: u32,
    footer_size: u32,
) -> Result<SaveDataPageMap, SaveDataPageMapError> {
    if entries.is_empty()
        || block_id_count == 0
        || sector_size == 0
        || page_max == 0
        || footer_size == 0
    {
        return Err(SaveDataPageMapError::InvalidConfiguration);
    }

    let capacity = sector_size
        .checked_mul(page_max)
        .ok_or(SaveDataPageMapError::ArithmeticOverflow)?;

    let mut pages = Vec::with_capacity(entries.len());
    let mut block_page_sizes = vec![0_u32; usize::from(block_id_count)];
    let mut block_present = vec![false; usize::from(block_id_count)];
    let mut total_size = 0_u32;
    let mut previous_block = 0_u8;

    for (index, entry) in entries.iter().enumerate() {
        let expected_id =
            u32::try_from(index).map_err(|_| SaveDataPageMapError::ArithmeticOverflow)?;
        if entry.data_id != expected_id {
            return Err(SaveDataPageMapError::EntryIdMismatch {
                index,
                found: entry.data_id,
                expected: expected_id,
            });
        }

        if entry.block_id >= block_id_count {
            return Err(SaveDataPageMapError::InvalidBlockId {
                entry_index: index,
                found: entry.block_id,
                block_id_count,
            });
        }

        if index > 0 && entry.block_id < previous_block {
            return Err(SaveDataPageMapError::BlockOrderRegression {
                entry_index: index,
                previous: previous_block,
                found: entry.block_id,
            });
        }
        previous_block = entry.block_id;

        // Equivalente a: size += 4 - (size % 4); size += 4.
        // Quando raw_size já é alinhado, o upstream ainda reserva quatro bytes.
        let alignment_padding = 4 - (entry.raw_size % 4);
        let page_size = entry
            .raw_size
            .checked_add(alignment_padding)
            .and_then(|size| size.checked_add(4))
            .ok_or(SaveDataPageMapError::ArithmeticOverflow)?;

        let location = total_size;
        total_size = total_size
            .checked_add(page_size)
            .ok_or(SaveDataPageMapError::ArithmeticOverflow)?;

        let block_index = usize::from(entry.block_id);
        block_page_sizes[block_index] = block_page_sizes[block_index]
            .checked_add(page_size)
            .ok_or(SaveDataPageMapError::ArithmeticOverflow)?;
        block_present[block_index] = true;

        pages.push(SaveTablePage {
            page_id: entry.data_id,
            size: page_size,
            location,
            checksum: 0,
            block_id: entry.block_id,
        });

        let is_last = index + 1 == entries.len();
        let next_block_differs = !is_last && entries[index + 1].block_id != entry.block_id;
        if is_last || next_block_differs {
            total_size = total_size
                .checked_add(footer_size)
                .ok_or(SaveDataPageMapError::ArithmeticOverflow)?;
        }
    }

    for (block_id, present) in block_present.iter().enumerate() {
        if !present {
            return Err(SaveDataPageMapError::MissingBlockEntries {
                block_id: block_id as u8,
            });
        }
    }

    if total_size > capacity {
        return Err(SaveDataPageMapError::LayoutExceedsCapacity {
            required: total_size,
            capacity,
        });
    }

    let mut blocks = Vec::with_capacity(usize::from(block_id_count));
    let mut total_sectors = 0_u32;
    let mut block_offset = 0_u32;

    for block_id in 0..block_id_count {
        let block_size = block_page_sizes[usize::from(block_id)]
            .checked_add(footer_size)
            .ok_or(SaveDataPageMapError::ArithmeticOverflow)?;

        let rounded_size = block_size
            .checked_add(sector_size - 1)
            .ok_or(SaveDataPageMapError::ArithmeticOverflow)?;
        let sectors_in_use = rounded_size / sector_size;

        let sector_start_pos =
            u8::try_from(total_sectors).map_err(|_| SaveDataPageMapError::SectorIndexOverflow {
                block_id,
                sector_index: total_sectors,
            })?;
        let sectors_u8 = u8::try_from(sectors_in_use).map_err(|_| {
            SaveDataPageMapError::SectorCountOverflow {
                block_id,
                sector_count: sectors_in_use,
            }
        })?;

        blocks.push(SaveDataBlockRegion {
            block_id,
            sector_start_pos,
            sectors_in_use: sectors_u8,
            offset: block_offset,
            size: block_size,
        });

        total_sectors = total_sectors
            .checked_add(sectors_in_use)
            .ok_or(SaveDataPageMapError::ArithmeticOverflow)?;
        block_offset = block_offset
            .checked_add(block_size)
            .ok_or(SaveDataPageMapError::ArithmeticOverflow)?;
    }

    if block_offset != total_size {
        return Err(SaveDataPageMapError::InternalLayoutMismatch {
            pages_and_footers_size: total_size,
            blocks_size: block_offset,
        });
    }

    // SaveBlockInfo_Init computes this sector total and checks it with
    // GF_ASSERT(totalSectors <= SAVE_PAGE_MAX). Upstream global/assert.h
    // compiles GF_ASSERT out unless PM_KEEP_ASSERTS is defined. Keep the
    // diagnostic visible without rejecting the release layout: actual
    // contiguous block bytes are already bounded by SAVE_SECTOR_SIZE * page_max
    // through LayoutExceedsCapacity above.
    let debug_sector_assertion_exceeded = total_sectors > page_max;

    Ok(SaveDataPageMap {
        pages,
        blocks,
        total_size,
        total_sectors,
        debug_sector_assertion_limit: page_max,
        debug_sector_assertion_exceeded,
    })
}

/// Erros ao reconstruir o mapa de páginas a partir de tamanhos upstream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveDataPageMapError {
    /// Entrada vazia ou configuração de setores/blocos inválida.
    InvalidConfiguration,
    /// O ID da entrada não corresponde à sua posição na tabela.
    EntryIdMismatch {
        /// Posição na tabela.
        index: usize,
        /// ID encontrado.
        found: u32,
        /// ID exigido pela posição.
        expected: u32,
    },
    /// Uma entrada aponta para um bloco fora do intervalo.
    InvalidBlockId {
        /// Posição da entrada.
        entry_index: usize,
        /// ID encontrado.
        found: u8,
        /// Quantidade total de blocos.
        block_id_count: u8,
    },
    /// As entradas não estão agrupadas por ID de bloco em ordem crescente.
    BlockOrderRegression {
        /// Posição da entrada.
        entry_index: usize,
        /// Bloco anterior.
        previous: u8,
        /// Bloco que regrediu.
        found: u8,
    },
    /// Um dos blocos definidos não possui nenhuma entrada da tabela.
    MissingBlockEntries {
        /// ID do bloco sem entradas.
        block_id: u8,
    },
    /// Alguma operação aritmética ultrapassou seu tipo.
    ArithmeticOverflow,
    /// O corpo combinado excede a capacidade declarada.
    LayoutExceedsCapacity {
        /// Tamanho calculado.
        required: u32,
        /// Capacidade máxima.
        capacity: u32,
    },
    /// O índice inicial de setores não cabe no campo u8 do upstream.
    SectorIndexOverflow {
        /// ID do bloco.
        block_id: u8,
        /// Índice inicial calculado.
        sector_index: u32,
    },
    /// A quantidade de setores não cabe no campo u8 do upstream.
    SectorCountOverflow {
        /// ID do bloco.
        block_id: u8,
        /// Quantidade calculada.
        sector_count: u32,
    },
    /// A soma dos blocos não corresponde às páginas e footers.
    InternalLayoutMismatch {
        /// Soma construída de páginas e footers.
        pages_and_footers_size: u32,
        /// Soma construída dos blocos.
        blocks_size: u32,
    },
}

impl Display for SaveDataPageMapError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidConfiguration => formatter.write_str("configuração de SaveData inválida"),
            Self::EntryIdMismatch {
                index,
                found,
                expected,
            } => write!(
                formatter,
                "ID da entrada SaveTable divergente na posição {index}: {found}, esperado {expected}"
            ),
            Self::InvalidBlockId {
                entry_index,
                found,
                block_id_count,
            } => write!(
                formatter,
                "ID de bloco inválido na entrada {entry_index}: {found}, quantidade de blocos {block_id_count}"
            ),
            Self::BlockOrderRegression {
                entry_index,
                previous,
                found,
            } => write!(
                formatter,
                "ordem de blocos regressiva na entrada {entry_index}: {found} após {previous}"
            ),
            Self::MissingBlockEntries { block_id } => {
                write!(
                    formatter,
                    "nenhuma entrada SaveTable pertence ao bloco {block_id}"
                )
            }
            Self::ArithmeticOverflow => {
                formatter.write_str("overflow ao calcular o mapa de páginas SaveData")
            }
            Self::LayoutExceedsCapacity { required, capacity } => write!(
                formatter,
                "layout SaveData requer {required} bytes, capacidade {capacity}"
            ),
            Self::SectorIndexOverflow {
                block_id,
                sector_index,
            } => write!(
                formatter,
                "índice inicial de setores do bloco {block_id} excede u8: {sector_index}"
            ),
            Self::SectorCountOverflow {
                block_id,
                sector_count,
            } => write!(
                formatter,
                "quantidade de setores do bloco {block_id} excede u8: {sector_count}"
            ),
            Self::InternalLayoutMismatch {
                pages_and_footers_size,
                blocks_size,
            } => write!(
                formatter,
                "mapa SaveData inconsistente: páginas/footers {pages_and_footers_size}, blocos {blocks_size}"
            ),
        }
    }
}

impl Error for SaveDataPageMapError {}

/// Calcula CRC-16/CCITT usado pelo NitroSDK em `MATH_CalcCRC16CCITT`.
///
/// Parâmetros do upstream: polinômio 0x1021, valor inicial 0xFFFF,
/// processamento MSB-first, sem reflexão e sem XOR final.
#[must_use]
pub fn crc16_ccitt(bytes: &[u8]) -> u16 {
    let mut crc = 0xFFFF_u16;
    for &byte in bytes {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            crc = if (crc & 0x8000) != 0 {
                crc.wrapping_shl(1) ^ 0x1021
            } else {
                crc.wrapping_shl(1)
            };
        }
    }
    crc
}

/// Campos estruturais de um footer de bloco Normal/Boxes já verificado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveBlockFooter {
    /// Contador global de gravações.
    pub save_counter: u32,
    /// Contador da gravação deste bloco.
    pub block_counter: u32,
    /// Tamanho lógico do bloco, incluindo o footer.
    pub size: u32,
    /// Assinatura de setor definida pelo NitroSDK.
    pub signature: u32,
    /// Identificador do bloco Normal ou Boxes.
    pub save_block_id: u8,
    /// CRC16 do conteúdo do bloco anterior ao footer.
    pub checksum: u16,
}

impl SaveBlockFooter {
    /// Analisa um bloco já reconstruído para seu tamanho lógico exato e valida
    /// layout, tamanho, assinatura, ID e CRC16 usando o contrato de Platinum.
    ///
    /// A fatia precisa começar no primeiro byte do bloco e terminar no último
    /// byte lógico do footer. Não passe setores com padding nem um arquivo .sav
    /// bruto: a reconstrução dos setores e a seleção da cópia ainda pertencem
    /// ao leitor de SaveData.
    pub fn parse(block_bytes: &[u8], expected_block_id: u8) -> Result<Self, SaveBlockFooterError> {
        let layout = save_data_layout();
        let rust_footer_layout = SaveDataLayoutInfo::rust_struct_layouts().0;
        if layout.block_footer != rust_footer_layout {
            return Err(SaveBlockFooterError::LayoutMismatch {
                c_size: layout.block_footer.size,
                c_alignment: layout.block_footer.alignment,
                rust_size: rust_footer_layout.size,
                rust_alignment: rust_footer_layout.alignment,
            });
        }

        let footer_size = layout.block_footer.size;
        if block_bytes.len() < footer_size {
            return Err(SaveBlockFooterError::BlockTooShort {
                actual: block_bytes.len(),
                required: footer_size,
            });
        }

        let actual_size =
            u32::try_from(block_bytes.len()).map_err(|_| SaveBlockFooterError::BlockTooLarge {
                actual: block_bytes.len(),
            })?;
        let footer_start = block_bytes.len() - footer_size;
        let footer = &block_bytes[footer_start..];

        let save_counter = read_u32_le(footer, layout.block_footer.save_counter_offset).ok_or(
            SaveBlockFooterError::InvalidFieldOffset {
                offset: layout.block_footer.save_counter_offset,
                width: 4,
                footer_size,
            },
        )?;
        let block_counter = read_u32_le(footer, layout.block_footer.block_counter_offset).ok_or(
            SaveBlockFooterError::InvalidFieldOffset {
                offset: layout.block_footer.block_counter_offset,
                width: 4,
                footer_size,
            },
        )?;
        let declared_size = read_u32_le(footer, layout.block_footer.size_offset).ok_or(
            SaveBlockFooterError::InvalidFieldOffset {
                offset: layout.block_footer.size_offset,
                width: 4,
                footer_size,
            },
        )?;
        let signature = read_u32_le(footer, layout.block_footer.signature_offset).ok_or(
            SaveBlockFooterError::InvalidFieldOffset {
                offset: layout.block_footer.signature_offset,
                width: 4,
                footer_size,
            },
        )?;
        let save_block_id = *footer.get(layout.block_footer.save_block_id_offset).ok_or(
            SaveBlockFooterError::InvalidFieldOffset {
                offset: layout.block_footer.save_block_id_offset,
                width: 1,
                footer_size,
            },
        )?;
        let checksum = read_u16_le(footer, layout.block_footer.checksum_offset).ok_or(
            SaveBlockFooterError::InvalidFieldOffset {
                offset: layout.block_footer.checksum_offset,
                width: 2,
                footer_size,
            },
        )?;

        if declared_size != actual_size {
            return Err(SaveBlockFooterError::SizeMismatch {
                declared: declared_size,
                actual: actual_size,
            });
        }

        if signature != layout.constants.sector_signature {
            return Err(SaveBlockFooterError::SignatureMismatch {
                found: signature,
                expected: layout.constants.sector_signature,
            });
        }

        if save_block_id != expected_block_id {
            return Err(SaveBlockFooterError::BlockIdMismatch {
                found: save_block_id,
                expected: expected_block_id,
            });
        }

        let computed_checksum = crc16_ccitt(&block_bytes[..footer_start]);
        if checksum != computed_checksum {
            return Err(SaveBlockFooterError::ChecksumMismatch {
                stored: checksum,
                computed: computed_checksum,
            });
        }

        Ok(Self {
            save_counter,
            block_counter,
            size: declared_size,
            signature,
            save_block_id,
            checksum,
        })
    }
}

fn read_u16_le(bytes: &[u8], offset: usize) -> Option<u16> {
    let end = offset.checked_add(2)?;
    let field = bytes.get(offset..end)?;
    Some(u16::from_le_bytes([field[0], field[1]]))
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Option<u32> {
    let end = offset.checked_add(4)?;
    let field = bytes.get(offset..end)?;
    Some(u32::from_le_bytes([field[0], field[1], field[2], field[3]]))
}

/// Erros de validação estrutural e de checksum do footer de SaveData.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveBlockFooterError {
    /// O layout C do upstream divergiu da representação Rust.
    LayoutMismatch {
        /// Tamanho medido pelo compilador C.
        c_size: usize,
        /// Alinhamento medido pelo compilador C.
        c_alignment: usize,
        /// Tamanho da representação Rust.
        rust_size: usize,
        /// Alinhamento da representação Rust.
        rust_alignment: usize,
    },
    /// O buffer não contém nem mesmo o footer completo.
    BlockTooShort {
        /// Bytes recebidos.
        actual: usize,
        /// Bytes mínimos necessários.
        required: usize,
    },
    /// O tamanho lógico não cabe no campo u32 do upstream.
    BlockTooLarge {
        /// Tamanho recebido.
        actual: usize,
    },
    /// O campo size do footer difere do tamanho da fatia.
    SizeMismatch {
        /// Tamanho informado pelo footer.
        declared: u32,
        /// Tamanho lógico da fatia.
        actual: u32,
    },
    /// A assinatura não corresponde ao valor do NitroSDK.
    SignatureMismatch {
        /// Assinatura lida.
        found: u32,
        /// Assinatura esperada.
        expected: u32,
    },
    /// O ID do footer não corresponde ao bloco esperado.
    BlockIdMismatch {
        /// ID lido.
        found: u8,
        /// ID esperado.
        expected: u8,
    },
    /// O campo excede os limites do footer segundo o layout medido.
    InvalidFieldOffset {
        /// Offset inválido.
        offset: usize,
        /// Largura do campo.
        width: usize,
        /// Tamanho medido do footer.
        footer_size: usize,
    },
    /// CRC16 armazenado diferente do checksum calculado.
    ChecksumMismatch {
        /// CRC16 do footer.
        stored: u16,
        /// CRC16 calculado sobre o bloco antes do footer.
        computed: u16,
    },
}

impl Display for SaveBlockFooterError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::LayoutMismatch {
                c_size,
                c_alignment,
                rust_size,
                rust_alignment,
            } => write!(
                formatter,
                "layout SaveBlockFooter incompatível: C size/alignment {c_size}/{c_alignment}, Rust {rust_size}/{rust_alignment}"
            ),
            Self::BlockTooShort { actual, required } => write!(
                formatter,
                "bloco SaveData truncado: {actual} bytes disponíveis, {required} necessários"
            ),
            Self::BlockTooLarge { actual } => {
                write!(
                    formatter,
                    "bloco SaveData possui {actual} bytes e excede o limite u32"
                )
            }
            Self::SizeMismatch { declared, actual } => write!(
                formatter,
                "tamanho do footer divergente: declarado {declared}, recebido {actual}"
            ),
            Self::SignatureMismatch { found, expected } => write!(
                formatter,
                "assinatura de SaveData inválida: {found:#010x}, esperada {expected:#010x}"
            ),
            Self::BlockIdMismatch { found, expected } => write!(
                formatter,
                "ID de bloco SaveData inválido: {found}, esperado {expected}"
            ),
            Self::InvalidFieldOffset {
                offset,
                width,
                footer_size,
            } => write!(
                formatter,
                "campo de footer fora dos limites: offset {offset}, largura {width}, footer {footer_size}"
            ),
            Self::ChecksumMismatch { stored, computed } => write!(
                formatter,
                "CRC16 de SaveData inválido: armazenado {stored:#06x}, calculado {computed:#06x}"
            ),
        }
    }
}

impl Error for SaveBlockFooterError {}

/// Visualização limitada de uma entrada PlayerSave já isolada pelo leitor de save.
///
/// Não procura a página no arquivo bruto, não valida footers de setores e não
/// substitui o parser de SaveData. Só acessa coins depois que a camada de dados
/// entregar a página correta e o layout C/Rust for confirmado.
pub struct PlayerSaveView<'a> {
    bytes: &'a mut [u8],
    layout: PlayerSaveLayoutInfo,
}

impl<'a> PlayerSaveView<'a> {
    /// Cria uma visualização após conferir ABI C/Rust e o tamanho da página.
    pub fn new(bytes: &'a mut [u8]) -> Result<Self, PlayerSaveViewError> {
        let c_layout = player_save_layout();
        let rust_layout = PlayerSaveLayoutInfo::rust();

        if c_layout != rust_layout {
            return Err(PlayerSaveViewError::LayoutMismatch {
                c_layout,
                rust_layout,
            });
        }

        if bytes.len() < c_layout.size {
            return Err(PlayerSaveViewError::PageTooShort {
                actual: bytes.len(),
                required: c_layout.size,
            });
        }

        Ok(Self {
            bytes,
            layout: c_layout,
        })
    }

    /// Lê o campo coins no formato little-endian do Nintendo DS.
    #[must_use]
    pub fn coin_balance(&self) -> u16 {
        let offset = self.layout.coins_offset;
        u16::from_le_bytes([self.bytes[offset], self.bytes[offset + 1]])
    }

    /// Atualiza somente o campo coins, mantendo os demais bytes da página.
    pub fn set_coin_balance(&mut self, value: u16) -> Result<(), CoinSetError> {
        if value > MAX_COINS {
            return Err(CoinSetError::AboveMaximum {
                requested: u32::from(value),
                maximum: MAX_COINS,
            });
        }

        let offset = self.layout.coins_offset;
        self.bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }
}

/// Erro ao criar uma visualização segura de PlayerSave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerSaveViewError {
    /// O layout medido em C não corresponde à representação Rust.
    LayoutMismatch {
        /// Layout obtido por sizeof/_Alignof/offsetof em C.
        c_layout: PlayerSaveLayoutInfo,
        /// Layout calculado pelo compilador Rust.
        rust_layout: PlayerSaveLayoutInfo,
    },
    /// A fatia não contém uma estrutura PlayerSave completa.
    PageTooShort {
        /// Bytes recebidos.
        actual: usize,
        /// Bytes necessários.
        required: usize,
    },
}

impl Display for PlayerSaveViewError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::LayoutMismatch {
                c_layout,
                rust_layout,
            } => write!(
                formatter,
                "layout PlayerSave incompatível entre C ({c_layout:?}) e Rust ({rust_layout:?})"
            ),
            Self::PageTooShort { actual, required } => write!(
                formatter,
                "página PlayerSave truncada: {actual} bytes disponíveis, {required} necessários"
            ),
        }
    }
}

impl Error for PlayerSaveViewError {}

/// Estado da carteira do jogador, manipulado pelas funções C upstream.
#[derive(Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct CoinCase {
    value: u16,
}

impl CoinCase {
    /// Cria uma carteira vazia usando a função Coins_Init do código original.
    #[must_use]
    pub fn new() -> Self {
        let mut value = 0;
        ffi::init(&mut value);
        Self { value }
    }

    /// Retorna o saldo atual usando a função Coins_GetValue do código original.
    #[must_use]
    pub fn balance(&self) -> u16 {
        ffi::get(&self.value)
    }

    /// Define o saldo após validar o limite documentado pelo jogo.
    ///
    /// A função C original usa GF_ASSERT para valores acima de 50.000.
    /// A API Rust transforma essa pré-condição em um erro explícito.
    pub fn set(&mut self, value: u32) -> Result<(), CoinSetError> {
        if value > u32::from(MAX_COINS) {
            return Err(CoinSetError::AboveMaximum {
                requested: value,
                maximum: MAX_COINS,
            });
        }

        ffi::set(&mut self.value, value);
        Ok(())
    }

    /// Verifica se a adição é permitida pelo contrato original.
    #[must_use]
    pub fn can_add(&self, amount: u16) -> bool {
        ffi::can_add(&self.value, amount)
    }

    /// Executa Coins_Add, preservando exatamente sua semântica de u16.
    pub fn add(&mut self, amount: u16) -> bool {
        ffi::add(&mut self.value, amount)
    }

    /// Executa Coins_Subtract do código original.
    pub fn subtract(&mut self, amount: u16) -> bool {
        ffi::subtract(&mut self.value, amount)
    }
}

impl Default for CoinCase {
    fn default() -> Self {
        Self::new()
    }
}

/// Erro ao tentar definir um saldo acima do limite do jogo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoinSetError {
    /// O valor excede o máximo de moedas permitido pelo jogo.
    AboveMaximum {
        /// Saldo solicitado.
        requested: u32,
        /// Máximo permitido.
        maximum: u16,
    },
}

impl Display for CoinSetError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::AboveMaximum { requested, maximum } => {
                write!(
                    formatter,
                    "saldo {requested} excede o máximo de {maximum} moedas"
                )
            }
        }
    }
}

impl Error for CoinSetError {}

#[allow(unsafe_code)]
mod ffi {
    use super::{PlayerSaveLayoutInfo, SaveDataLayoutInfo};

    unsafe extern "C" {
        fn Coins_Init(coins: *mut u16);
        fn Coins_SetValue(coins: *mut u16, value: u32);
        fn Coins_GetValue(coins: *const u16) -> u16;
        fn Coins_Add(coins: *mut u16, amount: u16) -> i32;
        fn Coins_CanAdd(coins: *const u16, amount: u16) -> i32;
        fn Coins_Subtract(coins: *mut u16, amount: u16) -> i32;

        fn Arkeon_PlayerSave_Size() -> usize;
        fn Arkeon_PlayerSave_Alignment() -> usize;
        fn Arkeon_PlayerSave_Options_Offset() -> usize;
        fn Arkeon_PlayerSave_TrainerInfo_Offset() -> usize;
        fn Arkeon_PlayerSave_Coins_Offset() -> usize;
        fn Arkeon_PlayerSave_PlayTime_Offset() -> usize;
        fn Arkeon_PlayerSave_TrailingPadding_Offset() -> usize;
        fn Arkeon_SaveData_Layout(values: *mut usize);
        fn Arkeon_MiscSaveExtraKey_Layout(values: *mut usize);
        fn Arkeon_SaveTable_RawSizes(values: *mut usize);
        fn Arkeon_SaveTable_InitializeSupported(data_id: u32, page: *mut u8) -> i32;
        #[cfg(test)]
        fn Arkeon_PlayerInit_Probe(player: *const u8) -> i32;
        #[cfg(test)]
        fn Arkeon_MailboxInit_Probe(mailbox: *const u8) -> i32;
        #[cfg(test)]
        fn Arkeon_MiscSaveBlock_Init_Probe(misc_save: *const u8) -> i32;
        #[cfg(test)]
        fn Arkeon_BattleFrontier_Init_Probe(frontier: *const u8) -> i32;
        #[cfg(test)]
        fn Arkeon_UnlockedEasyChatWords_Init_Probe(unlocked_words: *const u8) -> i32;
        #[cfg(test)]
        fn Arkeon_SystemDataClear_Probe(system_data: *const u8) -> i32;
        #[cfg(test)]
        fn Arkeon_SpecialEncounter_Init_Probe(
            encounter: *const u8,
            expected_marsh: u32,
            expected_swarm: u32,
        ) -> i32;
        #[cfg(test)]
        fn Arkeon_Underground_Init_SetVBlankCounter(value: u32) -> u32;
        #[cfg(test)]
        fn Arkeon_Underground_Init_Probe(underground: *const u8, expected_seed: u32) -> i32;
        #[cfg(test)]
        fn Arkeon_PalParkTransfer_Init_Probe(transfer_data: *const u8) -> i32;
        #[cfg(test)]
        fn MTRNG_SetSeed(seed: u32);
        #[cfg(test)]
        fn Arkeon_Pokeplatinum_ResetRngUnitGlobals();
        #[cfg(test)]
        fn Arkeon_Daycare_Init_Layout(values: *mut usize);
        #[cfg(test)]
        fn Arkeon_ImageClips_Init_Layout(values: *mut usize);
        #[cfg(test)]
        fn Arkeon_FieldOverworldState_Init_Layout(values: *mut usize);
        fn Arkeon_ExtraSaveTable_RawSizes(values: *mut usize);
        #[cfg(test)]
        fn Arkeon_SaveTable_OriginalLayout(values: *mut usize);
        fn Arkeon_FSFile_ProbeInlineState(
            top: u32,
            bottom: u32,
            position: u32,
            stat: u32,
            error: u32,
            results: *mut u32,
        );
        fn Arkeon_FSFile_Layout(values: *mut usize);
    }

    pub(super) fn fs_file_wire_layout() -> [usize; 10] {
        let mut values = [0_usize; 10];

        // SAFETY: a fixture C grava exatamente dez valores size_t no array
        // exclusivo fornecido; não recebe nem desreferencia endereços guest.
        unsafe { Arkeon_FSFile_Layout(values.as_mut_ptr()) };

        values
    }

    pub(super) fn fs_file_inline_state(
        top: u32,
        bottom: u32,
        position: u32,
        status: u32,
        result_code: u32,
    ) -> [u32; 9] {
        let mut results = [0_u32; 9];

        // SAFETY: C escreve exatamente nove u32 em um array exclusivo e fixo.
        unsafe {
            Arkeon_FSFile_ProbeInlineState(
                top,
                bottom,
                position,
                status,
                result_code,
                results.as_mut_ptr(),
            )
        };

        results
    }

    pub(super) fn save_table_raw_sizes() -> [usize; super::UPSTREAM_SAVE_TABLE_ENTRY_COUNT] {
        let mut values = [0_usize; super::UPSTREAM_SAVE_TABLE_ENTRY_COUNT];

        // SAFETY: o probe C escreve exatamente 38 size_t, um para cada sizeFunc
        // original validada contra gSaveTable da revisão upstream fixada.
        unsafe { Arkeon_SaveTable_RawSizes(values.as_mut_ptr()) };

        values
    }

    #[cfg(test)]
    pub(super) fn field_overworld_state_init_layout() -> [usize; 7] {
        let mut values = [0_usize; 7];

        // SAFETY: o probe C escreve exatamente sete valores size_t no array exclusivo
        // fornecido e não recebe nem desreferencia ponteiros guest.
        unsafe { Arkeon_FieldOverworldState_Init_Layout(values.as_mut_ptr()) };

        values
    }

    #[cfg(test)]
    pub(super) fn image_clips_init_layout() -> [usize; 13] {
        let mut values = [0_usize; 13];

        // SAFETY: o probe C escreve exatamente treze valores size_t no array exclusivo
        // fornecido e não recebe nem desreferencia ponteiros guest.
        unsafe { Arkeon_ImageClips_Init_Layout(values.as_mut_ptr()) };

        values
    }

    #[cfg(test)]
    pub(super) fn daycare_init_layout() -> [usize; 10] {
        let mut values = [0_usize; 10];

        // SAFETY: o probe C escreve exatamente dez valores size_t no array exclusivo
        // fornecido e não recebe nem desreferencia ponteiros guest.
        unsafe { Arkeon_Daycare_Init_Layout(values.as_mut_ptr()) };

        values
    }

    #[cfg(test)]
    pub(super) fn player_init_probe(player: *const u8) -> bool {
        // SAFETY: the C probe only reads the PlayerSave fields covered by the
        // original measured SaveTable size and the caller holds that page.
        unsafe { Arkeon_PlayerInit_Probe(player) == 1 }
    }

    #[cfg(test)]
    pub(super) fn misc_save_block_init_probe(misc_save: *const u8) -> i32 {
        // SAFETY: o probe C só lê os campos de MiscSaveBlock dentro da página
        // medida pela sizeFunc original do upstream.
        unsafe { Arkeon_MiscSaveBlock_Init_Probe(misc_save) }
    }

    #[cfg(test)]
    pub(super) fn battle_frontier_init_probe(frontier: *const u8) -> bool {
        // SAFETY: o probe C lê os campos BattleFrontierSave dentro da página
        // cujo tamanho é obtido da sizeFunc original.
        unsafe { Arkeon_BattleFrontier_Init_Probe(frontier) == 1 }
    }

    #[cfg(test)]
    pub(super) fn unlocked_easy_chat_words_init_probe(unlocked_words: *const u8) -> bool {
        // SAFETY: o probe C lê os dois u32 de UnlockedEasyChatWords, dentro da
        // página cujo tamanho vem da sizeFunc original, e compara o default inglês.
        unsafe { Arkeon_UnlockedEasyChatWords_Init_Probe(unlocked_words) == 1 }
    }

    #[cfg(test)]
    pub(super) fn mailbox_init_probe(mailbox: *const u8) -> bool {
        // SAFETY: o probe C só lê os 20 Mail contidos na página medida pela
        // sizeFunc original de Mailbox; a página permanece viva durante a chamada.
        unsafe { Arkeon_MailboxInit_Probe(mailbox) == 1 }
    }

    #[cfg(test)]
    pub(super) fn system_data_clear_probe(system_data: *const u8) -> bool {
        // SAFETY: o probe C lê somente o layout SystemData medido na unidade
        // host isolada, dentro da página validada pela sizeFunc original.
        unsafe { Arkeon_SystemDataClear_Probe(system_data) == 1 }
    }

    #[cfg(test)]
    pub(super) fn special_encounter_init_probe(
        encounter: *const u8,
        expected_marsh: u32,
        expected_swarm: u32,
    ) -> bool {
        // SAFETY: o probe C lê a estrutura SpecialEncounter, já inicializada
        // na página de tamanho medido pela sizeFunc original.
        unsafe {
            Arkeon_SpecialEncounter_Init_Probe(encounter, expected_marsh, expected_swarm) == 1
        }
    }

    #[cfg(test)]
    pub(super) fn underground_init_probe(underground: *const u8, expected_seed: u32) -> bool {
        // SAFETY: o probe C compara a página com um objeto Underground zerado
        // que contém somente o seed e o bitfield definido pelo initFunc original.
        unsafe { Arkeon_Underground_Init_Probe(underground, expected_seed) == 1 }
    }

    #[cfg(test)]
    pub(super) fn pal_park_transfer_init_probe(transfer_data: *const u8) -> bool {
        // SAFETY: o probe C compara a página MigratedPokemon inteira com o
        // resultado do Pokemon_Init original aplicado a todos os slots.
        unsafe { Arkeon_PalParkTransfer_Init_Probe(transfer_data) == 1 }
    }

    #[cfg(test)]
    pub(super) struct VBlankCounterGuard {
        previous: u32,
    }

    #[cfg(test)]
    impl Drop for VBlankCounterGuard {
        fn drop(&mut self) {
            // SAFETY: UPSTREAM_GAME_GLOBALS_TEST_LOCK serializa o acesso ao gSystem.
            unsafe { Arkeon_Underground_Init_SetVBlankCounter(self.previous) };
        }
    }

    #[cfg(test)]
    pub(super) fn set_vblank_counter_for_test(value: u32) -> VBlankCounterGuard {
        // SAFETY: chamado somente sob UPSTREAM_GAME_GLOBALS_TEST_LOCK.
        let previous = unsafe { Arkeon_Underground_Init_SetVBlankCounter(value) };
        VBlankCounterGuard { previous }
    }

    #[cfg(test)]
    pub(super) fn seed_mtrng_for_test(seed: u32) {
        // SAFETY: chamado somente sob UPSTREAM_GAME_GLOBALS_TEST_LOCK.
        unsafe { MTRNG_SetSeed(seed) };
    }

    #[cfg(test)]
    pub(super) fn reset_rng_unit_globals_for_test() {
        // SAFETY: chamado somente sob UPSTREAM_GAME_GLOBALS_TEST_LOCK.
        unsafe { Arkeon_Pokeplatinum_ResetRngUnitGlobals() };
    }

    pub(super) fn save_table_initialize_supported(data_id: u32, page: *mut u8) -> i32 {
        // SAFETY: o chamador Rust valida o ID e o comprimento pela sizeFunc
        // original; o dispatcher só chama corpos extraídos e auditados.
        unsafe { Arkeon_SaveTable_InitializeSupported(data_id, page) }
    }

    pub(super) fn extra_save_table_raw_sizes()
    -> [usize; super::UPSTREAM_EXTRA_SAVE_TABLE_SIZE_FUNCTION_COUNT] {
        let mut values = [0_usize; super::UPSTREAM_EXTRA_SAVE_TABLE_SIZE_FUNCTION_COUNT];

        // SAFETY: o probe C escreve exatamente três size_t, um por sizeFunc
        // original distinta validada contra as seis entradas de gExtraSaveTable.
        unsafe { Arkeon_ExtraSaveTable_RawSizes(values.as_mut_ptr()) };

        values
    }

    #[cfg(test)]
    pub(super) fn save_table_original_layout()
    -> [usize; super::UPSTREAM_SAVE_TABLE_LAYOUT_VALUE_COUNT] {
        let mut values = [0_usize; super::UPSTREAM_SAVE_TABLE_LAYOUT_VALUE_COUNT];

        // SAFETY: o harness C escreve 38 registros pageInfo e dois blockInfo,
        // cinco campos size_t por registro, no buffer exclusivo fornecido.
        unsafe { Arkeon_SaveTable_OriginalLayout(values.as_mut_ptr()) };

        values
    }

    pub(super) fn misc_save_extra_key_layout() -> [usize; 12] {
        let mut values = [0_usize; 12];

        // SAFETY: o harness C escreve exatamente 12 size_t de tamanho/offset
        // nos campos medidos a partir de MiscSaveBlock e ExtraSaveKey originais.
        unsafe { Arkeon_MiscSaveExtraKey_Layout(values.as_mut_ptr()) };

        values
    }

    pub(super) fn save_data_layout() -> SaveDataLayoutInfo {
        const VALUE_COUNT: usize = 37;
        let mut values = [0_usize; VALUE_COUNT];

        // SAFETY: C escreve exatamente 37 valores size_t no buffer exclusivo,
        // correspondente ao contrato documentado no probe save_data_layout.c.
        unsafe { Arkeon_SaveData_Layout(values.as_mut_ptr()) };

        let mut i = 0;
        let mut next = || {
            let value = values[i];
            i += 1;
            value
        };

        SaveDataLayoutInfo {
            block_footer: super::SaveBlockFooterLayout {
                size: next(),
                alignment: next(),
                save_counter_offset: next(),
                block_counter_offset: next(),
                size_offset: next(),
                signature_offset: next(),
                save_block_id_offset: next(),
                checksum_offset: next(),
            },
            block_info: super::SaveBlockInfoLayout {
                size: next(),
                alignment: next(),
                save_block_id_offset: next(),
                sector_start_pos_offset: next(),
                sectors_in_use_offset: next(),
                offset_offset: next(),
                size_offset: next(),
            },
            page_info: super::SavePageInfoLayout {
                size: next(),
                alignment: next(),
                page_id_offset: next(),
                size_offset: next(),
                location_offset: next(),
                checksum_offset: next(),
                block_id_offset: next(),
            },
            check_footer: super::SaveCheckFooterLayout {
                size: next(),
                alignment: next(),
                signature_offset: next(),
                save_counter_offset: next(),
                size_offset: next(),
                id_offset: next(),
                checksum_offset: next(),
            },
            constants: super::SaveDataConstants {
                sector_size: next(),
                page_max: next(),
                block_id_max: next(),
                table_entry_max: next(),
                sector_signature: next() as u32,
                secondary_footer_size: next(),
                primary_sector_start: next(),
                backup_sector_start: next(),
            },
        }
    }

    pub(super) fn player_save_layout() -> PlayerSaveLayoutInfo {
        // SAFETY: as funções C consultam somente sizeof, _Alignof e offsetof.
        unsafe {
            PlayerSaveLayoutInfo {
                size: Arkeon_PlayerSave_Size(),
                alignment: Arkeon_PlayerSave_Alignment(),
                options_offset: Arkeon_PlayerSave_Options_Offset(),
                trainer_info_offset: Arkeon_PlayerSave_TrainerInfo_Offset(),
                coins_offset: Arkeon_PlayerSave_Coins_Offset(),
                play_time_offset: Arkeon_PlayerSave_PlayTime_Offset(),
                trailing_padding_offset: Arkeon_PlayerSave_TrailingPadding_Offset(),
            }
        }
    }

    pub(super) fn init(value: &mut u16) {
        // SAFETY: o ponteiro é não nulo, alinhado e exclusivo durante a chamada.
        unsafe { Coins_Init(std::ptr::from_mut(value)) };
    }

    pub(super) fn set(value: &mut u16, amount: u32) {
        // SAFETY: o ponteiro é válido e o wrapper valida amount <= MAX_COINS.
        unsafe { Coins_SetValue(std::ptr::from_mut(value), amount) };
    }

    pub(super) fn get(value: &u16) -> u16 {
        // SAFETY: a implementação upstream apenas lê o valor apontado.
        unsafe { Coins_GetValue(std::ptr::from_ref(value)) }
    }

    pub(super) fn can_add(value: &u16, amount: u16) -> bool {
        // SAFETY: a implementação upstream apenas lê o valor apontado.
        unsafe { Coins_CanAdd(std::ptr::from_ref(value), amount) != 0 }
    }

    pub(super) fn add(value: &mut u16, amount: u16) -> bool {
        // SAFETY: o ponteiro é não nulo, alinhado e exclusivo durante a chamada.
        unsafe { Coins_Add(std::ptr::from_mut(value), amount) != 0 }
    }

    pub(super) fn subtract(value: &mut u16, amount: u16) -> bool {
        // SAFETY: o ponteiro é não nulo, alinhado e exclusivo durante a chamada.
        unsafe { Coins_Subtract(std::ptr::from_mut(value), amount) != 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CoinCase, CoinSetError, FsFileInlineState, MAX_COINS, PlayerSaveLayoutInfo, PlayerSaveView,
        PlayerSaveViewError, SaveBlockFooter, SaveBlockFooterError, SaveDataBlockRegion,
        SaveDataPageMapError, SaveTableEntrySpec, SaveTablePage, build_save_data_page_map,
        crc16_ccitt, player_save_layout, save_data_layout, save_data_layout_matches_rust,
    };

    #[test]
    fn archive_wire_layout_matches_pinned_nitrosdk_v4_profile() {
        use std::mem::{align_of, offset_of, size_of};

        use super::{
            FsArchiveFatWire, FsArchiveFileLinkWire, FsArchiveFntWire, FsArchiveNameWire,
            FsArchivePointerWire, FsArchiveThreadQueueWire, FsArchiveWire,
        };

        assert_eq!(super::FS_ARCHIVE_FLAG_REGISTER, 0x0000_0001);
        assert_eq!(super::FS_ARCHIVE_FLAG_LOADED, 0x0000_0002);
        assert_eq!(super::FS_ARCHIVE_FLAG_TABLE_LOAD, 0x0000_0004);
        assert_eq!(super::FS_ARCHIVE_FLAG_SUSPEND, 0x0000_0008);
        assert_eq!(super::FS_ARCHIVE_FLAG_RUNNING, 0x0000_0010);
        assert_eq!(super::FS_ARCHIVE_FLAG_CANCELING, 0x0000_0020);
        assert_eq!(super::FS_ARCHIVE_FLAG_SUSPENDING, 0x0000_0040);
        assert_eq!(super::FS_ARCHIVE_FLAG_UNLOADING, 0x0000_0080);
        assert_eq!(super::FS_ARCHIVE_FLAG_IS_ASYNC, 0x0000_0100);
        assert_eq!(super::FS_ARCHIVE_FLAG_IS_SYNC, 0x0000_0200);
        assert_eq!(size_of::<FsArchiveNameWire>(), 4);
        assert_eq!(align_of::<FsArchiveNameWire>(), 4);
        assert_eq!(FsArchiveNameWire { bytes: *b"rom\0" }.packed(), 0x006D_6F72);
        assert_eq!(size_of::<FsArchivePointerWire>(), 4);
        assert_eq!(size_of::<FsArchiveThreadQueueWire>(), 8);
        assert_eq!(align_of::<FsArchiveThreadQueueWire>(), 4);
        assert_eq!(size_of::<FsArchiveFileLinkWire>(), 8);
        assert_eq!(size_of::<FsArchiveFatWire>(), 8);
        assert_eq!(size_of::<FsArchiveFntWire>(), 8);

        assert_eq!(size_of::<FsArchiveWire>(), 0x5C);
        assert_eq!(align_of::<FsArchiveWire>(), 4);
        assert_eq!(offset_of!(FsArchiveWire, name), 0x00);
        assert_eq!(offset_of!(FsArchiveWire, next), 0x04);
        assert_eq!(offset_of!(FsArchiveWire, prev), 0x08);
        assert_eq!(offset_of!(FsArchiveWire, sync_q), 0x0C);
        assert_eq!(offset_of!(FsArchiveWire, stat_q), 0x14);
        assert_eq!(offset_of!(FsArchiveWire, flag), 0x1C);
        assert_eq!(offset_of!(FsArchiveWire, list), 0x20);
        assert_eq!(offset_of!(FsArchiveWire, base), 0x28);
        assert_eq!(offset_of!(FsArchiveWire, fat), 0x2C);
        assert_eq!(offset_of!(FsArchiveWire, fat_size), 0x30);
        assert_eq!(offset_of!(FsArchiveWire, fnt), 0x34);
        assert_eq!(offset_of!(FsArchiveWire, fnt_size), 0x38);
        assert_eq!(offset_of!(FsArchiveWire, fat_bak), 0x3C);
        assert_eq!(offset_of!(FsArchiveWire, fnt_bak), 0x40);
        assert_eq!(offset_of!(FsArchiveWire, load_mem), 0x44);
        assert_eq!(offset_of!(FsArchiveWire, read_func), 0x48);
        assert_eq!(offset_of!(FsArchiveWire, write_func), 0x4C);
        assert_eq!(offset_of!(FsArchiveWire, table_func), 0x50);
        assert_eq!(offset_of!(FsArchiveWire, proc), 0x54);
        assert_eq!(offset_of!(FsArchiveWire, proc_flag), 0x58);

        assert_eq!(FsArchivePointerWire::new(0x0200_1000).get(), 0x0200_1000);
    }

    #[test]
    fn fsarchive_wire_encoding_round_trips_without_pointer_casts() {
        use super::{
            FS_ARCHIVE_FLAG_LOADED, FS_ARCHIVE_FLAG_REGISTER, FsArchiveFileLinkWire,
            FsArchiveNameWire, FsArchivePointerWire, FsArchiveThreadQueueWire, FsArchiveWire,
        };

        let wire = FsArchiveWire {
            name: FsArchiveNameWire { bytes: *b"rom\0" },
            next: FsArchivePointerWire::new(0x0200_0004),
            prev: FsArchivePointerWire::new(0x0200_0008),
            sync_q: FsArchiveThreadQueueWire {
                head: FsArchivePointerWire::new(0x0200_0010),
                tail: FsArchivePointerWire::new(0x0200_0014),
            },
            stat_q: FsArchiveThreadQueueWire {
                head: FsArchivePointerWire::new(0x0200_0018),
                tail: FsArchivePointerWire::new(0x0200_001C),
            },
            flag: FS_ARCHIVE_FLAG_REGISTER | FS_ARCHIVE_FLAG_LOADED,
            list: FsArchiveFileLinkWire {
                prev: FsArchivePointerWire::new(0x0200_0020),
                next: FsArchivePointerWire::new(0x0200_0024),
            },
            base: 0,
            fat: 0x1000,
            fat_size: 0x80,
            fnt: 0x2000,
            fnt_size: 0x40,
            fat_bak: 0x1000,
            fnt_bak: 0x2000,
            load_mem: FsArchivePointerWire::new(0),
            read_func: FsArchivePointerWire::new(0x0200_0100),
            write_func: FsArchivePointerWire::new(0x0200_0104),
            table_func: FsArchivePointerWire::new(0x0200_0108),
            proc: FsArchivePointerWire::new(0x0200_010C),
            proc_flag: 0xA5A5_0003,
        };

        let bytes = wire.encode();
        assert_eq!(bytes.len(), super::FS_ARCHIVE_WIRE_SIZE);
        assert_eq!(&bytes[..4], b"rom\0");
        assert_eq!(
            u32::from_le_bytes(bytes[0x2C..0x30].try_into().unwrap()),
            0x1000
        );
        assert_eq!(FsArchiveWire::decode(&bytes), Ok(wire));
    }

    #[test]
    fn fsarchive_wire_decode_rejects_truncated_buffers() {
        use super::{FS_ARCHIVE_WIRE_SIZE, FsArchiveWire, FsArchiveWireError};

        assert_eq!(
            FsArchiveWire::decode(&[0_u8; FS_ARCHIVE_WIRE_SIZE - 1]),
            Err(FsArchiveWireError::BufferTooSmall {
                required: FS_ARCHIVE_WIRE_SIZE,
                available: FS_ARCHIVE_WIRE_SIZE - 1,
            })
        );
    }

    #[test]
    fn fsfile_wire_layout_matches_the_c_host_probe() {
        use std::mem::{align_of, offset_of, size_of};

        use super::{
            FS_FILE_WIRE_SIZE, FsFileArgumentsWire, FsFileLinkWire, FsFilePropertiesWire,
            FsFileThreadQueueWire, FsFileWire, fs_file_wire_layout,
        };

        let c = fs_file_wire_layout();
        assert_eq!(c.size, size_of::<FsFileWire>());
        assert_eq!(c.alignment, align_of::<FsFileWire>());
        assert_eq!(c.link_offset, offset_of!(FsFileWire, link));
        assert_eq!(c.archive_offset, offset_of!(FsFileWire, arc));
        assert_eq!(c.status_offset, offset_of!(FsFileWire, stat));
        assert_eq!(c.command_offset, offset_of!(FsFileWire, command));
        assert_eq!(c.result_offset, offset_of!(FsFileWire, error));
        assert_eq!(c.queue_offset, offset_of!(FsFileWire, queue));
        assert_eq!(c.properties_offset, offset_of!(FsFileWire, prop));
        assert_eq!(c.arguments_offset, offset_of!(FsFileWire, arg));

        assert_eq!(size_of::<FsFileLinkWire>(), 8);
        assert_eq!(size_of::<FsFileThreadQueueWire>(), 8);
        assert_eq!(size_of::<FsFilePropertiesWire>(), 16);
        assert_eq!(size_of::<FsFileArgumentsWire>(), 24);
        assert_eq!(size_of::<FsFileWire>(), FS_FILE_WIRE_SIZE);
        assert_eq!(align_of::<FsFileWire>(), 4);
        assert_eq!(offset_of!(FsFileWire, link), 0x00);
        assert_eq!(offset_of!(FsFileWire, arc), 0x08);
        assert_eq!(offset_of!(FsFileWire, stat), 0x0C);
        assert_eq!(offset_of!(FsFileWire, command), 0x10);
        assert_eq!(offset_of!(FsFileWire, error), 0x14);
        assert_eq!(offset_of!(FsFileWire, queue), 0x18);
        assert_eq!(offset_of!(FsFileWire, prop), 0x20);
        assert_eq!(offset_of!(FsFileWire, arg), 0x30);
    }

    #[test]
    fn fsfile_wire_encoding_round_trips_guest_tokens_and_file_state() {
        use super::{
            FS_FILE_STATUS_IS_FILE, FsFileArgumentsWire, FsFileLinkWire, FsFilePropertiesWire,
            FsFileThreadQueueWire, FsFileWire,
        };

        let wire = FsFileWire {
            link: FsFileLinkWire {
                prev: 0x0200_1000,
                next: 0x0200_2000,
            },
            arc: 0x0200_3000,
            stat: FS_FILE_STATUS_IS_FILE,
            command: 7,
            error: super::FS_FILE_RESULT_SUCCESS,
            queue: FsFileThreadQueueWire {
                head: 0x0200_4000,
                tail: 0x0200_5000,
            },
            prop: FsFilePropertiesWire {
                word0: 42,
                word1: 0x0200_6000,
                word2: 0x0200_6100,
                word3: 0x0200_6020,
            },
            arg: FsFileArgumentsWire {
                words: [0x0200_7000, 16, 16, 0, 0, 0xA5A5_5A5A],
            },
        };

        let bytes = wire.encode();
        assert_eq!(bytes.len(), super::FS_FILE_WIRE_SIZE);
        assert_eq!(
            u32::from_le_bytes(bytes[0x08..0x0C].try_into().unwrap()),
            0x0200_3000
        );
        assert_eq!(
            u32::from_le_bytes(bytes[0x30..0x34].try_into().unwrap()),
            0x0200_7000
        );
        let decoded = FsFileWire::decode(&bytes).expect("FSFile wire completo");
        assert_eq!(decoded, wire);
        assert_eq!(decoded.prop.file_length(), 0x100);
        assert_eq!(decoded.prop.file_position(), 0x20);
    }

    #[test]
    fn fsfile_wire_decode_rejects_truncated_buffers() {
        use super::{FS_FILE_WIRE_SIZE, FsFileWire, FsFileWireError};

        assert_eq!(
            FsFileWire::decode(&[0_u8; FS_FILE_WIRE_SIZE - 1]),
            Err(FsFileWireError::BufferTooSmall {
                required: FS_FILE_WIRE_SIZE,
                available: FS_FILE_WIRE_SIZE - 1,
            })
        );
    }

    #[test]
    fn fsfile_inline_helpers_calculate_length_position_and_status_bits() {
        const BUSY: u32 = 1 << 0;
        const CANCEL: u32 = 1 << 1;
        const SYNC: u32 = 1 << 2;
        const IS_FILE: u32 = 1 << 4;
        let state = super::fs_file_inline_state(
            0x0200_1000,
            0x0200_1080,
            0x0200_1030,
            BUSY | CANCEL | SYNC | IS_FILE,
            0x12,
        );

        assert_eq!(
            state,
            FsFileInlineState {
                length: 0x80,
                position: 0x30,
                busy: true,
                canceling: true,
                succeeded: false,
                is_file: true,
                is_dir: false,
                sync_mode: true,
                result_code: 0x12,
            }
        );
    }

    #[test]
    fn fsfile_inline_helpers_report_success_and_directory_state() {
        const IS_DIR: u32 = 1 << 5;
        let state = super::fs_file_inline_state(10, 18, 14, IS_DIR, 0);

        assert_eq!(state.length, 8);
        assert_eq!(state.position, 4);
        assert!(!state.busy);
        assert!(!state.canceling);
        assert!(state.succeeded);
        assert!(!state.is_file);
        assert!(state.is_dir);
        assert!(!state.sync_mode);
        assert_eq!(state.result_code, 0);
    }

    #[test]
    fn page_map_matches_upstream_alignment_and_block_layout_formula() {
        let entries = [
            SaveTableEntrySpec {
                data_id: 0,
                block_id: 0,
                raw_size: 1,
            },
            SaveTableEntrySpec {
                data_id: 1,
                block_id: 0,
                raw_size: 4,
            },
            SaveTableEntrySpec {
                data_id: 2,
                block_id: 1,
                raw_size: 5,
            },
        ];

        let map =
            build_save_data_page_map(&entries, 2, 0x1000, 32, 20).expect("mapa sintético válido");

        assert_eq!(
            map.pages,
            vec![
                SaveTablePage {
                    page_id: 0,
                    size: 8,
                    location: 0,
                    checksum: 0,
                    block_id: 0,
                },
                SaveTablePage {
                    page_id: 1,
                    size: 12,
                    location: 8,
                    checksum: 0,
                    block_id: 0,
                },
                SaveTablePage {
                    page_id: 2,
                    size: 12,
                    location: 40,
                    checksum: 0,
                    block_id: 1,
                },
            ]
        );

        assert_eq!(
            map.blocks,
            vec![
                SaveDataBlockRegion {
                    block_id: 0,
                    sector_start_pos: 0,
                    sectors_in_use: 1,
                    offset: 0,
                    size: 40,
                },
                SaveDataBlockRegion {
                    block_id: 1,
                    sector_start_pos: 1,
                    sectors_in_use: 1,
                    offset: 40,
                    size: 32,
                },
            ]
        );
        assert_eq!(map.total_size, 72);
        assert_eq!(map.total_sectors, 2);
    }

    #[test]
    fn page_map_rejects_entry_id_mismatch_and_block_order_regression() {
        let bad_id = [
            SaveTableEntrySpec {
                data_id: 1,
                block_id: 0,
                raw_size: 12,
            },
            SaveTableEntrySpec {
                data_id: 1,
                block_id: 1,
                raw_size: 8,
            },
        ];
        assert!(matches!(
            build_save_data_page_map(&bad_id, 2, 0x1000, 32, 20),
            Err(SaveDataPageMapError::EntryIdMismatch { .. })
        ));

        let bad_order = [
            SaveTableEntrySpec {
                data_id: 0,
                block_id: 1,
                raw_size: 12,
            },
            SaveTableEntrySpec {
                data_id: 1,
                block_id: 0,
                raw_size: 8,
            },
        ];
        assert!(matches!(
            build_save_data_page_map(&bad_order, 2, 0x1000, 32, 20),
            Err(SaveDataPageMapError::BlockOrderRegression { .. })
        ));
    }

    #[test]
    fn page_map_rejects_missing_block_entries_and_capacity_overflow() {
        let missing = [SaveTableEntrySpec {
            data_id: 0,
            block_id: 0,
            raw_size: 12,
        }];
        assert_eq!(
            build_save_data_page_map(&missing, 2, 0x1000, 32, 20),
            Err(SaveDataPageMapError::MissingBlockEntries { block_id: 1 })
        );

        let too_large = [
            SaveTableEntrySpec {
                data_id: 0,
                block_id: 0,
                raw_size: 0xFFFF,
            },
            SaveTableEntrySpec {
                data_id: 1,
                block_id: 1,
                raw_size: 0xFFFF,
            },
        ];
        assert!(matches!(
            build_save_data_page_map(&too_large, 2, 0x1000, 32, 20),
            Err(SaveDataPageMapError::LayoutExceedsCapacity { .. })
        ));
    }

    fn synthetic_save_block(block_id: u8) -> Vec<u8> {
        let layout = save_data_layout();
        let footer_layout = layout.block_footer;
        let mut block = (0_u8..48).collect::<Vec<_>>();
        let block_size = block.len() + footer_layout.size;
        let mut footer = vec![0_u8; footer_layout.size];

        let write_u32 = |target: &mut [u8], offset: usize, value: u32| {
            target[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        };
        write_u32(&mut footer, footer_layout.save_counter_offset, 12_345);
        write_u32(&mut footer, footer_layout.block_counter_offset, 67);
        write_u32(&mut footer, footer_layout.size_offset, block_size as u32);
        write_u32(
            &mut footer,
            footer_layout.signature_offset,
            layout.constants.sector_signature,
        );
        footer[footer_layout.save_block_id_offset] = block_id;
        let checksum = crc16_ccitt(&block);
        footer[footer_layout.checksum_offset..footer_layout.checksum_offset + 2]
            .copy_from_slice(&checksum.to_le_bytes());
        block.extend_from_slice(&footer);
        block
    }

    #[test]
    fn nitro_sdk_crc16_ccitt_matches_standard_check_vector() {
        assert_eq!(crc16_ccitt(b"123456789"), 0x29B1);
    }

    #[test]
    fn save_block_footer_accepts_valid_reconstructed_block() {
        let block = synthetic_save_block(0);
        let footer = SaveBlockFooter::parse(&block, 0).expect("footer válido");

        assert_eq!(footer.save_counter, 12_345);
        assert_eq!(footer.block_counter, 67);
        assert_eq!(footer.size as usize, block.len());
        assert_eq!(footer.signature, 0x2006_0623);
        assert_eq!(footer.save_block_id, 0);
        assert_eq!(footer.checksum, crc16_ccitt(&block[..block.len() - 20]));
    }

    #[test]
    fn save_block_footer_rejects_truncated_block() {
        assert_eq!(
            SaveBlockFooter::parse(&[0_u8; 19], 0),
            Err(SaveBlockFooterError::BlockTooShort {
                actual: 19,
                required: 20,
            })
        );
    }

    #[test]
    fn save_block_footer_rejects_declared_size_mismatch() {
        let mut block = synthetic_save_block(0);
        let layout = save_data_layout().block_footer;
        let footer_start = block.len() - layout.size;
        block[footer_start + layout.size_offset..footer_start + layout.size_offset + 4]
            .copy_from_slice(&1_u32.to_le_bytes());

        assert_eq!(
            SaveBlockFooter::parse(&block, 0),
            Err(SaveBlockFooterError::SizeMismatch {
                declared: 1,
                actual: block.len() as u32,
            })
        );
    }

    #[test]
    fn save_block_footer_rejects_wrong_signature_and_block_id() {
        let mut block = synthetic_save_block(0);
        let layout = save_data_layout().block_footer;
        let footer_start = block.len() - layout.size;
        block[footer_start + layout.signature_offset] ^= 0x01;

        assert!(matches!(
            SaveBlockFooter::parse(&block, 0),
            Err(SaveBlockFooterError::SignatureMismatch { .. })
        ));

        let block = synthetic_save_block(1);
        assert_eq!(
            SaveBlockFooter::parse(&block, 0),
            Err(SaveBlockFooterError::BlockIdMismatch {
                found: 1,
                expected: 0,
            })
        );
    }

    #[test]
    fn save_block_footer_rejects_checksum_mismatch() {
        let mut block = synthetic_save_block(0);
        block[0] ^= 0x80;

        assert!(matches!(
            SaveBlockFooter::parse(&block, 0),
            Err(SaveBlockFooterError::ChecksumMismatch { .. })
        ));
    }

    #[test]
    fn save_metadata_c_and_rust_layouts_match() {
        let layout = save_data_layout();
        assert!(save_data_layout_matches_rust(&layout));

        assert_eq!(layout.block_footer.size, 20);
        assert_eq!(layout.block_footer.alignment, 4);
        assert_eq!(layout.block_footer.save_counter_offset, 0);
        assert_eq!(layout.block_footer.block_counter_offset, 4);
        assert_eq!(layout.block_footer.size_offset, 8);
        assert_eq!(layout.block_footer.signature_offset, 12);
        assert_eq!(layout.block_footer.save_block_id_offset, 16);
        assert_eq!(layout.block_footer.checksum_offset, 18);

        assert_eq!(layout.block_info.size, 12);
        assert_eq!(layout.block_info.alignment, 4);
        assert_eq!(layout.block_info.save_block_id_offset, 0);
        assert_eq!(layout.block_info.sector_start_pos_offset, 1);
        assert_eq!(layout.block_info.sectors_in_use_offset, 2);
        assert_eq!(layout.block_info.offset_offset, 4);
        assert_eq!(layout.block_info.size_offset, 8);

        assert_eq!(layout.page_info.size, 16);
        assert_eq!(layout.page_info.alignment, 4);
        assert_eq!(layout.page_info.page_id_offset, 0);
        assert_eq!(layout.page_info.size_offset, 4);
        assert_eq!(layout.page_info.location_offset, 8);
        assert_eq!(layout.page_info.checksum_offset, 12);
        assert_eq!(layout.page_info.block_id_offset, 14);

        assert_eq!(layout.check_footer.size, 16);
        assert_eq!(layout.check_footer.alignment, 4);
        assert_eq!(layout.check_footer.signature_offset, 0);
        assert_eq!(layout.check_footer.save_counter_offset, 4);
        assert_eq!(layout.check_footer.size_offset, 8);
        assert_eq!(layout.check_footer.id_offset, 12);
        assert_eq!(layout.check_footer.checksum_offset, 14);

        assert_eq!(layout.constants.sector_size, 0x1000);
        assert_eq!(layout.constants.page_max, 32);
        assert_eq!(layout.constants.block_id_max, 2);
        assert_eq!(layout.constants.table_entry_max, 38);
        assert_eq!(layout.constants.sector_signature, 0x2006_0623);
        assert_eq!(layout.constants.secondary_footer_size, 8);
        assert_eq!(layout.constants.primary_sector_start, 0);
        assert_eq!(layout.constants.backup_sector_start, 64);
    }

    #[test]
    fn c_headers_and_rust_agree_on_player_save_layout() {
        let layout = player_save_layout();
        assert_eq!(layout, PlayerSaveLayoutInfo::rust());
        assert_eq!(layout.size, 44);
        assert_eq!(layout.alignment, 4);
        assert_eq!(layout.options_offset, 0);
        assert_eq!(layout.trainer_info_offset, 4);
        assert_eq!(layout.coins_offset, 36);
        assert_eq!(layout.play_time_offset, 38);
        assert_eq!(layout.trailing_padding_offset, 42);
    }

    #[test]
    fn player_save_view_reads_and_writes_only_the_coins_field() {
        let layout = player_save_layout();
        let mut page = vec![0xA5; layout.size];
        {
            let mut view = PlayerSaveView::new(&mut page).expect("página PlayerSave completa");

            assert_eq!(view.coin_balance(), 0xA5A5);
            view.set_coin_balance(12_345).expect("saldo válido");
            assert_eq!(view.coin_balance(), 12_345);
        }

        assert_eq!(
            &page[layout.coins_offset..layout.coins_offset + 2],
            &[0x39, 0x30]
        );
        assert_eq!(page[0], 0xA5);
        assert_eq!(page[layout.coins_offset + 2], 0xA5);
    }

    #[test]
    fn player_save_view_rejects_truncated_pages() {
        let mut page = [0_u8; 43];
        assert_eq!(
            PlayerSaveView::new(&mut page).err(),
            Some(PlayerSaveViewError::PageTooShort {
                actual: 43,
                required: 44,
            })
        );
    }

    #[test]
    fn player_save_view_rejects_invalid_balance_without_mutation() {
        let layout = player_save_layout();
        let mut page = vec![0_u8; layout.size];
        let mut view = PlayerSaveView::new(&mut page).expect("página PlayerSave completa");

        view.set_coin_balance(50_000)
            .expect("saldo máximo permitido");
        assert_eq!(
            view.set_coin_balance(50_001),
            Err(CoinSetError::AboveMaximum {
                requested: 50_001,
                maximum: 50_000,
            })
        );
        assert_eq!(view.coin_balance(), 50_000);
    }

    #[test]
    fn initializes_to_zero_through_upstream_function() {
        assert_eq!(CoinCase::new().balance(), 0);
    }

    #[test]
    fn sets_and_reads_balance_through_upstream_functions() {
        let mut coins = CoinCase::new();
        coins.set(12_345).expect("saldo dentro do limite");
        assert_eq!(coins.balance(), 12_345);
    }

    #[test]
    fn rejects_values_above_game_limit_without_mutation() {
        let mut coins = CoinCase::new();
        coins.set(400).expect("saldo inicial");
        let original = coins.balance();

        assert_eq!(
            coins.set(u32::from(MAX_COINS) + 1),
            Err(CoinSetError::AboveMaximum {
                requested: u32::from(MAX_COINS) + 1,
                maximum: MAX_COINS,
            })
        );
        assert_eq!(coins.balance(), original);
    }

    #[test]
    fn can_add_observes_the_game_limit() {
        let mut coins = CoinCase::new();
        coins.set(40_000).expect("saldo dentro do limite");
        assert!(coins.can_add(10_000));
        assert!(!coins.can_add(10_001));
    }

    #[test]
    fn add_saturates_when_the_u16_intermediate_does_not_wrap() {
        let mut coins = CoinCase::new();
        coins.set(49_000).expect("saldo dentro do limite");
        assert!(coins.add(2_000));
        assert_eq!(coins.balance(), MAX_COINS);
    }

    #[test]
    fn preserves_upstream_u16_wrap_before_saturation_check() {
        let mut coins = CoinCase::new();
        coins.set(40_000).expect("saldo dentro do limite");
        assert!(!coins.can_add(30_000));
        assert!(coins.add(30_000));
        assert_eq!(coins.balance(), 4_464);
    }

    #[test]
    fn subtract_rejects_insufficient_balance_and_preserves_state() {
        let mut coins = CoinCase::new();
        coins.set(700).expect("saldo dentro do limite");
        assert!(!coins.subtract(701));
        assert_eq!(coins.balance(), 700);
        assert!(coins.subtract(200));
        assert_eq!(coins.balance(), 500);
    }
}

#[cfg(test)]
fn read_u32_from_payload(payload: &[u8]) -> u32 {
    u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]])
}

#[cfg(test)]
mod misc_save_extra_key_tests {
    use super::{
        ExtraSaveMirrorKeyState, MiscSaveExtraKeyError, MiscSaveExtraKeyView,
        misc_save_extra_key_layout, misc_save_extra_key_layout_matches_rust,
        upstream_save_table_entries,
    };

    #[test]
    fn measures_extra_save_key_layout_against_the_original_misc_save_entry() {
        let layout = misc_save_extra_key_layout();
        assert!(misc_save_extra_key_layout_matches_rust(&layout));
        assert_eq!(layout.key_count, 5);
        assert_eq!(layout.old_key_count, 5);
        assert_eq!(layout.key_flag_count, 5);

        let misc_entry = upstream_save_table_entries()
            .expect("gSaveTable medida")
            .into_iter()
            .find(|entry| entry.data_id == 10)
            .expect("SAVE_TABLE_ENTRY_MISC");
        assert_eq!(misc_entry.size_function, "MiscSaveBlock_SaveSize");
        assert_eq!(misc_entry.raw_size as usize, layout.misc_save_block_size);
    }

    #[test]
    fn reads_and_writes_only_the_five_mirrored_extra_key_slots() {
        let layout = misc_save_extra_key_layout();
        let mut page = vec![0xA5; layout.misc_save_block_size];
        let prefix_before = page[..layout.extra_key_offset].to_vec();
        let extra_key_end = layout.extra_key_offset + layout.extra_key_size;
        let suffix_before = page[extra_key_end..].to_vec();

        {
            let mut view = MiscSaveExtraKeyView::new(&mut page).expect("visão do MiscSaveBlock");
            for extra_save_id in 1..=5 {
                assert_eq!(
                    view.get(extra_save_id).expect("slot espelhado"),
                    ExtraSaveMirrorKeyState {
                        current_key: 0xA5A5_A5A5,
                        old_key: 0xA5A5_A5A5,
                        key_flag: 0xA5,
                    }
                );
            }

            let new_state = ExtraSaveMirrorKeyState {
                current_key: 0x1234_5678,
                old_key: 0x8765_4321,
                key_flag: 1,
            };
            view.set(3, new_state).expect("atualizar ID extra 3");
            assert_eq!(view.get(3).expect("ler ID extra 3"), new_state);
            assert_eq!(
                view.get(2).expect("ID extra 2 preservado"),
                ExtraSaveMirrorKeyState {
                    current_key: 0xA5A5_A5A5,
                    old_key: 0xA5A5_A5A5,
                    key_flag: 0xA5,
                }
            );
            assert_eq!(
                view.get(4).expect("ID extra 4 preservado"),
                ExtraSaveMirrorKeyState {
                    current_key: 0xA5A5_A5A5,
                    old_key: 0xA5A5_A5A5,
                    key_flag: 0xA5,
                }
            );
        }

        assert_eq!(&page[..layout.extra_key_offset], prefix_before.as_slice());
        assert_eq!(&page[extra_key_end..], suffix_before.as_slice());
    }

    #[test]
    fn rejects_hall_of_fame_non_mirror_ids_and_truncated_misc_pages() {
        let layout = misc_save_extra_key_layout();
        let mut page = vec![0_u8; layout.misc_save_block_size];
        let view = MiscSaveExtraKeyView::new(&mut page).expect("MiscSaveBlock completo");
        assert!(matches!(
            view.get(0),
            Err(MiscSaveExtraKeyError::InvalidExtraSaveId { actual: 0 })
        ));
        assert!(matches!(
            view.get(6),
            Err(MiscSaveExtraKeyError::InvalidExtraSaveId { actual: 6 })
        ));

        let mut short = vec![0_u8; layout.misc_save_block_size - 1];
        assert!(matches!(
            MiscSaveExtraKeyView::new(&mut short),
            Err(MiscSaveExtraKeyError::PageTooShort { .. })
        ));
    }
}

#[cfg(test)]
mod upstream_extra_save_table_tests {
    use super::{
        ExtraSaveMirrorKeyState, MiscSaveExtraKeyError, MiscSaveExtraKeyView, SaveCheckFooter,
        SaveCopyId, SaveExtraFileError, SaveExtraLoadResult, UPSTREAM_EXTRA_SAVE_TABLE_ENTRY_COUNT,
        UpstreamExtraSaveLoadError, load_upstream_extra_save_image,
        load_upstream_extra_save_mirror_image, misc_save_extra_key_layout, read_u32_from_payload,
        save_data_layout, stage_upstream_extra_save_image, stage_upstream_extra_save_mirror_image,
        upstream_extra_save_table_entries,
    };

    #[test]
    fn measures_and_maps_all_six_original_extra_save_entries() {
        let entries = upstream_extra_save_table_entries().expect("três sizeFunc originais");
        let expected = [
            (0_u16, 32_u32, "HallOfFame_SaveSize", "HallOfFame_Init"),
            (
                1,
                35,
                "BattleHallWinRecords_SaveSize",
                "BattleHallWinRecords_Init",
            ),
            (2, 36, "BattleRecording_SaveSize", "BattleRecording_Init"),
            (3, 38, "BattleRecording_SaveSize", "BattleRecording_Init"),
            (4, 40, "BattleRecording_SaveSize", "BattleRecording_Init"),
            (5, 42, "BattleRecording_SaveSize", "BattleRecording_Init"),
        ];

        assert_eq!(UPSTREAM_EXTRA_SAVE_TABLE_ENTRY_COUNT, expected.len());
        assert_eq!(entries.len(), expected.len());
        for (entry, (data_id, sector_offset, function_name, init_function)) in
            entries.iter().zip(expected)
        {
            assert_eq!(entry.data_id, data_id);
            assert_eq!(entry.sector_offset, sector_offset);
            assert_eq!(entry.size_function, function_name);
            assert_eq!(entry.init_function, init_function);
            assert!(entry.raw_size > 0, "{function_name} retornou tamanho vazio");
        }
    }

    #[test]
    fn reads_an_extra_save_using_measured_size_and_upstream_sector_offsets() {
        let entry = upstream_extra_save_table_entries()
            .expect("sizeFunc originais")
            .into_iter()
            .next()
            .expect("Hall of Fame extra");
        let payload = vec![0x5A; entry.raw_size as usize];
        let primary = SaveCheckFooter::seal(&payload, 17, entry.data_id).expect("footer primário");
        let backup = SaveCheckFooter::seal(&payload, 16, entry.data_id).expect("footer backup");

        let layout = save_data_layout();
        let entry_size = payload.len() + layout.check_footer.size;
        let sector_size = layout.constants.sector_size;
        let primary_start =
            (layout.constants.primary_sector_start + entry.sector_offset as usize) * sector_size;
        let backup_start =
            (layout.constants.backup_sector_start + entry.sector_offset as usize) * sector_size;
        let required = (primary_start + entry_size).max(backup_start + entry_size);
        let mut raw = vec![0_u8; required];
        raw[primary_start..primary_start + entry_size].copy_from_slice(&primary);
        raw[backup_start..backup_start + entry_size].copy_from_slice(&backup);

        let loaded =
            load_upstream_extra_save_image(&raw, entry.data_id).expect("ler entrada extra");
        assert_eq!(
            loaded.report.selected_copy,
            Some(super::SaveCopyId::Primary)
        );
        assert_eq!(
            loaded.report.footer.map(|footer| footer.save_counter),
            Some(17)
        );
        assert_eq!(loaded.payload, Some(payload));
    }

    #[test]
    fn stages_extra_save_with_the_measured_original_size_and_sector() {
        let entry = upstream_extra_save_table_entries()
            .expect("sizeFunc originais")
            .into_iter()
            .next()
            .expect("Hall of Fame extra");
        let payload = vec![0x73; entry.raw_size as usize];
        let layout = save_data_layout();
        let entry_size = payload.len() + layout.check_footer.size;
        let primary_start = (layout.constants.primary_sector_start + entry.sector_offset as usize)
            * layout.constants.sector_size;
        let backup_start = (layout.constants.backup_sector_start + entry.sector_offset as usize)
            * layout.constants.sector_size;
        let required = (primary_start + entry_size).max(backup_start + entry_size);
        let original = vec![0xE1; required];

        let staged = stage_upstream_extra_save_image(
            &original,
            entry.data_id,
            &payload,
            99,
            SaveCopyId::Primary,
        )
        .expect("estágio da entrada extra");

        assert_eq!(
            staged.write_order,
            [SaveCopyId::Backup, SaveCopyId::Primary]
        );
        assert_eq!(staged.footer.save_counter, 100);
        assert_eq!(staged.footer.id, entry.data_id);
        assert_eq!(original[primary_start], 0xE1);
        assert_eq!(original[backup_start], 0xE1);
        let loaded = load_upstream_extra_save_image(&staged.image, entry.data_id)
            .expect("validar ambas as cópias");
        assert_eq!(loaded.report.selected_copy, Some(SaveCopyId::Primary));
        assert_eq!(loaded.report.footer, Some(staged.footer));
        assert_eq!(loaded.payload, Some(payload));
    }

    #[test]
    fn mirrors_extra_save_end_to_end_using_measured_table_and_misc_keys() {
        let entry = upstream_extra_save_table_entries()
            .expect("sizeFunc originais")
            .into_iter()
            .find(|entry| entry.data_id == 2)
            .expect("entrada My Recordings");
        let layout = save_data_layout();
        let misc_layout = misc_save_extra_key_layout();
        let payload = vec![0x6D; entry.raw_size as usize];
        let entry_size = payload.len() + layout.check_footer.size;
        let block_index = entry.sector_offset as usize;
        let primary_start =
            (layout.constants.primary_sector_start + block_index) * layout.constants.sector_size;
        let backup_start =
            (layout.constants.backup_sector_start + block_index) * layout.constants.sector_size;
        let required = (primary_start + entry_size).max(backup_start + entry_size);
        let original = vec![0xE9; required];
        let mut misc_page = vec![0_u8; misc_layout.misc_save_block_size];
        let initial_keys = ExtraSaveMirrorKeyState {
            current_key: 0x1357_2468,
            old_key: 0x2468_1357,
            key_flag: 0,
        };
        MiscSaveExtraKeyView::new(&mut misc_page)
            .expect("MiscSaveBlock")
            .set(entry.data_id, initial_keys)
            .expect("definir chave inicial");

        let staged = stage_upstream_extra_save_mirror_image(
            &original,
            entry.data_id,
            &payload,
            77,
            &mut misc_page,
        )
        .expect("stage mirror");
        assert_eq!(staged.target_copy, SaveCopyId::Backup);
        assert_eq!(staged.footer.save_counter, 78);
        assert_eq!(staged.footer.id, entry.data_id);
        assert_eq!(original[backup_start], 0xE9);
        assert_eq!(
            MiscSaveExtraKeyView::new(&mut misc_page)
                .expect("MiscSaveBlock atualizado")
                .get(entry.data_id)
                .expect("chaves atualizadas"),
            staged.key_state
        );

        let loaded =
            load_upstream_extra_save_mirror_image(&staged.image, entry.data_id, &mut misc_page)
                .expect("load mirror após staging");
        assert_eq!(loaded.report.result, SaveExtraLoadResult::Ok);
        assert_eq!(loaded.report.selected_copy, Some(SaveCopyId::Backup));
        assert!(!loaded.report.is_old);
        assert_eq!(
            loaded.payload.as_deref().map(read_u32_from_payload),
            Some(staged.new_key)
        );
        assert_eq!(loaded.report.key_state, staged.key_state);
    }

    #[test]
    fn mirror_bridge_rejects_hall_of_fame_and_keeps_misc_page_unchanged_on_size_error() {
        let misc_layout = misc_save_extra_key_layout();
        let mut misc_page = vec![0xA3; misc_layout.misc_save_block_size];
        let before = misc_page.clone();
        assert!(matches!(
            load_upstream_extra_save_mirror_image(&[], 0, &mut misc_page),
            Err(UpstreamExtraSaveLoadError::MiscKey(
                MiscSaveExtraKeyError::InvalidExtraSaveId { actual: 0 }
            ))
        ));
        assert_eq!(misc_page, before);
    }

    #[test]
    fn refuses_payloads_that_disagree_with_the_original_size_function() {
        let entry = upstream_extra_save_table_entries()
            .expect("sizeFunc originais")
            .into_iter()
            .next()
            .expect("Hall of Fame extra");
        assert!(matches!(
            stage_upstream_extra_save_image(
                &[],
                entry.data_id,
                &[],
                10,
                SaveCopyId::Primary
            ),
            Err(super::UpstreamExtraSaveLoadError::File(
                SaveExtraFileError::PayloadSizeMismatch {
                    actual: 0,
                    expected
                }
            )) if expected == entry.raw_size as usize
        ));
    }

    #[test]
    fn rejects_unknown_extra_save_ids_before_accessing_the_image() {
        assert!(matches!(
            load_upstream_extra_save_image(&[], u16::MAX),
            Err(super::UpstreamExtraSaveLoadError::UnknownEntryId {
                requested: u16::MAX
            })
        ));
    }
}

/// Contador VBlank determinístico para o teste isolado de GameRecords_Init.
/// Serializa testes que compartilham globais mutáveis originais de Platinum (RNG e System).
#[cfg(test)]
pub(crate) static UPSTREAM_GAME_GLOBALS_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Retorna o contador fixo usado pela fixture isolada de GameRecords_Init.
#[cfg(test)]
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn OS_GetVBlankCount() -> u32 {
    0x42
}

#[cfg(test)]
#[repr(C)]
struct TestNitroRtcDate {
    year: u32,
    month: u32,
    day: u32,
    week: i32,
}

#[cfg(test)]
#[repr(C)]
struct TestNitroRtcTime {
    hour: u32,
    minute: u32,
    second: u32,
}

#[cfg(test)]
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
unsafe extern "C" fn GetCurrentDateTime(date: *mut TestNitroRtcDate, time: *mut TestNitroRtcTime) {
    if date.is_null() || time.is_null() {
        return;
    }
    // SAFETY: the original C initializer provides writable Nitro RTC buffers.
    unsafe {
        date.write(TestNitroRtcDate {
            year: 26,
            month: 12,
            day: 7,
            week: 1,
        });
        time.write(TestNitroRtcTime {
            hour: 12,
            minute: 34,
            second: 56,
        });
    }
}

#[cfg(test)]
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
unsafe extern "C" fn RTC_ConvertDateToDay(date: *const TestNitroRtcDate) -> i32 {
    if date.is_null() {
        return -1;
    }
    // SAFETY: the original C initializer passes a readable RTCDate.
    let date = unsafe { date.read() };
    if date.year >= 100
        || !(1..=12).contains(&date.month)
        || !(1..=31).contains(&date.day)
        || !(0..7).contains(&date.week)
    {
        return -1;
    }
    const MONTH_START: [u32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let mut days = date.day - 1 + MONTH_START[(date.month - 1) as usize];
    if date.month >= 3 && date.year % 4 == 0 {
        days += 1;
    }
    days += date.year * 365 + date.year.div_ceil(4);
    days as i32
}

#[cfg(test)]
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
unsafe extern "C" fn RTC_ConvertDateTimeToSecond(
    date: *const TestNitroRtcDate,
    time: *const TestNitroRtcTime,
) -> i64 {
    if date.is_null() || time.is_null() {
        return -1;
    }
    // SAFETY: the original C initializer passes readable RTCDate/RTCTime.
    let (date, time) = unsafe { (date.read(), time.read()) };
    if date.year >= 100
        || !(1..=12).contains(&date.month)
        || !(1..=31).contains(&date.day)
        || !(0..7).contains(&date.week)
        || time.hour > 23
        || time.minute > 59
        || time.second > 59
    {
        return -1;
    }
    const MONTH_START: [u32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let mut days = date.day - 1 + MONTH_START[(date.month - 1) as usize];
    if date.month >= 3 && date.year % 4 == 0 {
        days += 1;
    }
    days += date.year * 365 + date.year.div_ceil(4);
    i64::from(days) * 86_400
        + i64::from(time.hour) * 3_600
        + i64::from(time.minute) * 60
        + i64::from(time.second)
}

#[cfg(test)]
mod upstream_save_table_tests {
    use super::{
        UPSTREAM_SAVE_TABLE_ENTRY_COUNT, UPSTREAM_SAVE_TABLE_SUPPORTED_INIT_COUNT,
        UPSTREAM_SAVE_TABLE_SUPPORTED_INIT_IDS, UpstreamSaveTableInitError,
        build_upstream_save_data_page_map, crc16_ccitt,
        initialize_supported_upstream_save_table_entry, save_data_layout,
        save_data_layout_matches_rust, upstream_save_table_entries,
    };

    #[test]
    fn original_self_contained_initializers_execute_with_page_bounds() {
        let _rng_guard = crate::UPSTREAM_GAME_GLOBALS_TEST_LOCK
            .lock()
            .expect("lock global de RNG Platinum");
        let entries = upstream_save_table_entries().expect("38 sizeFunc originais");
        const DWC_TEST_USER_ID: u64 = 0x12345_6789ab;
        const DWC_TEST_PLAYER_ID: u32 = 0x1020_3040;
        let _dwc_identity = crate::dwc_user_data::DwcUserDataThreadBinding::bind(
            DWC_TEST_USER_ID,
            DWC_TEST_PLAYER_ID,
        )
        .expect("identidade pseudo DWC local válida");
        let expected = [
            (0_u32, "SystemData_Clear"),
            (1_u32, "Player_Init"),
            (2_u32, "Party_Init"),
            (3, "Bag_Init"),
            (4, "VarsFlags_Init"),
            (5, "Poketch_Init"),
            (6, "FieldOverworldState_Init"),
            (7, "Pokedex_Init"),
            (8, "Daycare_Init"),
            (9, "PalPad_Init"),
            (10, "MiscSaveBlock_Init"),
            (11, "FieldOverworldSave_Init"),
            (12, "Underground_Init"),
            (13, "RegulationBattles_Init"),
            (14, "ImageClips_Init"),
            (15, "Mailbox_Init"),
            (16, "PoffinCase_Init"),
            (17, "RecordMixedRNG_Init"),
            (18, "Journal_Init10"),
            (19, "TrainerCaseSaveData_Init"),
            (20, "GameRecords_Init"),
            (21, "SealCase_Init"),
            (22, "ChatotCry_Init"),
            (23, "BattleFrontier_Init"),
            (24, "Ribbons_Init"),
            (25, "SpecialEncounter_Init"),
            (26, "GlobalTrade_Init"),
            (27, "TVBroadcast_Init"),
            (28, "Rankings_Init"),
            (29, "WiFiList_Init"),
            (30, "WiFiHistory_Init"),
            (31, "MysteryGift_Init"),
            (32, "PalParkTransfer_Init"),
            (33, "LinkContestRecords_Init"),
            (34, "UnlockedEasyChatWords_Init"),
            (35, "Email_Init"),
            (36, "WiFiPlazaQuestion_Init"),
            (37, "PCBoxes_Init"),
        ];

        assert_eq!(UPSTREAM_SAVE_TABLE_SUPPORTED_INIT_COUNT, expected.len());
        assert_eq!(
            UPSTREAM_SAVE_TABLE_SUPPORTED_INIT_IDS,
            expected.map(|(data_id, _)| data_id)
        );

        #[repr(align(8))]
        struct AlignedSavePage([u8; 65_536]);

        for (data_id, init_function) in expected {
            let entry = entries
                .iter()
                .find(|entry| entry.data_id == data_id)
                .expect("entrada SaveTable presente");
            assert_eq!(entry.init_function, init_function);
            if data_id == 37 {
                // PCBoxes_Init is exercised by the engine integration fixture,
                // which binds real host heap/NitroFS/SaveData services around
                // the original body. It must not run in this isolated harness.
                continue;
            }
            let body_size = entry.raw_size as usize;
            assert!(
                body_size + 16 <= 65_536,
                "{init_function} excede a arena de teste: {body_size} bytes"
            );
            let mut storage = AlignedSavePage([0xA5; 65_536]);
            let page = &mut storage.0[..body_size + 16];
            if matches!(
                data_id,
                5 | 6 | 10 | 14 | 15 | 23 | 27 | 28 | 30 | 31 | 33 | 34 | 35
            ) {
                // Os initFuncs sem checksum recebem a página zerada apenas
                // até rawSize. Os sete initFuncs com checksum também recebem
                // a palavra alinhada reservada ao CRC16, sem tocar no canário.
                let clear_size = if matches!(data_id, 27 | 28 | 30 | 31 | 33 | 34 | 35) {
                    let checksum_offset = body_size + 4 - (body_size % 4);
                    checksum_offset + 4
                } else {
                    body_size
                };
                page[..clear_size].fill(0);
            }

            if data_id == 25 {
                super::ffi::seed_mtrng_for_test(5489);
            }
            let _vblank_guard =
                (data_id == 12).then(|| super::ffi::set_vblank_counter_for_test(0x42));

            initialize_supported_upstream_save_table_entry(data_id, page)
                .expect("executar initFunc original");

            if data_id == 29 {
                let user_data = &page[..64];
                assert!(
                    crate::dwc_user_data::validate_user_data(user_data),
                    "WiFiList_Init deve criar DWCUserData com CRC32 Nitro válido"
                );
                assert!(
                    !crate::dwc_user_data::user_data_is_dirty(user_data),
                    "sub_02039034 deve limpar DWC_ACC_USERDATA_DIRTY após criar o registro"
                );
                assert_eq!(
                    u32::from_le_bytes(user_data[0..4].try_into().expect("size DWC")),
                    64
                );
                assert_eq!(
                    u32::from_le_bytes(user_data[4..8].try_into().expect("pseudo id")),
                    (((DWC_TEST_USER_ID >> 32) as u32) & 0x7ff) | (1 << 11),
                    "o ID pseudo deve preservar os 11 bits altos e o tipo LOGIN_ID"
                );
                assert_eq!(
                    u32::from_le_bytes(user_data[8..12].try_into().expect("pseudo user id")),
                    DWC_TEST_USER_ID as u32
                );
                assert_eq!(
                    u32::from_le_bytes(user_data[12..16].try_into().expect("pseudo player id")),
                    DWC_TEST_PLAYER_ID
                );
                assert_eq!(
                    u32::from_le_bytes(user_data[36..40].try_into().expect("gamecode")),
                    0x4144_414A,
                    "WiFiList_Init deve manter o gamecode ADAJ original"
                );

                const FRIEND_ENTRIES_OFFSET: usize = 0x1C0;
                const FRIEND_ENTRY_SIZE: usize = 0x38;
                assert!(
                    page[64..FRIEND_ENTRIES_OFFSET]
                        .iter()
                        .all(|byte| *byte == 0),
                    "WiFiList_Init deve zerar os 32 registros DWCFriendData"
                );
                for friend_index in 0..32 {
                    let start = FRIEND_ENTRIES_OFFSET + friend_index * FRIEND_ENTRY_SIZE;
                    let entry = &page[start..start + FRIEND_ENTRY_SIZE];
                    assert_eq!(&entry[0..2], &[0xFF, 0xFF]);
                    assert_eq!(&entry[0x10..0x12], &[0xFF, 0xFF]);
                    assert_eq!(entry[0x2E], 2);
                    for (byte_offset, byte) in entry.iter().enumerate() {
                        if !matches!(byte_offset, 0 | 1 | 16 | 17 | 0x2E) {
                            assert_eq!(
                                *byte, 0,
                                "WiFiList_Init deve zerar os campos não sentinela da entrada {friend_index}"
                            );
                        }
                    }
                }
                assert!(
                    page[body_size..].iter().all(|byte| *byte == 0xA5),
                    "WiFiList_Init não pode escrever além da página SaveTable"
                );
            }

            if data_id == 10 {
                assert_eq!(
                    super::ffi::misc_save_block_init_probe(page.as_ptr()),
                    0,
                    "MiscSaveBlock_Init deve restaurar os sentinelas originais de berries, nomes, Easy Chat e chaves"
                );
            }

            if data_id == 23 {
                assert!(
                    super::ffi::battle_frontier_init_probe(page.as_ptr()),
                    "BattleFrontier_Init deve inicializar o recorde Wi-Fi e as quatro frases Easy Chat com os valores originais"
                );
                assert!(
                    page[body_size..].iter().all(|byte| *byte == 0xA5),
                    "BattleFrontier_Init não pode escrever além da página SaveTable"
                );
            }

            if matches!(data_id, 27 | 28 | 30 | 31 | 33 | 34 | 35) {
                // SaveData_SetChecksum usa o alinhamento estrito do tamanho
                // original, depois grava o CRC16 nos quatro bytes finais.
                let checksum_offset = body_size + 4 - (body_size % 4);
                let expected_checksum = crc16_ccitt(&page[..checksum_offset]);
                let stored_checksum = u16::from_le_bytes(
                    page[checksum_offset..checksum_offset + 2]
                        .try_into()
                        .expect("palavra de checksum presente"),
                );
                assert_eq!(
                    stored_checksum, expected_checksum,
                    "initFunc {init_function} deve gravar o CRC16 na posição original"
                );
                assert!(
                    page[checksum_offset + 2..checksum_offset + 4]
                        .iter()
                        .all(|byte| *byte == 0),
                    "os dois bytes restantes da palavra de checksum devem permanecer zerados"
                );
            }

            if data_id == 1 {
                assert!(
                    super::ffi::player_init_probe(page.as_ptr()),
                    "Player_Init deve aplicar os padrões originais de opções, TrainerInfo, moedas e tempo"
                );
            } else if data_id == 0 {
                assert!(
                    super::ffi::system_data_clear_probe(page.as_ptr()),
                    "SystemData_Clear deve zerar os campos do save e inicializar GameTime pelo RTC"
                );
            } else if data_id == 25 {
                assert!(
                    super::ffi::special_encounter_init_probe(
                        page.as_ptr(),
                        3_499_211_612,
                        581_869_302,
                    ),
                    "SpecialEncounter_Init deve consumir duas saídas do MT19937 original e inicializar todos os campos"
                );
                super::ffi::reset_rng_unit_globals_for_test();
            } else if data_id == 12 {
                let encoded_date_and_time = (((26_u64 * 32 + 12) * 32 + 7) * 32 + 12) * 32 + 34;
                let expected_seed = (encoded_date_and_time * 32 + 56 + 0x42) as u32;
                assert!(
                    super::ffi::underground_init_probe(page.as_ptr(), expected_seed),
                    "Underground_Init deve zerar o bloco e combinar RTC e VBlank originais no randomSeed"
                );
            } else if data_id == 32 {
                assert!(
                    super::ffi::pal_park_transfer_init_probe(page.as_ptr()),
                    "PalParkTransfer_Init deve zerar o histórico e inicializar os seis Pokémon com o Pokemon_Init original"
                );
                assert!(
                    page[body_size..].iter().all(|byte| *byte == 0xA5),
                    "PalParkTransfer_Init não pode escrever além da página SaveTable"
                );
            } else if data_id == 15 {
                assert!(
                    super::ffi::mailbox_init_probe(page.as_ptr()),
                    "Mailbox_Init deve limpar os 20 slots e aplicar os sentinelas originais de Mail"
                );
            } else if data_id == 16 {
                for poffin in page[..body_size].as_chunks::<8>().0 {
                    assert_eq!(poffin[0], 30, "Poffin vazio deve usar TYPE_NONE");
                    assert!(
                        poffin[1..].iter().all(|byte| *byte == 0),
                        "atributos do Poffin vazio devem ser zerados"
                    );
                }
            } else if data_id == 19 {
                for badge in page[..32].as_chunks::<4>().0 {
                    assert_eq!(
                        i32::from_le_bytes(*badge),
                        140,
                        "TrainerCaseSaveData deve aplicar o polimento normal aos oito emblemas"
                    );
                }
                assert!(
                    page[32..body_size].iter().all(|byte| *byte == 0),
                    "assinatura do Trainer Case começa zerada"
                );
            } else if data_id == 9 {
                let pal_pad_stride = body_size / 16;
                assert_eq!(body_size % 16, 0);
                for pal_pad in page[..body_size].chunks_exact(pal_pad_stride) {
                    assert_eq!(
                        &pal_pad[..2],
                        &[0xFF, 0xFF],
                        "PalPad_Init deve gravar CHAR_EOS no início de cada nome"
                    );
                    assert!(
                        pal_pad[2..].iter().all(|byte| *byte == 0),
                        "PalPad_Init deve zerar os demais campos de cada entrada"
                    );
                }
            } else if data_id == 36 {
                assert_eq!(
                    body_size % 4,
                    0,
                    "WiFiPlazaQuestion usa preenchimento por palavra"
                );
                let mut sentinel_words = 0;
                for word in page[..body_size].as_chunks::<4>().0 {
                    if word.iter().all(|byte| *byte == 0xFF) {
                        sentinel_words += 1;
                    } else {
                        assert!(
                            word.iter().all(|byte| *byte == 0),
                            "WiFiPlazaQuestion_Init deve zerar os demais campos"
                        );
                    }
                }
                assert_eq!(
                    sentinel_words, 1,
                    "WiFiPlazaQuestion_Init deve inicializar questionNumber com 0xFFFFFFFF"
                );
            } else if data_id == 7 {
                assert_eq!(
                    u32::from_le_bytes(page[0..4].try_into().unwrap()),
                    0xBEEF_CAFE,
                    "Pokedex_Init deve gravar o magic original"
                );
                assert_eq!(
                    &page[64..68],
                    &[0, 0, 0, 0xFF],
                    "Pokedex_Init deve marcar os quatro slots Deoxys na matriz caught"
                );
                assert_eq!(
                    &page[128..132],
                    &[0, 0, 0, 0xFF],
                    "Pokedex_Init deve marcar os quatro slots Deoxys na matriz seen"
                );
            } else if data_id == 28 {
                const RANKING_STATS: usize = 13;
                const RANKING_MODES: usize = 2;
                const RANKING_ENTRIES_PER_LIST: usize = 6;
                const RANKING_ENTRY_SIZE: usize = 24;
                let (entries, remainder) = page[..body_size].as_chunks::<RANKING_ENTRY_SIZE>();
                assert!(
                    remainder.is_empty(),
                    "tamanho de Rankings deve ser múltiplo de 24"
                );
                assert_eq!(
                    entries.len(),
                    RANKING_STATS * RANKING_MODES * RANKING_ENTRIES_PER_LIST,
                    "Rankings deve conter 13 estatísticas, dois modos e seis entradas por lista"
                );
                for entry in entries {
                    assert_eq!(
                        &entry[..8],
                        &[0; 8],
                        "seed e recordValue devem começar zerados"
                    );
                    assert_eq!(
                        &entry[8..],
                        &[0xFF; 16],
                        "RankingEntry_Clear deve preencher o nome completo com CHAR_EOS"
                    );
                }
            } else if data_id == 34 {
                assert_eq!(body_size, 8, "UnlockedEasyChatWords contém dois u32");
                assert!(
                    super::ffi::unlocked_easy_chat_words_init_probe(page.as_ptr()),
                    "UnlockedEasyChatWords_Init deve desbloquear o greeting inglês original"
                );
            } else if data_id == 35 {
                assert_eq!(
                    body_size, 0x40,
                    "Email_SaveSize deve preservar o layout original"
                );
                assert!(
                    page[..0x34].iter().all(|byte| *byte == 0),
                    "Email_Init deve limpar endereço e padding"
                );
                assert_eq!(
                    &page[0x34..0x38],
                    &1_u32.to_le_bytes(),
                    "Email_Init deve marcar o campo unk_34 como inicializado"
                );
                assert!(
                    page[0x38..body_size].iter().all(|byte| *byte == 0),
                    "os campos restantes do Email devem começar zerados"
                );
            } else if data_id == 20 {
                assert!(
                    body_size >= 8,
                    "GameRecords deve conter records e EncodingSeed"
                );
                let seed_offset = body_size - 4;
                assert_eq!(
                    &page[..4],
                    &[0, 0, 0, 0],
                    "RECORD_STEPS permanece zerado antes da codificação"
                );
                assert_eq!(
                    u16::from_le_bytes(page[seed_offset..seed_offset + 2].try_into().unwrap()),
                    0,
                    "GameRecords_Init deve calcular byteSum sobre os registros inicialmente zerados"
                );
                assert_eq!(
                    u16::from_le_bytes(page[seed_offset + 2..seed_offset + 4].try_into().unwrap()),
                    0x4242,
                    "GameRecords_Init deve derivar modifier do OS_GetVBlankCount"
                );
                let initial_seed = 0x4242_0000_u32
                    .wrapping_mul(1_103_515_245)
                    .wrapping_add(24_691);
                assert_eq!(
                    u16::from_le_bytes(page[4..6].try_into().unwrap()),
                    (initial_seed >> 16) as u16,
                    "GameRecords_Init deve usar o LCRNG original para codificar os registros"
                );
                assert!(
                    page[body_size..].iter().all(|byte| *byte == 0xA5),
                    "GameRecords_Init não pode escrever além da página SaveTable"
                );
            } else if data_id == 17 {
                const RECORD_MIXED_RNG_SIZE: usize = 44;
                assert_eq!(body_size % RECORD_MIXED_RNG_SIZE, 0);
                let (records, remainder) = page[..body_size].as_chunks::<RECORD_MIXED_RNG_SIZE>();
                assert!(
                    remainder.is_empty(),
                    "RecordMixedRNG_Init não pode deixar bytes residuais"
                );
                for record in records {
                    assert_eq!(
                        &record[..2],
                        &[0xFF, 0xFF],
                        "RecordMixedRNG_Init deve terminar o nome do grupo com CHAR_EOS"
                    );
                    assert_eq!(
                        &record[16..18],
                        &[0xFF, 0xFF],
                        "RecordMixedRNG_Init deve terminar o nome do jogador com CHAR_EOS"
                    );
                    assert!(
                        record[2..16].iter().all(|byte| *byte == 0)
                            && record[18..].iter().all(|byte| *byte == 0),
                        "RecordMixedRNG_Init deve zerar os demais campos de cada registro"
                    );
                }
            } else if data_id == 6 {
                let layout = super::ffi::field_overworld_state_init_layout();
                assert_eq!(
                    layout[0], body_size,
                    "FieldOverworldState_Size deve corresponder ao layout C original"
                );
                assert_eq!(
                    layout[1], 4,
                    "FieldOverworldState deve preservar alinhamento C de quatro bytes"
                );
                let warp_id = layout[2];
                let history = layout[3];
                let history_size = layout[4];
                let player_data = layout[5];
                let player_data_size = layout[6];

                assert!(warp_id + 2 <= body_size);
                assert!(history + history_size <= body_size);
                assert!(player_data + player_data_size <= body_size);
                assert_eq!(
                    u16::from_le_bytes(page[warp_id..warp_id + 2].try_into().unwrap()),
                    1,
                    "FieldOverworldState_Init deve usar o warp padrão original"
                );
                assert!(
                    page[history..history + history_size]
                        .iter()
                        .all(|byte| *byte == 0),
                    "OverworldMapHistory_Clear deve limpar histórico e coordenadas"
                );
                assert!(
                    page[player_data..player_data + player_data_size]
                        .iter()
                        .all(|byte| *byte == 0),
                    "PlayerData_Init deve zerar cyclingGear, runningShoes e playerState"
                );
                assert!(
                    page[..body_size].iter().enumerate().all(|(offset, byte)| {
                        (warp_id..warp_id + 2).contains(&offset) || *byte == 0
                    }),
                    "FieldOverworldState_Init deve deixar somente blackOutWarpId = 1"
                );
            } else if data_id == 5 {
                #[repr(C)]
                struct PoketchPokemonHistoryWire {
                    species: u16,
                    icon: u16,
                    form: u32,
                }
                #[repr(C)]
                struct PoketchWire {
                    flags: u8,
                    app_count: i8,
                    app_index: i8,
                    app_registry: [u8; 32],
                    step_count: u32,
                    alarm_bits: u16,
                    dot_art: [u8; 120],
                    calendar_mark_bitmap: u32,
                    calendar_month: u8,
                    mark_map_positions: [[u8; 2]; 6],
                    pokemon_history_queue: [PoketchPokemonHistoryWire; 12],
                }

                assert_eq!(
                    std::mem::size_of::<PoketchWire>(),
                    body_size,
                    "layout Rust de Poketch deve corresponder a Poketch_SaveSize original"
                );
                assert_eq!(
                    page[std::mem::offset_of!(PoketchWire, flags)],
                    0,
                    "Poketch inicia com flags desativadas"
                );
                assert_eq!(
                    page[std::mem::offset_of!(PoketchWire, app_count)],
                    1,
                    "Poketch_Init deve registrar o Digital Watch"
                );
                assert_eq!(
                    page[std::mem::offset_of!(PoketchWire, app_index)],
                    0,
                    "Poketch deve iniciar no primeiro aplicativo"
                );
                let registry = std::mem::offset_of!(PoketchWire, app_registry);
                assert_eq!(
                    page[registry], 1,
                    "Digital Watch usa o primeiro ID de aplicativo"
                );
                assert!(
                    page[registry + 1..registry + 32]
                        .iter()
                        .all(|byte| *byte == 0),
                    "os demais aplicativos devem iniciar desregistrados"
                );
                let steps = std::mem::offset_of!(PoketchWire, step_count);
                assert_eq!(&page[steps..steps + 4], &[0, 0, 0, 0]);
                let alarm = std::mem::offset_of!(PoketchWire, alarm_bits);
                assert_eq!(&page[alarm..alarm + 2], &[0, 0]);
                let dot_art = std::mem::offset_of!(PoketchWire, dot_art);
                assert!(
                    page[dot_art..dot_art + 120].iter().all(|byte| *byte == 0),
                    "dot art novo deve iniciar vazio após SaveTable_Clear"
                );
                let calendar = std::mem::offset_of!(PoketchWire, calendar_mark_bitmap);
                assert_eq!(&page[calendar..calendar + 4], &[0, 0, 0, 0]);
                assert_eq!(
                    page[std::mem::offset_of!(PoketchWire, calendar_month)],
                    1,
                    "Poketch deve iniciar no mês 1"
                );
                let markers = std::mem::offset_of!(PoketchWire, mark_map_positions);
                assert_eq!(
                    &page[markers..markers + 12],
                    &[104, 152, 120, 152, 136, 152, 152, 152, 168, 152, 184, 152],
                    "marcadores do mapa devem corresponder à tabela original de Platinum"
                );
                let history = std::mem::offset_of!(PoketchWire, pokemon_history_queue);
                let history_entry_size = std::mem::size_of::<PoketchPokemonHistoryWire>();
                let species = std::mem::offset_of!(PoketchPokemonHistoryWire, species);
                let icon = std::mem::offset_of!(PoketchPokemonHistoryWire, icon);
                let form = std::mem::offset_of!(PoketchPokemonHistoryWire, form);
                for index in 0..12 {
                    let entry = history + index * history_entry_size;
                    assert_eq!(&page[entry + species..entry + species + 2], &[0, 0]);
                    assert_eq!(&page[entry + icon..entry + icon + 2], &[0, 0]);
                    assert_eq!(&page[entry + form..entry + form + 4], &[0, 0, 0, 0]);
                }
                assert!(
                    page[history..body_size].iter().all(|byte| *byte == 0),
                    "histórico Pokémon deve iniciar vazio"
                );
            } else if data_id == 14 {
                let layout = super::ffi::image_clips_init_layout();
                assert_eq!(
                    layout[0], body_size,
                    "ImageClips_SaveSize deve corresponder ao layout C original"
                );

                let photo_base = layout[1];
                let photo_count = layout[2];
                let photo_size = layout[3];
                let photo_magic = layout[4];
                let contest_photo_base = layout[5];
                let contest_photo_count = layout[6];
                let contest_photo_size = layout[7];
                let contest_photo_magic = layout[8];
                let fashion_case_base = layout[9];
                let backdrop_flags_offset = layout[10];
                let backdrop_flags_size = layout[11];
                let backdrop_count = layout[12];

                assert_eq!(photo_count, 11, "Platinum mantém onze fotos salvas");
                assert_eq!(
                    contest_photo_count, 5,
                    "Platinum mantém cinco fotos de concurso"
                );
                assert_eq!(backdrop_count, 18, "BACKDROP_COUNT da revisão fixada");
                assert_eq!(backdrop_flags_size, 6 * 4);
                assert!(photo_base + photo_count * photo_size <= body_size);
                assert!(contest_photo_base + contest_photo_count * contest_photo_size <= body_size);
                assert!(
                    fashion_case_base + backdrop_flags_offset + backdrop_flags_size <= body_size
                );

                for index in 0..photo_count {
                    let start = photo_base + index * photo_size;
                    let magic = start + photo_magic;
                    assert_eq!(
                        u32::from_le_bytes(page[magic..magic + 4].try_into().unwrap()),
                        0x1234,
                        "DressUpPhoto_InitInternal deve gravar PHOTO_EMPTY_MAGIC"
                    );
                    assert!(
                        page[start..start + photo_size]
                            .iter()
                            .enumerate()
                            .all(|(offset, byte)| {
                                (photo_magic..photo_magic + 4).contains(&offset) || *byte == 0
                            }),
                        "cada DressUpPhoto deve iniciar zerada exceto PHOTO_EMPTY_MAGIC"
                    );
                }

                for index in 0..contest_photo_count {
                    let start = contest_photo_base + index * contest_photo_size;
                    let magic = start + contest_photo_magic;
                    assert_eq!(
                        u32::from_le_bytes(page[magic..magic + 4].try_into().unwrap()),
                        0x1234,
                        "inline_02029BFC_1 deve gravar PHOTO_EMPTY_MAGIC"
                    );
                    assert!(
                        page[start..start + contest_photo_size]
                            .iter()
                            .enumerate()
                            .all(|(offset, byte)| {
                                (contest_photo_magic..contest_photo_magic + 4).contains(&offset)
                                    || *byte == 0
                            }),
                        "cada foto de concurso deve iniciar zerada exceto PHOTO_EMPTY_MAGIC"
                    );
                }

                let flags = fashion_case_base + backdrop_flags_offset;
                let mut expected_flags = vec![0_u8; backdrop_flags_size];
                for flag in expected_flags.iter_mut().take(backdrop_count) {
                    *flag = backdrop_count as u8;
                }
                assert_eq!(
                    &page[flags..flags + backdrop_flags_size],
                    expected_flags,
                    "FashionCase_Init deve atribuir BACKDROP_COUNT a cada cenário"
                );
                assert!(
                    page[fashion_case_base..flags].iter().all(|byte| *byte == 0),
                    "FashionCase deve zerar os acessórios antes dos flags de cenário"
                );
                assert!(
                    page[flags + backdrop_flags_size..body_size]
                        .iter()
                        .all(|byte| *byte == 0),
                    "ImageClips não deve escrever além de FashionCase"
                );
            } else if data_id == 8 {
                let layout = super::ffi::daycare_init_layout();
                assert_eq!(
                    layout[0], body_size,
                    "Daycare_SaveSize deve corresponder ao layout C original"
                );
                let box_size = layout[1];
                let box_offsets = [layout[2], layout[3]];
                let data_offset = layout[4];
                let data_size = layout[5];

                assert!(box_size >= data_offset + data_size);
                assert!(box_offsets[0] + box_size <= body_size);
                assert!(box_offsets[1] + box_size <= body_size);
                assert!(box_offsets[1] >= box_offsets[0] + box_size);

                let mut encoded_ranges = vec![false; body_size];
                let mut encoded_blocks: Option<&[u8]> = None;
                for offset in box_offsets {
                    assert!(
                        page[offset..offset + data_offset]
                            .iter()
                            .all(|byte| *byte == 0),
                        "BoxPokemon deve iniciar com personality, flags e checksum zerados"
                    );
                    let start = offset + data_offset;
                    let end = start + data_size;
                    let blocks = &page[start..end];
                    assert!(
                        blocks.iter().any(|byte| *byte != 0),
                        "BoxPokemon_Init deve codificar os quatro blocos com o LCRNG original"
                    );
                    if let Some(first) = encoded_blocks {
                        assert_eq!(
                            blocks, first,
                            "os dois BoxPokemon vazios devem receber a mesma codificação original"
                        );
                    } else {
                        encoded_blocks = Some(blocks);
                    }
                    encoded_ranges[start..end].fill(true);
                }

                for (offset, allowed_encoded) in encoded_ranges.iter().copied().enumerate() {
                    if !allowed_encoded {
                        assert_eq!(
                            page[offset], 0,
                            "Daycare_Init deve zerar todo o estado não criptografado"
                        );
                    }
                }
                for field_offset in [layout[6], layout[7], layout[8], layout[9]] {
                    assert!(
                        page[field_offset..field_offset + 4]
                            .iter()
                            .all(|byte| *byte == 0),
                        "personality, stepCounter e passos devem iniciar em zero"
                    );
                }
            } else if data_id == 2 {
                assert_eq!(
                    i32::from_le_bytes(page[0..4].try_into().unwrap()),
                    6,
                    "Party_Init deve restaurar a capacidade original de seis Pokémon"
                );
                assert_eq!(
                    i32::from_le_bytes(page[4..8].try_into().unwrap()),
                    0,
                    "Party_Init deve iniciar com a equipe vazia"
                );
                let pokemon_bytes = (body_size - 8) / 6;
                assert_eq!((body_size - 8) % 6, 0);
                let slots = page[8..body_size].chunks_exact(pokemon_bytes);
                let mut first_slot: Option<&[u8]> = None;
                for slot in slots {
                    assert!(slot[..8].iter().all(|byte| *byte == 0));
                    assert!(
                        slot[8..].iter().any(|byte| *byte != 0),
                        "Pokemon_Init deve codificar os blocos originais do Pokémon"
                    );
                    if let Some(first) = first_slot {
                        assert_eq!(
                            slot, first,
                            "Pokémon vazios devem ter estado inicial idêntico"
                        );
                    } else {
                        first_slot = Some(slot);
                    }
                }
            } else if !matches!(data_id, 10 | 23 | 29) {
                // These complex initializers are checked field-by-field by dedicated
                // original-C probes above; their initialized structures include
                // non-zero defaults and must not be treated as all-zero pages.
                assert!(
                    page[..body_size].iter().all(|byte| *byte == 0),
                    "{init_function} deve zerar o objeto inicializado"
                );
            }
            if data_id == 22 || data_id == 26 {
                assert_eq!(body_size % 4, 0, "{init_function} usa limpeza por palavra");
            }
            let canary_start = if matches!(data_id, 27 | 28 | 30 | 31 | 33 | 34 | 35) {
                // SaveData_SetChecksum writes into the four-byte checksum word
                // reserved after the raw page body. The guard starts after it.
                let checksum_offset = body_size + 4 - (body_size % 4);
                checksum_offset + 4
            } else {
                body_size
            };
            assert!(
                page[canary_start..].iter().all(|byte| *byte == 0xA5),
                "{init_function} escreveu além da página e da palavra de checksum reservada"
            );
        }
    }

    #[test]
    fn rejects_misaligned_pal_pad_page_before_calling_c() {
        #[repr(align(4))]
        struct AlignedSavePage([u8; 4096]);

        let entry = upstream_save_table_entries()
            .expect("38 sizeFunc originais")
            .into_iter()
            .find(|entry| entry.data_id == 9)
            .expect("PalPad presente");
        let mut storage = AlignedSavePage([0xA5; 4096]);
        let page = &mut storage.0[1..1 + entry.raw_size as usize];

        assert_eq!((page.as_ptr() as usize) % 4, 1);
        assert!(matches!(
            initialize_supported_upstream_save_table_entry(9, page),
            Err(UpstreamSaveTableInitError::MisalignedBuffer {
                data_id: 9,
                required_alignment: 4
            })
        ));
        assert!(page.iter().all(|byte| *byte == 0xA5));
    }

    #[test]
    fn unsupported_and_invalid_save_initializers_fail_without_mutating_a_page() {
        let entries = upstream_save_table_entries().expect("38 sizeFunc originais");
        let wifi_list_size = entries
            .iter()
            .find(|entry| entry.data_id == 29)
            .expect("WiFiList presente")
            .raw_size as usize;
        let mut page = vec![0xA5; wifi_list_size];

        assert!(matches!(
            initialize_supported_upstream_save_table_entry(29, &mut page),
            Err(UpstreamSaveTableInitError::UnsupportedInitializer {
                data_id: 29,
                init_function: "WiFiList_Init"
            })
        ));
        assert!(page.iter().all(|byte| *byte == 0xA5));

        assert!(matches!(
            initialize_supported_upstream_save_table_entry(u32::MAX, &mut page),
            Err(UpstreamSaveTableInitError::UnknownEntryId {
                requested: u32::MAX
            })
        ));
        assert!(matches!(
            initialize_supported_upstream_save_table_entry(4, &mut []),
            Err(UpstreamSaveTableInitError::BufferTooSmall {
                data_id: 4,
                required,
                actual: 0
            }) if required > 0
        ));
    }

    #[test]
    fn every_original_save_table_size_function_is_measured_and_mapped() {
        let layout = save_data_layout();
        assert!(save_data_layout_matches_rust(&layout));

        let entries = upstream_save_table_entries().expect("38 sizeFunc originais");
        assert_eq!(UPSTREAM_SAVE_TABLE_ENTRY_COUNT, 38);
        assert_eq!(entries.len(), layout.constants.table_entry_max);
        assert_eq!(entries.len(), 38);
        assert_eq!(entries[0].init_function, "SystemData_Clear");
        assert_eq!(entries[1].init_function, "Player_Init");
        assert_eq!(entries[18].init_function, "Journal_Init10");
        assert_eq!(entries[37].init_function, "PCBoxes_Init");

        for (index, entry) in entries.iter().enumerate() {
            assert_eq!(entry.data_id as usize, index);
            assert!(!entry.size_function.is_empty());
            assert!(!entry.init_function.is_empty());
            assert!(
                entry.raw_size > 0,
                "{} retornou tamanho vazio",
                entry.size_function
            );
            if index < 37 {
                assert_eq!(entry.block_id, 0, "bloco da entrada {index}");
            } else {
                assert_eq!(entry.block_id, 1, "PCBoxes deve ser o bloco Boxes");
            }
        }

        let mut raw_block_bytes = [0_u64; 2];
        let mut page_block_bytes = [0_u64; 2];
        println!(
            "SaveTable raw measurements (host ABI): {} entries",
            entries.len()
        );
        for entry in &entries {
            let raw = u64::from(entry.raw_size);
            let page = raw + (4 - raw % 4) + 4;
            let block = usize::from(entry.block_id);
            raw_block_bytes[block] += raw;
            page_block_bytes[block] += page;
            println!(
                "raw[{:02}] block={} {:32} raw={:6} page={:6}",
                entry.data_id, entry.block_id, entry.size_function, raw, page
            );
        }
        for block_id in 0..2 {
            let block_bytes = page_block_bytes[block_id] + layout.block_footer.size as u64;
            let sectors = block_bytes.div_ceil(layout.constants.sector_size as u64);
            println!(
                "raw-block[{}] raw={} pages={} footer={} total={} sectors={}",
                block_id,
                raw_block_bytes[block_id],
                page_block_bytes[block_id],
                layout.block_footer.size,
                block_bytes,
                sectors
            );
        }

        let map = build_upstream_save_data_page_map().expect("mapa real da SaveTable");
        let original_layout = super::ffi::save_table_original_layout();
        let mut original_cursor = 0;

        // Comparação campo a campo com SavePageInfo_Init original.
        for page in &map.pages {
            assert_eq!(original_layout[original_cursor], page.page_id as usize);
            original_cursor += 1;
            assert_eq!(original_layout[original_cursor], page.size as usize);
            original_cursor += 1;
            assert_eq!(original_layout[original_cursor], page.location as usize);
            original_cursor += 1;
            assert_eq!(original_layout[original_cursor], page.checksum as usize);
            original_cursor += 1;
            assert_eq!(original_layout[original_cursor], page.block_id as usize);
            original_cursor += 1;
        }

        // Comparação campo a campo com SaveBlockInfo_Init original.
        for block in &map.blocks {
            assert_eq!(original_layout[original_cursor], block.block_id as usize);
            original_cursor += 1;
            assert_eq!(
                original_layout[original_cursor],
                block.sector_start_pos as usize
            );
            original_cursor += 1;
            assert_eq!(
                original_layout[original_cursor],
                block.sectors_in_use as usize
            );
            original_cursor += 1;
            assert_eq!(original_layout[original_cursor], block.offset as usize);
            original_cursor += 1;
            assert_eq!(original_layout[original_cursor], block.size as usize);
            original_cursor += 1;
        }
        assert_eq!(original_cursor, original_layout.len());
        println!(
            "SavePageInfo_Init/SaveBlockInfo_Init originais: {} campos comparados com Rust",
            original_cursor
        );

        assert_eq!(map.pages.len(), 38);
        assert_eq!(map.blocks.len(), 2);
        assert_eq!(map.pages[37].page_id, 37);
        assert_eq!(map.pages[37].block_id, 1);
        assert!(
            map.total_size
                <= layout.constants.sector_size as u32 * layout.constants.page_max as u32
        );
        assert_eq!(map.total_sectors, 33);
        assert_eq!(map.blocks[0].sectors_in_use, 14);
        assert_eq!(map.blocks[1].sectors_in_use, 19);
        assert!(map.debug_sector_assertion_exceeded);
        assert_eq!(
            map.debug_sector_assertion_limit,
            layout.constants.page_max as u32
        );

        println!(
            "SaveTable Platinum: {} entradas, {} setores físicos por bloco, {} bytes lógicos; GF_ASSERT sector limit exceeded={} (PM_KEEP_ASSERTS only)",
            entries.len(),
            map.total_sectors,
            map.total_size,
            map.debug_sector_assertion_exceeded
        );
        for (entry, page) in entries.iter().zip(&map.pages) {
            println!(
                "save[{:02}] block={} {:32} raw={:6} page={:6} offset={:6}",
                entry.data_id,
                entry.block_id,
                entry.size_function,
                entry.raw_size,
                page.size,
                page.location
            );
        }
        for block in &map.blocks {
            println!(
                "block[{}] offset={} size={} sectors={} start={}",
                block.block_id,
                block.offset,
                block.size,
                block.sectors_in_use,
                block.sector_start_pos
            );
        }
    }
}

#[cfg(test)]
#[allow(unsafe_code)]
mod application_manager_native_tests {
    use core::ffi::c_void;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

    /// Shared with the overlay and managed-string fixtures, which use the
    /// same process-global C heap service.
    pub(crate) static TEST_LOCK: Mutex<()> = Mutex::new(());
    static HEAP_ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
    static HEAP_FREES: AtomicUsize = AtomicUsize::new(0);
    static HEAP_LAST_SIZE: AtomicU32 = AtomicU32::new(0);
    static HEAP_LAST_ID: AtomicU32 = AtomicU32::new(0);

    pub(crate) fn reset_heap_probe() {
        HEAP_ALLOCATIONS.store(0, Ordering::Relaxed);
        HEAP_FREES.store(0, Ordering::Relaxed);
        HEAP_LAST_SIZE.store(0, Ordering::Relaxed);
        HEAP_LAST_ID.store(0, Ordering::Relaxed);
    }

    pub(crate) fn heap_probe_snapshot() -> (usize, usize, u32, u32) {
        (
            HEAP_ALLOCATIONS.load(Ordering::Relaxed),
            HEAP_FREES.load(Ordering::Relaxed),
            HEAP_LAST_SIZE.load(Ordering::Relaxed),
            HEAP_LAST_ID.load(Ordering::Relaxed),
        )
    }

    unsafe extern "C" {
        fn malloc(size: usize) -> *mut c_void;
        fn free(pointer: *mut c_void);
        fn Arkeon_ApplicationManager_RunLifecycleProbe(
            expected_args: *mut c_void,
            results: *mut u32,
        ) -> i32;
    }

    // These test-only exports provide the heap surface to the original C
    // manager. Production builds resolve Heap_* to arkeon-ds-services.
    #[unsafe(no_mangle)]
    pub extern "C" fn Heap_Alloc(heap_id: u32, size: u32) -> *mut c_void {
        HEAP_LAST_SIZE.store(size, Ordering::Relaxed);
        HEAP_LAST_ID.store(heap_id, Ordering::Relaxed);
        let pointer = unsafe { malloc(usize::try_from(size).unwrap_or(0).max(1)) };
        if !pointer.is_null() {
            HEAP_ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        pointer
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn Heap_Free(pointer: *mut c_void) {
        if !pointer.is_null() {
            unsafe { free(pointer) };
            HEAP_FREES.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn original_platinum_application_manager_runs_init_main_exit_and_owns_data() {
        let _guard = TEST_LOCK.lock().expect("lock ApplicationManager ABI probe");
        reset_heap_probe();

        let mut callback_counts = [0_u32; 3];
        let mut results = [0_u32; 10];
        let status = unsafe {
            Arkeon_ApplicationManager_RunLifecycleProbe(
                callback_counts.as_mut_ptr().cast(),
                results.as_mut_ptr(),
            )
        };

        assert_eq!(status, 0, "a fixture C deve concluir sem erros");
        assert_eq!(&results[..5], &[0, 0, 0, 0, 1]);
        assert_eq!(&results[5..8], &[2, 2, 1]);
        assert_eq!(callback_counts, [2, 2, 1]);
        assert_eq!(
            results[8], 1,
            "ApplicationManager_Args preserva o argumento"
        );
        assert_eq!(results[9], 1, "FreeData limpa o ponteiro de dados");
        assert_eq!(HEAP_ALLOCATIONS.load(Ordering::Relaxed), 2);
        assert_eq!(HEAP_FREES.load(Ordering::Relaxed), 2);
    }
}
