//! Tabela hospedeira que associa objetos FSFile do jogo a handles de sessão.
//!
//! O endereço do objeto C é usado somente como identidade numérica. Nenhum
//! ponteiro do host é armazenado dentro do FSFile, nem este módulo lê/escreve
//! sua representação. A futura borda C traduz os resultados tipados para os
//! campos/status da ABI de Platinum depois da medição do layout.

use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::io::{Read, Seek};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use arkeon_cartridge::NitroFs;

use crate::data_vfs::DataVfs;
use crate::host_fs_session::SessionFileSystemError;
use crate::nitro_fs_api::{NitroFileApi, NitroFileApiError};

/// Identidade numérica não nula de um objeto FSFile pertencente ao jogo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FsFileAddress(usize);

impl FsFileAddress {
    /// Constrói a identidade a partir do endereço recebido pela futura borda C.
    ///
    /// O endereço nunca é desreferenciado por esta API.
    pub fn new(address: usize) -> Result<Self, NitroFsFileRegistryError> {
        if address == 0 {
            return Err(NitroFsFileRegistryError::NullFileObject);
        }
        Ok(Self(address))
    }

    /// Endereço numérico original usado como chave.
    #[must_use]
    pub const fn get(self) -> usize {
        self.0
    }
}

/// Erros de estado ao associar objetos FSFile a handles hospedeiros.
#[derive(Debug)]
pub enum NitroFsFileRegistryError {
    /// O chamador forneceu um endereço nulo.
    NullFileObject,
    /// O objeto não recebeu FS_InitFile nesta sessão.
    FileNotInitialized,
    /// O objeto já possui um arquivo aberto.
    FileAlreadyOpen,
    /// O objeto não possui arquivo aberto.
    FileNotOpen,
    /// A operação subjacente do serviço Nitro FS falhou.
    Api(NitroFileApiError),
    /// Falha ao criar a sessão de arquivos.
    Session(SessionFileSystemError),
}

impl Display for NitroFsFileRegistryError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::NullFileObject => formatter.write_str("objeto FSFile nulo"),
            Self::FileNotInitialized => {
                formatter.write_str("FSFile não foi inicializado por FS_InitFile")
            }
            Self::FileAlreadyOpen => formatter.write_str("FSFile já possui um arquivo aberto"),
            Self::FileNotOpen => formatter.write_str("FSFile não possui arquivo aberto"),
            Self::Api(error) => write!(formatter, "{error}"),
            Self::Session(error) => write!(formatter, "{error}"),
        }
    }
}

impl Error for NitroFsFileRegistryError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Api(error) => Some(error),
            Self::Session(error) => Some(error),
            Self::NullFileObject
            | Self::FileNotInitialized
            | Self::FileAlreadyOpen
            | Self::FileNotOpen => None,
        }
    }
}

impl From<NitroFileApiError> for NitroFsFileRegistryError {
    fn from(error: NitroFileApiError) -> Self {
        Self::Api(error)
    }
}

impl From<SessionFileSystemError> for NitroFsFileRegistryError {
    fn from(error: SessionFileSystemError) -> Self {
        Self::Session(error)
    }
}

#[derive(Default)]
struct RegistryState {
    initialized: HashSet<FsFileAddress>,
    open_files: HashMap<FsFileAddress, crate::host_fs_session::SessionFileHandle>,
    reclaimed_orphans: u64,
}

/// Tabela de arquivos aberta por uma única sessão de Nitro FS.
///
/// As chamadas são sincronizadas para evitar corrida entre close/read no mesmo
/// FSFile. A tabela guarda tokens opacos de sessão; a estrutura C permanece
/// fora do Rust e não recebe ponteiros/handles hospedeiros.
pub struct NitroFsFileRegistry<R> {
    api: NitroFileApi<R>,
    state: Mutex<RegistryState>,
}

impl<R: Read + Seek + Send> NitroFsFileRegistry<R> {
    /// Cria a tabela hospedeira sobre NitroFS já validado.
    pub fn new(nitrofs: NitroFs<R>) -> Result<Self, NitroFsFileRegistryError> {
        Self::new_with_vfs(nitrofs, DataVfs::empty())
    }

    /// Cria a tabela de FSFile sobre um VFS já configurado.
    pub fn new_with_vfs(
        nitrofs: NitroFs<R>,
        vfs: DataVfs,
    ) -> Result<Self, NitroFsFileRegistryError> {
        Ok(Self {
            api: NitroFileApi::new_with_vfs(nitrofs, vfs)?,
            state: Mutex::new(RegistryState::default()),
        })
    }

    fn lock(&self) -> MutexGuard<'_, RegistryState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Marca um objeto FSFile como inicializado, equivalente ao estado lógico de FS_InitFile.
    ///
    /// O FS_InitFile do NitroSDK sobrescreve o FSFile sem verificar se ele
    /// ainda representa um arquivo aberto. Código original depende disso: o
    /// NARC_GetMemberSizeByIndexPair de Platinum abre um FSFile de pilha e
    /// retorna sem FS_CloseFile, e a próxima chamada reutiliza o mesmo
    /// endereço. Um handle ainda associado ao endereço é, portanto, órfão: ele
    /// é fechado na sessão (sem vazamento) e contado em
    /// [`Self::reclaimed_orphan_count`], em vez de continuar servindo leituras
    /// de um arquivo que o objeto C já não representa.
    pub fn init_file(&self, address: FsFileAddress) -> Result<(), NitroFsFileRegistryError> {
        let mut state = self.lock();
        if let Some(orphan) = state.open_files.remove(&address) {
            self.api.close_file(orphan)?;
            state.reclaimed_orphans = state.reclaimed_orphans.saturating_add(1);
        }
        state.initialized.insert(address);
        Ok(())
    }

    /// Handles órfãos liberados por FS_InitFile sobre um FSFile ainda aberto.
    #[must_use]
    pub fn reclaimed_orphan_count(&self) -> u64 {
        self.lock().reclaimed_orphans
    }

    /// Resolve um caminho NitroFS para o File ID da FAT, sem abrir FSFile.
    #[must_use]
    pub fn file_id_by_path(&self, path: &str) -> Option<u16> {
        self.api.file_id_by_path(path)
    }

    /// Extensão FAT absoluta associada ao File ID do ROM principal.
    #[must_use]
    pub fn file_extent_by_id(&self, file_id: u16) -> Option<(u32, u32)> {
        self.api.file_extent_by_id(file_id)
    }

    /// Abre um caminho do ROM principal no objeto FSFile indicado.
    pub fn open_file(
        &self,
        address: FsFileAddress,
        path: &str,
    ) -> Result<(), NitroFsFileRegistryError> {
        let mut state = self.lock();
        Self::ensure_initialized(&state, address)?;
        if state.open_files.contains_key(&address) {
            return Err(NitroFsFileRegistryError::FileAlreadyOpen);
        }

        let handle = self.api.open_file(path)?;
        state.open_files.insert(address, handle);
        Ok(())
    }

    /// Abre uma entrada FAT do ROM principal pelo File ID.
    ///
    /// Isto é uma operação ROM-only, não o FSFileID completo com FSArchive.
    pub fn open_rom_file_id(
        &self,
        address: FsFileAddress,
        file_id: u16,
    ) -> Result<(), NitroFsFileRegistryError> {
        let mut state = self.lock();
        Self::ensure_initialized(&state, address)?;
        if state.open_files.contains_key(&address) {
            return Err(NitroFsFileRegistryError::FileAlreadyOpen);
        }

        let handle = self.api.open_rom_file_id(file_id)?;
        state.open_files.insert(address, handle);
        Ok(())
    }

    /// Abre uma janela ROM contida em uma única entrada FAT.
    ///
    /// A janela usa offsets absolutos do cartucho. Ela não implementa ainda
    /// FS_OpenFileDirect(archive, top, bottom, file_id) por FSArchive completo.
    pub fn open_rom_range(
        &self,
        address: FsFileAddress,
        start: u32,
        end: u32,
    ) -> Result<(), NitroFsFileRegistryError> {
        let mut state = self.lock();
        Self::ensure_initialized(&state, address)?;
        if state.open_files.contains_key(&address) {
            return Err(NitroFsFileRegistryError::FileAlreadyOpen);
        }

        let handle = self.api.open_rom_range(start, end)?;
        state.open_files.insert(address, handle);
        Ok(())
    }

    /// Abre uma faixa do ROM principal seguindo FS_OpenFileDirect.
    pub fn open_rom_direct(
        &self,
        address: FsFileAddress,
        start: u32,
        end: u32,
        file_id_hint: u32,
    ) -> Result<(), NitroFsFileRegistryError> {
        let mut state = self.lock();
        Self::ensure_initialized(&state, address)?;
        if state.open_files.contains_key(&address) {
            return Err(NitroFsFileRegistryError::FileAlreadyOpen);
        }

        let handle = self.api.open_rom_direct(start, end, file_id_hint)?;
        state.open_files.insert(address, handle);
        Ok(())
    }

    /// Cria um arquivo temporário em memória com buffer de propriedade do Arkeon.
    ///
    /// Diferentemente da função C original, a fronteira Rust assume a
    /// propriedade dos bytes para evitar manter um ponteiro externo vivo.
    pub fn create_file_from_memory(
        &self,
        address: FsFileAddress,
        bytes: Vec<u8>,
    ) -> Result<(), NitroFsFileRegistryError> {
        let mut state = self.lock();
        Self::ensure_initialized(&state, address)?;
        if state.open_files.contains_key(&address) {
            return Err(NitroFsFileRegistryError::FileAlreadyOpen);
        }

        let handle = self.api.create_file_from_memory(bytes)?;
        state.open_files.insert(address, handle);
        Ok(())
    }

    /// Lê até o comprimento s32 pedido; preserva leitura curta no EOF.
    pub fn read_file(
        &self,
        address: FsFileAddress,
        destination: &mut [u8],
        requested_length: i32,
    ) -> Result<i32, NitroFsFileRegistryError> {
        let state = self.lock();
        let handle = Self::resolve_open(&state, address)?;
        Ok(self.api.read_file(handle, destination, requested_length)?)
    }

    /// Lê bytes do espaço bruto da imagem ROM para callbacks de FSArchive.
    ///
    /// A operação não requer um objeto FSFile nem altera o estado de handles;
    /// a leitura é validada contra o comprimento físico do cartucho.
    pub fn read_rom_image_range(
        &self,
        offset: u32,
        destination: &mut [u8],
    ) -> Result<(), NitroFsFileRegistryError> {
        self.api.read_rom_image_range(offset, destination)?;
        Ok(())
    }

    /// Escreve em arquivo temporário de memória; arquivos do cartucho continuam somente leitura.
    pub fn write_file(
        &self,
        address: FsFileAddress,
        source: &[u8],
        requested_length: i32,
    ) -> Result<i32, NitroFsFileRegistryError> {
        let state = self.lock();
        let handle = Self::resolve_open(&state, address)?;
        Ok(self.api.write_file(handle, source, requested_length)?)
    }

    /// Executa seek com clamp NitroSDK nos limites do arquivo.
    pub fn seek_file(
        &self,
        address: FsFileAddress,
        offset: i32,
        origin: crate::host_fs::FileSeekOrigin,
    ) -> Result<u32, NitroFsFileRegistryError> {
        let state = self.lock();
        let handle = Self::resolve_open(&state, address)?;
        Ok(self.api.seek_file(handle, offset, origin)?)
    }

    /// Comprimento do arquivo aberto.
    pub fn get_length(&self, address: FsFileAddress) -> Result<u32, NitroFsFileRegistryError> {
        let state = self.lock();
        let handle = Self::resolve_open(&state, address)?;
        Ok(self.api.get_length(handle)?)
    }

    /// Posição atual do cursor.
    pub fn get_position(&self, address: FsFileAddress) -> Result<u32, NitroFsFileRegistryError> {
        let state = self.lock();
        let handle = Self::resolve_open(&state, address)?;
        Ok(self.api.get_position(handle)?)
    }

    /// Fecha o arquivo e remove a associação do objeto FSFile.
    ///
    /// O objeto permanece inicializado e pode ser reaberto sem chamar
    /// FS_InitFile novamente, como permite o ciclo de uso do FSFile.
    pub fn close_file(&self, address: FsFileAddress) -> Result<(), NitroFsFileRegistryError> {
        let mut state = self.lock();
        let handle = Self::resolve_open(&state, address)?;
        self.api.close_file(handle)?;
        state.open_files.remove(&address);
        Ok(())
    }

    /// Monta um mod nesta sessão. Handles já abertos continuam usando seus bytes antigos.
    pub fn add_mod_root(&self, root: impl AsRef<Path>) -> Result<(), NitroFsFileRegistryError> {
        let _state = self.lock();
        self.api.add_mod_root(root)?;
        Ok(())
    }

    /// Desmonta um mod pelo caminho canônico.
    pub fn remove_mod_root(
        &self,
        root: impl AsRef<Path>,
    ) -> Result<bool, NitroFsFileRegistryError> {
        let _state = self.lock();
        Ok(self.api.remove_mod_root(root)?)
    }

    /// Desmonta todos os mods desta sessão.
    pub fn clear_mod_roots(&self) -> usize {
        let _state = self.lock();
        self.api.clear_mod_roots()
    }

    /// Substitui a raiz de dados extraídos.
    pub fn set_data_root(&self, root: Option<&Path>) -> Result<(), NitroFsFileRegistryError> {
        let _state = self.lock();
        self.api.set_data_root(root)?;
        Ok(())
    }

    /// Quantidade de raízes de mods montadas.
    #[must_use]
    pub fn mod_count(&self) -> usize {
        let _state = self.lock();
        self.api.mod_count()
    }

    /// Quantidade de objetos FSFile com arquivos abertos.
    #[must_use]
    pub fn open_file_count(&self) -> usize {
        self.lock().open_files.len()
    }

    fn ensure_initialized(
        state: &RegistryState,
        address: FsFileAddress,
    ) -> Result<(), NitroFsFileRegistryError> {
        if state.initialized.contains(&address) {
            Ok(())
        } else {
            Err(NitroFsFileRegistryError::FileNotInitialized)
        }
    }

    fn resolve_open(
        state: &RegistryState,
        address: FsFileAddress,
    ) -> Result<crate::host_fs_session::SessionFileHandle, NitroFsFileRegistryError> {
        Self::ensure_initialized(state, address)?;
        state
            .open_files
            .get(&address)
            .copied()
            .ok_or(NitroFsFileRegistryError::FileNotOpen)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use arkeon_cartridge::{NitroFs, crc16_nintendo_ds};

    use crate::host_fs::FileSeekOrigin;

    use super::{FsFileAddress, NitroFsFileRegistry, NitroFsFileRegistryError};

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

    fn registry() -> NitroFsFileRegistry<Cursor<Vec<u8>>> {
        let nitrofs = NitroFs::open(Cursor::new(synthetic_rom())).expect("NitroFS sintético");
        NitroFsFileRegistry::new(nitrofs).expect("registry Nitro FS")
    }

    #[test]
    fn rejects_null_and_uninitialized_fsfile_addresses() {
        assert!(matches!(
            FsFileAddress::new(0),
            Err(NitroFsFileRegistryError::NullFileObject)
        ));

        let registry = registry();
        let file = FsFileAddress::new(0x1000).expect("endereço FSFile");
        let mut output = [0; 4];
        assert!(matches!(
            registry.read_file(file, &mut output, 4),
            Err(NitroFsFileRegistryError::FileNotInitialized)
        ));
    }

    #[test]
    fn binds_fsfile_identity_to_a_session_handle_without_writing_host_pointers() {
        let registry = registry();
        let file = FsFileAddress::new(0x1000).expect("endereço FSFile");
        registry.init_file(file).expect("FS_InitFile lógico");
        registry
            .open_file(file, "ROM:/A.B")
            .expect("FS_OpenFile lógico");
        assert_eq!(registry.get_length(file).unwrap(), 4);

        let mut first = [0; 2];
        assert_eq!(registry.read_file(file, &mut first, 2).unwrap(), 2);
        assert_eq!(&first, b"DA");
        assert_eq!(registry.get_position(file).unwrap(), 2);
        assert_eq!(registry.seek_file(file, 0, FileSeekOrigin::End).unwrap(), 4);
        registry.close_file(file).expect("FS_CloseFile lógico");
        assert_eq!(registry.open_file_count(), 0);
        assert!(matches!(
            registry.get_length(file),
            Err(NitroFsFileRegistryError::FileNotOpen)
        ));
    }

    #[test]
    fn init_over_an_unclosed_file_releases_the_orphan_handle() {
        let registry = registry();
        let file = FsFileAddress::new(0x2400).expect("endereço FSFile");
        registry.init_file(file).expect("FS_InitFile");
        registry.open_file(file, "ROM:/A.B").expect("abrir");
        registry
            .seek_file(file, 2, FileSeekOrigin::Start)
            .expect("seek");
        assert_eq!(registry.open_file_count(), 1);

        // Mesmo endereço de pilha reutilizado sem FS_CloseFile, como em
        // NARC_GetMemberSizeByIndexPair.
        registry
            .init_file(file)
            .expect("FS_InitFile sobre handle órfão");
        assert_eq!(registry.open_file_count(), 0);
        assert_eq!(registry.reclaimed_orphan_count(), 1);
        assert!(matches!(
            registry.get_position(file),
            Err(NitroFsFileRegistryError::FileNotOpen)
        ));

        registry.open_file(file, "ROM:/A.B").expect("reabrir");
        assert_eq!(registry.get_position(file).unwrap(), 0);
        assert_eq!(registry.open_file_count(), 1);
    }

    #[test]
    fn rejects_duplicate_open_and_allows_reopen_after_close() {
        let registry = registry();
        let file = FsFileAddress::new(0x2000).expect("endereço FSFile");
        registry.init_file(file).expect("FS_InitFile");

        registry.open_rom_file_id(file, 0).expect("abrir FAT");
        assert!(matches!(
            registry.open_file(file, "ROM:/A.B"),
            Err(NitroFsFileRegistryError::FileAlreadyOpen)
        ));
        registry.close_file(file).expect("fechar FAT");

        registry
            .open_file(file, "ROM:/A.B")
            .expect("reabrir caminho");
        assert_eq!(registry.open_file_count(), 1);
    }

    #[test]
    fn converts_normalized_rom_paths_to_fat_file_ids_without_opening_a_handle() {
        let registry = registry();
        assert_eq!(registry.file_id_by_path("a.b"), Some(0));
        assert_eq!(registry.file_id_by_path("ROM:/A.B"), Some(0));
        assert_eq!(registry.file_id_by_path("/dir/../A.B"), Some(0));
        assert_eq!(registry.file_id_by_path("ROM:/MISSING"), None);
        assert_eq!(registry.open_file_count(), 0);
    }

    #[test]
    fn opens_rom_range_and_reads_only_the_selected_window() {
        let registry = registry();
        let file = FsFileAddress::new(0x2800).expect("FSFile de janela ROM");
        registry.init_file(file).expect("FS_InitFile");
        registry
            .open_rom_range(file, 0x201, 0x204)
            .expect("FS_OpenFileDirect por janela");

        assert_eq!(registry.get_length(file).unwrap(), 3);
        let mut bytes = [0; 4];
        assert_eq!(registry.read_file(file, &mut bytes, 4).unwrap(), 3);
        assert_eq!(&bytes[..3], b"ATA");
        assert_eq!(registry.get_position(file).unwrap(), 3);
        registry.close_file(file).expect("fechar janela ROM");
    }

    #[test]
    fn creates_owned_memory_file_and_allows_bounded_writes() {
        let registry = registry();
        let file = FsFileAddress::new(0x2900).expect("FSFile de memória");
        registry.init_file(file).expect("FS_InitFile");
        registry
            .create_file_from_memory(file, b"TEMP".to_vec())
            .expect("FS_CreateFileFromMemory");

        let mut bytes = [0; 4];
        assert_eq!(registry.read_file(file, &mut bytes, 4).unwrap(), 4);
        assert_eq!(&bytes, b"TEMP");
        assert_eq!(
            registry.seek_file(file, 0, FileSeekOrigin::Start).unwrap(),
            0
        );
        assert_eq!(registry.write_file(file, b"TEST", 4).unwrap(), 4);
        assert_eq!(
            registry.seek_file(file, 0, FileSeekOrigin::Start).unwrap(),
            0
        );
        assert_eq!(registry.read_file(file, &mut bytes, 4).unwrap(), 4);
        assert_eq!(&bytes, b"TEST");
        registry
            .close_file(file)
            .expect("fechar arquivo temporário");
    }

    #[test]
    fn rejects_invalid_rom_ranges_without_opening_the_fsfile() {
        let registry = registry();
        let file = FsFileAddress::new(0x2A00).expect("FSFile de janela");
        registry.init_file(file).unwrap();

        assert!(registry.open_rom_range(file, 0x204, 0x200).is_err());
        assert!(matches!(
            registry.get_length(file),
            Err(NitroFsFileRegistryError::FileNotOpen)
        ));
    }

    #[test]
    fn tracks_multiple_fsfile_objects_independently() {
        let registry = registry();
        let first = FsFileAddress::new(0x3000).expect("primeiro FSFile");
        let second = FsFileAddress::new(0x4000).expect("segundo FSFile");
        registry.init_file(first).unwrap();
        registry.init_file(second).unwrap();
        registry.open_file(first, "ROM:/A.B").unwrap();
        registry.open_rom_file_id(second, 0).unwrap();

        assert_eq!(registry.open_file_count(), 2);
        registry.close_file(first).unwrap();
        assert_eq!(registry.open_file_count(), 1);
        registry.close_file(second).unwrap();
        assert_eq!(registry.open_file_count(), 0);
    }
}
