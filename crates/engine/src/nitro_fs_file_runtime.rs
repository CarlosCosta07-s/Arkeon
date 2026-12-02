//! Ponte comportamental entre FSFile do NitroSDK e o registry Rust.
//!
//! O wire recebido é um valor Rust emprestado que representa os 0x48 bytes
//! observáveis do FSFile. A identidade numérica é usada pelo registry, mas
//! nenhum campo guest é convertido em ponteiro host. A implementação segue
//! os contratos de NitroSDK 4.2.30001 fixados pelo Pokémon Platinum.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::io::{Read, Seek};
use std::marker::PhantomData;

use arkeon_cartridge::NitroFs;
use arkeon_pokeplatinum::{
    FS_COMMAND_CLOSEFILE, FS_COMMAND_INVALID, FS_COMMAND_OPENFILEDIRECT, FS_COMMAND_OPENFILEFAST,
    FS_COMMAND_READFILE, FS_FILE_RESULT_BUSY, FS_FILE_RESULT_FAILURE, FS_FILE_RESULT_SUCCESS,
    FS_FILE_STATUS_ASYNC, FS_FILE_STATUS_BUSY, FS_FILE_STATUS_CANCEL, FS_FILE_STATUS_IS_DIR,
    FS_FILE_STATUS_IS_FILE, FS_FILE_STATUS_OPERATING, FS_FILE_STATUS_SYNC, FS_SEEK_CUR,
    FS_SEEK_END, FS_SEEK_SET, FsFileWire,
};

use crate::host_fs::FileSeekOrigin;
use crate::nitro_fs_archive_registry::GuestArchiveToken;
use crate::nitro_fs_file_registry::{FsFileAddress, NitroFsFileRegistry, NitroFsFileRegistryError};

const OPERATION_STATUS_MASK: u32 = FS_FILE_STATUS_BUSY
    | FS_FILE_STATUS_CANCEL
    | FS_FILE_STATUS_SYNC
    | FS_FILE_STATUS_ASYNC
    | FS_FILE_STATUS_OPERATING;

/// Erros na fronteira comportamental de FSFile.
#[derive(Debug)]
pub enum NitroFsFileRuntimeError {
    /// O registry de arquivos rejeitou a operação ou o estado.
    Registry(NitroFsFileRegistryError),
    /// O endereço/token do archive ROM não é válido para o perfil host.
    InvalidRomArchiveToken(u32),
    /// O FSFile aponta para outro archive, ainda não suportado por esta sessão.
    WrongArchive {
        /// Token que a operação recebeu.
        supplied: u32,
        /// Token do archive ROM registrado nesta sessão.
        expected: u32,
    },
    /// A operação exige um FSFile que represente um arquivo aberto.
    NotOpenFile,
    /// O FSFile já está associado a um arquivo aberto.
    FileAlreadyOpen,
    /// O FSFile está ocupado com outra operação.
    Busy,
    /// O chamador forneceu um token nulo para o buffer de transferência.
    NullBufferToken,
    /// O comprimento s32 recebido é negativo.
    NegativeLength(i32),
    /// A origem do seek não pertence ao enum NitroSDK.
    InvalidSeekOrigin(u32),
    /// A extensão do arquivo não pôde ser obtida após uma abertura válida.
    MissingFileExtent(u16),
    /// O cursor absoluto não cabe nos offsets do FSFile.
    PositionOverflow,
    /// O buffer host/guest não comporta o comprimento efetivamente solicitado.
    DestinationBufferTooSmall {
        /// Quantidade mínima de bytes que a operação pode transferir.
        required: usize,
        /// Capacidade fornecida pelo chamador.
        available: usize,
    },
}

impl Display for NitroFsFileRuntimeError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Registry(error) => Display::fmt(error, formatter),
            Self::InvalidRomArchiveToken(token) => {
                write!(formatter, "token do archive ROM inválido: {token:#010x}")
            }
            Self::WrongArchive { supplied, expected } => write!(
                formatter,
                "FSFile usa archive {supplied:#010x}; esta sessão atende {expected:#010x}"
            ),
            Self::NotOpenFile => formatter.write_str("FSFile não representa um arquivo aberto"),
            Self::FileAlreadyOpen => formatter.write_str("FSFile já representa um arquivo aberto"),
            Self::Busy => formatter.write_str("FSFile está ocupado com outra operação"),
            Self::NullBufferToken => formatter.write_str("token do buffer de transferência é nulo"),
            Self::NegativeLength(length) => {
                write!(formatter, "comprimento de transferência negativo: {length}")
            }
            Self::InvalidSeekOrigin(origin) => {
                write!(formatter, "origem FS_SeekFile inválida: {origin}")
            }
            Self::MissingFileExtent(file_id) => {
                write!(
                    formatter,
                    "entrada FAT {file_id} não possui extensão válida"
                )
            }
            Self::PositionOverflow => formatter.write_str("posição absoluta FSFile excedeu u32"),
            Self::DestinationBufferTooSmall {
                required,
                available,
            } => write!(
                formatter,
                "buffer de leitura tem {available} bytes; são necessários {required}"
            ),
        }
    }
}

impl Error for NitroFsFileRuntimeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Registry(error) => Some(error),
            Self::InvalidRomArchiveToken(_)
            | Self::WrongArchive { .. }
            | Self::NotOpenFile
            | Self::FileAlreadyOpen
            | Self::Busy
            | Self::NullBufferToken
            | Self::NegativeLength(_)
            | Self::InvalidSeekOrigin(_)
            | Self::MissingFileExtent(_)
            | Self::PositionOverflow
            | Self::DestinationBufferTooSmall { .. } => None,
        }
    }
}

impl From<NitroFsFileRegistryError> for NitroFsFileRuntimeError {
    fn from(error: NitroFsFileRegistryError) -> Self {
        Self::Registry(error)
    }
}

/// Operações de registry exigidas pela camada de compatibilidade FSFile.
pub trait NitroFsFileRegistryAccess {
    /// Marca um objeto FSFile como inicializado.
    fn init_file(&self, address: FsFileAddress) -> Result<(), NitroFsFileRegistryError>;
    /// Resolve um caminho NitroFS para File ID sem abrir um handle.
    fn file_id_by_path(&self, path: &str) -> Option<u16>;
    /// Retorna os limites absolutos FAT da entrada indicada.
    fn file_extent_by_id(&self, file_id: u16) -> Option<(u32, u32)>;
    /// Retorna o comprimento efetivo do handle associado ao FSFile.
    fn get_length(&self, address: FsFileAddress) -> Result<u32, NitroFsFileRegistryError>;
    /// Associa um FSFile ao handle da entrada FAT.
    fn open_rom_file_id(
        &self,
        address: FsFileAddress,
        file_id: u16,
    ) -> Result<(), NitroFsFileRegistryError>;
    /// Abre uma faixa do archive ROM com seleção NitroSDK de File ID.
    fn open_rom_direct(
        &self,
        address: FsFileAddress,
        image_top: u32,
        image_bottom: u32,
        file_index: u32,
    ) -> Result<(), NitroFsFileRegistryError>;
    /// Lê até o comprimento solicitado e retorna a quantidade efetiva.
    fn read_file(
        &self,
        address: FsFileAddress,
        destination: &mut [u8],
        requested_length: i32,
    ) -> Result<i32, NitroFsFileRegistryError>;
    /// Move o cursor do handle segundo a origem e o offset NitroFS.
    fn seek_file(
        &self,
        address: FsFileAddress,
        offset: i32,
        origin: FileSeekOrigin,
    ) -> Result<u32, NitroFsFileRegistryError>;
    /// Fecha o handle associado ao objeto FSFile.
    fn close_file(&self, address: FsFileAddress) -> Result<(), NitroFsFileRegistryError>;
    /// Retorna quantos objetos FSFile possuem handles abertos.
    fn open_file_count(&self) -> usize;
}

impl<R: Read + Seek + Send> NitroFsFileRegistryAccess for NitroFsFileRegistry<R> {
    fn init_file(&self, address: FsFileAddress) -> Result<(), NitroFsFileRegistryError> {
        NitroFsFileRegistry::init_file(self, address)
    }

    fn file_id_by_path(&self, path: &str) -> Option<u16> {
        NitroFsFileRegistry::file_id_by_path(self, path)
    }

    fn file_extent_by_id(&self, file_id: u16) -> Option<(u32, u32)> {
        NitroFsFileRegistry::file_extent_by_id(self, file_id)
    }

    fn get_length(&self, address: FsFileAddress) -> Result<u32, NitroFsFileRegistryError> {
        NitroFsFileRegistry::get_length(self, address)
    }

    fn open_rom_file_id(
        &self,
        address: FsFileAddress,
        file_id: u16,
    ) -> Result<(), NitroFsFileRegistryError> {
        NitroFsFileRegistry::open_rom_file_id(self, address, file_id)
    }

    fn open_rom_direct(
        &self,
        address: FsFileAddress,
        image_top: u32,
        image_bottom: u32,
        file_index: u32,
    ) -> Result<(), NitroFsFileRegistryError> {
        NitroFsFileRegistry::open_rom_direct(self, address, image_top, image_bottom, file_index)
    }

    fn read_file(
        &self,
        address: FsFileAddress,
        destination: &mut [u8],
        requested_length: i32,
    ) -> Result<i32, NitroFsFileRegistryError> {
        NitroFsFileRegistry::read_file(self, address, destination, requested_length)
    }

    fn seek_file(
        &self,
        address: FsFileAddress,
        offset: i32,
        origin: FileSeekOrigin,
    ) -> Result<u32, NitroFsFileRegistryError> {
        NitroFsFileRegistry::seek_file(self, address, offset, origin)
    }

    fn close_file(&self, address: FsFileAddress) -> Result<(), NitroFsFileRegistryError> {
        NitroFsFileRegistry::close_file(self, address)
    }

    fn open_file_count(&self) -> usize {
        NitroFsFileRegistry::open_file_count(self)
    }
}

impl<T: NitroFsFileRegistryAccess + ?Sized> NitroFsFileRegistryAccess for &T {
    fn init_file(&self, address: FsFileAddress) -> Result<(), NitroFsFileRegistryError> {
        (**self).init_file(address)
    }

    fn file_id_by_path(&self, path: &str) -> Option<u16> {
        (**self).file_id_by_path(path)
    }

    fn file_extent_by_id(&self, file_id: u16) -> Option<(u32, u32)> {
        (**self).file_extent_by_id(file_id)
    }

    fn get_length(&self, address: FsFileAddress) -> Result<u32, NitroFsFileRegistryError> {
        (**self).get_length(address)
    }

    fn open_rom_file_id(
        &self,
        address: FsFileAddress,
        file_id: u16,
    ) -> Result<(), NitroFsFileRegistryError> {
        (**self).open_rom_file_id(address, file_id)
    }

    fn open_rom_direct(
        &self,
        address: FsFileAddress,
        image_top: u32,
        image_bottom: u32,
        file_index: u32,
    ) -> Result<(), NitroFsFileRegistryError> {
        (**self).open_rom_direct(address, image_top, image_bottom, file_index)
    }

    fn read_file(
        &self,
        address: FsFileAddress,
        destination: &mut [u8],
        requested_length: i32,
    ) -> Result<i32, NitroFsFileRegistryError> {
        (**self).read_file(address, destination, requested_length)
    }

    fn seek_file(
        &self,
        address: FsFileAddress,
        offset: i32,
        origin: FileSeekOrigin,
    ) -> Result<u32, NitroFsFileRegistryError> {
        (**self).seek_file(address, offset, origin)
    }

    fn close_file(&self, address: FsFileAddress) -> Result<(), NitroFsFileRegistryError> {
        (**self).close_file(address)
    }

    fn open_file_count(&self) -> usize {
        (**self).open_file_count()
    }
}

/// Runtime NitroFS com estado de arquivo desacoplado da propriedade do registry.
///
/// O registry pode ser próprio para testes ou emprestado da sessão de archive.
/// O segundo tipo genérico é interno à integração; o tipo usual mantém o default
/// NitroFsFileRegistry<R> para preservar o construtor de conveniência.
/// Runtime síncrono NitroFS sobre um registry próprio ou emprestado.
///
/// A instância mantém o token guest do archive ROM. O registry pode pertencer
/// à sessão principal, preservando a identidade dos handles e seus leases.
pub struct NitroFsFileRuntime<R, B = NitroFsFileRegistry<R>> {
    registry: B,
    rom_archive_token: u32,
    _reader: PhantomData<fn() -> R>,
}

impl<R: Read + Seek + Send> NitroFsFileRuntime<R, NitroFsFileRegistry<R>> {
    /// Cria um runtime isolado sobre NitroFS; útil em testes e ferramentas.
    pub fn new(
        nitrofs: NitroFs<R>,
        rom_archive_token: u32,
    ) -> Result<Self, NitroFsFileRuntimeError> {
        let token = GuestArchiveToken::new(rom_archive_token)
            .map_err(|_| NitroFsFileRuntimeError::InvalidRomArchiveToken(rom_archive_token))?;
        let registry = NitroFsFileRegistry::new(nitrofs)?;
        Ok(Self::from_registry(registry, token))
    }
}

impl<R, B: NitroFsFileRegistryAccess> NitroFsFileRuntime<R, B> {
    /// Cria uma fachada sobre um registry existente sem assumir sua propriedade.
    ///
    /// Usado pela sessão de archive para garantir que os FSFile da memória
    /// guest usem a mesma tabela de handles e o mesmo ciclo de leases do archive.
    #[must_use]
    pub fn from_registry(registry: B, archive_token: GuestArchiveToken) -> Self {
        Self {
            registry,
            rom_archive_token: archive_token.get(),
            _reader: PhantomData,
        }
    }

    /// Inicializa os campos que FS_InitFile altera no NitroSDK fixado.
    ///
    /// error, prop e arg são preservados: o SDK só limpa os links, a fila,
    /// arc, command e stat. O registry recusa perder um handle ainda aberto,
    /// evitando vazamento ao reinicializar incorretamente o objeto.
    pub fn init_file(
        &self,
        address: FsFileAddress,
        file: &mut FsFileWire,
    ) -> Result<(), NitroFsFileRuntimeError> {
        self.registry.init_file(address)?;
        file.link.prev = 0;
        file.link.next = 0;
        file.arc = 0;
        file.stat = 0;
        file.command = FS_COMMAND_INVALID;
        file.queue.head = 0;
        file.queue.tail = 0;
        Ok(())
    }

    /// Resolve um caminho para o par wire { arc, file_id } sem abrir handle.
    #[must_use]
    pub fn convert_path_to_file_id(&self, path: &str) -> Option<[u32; 2]> {
        self.registry
            .file_id_by_path(path)
            .map(|file_id| [self.rom_archive_token, u32::from(file_id)])
    }

    /// Implementa o fluxo FS_OpenFile: caminho, File ID e abertura FAST.
    ///
    /// Um caminho não encontrado devolve Ok(false) e deixa o FSFile intacto,
    /// como quando FS_ConvertPathToFileID falha antes de FS_OpenFileFast.
    pub fn open_file(
        &self,
        address: FsFileAddress,
        file: &mut FsFileWire,
        path: &str,
    ) -> Result<bool, NitroFsFileRuntimeError> {
        let Some([archive, file_id]) = self.convert_path_to_file_id(path) else {
            return Ok(false);
        };

        self.open_file_fast(address, file, archive, file_id)
    }

    /// Implementa a abertura síncrona por FS_OpenFileFast.
    ///
    /// A abertura conclui com os offsets absolutos FAT em prop.file e com
    /// os argumentos da etapa interna OPENFILEDIRECT, como no NitroSDK.
    pub fn open_file_fast(
        &self,
        address: FsFileAddress,
        file: &mut FsFileWire,
        archive_token: u32,
        file_id: u32,
    ) -> Result<bool, NitroFsFileRuntimeError> {
        self.ensure_not_busy(file)?;
        if file.stat & FS_FILE_STATUS_IS_FILE != 0 {
            return Err(NitroFsFileRuntimeError::FileAlreadyOpen);
        }
        if archive_token == 0 || archive_token != self.rom_archive_token {
            return Ok(false);
        }
        let file_id = match u16::try_from(file_id) {
            Ok(file_id) => file_id,
            Err(_) => return Ok(false),
        };

        file.arc = archive_token;
        file.arg.words[0] = archive_token;
        file.arg.words[1] = u32::from(file_id);
        begin_sync_command(file, FS_COMMAND_OPENFILEFAST);

        if let Err(error) = self.registry.open_rom_file_id(address, file_id) {
            finish_sync_command(file, FS_FILE_RESULT_FAILURE);
            return match error {
                error @ NitroFsFileRegistryError::FileNotInitialized
                | error @ NitroFsFileRegistryError::FileAlreadyOpen
                | error @ NitroFsFileRegistryError::NullFileObject => {
                    Err(NitroFsFileRuntimeError::Registry(error))
                }
                _ => Ok(false),
            };
        }

        let Some((top, _)) = self.registry.file_extent_by_id(file_id) else {
            let _ = self.registry.close_file(address);
            finish_sync_command(file, FS_FILE_RESULT_FAILURE);
            return Err(NitroFsFileRuntimeError::MissingFileExtent(file_id));
        };
        let length = match self.registry.get_length(address) {
            Ok(length) => length,
            Err(error) => {
                let _ = self.registry.close_file(address);
                finish_sync_command(file, FS_FILE_RESULT_FAILURE);
                return Err(error.into());
            }
        };
        let Some(bottom) = top.checked_add(length) else {
            let _ = self.registry.close_file(address);
            finish_sync_command(file, FS_FILE_RESULT_FAILURE);
            return Err(NitroFsFileRuntimeError::PositionOverflow);
        };

        // Um override VFS pode alterar o comprimento do arquivo sem alterar a
        // FAT física. O wire mantém o top FAT e expõe o comprimento efetivo.
        file.prop.word0 = u32::from(file_id);
        file.prop.word1 = top;
        file.prop.word2 = bottom;
        file.prop.word3 = top;
        // OPENFILEFAST executa OPENFILEDIRECT internamente e deixa estes args.
        file.arg.words[0] = top;
        file.arg.words[1] = bottom;
        file.arg.words[2] = u32::from(file_id);
        // FSi_OpenFileFastCommand encadeia OPENFILEDIRECT sem restaurar
        // command, então o objeto termina refletindo o comando interno.
        file.command = FS_COMMAND_OPENFILEDIRECT;
        finish_sync_command(file, FS_FILE_RESULT_SUCCESS);
        file.stat |= FS_FILE_STATUS_IS_FILE;
        file.stat &= !FS_FILE_STATUS_IS_DIR;
        Ok(true)
    }

    /// Abre uma faixa do archive ROM com a semântica síncrona de FS_OpenFileDirect.
    ///
    /// Os argumentos top/bottom/index são mantidos no wire exatamente como
    /// fornecidos ao comando NitroSDK. O registry resolve a faixa para o handle
    /// hospedeiro, usando um File ID válido como hint autoritativo e procurando
    /// a primeira entrada FAT quando o hint está fora da tabela.
    pub fn open_file_direct(
        &self,
        address: FsFileAddress,
        file: &mut FsFileWire,
        archive_token: u32,
        image_top: u32,
        image_bottom: u32,
        file_index: u32,
    ) -> Result<bool, NitroFsFileRuntimeError> {
        self.ensure_not_busy(file)?;
        if file.stat & FS_FILE_STATUS_IS_FILE != 0 {
            return Err(NitroFsFileRuntimeError::FileAlreadyOpen);
        }
        if archive_token == 0 || archive_token != self.rom_archive_token {
            return Ok(false);
        }

        file.arc = archive_token;
        file.arg.words[0] = image_top;
        file.arg.words[1] = image_bottom;
        file.arg.words[2] = file_index;
        begin_sync_command(file, FS_COMMAND_OPENFILEDIRECT);

        if let Err(error) =
            self.registry
                .open_rom_direct(address, image_top, image_bottom, file_index)
        {
            finish_sync_command(file, FS_FILE_RESULT_FAILURE);
            return match error {
                error @ NitroFsFileRegistryError::FileNotInitialized
                | error @ NitroFsFileRegistryError::FileAlreadyOpen
                | error @ NitroFsFileRegistryError::NullFileObject => {
                    Err(NitroFsFileRuntimeError::Registry(error))
                }
                _ => Ok(false),
            };
        }

        let length = match self.registry.get_length(address) {
            Ok(length) => length,
            Err(error) => {
                let _ = self.registry.close_file(address);
                finish_sync_command(file, FS_FILE_RESULT_FAILURE);
                return Err(error.into());
            }
        };
        let Some(logical_bottom) = image_top.checked_add(length) else {
            let _ = self.registry.close_file(address);
            finish_sync_command(file, FS_FILE_RESULT_FAILURE);
            return Err(NitroFsFileRuntimeError::PositionOverflow);
        };

        // A faixa guest tem o comprimento do arquivo resolvido pelo VFS.
        // Para uma subfaixa ROM, length == image_bottom - image_top e o limite
        // permanece idêntico ao solicitado; para a FAT completa, um override
        // pode fornecer bytes a mais ou a menos que a entrada física.
        file.prop.word0 = file_index;
        file.prop.word1 = image_top;
        file.prop.word2 = logical_bottom;
        file.prop.word3 = image_top;
        finish_sync_command(file, FS_FILE_RESULT_SUCCESS);
        file.stat |= FS_FILE_STATUS_IS_FILE;
        file.stat &= !FS_FILE_STATUS_IS_DIR;
        Ok(true)
    }

    /// Lê bytes e atualiza comando, status, resultado, argumentos e cursor.
    ///
    /// destination_token é o endereço guest de 32 bits que a futura borda C
    /// colocará em FSReadFileInfo.dst. O slice continua validado pelo Rust.
    pub fn read_file(
        &self,
        address: FsFileAddress,
        file: &mut FsFileWire,
        destination_token: u32,
        destination: &mut [u8],
        requested_length: i32,
    ) -> Result<i32, NitroFsFileRuntimeError> {
        self.ensure_open_file(file)?;
        self.ensure_not_busy(file)?;
        if requested_length < 0 {
            return Err(NitroFsFileRuntimeError::NegativeLength(requested_length));
        }
        if destination_token == 0 {
            return Err(NitroFsFileRuntimeError::NullBufferToken);
        }

        let position = file.prop.word3;
        let remaining = file.prop.word2.saturating_sub(position);
        let requested = u32::try_from(requested_length).unwrap_or(u32::MAX);
        let bounded = requested.min(remaining);

        let bounded_length = usize::try_from(bounded).unwrap_or(usize::MAX);
        if destination.len() < bounded_length {
            return Err(NitroFsFileRuntimeError::DestinationBufferTooSmall {
                required: bounded_length,
                available: destination.len(),
            });
        }

        file.arg.words[0] = destination_token;
        file.arg.words[1] = requested;
        file.arg.words[2] = bounded;
        begin_sync_command(file, FS_COMMAND_READFILE);

        let bounded_i32 = i32::try_from(bounded)
            .map_err(|_| NitroFsFileRuntimeError::NegativeLength(requested_length))?;
        match self
            .registry
            .read_file(address, &mut destination[..bounded_length], bounded_i32)
        {
            Ok(bytes_read) => {
                let bytes_read = u32::try_from(bytes_read).unwrap_or(0);
                file.prop.word3 = position
                    .checked_add(bytes_read)
                    .ok_or(NitroFsFileRuntimeError::PositionOverflow)?;
                finish_sync_command(file, FS_FILE_RESULT_SUCCESS);
                Ok(i32::try_from(bytes_read).unwrap_or(i32::MAX))
            }
            Err(error) => {
                finish_sync_command(file, FS_FILE_RESULT_FAILURE);
                Err(NitroFsFileRuntimeError::Registry(error))
            }
        }
    }

    /// Move o cursor com clamp NitroSDK e grava a posição absoluta em FSFile.
    ///
    /// O SDK implementa seek como ajuste direto de prop.file.pos; não envia
    /// um comando ao archive e não altera command, stat ou error.
    pub fn seek_file(
        &self,
        address: FsFileAddress,
        file: &mut FsFileWire,
        offset: i32,
        origin: u32,
    ) -> Result<u32, NitroFsFileRuntimeError> {
        self.ensure_open_file(file)?;
        self.ensure_not_busy(file)?;

        let origin = match origin {
            FS_SEEK_SET => FileSeekOrigin::Start,
            FS_SEEK_CUR => FileSeekOrigin::Current,
            FS_SEEK_END => FileSeekOrigin::End,
            other => return Err(NitroFsFileRuntimeError::InvalidSeekOrigin(other)),
        };
        let relative = self.registry.seek_file(address, offset, origin)?;
        file.prop.word3 = file
            .prop
            .word1
            .checked_add(relative)
            .ok_or(NitroFsFileRuntimeError::PositionOverflow)?;
        Ok(relative)
    }

    /// Retorna FS_GetLength diretamente dos limites wire do arquivo.
    #[must_use]
    pub fn get_length(&self, file: &FsFileWire) -> u32 {
        file.prop.file_length()
    }

    /// Retorna FS_GetPosition como posição relativa ao top do arquivo.
    #[must_use]
    pub fn get_position(&self, file: &FsFileWire) -> u32 {
        file.prop.file_position()
    }

    /// Fecha o handle, limpa o archive e invalida o comando como o NitroSDK.
    pub fn close_file(
        &self,
        address: FsFileAddress,
        file: &mut FsFileWire,
    ) -> Result<(), NitroFsFileRuntimeError> {
        self.ensure_open_file(file)?;
        self.ensure_not_busy(file)?;
        begin_sync_command(file, FS_COMMAND_CLOSEFILE);

        if let Err(error) = self.registry.close_file(address) {
            finish_sync_command(file, FS_FILE_RESULT_FAILURE);
            return Err(NitroFsFileRuntimeError::Registry(error));
        }

        finish_sync_command(file, FS_FILE_RESULT_SUCCESS);
        file.arc = 0;
        file.command = FS_COMMAND_INVALID;
        file.stat &= !(FS_FILE_STATUS_IS_FILE | FS_FILE_STATUS_IS_DIR);
        Ok(())
    }

    /// Quantidade de arquivos atualmente mantidos pelo registry.
    #[must_use]
    pub fn open_file_count(&self) -> usize {
        self.registry.open_file_count()
    }

    fn ensure_open_file(&self, file: &FsFileWire) -> Result<(), NitroFsFileRuntimeError> {
        if file.stat & FS_FILE_STATUS_IS_FILE == 0 {
            Err(NitroFsFileRuntimeError::NotOpenFile)
        } else {
            Ok(())
        }
    }

    fn ensure_not_busy(&self, file: &FsFileWire) -> Result<(), NitroFsFileRuntimeError> {
        if file.stat & FS_FILE_STATUS_BUSY != 0 {
            Err(NitroFsFileRuntimeError::Busy)
        } else {
            Ok(())
        }
    }
}

fn begin_sync_command(file: &mut FsFileWire, command: u32) {
    file.command = command;
    file.error = FS_FILE_RESULT_BUSY;
    file.stat |= FS_FILE_STATUS_BUSY | FS_FILE_STATUS_SYNC;
}

fn finish_sync_command(file: &mut FsFileWire, result: u32) {
    file.stat &= !OPERATION_STATUS_MASK;
    file.error = result;
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use arkeon_cartridge::{NitroFs, crc16_nintendo_ds};
    use arkeon_pokeplatinum::{
        FS_COMMAND_INVALID, FS_COMMAND_OPENFILEDIRECT, FS_COMMAND_READFILE, FS_FILE_RESULT_FAILURE,
        FS_FILE_RESULT_SUCCESS, FS_FILE_STATUS_BUSY, FS_FILE_STATUS_IS_DIR, FS_FILE_STATUS_IS_FILE,
        FsFileArgumentsWire, FsFileLinkWire, FsFilePropertiesWire, FsFileThreadQueueWire,
        FsFileWire,
    };

    use crate::nitro_fs_file_registry::{FsFileAddress, NitroFsFileRegistryError};

    use super::{NitroFsFileRuntime, NitroFsFileRuntimeError};

    const ROM_ARCHIVE_TOKEN: u32 = 0x0200_1000;
    const FILE_ADDRESS: usize = 0x1000;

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

    fn runtime() -> NitroFsFileRuntime<Cursor<Vec<u8>>> {
        let nitrofs = NitroFs::open(Cursor::new(synthetic_rom())).expect("NitroFS sintético");
        NitroFsFileRuntime::new(nitrofs, ROM_ARCHIVE_TOKEN).expect("runtime Nitro FS")
    }

    fn address() -> FsFileAddress {
        FsFileAddress::new(FILE_ADDRESS).expect("endereço de FSFile")
    }

    fn initialized_runtime() -> (NitroFsFileRuntime<Cursor<Vec<u8>>>, FsFileWire) {
        let runtime = runtime();
        let mut file = FsFileWire {
            error: 0xA5A5_5A5A,
            prop: FsFilePropertiesWire {
                word0: 0x1111_1111,
                word1: 0x2222_2222,
                word2: 0x3333_3333,
                word3: 0x4444_4444,
            },
            arg: FsFileArgumentsWire {
                words: [1, 2, 3, 4, 5, 6],
            },
            ..FsFileWire::default()
        };
        runtime
            .init_file(address(), &mut file)
            .expect("FS_InitFile");
        (runtime, file)
    }

    #[test]
    fn init_file_matches_sdk_field_writes_and_preserves_error_properties_and_arguments() {
        let (runtime, file) = initialized_runtime();
        assert_eq!(runtime.open_file_count(), 0);
        assert_eq!(file.link, FsFileLinkWire::default());
        assert_eq!(file.arc, 0);
        assert_eq!(file.stat, 0);
        assert_eq!(file.command, FS_COMMAND_INVALID);
        assert_eq!(file.queue, FsFileThreadQueueWire::default());
        assert_eq!(file.error, 0xA5A5_5A5A);
        assert_eq!(
            file.prop,
            FsFilePropertiesWire {
                word0: 0x1111_1111,
                word1: 0x2222_2222,
                word2: 0x3333_3333,
                word3: 0x4444_4444,
            }
        );
        assert_eq!(file.arg.words, [1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn path_conversion_and_open_fast_populate_absolute_fat_positions() {
        let (runtime, mut file) = initialized_runtime();
        assert_eq!(
            runtime.convert_path_to_file_id("ROM:/A.B"),
            Some([ROM_ARCHIVE_TOKEN, 0])
        );
        assert!(
            runtime
                .open_file(address(), &mut file, "ROM:/A.B")
                .expect("open path")
        );

        assert_eq!(file.arc, ROM_ARCHIVE_TOKEN);
        assert_eq!(file.command, FS_COMMAND_OPENFILEDIRECT);
        assert_eq!(file.error, FS_FILE_RESULT_SUCCESS);
        assert_eq!(file.stat, FS_FILE_STATUS_IS_FILE);
        assert_eq!(file.prop.word0, 0);
        assert_eq!(file.prop.word1, 0x200);
        assert_eq!(file.prop.word2, 0x204);
        assert_eq!(file.prop.word3, 0x200);
        assert_eq!(&file.arg.words[..3], &[0x200, 0x204, 0]);
    }

    #[test]
    fn direct_open_preserves_wire_range_and_reads_the_requested_rom_window() {
        let (runtime, mut file) = initialized_runtime();
        assert!(
            runtime
                .open_file_direct(
                    address(),
                    &mut file,
                    ROM_ARCHIVE_TOKEN,
                    0x201,
                    0x204,
                    u32::MAX
                )
                .expect("abrir janela ROM por FS_OpenFileDirect")
        );
        assert_eq!(file.arc, ROM_ARCHIVE_TOKEN);
        assert_eq!(file.command, FS_COMMAND_OPENFILEDIRECT);
        assert_eq!(file.error, FS_FILE_RESULT_SUCCESS);
        assert_eq!(file.stat & FS_FILE_STATUS_IS_FILE, FS_FILE_STATUS_IS_FILE);
        assert_eq!(
            file.prop,
            FsFilePropertiesWire {
                word0: u32::MAX,
                word1: 0x201,
                word2: 0x204,
                word3: 0x201,
            }
        );
        assert_eq!(&file.arg.words[..3], &[0x201, 0x204, u32::MAX]);

        let mut bytes = [0_u8; 3];
        assert_eq!(
            runtime
                .read_file(address(), &mut file, 0x0200_2000, &mut bytes, 3)
                .expect("ler janela direta"),
            3
        );
        assert_eq!(&bytes, b"ATA");
        runtime
            .close_file(address(), &mut file)
            .expect("fechar janela direta");
    }

    #[test]
    fn direct_open_rejects_wrong_archive_without_mutating_fsfile() {
        let (runtime, mut file) = initialized_runtime();
        let before = file;
        assert!(
            !runtime
                .open_file_direct(address(), &mut file, 0x0200_2004, 0x200, 0x204, 0)
                .expect("archive estrangeiro deve resultar false")
        );
        assert_eq!(file, before);
        assert_eq!(runtime.open_file_count(), 0);
    }

    #[test]
    fn direct_open_with_authoritative_mismatched_hint_fails_without_opening_a_handle() {
        let (runtime, mut file) = initialized_runtime();
        assert!(
            !runtime
                .open_file_direct(address(), &mut file, ROM_ARCHIVE_TOKEN, 0x180, 0x184, 0)
                .expect("hint válido incompatível deve resultar false")
        );
        assert_eq!(file.error, FS_FILE_RESULT_FAILURE);
        assert_eq!(file.stat & FS_FILE_STATUS_IS_FILE, 0);
        assert_eq!(runtime.open_file_count(), 0);
    }

    #[test]
    fn missing_path_does_not_mutate_the_target_fsfile() {
        let (runtime, mut file) = initialized_runtime();
        let before = file;
        assert!(
            !runtime
                .open_file(address(), &mut file, "ROM:/MISSING")
                .expect("missing path is an ordinary false result")
        );
        assert_eq!(file, before);
    }

    #[test]
    fn read_preserves_short_eof_result_and_updates_inline_state() {
        let (runtime, mut file) = initialized_runtime();
        runtime.open_file(address(), &mut file, "a.b").unwrap();

        let mut bytes = [0_u8; 8];
        assert_eq!(
            runtime
                .read_file(address(), &mut file, 0x0200_8000, &mut bytes, 8)
                .unwrap(),
            4
        );
        assert_eq!(&bytes[..4], b"DATA");
        assert_eq!(runtime.get_length(&file), 4);
        assert_eq!(runtime.get_position(&file), 4);
        assert_eq!(file.prop.word3, 0x204);
        assert_eq!(file.command, FS_COMMAND_READFILE);
        assert_eq!(file.error, FS_FILE_RESULT_SUCCESS);
        assert_eq!(file.stat, FS_FILE_STATUS_IS_FILE);
        assert_eq!(&file.arg.words[..3], &[0x0200_8000, 8, 4]);

        assert_eq!(
            runtime
                .read_file(address(), &mut file, 0x0200_8000, &mut bytes, 8)
                .unwrap(),
            0
        );
        assert_eq!(runtime.get_position(&file), 4);
    }

    #[test]
    fn seek_uses_absolute_fsfile_position_and_nitro_sdk_clamp() {
        let (runtime, mut file) = initialized_runtime();
        runtime.open_file(address(), &mut file, "a.b").unwrap();
        let prior_command = file.command;

        assert_eq!(runtime.seek_file(address(), &mut file, -10, 0).unwrap(), 0);
        assert_eq!(file.prop.word3, file.prop.word1);
        assert_eq!(runtime.seek_file(address(), &mut file, 99, 1).unwrap(), 4);
        assert_eq!(file.prop.word3, file.prop.word2);
        assert_eq!(runtime.seek_file(address(), &mut file, -1, 2).unwrap(), 3);
        assert_eq!(file.prop.word3, 0x203);
        assert_eq!(file.command, prior_command);
        assert_eq!(file.error, FS_FILE_RESULT_SUCCESS);
        assert_eq!(file.stat, FS_FILE_STATUS_IS_FILE);
    }

    #[test]
    fn invalid_seek_mode_does_not_change_fsfile() {
        let (runtime, mut file) = initialized_runtime();
        runtime.open_file(address(), &mut file, "a.b").unwrap();
        let before = file;
        assert!(matches!(
            runtime.seek_file(address(), &mut file, 0, 9),
            Err(NitroFsFileRuntimeError::InvalidSeekOrigin(9))
        ));
        assert_eq!(file, before);
    }

    #[test]
    fn close_matches_sdk_state_transition_and_keeps_file_extent_words() {
        let (runtime, mut file) = initialized_runtime();
        runtime.open_file(address(), &mut file, "a.b").unwrap();
        let extent = file.prop;

        runtime.close_file(address(), &mut file).unwrap();
        assert_eq!(runtime.open_file_count(), 0);
        assert_eq!(file.arc, 0);
        assert_eq!(file.command, FS_COMMAND_INVALID);
        assert_eq!(file.error, FS_FILE_RESULT_SUCCESS);
        assert_eq!(
            file.stat & (FS_FILE_STATUS_IS_FILE | FS_FILE_STATUS_IS_DIR),
            0
        );
        assert_eq!(file.stat & FS_FILE_STATUS_BUSY, 0);
        assert_eq!(file.prop, extent);
    }

    #[test]
    fn rejects_wrong_archive_and_uninitialized_objects_without_corrupting_state() {
        let (runtime, mut file) = initialized_runtime();
        let before = file;
        assert!(
            !runtime
                .open_file_fast(address(), &mut file, ROM_ARCHIVE_TOKEN + 4, 0)
                .unwrap()
        );
        assert_eq!(file, before);

        let uninitialized = FsFileAddress::new(FILE_ADDRESS + 4).unwrap();
        let mut other = FsFileWire {
            command: FS_COMMAND_INVALID,
            ..FsFileWire::default()
        };
        assert!(matches!(
            runtime.open_file_fast(uninitialized, &mut other, ROM_ARCHIVE_TOKEN, 0),
            Err(NitroFsFileRuntimeError::Registry(
                NitroFsFileRegistryError::FileNotInitialized
            ))
        ));
        assert_eq!(other.error, FS_FILE_RESULT_FAILURE);
        assert_eq!(other.stat & FS_FILE_STATUS_IS_FILE, 0);
    }
}
