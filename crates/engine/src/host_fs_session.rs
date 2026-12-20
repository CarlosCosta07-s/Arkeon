//! Fachada de sessão com handles isolados para o serviço de arquivos.
//!
//! HostFileSystem mantém a mecânica de slots. Esta camada adiciona identidade
//! de sessão e IDs de handle monotônicos, impedindo que um handle de uma sessão
//! seja aceito por outra ou ressuscite após reutilização de slot.

use std::collections::HashMap;
use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::io::{Read, Seek};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use arkeon_cartridge::NitroFs;

use crate::data_vfs::DataVfs;
use crate::host_fs::{FileSeekOrigin, HostFileHandle, HostFileSystem, HostFileSystemError};

static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);

/// Handle opaco associado a uma única sessão de arquivos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SessionFileHandle {
    session_id: u64,
    handle_id: u64,
}

impl SessionFileHandle {
    /// Identificador monotônico do handle dentro da sessão.
    #[must_use]
    pub const fn id(self) -> u64 {
        self.handle_id
    }
}

/// Erros da fachada de arquivos isolada por sessão.
#[derive(Debug)]
pub enum SessionFileSystemError {
    /// A operação subjacente do serviço NitroFS falhou.
    Host(HostFileSystemError),
    /// O handle foi criado por outra sessão.
    ForeignSession,
    /// O handle não existe mais nesta sessão ou já foi fechado.
    InvalidHandle,
    /// O contador global de sessões esgotou seu espaço sem poder reutilizar IDs.
    SessionIdExhausted,
    /// O contador de handles desta sessão esgotou seu espaço sem poder reutilizar IDs.
    HandleIdExhausted,
}

impl Display for SessionFileSystemError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Host(error) => write!(formatter, "{error}"),
            Self::ForeignSession => {
                formatter.write_str("handle pertence a outra sessão de arquivos")
            }
            Self::InvalidHandle => formatter.write_str("handle de sessão inválido ou fechado"),
            Self::SessionIdExhausted => formatter.write_str("identificadores de sessão esgotados"),
            Self::HandleIdExhausted => {
                formatter.write_str("identificadores de handle esgotados nesta sessão")
            }
        }
    }
}

impl Error for SessionFileSystemError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Host(error) => Some(error),
            Self::ForeignSession
            | Self::InvalidHandle
            | Self::SessionIdExhausted
            | Self::HandleIdExhausted => None,
        }
    }
}

impl From<HostFileSystemError> for SessionFileSystemError {
    fn from(error: HostFileSystemError) -> Self {
        Self::Host(error)
    }
}

struct SessionState<R> {
    host: HostFileSystem<R>,
    handles: HashMap<u64, HostFileHandle>,
    next_handle_id: Option<u64>,
}

/// Serviço de arquivos cujos handles são vinculados à sessão que os criou.
///
/// Use esta fachada em futuras pontes ABI/FS do jogo. Ela nunca devolve o
/// HostFileHandle interno, nem reutiliza IDs públicos após fechar um arquivo.
pub struct SessionHostFileSystem<R> {
    session_id: u64,
    state: Mutex<SessionState<R>>,
}

impl<R: Read + Seek + Send> SessionHostFileSystem<R> {
    /// Cria uma sessão isolada sobre um NitroFS previamente validado.
    pub fn new(nitrofs: NitroFs<R>) -> Result<Self, SessionFileSystemError> {
        Self::new_with_vfs(nitrofs, DataVfs::empty())
    }

    /// Cria uma sessão com raízes VFS previamente validadas.
    pub fn new_with_vfs(nitrofs: NitroFs<R>, vfs: DataVfs) -> Result<Self, SessionFileSystemError> {
        let session_id = NEXT_SESSION_ID
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
                current.checked_add(1)
            })
            .map_err(|_| SessionFileSystemError::SessionIdExhausted)?;

        Ok(Self {
            session_id,
            state: Mutex::new(SessionState {
                host: HostFileSystem::new_with_vfs(nitrofs, vfs),
                handles: HashMap::new(),
                next_handle_id: Some(1),
            }),
        })
    }

    /// Identificador único desta sessão no processo atual.
    #[must_use]
    pub const fn session_id(&self) -> u64 {
        self.session_id
    }

    fn lock(&self) -> MutexGuard<'_, SessionState<R>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn register(
        &self,
        state: &mut SessionState<R>,
        host_handle: HostFileHandle,
    ) -> Result<SessionFileHandle, SessionFileSystemError> {
        let Some(handle_id) = state.next_handle_id else {
            let _ = state.host.close(host_handle);
            return Err(SessionFileSystemError::HandleIdExhausted);
        };

        state.next_handle_id = handle_id.checked_add(1);
        if state.handles.insert(handle_id, host_handle).is_some() {
            let _ = state.host.close(host_handle);
            return Err(SessionFileSystemError::HandleIdExhausted);
        }

        Ok(SessionFileHandle {
            session_id: self.session_id,
            handle_id,
        })
    }

    fn resolve(
        &self,
        state: &SessionState<R>,
        handle: SessionFileHandle,
    ) -> Result<HostFileHandle, SessionFileSystemError> {
        if handle.session_id != self.session_id {
            return Err(SessionFileSystemError::ForeignSession);
        }

        state
            .handles
            .get(&handle.handle_id)
            .copied()
            .ok_or(SessionFileSystemError::InvalidHandle)
    }

    /// Abre um caminho FNT e cria um handle público pertencente à sessão.
    pub fn open_path(&self, path: &str) -> Result<SessionFileHandle, SessionFileSystemError> {
        let mut state = self.lock();
        let handle = state.host.open_path(path)?;
        self.register(&mut state, handle)
    }

    /// Resolve um caminho NitroFS para o File ID validado na FAT.
    #[must_use]
    pub fn file_id_by_path(&self, path: &str) -> Option<u16> {
        self.lock().host.file_id_by_path(path)
    }

    /// Extensão FAT absoluta de uma entrada do ROM principal.
    #[must_use]
    pub fn file_extent_by_id(&self, file_id: u16) -> Option<(u32, u32)> {
        self.lock().host.file_extent_by_id(file_id)
    }

    /// Abre uma entrada FAT pelo File ID.
    pub fn open_file_id(&self, file_id: u16) -> Result<SessionFileHandle, SessionFileSystemError> {
        let mut state = self.lock();
        let handle = state.host.open_file_id(file_id)?;
        self.register(&mut state, handle)
    }

    /// Abre uma janela absoluta da imagem que cabe em uma entrada FAT.
    pub fn open_rom_range(
        &self,
        start: u32,
        end: u32,
    ) -> Result<SessionFileHandle, SessionFileSystemError> {
        let mut state = self.lock();
        let handle = state.host.open_rom_range(start, end)?;
        self.register(&mut state, handle)
    }

    /// Abre uma faixa do ROM principal com a seleção FAT de FS_OpenFileDirect.
    ///
    /// Um hint válido restringe a abertura àquela entrada; um hint fora da FAT
    /// solicita a busca da primeira entrada que contém a faixa.
    pub fn open_rom_direct(
        &self,
        start: u32,
        end: u32,
        file_id_hint: u32,
    ) -> Result<SessionFileHandle, SessionFileSystemError> {
        let mut state = self.lock();
        let handle = state.host.open_rom_direct(start, end, file_id_hint)?;
        self.register(&mut state, handle)
    }

    /// Cria um arquivo temporário mutável em memória de comprimento fixo.
    pub fn open_memory_file(
        &self,
        bytes: Vec<u8>,
    ) -> Result<SessionFileHandle, SessionFileSystemError> {
        let mut state = self.lock();
        let handle = state.host.open_memory_file(bytes)?;
        self.register(&mut state, handle)
    }

    /// Lê bytes do arquivo. A leitura pode ser curta no fim do arquivo.
    pub fn read(
        &self,
        handle: SessionFileHandle,
        destination: &mut [u8],
    ) -> Result<usize, SessionFileSystemError> {
        let state = self.lock();
        let host_handle = self.resolve(&state, handle)?;
        Ok(state.host.read(host_handle, destination)?)
    }

    /// Lê uma faixa absoluta da imagem ROM sem alterar handles de arquivo.
    ///
    /// O acesso é serializado pela sessão e usa a validação de limites do NitroFS.
    pub fn read_rom_image_range(
        &self,
        offset: u32,
        destination: &mut [u8],
    ) -> Result<(), SessionFileSystemError> {
        let state = self.lock();
        state.host.read_rom_image_range(offset, destination)?;
        Ok(())
    }

    /// Escreve em arquivo temporário em memória; arquivos do cartucho são somente leitura.
    pub fn write(
        &self,
        handle: SessionFileHandle,
        source: &[u8],
    ) -> Result<usize, SessionFileSystemError> {
        let state = self.lock();
        let host_handle = self.resolve(&state, handle)?;
        Ok(state.host.write(host_handle, source)?)
    }

    /// Move o cursor; a semântica de clamp NitroSDK será aplicada pelo adaptador C.
    pub fn seek(
        &self,
        handle: SessionFileHandle,
        offset: i64,
        origin: FileSeekOrigin,
    ) -> Result<u32, SessionFileSystemError> {
        let state = self.lock();
        let host_handle = self.resolve(&state, handle)?;
        Ok(state.host.seek(host_handle, offset, origin)?)
    }

    /// Comprimento do arquivo em bytes.
    pub fn file_length(&self, handle: SessionFileHandle) -> Result<u32, SessionFileSystemError> {
        let state = self.lock();
        let host_handle = self.resolve(&state, handle)?;
        Ok(state.host.file_length(host_handle)?)
    }

    /// Posição atual em bytes.
    pub fn file_position(&self, handle: SessionFileHandle) -> Result<u32, SessionFileSystemError> {
        let state = self.lock();
        let host_handle = self.resolve(&state, handle)?;
        Ok(state.host.file_position(host_handle)?)
    }

    /// Fecha o arquivo e invalida permanentemente o handle público.
    pub fn close(&self, handle: SessionFileHandle) -> Result<(), SessionFileSystemError> {
        let mut state = self.lock();
        let host_handle = self.resolve(&state, handle)?;
        state.host.close(host_handle)?;
        state.handles.remove(&handle.handle_id);
        Ok(())
    }

    /// Monta um mod e invalida o cache para novas aberturas.
    ///
    /// Handles existentes mantêm seus streams e imagens mescladas até o fechamento.
    pub fn add_mod_root(&self, root: impl AsRef<Path>) -> Result<(), SessionFileSystemError> {
        self.lock().host.add_mod_root(root)?;
        Ok(())
    }

    /// Desmonta um mod pelo caminho canônico; retorna false se não estiver montado.
    pub fn remove_mod_root(&self, root: impl AsRef<Path>) -> Result<bool, SessionFileSystemError> {
        Ok(self.lock().host.remove_mod_root(root)?)
    }

    /// Desmonta todos os mods desta sessão.
    pub fn clear_mod_roots(&self) -> usize {
        self.lock().host.clear_mod_roots()
    }

    /// Substitui a raiz de dados extraídos.
    pub fn set_data_root(&self, root: Option<&Path>) -> Result<(), SessionFileSystemError> {
        self.lock().host.set_data_root(root)?;
        Ok(())
    }

    /// Quantidade de raízes de mods montadas nesta sessão.
    #[must_use]
    pub fn mod_count(&self) -> usize {
        self.lock().host.mod_count()
    }

    /// Número de arquivos abertos nesta sessão.
    #[must_use]
    pub fn open_handle_count(&self) -> usize {
        self.lock().handles.len()
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use arkeon_cartridge::{NitroFs, crc16_nintendo_ds};

    use super::{SessionFileSystemError, SessionHostFileSystem};

    fn write_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn synthetic_rom() -> Vec<u8> {
        const FNT_OFFSET: usize = 0x180;
        const FAT_OFFSET: usize = 0x194;
        const FILE_OFFSET: usize = 0x200;
        const FILE_END: usize = 0x204;

        let mut image = vec![0_u8; FILE_END];
        image[..10].copy_from_slice(b"POKEMON PL");
        image[0x0C..0x10].copy_from_slice(b"CPUE");
        image[0x10..0x12].copy_from_slice(b"01");
        write_u32(&mut image, 0x40, FNT_OFFSET as u32);
        write_u32(&mut image, 0x44, 13);
        write_u32(&mut image, 0x48, FAT_OFFSET as u32);
        write_u32(&mut image, 0x4C, 8);
        write_u32(&mut image, 0x80, FILE_END as u32);

        write_u32(&mut image, FNT_OFFSET, 8);
        write_u16(&mut image, FNT_OFFSET + 4, 0);
        write_u16(&mut image, FNT_OFFSET + 6, 1);
        image[FNT_OFFSET + 8..FNT_OFFSET + 13].copy_from_slice(&[3, b'a', b'.', b'b', 0]);

        write_u32(&mut image, FAT_OFFSET, FILE_OFFSET as u32);
        write_u32(&mut image, FAT_OFFSET + 4, FILE_END as u32);
        image[FILE_OFFSET..FILE_END].copy_from_slice(b"DATA");

        let crc = crc16_nintendo_ds(&image[..0x15E]);
        write_u16(&mut image, 0x15E, crc);
        image
    }

    fn service() -> SessionHostFileSystem<Cursor<Vec<u8>>> {
        let nitrofs =
            NitroFs::open(Cursor::new(synthetic_rom())).expect("NitroFS sintético válido");
        SessionHostFileSystem::new(nitrofs).expect("criar sessão isolada")
    }

    #[test]
    fn rejects_a_handle_created_by_another_session() {
        let first = service();
        let second = service();

        let first_handle = first.open_file_id(0).expect("arquivo na primeira sessão");
        let second_handle = second.open_file_id(0).expect("arquivo na segunda sessão");

        assert_eq!(first_handle.id(), second_handle.id());
        assert_ne!(first.session_id(), second.session_id());
        assert!(matches!(
            second.file_position(first_handle),
            Err(SessionFileSystemError::ForeignSession)
        ));
        assert_eq!(second.file_position(second_handle).unwrap(), 0);
    }

    #[test]
    fn closed_public_handles_are_never_reused_after_slot_reuse() {
        let session = service();
        let first = session.open_file_id(0).expect("primeiro handle");
        session.close(first).expect("fechar primeiro");

        let second = session.open_file_id(0).expect("reutilizar slot interno");
        assert_ne!(first.id(), second.id());
        assert!(matches!(
            session.file_position(first),
            Err(SessionFileSystemError::InvalidHandle)
        ));
        assert_eq!(session.file_position(second).unwrap(), 0);
    }

    #[test]
    fn session_handles_support_partial_reads_and_memory_writes() {
        let session = service();
        let cartridge_file = session.open_path("ROM:/A.B").expect("abrir NitroFS");
        let mut prefix = [0; 2];
        assert_eq!(session.read(cartridge_file, &mut prefix).unwrap(), 2);
        assert_eq!(&prefix, b"DA");

        let memory_file = session
            .open_memory_file(b"temporary".to_vec())
            .expect("abrir memória temporária");
        assert_eq!(session.write(memory_file, b"change").unwrap(), 6);
        session
            .seek(memory_file, 0, crate::host_fs::FileSeekOrigin::Start)
            .expect("voltar ao início");
        let mut bytes = [0; 6];
        assert_eq!(session.read(memory_file, &mut bytes).unwrap(), 6);
        assert_eq!(&bytes, b"change");
    }
}
