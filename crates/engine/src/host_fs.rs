//! Serviço hospedeiro de arquivos NitroFS para o runtime de Platinum.
//!
//! Esta camada fornece handles opacos, leitura parcial, seek, posição,
//! comprimento, fechamento e buffers em memória. Ela ainda não define o layout
//! C de FSFile; a ABI NTR será conectada depois da auditoria dos headers.

use std::collections::HashMap;
use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use arkeon_cartridge::{
    NarcArchive, NarcError, NarcPackError, NitroFs, NitroFsError, normalize_nitrofs_path,
};

use crate::data_vfs::{DataVfs, DataVfsError};

static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);

/// Handle opaco para um arquivo aberto no host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HostFileHandle {
    session_id: u64,
    slot: u32,
    generation: u32,
}

impl HostFileHandle {
    /// Índice interno do slot, útil somente para diagnóstico.
    #[must_use]
    pub const fn slot(self) -> u32 {
        self.slot
    }

    /// Geração do slot; muda quando o arquivo é fechado e o slot é reutilizado.
    #[must_use]
    pub const fn generation(self) -> u32 {
        self.generation
    }
}

/// Origem usada por uma operação de seek.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileSeekOrigin {
    /// Offset absoluto a partir do início do arquivo.
    Start,
    /// Offset relativo à posição atual.
    Current,
    /// Offset relativo ao fim do arquivo.
    End,
}

/// Erros da camada de arquivos hospedeira.
#[derive(Debug)]
pub enum HostFileSystemError {
    /// O caminho não corresponde a um arquivo nomeado no FNT.
    FileNotFound(String),
    /// O intervalo absoluto não corresponde a uma faixa válida de uma única entrada FAT.
    RomRangeNotFound {
        /// Offset absoluto inicial, inclusivo.
        start: u32,
        /// Offset absoluto final, exclusivo.
        end: u32,
    },
    /// Mais de uma entrada FAT contém o intervalo solicitado.
    AmbiguousRomRange {
        /// Offset absoluto inicial, inclusivo.
        start: u32,
        /// Offset absoluto final, exclusivo.
        end: u32,
    },
    /// O fim do intervalo antecede o início ou o intervalo é vazio.
    InvalidRomRange {
        /// Offset absoluto inicial, inclusivo.
        start: u32,
        /// Offset absoluto final, exclusivo.
        end: u32,
    },
    /// O handle está fechado, foi invalidado ou pertence a outra sessão.
    InvalidHandle,
    /// A posição solicitada está fora de zero até o comprimento do arquivo.
    SeekOutOfBounds {
        /// Posição calculada após aplicar origem e offset.
        requested: i128,
        /// Tamanho do arquivo.
        file_length: u32,
    },
    /// A tabela de handles atingiu o limite de índices de 32 bits.
    HandleTableExhausted,
    /// A sequência de identificadores únicos de sessão se esgotou.
    SessionIdExhausted,
    /// Um arquivo em memória excede o intervalo de 32 bits do contrato DS.
    MemoryFileTooLarge(usize),
    /// Tentativa de gravar em um arquivo originado do cartucho.
    ReadOnlyFile,
    /// Um erro ocorreu ao consultar ou ler o cartucho.
    NitroFs(NitroFsError),
    /// A resolução por dados locais ou mods falhou.
    DataVfs(DataVfsError),
    /// Um arquivo local excede o limite de comprimento de 32 bits do contrato DS.
    HostFileTooLarge(u64),
    /// Uma operação de arquivo local falhou.
    Io(io::Error),
    /// O arquivo-base ou um membro não contém um NARC válido.
    Narc(NarcError),
    /// A reconstrução do NARC excedeu os limites do formato ou da memória.
    NarcPack(NarcPackError),
    /// Não foi possível reservar o buffer para materializar um NARC.
    AllocationFailed(usize),
}

impl Display for HostFileSystemError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::FileNotFound(path) => write!(formatter, "arquivo NitroFS não encontrado: {path}"),
            Self::RomRangeNotFound { start, end } => {
                write!(
                    formatter,
                    "intervalo ROM [{start:#x}, {end:#x}) não encontrado na FAT"
                )
            }
            Self::AmbiguousRomRange { start, end } => {
                write!(
                    formatter,
                    "intervalo ROM [{start:#x}, {end:#x}) pertence a mais de uma entrada FAT"
                )
            }
            Self::InvalidRomRange { start, end } => {
                write!(formatter, "intervalo ROM inválido: [{start:#x}, {end:#x})")
            }
            Self::InvalidHandle => formatter.write_str("handle de arquivo inválido ou fechado"),
            Self::SeekOutOfBounds {
                requested,
                file_length,
            } => write!(
                formatter,
                "seek para {requested} fora do arquivo de {file_length} bytes"
            ),
            Self::HandleTableExhausted => {
                formatter.write_str("tabela de handles de arquivo esgotada")
            }
            Self::SessionIdExhausted => {
                formatter.write_str("identificadores únicos de sessão de arquivos esgotados")
            }
            Self::MemoryFileTooLarge(size) => {
                write!(
                    formatter,
                    "arquivo em memória excede o limite de 32 bits: {size} bytes"
                )
            }
            Self::ReadOnlyFile => formatter.write_str("arquivo do cartucho é somente leitura"),
            Self::NitroFs(error) => write!(formatter, "erro NitroFS: {error}"),
            Self::DataVfs(error) => write!(formatter, "VFS: {error}"),
            Self::HostFileTooLarge(size) => write!(
                formatter,
                "arquivo local excede o limite de 32 bits: {size} bytes"
            ),
            Self::Io(error) => write!(formatter, "erro de arquivo local: {error}"),
            Self::Narc(error) => write!(formatter, "NARC inválido no VFS: {error}"),
            Self::NarcPack(error) => write!(formatter, "falha ao reconstruir NARC: {error}"),
            Self::AllocationFailed(size) => write!(
                formatter,
                "não foi possível reservar {size} bytes para o NARC mesclado"
            ),
        }
    }
}

impl Error for HostFileSystemError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::NitroFs(error) => Some(error),
            Self::DataVfs(error) => Some(error),
            Self::Io(error) => Some(error),
            Self::Narc(error) => Some(error),
            Self::NarcPack(error) => Some(error),
            _ => None,
        }
    }
}

impl From<DataVfsError> for HostFileSystemError {
    fn from(error: DataVfsError) -> Self {
        Self::DataVfs(error)
    }
}

impl From<NarcError> for HostFileSystemError {
    fn from(error: NarcError) -> Self {
        Self::Narc(error)
    }
}

impl From<NarcPackError> for HostFileSystemError {
    fn from(error: NarcPackError) -> Self {
        Self::NarcPack(error)
    }
}

impl From<io::Error> for HostFileSystemError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<NitroFsError> for HostFileSystemError {
    fn from(error: NitroFsError) -> Self {
        Self::NitroFs(error)
    }
}

#[derive(Clone)]
enum FileSource {
    Cartridge { file_id: u16, base_offset: u32 },
    Host(Arc<Mutex<File>>),
    MergedNarc(Arc<Mutex<Vec<u8>>>),
    Memory(Arc<Mutex<Vec<u8>>>),
}

struct OpenFile {
    source: FileSource,
    length: u32,
    position: u32,
}

struct FileSlot {
    generation: u32,
    retired: bool,
    file: Option<OpenFile>,
}

struct HostFileSystemState<R> {
    session_id: u64,
    nitrofs: NitroFs<R>,
    vfs: DataVfs,
    merged_narc_cache: HashMap<String, Weak<Mutex<Vec<u8>>>>,
    slots: Vec<FileSlot>,
}

/// Serviço thread-safe de arquivos sobre um cartucho NDS já validado.
///
/// Os handles não contêm ponteiros crus nem endereços hospedeiros. Um handle
/// antigo permanece inválido mesmo depois que seu slot é reutilizado.
pub struct HostFileSystem<R> {
    state: Mutex<HostFileSystemState<R>>,
}

impl<R: Read + Seek + Send> HostFileSystem<R> {
    /// Cria o serviço sobre um NitroFS que já validou FAT/FNT.
    ///
    /// O esgotamento de IDs de sessão é impossível durante uma execução normal
    /// do processo. Código que prefira tratar esse limite pode usar `try_new`.
    #[must_use]
    pub fn new(nitrofs: NitroFs<R>) -> Self {
        Self::new_with_vfs(nitrofs, DataVfs::empty())
    }

    /// Cria o serviço com raízes locais/mods previamente validadas.
    #[must_use]
    pub fn new_with_vfs(nitrofs: NitroFs<R>, vfs: DataVfs) -> Self {
        Self::try_new_with_vfs(nitrofs, vfs).expect("identificadores de sessão do FS disponíveis")
    }

    /// Cria o serviço e retorna erro se o espaço de IDs de sessão se esgotou.
    pub fn try_new(nitrofs: NitroFs<R>) -> Result<Self, HostFileSystemError> {
        Self::try_new_with_vfs(nitrofs, DataVfs::empty())
    }

    /// Variante que recebe explicitamente as camadas do VFS.
    pub fn try_new_with_vfs(
        nitrofs: NitroFs<R>,
        vfs: DataVfs,
    ) -> Result<Self, HostFileSystemError> {
        let session_id = NEXT_SESSION_ID
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
                current.checked_add(1)
            })
            .map_err(|_| HostFileSystemError::SessionIdExhausted)?;

        Ok(Self {
            state: Mutex::new(HostFileSystemState {
                session_id,
                nitrofs,
                vfs,
                merged_narc_cache: HashMap::new(),
                slots: Vec::new(),
            }),
        })
    }

    fn lock(&self) -> MutexGuard<'_, HostFileSystemState<R>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Abre um caminho FNT, aceitando prefixo ROM, barra inicial e normalização NitroFS.
    pub fn open_path(&self, path: &str) -> Result<HostFileHandle, HostFileSystemError> {
        let mut state = self.lock();
        let Some(file_id) = state.nitrofs.file_id_by_path(path) else {
            if let Some(handle) = Self::open_local_file(&mut state, path)? {
                return Ok(handle);
            }
            return Err(HostFileSystemError::FileNotFound(path.to_owned()));
        };
        Self::open_cartridge_file(&mut state, file_id, 0)
    }

    /// Resolve um caminho NitroFS para o File ID da FAT, sem abrir o arquivo.
    #[must_use]
    pub fn file_id_by_path(&self, path: &str) -> Option<u16> {
        self.lock().nitrofs.file_id_by_path(path)
    }

    /// Extensão física da entrada FAT, em offsets absolutos da imagem NDS.
    ///
    /// O par retornado é [top, bottom), como FSFile.prop.file espera.
    #[must_use]
    pub fn file_extent_by_id(&self, file_id: u16) -> Option<(u32, u32)> {
        self.lock()
            .nitrofs
            .file_extent_by_id(file_id)
            .map(|extent| (extent.start, extent.end))
    }

    /// Abre diretamente uma entrada FAT, mesmo quando não possui nome no FNT.
    pub fn open_file_id(&self, file_id: u16) -> Result<HostFileHandle, HostFileSystemError> {
        let mut state = self.lock();
        Self::open_cartridge_file(&mut state, file_id, 0)
    }

    /// Abre uma janela [start, end) dentro de uma entrada FAT.
    ///
    /// O intervalo é absoluto em relação à imagem NDS. A faixa precisa caber
    /// por inteiro em uma única entrada FAT.
    pub fn open_rom_range(
        &self,
        start: u32,
        end: u32,
    ) -> Result<HostFileHandle, HostFileSystemError> {
        if end <= start {
            return Err(HostFileSystemError::InvalidRomRange { start, end });
        }

        let mut state = self.lock();
        let mut match_found = None;

        for index in 0..state.nitrofs.file_count() {
            let Ok(file_id) = u16::try_from(index) else {
                break;
            };
            let Some(extent) = state.nitrofs.file_extent_by_id(file_id) else {
                continue;
            };

            if start >= extent.start && end <= extent.end {
                if match_found.is_some() {
                    return Err(HostFileSystemError::AmbiguousRomRange { start, end });
                }
                match_found = Some((file_id, start - extent.start));
            }
        }

        let Some((file_id, base_offset)) = match_found else {
            return Err(HostFileSystemError::RomRangeNotFound { start, end });
        };

        if base_offset == 0 && state.nitrofs.file_size_by_id(file_id)? == end - start {
            return Self::open_cartridge_file(&mut state, file_id, 0);
        }

        Self::insert_file(
            &mut state,
            OpenFile {
                source: FileSource::Cartridge {
                    file_id,
                    base_offset,
                },
                length: end - start,
                position: 0,
            },
        )
    }

    /// Abre uma faixa NitroFS seguindo FS_OpenFileDirect para o ROM principal.
    ///
    /// Um hint que identifica uma entrada FAT é autoritativo: uma faixa incompatível
    /// falha sem procurar outra entrada. Um hint fora da FAT (por exemplo, u32::MAX)
    /// procura a primeira entrada não vazia que contém a faixa. A faixa integral
    /// abre o arquivo completo, permitindo substituições futuras com outro tamanho.
    ///
    /// Este método limita-se ao archive ROM principal; archives arbitrários e a
    /// ABI C permanecem na etapa de integração.
    pub fn open_rom_direct(
        &self,
        start: u32,
        end: u32,
        file_id_hint: u32,
    ) -> Result<HostFileHandle, HostFileSystemError> {
        if end < start {
            return Err(HostFileSystemError::InvalidRomRange { start, end });
        }

        let mut state = self.lock();
        let file_count = state.nitrofs.file_count();
        let selected = if file_id_hint < u32::try_from(file_count).unwrap_or(u32::MAX) {
            let file_id = u16::try_from(file_id_hint)
                .map_err(|_| HostFileSystemError::RomRangeNotFound { start, end })?;
            let extent = state
                .nitrofs
                .file_extent_by_id(file_id)
                .ok_or(HostFileSystemError::RomRangeNotFound { start, end })?;
            if start < extent.start || end > extent.end {
                return Err(HostFileSystemError::RomRangeNotFound { start, end });
            }
            Some((file_id, extent))
        } else {
            let mut found = None;
            for index in 0..file_count {
                let Ok(file_id) = u16::try_from(index) else {
                    break;
                };
                let Some(extent) = state.nitrofs.file_extent_by_id(file_id) else {
                    continue;
                };
                if extent.end > extent.start && start >= extent.start && end <= extent.end {
                    found = Some((file_id, extent));
                    break;
                }
            }
            found
        };

        let Some((file_id, extent)) = selected else {
            return Err(HostFileSystemError::RomRangeNotFound { start, end });
        };

        if start == extent.start && end == extent.end {
            return Self::open_cartridge_file(&mut state, file_id, 0);
        }

        Self::insert_file(
            &mut state,
            OpenFile {
                source: FileSource::Cartridge {
                    file_id,
                    base_offset: start - extent.start,
                },
                length: end - start,
                position: 0,
            },
        )
    }

    /// Abre um buffer hospedeiro como arquivo temporário de tamanho fixo.
    ///
    /// O buffer é mantido vivo pelo handle e aceita leitura e escrita até o
    /// tamanho original. Ele é liberado depois que o último handle for fechado.
    pub fn open_memory_file(&self, bytes: Vec<u8>) -> Result<HostFileHandle, HostFileSystemError> {
        let length = u32::try_from(bytes.len())
            .map_err(|_| HostFileSystemError::MemoryFileTooLarge(bytes.len()))?;
        let mut state = self.lock();
        Self::insert_file(
            &mut state,
            OpenFile {
                source: FileSource::Memory(Arc::new(Mutex::new(bytes))),
                length,
                position: 0,
            },
        )
    }

    /// Lê até o tamanho do destino, permitindo leitura curta no fim do arquivo.
    pub fn read(
        &self,
        handle: HostFileHandle,
        destination: &mut [u8],
    ) -> Result<usize, HostFileSystemError> {
        let mut state = self.lock();
        let (source, length, position) = {
            let file = Self::file_mut(&mut state, handle)?;
            (file.source.clone(), file.length, file.position)
        };

        let remaining = length - position;
        let max_read = usize::try_from(remaining).expect("tamanho u32 cabe em usize");
        let bytes_to_read = destination.len().min(max_read);
        if bytes_to_read == 0 {
            return Ok(0);
        }

        let read_count = match source {
            FileSource::Cartridge {
                file_id,
                base_offset,
            } => {
                let offset = base_offset
                    .checked_add(position)
                    .ok_or(HostFileSystemError::InvalidHandle)?;
                state.nitrofs.read_file_range_by_id(
                    file_id,
                    offset,
                    &mut destination[..bytes_to_read],
                )?
            }
            FileSource::Host(host_file) => {
                let mut host_file = host_file.lock().unwrap_or_else(PoisonError::into_inner);
                host_file.seek(SeekFrom::Start(u64::from(position)))?;
                host_file.read(&mut destination[..bytes_to_read])?
            }
            FileSource::MergedNarc(bytes) | FileSource::Memory(bytes) => {
                let memory = bytes.lock().unwrap_or_else(PoisonError::into_inner);
                let start = usize::try_from(position).expect("posição u32 cabe em usize");
                let end = start + bytes_to_read;
                destination[..bytes_to_read].copy_from_slice(&memory[start..end]);
                bytes_to_read
            }
        };

        let file = Self::file_mut(&mut state, handle)?;
        file.position = file
            .position
            .checked_add(u32::try_from(read_count).map_err(|_| HostFileSystemError::InvalidHandle)?)
            .ok_or(HostFileSystemError::InvalidHandle)?;
        Ok(read_count)
    }

    /// Lê uma faixa absoluta da imagem ROM, sem aplicar limites FAT ou VFS.
    ///
    /// A chamada compartilha o mesmo leitor serializado do NitroFS e não altera
    /// posições de handles abertos; cada leitura de arquivo reposiciona o leitor
    /// para seu próprio offset antes da transferência.
    pub fn read_rom_image_range(
        &self,
        offset: u32,
        destination: &mut [u8],
    ) -> Result<(), HostFileSystemError> {
        let mut state = self.lock();
        state.nitrofs.read_image_range(offset, destination)?;
        Ok(())
    }

    /// Grava até o fim de um arquivo temporário em memória.
    ///
    /// Arquivos de cartucho são somente leitura. Arquivos em memória não podem
    /// crescer: a operação retorna uma gravação curta quando chega ao tamanho
    /// original do buffer.
    pub fn write(
        &self,
        handle: HostFileHandle,
        source: &[u8],
    ) -> Result<usize, HostFileSystemError> {
        let mut state = self.lock();
        let (file_source, length, position) = {
            let file = Self::file_mut(&mut state, handle)?;
            (file.source.clone(), file.length, file.position)
        };

        let FileSource::Memory(memory) = file_source else {
            return Err(HostFileSystemError::ReadOnlyFile);
        };

        let remaining = length - position;
        let max_write = usize::try_from(remaining).expect("tamanho u32 cabe em usize");
        let bytes_to_write = source.len().min(max_write);
        if bytes_to_write == 0 {
            return Ok(0);
        }

        let start = usize::try_from(position).expect("posição u32 cabe em usize");
        let end = start + bytes_to_write;
        {
            let mut memory = memory.lock().unwrap_or_else(PoisonError::into_inner);
            memory[start..end].copy_from_slice(&source[..bytes_to_write]);
        }

        let file = Self::file_mut(&mut state, handle)?;
        file.position = file
            .position
            .checked_add(
                u32::try_from(bytes_to_write).map_err(|_| HostFileSystemError::InvalidHandle)?,
            )
            .ok_or(HostFileSystemError::InvalidHandle)?;
        Ok(bytes_to_write)
    }

    /// Move o cursor para uma posição válida entre o início e o fim do arquivo.
    pub fn seek(
        &self,
        handle: HostFileHandle,
        offset: i64,
        origin: FileSeekOrigin,
    ) -> Result<u32, HostFileSystemError> {
        let mut state = self.lock();
        let file = Self::file_mut(&mut state, handle)?;
        let base = match origin {
            FileSeekOrigin::Start => 0_i128,
            FileSeekOrigin::Current => i128::from(file.position),
            FileSeekOrigin::End => i128::from(file.length),
        };
        let requested = base + i128::from(offset);
        if !(0..=i128::from(file.length)).contains(&requested) {
            return Err(HostFileSystemError::SeekOutOfBounds {
                requested,
                file_length: file.length,
            });
        }

        file.position =
            u32::try_from(requested).map_err(|_| HostFileSystemError::SeekOutOfBounds {
                requested,
                file_length: file.length,
            })?;
        Ok(file.position)
    }

    /// Retorna o comprimento em bytes do arquivo aberto.
    pub fn file_length(&self, handle: HostFileHandle) -> Result<u32, HostFileSystemError> {
        let mut state = self.lock();
        Ok(Self::file_mut(&mut state, handle)?.length)
    }

    /// Retorna a posição corrente em bytes.
    pub fn file_position(&self, handle: HostFileHandle) -> Result<u32, HostFileSystemError> {
        let mut state = self.lock();
        Ok(Self::file_mut(&mut state, handle)?.position)
    }

    /// Fecha um handle e invalida sua geração para impedir reutilização acidental.
    pub fn close(&self, handle: HostFileHandle) -> Result<(), HostFileSystemError> {
        let mut state = self.lock();
        let index = usize::try_from(handle.slot).map_err(|_| HostFileSystemError::InvalidHandle)?;
        if handle.session_id != state.session_id {
            return Err(HostFileSystemError::InvalidHandle);
        }

        let Some(slot) = state.slots.get_mut(index) else {
            return Err(HostFileSystemError::InvalidHandle);
        };
        if slot.generation != handle.generation || slot.file.is_none() || slot.retired {
            return Err(HostFileSystemError::InvalidHandle);
        }

        slot.file = None;
        if let Some(next_generation) = slot.generation.checked_add(1) {
            slot.generation = next_generation;
        } else {
            // Não permita que um handle muito antigo volte a ser válido depois
            // de wrap-around da geração.
            slot.retired = true;
        }
        Ok(())
    }

    /// Quantidade de handles abertos nesta sessão.
    #[must_use]
    pub fn open_handle_count(&self) -> usize {
        self.lock()
            .slots
            .iter()
            .filter(|slot| slot.file.is_some())
            .count()
    }

    /// Monta uma raiz de mod nesta sessão e invalida imagens mescladas para novas aberturas.
    ///
    /// Handles já abertos mantêm seus arquivos ou imagens NARC antigos vivos até close.
    pub fn add_mod_root(&self, root: impl AsRef<Path>) -> Result<(), HostFileSystemError> {
        let mut state = self.lock();
        state.vfs.add_mod_root(root)?;
        state.merged_narc_cache.clear();
        Ok(())
    }

    /// Desmonta uma raiz de mod; retorna false quando ela não estava montada.
    pub fn remove_mod_root(&self, root: impl AsRef<Path>) -> Result<bool, HostFileSystemError> {
        let mut state = self.lock();
        let removed = state.vfs.remove_mod_root(root)?;
        if removed {
            state.merged_narc_cache.clear();
        }
        Ok(removed)
    }

    /// Desmonta todas as raízes de mods e invalida o cache de novas aberturas.
    pub fn clear_mod_roots(&self) -> usize {
        let mut state = self.lock();
        let removed = state.vfs.clear_mod_roots();
        if removed != 0 {
            state.merged_narc_cache.clear();
        }
        removed
    }

    /// Substitui a raiz de dados extraídos e invalida o cache das novas aberturas.
    pub fn set_data_root(&self, root: Option<&Path>) -> Result<(), HostFileSystemError> {
        let mut state = self.lock();
        state.vfs.set_data_root(root)?;
        state.merged_narc_cache.clear();
        Ok(())
    }

    /// Quantidade de raízes de mods montadas nesta sessão.
    #[must_use]
    pub fn mod_count(&self) -> usize {
        self.lock().vfs.mod_count()
    }

    fn open_merged_narc(
        state: &mut HostFileSystemState<R>,
        path: &str,
        file_id: u16,
    ) -> Result<Option<HostFileHandle>, HostFileSystemError> {
        let Some(cache_key) = normalize_nitrofs_path(path) else {
            return Ok(None);
        };
        state
            .merged_narc_cache
            .retain(|_, image| image.strong_count() != 0);
        if let Some(image) = state
            .merged_narc_cache
            .get(&cache_key)
            .and_then(Weak::upgrade)
        {
            let length = u32::try_from(image.lock().unwrap_or_else(PoisonError::into_inner).len())
                .map_err(|_| HostFileSystemError::AllocationFailed(usize::MAX))?;
            let handle = Self::insert_file(
                state,
                OpenFile {
                    source: FileSource::MergedNarc(image),
                    length,
                    position: 0,
                },
            )?;
            return Ok(Some(handle));
        }

        let layers = state.vfs.resolve_narc_layers(path)?;
        if layers.member_overrides.is_empty() {
            return Ok(None);
        }

        let base_bytes = if let Some(mut base_file) = layers.base_file {
            let size = base_file.metadata()?.len();
            let length =
                u32::try_from(size).map_err(|_| HostFileSystemError::HostFileTooLarge(size))?;
            let mut bytes = Vec::new();
            bytes
                .try_reserve_exact(length as usize)
                .map_err(|_| HostFileSystemError::AllocationFailed(length as usize))?;
            bytes.resize(length as usize, 0);
            base_file.read_exact(&mut bytes)?;
            bytes
        } else {
            let size = state.nitrofs.file_size_by_id(file_id)?;
            let mut bytes = Vec::new();
            bytes
                .try_reserve_exact(size as usize)
                .map_err(|_| HostFileSystemError::AllocationFailed(size as usize))?;
            bytes.resize(size as usize, 0);
            let read = state
                .nitrofs
                .read_file_range_by_id(file_id, 0, &mut bytes)?;
            bytes.truncate(read);
            bytes
        };

        let archive = NarcArchive::parse(&base_bytes)?;
        let requested_count = layers
            .member_overrides
            .iter()
            .map(|member| member.index + 1)
            .max()
            .unwrap_or_else(|| archive.member_count())
            .max(archive.member_count());
        if requested_count > usize::from(u16::MAX) {
            return Err(HostFileSystemError::NarcPack(
                NarcPackError::TooManyMembers(requested_count),
            ));
        }

        let mut members = Vec::new();
        members
            .try_reserve_exact(requested_count)
            .map_err(|_| HostFileSystemError::AllocationFailed(requested_count))?;
        members.extend(archive.members().map(Some));
        members.resize(requested_count, None);
        for override_member in &layers.member_overrides {
            members[override_member.index] = Some(&override_member.bytes);
        }

        let merged = archive.pack_members(&members)?;
        let length = u32::try_from(merged.len())
            .map_err(|_| HostFileSystemError::AllocationFailed(merged.len()))?;
        let image = Arc::new(Mutex::new(merged));
        state
            .merged_narc_cache
            .insert(cache_key, Arc::downgrade(&image));
        let handle = Self::insert_file(
            state,
            OpenFile {
                source: FileSource::MergedNarc(image),
                length,
                position: 0,
            },
        )?;
        Ok(Some(handle))
    }

    fn open_local_file(
        state: &mut HostFileSystemState<R>,
        path: &str,
    ) -> Result<Option<HostFileHandle>, HostFileSystemError> {
        let Some(file) = state.vfs.open_file(path)? else {
            return Ok(None);
        };
        let size = file.metadata()?.len();
        let length =
            u32::try_from(size).map_err(|_| HostFileSystemError::HostFileTooLarge(size))?;
        let handle = Self::insert_file(
            state,
            OpenFile {
                source: FileSource::Host(Arc::new(Mutex::new(file))),
                length,
                position: 0,
            },
        )?;
        Ok(Some(handle))
    }

    fn open_cartridge_file(
        state: &mut HostFileSystemState<R>,
        file_id: u16,
        base_offset: u32,
    ) -> Result<HostFileHandle, HostFileSystemError> {
        if base_offset == 0
            && let Some(path) = state.nitrofs.file_path_by_id(file_id).map(str::to_owned)
            && let Some(handle) = Self::open_merged_narc(state, &path, file_id)?
        {
            return Ok(handle);
        }
        if base_offset == 0
            && let Some(path) = state.nitrofs.file_path_by_id(file_id).map(str::to_owned)
            && let Some(handle) = Self::open_local_file(state, &path)?
        {
            return Ok(handle);
        }
        let file_size = state.nitrofs.file_size_by_id(file_id)?;
        if base_offset > file_size {
            return Err(HostFileSystemError::InvalidHandle);
        }
        Self::insert_file(
            state,
            OpenFile {
                source: FileSource::Cartridge {
                    file_id,
                    base_offset,
                },
                length: file_size - base_offset,
                position: 0,
            },
        )
    }

    fn insert_file(
        state: &mut HostFileSystemState<R>,
        file: OpenFile,
    ) -> Result<HostFileHandle, HostFileSystemError> {
        if let Some((index, slot)) = state
            .slots
            .iter_mut()
            .enumerate()
            .find(|(_, slot)| slot.file.is_none() && !slot.retired)
        {
            slot.file = Some(file);
            return Ok(HostFileHandle {
                session_id: state.session_id,
                slot: u32::try_from(index)
                    .map_err(|_| HostFileSystemError::HandleTableExhausted)?,
                generation: slot.generation,
            });
        }

        let index = u32::try_from(state.slots.len())
            .map_err(|_| HostFileSystemError::HandleTableExhausted)?;
        state.slots.push(FileSlot {
            generation: 1,
            retired: false,
            file: Some(file),
        });
        Ok(HostFileHandle {
            session_id: state.session_id,
            slot: index,
            generation: 1,
        })
    }

    fn file_mut(
        state: &mut HostFileSystemState<R>,
        handle: HostFileHandle,
    ) -> Result<&mut OpenFile, HostFileSystemError> {
        if handle.session_id != state.session_id {
            return Err(HostFileSystemError::InvalidHandle);
        }
        let index = usize::try_from(handle.slot).map_err(|_| HostFileSystemError::InvalidHandle)?;
        let Some(slot) = state.slots.get_mut(index) else {
            return Err(HostFileSystemError::InvalidHandle);
        };
        if slot.generation != handle.generation || slot.retired {
            return Err(HostFileSystemError::InvalidHandle);
        }
        slot.file.as_mut().ok_or(HostFileSystemError::InvalidHandle)
    }
}

#[cfg(test)]
mod tests {
    use arkeon_cartridge::{NarcArchive, NitroFs, crc16_nintendo_ds};
    use std::fs;
    use std::io::Cursor;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    use crate::data_vfs::DataVfs;

    use super::{FileSeekOrigin, HostFileSystem, HostFileSystemError};

    static NEXT_TEMP_ROOT: AtomicU64 = AtomicU64::new(1);

    struct TestRoot(PathBuf);

    impl TestRoot {
        fn new() -> Self {
            let id = NEXT_TEMP_ROOT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("arkeon-host-fs-vfs-{}-{id}", std::process::id()));
            fs::create_dir_all(&path).expect("criar root temporária");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn synthetic_rom() -> Vec<u8> {
        synthetic_rom_with_payload(b"DATA")
    }

    fn synthetic_rom_with_payload(payload: &[u8]) -> Vec<u8> {
        const FNT_OFFSET: usize = 0x180;
        const FAT_OFFSET: usize = 0x194;
        const FILE_OFFSET: usize = 0x200;
        let file_end = FILE_OFFSET + payload.len();

        let mut image = vec![0_u8; file_end];
        image[..10].copy_from_slice(b"POKEMON PL");
        image[0x0C..0x10].copy_from_slice(b"CPUE");
        image[0x10..0x12].copy_from_slice(b"01");
        write_u32(&mut image, 0x40, FNT_OFFSET as u32);
        write_u32(&mut image, 0x44, 13);
        write_u32(&mut image, 0x48, FAT_OFFSET as u32);
        write_u32(&mut image, 0x4C, 8);
        write_u32(&mut image, 0x80, file_end as u32);

        write_u32(&mut image, FNT_OFFSET, 8);
        write_u16(&mut image, FNT_OFFSET + 4, 0);
        write_u16(&mut image, FNT_OFFSET + 6, 1);
        image[FNT_OFFSET + 8..FNT_OFFSET + 13].copy_from_slice(&[3, b'a', b'.', b'b', 0]);

        write_u32(&mut image, FAT_OFFSET, FILE_OFFSET as u32);
        write_u32(&mut image, FAT_OFFSET + 4, file_end as u32);
        image[FILE_OFFSET..file_end].copy_from_slice(payload);

        let crc = crc16_nintendo_ds(&image[..0x15E]);
        write_u16(&mut image, 0x15E, crc);
        image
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

    fn service() -> HostFileSystem<Cursor<Vec<u8>>> {
        let nitrofs =
            NitroFs::open(Cursor::new(synthetic_rom())).expect("NitroFS sintético válido");
        HostFileSystem::new(nitrofs)
    }

    #[test]
    fn opens_nitro_path_and_supports_partial_reads_and_seek() {
        let fs = service();
        let handle = fs.open_path("ROM:/A.B").expect("abrir por caminho");
        assert_eq!(fs.file_length(handle).unwrap(), 4);
        assert_eq!(fs.file_position(handle).unwrap(), 0);

        let mut first = [0; 2];
        assert_eq!(fs.read(handle, &mut first).unwrap(), 2);
        assert_eq!(&first, b"DA");
        assert_eq!(fs.file_position(handle).unwrap(), 2);

        assert_eq!(fs.seek(handle, -1, FileSeekOrigin::End).unwrap(), 3);
        let mut last = [0; 8];
        assert_eq!(fs.read(handle, &mut last).unwrap(), 1);
        assert_eq!(&last[..1], b"A");
        assert_eq!(fs.file_position(handle).unwrap(), 4);
        assert_eq!(fs.read(handle, &mut last).unwrap(), 0);
        assert!(matches!(
            fs.seek(handle, 1, FileSeekOrigin::End),
            Err(HostFileSystemError::SeekOutOfBounds { .. })
        ));
    }

    #[test]
    fn opens_fat_ids_and_absolute_rom_windows() {
        let fs = service();

        let by_id = fs.open_file_id(0).expect("abrir por ID FAT");
        let mut full = [0; 4];
        assert_eq!(fs.read(by_id, &mut full).unwrap(), 4);
        assert_eq!(&full, b"DATA");

        let direct = fs
            .open_rom_range(0x201, 0x204)
            .expect("abrir janela da ROM");
        assert_eq!(fs.file_length(direct).unwrap(), 3);
        let mut window = [0; 3];
        assert_eq!(fs.read(direct, &mut window).unwrap(), 3);
        assert_eq!(&window, b"ATA");

        assert!(matches!(
            fs.open_rom_range(0x100, 0x110),
            Err(HostFileSystemError::RomRangeNotFound { .. })
        ));
    }

    #[test]
    fn local_mod_overrides_paths_and_whole_fat_files_but_not_rom_subranges() {
        let root = TestRoot::new();
        fs::write(root.path().join("a.b"), b"MOD").expect("escrever override");
        let mut vfs = DataVfs::new(None).expect("VFS sem data root");
        vfs.add_mod_root(root.path()).expect("montar mod");

        let nitrofs =
            NitroFs::open(Cursor::new(synthetic_rom())).expect("NitroFS sintético válido");
        let fs = HostFileSystem::new_with_vfs(nitrofs, vfs);
        let mut output = [0; 4];

        let by_path = fs.open_path("ROM:/A.B").expect("abrir caminho no mod");
        assert_eq!(fs.file_length(by_path).unwrap(), 3);
        assert_eq!(fs.read(by_path, &mut output).unwrap(), 3);
        assert_eq!(&output[..3], b"MOD");
        fs.close(by_path).unwrap();

        let by_id = fs.open_file_id(0).expect("abrir File ID no mod");
        assert_eq!(fs.file_length(by_id).unwrap(), 3);
        assert_eq!(fs.read(by_id, &mut output).unwrap(), 3);
        assert_eq!(&output[..3], b"MOD");
        fs.close(by_id).unwrap();

        let whole = fs
            .open_rom_direct(0x200, 0x204, 0)
            .expect("faixa FAT completa usa override");
        assert_eq!(fs.file_length(whole).unwrap(), 3);
        assert_eq!(fs.read(whole, &mut output).unwrap(), 3);
        assert_eq!(&output[..3], b"MOD");
        fs.close(whole).unwrap();

        let subrange = fs
            .open_rom_direct(0x201, 0x204, u32::MAX)
            .expect("subfaixa usa os offsets originais do cartucho");
        assert_eq!(fs.file_length(subrange).unwrap(), 3);
        assert_eq!(fs.read(subrange, &mut output).unwrap(), 3);
        assert_eq!(&output[..3], b"ATA");
        fs.close(subrange).unwrap();
    }

    #[test]
    fn merges_narc_member_mods_for_path_file_id_and_full_rom_extent() {
        let base = synthetic_narc();
        let root = TestRoot::new();
        fs::create_dir_all(root.path().join("a.b")).expect("diretório de overrides");
        fs::write(root.path().join("a.b/1.nclr"), b"patched-member")
            .expect("escrever substituição de membro");
        fs::write(root.path().join("a.b/2.dat"), b"new-member").expect("adicionar membro");

        let mut vfs = DataVfs::new(None).expect("VFS sem data root");
        vfs.add_mod_root(root.path()).expect("montar mod");
        let nitrofs = NitroFs::open(Cursor::new(synthetic_rom_with_payload(&base)))
            .expect("NitroFS com NARC sintético");
        let fs = HostFileSystem::new_with_vfs(nitrofs, vfs);
        let rom_end = 0x200 + u32::try_from(base.len()).unwrap();

        for handle in [
            fs.open_path("ROM:/A.B").expect("abrir por caminho"),
            fs.open_file_id(0).expect("abrir por FAT ID"),
            fs.open_rom_direct(0x200, rom_end, 0)
                .expect("abrir extent FAT completa"),
        ] {
            let length = usize::try_from(fs.file_length(handle).unwrap()).unwrap();
            let mut bytes = vec![0; length];
            assert_eq!(fs.read(handle, &mut bytes).unwrap(), length);
            let merged = NarcArchive::parse(&bytes).expect("NARC mesclado válido");
            assert_eq!(merged.member_count(), 3);
            assert_eq!(merged.member(0), Some(&b"AB"[..]));
            assert_eq!(merged.member(1), Some(&b"patched-member"[..]));
            assert_eq!(merged.member(2), Some(&b"new-member"[..]));
            fs.close(handle).unwrap();
        }

        let strict_subrange = fs
            .open_rom_direct(0x201, rom_end, u32::MAX)
            .expect("subfaixa direta permanece ligada à ROM física");
        let mut prefix = [0; 4];
        assert_eq!(fs.read(strict_subrange, &mut prefix).unwrap(), 4);
        assert_eq!(&prefix, &base[1..5]);
        fs.close(strict_subrange).unwrap();
    }

    #[test]
    fn dynamic_mod_mounts_invalidate_cache_without_changing_existing_open_narcs() {
        let base = synthetic_narc();
        let first_root = TestRoot::new();
        let second_root = TestRoot::new();
        fs::create_dir_all(first_root.path().join("a.b")).expect("diretório do primeiro mod");
        fs::create_dir_all(second_root.path().join("a.b")).expect("diretório do segundo mod");
        fs::write(first_root.path().join("a.b/1.bin"), b"first-member").expect("primeiro override");
        fs::write(second_root.path().join("a.b/1.bin"), b"second-member")
            .expect("segundo override");

        let nitrofs = NitroFs::open(Cursor::new(synthetic_rom_with_payload(&base)))
            .expect("NitroFS sintético");
        let fs = HostFileSystem::new(nitrofs);

        fs.add_mod_root(first_root.path())
            .expect("montar primeiro mod");
        assert_eq!(fs.mod_count(), 1);
        let old_handle = fs
            .open_path("ROM:/A.B")
            .expect("abrir NARC do primeiro mod");

        fs.add_mod_root(second_root.path())
            .expect("montar segundo mod");
        assert_eq!(fs.mod_count(), 2);
        let new_handle = fs.open_path("ROM:/A.B").expect("abrir NARC atualizado");

        let read_member_one = |handle| {
            let length = usize::try_from(fs.file_length(handle).unwrap()).unwrap();
            let mut bytes = vec![0; length];
            assert_eq!(fs.read(handle, &mut bytes).unwrap(), length);
            NarcArchive::parse(&bytes)
                .expect("NARC mesclado válido")
                .member(1)
                .expect("membro modificado")
                .to_vec()
        };

        assert_eq!(read_member_one(old_handle).as_slice(), b"first-member");
        assert_eq!(read_member_one(new_handle).as_slice(), b"second-member");

        fs.close(old_handle).unwrap();
        fs.close(new_handle).unwrap();
        assert!(fs.remove_mod_root(second_root.path()).unwrap());
        assert_eq!(fs.mod_count(), 1);

        let restored = fs
            .open_path("ROM:/A.B")
            .expect("abrir após remover segundo mod");
        assert_eq!(read_member_one(restored).as_slice(), b"first-member");
        fs.close(restored).unwrap();

        assert_eq!(fs.clear_mod_roots(), 1);
        assert_eq!(fs.mod_count(), 0);
        let original = fs.open_path("ROM:/A.B").expect("abrir NARC sem mods");
        assert_eq!(read_member_one(original).as_slice(), b"CDE");
        fs.close(original).unwrap();
    }

    #[test]
    fn memory_files_keep_the_buffer_alive_and_have_independent_positions() {
        let fs = service();
        let handle = fs
            .open_memory_file(b"temporary".to_vec())
            .expect("abrir buffer");

        let mut prefix = [0; 4];
        assert_eq!(fs.read(handle, &mut prefix).unwrap(), 4);
        assert_eq!(&prefix, b"temp");
        assert_eq!(fs.file_length(handle).unwrap(), 9);
    }

    #[test]
    fn memory_files_accept_bounded_writes_and_keep_a_fixed_length() {
        let fs = service();
        let handle = fs
            .open_memory_file(b"temporary".to_vec())
            .expect("abrir buffer");
        assert_eq!(fs.seek(handle, 4, FileSeekOrigin::Start).unwrap(), 4);
        assert_eq!(fs.write(handle, b"XYZZZ!").unwrap(), 5);
        assert_eq!(fs.file_position(handle).unwrap(), 9);
        assert_eq!(fs.file_length(handle).unwrap(), 9);

        assert_eq!(fs.seek(handle, 0, FileSeekOrigin::Start).unwrap(), 0);
        let mut all = [0; 9];
        assert_eq!(fs.read(handle, &mut all).unwrap(), 9);
        assert_eq!(&all, b"tempXYZZZ");
    }

    #[test]
    fn cartridge_files_reject_writes() {
        let fs = service();
        let handle = fs.open_file_id(0).expect("abrir entrada FAT");
        assert!(matches!(
            fs.write(handle, b"changed"),
            Err(HostFileSystemError::ReadOnlyFile)
        ));
    }

    #[test]
    fn handles_are_bound_to_the_filesystem_session_that_created_them() {
        let first_service = service();
        let second_service = service();
        let handle = first_service
            .open_file_id(0)
            .expect("abrir primeiro serviço");

        assert_eq!(first_service.file_length(handle).unwrap(), 4);
        assert!(matches!(
            second_service.file_length(handle),
            Err(HostFileSystemError::InvalidHandle)
        ));
        assert!(matches!(
            second_service.close(handle),
            Err(HostFileSystemError::InvalidHandle)
        ));
    }

    #[test]
    fn closing_a_handle_invalidates_it_even_after_slot_reuse() {
        let fs = service();
        let first = fs.open_file_id(0).expect("primeiro handle");
        fs.close(first).expect("fechar primeiro");
        assert_eq!(fs.open_handle_count(), 0);
        assert!(matches!(
            fs.file_position(first),
            Err(HostFileSystemError::InvalidHandle)
        ));

        let second = fs.open_file_id(0).expect("reutilizar slot");
        assert_eq!(first.slot(), second.slot());
        assert_ne!(first.generation(), second.generation());
        assert!(matches!(
            fs.close(first),
            Err(HostFileSystemError::InvalidHandle)
        ));
        fs.close(second).expect("fechar segundo");
        assert_eq!(fs.open_handle_count(), 0);
    }

    #[test]
    fn rejects_missing_paths_and_ids_without_creating_handles() {
        let fs = service();
        assert!(matches!(
            fs.open_path("missing.file"),
            Err(HostFileSystemError::FileNotFound(_))
        ));
        assert!(matches!(
            fs.open_file_id(1),
            Err(HostFileSystemError::NitroFs(_))
        ));
        assert_eq!(fs.open_handle_count(), 0);
    }
}
