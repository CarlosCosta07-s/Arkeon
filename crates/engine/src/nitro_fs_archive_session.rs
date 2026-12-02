//! Proprietário de sessão que liga NitroFsRuntime ao registry de archives.
//!
//! Este módulo fornece a associação de sessão que o registry de tokens exige.
//! Não aloca a estrutura guest FSArchive nem exporta funções C NitroSDK.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::io::{Read, Seek};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use arkeon_ds_services::{
    OsArenaAllocation, OsArenaId, PlatinumHeapRuntime, PlatinumHeapRuntimeError,
};

use arkeon_pokeplatinum::{
    FS_ARCHIVE_FLAG_LOADED, FS_ARCHIVE_FLAG_REGISTER, FS_ARCHIVE_FLAG_TABLE_LOAD,
    FsArchiveNameWire, FsArchiveWire,
};

use crate::data_vfs::DataVfs;
use crate::guest_archive::{GuestArchiveAccessError, read_fs_archive, write_fs_archive};
use crate::guest_memory::{GuestAddress, GuestMemoryMap};
use crate::nitro_fs_archive_registry::{
    ArchiveBinding, ArchiveRegistrationId, FsArchiveLease, FsArchiveRegistryError,
    FsArchiveTokenRegistry, GuestArchiveToken, NitroFsSessionKey,
};
use crate::nitro_fs_file_registry::{FsFileAddress, NitroFsFileRegistry, NitroFsFileRegistryError};
use crate::nitro_fs_file_runtime::{
    NitroFsFileRegistryAccess, NitroFsFileRuntime,
};
use crate::nitro_fs_runtime::{NitroFsRuntime, NitroFsRuntimeError};
use crate::nitro_fs_tables::{NitroFsLoadedTables, NitroFsTableView};

static NEXT_RUNTIME_SESSION_KEY: AtomicU64 = AtomicU64::new(1);

/// Falhas no ciclo de vida da sessão NitroFS com archive ROM.
#[derive(Debug)]
pub enum NitroFsArchiveSessionError {
    /// Falha na montagem ou operação do runtime NitroFS.
    Runtime(NitroFsRuntimeError),
    /// Falha ao registrar, resolver, adquirir ou remover o archive guest.
    Archive(FsArchiveRegistryError),
    /// Falha ao reservar, acessar ou liberar a Main Arena de Platinum.
    Heap(PlatinumHeapRuntimeError),
    /// Falha ao converter um caminho ou operar um FSFile da sessão.
    FileRegistry(NitroFsFileRegistryError),
    /// Falha ao acessar a estrutura FSArchive wire na memória guest.
    GuestArchive(GuestArchiveAccessError),
    /// O contador de chaves de runtime esgotou sem permitir reutilização.
    SessionKeyExhausted,
    /// A sessão ainda não recebeu FS_Init.
    NotInitialized,
    /// O archive ROM principal ainda não foi registrado.
    MainRomNotRegistered,
    /// O archive ROM já foi registrado nesta sessão.
    MainRomAlreadyRegistered,
    /// O objeto guest não contém o nome/flag de registro do archive ROM.
    MainRomWireNotRegistered,
    /// O FSArchive wire já foi marcado como carregado.
    ArchiveWireAlreadyLoaded,
    /// O tamanho da tabela original não cabe no campo u32 do FSArchive.
    ArchiveTableSizeOverflow(&'static str),
    /// O caminho FNT não existe no archive ROM principal.
    PathNotFound(String),
    /// O File ID pertence a outro token guest ou outra sessão NitroFS.
    ForeignArchiveFileId,
    /// O campo u32 de FSFileID não cabe no intervalo de File IDs FAT do NitroFS.
    FileIdOutOfRange(u32),
    /// Ainda existem objetos FSFile abertos.
    OpenFilesRemain {
        /// Quantidade de FSFile com arquivos abertos.
        count: usize,
    },
    /// As tabelas FAT/FNT ainda estão marcadas como carregadas.
    TablesStillLoaded,
    /// Ainda há leases de archive ativos.
    ArchiveLeasesRemain {
        /// Quantidade de consumidores com lease ativo.
        count: usize,
    },
    /// As tabelas já possuem uma reserva Main Arena nesta sessão.
    MainArenaTablesAlreadyLoaded,
    /// Não existe uma reserva Main Arena de tabelas nesta sessão.
    MainArenaTablesNotLoaded,
    /// A tabela foi carregada em Main Arena e deve usar o unload específico do heap.
    MainArenaReservationStillActive,
}

impl Display for NitroFsArchiveSessionError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Runtime(error) => write!(formatter, "{error}"),
            Self::Archive(error) => write!(formatter, "{error}"),
            Self::Heap(error) => write!(formatter, "{error}"),
            Self::FileRegistry(error) => write!(formatter, "{error}"),
            Self::GuestArchive(error) => write!(formatter, "{error}"),
            Self::SessionKeyExhausted => formatter.write_str("chaves de sessão NitroFS esgotadas"),
            Self::NotInitialized => {
                formatter.write_str("Nitro FS precisa receber FS_Init antes do registro do archive")
            }
            Self::MainRomNotRegistered => {
                formatter.write_str("archive ROM principal não registrado nesta sessão")
            }
            Self::MainRomAlreadyRegistered => {
                formatter.write_str("archive ROM principal já registrado nesta sessão")
            }
            Self::MainRomWireNotRegistered => {
                formatter.write_str("wire FSArchive não está registrado como archive rom")
            }
            Self::ArchiveWireAlreadyLoaded => {
                formatter.write_str("wire FSArchive já foi marcado como carregado")
            }
            Self::ArchiveTableSizeOverflow(table) => {
                write!(
                    formatter,
                    "tamanho da tabela {table} não cabe no campo u32 do FSArchive"
                )
            }
            Self::PathNotFound(path) => {
                write!(formatter, "caminho não encontrado no FNT do ROM: {path}")
            }
            Self::ForeignArchiveFileId => {
                formatter.write_str("FSFileID guest pertence a outro archive ou sessão NitroFS")
            }
            Self::FileIdOutOfRange(file_id) => write!(
                formatter,
                "File ID {file_id} não cabe no intervalo de 16 bits do FNT/FAT NitroFS"
            ),
            Self::OpenFilesRemain { count } => write!(
                formatter,
                "a sessão ainda possui {count} arquivo(s) aberto(s)"
            ),
            Self::TablesStillLoaded => {
                formatter.write_str("as tabelas FAT/FNT ainda estão registradas nesta sessão")
            }
            Self::ArchiveLeasesRemain { count } => write!(
                formatter,
                "a sessão ainda possui {count} lease(s) de archive ativo(s)"
            ),
            Self::MainArenaTablesAlreadyLoaded => {
                formatter.write_str("as tabelas já ocupam uma reserva da Main Arena")
            }
            Self::MainArenaTablesNotLoaded => {
                formatter.write_str("não existe reserva de tabelas na Main Arena")
            }
            Self::MainArenaReservationStillActive => {
                formatter.write_str("use unload_tables_from_main_arena para liberar a reserva")
            }
        }
    }
}

impl Error for NitroFsArchiveSessionError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Runtime(error) => Some(error),
            Self::Archive(error) => Some(error),
            Self::Heap(error) => Some(error),
            Self::FileRegistry(error) => Some(error),
            Self::GuestArchive(error) => Some(error),
            Self::SessionKeyExhausted
            | Self::NotInitialized
            | Self::MainRomNotRegistered
            | Self::MainRomAlreadyRegistered
            | Self::MainRomWireNotRegistered
            | Self::ArchiveWireAlreadyLoaded
            | Self::ArchiveTableSizeOverflow(_)
            | Self::ForeignArchiveFileId
            | Self::FileIdOutOfRange(_)
            | Self::PathNotFound(_)
            | Self::OpenFilesRemain { .. }
            | Self::TablesStillLoaded
            | Self::ArchiveLeasesRemain { .. }
            | Self::MainArenaTablesAlreadyLoaded
            | Self::MainArenaTablesNotLoaded
            | Self::MainArenaReservationStillActive => None,
        }
    }
}

impl From<NitroFsRuntimeError> for NitroFsArchiveSessionError {
    fn from(error: NitroFsRuntimeError) -> Self {
        Self::Runtime(error)
    }
}

impl From<FsArchiveRegistryError> for NitroFsArchiveSessionError {
    fn from(error: FsArchiveRegistryError) -> Self {
        Self::Archive(error)
    }
}

impl From<PlatinumHeapRuntimeError> for NitroFsArchiveSessionError {
    fn from(error: PlatinumHeapRuntimeError) -> Self {
        Self::Heap(error)
    }
}

impl From<NitroFsFileRegistryError> for NitroFsArchiveSessionError {
    fn from(error: NitroFsFileRegistryError) -> Self {
        Self::FileRegistry(error)
    }
}

impl From<GuestArchiveAccessError> for NitroFsArchiveSessionError {
    fn from(error: GuestArchiveAccessError) -> Self {
        Self::GuestArchive(error)
    }
}

/// Sessão dona do runtime NitroFS e da associação de archive principal.
///
/// O runtime e o registry de arquivos ficam encapsulados. Consumidores entram
/// pelo método with_files, que mantém um lease do archive durante a operação.
/// Um FSFile que continuar aberto impede unload/unregister até receber close.
pub struct NitroFsArchiveSession<'reader, R> {
    runtime: NitroFsRuntime<'reader, R>,
    archives: Arc<FsArchiveTokenRegistry>,
    session_key: NitroFsSessionKey,
    main_rom_token: Option<GuestArchiveToken>,
    file_lifetime_lease: Mutex<Option<FsArchiveLease>>,
    main_arena_table_reservation: Option<OsArenaAllocation>,
}

/// Offsets e tamanhos originais FAT/FNT do archive ROM dentro da imagem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NitroFsArchiveImageLayout {
    /// Offset original da FAT na imagem de cartucho.
    pub fat_image_offset: u32,
    /// Comprimento original da FAT em bytes.
    pub fat_size: usize,
    /// Offset original da FNT na imagem de cartucho.
    pub fnt_image_offset: u32,
    /// Comprimento original da FNT em bytes.
    pub fnt_size: usize,
}

/// Representação wire de FSFileID: token guest do archive e File ID.
///
/// O ABI DS contém dois u32 (8 bytes). `arc` é um token guest, nunca um
/// ponteiro nativo do processo host. O formato não carrega sessão nem geração;
/// o identificador Rust `NitroFsArchiveFileId` adiciona essas validações.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FsFileIdWire {
    /// Token guest de FSArchive.
    pub arc: u32,
    /// Índice da entrada FAT no archive.
    pub file_id: u32,
}

impl FsFileIdWire {
    /// Cria o par de valores wire sem converter o token em ponteiro.
    #[must_use]
    pub const fn new(arc: u32, file_id: u32) -> Self {
        Self { arc, file_id }
    }
}

/// FSFileID validado, associado ao archive ROM e à sessão que o resolveu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NitroFsArchiveFileId {
    session_key: NitroFsSessionKey,
    archive_token: GuestArchiveToken,
    registration_id: ArchiveRegistrationId,
    file_id: u16,
}

impl NitroFsArchiveFileId {
    /// Token guest FSArchive que o wire FSFileID deve carregar.
    #[must_use]
    pub const fn archive_token(self) -> GuestArchiveToken {
        self.archive_token
    }

    /// Geração de registro do archive; muda depois de unregister/re-register.
    #[must_use]
    pub const fn registration_id(self) -> ArchiveRegistrationId {
        self.registration_id
    }

    /// Identificador da entrada FAT resolvida pelo FNT.
    #[must_use]
    pub const fn file_id(self) -> u16 {
        self.file_id
    }

    /// Chave da sessão que emitiu este identificador.
    #[must_use]
    pub const fn session_key(self) -> NitroFsSessionKey {
        self.session_key
    }

    /// Converte para os oito bytes públicos do FSFileID, perdendo a geração Rust.
    ///
    /// O valor wire só é válido enquanto o archive guest nessa mesma posição
    /// continuar registrado. O ABI original não possui um campo de geração.
    #[must_use]
    pub const fn to_wire(self) -> FsFileIdWire {
        FsFileIdWire::new(self.archive_token.get(), self.file_id as u32)
    }
}

/// Visão FAT/FNT que mantém o archive ROM vivo enquanto os slices estiverem em uso.
#[derive(Debug)]
pub struct NitroFsArchiveTableView<'buffer> {
    view: NitroFsTableView<'buffer>,
    _archive_lease: FsArchiveLease,
}

impl<'buffer> NitroFsArchiveTableView<'buffer> {
    /// FAT carregada no buffer emprestado.
    #[must_use]
    pub fn fat(&self) -> &'buffer [u8] {
        self.view.fat()
    }

    /// FNT carregada no buffer emprestado.
    #[must_use]
    pub fn fnt(&self) -> &'buffer [u8] {
        self.view.fnt()
    }

    /// Offsets e comprimentos da FAT/FNT dentro do buffer.
    #[must_use]
    pub const fn layout(&self) -> NitroFsLoadedTables {
        self.view.layout()
    }
}

impl<'reader, R: Read + Seek + Send> NitroFsArchiveSession<'reader, R> {
    /// Cria uma sessão sobre um leitor e um registry de archives compartilhado.
    pub fn new(
        reader: &'reader mut R,
        archives: Arc<FsArchiveTokenRegistry>,
    ) -> Result<Self, NitroFsArchiveSessionError> {
        Self::new_with_vfs(reader, archives, DataVfs::empty())
    }

    /// Cria a sessão NitroFS com raiz de dados e mods previamente montados.
    pub fn new_with_vfs(
        reader: &'reader mut R,
        archives: Arc<FsArchiveTokenRegistry>,
        vfs: DataVfs,
    ) -> Result<Self, NitroFsArchiveSessionError> {
        let runtime =
            NitroFsRuntime::new_with_archive_registry_and_vfs(reader, Arc::clone(&archives), vfs)?;
        let key = NEXT_RUNTIME_SESSION_KEY
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
                current.checked_add(1)
            })
            .map_err(|_| NitroFsArchiveSessionError::SessionKeyExhausted)?;
        let session_key = NitroFsSessionKey::new(key)?;

        Ok(Self {
            runtime,
            archives,
            session_key,
            main_rom_token: None,
            file_lifetime_lease: Mutex::new(None),
            main_arena_table_reservation: None,
        })
    }

    /// Chave única que associa o archive guest ao runtime desta sessão.
    #[must_use]
    pub const fn session_key(&self) -> NitroFsSessionKey {
        self.session_key
    }

    /// Inicializa o estado lógico equivalente a FS_Init(default_dma_no).
    pub fn init(&self, default_dma_no: u32) -> Result<(), NitroFsArchiveSessionError> {
        self.runtime.init(default_dma_no)?;
        Ok(())
    }

    /// Informa se o estado lógico Nitro FS foi inicializado.
    #[must_use]
    pub fn is_initialized(&self) -> bool {
        self.runtime.is_initialized()
    }

    /// Registra o token guest previamente reservado para o archive ROM.
    ///
    /// A alocação do objeto guest FSArchive deve pertencer ao planejador de
    /// memória guest. Esta função só cria a associação segura token -> sessão.
    pub fn register_main_rom(
        &mut self,
        guest_token: GuestArchiveToken,
    ) -> Result<ArchiveBinding, NitroFsArchiveSessionError> {
        if !self.runtime.is_initialized() {
            return Err(NitroFsArchiveSessionError::NotInitialized);
        }
        if self.main_rom_token.is_some() {
            return Err(NitroFsArchiveSessionError::MainRomAlreadyRegistered);
        }

        let binding = self
            .archives
            .register_main_rom(guest_token, self.session_key)?;
        self.main_rom_token = Some(guest_token);
        Ok(binding)
    }

    /// Registra o archive ROM e inicializa seu wire object em memória guest mapeada.
    ///
    /// A operação espelha apenas FS_InitArchive + FS_RegisterArchiveName:
    /// grava o nome "rom", links/filas nulos e a flag REGISTER. Não marca LOADED
    /// nem cria callbacks; isso exige a próxima etapa do runtime.
    ///
    /// Se a escrita do wire falhar, o binding recém-criado é removido antes de
    /// retornar o erro, evitando deixar um archive lógico sem objeto guest.
    pub fn register_main_rom_wire(
        &mut self,
        guest_token: GuestArchiveToken,
        memory: &mut GuestMemoryMap<'_>,
    ) -> Result<ArchiveBinding, NitroFsArchiveSessionError> {
        if !self.runtime.is_initialized() {
            return Err(NitroFsArchiveSessionError::NotInitialized);
        }
        if self.main_rom_token.is_some() {
            return Err(NitroFsArchiveSessionError::MainRomAlreadyRegistered);
        }

        let binding = self
            .archives
            .register_main_rom(guest_token, self.session_key)?;
        let archive = FsArchiveWire {
            name: FsArchiveNameWire { bytes: *b"rom\0" },
            flag: FS_ARCHIVE_FLAG_REGISTER,
            ..FsArchiveWire::default()
        };
        let address = GuestAddress::new(guest_token.get());
        if let Err(error) = write_fs_archive(memory, address, &archive) {
            let _ = self
                .archives
                .unregister_main_rom(guest_token, self.session_key);
            return Err(error.into());
        }

        self.main_rom_token = Some(guest_token);
        Ok(binding)
    }

    /// Desregistra o archive ROM e limpa nome/links/flag REGISTER no wire guest.
    ///
    /// O wire é lido antes da mutação para validar alinhamento e extensão. Se a
    /// remoção no registry não puder ser concluída (por exemplo, por um lease
    /// concorrente), a representação anterior é restaurada.
    pub fn unregister_main_rom_wire(
        &mut self,
        memory: &mut GuestMemoryMap<'_>,
    ) -> Result<ArchiveBinding, NitroFsArchiveSessionError> {
        let token = self
            .main_rom_token
            .ok_or(NitroFsArchiveSessionError::MainRomNotRegistered)?;
        let address = GuestAddress::new(token.get());
        let previous = read_fs_archive(memory, address)?;

        self.ensure_archive_idle()?;
        if self.main_arena_table_reservation.is_some() {
            return Err(NitroFsArchiveSessionError::MainArenaReservationStillActive);
        }
        if self.runtime.loaded_tables().is_some() {
            return Err(NitroFsArchiveSessionError::TablesStillLoaded);
        }

        let mut released = previous;
        released.name = FsArchiveNameWire::default();
        released.next = Default::default();
        released.prev = Default::default();
        released.flag &= !FS_ARCHIVE_FLAG_REGISTER;
        write_fs_archive(memory, address, &released)?;

        match self.archives.unregister_main_rom(token, self.session_key) {
            Ok(binding) => {
                self.main_rom_token = None;
                Ok(binding)
            }
            Err(error) => {
                write_fs_archive(memory, address, &previous)?;
                Err(error.into())
            }
        }
    }

    /// Preenche os campos de imagem do FSArchive wire com FAT/FNT do cartucho.
    ///
    /// Espelha somente os campos escalares de FS_LoadArchive: base zero,
    /// offsets/tamanhos de origem e backups FAT/FNT. Os callbacks permanecem
    /// inalterados e a flag LOADED não é ativada, pois a resolução de leitura
    /// host ainda não está ligada à ABI C.
    ///
    /// Recusa wire não registrado, archive já carregado ou tabelas que já
    /// tenham sido copiadas para uma reserva/buffer do runtime.
    pub fn configure_main_rom_wire_image(
        &self,
        memory: &mut GuestMemoryMap<'_>,
    ) -> Result<NitroFsArchiveImageLayout, NitroFsArchiveSessionError> {
        let _lease = self.acquire_main_rom()?;
        if self.runtime.loaded_tables().is_some() {
            return Err(NitroFsArchiveSessionError::TablesStillLoaded);
        }

        let token = self
            .main_rom_token
            .ok_or(NitroFsArchiveSessionError::MainRomNotRegistered)?;
        let address = GuestAddress::new(token.get());
        let mut archive = read_fs_archive(memory, address)?;

        if archive.name.bytes != *b"rom\0" || archive.flag & FS_ARCHIVE_FLAG_REGISTER == 0 {
            return Err(NitroFsArchiveSessionError::MainRomWireNotRegistered);
        }
        if archive.flag & FS_ARCHIVE_FLAG_LOADED != 0 {
            return Err(NitroFsArchiveSessionError::ArchiveWireAlreadyLoaded);
        }
        if archive.flag & FS_ARCHIVE_FLAG_TABLE_LOAD != 0 {
            return Err(NitroFsArchiveSessionError::TablesStillLoaded);
        }

        let layout = NitroFsArchiveImageLayout {
            fat_image_offset: self.runtime.fat_image_offset(),
            fat_size: self.runtime.fat_size(),
            fnt_image_offset: self.runtime.fnt_image_offset(),
            fnt_size: self.runtime.fnt_size(),
        };
        let fat_size = u32::try_from(layout.fat_size)
            .map_err(|_| NitroFsArchiveSessionError::ArchiveTableSizeOverflow("FAT"))?;
        let fnt_size = u32::try_from(layout.fnt_size)
            .map_err(|_| NitroFsArchiveSessionError::ArchiveTableSizeOverflow("FNT"))?;

        archive.base = 0;
        archive.fat = layout.fat_image_offset;
        archive.fat_size = fat_size;
        archive.fnt = layout.fnt_image_offset;
        archive.fnt_size = fnt_size;
        archive.fat_bak = layout.fat_image_offset;
        archive.fnt_bak = layout.fnt_image_offset;

        write_fs_archive(memory, address, &archive)?;
        Ok(layout)
    }

    /// Snapshot do layout FAT/FNT original do archive ROM registrado.
    ///
    /// A leitura mantém um lease durante a consulta dos metadados. Os offsets
    /// apontam para a imagem de cartucho; não são as posições da cópia alinhada
    /// que FS_LoadTable escreve no buffer do jogo.
    pub fn main_rom_image_layout(
        &self,
    ) -> Result<NitroFsArchiveImageLayout, NitroFsArchiveSessionError> {
        let _lease = self.acquire_main_rom()?;
        Ok(NitroFsArchiveImageLayout {
            fat_image_offset: self.runtime.fat_image_offset(),
            fat_size: self.runtime.fat_size(),
            fnt_image_offset: self.runtime.fnt_image_offset(),
            fnt_size: self.runtime.fnt_size(),
        })
    }

    /// Binding atual do archive ROM, se registrado.
    pub fn main_rom_binding(&self) -> Result<ArchiveBinding, NitroFsArchiveSessionError> {
        let token = self
            .main_rom_token
            .ok_or(NitroFsArchiveSessionError::MainRomNotRegistered)?;
        Ok(self.archives.resolve(token)?)
    }

    /// Converte caminho NitroFS em um FSFileID associado ao archive ROM desta sessão.
    ///
    /// A consulta usa a tabela FNT já validada. O identificador resultante
    /// carrega token guest e chave de sessão; não contém ponteiro hospedeiro.
    pub fn convert_path_to_file_id(
        &self,
        path: &str,
    ) -> Result<NitroFsArchiveFileId, NitroFsArchiveSessionError> {
        let lease = self.acquire_main_rom()?;
        let binding = lease.binding();
        let file_id = self
            .runtime
            .files()
            .file_id_by_path(path)
            .ok_or_else(|| NitroFsArchiveSessionError::PathNotFound(path.to_owned()))?;
        Ok(NitroFsArchiveFileId {
            session_key: self.session_key,
            archive_token: binding.guest_token(),
            registration_id: binding.registration_id(),
            file_id,
        })
    }

    /// Converte um caminho FNT diretamente para os oito bytes wire de FSFileID.
    ///
    /// A conversão valida o archive ROM e a sessão antes de expor o token guest.
    pub fn convert_path_to_wire_file_id(
        &self,
        path: &str,
    ) -> Result<FsFileIdWire, NitroFsArchiveSessionError> {
        Ok(self.convert_path_to_file_id(path)?.to_wire())
    }

    /// Abre um FSFile usando o par wire `{ arc, file_id }` do NitroSDK.
    ///
    /// O token `arc` é comparado com o archive ROM atual e nunca dereferenciado.
    /// Como o wire FSFileID não carrega sessão/geração, essa validação só pode
    /// confirmar o archive atualmente registrado; IDs Rust tipados continuam
    /// usando a geração para rejeitar valores antigos após re-registro.
    pub fn open_main_rom_wire_file_id(
        &self,
        address: FsFileAddress,
        wire_id: FsFileIdWire,
    ) -> Result<(), NitroFsArchiveSessionError> {
        let guest_token = GuestArchiveToken::new(wire_id.arc)?;
        let binding = self.main_rom_binding()?;
        if binding.session_key() != self.session_key || binding.guest_token() != guest_token {
            return Err(NitroFsArchiveSessionError::ForeignArchiveFileId);
        }
        let file_id = u16::try_from(wire_id.file_id)
            .map_err(|_| NitroFsArchiveSessionError::FileIdOutOfRange(wire_id.file_id))?;
        let validated = NitroFsArchiveFileId {
            session_key: self.session_key,
            archive_token: guest_token,
            registration_id: binding.registration_id(),
            file_id,
        };
        self.open_main_rom_file_id(address, validated)
    }

    /// Abre um FSFile já inicializado usando um FSFileID desta sessão.
    ///
    /// Rejeita IDs criados por outra sessão ou associados a outro archive antes
    /// de adquirir o handle de arquivo. A closure mantém a lease enquanto a
    /// operação associa o handle persistente ao FSFile.
    pub fn open_main_rom_file_id(
        &self,
        address: FsFileAddress,
        file_id: NitroFsArchiveFileId,
    ) -> Result<(), NitroFsArchiveSessionError> {
        if file_id.session_key != self.session_key {
            return Err(NitroFsArchiveSessionError::ForeignArchiveFileId);
        }
        let binding = self.main_rom_binding()?;
        if file_id.archive_token != binding.guest_token()
            || file_id.registration_id != binding.registration_id()
        {
            return Err(NitroFsArchiveSessionError::ForeignArchiveFileId);
        }
        self.with_files(|files| files.open_rom_file_id(address, file_id.file_id))??;
        Ok(())
    }

    /// Abre uma faixa do archive ROM principal com a semântica de FS_OpenFileDirect.
    ///
    /// O token do archive é resolvido pela sessão; nenhum ponteiro guest é
    /// convertido em ponteiro nativo. Archives arbitrários ainda não são aceitos.
    pub fn open_main_rom_direct(
        &self,
        address: FsFileAddress,
        start: u32,
        end: u32,
        file_id_hint: u32,
    ) -> Result<(), NitroFsArchiveSessionError> {
        self.with_files(|files| files.open_rom_direct(address, start, end, file_id_hint))??;
        Ok(())
    }

    /// Lê uma faixa absoluta do cartucho enquanto mantém o archive ROM leased.
    ///
    /// Este é o backend síncrono candidato aos callbacks de leitura do
    /// FSArchive ROM. Não escreve tokens/callbacks no wire, não altera cursores
    /// FSFile e não marca o archive como LOADED.
    pub fn read_main_rom_image_range(
        &self,
        offset: u32,
        destination: &mut [u8],
    ) -> Result<(), NitroFsArchiveSessionError> {
        let _lease = self.acquire_main_rom()?;
        self.runtime.read_rom_image_range(offset, destination)?;
        Ok(())
    }

    /// Adquire um lease explícito para uma operação que usa o archive ROM.
    pub fn acquire_main_rom(&self) -> Result<FsArchiveLease, NitroFsArchiveSessionError> {
        let token = self
            .main_rom_token
            .ok_or(NitroFsArchiveSessionError::MainRomNotRegistered)?;
        Ok(self.archives.acquire(token)?)
    }

    /// Executa operações de FSFile com um lease vivo durante toda a closure.
    ///
    /// O registry de arquivos não é exposto sem essa proteção pela sessão.
    /// Arquivos que permaneçam abertos depois que a closure retorna continuam
    /// contabilizados e bloqueiam unload/unregister até close_file.
    pub fn with_files<T>(
        &self,
        operation: impl FnOnce(&NitroFsFileRegistry<&'reader mut R>) -> T,
    ) -> Result<T, NitroFsArchiveSessionError> {
        let lease = self.acquire_main_rom()?;
        let result = operation(self.runtime.files());
        self.sync_file_lifetime_lease(lease);
        Ok(result)
    }

    /// Executa operações sobre FSFile guest usando o registry desta sessão.
    ///
    /// Diferentemente de criar um NitroFsFileRuntime isolado, esta fachada
    /// empresta o registry já pertencente ao NitroFsRuntime e mantém o lease do
    /// archive vivo durante a operação. Handles que permaneçam abertos são
    /// protegidos pelo lease persistente sincronizado por with_files.
    pub fn with_guest_files<T>(
        &self,
        operation: impl FnOnce(
            &NitroFsFileRuntime<R, &NitroFsFileRegistry<&'reader mut R>>,
        ) -> T,
    ) -> Result<T, NitroFsArchiveSessionError> {
        let token = self
            .main_rom_token
            .ok_or(NitroFsArchiveSessionError::MainRomNotRegistered)?;
        self.with_files(|files| {
            let runtime =
                NitroFsFileRuntime::<R, _>::from_registry(files, token);
            operation(&runtime)
        })
    }

    fn sync_file_lifetime_lease(&self, operation_lease: FsArchiveLease) {
        let open_files = self.runtime.files().open_file_count();
        let mut persistent = self
            .file_lifetime_lease
            .lock()
            .unwrap_or_else(PoisonError::into_inner);

        if open_files == 0 {
            persistent.take();
        } else if persistent.is_none() {
            *persistent = Some(operation_lease);
        }
    }

    /// Tamanho equivalente ao retorno de FS_GetTableSize.
    pub fn get_table_size(&self) -> Result<u32, NitroFsArchiveSessionError> {
        let _lease = self.acquire_main_rom()?;
        Ok(self.runtime.get_table_size()?)
    }

    /// Carrega as tabelas FAT/FNT no buffer fornecido pela Main Arena.
    pub fn load_tables_into(
        &self,
        memory: &mut [u8],
    ) -> Result<NitroFsLoadedTables, NitroFsArchiveSessionError> {
        let _lease = self.acquire_main_rom()?;
        Ok(self.runtime.load_tables_into(memory)?)
    }

    /// Carrega tabelas e devolve uma visão imutável emprestada do buffer.
    pub fn load_table_view_into<'buffer>(
        &self,
        memory: &'buffer mut [u8],
    ) -> Result<NitroFsArchiveTableView<'buffer>, NitroFsArchiveSessionError> {
        let archive_lease = self.acquire_main_rom()?;
        let view = self.runtime.load_table_view_into(memory)?;
        Ok(NitroFsArchiveTableView {
            view,
            _archive_lease: archive_lease,
        })
    }

    /// Reserva o espaço FAT/FNT diretamente na Main Arena do heap Platinum.
    ///
    /// O tamanho vem de FS_GetTableSize e a base é alinhada a 32 bytes. A cópia
    /// usa uma visão mutável escopada do backing de PlatinumHeapRuntime; a sessão
    /// mantém apenas o handle opaco da reserva, nunca um ponteiro.
    pub fn load_tables_from_main_arena(
        &mut self,
        heaps: &mut PlatinumHeapRuntime,
    ) -> Result<NitroFsLoadedTables, NitroFsArchiveSessionError> {
        if self.main_arena_table_reservation.is_some() {
            return Err(NitroFsArchiveSessionError::MainArenaTablesAlreadyLoaded);
        }
        if self.runtime.loaded_tables().is_some() {
            return Err(NitroFsArchiveSessionError::TablesStillLoaded);
        }

        let required = self.get_table_size()? as usize;
        let reservation = heaps.reserve_os_arena_low(OsArenaId::Main, required, 4)?;

        let load_result = heaps
            .with_os_arena_reservation_mut(reservation, |memory| self.load_tables_into(memory));
        match load_result {
            Ok(Ok(loaded)) => {
                self.main_arena_table_reservation = Some(reservation);
                Ok(loaded)
            }
            Ok(Err(operation_error)) => {
                heaps.release_os_arena_reservation(reservation)?;
                Err(operation_error)
            }
            Err(heap_error) => {
                heaps.release_os_arena_reservation(reservation)?;
                Err(heap_error.into())
            }
        }
    }

    /// Reserva Main Arena atualmente dona das tabelas, se houver.
    #[must_use]
    pub const fn main_arena_table_reservation(&self) -> Option<OsArenaAllocation> {
        self.main_arena_table_reservation
    }

    /// Metadados da última cópia FAT/FNT concluída.
    #[must_use]
    pub fn loaded_tables(&self) -> Option<NitroFsLoadedTables> {
        self.runtime.loaded_tables()
    }

    /// Invalida a referência lógica às tabelas sem liberar a memória do chamador.
    ///
    /// Não permite unload enquanto houver FSFile aberto ou lease externo ativo.
    fn ensure_archive_idle(&self) -> Result<(), NitroFsArchiveSessionError> {
        let token = self
            .main_rom_token
            .ok_or(NitroFsArchiveSessionError::MainRomNotRegistered)?;
        let open_files = self.runtime.files().open_file_count();
        if open_files != 0 {
            return Err(NitroFsArchiveSessionError::OpenFilesRemain { count: open_files });
        }

        let operation_lease = self.archives.acquire(token)?;
        self.sync_file_lifetime_lease(operation_lease);
        let leases = self.archives.active_lease_count(token)?;
        if leases != 0 {
            return Err(NitroFsArchiveSessionError::ArchiveLeasesRemain { count: leases });
        }
        Ok(())
    }

    /// Invalida o estado lógico de tabelas em buffer pertencente ao chamador.
    ///
    /// Para buffers reservados pela Main Arena, use o unload específico abaixo,
    /// que também devolve a reserva ao cursor low do heap.
    pub fn unload_tables(
        &mut self,
    ) -> Result<Option<NitroFsLoadedTables>, NitroFsArchiveSessionError> {
        if self.main_arena_table_reservation.is_some() {
            return Err(NitroFsArchiveSessionError::MainArenaReservationStillActive);
        }
        self.ensure_archive_idle()?;
        Ok(self.runtime.unload_tables())
    }

    /// Libera as tabelas e a reserva correspondente da Main Arena.
    ///
    /// A operação primeiro valida que não há FSFile, lease ou visão de tabela
    /// ativa. Se a reserva não for a última no cursor low, o erro LIFO é
    /// retornado sem limpar o estado lógico do runtime.
    pub fn unload_tables_from_main_arena(
        &mut self,
        heaps: &mut PlatinumHeapRuntime,
    ) -> Result<Option<NitroFsLoadedTables>, NitroFsArchiveSessionError> {
        let reservation = self
            .main_arena_table_reservation
            .ok_or(NitroFsArchiveSessionError::MainArenaTablesNotLoaded)?;
        self.ensure_archive_idle()?;

        heaps.release_os_arena_reservation(reservation)?;
        let loaded = self.runtime.unload_tables();
        self.main_arena_table_reservation = None;
        Ok(loaded)
    }

    /// Desregistra o archive ROM após close de arquivos e unload das tabelas.
    pub fn unregister_main_rom(&mut self) -> Result<ArchiveBinding, NitroFsArchiveSessionError> {
        self.ensure_archive_idle()?;
        if self.main_arena_table_reservation.is_some() {
            return Err(NitroFsArchiveSessionError::MainArenaReservationStillActive);
        }
        if self.runtime.loaded_tables().is_some() {
            return Err(NitroFsArchiveSessionError::TablesStillLoaded);
        }
        let token = self
            .main_rom_token
            .ok_or(NitroFsArchiveSessionError::MainRomNotRegistered)?;

        let binding = self.archives.unregister_main_rom(token, self.session_key)?;
        self.main_rom_token = None;
        Ok(binding)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::sync::Arc;

    use arkeon_cartridge::crc16_nintendo_ds;

    use crate::nitro_fs_archive_registry::{
        FsArchiveRegistryError, FsArchiveTokenRegistry, GuestArchiveToken,
    };
    use crate::nitro_fs_file_registry::{FsFileAddress, NitroFsFileRegistryError};
    use arkeon_ds_services::{
        ArenaId, HeapId, OsArenaError, OsArenaId, OsArenaManager, OsArenaSide,
        PlatinumHeapInitLayout, PlatinumHeapRuntime, PlatinumHeapRuntimeError, PlatinumHeapSystem,
        PlatinumHeapTableState,
    };

    use super::{GuestArchiveAccessError, NitroFsArchiveSession, NitroFsArchiveSessionError};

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

    fn session() -> (
        NitroFsArchiveSession<'static, Cursor<Vec<u8>>>,
        Arc<FsArchiveTokenRegistry>,
    ) {
        let registry = Arc::new(FsArchiveTokenRegistry::new());
        let reader = Box::leak(Box::new(Cursor::new(synthetic_rom())));
        let session =
            NitroFsArchiveSession::new(reader, Arc::clone(&registry)).expect("sessão NitroFS");
        (session, registry)
    }

    fn platinum_heap_runtime() -> PlatinumHeapRuntime {
        let mut backend = PlatinumHeapSystem::new(64).expect("backend de heaps");
        backend
            .add_arena(ArenaId::new(0), 16 * 1024)
            .expect("arena do heap raiz");
        backend
            .create_root_heap(HeapId::new(1), ArenaId::new(0), 16 * 1024)
            .expect("heap raiz");

        let layout = PlatinumHeapInitLayout::calculate_for_pointer_size(1, 30, 0, 4)
            .expect("layout de Heap_InitSystem");
        let tables = PlatinumHeapTableState::initialize(layout, &[HeapId::new(1)])
            .expect("tabelas de heaps");

        let mut os_arenas = OsArenaManager::new();
        os_arenas
            .add_arena(OsArenaId::Main, 4096, 256)
            .expect("Main Arena");
        PlatinumHeapRuntime::new_with_os_arenas(backend, tables, os_arenas)
            .expect("runtime com Main Arena")
    }

    #[test]
    fn cannot_register_or_use_the_main_archive_before_fs_init() {
        let (mut session, _) = session();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();

        assert!(matches!(
            session.register_main_rom(token),
            Err(NitroFsArchiveSessionError::NotInitialized)
        ));
        assert!(matches!(
            session.main_rom_binding(),
            Err(NitroFsArchiveSessionError::MainRomNotRegistered)
        ));
    }

    #[test]
    fn registers_main_rom_only_after_init_and_links_it_to_the_runtime_key() {
        let (mut session, registry) = session();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();

        session.init(1).unwrap();
        let binding = session.register_main_rom(token).unwrap();

        assert_eq!(binding.session_key(), session.session_key());
        assert_eq!(registry.resolve(token).unwrap(), binding);
        assert!(matches!(
            session.register_main_rom(GuestArchiveToken::new(0x0200_2000).unwrap()),
            Err(NitroFsArchiveSessionError::MainRomAlreadyRegistered)
        ));
    }

    #[test]
    fn register_main_rom_wire_writes_registered_archive_to_guest_memory() {
        use arkeon_pokeplatinum::{FS_ARCHIVE_FLAG_REGISTER, FsArchiveNameWire, FsArchiveWire};

        use crate::guest_memory::{GuestAddress, GuestMemoryMap};

        let (mut session, registry) = session();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();
        let mut backing = [0xA5_u8; 0x100];
        let mut memory = GuestMemoryMap::new();
        memory
            .map_region(GuestAddress::new(0x0200_1000), &mut backing)
            .expect("mapear área guest do archive");

        session.init(1).unwrap();
        let binding = session
            .register_main_rom_wire(token, &mut memory)
            .expect("registrar wire ROM");

        assert_eq!(binding.guest_token(), token);
        assert_eq!(registry.resolve(token).unwrap(), binding);
        assert_eq!(
            session.main_rom_image_layout().unwrap(),
            super::NitroFsArchiveImageLayout {
                fat_image_offset: 0x194,
                fat_size: 8,
                fnt_image_offset: 0x180,
                fnt_size: 13,
            }
        );
        assert_eq!(
            crate::guest_archive::read_fs_archive(&memory, GuestAddress::new(token.get())).unwrap(),
            FsArchiveWire {
                name: FsArchiveNameWire { bytes: *b"rom\0" },
                flag: FS_ARCHIVE_FLAG_REGISTER,
                ..FsArchiveWire::default()
            }
        );
    }

    #[test]
    fn guest_fsfile_bridge_uses_the_session_registry_and_persistent_archive_lease() {
        use crate::guest_file::{read_fs_file, write_fs_file};
        use crate::guest_memory::{GuestAddress, GuestMemoryMap};
        use crate::guest_nitro_fs_file::GuestNitroFsFileBridge;
        use arkeon_pokeplatinum::FsFileWire;

        let (mut session, registry) = session();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();
        let file_address = GuestAddress::new(0x0200_0000);
        let path_address = GuestAddress::new(0x0200_0100);
        let buffer_address = GuestAddress::new(0x0200_0200);
        let mut file_bytes = [0_u8; 0x48];
        let mut path_bytes = *b"ROM:/A.B\\0";
        let mut output_bytes = [0_u8; 4];
        let mut memory = GuestMemoryMap::new();
        memory.map_region(file_address, &mut file_bytes).unwrap();
        memory.map_region(path_address, &mut path_bytes).unwrap();
        memory
            .map_region(buffer_address, &mut output_bytes)
            .unwrap();

        session.init(1).unwrap();
        session.register_main_rom(token).unwrap();
        write_fs_file(&mut memory, file_address, &FsFileWire::default()).unwrap();

        session
            .with_guest_files(|runtime| {
                GuestNitroFsFileBridge::init_file(runtime, &mut memory, file_address)
            })
            .unwrap()
            .unwrap();
        session
            .with_guest_files(|runtime| {
                GuestNitroFsFileBridge::open_file_path(
                    runtime,
                    &mut memory,
                    file_address,
                    path_address,
                )
            })
            .unwrap()
            .unwrap();

        assert_eq!(registry.resolve(token).unwrap().guest_token(), token);
        assert!(matches!(
            session.unregister_main_rom(),
            Err(NitroFsArchiveSessionError::OpenFilesRemain { count: 1 })
        ));

        session
            .with_guest_files(|runtime| {
                GuestNitroFsFileBridge::read_file(
                    runtime,
                    &mut memory,
                    file_address,
                    buffer_address,
                    4,
                )
            })
            .unwrap()
            .unwrap();
        let mut observed = [0_u8; 4];
        memory.read(buffer_address, &mut observed).unwrap();
        assert_eq!(&observed, b"DATA");
        assert_eq!(
            read_fs_file(&memory, file_address)
                .unwrap()
                .prop
                .file_position(),
            4
        );

        session
            .with_guest_files(|runtime| {
                GuestNitroFsFileBridge::close_file(runtime, &mut memory, file_address)
            })
            .unwrap()
            .unwrap();
        assert_eq!(
            read_fs_file(&memory, file_address).unwrap().arc,
            0
        );
        session.unregister_main_rom().unwrap();
        assert_eq!(registry.registered_archive_count(), 0);
    }

    #[test]
    fn raw_main_rom_reads_are_leased_and_do_not_disturb_open_file_cursors() {
        use crate::nitro_fs_file_registry::FsFileAddress;

        let (mut session, _) = session();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();
        let file = FsFileAddress::new(0x0300_1000).unwrap();

        session.init(1).unwrap();
        session.register_main_rom(token).unwrap();
        session
            .with_files(|files| {
                files.init_file(file).unwrap();
                files.open_file(file, "ROM:/A.B").unwrap();
            })
            .unwrap();

        let mut raw_bytes = [0_u8; 4];
        session
            .read_main_rom_image_range(0x200, &mut raw_bytes)
            .expect("ler payload por offset absoluto");
        assert_eq!(&raw_bytes, b"DATA");

        let mut file_bytes = [0_u8; 4];
        session
            .with_files(|files| {
                assert_eq!(files.read_file(file, &mut file_bytes, 4).unwrap(), 4);
            })
            .unwrap();
        assert_eq!(&file_bytes, b"DATA");

        let mut invalid = [0xA5_u8; 4];
        assert!(
            session
                .read_main_rom_image_range(0x202, &mut invalid)
                .is_err()
        );
        assert_eq!(invalid, [0xA5; 4]);
        assert!(matches!(
            session.unregister_main_rom(),
            Err(NitroFsArchiveSessionError::OpenFilesRemain { count: 1 })
        ));

        session
            .with_files(|files| files.close_file(file).unwrap())
            .unwrap();
        session.unregister_main_rom().unwrap();
    }

    #[test]
    fn configure_main_rom_wire_image_populates_original_fat_fnt_offsets_without_loading() {
        use arkeon_pokeplatinum::{
            FS_ARCHIVE_FLAG_LOADED, FS_ARCHIVE_FLAG_REGISTER, FS_ARCHIVE_FLAG_TABLE_LOAD,
            FsArchiveNameWire,
        };

        use crate::guest_memory::{GuestAddress, GuestMemoryMap};

        let (mut session, _) = session();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();
        let mut backing = [0_u8; 0x100];
        let mut memory = GuestMemoryMap::new();
        memory
            .map_region(GuestAddress::new(token.get()), &mut backing)
            .expect("mapear memória do archive");

        session.init(1).unwrap();
        session.register_main_rom_wire(token, &mut memory).unwrap();

        let layout = session
            .configure_main_rom_wire_image(&mut memory)
            .expect("preparar campos FAT/FNT do wire");
        assert_eq!(
            layout,
            super::NitroFsArchiveImageLayout {
                fat_image_offset: 0x194,
                fat_size: 8,
                fnt_image_offset: 0x180,
                fnt_size: 13,
            }
        );

        let archive =
            crate::guest_archive::read_fs_archive(&memory, GuestAddress::new(token.get())).unwrap();
        assert_eq!(archive.name, FsArchiveNameWire { bytes: *b"rom\0" });
        assert_eq!(archive.base, 0);
        assert_eq!(archive.fat, 0x194);
        assert_eq!(archive.fat_size, 8);
        assert_eq!(archive.fnt, 0x180);
        assert_eq!(archive.fnt_size, 13);
        assert_eq!(archive.fat_bak, 0x194);
        assert_eq!(archive.fnt_bak, 0x180);
        assert_eq!(archive.flag, FS_ARCHIVE_FLAG_REGISTER);
        assert_eq!(archive.flag & FS_ARCHIVE_FLAG_LOADED, 0);
        assert_eq!(archive.flag & FS_ARCHIVE_FLAG_TABLE_LOAD, 0);
        assert_eq!(archive.read_func.get(), 0);
        assert_eq!(archive.write_func.get(), 0);
        assert_eq!(archive.table_func.get(), 0);
    }

    #[test]
    fn configure_main_rom_wire_image_rejects_unregistered_wire_without_mutation() {
        use arkeon_pokeplatinum::FsArchiveNameWire;

        use crate::guest_memory::{GuestAddress, GuestMemoryMap};

        let (mut session, _) = session();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();
        let mut backing = [0xA5_u8; 0x100];
        let mut memory = GuestMemoryMap::new();
        memory
            .map_region(GuestAddress::new(token.get()), &mut backing)
            .expect("mapear memória guest");

        session.init(1).unwrap();
        session.register_main_rom_wire(token, &mut memory).unwrap();
        let mut altered =
            crate::guest_archive::read_fs_archive(&memory, GuestAddress::new(token.get())).unwrap();
        altered.name = FsArchiveNameWire::default();
        crate::guest_archive::write_fs_archive(
            &mut memory,
            GuestAddress::new(token.get()),
            &altered,
        )
        .unwrap();

        assert!(matches!(
            session.configure_main_rom_wire_image(&mut memory),
            Err(NitroFsArchiveSessionError::MainRomWireNotRegistered)
        ));
        assert_eq!(
            crate::guest_archive::read_fs_archive(&memory, GuestAddress::new(token.get())).unwrap(),
            altered
        );
    }

    #[test]
    fn configure_main_rom_wire_image_refuses_already_loaded_archive() {
        use arkeon_pokeplatinum::FS_ARCHIVE_FLAG_LOADED;

        use crate::guest_memory::{GuestAddress, GuestMemoryMap};

        let (mut session, _) = session();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();
        let mut backing = [0_u8; 0x100];
        let mut memory = GuestMemoryMap::new();
        memory
            .map_region(GuestAddress::new(token.get()), &mut backing)
            .expect("mapear memória guest");

        session.init(1).unwrap();
        session.register_main_rom_wire(token, &mut memory).unwrap();
        let mut archive =
            crate::guest_archive::read_fs_archive(&memory, GuestAddress::new(token.get())).unwrap();
        archive.flag |= FS_ARCHIVE_FLAG_LOADED;
        crate::guest_archive::write_fs_archive(
            &mut memory,
            GuestAddress::new(token.get()),
            &archive,
        )
        .unwrap();

        assert!(matches!(
            session.configure_main_rom_wire_image(&mut memory),
            Err(NitroFsArchiveSessionError::ArchiveWireAlreadyLoaded)
        ));
    }

    #[test]
    fn unregister_main_rom_wire_clears_guest_registration_state() {
        use arkeon_pokeplatinum::{FS_ARCHIVE_FLAG_REGISTER, FsArchiveWire};

        use crate::guest_memory::{GuestAddress, GuestMemoryMap};

        let (mut session, registry) = session();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();
        let mut backing = [0_u8; 0x100];
        let mut memory = GuestMemoryMap::new();
        memory
            .map_region(GuestAddress::new(token.get()), &mut backing)
            .expect("mapear memória do archive");

        session.init(1).unwrap();
        let binding = session
            .register_main_rom_wire(token, &mut memory)
            .expect("registrar wire ROM");
        assert_eq!(
            crate::guest_archive::read_fs_archive(&memory, GuestAddress::new(token.get()))
                .unwrap()
                .flag,
            FS_ARCHIVE_FLAG_REGISTER
        );

        assert_eq!(
            session.unregister_main_rom_wire(&mut memory).unwrap(),
            binding
        );
        assert!(matches!(
            registry.resolve(token),
            Err(FsArchiveRegistryError::ArchiveNotRegistered)
        ));
        assert!(matches!(
            session.main_rom_binding(),
            Err(NitroFsArchiveSessionError::MainRomNotRegistered)
        ));
        let released =
            crate::guest_archive::read_fs_archive(&memory, GuestAddress::new(token.get())).unwrap();
        assert_eq!(released, FsArchiveWire::default());
    }

    #[test]
    fn unregister_main_rom_wire_refuses_to_release_an_open_archive() {
        use arkeon_pokeplatinum::FS_ARCHIVE_FLAG_REGISTER;

        use crate::guest_memory::{GuestAddress, GuestMemoryMap};

        let (mut session, _) = session();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();
        let mut backing = [0_u8; 0x100];
        let mut memory = GuestMemoryMap::new();
        memory
            .map_region(GuestAddress::new(token.get()), &mut backing)
            .expect("mapear memória do archive");
        let address = FsFileAddress::new(0x0300_4000).unwrap();

        session.init(1).unwrap();
        session.register_main_rom_wire(token, &mut memory).unwrap();
        session
            .with_files(|files| {
                files.init_file(address).unwrap();
                files.open_file(address, "ROM:/A.B").unwrap();
            })
            .unwrap();

        assert!(matches!(
            session.unregister_main_rom_wire(&mut memory),
            Err(NitroFsArchiveSessionError::OpenFilesRemain { count: 1 })
        ));
        assert_eq!(
            crate::guest_archive::read_fs_archive(&memory, GuestAddress::new(token.get()))
                .unwrap()
                .flag,
            FS_ARCHIVE_FLAG_REGISTER
        );
    }

    #[test]
    fn register_main_rom_wire_rolls_back_registry_when_guest_range_is_invalid() {
        use crate::guest_memory::{GuestAddress, GuestMemoryMap};

        let (mut session, registry) = session();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();
        let mut backing = [0_u8; 0x5B];
        let mut memory = GuestMemoryMap::new();
        memory
            .map_region(GuestAddress::new(0x0200_1000), &mut backing)
            .expect("mapear região truncada");

        session.init(1).unwrap();
        assert!(matches!(
            session.register_main_rom_wire(token, &mut memory),
            Err(NitroFsArchiveSessionError::GuestArchive(
                GuestArchiveAccessError::GuestMemory(_)
            ))
        ));
        assert!(matches!(
            registry.resolve(token),
            Err(FsArchiveRegistryError::ArchiveNotRegistered)
        ));
        assert!(matches!(
            session.main_rom_binding(),
            Err(NitroFsArchiveSessionError::MainRomNotRegistered)
        ));
    }

    #[test]
    fn with_files_holds_a_lease_and_open_fsfile_blocks_unregistration() {
        let (mut session, registry) = session();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();
        let address = FsFileAddress::new(0x0300_1000).unwrap();

        session.init(1).unwrap();
        let expected_binding = session.register_main_rom(token).unwrap();

        session
            .with_files(|files| {
                files.init_file(address).unwrap();
                files.open_file(address, "ROM:/A.B").unwrap();
            })
            .unwrap();

        assert!(matches!(
            session.unregister_main_rom(),
            Err(NitroFsArchiveSessionError::OpenFilesRemain { count: 1 })
        ));

        session
            .with_files(|files| files.close_file(address).unwrap())
            .unwrap();

        assert_eq!(session.unregister_main_rom().unwrap(), expected_binding);
        assert!(matches!(
            registry.resolve(token),
            Err(FsArchiveRegistryError::ArchiveNotRegistered)
        ));
    }

    #[test]
    fn direct_rom_windows_and_memory_files_keep_the_archive_leased_until_close() {
        let (mut session, registry) = session();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();
        let direct = FsFileAddress::new(0x0300_2000).unwrap();
        let memory = FsFileAddress::new(0x0300_3000).unwrap();

        session.init(1).unwrap();
        let binding = session.register_main_rom(token).unwrap();

        session
            .with_files(|files| {
                files.init_file(direct).unwrap();
                files.open_rom_range(direct, 0x201, 0x204).unwrap();
                let mut bytes = [0; 3];
                assert_eq!(files.read_file(direct, &mut bytes, 3).unwrap(), 3);
                assert_eq!(&bytes, b"ATA");
                files.close_file(direct).unwrap();

                files.init_file(memory).unwrap();
                files
                    .create_file_from_memory(memory, b"TEMP".to_vec())
                    .unwrap();
                assert_eq!(files.get_length(memory).unwrap(), 4);

                let mut bytes = [0; 4];
                assert_eq!(files.read_file(memory, &mut bytes, 4).unwrap(), 4);
                assert_eq!(&bytes, b"TEMP");
                files
                    .seek_file(memory, 0, crate::host_fs::FileSeekOrigin::Start)
                    .unwrap();
                assert_eq!(files.write_file(memory, b"TEST", 4).unwrap(), 4);
                files
                    .seek_file(memory, 0, crate::host_fs::FileSeekOrigin::Start)
                    .unwrap();
                assert_eq!(files.read_file(memory, &mut bytes, 4).unwrap(), 4);
                assert_eq!(&bytes, b"TEST");
            })
            .unwrap();

        assert!(matches!(
            session.unregister_main_rom(),
            Err(NitroFsArchiveSessionError::OpenFilesRemain { count: 1 })
        ));

        session
            .with_files(|files| files.close_file(memory).unwrap())
            .unwrap();
        assert_eq!(session.unregister_main_rom().unwrap(), binding);
        assert!(matches!(
            registry.resolve(token),
            Err(FsArchiveRegistryError::ArchiveNotRegistered)
        ));
    }

    #[test]
    fn converts_path_to_session_bound_file_id_and_opens_that_id() {
        let (mut session, registry) = session();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();
        let file = FsFileAddress::new(0x0300_4000).unwrap();

        session.init(1).unwrap();
        let binding = session.register_main_rom(token).unwrap();
        let id = session
            .convert_path_to_file_id("ROM:/A.B")
            .expect("converter caminho pelo FNT");

        assert_eq!(id.archive_token(), token);
        assert_eq!(id.session_key(), session.session_key());
        assert_eq!(id.file_id(), 0);
        assert_eq!(
            session
                .convert_path_to_file_id("ROM:/MISSING")
                .unwrap_err()
                .to_string(),
            "caminho não encontrado no FNT do ROM: ROM:/MISSING"
        );

        session
            .with_files(|files| files.init_file(file).unwrap())
            .unwrap();
        session
            .open_main_rom_file_id(file, id)
            .expect("abrir pelo FSFileID validado");
        session
            .with_files(|files| {
                let mut bytes = [0; 4];
                assert_eq!(files.read_file(file, &mut bytes, 4).unwrap(), 4);
                assert_eq!(&bytes, b"DATA");
                files.close_file(file).unwrap();
            })
            .unwrap();

        assert_eq!(session.unregister_main_rom().unwrap(), binding);
        assert!(matches!(
            registry.resolve(token),
            Err(FsArchiveRegistryError::ArchiveNotRegistered)
        ));
    }

    #[test]
    fn converts_fnt_path_to_the_eight_byte_fsfileid_wire_pair() {
        let (mut session, _) = session();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();
        session.init(1).unwrap();
        session.register_main_rom(token).unwrap();

        let wire = session
            .convert_path_to_wire_file_id("ROM:/A.B")
            .expect("FS_ConvertPathToFileID wire");

        assert_eq!(wire, super::FsFileIdWire::new(0x0200_1000, 0));
        assert_eq!(std::mem::size_of::<super::FsFileIdWire>(), 8);
        assert_eq!(std::mem::offset_of!(super::FsFileIdWire, arc), 0);
        assert_eq!(std::mem::offset_of!(super::FsFileIdWire, file_id), 4);
    }

    #[test]
    fn opens_file_using_a_validated_fsfileid_wire_pair() {
        let (mut session, _) = session();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();
        let file = FsFileAddress::new(0x0300_4100).unwrap();
        session.init(1).unwrap();
        session.register_main_rom(token).unwrap();
        let wire = session.convert_path_to_wire_file_id("A.B").unwrap();

        session
            .with_files(|files| files.init_file(file).unwrap())
            .unwrap();
        session
            .open_main_rom_wire_file_id(file, wire)
            .expect("FS_OpenFileFast wire");

        session
            .with_files(|files| {
                let mut bytes = [0; 4];
                assert_eq!(files.read_file(file, &mut bytes, 4).unwrap(), 4);
                assert_eq!(&bytes, b"DATA");
                files.close_file(file).unwrap();
            })
            .unwrap();
        session.unregister_main_rom().unwrap();
    }

    #[test]
    fn rejects_foreign_archive_tokens_and_file_ids_outside_the_fat_id_width() {
        let (mut session, _) = session();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();
        let file = FsFileAddress::new(0x0300_4200).unwrap();
        session.init(1).unwrap();
        session.register_main_rom(token).unwrap();
        session
            .with_files(|files| files.init_file(file).unwrap())
            .unwrap();

        assert!(matches!(
            session.open_main_rom_wire_file_id(file, super::FsFileIdWire::new(0x0200_2000, 0)),
            Err(NitroFsArchiveSessionError::ForeignArchiveFileId)
        ));
        assert!(matches!(
            session
                .open_main_rom_wire_file_id(file, super::FsFileIdWire::new(0x0200_1000, 0x1_0000)),
            Err(NitroFsArchiveSessionError::FileIdOutOfRange(0x1_0000))
        ));
        assert_eq!(
            session.with_files(|files| files.open_file_count()).unwrap(),
            0
        );
        session.unregister_main_rom().unwrap();
    }

    #[test]
    fn direct_rom_open_matches_file_hint_fallback_and_full_file_rules() {
        let (mut session, _) = session();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();
        let file = FsFileAddress::new(0x0300_4300).unwrap();

        session.init(1).unwrap();
        session.register_main_rom(token).unwrap();
        session
            .with_files(|files| files.init_file(file).unwrap())
            .unwrap();

        // A full FAT extent opens the complete file rather than retaining a ROM window.
        session
            .open_main_rom_direct(file, 0x200, 0x204, 0)
            .expect("faixa completa pelo File ID indicado");
        session
            .with_files(|files| {
                assert_eq!(files.get_length(file).unwrap(), 4);
                let mut bytes = [0; 4];
                assert_eq!(files.read_file(file, &mut bytes, 4).unwrap(), 4);
                assert_eq!(&bytes, b"DATA");
                files.close_file(file).unwrap();
            })
            .unwrap();

        // An out-of-range hint searches the FAT and opens the requested subrange.
        session
            .open_main_rom_direct(file, 0x201, 0x204, u32::MAX)
            .expect("fallback por faixa FAT");
        session
            .with_files(|files| {
                assert_eq!(files.get_length(file).unwrap(), 3);
                let mut bytes = [0; 3];
                assert_eq!(files.read_file(file, &mut bytes, 3).unwrap(), 3);
                assert_eq!(&bytes, b"ATA");
                files.close_file(file).unwrap();
            })
            .unwrap();

        // A valid hint is authoritative: a mismatch must not silently search another entry.
        assert!(session.open_main_rom_direct(file, 0x180, 0x184, 0).is_err());
        assert_eq!(
            session.with_files(|files| files.open_file_count()).unwrap(),
            0
        );
        assert!(
            session
                .open_main_rom_direct(file, 0x204, 0x200, u32::MAX)
                .is_err()
        );

        session.unregister_main_rom().unwrap();
    }

    #[test]
    fn rejects_file_ids_from_another_archive_session() {
        let (mut first, _) = session();
        let (mut second, _) = session();
        let first_token = GuestArchiveToken::new(0x0200_1000).unwrap();
        let second_token = GuestArchiveToken::new(0x0200_2000).unwrap();
        let file = FsFileAddress::new(0x0300_5000).unwrap();

        first.init(1).unwrap();
        first.register_main_rom(first_token).unwrap();
        let id = first.convert_path_to_file_id("A.B").unwrap();

        second.init(1).unwrap();
        second.register_main_rom(second_token).unwrap();

        assert!(matches!(
            second.open_main_rom_file_id(file, id),
            Err(NitroFsArchiveSessionError::ForeignArchiveFileId)
        ));
    }

    #[test]
    fn rejects_stale_file_id_after_same_guest_token_is_reregistered() {
        let (mut session, _) = session();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();
        let file = FsFileAddress::new(0x0300_6000).unwrap();

        session.init(1).unwrap();
        let first_binding = session.register_main_rom(token).unwrap();
        let stale_id = session.convert_path_to_file_id("A.B").unwrap();
        session.unregister_main_rom().unwrap();

        let second_binding = session.register_main_rom(token).unwrap();
        assert_eq!(first_binding.guest_token(), second_binding.guest_token());
        assert_ne!(
            first_binding.registration_id(),
            second_binding.registration_id()
        );
        session
            .with_files(|files| files.init_file(file).unwrap())
            .unwrap();
        assert!(matches!(
            session.open_main_rom_file_id(file, stale_id),
            Err(NitroFsArchiveSessionError::ForeignArchiveFileId)
        ));
        session.unregister_main_rom().unwrap();
    }

    #[test]
    fn table_unload_and_archive_unregister_follow_the_lifetime_order() {
        let (mut session, registry) = session();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();

        session.init(1).unwrap();
        session.register_main_rom(token).unwrap();

        let mut main_arena = vec![0xAA; 64];
        let loaded = session.load_tables_into(&mut main_arena).unwrap();
        assert_eq!(session.loaded_tables(), Some(loaded));

        assert!(matches!(
            session.unregister_main_rom(),
            Err(NitroFsArchiveSessionError::TablesStillLoaded)
        ));

        assert_eq!(session.unload_tables().unwrap(), Some(loaded));
        assert_eq!(session.loaded_tables(), None);
        let binding = registry.resolve(token).unwrap();
        assert_eq!(session.unregister_main_rom().unwrap(), binding);
        assert!(matches!(
            registry.resolve(token),
            Err(FsArchiveRegistryError::ArchiveNotRegistered)
        ));
    }

    #[test]
    fn active_external_lease_blocks_unload_and_unregister() {
        let (mut session, _) = session();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();

        session.init(1).unwrap();
        session.register_main_rom(token).unwrap();
        let mut main_arena = vec![0xAA; 64];
        session.load_tables_into(&mut main_arena).unwrap();
        let lease = session.acquire_main_rom().unwrap();

        assert!(matches!(
            session.unload_tables(),
            Err(NitroFsArchiveSessionError::ArchiveLeasesRemain { count: 1 })
        ));
        drop(lease);

        session.unload_tables().unwrap();
        session.unregister_main_rom().unwrap();
    }

    #[test]
    fn registry_errors_remain_typed_when_session_is_removed_elsewhere() {
        let (mut session, registry) = session();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();

        session.init(1).unwrap();
        session.register_main_rom(token).unwrap();
        registry
            .unregister_main_rom(token, session.session_key())
            .unwrap();

        assert!(matches!(
            session.main_rom_binding(),
            Err(NitroFsArchiveSessionError::Archive(
                FsArchiveRegistryError::ArchiveNotRegistered
            ))
        ));
    }

    #[test]
    fn loads_and_unloads_tables_from_the_shared_platinum_main_arena() {
        let (mut session, _) = session();
        let mut heaps = platinum_heap_runtime();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();

        session.init(1).unwrap();
        session.register_main_rom(token).unwrap();

        // Platinum pede a reserva Main Arena com alinhamento de palavra (4).
        // FS_LoadArchiveTables alinha FAT internamente a 32 bytes no bloco.
        let prefix = heaps
            .reserve_os_arena_low(OsArenaId::Main, 4, 4)
            .expect("reserva anterior de heap");
        let loaded = session
            .load_tables_from_main_arena(&mut heaps)
            .expect("FAT/FNT na Main Arena");
        let reservation = session
            .main_arena_table_reservation()
            .expect("reserva Main");
        assert_eq!(reservation.arena(), OsArenaId::Main);
        assert_eq!(reservation.side(), OsArenaSide::Low);
        assert_eq!(reservation.size(), loaded.required_size);
        assert_eq!(reservation.offset() % 4, 0);

        let (fat, fnt_names, fat_address_alignment) = heaps
            .with_os_arena_reservation(reservation, |memory| {
                (
                    memory[loaded.fat_range()].to_vec(),
                    memory[loaded.fnt_range()][8..13].to_vec(),
                    (memory.as_ptr() as usize + loaded.fat_offset) % 32,
                )
            })
            .expect("ler o backing compartilhado");
        assert_eq!(fat_address_alignment, 0);
        assert_eq!(fat, [0x00, 0x02, 0x00, 0x00, 0x04, 0x02, 0x00, 0x00]);
        assert_eq!(fnt_names, [3, b'a', b'.', b'b', 0]);

        assert!(matches!(
            session.unload_tables(),
            Err(NitroFsArchiveSessionError::MainArenaReservationStillActive)
        ));
        assert_eq!(
            session
                .unload_tables_from_main_arena(&mut heaps)
                .expect("liberar FAT/FNT"),
            Some(loaded)
        );
        assert_eq!(session.main_arena_table_reservation(), None);
        assert_eq!(session.loaded_tables(), None);
        // A Main Arena ainda contém o bloco de metadata de Heap_InitSystem
        // e a reserva de prefixo criada antes das tabelas NitroFS.
        assert!(heaps.metadata_reservation().is_some());
        assert_eq!(
            heaps
                .os_arena_stats(OsArenaId::Main)
                .unwrap()
                .low_allocation_count(),
            2
        );
        heaps
            .release_os_arena_reservation(prefix)
            .expect("liberar reserva anterior de heap");
        assert_eq!(
            heaps
                .os_arena_stats(OsArenaId::Main)
                .unwrap()
                .low_allocation_count(),
            1
        );

        session.unregister_main_rom().unwrap();
    }

    #[test]
    fn failed_lifo_table_unload_preserves_runtime_metadata_and_reservation() {
        let (mut session, _) = session();
        let mut heaps = platinum_heap_runtime();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();

        session.init(1).unwrap();
        session.register_main_rom(token).unwrap();
        let loaded = session
            .load_tables_from_main_arena(&mut heaps)
            .expect("FAT/FNT na Main Arena");
        let table_reservation = session.main_arena_table_reservation().unwrap();
        let later = heaps
            .reserve_os_arena_low(OsArenaId::Main, 64, 16)
            .expect("reserva posterior");

        assert!(matches!(
            session.unload_tables_from_main_arena(&mut heaps),
            Err(NitroFsArchiveSessionError::Heap(
                PlatinumHeapRuntimeError::OsArena(OsArenaError::ReleaseOutOfOrder {
                    arena: OsArenaId::Main,
                    side: OsArenaSide::Low,
                })
            ))
        ));
        assert_eq!(
            session.main_arena_table_reservation(),
            Some(table_reservation)
        );
        assert_eq!(session.loaded_tables(), Some(loaded));

        heaps.release_os_arena_reservation(later).unwrap();
        assert_eq!(
            session
                .unload_tables_from_main_arena(&mut heaps)
                .expect("unload após liberar a reserva posterior"),
            Some(loaded)
        );
        session.unregister_main_rom().unwrap();
    }

    #[test]
    fn borrowed_table_view_keeps_archive_lease_until_the_view_is_dropped() {
        let (mut session, _) = session();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();

        session.init(1).unwrap();
        session.register_main_rom(token).unwrap();
        let mut memory = vec![0xAA; 64];
        let view = session
            .load_table_view_into(&mut memory)
            .expect("visão FAT/FNT com lease");

        assert_eq!(view.fat().len(), 8);
        assert_eq!(view.fnt().len(), 13);
        assert!(matches!(
            session.unload_tables(),
            Err(NitroFsArchiveSessionError::ArchiveLeasesRemain { count: 1 })
        ));
        drop(view);

        session.unload_tables().unwrap();
        session.unregister_main_rom().unwrap();
    }

    #[test]
    fn file_registry_errors_propagate_through_the_protected_access() {
        let (mut session, _) = session();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();
        let address = FsFileAddress::new(0x0300_1000).unwrap();

        session.init(1).unwrap();
        session.register_main_rom(token).unwrap();

        let result = session.with_files(|files| files.open_file(address, "ROM:/A.B"));
        assert!(matches!(
            result.unwrap().unwrap_err(),
            NitroFsFileRegistryError::FileNotInitialized
        ));
    }
}
