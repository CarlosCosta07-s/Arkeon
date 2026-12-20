//! Sessão NitroFS que reúne as tabelas FAT/FNT e os handles de arquivo.
//!
//! A sessão lê as tabelas brutas e constrói o parser NitroFS a partir do mesmo
//! leitor do cartucho. A memória do jogo continua fornecida pelo chamador; este
//! módulo não reserva Main Arena nem simula o registro do archive "rom".

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use arkeon_cartridge::{NdsOverlayTable, NitroFs, NitroFsError};

use crate::data_vfs::DataVfs;
use crate::nitro_fs_archive_registry::FsArchiveTokenRegistry;
use crate::nitro_fs_file_registry::{NitroFsFileRegistry, NitroFsFileRegistryError};
use crate::nitro_fs_tables::{
    NitroFsLoadedTables, NitroFsTableError, NitroFsTableImage, NitroFsTableView,
};

/// Erros encontrados ao montar a sessão NitroFS hospedeira.
#[derive(Debug)]
pub enum NitroFsRuntimeError {
    /// As tabelas brutas FAT/FNT não puderam ser lidas/validadas.
    Tables(NitroFsTableError),
    /// O parser NitroFS não pôde abrir o cartucho.
    FileSystem(NitroFsError),
    /// A tabela de handles de arquivo não pôde ser criada.
    Registry(NitroFsFileRegistryError),
    /// FS_Init ainda não foi chamado para esta sessão.
    NotInitialized,
    /// FS_Init foi chamado mais de uma vez.
    AlreadyInitialized,
    /// O caminho solicitado não existe na FAT do ROM principal.
    FileNotFound {
        /// Caminho NitroFS consultado.
        path: String,
    },
    /// A entrada FAT não possui uma extensão disponível.
    FileExtentUnavailable {
        /// File ID da entrada FAT.
        file_id: u16,
    },
    /// A extensão FAT possui limites invertidos.
    InvalidFileExtent {
        /// File ID da entrada FAT.
        file_id: u16,
        /// Offset inicial absoluto.
        start: u32,
        /// Offset final exclusivo.
        end: u32,
    },
    /// A entrada excede o limite de leitura fornecido pelo chamador.
    FileTooLarge {
        /// Caminho consultado.
        path: String,
        /// Tamanho reportado pela FAT.
        size: usize,
        /// Limite definido pelo chamador.
        limit: usize,
    },
    /// Não foi possível reservar memória para a cópia do arquivo.
    FileAllocationFailed {
        /// Tamanho solicitado em bytes.
        size: usize,
    },
    /// O buffer do jogo é menor que o tamanho solicitado por FS_GetTableSize.
    TableBufferTooSmall {
        /// Tamanho mínimo exigido.
        required: usize,
        /// Capacidade fornecida.
        available: usize,
    },
}

impl Display for NitroFsRuntimeError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tables(error) => write!(formatter, "tabelas NitroFS: {error}"),
            Self::FileSystem(error) => write!(formatter, "parser NitroFS: {error}"),
            Self::Registry(error) => write!(formatter, "handles NitroFS: {error}"),
            Self::NotInitialized => formatter.write_str("FS_Init ainda não foi chamado"),
            Self::AlreadyInitialized => formatter.write_str("FS_Init já foi chamado nesta sessão"),
            Self::FileNotFound { path } => {
                write!(formatter, "arquivo NitroFS não encontrado: {path}")
            }
            Self::FileExtentUnavailable { file_id } => {
                write!(
                    formatter,
                    "extensão FAT indisponível para o File ID {file_id}"
                )
            }
            Self::InvalidFileExtent {
                file_id,
                start,
                end,
            } => write!(
                formatter,
                "extensão FAT inválida para o File ID {file_id}: {start:#X}..{end:#X}"
            ),
            Self::FileTooLarge { path, size, limit } => write!(
                formatter,
                "arquivo NitroFS {path} tem {size} bytes; limite de leitura é {limit}"
            ),
            Self::FileAllocationFailed { size } => {
                write!(
                    formatter,
                    "falha ao reservar {size} bytes para arquivo NitroFS"
                )
            }
            Self::TableBufferTooSmall {
                required,
                available,
            } => write!(
                formatter,
                "FS_LoadTable recebeu {available} bytes; são necessários {required}"
            ),
        }
    }
}

impl Error for NitroFsRuntimeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Tables(error) => Some(error),
            Self::FileSystem(error) => Some(error),
            Self::Registry(error) => Some(error),
            Self::NotInitialized
            | Self::AlreadyInitialized
            | Self::FileNotFound { .. }
            | Self::FileExtentUnavailable { .. }
            | Self::InvalidFileExtent { .. }
            | Self::FileTooLarge { .. }
            | Self::FileAllocationFailed { .. }
            | Self::TableBufferTooSmall { .. } => None,
        }
    }
}

impl From<NitroFsTableError> for NitroFsRuntimeError {
    fn from(error: NitroFsTableError) -> Self {
        Self::Tables(error)
    }
}

impl From<NitroFsError> for NitroFsRuntimeError {
    fn from(error: NitroFsError) -> Self {
        Self::FileSystem(error)
    }
}

impl From<NitroFsFileRegistryError> for NitroFsRuntimeError {
    fn from(error: NitroFsFileRegistryError) -> Self {
        Self::Registry(error)
    }
}

/// Leitor de cartucho usado pela sessão NitroFS: emprestado ou possuído.
///
/// A forma emprestada preserva o uso de curta duração dos diagnósticos e
/// testes. A forma possuída permite que o `GameRuntime` mantenha o NitroFS vivo
/// entre frames sem referência autorreferente nem `'static` artificial.
#[derive(Debug)]
pub enum NitroFsReader<'a, R> {
    /// Leitor emprestado exclusivamente pelo chamador durante `'a`.
    Borrowed(&'a mut R),
    /// Leitor de propriedade da própria sessão.
    Owned(Box<R>),
}

impl<R> NitroFsReader<'_, R> {
    fn get_mut(&mut self) -> &mut R {
        match self {
            Self::Borrowed(reader) => reader,
            Self::Owned(reader) => reader,
        }
    }
}

impl<R: Read> Read for NitroFsReader<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.get_mut().read(buffer)
    }
}

impl<R: Seek> Seek for NitroFsReader<'_, R> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.get_mut().seek(position)
    }
}

/// Sessão hospedeira de filesystem para um cartucho Nintendo DS.
///
/// O leitor é emprestado exclusivamente durante a vida da sessão (`new`) ou
/// transferido para ela (`new_owned`). As tabelas e o parser usam esse mesmo leitor, mas mantêm
/// representações independentes: uma cópia FAT/FNT para o heap do jogo e um
/// índice validado para resolução/leitura segura no host.
pub struct NitroFsRuntime<'a, R> {
    tables: NitroFsTableImage,
    arm9_overlay_table: NdsOverlayTable,
    files: NitroFsFileRegistry<NitroFsReader<'a, R>>,
    archives: Arc<FsArchiveTokenRegistry>,
    state: Mutex<NitroFsRuntimeState>,
}

#[derive(Debug, Default, Clone, Copy)]
struct NitroFsRuntimeState {
    initialized: bool,
    default_dma_no: u32,
    loaded_tables: Option<NitroFsLoadedTables>,
}

impl<'a, R: Read + Seek + Send> NitroFsRuntime<'a, R> {
    /// Cria a sessão e valida o cabeçalho, as tabelas e o parser NitroFS.
    ///
    /// Nenhuma memória do jogo é alterada durante a construção. O chamador
    /// ainda deve reservar a Main Arena e chamar load_tables_into com seu
    /// buffer, verificando o resultado antes de iniciar o jogo.
    pub fn new(reader: &'a mut R) -> Result<Self, NitroFsRuntimeError> {
        Self::new_with_archive_registry(reader, Arc::new(FsArchiveTokenRegistry::new()))
    }

    /// Cria a sessão usando um registry de archives compartilhado com o bootstrap.
    pub fn new_with_archive_registry(
        reader: &'a mut R,
        archives: Arc<FsArchiveTokenRegistry>,
    ) -> Result<Self, NitroFsRuntimeError> {
        Self::new_with_archive_registry_and_vfs(reader, archives, DataVfs::empty())
    }

    /// Cria a sessão NitroFS com um VFS próprio de dados/mods.
    pub fn new_with_archive_registry_and_vfs(
        reader: &'a mut R,
        archives: Arc<FsArchiveTokenRegistry>,
        vfs: DataVfs,
    ) -> Result<Self, NitroFsRuntimeError> {
        Self::from_reader(NitroFsReader::Borrowed(reader), archives, vfs)
    }

    /// Cria a sessão transferindo a posse do leitor do cartucho.
    ///
    /// Usado pelo proprietário persistente do jogo: o leitor vive exatamente
    /// tanto quanto a sessão NitroFS e é fechado no seu drop.
    pub fn new_owned(
        reader: R,
        archives: Arc<FsArchiveTokenRegistry>,
        vfs: DataVfs,
    ) -> Result<NitroFsRuntime<'static, R>, NitroFsRuntimeError>
    where
        R: 'static,
    {
        NitroFsRuntime::from_reader(NitroFsReader::Owned(Box::new(reader)), archives, vfs)
    }

    fn from_reader(
        mut reader: NitroFsReader<'a, R>,
        archives: Arc<FsArchiveTokenRegistry>,
        vfs: DataVfs,
    ) -> Result<Self, NitroFsRuntimeError> {
        let tables = NitroFsTableImage::read_from(&mut reader)?;
        let nitrofs = NitroFs::open(reader)?;
        let arm9_overlay_table = nitrofs.arm9_overlays().clone();
        let files = NitroFsFileRegistry::new_with_vfs(nitrofs, vfs)?;

        Ok(Self {
            tables,
            arm9_overlay_table,
            files,
            archives,
            state: Mutex::new(NitroFsRuntimeState::default()),
        })
    }

    fn lock_state(&self) -> MutexGuard<'_, NitroFsRuntimeState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Inicializa a sessão NitroFS; representa o estado de FS_Init(default_dma_no).
    ///
    /// O valor DMA é preservado para a futura ABI. O backend hospedeiro lê
    /// diretamente do cartucho e não usa DMA de hardware.
    pub fn init(&self, default_dma_no: u32) -> Result<(), NitroFsRuntimeError> {
        let mut state = self.lock_state();
        if state.initialized {
            return Err(NitroFsRuntimeError::AlreadyInitialized);
        }
        state.initialized = true;
        state.default_dma_no = default_dma_no;
        Ok(())
    }

    /// Tabela ARM9 y9 validada a partir do mesmo cartucho desta sessão.
    ///
    /// Os registros são preservados para que o proprietário instale a tabela
    /// no loader nativo antes de executar NitroMain ou qualquer aplicação.
    #[must_use]
    pub const fn arm9_overlay_table(&self) -> &NdsOverlayTable {
        &self.arm9_overlay_table
    }

    /// Informa se FS_Init já foi chamado para esta sessão.
    #[must_use]
    pub fn is_initialized(&self) -> bool {
        self.lock_state().initialized
    }

    /// DMA padrão configurado por FS_Init.
    pub fn default_dma_no(&self) -> Result<u32, NitroFsRuntimeError> {
        let state = self.lock_state();
        if !state.initialized {
            return Err(NitroFsRuntimeError::NotInitialized);
        }
        Ok(state.default_dma_no)
    }

    /// Tamanho exato que o equivalente a FS_GetTableSize deve reportar.
    ///
    /// Como no NitroSDK, a consulta exige que FS_Init já tenha sido chamado.
    pub fn get_table_size(&self) -> Result<u32, NitroFsRuntimeError> {
        if !self.is_initialized() {
            return Err(NitroFsRuntimeError::NotInitialized);
        }
        Ok(self.tables.required_size())
    }

    /// Tamanho bruto exigido pela imagem; disponível para diagnóstico pré-init.
    #[must_use]
    pub const fn required_table_size(&self) -> u32 {
        self.tables.required_size()
    }

    /// Preenche o buffer recebido com FAT alinhada seguida da FNT.
    ///
    /// O método exige FS_Init e devolve o erro de capacidade sem alterar o
    /// buffer. O endereço do heap não é armazenado, apenas offsets/tamanhos.
    pub fn load_tables_into(
        &self,
        memory: &mut [u8],
    ) -> Result<NitroFsLoadedTables, NitroFsRuntimeError> {
        if !self.is_initialized() {
            return Err(NitroFsRuntimeError::NotInitialized);
        }
        let loaded =
            self.tables
                .load_into(memory)
                .ok_or(NitroFsRuntimeError::TableBufferTooSmall {
                    required: usize::try_from(self.tables.required_size()).unwrap_or(usize::MAX),
                    available: memory.len(),
                })?;
        self.lock_state().loaded_tables = Some(loaded);
        Ok(loaded)
    }

    /// Carrega FAT/FNT e devolve uma visão que mantém emprestado o buffer do chamador.
    ///
    /// A memória não é retida como ponteiro dentro do runtime. Enquanto a visão
    /// estiver viva, o borrow impede que o chamador altere o buffer.
    pub fn load_table_view_into<'b>(
        &self,
        memory: &'b mut [u8],
    ) -> Result<NitroFsTableView<'b>, NitroFsRuntimeError> {
        if !self.is_initialized() {
            return Err(NitroFsRuntimeError::NotInitialized);
        }
        let available = memory.len();
        let required = usize::try_from(self.tables.required_size()).unwrap_or(usize::MAX);
        let view =
            self.tables
                .load_view_into(memory)
                .ok_or(NitroFsRuntimeError::TableBufferTooSmall {
                    required,
                    available,
                })?;
        self.lock_state().loaded_tables = Some(view.layout());
        Ok(view)
    }

    /// Metadados do último FS_LoadTable concluído nesta sessão.
    #[must_use]
    pub fn loaded_tables(&self) -> Option<NitroFsLoadedTables> {
        self.lock_state().loaded_tables
    }

    /// Invalida a referência lógica às tabelas e devolve seus offsets/tamanhos.
    ///
    /// O buffer pertence ao chamador (por exemplo, Main Arena) e não é liberado
    /// nem zerado por este método. O proprietário pode usar os metadados para
    /// devolver/liberar a alocação depois que os consumidores não a utilizarem.
    pub fn unload_tables(&self) -> Option<NitroFsLoadedTables> {
        self.lock_state().loaded_tables.take()
    }

    /// Acesso ao registry de tokens guest FSArchive desta sessão.
    ///
    /// O runtime ainda não registra automaticamente o archive `rom`; a
    /// integração do binding FAT/FNT com o token permanece etapa explícita.
    #[must_use]
    pub fn archive_registry(&self) -> &FsArchiveTokenRegistry {
        &self.archives
    }

    /// Retorna uma referência compartilhada ao mesmo registry de archives.
    #[must_use]
    pub fn archive_registry_handle(&self) -> Arc<FsArchiveTokenRegistry> {
        Arc::clone(&self.archives)
    }

    /// Acesso ao registry de objetos FSFile da sessão.
    #[must_use]
    pub const fn files(&self) -> &NitroFsFileRegistry<NitroFsReader<'a, R>> {
        &self.files
    }

    /// Lê e copia um arquivo do NitroFS ROM por caminho, com limite explícito.
    ///
    /// A busca usa a FNT/FAT validadas desta sessão e lê a extensão absoluta do
    /// cartucho sem criar um FSFile temporário. O limite evita que uma entrada
    /// FAT inválida ou inesperadamente grande provoque alocação sem controle.
    /// Este método lê o ROM principal; não aplica overrides do DataVfs/mods.
    ///
    /// # Errors
    ///
    /// Retorna erro antes de alocar quando FS_Init não ocorreu, o caminho não
    /// existe, a extensão é inválida ou excede o limite informado.
    pub fn read_rom_file_by_path(
        &self,
        path: &str,
        max_size: usize,
    ) -> Result<Vec<u8>, NitroFsRuntimeError> {
        if !self.is_initialized() {
            return Err(NitroFsRuntimeError::NotInitialized);
        }

        let file_id =
            self.files
                .file_id_by_path(path)
                .ok_or_else(|| NitroFsRuntimeError::FileNotFound {
                    path: path.to_owned(),
                })?;
        let (start, end) = self
            .files
            .file_extent_by_id(file_id)
            .ok_or(NitroFsRuntimeError::FileExtentUnavailable { file_id })?;
        let length = end
            .checked_sub(start)
            .ok_or(NitroFsRuntimeError::InvalidFileExtent {
                file_id,
                start,
                end,
            })?;
        let size = usize::try_from(length).map_err(|_| NitroFsRuntimeError::InvalidFileExtent {
            file_id,
            start,
            end,
        })?;

        if size > max_size {
            return Err(NitroFsRuntimeError::FileTooLarge {
                path: path.to_owned(),
                size,
                limit: max_size,
            });
        }

        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(size)
            .map_err(|_| NitroFsRuntimeError::FileAllocationFailed { size })?;
        bytes.resize(size, 0);
        self.read_rom_image_range(start, &mut bytes)?;
        Ok(bytes)
    }

    /// Lê uma faixa absoluta da imagem ROM para o backend de FSArchive.
    ///
    /// Exige FS_Init e valida o intervalo completo contra o tamanho da imagem.
    /// Não atualiza FSFile nem interpreta a faixa como uma entrada FAT.
    pub fn read_rom_image_range(
        &self,
        offset: u32,
        destination: &mut [u8],
    ) -> Result<(), NitroFsRuntimeError> {
        if !self.is_initialized() {
            return Err(NitroFsRuntimeError::NotInitialized);
        }
        self.files.read_rom_image_range(offset, destination)?;
        Ok(())
    }

    /// Offset original da FAT dentro da imagem de cartucho.
    #[must_use]
    pub const fn fat_image_offset(&self) -> u32 {
        self.tables.fat_image_offset()
    }

    /// Offset original da FNT dentro da imagem de cartucho.
    #[must_use]
    pub const fn fnt_image_offset(&self) -> u32 {
        self.tables.fnt_image_offset()
    }

    /// Comprimento da FAT bruta preservada pela sessão.
    #[must_use]
    pub fn fat_size(&self) -> usize {
        self.tables.fat_size()
    }

    /// Comprimento da FNT bruta preservada pela sessão.
    #[must_use]
    pub fn fnt_size(&self) -> usize {
        self.tables.fnt_size()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Cursor;

    use arkeon_cartridge::{OverlayProcessor, crc16_nintendo_ds};

    use crate::nitro_fs_file_registry::{FsFileAddress, NitroFsFileRegistryError};

    use super::{NitroFsRuntime, NitroFsRuntimeError};

    fn write_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    pub(crate) fn synthetic_rom() -> Vec<u8> {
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

    pub(crate) fn synthetic_rom_with_arm9_overlay() -> Vec<u8> {
        const OVERLAY_TABLE_OFFSET: usize = 0x210;
        const OVERLAY_TABLE_SIZE: usize = 32;
        const IMAGE_END: usize = OVERLAY_TABLE_OFFSET + OVERLAY_TABLE_SIZE;

        let mut image = synthetic_rom();
        image.resize(IMAGE_END, 0);
        write_u32(&mut image, 0x50, OVERLAY_TABLE_OFFSET as u32);
        write_u32(&mut image, 0x54, OVERLAY_TABLE_SIZE as u32);
        write_u32(&mut image, 0x80, IMAGE_END as u32);

        let words = [
            0,           // ID
            0x021D_0000, // endereço RAM
            0x800,       // imagem
            0x100,       // BSS
            0,           // início de inicializadores estáticos
            0,           // fim de inicializadores estáticos
            0,           // FAT file ID
            0x0100_1234, // compressed_size (24 bits) | flags (8 bits)
        ];
        for (index, word) in words.into_iter().enumerate() {
            write_u32(&mut image, OVERLAY_TABLE_OFFSET + index * 4, word);
        }

        let crc = crc16_nintendo_ds(&image[..0x15E]);
        write_u16(&mut image, 0x15E, crc);
        image
    }

    #[test]
    fn retains_the_validated_arm9_overlay_table_from_the_cartridge() {
        let mut reader = Cursor::new(synthetic_rom_with_arm9_overlay());
        let runtime = NitroFsRuntime::new(&mut reader).expect("sessão NitroFS válida");
        let table = runtime.arm9_overlay_table();

        assert_eq!(table.processor(), OverlayProcessor::Arm9);
        assert_eq!(table.len(), 1);
        let entry = table.by_id(0).expect("overlay ARM9 id 0");
        assert_eq!(entry.ram_address, 0x021D_0000);
        assert_eq!(entry.ram_size, 0x800);
        assert_eq!(entry.bss_size, 0x100);
        assert_eq!(entry.file_id, 0);
        assert_eq!(entry.compressed_size, 0x1234);
        assert_eq!(entry.flags, 1);
    }

    #[test]
    fn owned_reader_session_outlives_the_constructor_scope() {
        let runtime = {
            let reader = Cursor::new(synthetic_rom());
            NitroFsRuntime::new_owned(
                reader,
                std::sync::Arc::new(
                    crate::nitro_fs_archive_registry::FsArchiveTokenRegistry::new(),
                ),
                crate::data_vfs::DataVfs::empty(),
            )
            .expect("sessão NitroFS com leitor próprio")
        };
        runtime.init(3).expect("FS_Init");
        assert_eq!(runtime.default_dma_no().unwrap(), 3);
        let mut table_memory = vec![0_u8; 64];
        runtime
            .load_tables_into(&mut table_memory)
            .expect("FAT/FNT a partir do leitor possuído");

        let file = FsFileAddress::new(0x1000).expect("objeto FSFile sintético");
        runtime.files().init_file(file).unwrap();
        runtime.files().open_file(file, "ROM:/A.B").unwrap();
        let mut output = [0; 4];
        assert_eq!(runtime.files().read_file(file, &mut output, 4).unwrap(), 4);
        assert_eq!(&output, b"DATA");
        runtime.files().close_file(file).unwrap();
    }

    #[test]
    fn builds_table_copy_and_file_registry_from_one_cartridge_reader() {
        let mut reader = Cursor::new(synthetic_rom());
        let runtime = NitroFsRuntime::new(&mut reader).expect("sessão NitroFS válida");
        runtime.init(1).expect("FS_Init");

        assert_eq!(runtime.get_table_size().unwrap(), 64);
        assert_eq!(runtime.default_dma_no().unwrap(), 1);
        assert_eq!(runtime.fat_image_offset(), 0x194);
        assert_eq!(runtime.fnt_image_offset(), 0x180);
        assert_eq!(runtime.fat_size(), 8);
        assert_eq!(runtime.fnt_size(), 13);

        let mut table_memory = vec![0_u8; 64];
        let loaded = runtime
            .load_tables_into(&mut table_memory)
            .expect("carregar FAT/FNT no buffer");

        assert_eq!((table_memory.as_ptr() as usize + loaded.fat_offset) % 32, 0);
        assert_eq!(loaded.fat_size, 8);
        assert_eq!(loaded.fnt_size, 13);
        assert_eq!(runtime.loaded_tables(), Some(loaded));

        let file = FsFileAddress::new(0x1000).expect("objeto FSFile sintético");
        runtime.files().init_file(file).unwrap();
        runtime.files().open_file(file, "ROM:/A.B").unwrap();
        assert_eq!(runtime.files().get_length(file).unwrap(), 4);

        let mut output = [0; 4];
        assert_eq!(runtime.files().read_file(file, &mut output, 4).unwrap(), 4);
        assert_eq!(&output, b"DATA");
        runtime.files().close_file(file).unwrap();
    }

    #[test]
    fn raw_rom_file_read_is_bounded_and_uses_validated_nitrofs_tables() {
        let mut reader = Cursor::new(synthetic_rom());
        let runtime = NitroFsRuntime::new(&mut reader).expect("sessão NitroFS válida");

        assert!(matches!(
            runtime.read_rom_file_by_path("A.B", 4),
            Err(super::NitroFsRuntimeError::NotInitialized)
        ));
        runtime.init(1).expect("FS_Init");
        assert_eq!(
            runtime.read_rom_file_by_path("ROM:/A.B", 4).unwrap(),
            b"DATA"
        );
        assert!(matches!(
            runtime.read_rom_file_by_path("MISSING", 4),
            Err(super::NitroFsRuntimeError::FileNotFound { .. })
        ));
        assert!(matches!(
            runtime.read_rom_file_by_path("A.B", 3),
            Err(super::NitroFsRuntimeError::FileTooLarge {
                size: 4,
                limit: 3,
                ..
            })
        ));
    }

    #[test]
    fn insufficient_game_heap_buffer_fails_without_mutating_memory() {
        let mut reader = Cursor::new(synthetic_rom());
        let runtime = NitroFsRuntime::new(&mut reader).expect("sessão NitroFS válida");
        runtime.init(1).expect("FS_Init");
        let mut table_memory = vec![0x5A; 63];
        let before = table_memory.clone();

        assert!(matches!(
            runtime.load_tables_into(&mut table_memory),
            Err(super::NitroFsRuntimeError::TableBufferTooSmall {
                required: 64,
                available: 63,
            })
        ));
        assert_eq!(table_memory, before);
    }

    #[test]
    fn borrowed_table_view_keeps_fat_and_fnt_in_the_caller_buffer() {
        let mut reader = Cursor::new(synthetic_rom());
        let runtime = NitroFsRuntime::new(&mut reader).expect("sessão NitroFS válida");
        runtime.init(1).expect("FS_Init");
        let mut memory = vec![0xEE; 64];

        {
            let view = runtime
                .load_table_view_into(&mut memory)
                .expect("visão emprestada");
            assert_eq!(view.fat().len(), 8);
            assert_eq!(view.fnt().len(), 13);
            assert_eq!(view.layout(), runtime.loaded_tables().unwrap());
            assert_eq!(
                view.fat()[..8],
                [0x00, 0x02, 0x00, 0x00, 0x04, 0x02, 0x00, 0x00]
            );
        }

        assert_eq!(runtime.loaded_tables().unwrap().fat_size, 8);
    }

    #[test]
    fn unload_tables_returns_metadata_without_mutating_the_owned_buffer() {
        let mut reader = Cursor::new(synthetic_rom());
        let runtime = NitroFsRuntime::new(&mut reader).expect("sessão NitroFS válida");
        runtime.init(1).expect("FS_Init");
        let mut memory = vec![0xEE; 64];
        let loaded = runtime
            .load_tables_into(&mut memory)
            .expect("carregar FAT/FNT");

        assert_eq!(runtime.unload_tables(), Some(loaded));
        assert_eq!(runtime.loaded_tables(), None);
        assert_eq!(
            &memory[loaded.fat_range()],
            &[0x00, 0x02, 0x00, 0x00, 0x04, 0x02, 0x00, 0x00]
        );
        assert_eq!(
            &memory[loaded.fnt_range()][8..13],
            &[3, b'a', b'.', b'b', 0]
        );
    }

    #[test]
    fn borrowed_table_view_rejects_a_small_buffer_without_mutation() {
        let mut reader = Cursor::new(synthetic_rom());
        let runtime = NitroFsRuntime::new(&mut reader).expect("sessão NitroFS válida");
        runtime.init(1).expect("FS_Init");
        let mut memory = vec![0x5A; 63];

        assert!(matches!(
            runtime.load_table_view_into(&mut memory),
            Err(NitroFsRuntimeError::TableBufferTooSmall {
                required: 64,
                available: 63,
            })
        ));
        assert!(memory.iter().all(|byte| *byte == 0x5A));
    }

    #[test]
    fn table_calls_require_fs_init_and_initialization_is_single_use() {
        let mut reader = Cursor::new(synthetic_rom());
        let runtime = NitroFsRuntime::new(&mut reader).expect("sessão NitroFS válida");
        let mut memory = vec![0; 64];

        assert!(matches!(
            runtime.get_table_size(),
            Err(super::NitroFsRuntimeError::NotInitialized)
        ));
        assert!(matches!(
            runtime.load_tables_into(&mut memory),
            Err(super::NitroFsRuntimeError::NotInitialized)
        ));
        runtime.init(1).expect("primeiro FS_Init");
        assert!(matches!(
            runtime.init(1),
            Err(super::NitroFsRuntimeError::AlreadyInitialized)
        ));
    }

    #[test]
    fn file_registry_errors_remain_visible_through_the_runtime() {
        let mut reader = Cursor::new(synthetic_rom());
        let runtime = NitroFsRuntime::new(&mut reader).expect("sessão NitroFS válida");
        runtime.init(1).expect("FS_Init");
        let file = FsFileAddress::new(0x2000).expect("objeto FSFile sintético");

        assert!(matches!(
            runtime.files().get_length(file),
            Err(NitroFsFileRegistryError::FileNotInitialized)
        ));
    }
}
