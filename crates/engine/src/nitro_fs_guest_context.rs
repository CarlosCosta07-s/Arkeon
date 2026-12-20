//! Contexto guest que reúne a sessão NitroFS e a memória mapeada do jogo.
//!
//! O contexto é o ponto de composição Rust para o futuro binding C: uma única
//! sessão mantém o registry e os leases, e um único mapa valida FSArchive,
//! FSFile, FSFileID, caminhos e buffers. O chamador mantém vivos os backings
//! emprestados ao mapa. Endereços guest nunca são convertidos em ponteiros host.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::io::{Read, Seek};
use std::path::Path;

use arkeon_pokeplatinum::FS_SEEK_SET;

use crate::guest_memory::{GuestAddress, GuestMemoryMap};
use crate::guest_nitro_fs_file::{GuestNitroFsFileBridge, GuestNitroFsFileBridgeError};
use crate::nitro_fs_archive_registry::{ArchiveBinding, GuestArchiveToken};
use crate::nitro_fs_archive_session::{
    NitroFsArchiveImageLayout, NitroFsArchiveSession, NitroFsArchiveSessionError,
};
use crate::nitro_fs_tables::NitroFsLoadedTables;
use arkeon_ds_services::PlatinumHeapRuntime;

/// Erros do contexto que coordena sessão, memória guest e operações FSFile.
#[derive(Debug)]
pub enum NitroFsGuestContextError {
    /// Falha no ciclo de vida do archive ou nas tabelas NitroFS.
    Session(NitroFsArchiveSessionError),
    /// Falha ao acessar FSFile, FSFileID, caminho ou buffer guest.
    GuestFile(GuestNitroFsFileBridgeError),
}

impl Display for NitroFsGuestContextError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Session(error) => Display::fmt(error, formatter),
            Self::GuestFile(error) => Display::fmt(error, formatter),
        }
    }
}

impl Error for NitroFsGuestContextError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Session(error) => Some(error),
            Self::GuestFile(error) => Some(error),
        }
    }
}

impl From<NitroFsArchiveSessionError> for NitroFsGuestContextError {
    fn from(error: NitroFsArchiveSessionError) -> Self {
        Self::Session(error)
    }
}

impl From<GuestNitroFsFileBridgeError> for NitroFsGuestContextError {
    fn from(error: GuestNitroFsFileBridgeError) -> Self {
        Self::GuestFile(error)
    }
}

/// Contexto de execução que mantém uma sessão NitroFS e seu mapa guest juntos.
///
/// A sessão é a única proprietária do registry de arquivos e do archive ROM.
/// O mapa contém backings emprestados e validados; o contexto nunca os move,
/// redimensiona ou interpreta como ponteiros nativos.
pub struct NitroFsGuestContext<'reader, 'guest, R> {
    session: NitroFsArchiveSession<'reader, R>,
    memory: GuestMemoryMap<'guest>,
}

impl<'reader, 'guest, R: Read + Seek + Send> NitroFsGuestContext<'reader, 'guest, R> {
    /// Cria o contexto a partir de uma sessão já validada e do mapa guest.
    #[must_use]
    pub fn new(session: NitroFsArchiveSession<'reader, R>, memory: GuestMemoryMap<'guest>) -> Self {
        Self { session, memory }
    }

    /// Inicializa o serviço NitroFS com o canal DMA padrão.
    pub fn init(&self, default_dma_no: u32) -> Result<(), NitroFsGuestContextError> {
        self.session.init(default_dma_no)?;
        Ok(())
    }

    /// Informa se FS_Init já foi executado.
    #[must_use]
    pub fn is_initialized(&self) -> bool {
        self.session.is_initialized()
    }

    /// Registra o FSArchive ROM no registry e inicializa seu wire guest.
    pub fn register_main_rom(
        &mut self,
        token: GuestArchiveToken,
    ) -> Result<ArchiveBinding, NitroFsGuestContextError> {
        Ok(self
            .session
            .register_main_rom_wire(token, &mut self.memory)?)
    }

    /// Preenche offsets e tamanhos FAT/FNT originais no wire FSArchive.
    pub fn configure_main_rom(
        &mut self,
    ) -> Result<NitroFsArchiveImageLayout, NitroFsGuestContextError> {
        Ok(self
            .session
            .configure_main_rom_wire_image(&mut self.memory)?)
    }

    /// Copia FAT/FNT para a reserva da Main Arena do heap Platinum.
    pub fn load_tables_from_main_arena(
        &mut self,
        heap: &mut PlatinumHeapRuntime,
    ) -> Result<NitroFsLoadedTables, NitroFsGuestContextError> {
        Ok(self.session.load_tables_from_main_arena(heap)?)
    }

    /// Descarrega FAT/FNT respeitando a ordem LIFO da Main Arena.
    pub fn unload_tables_from_main_arena(
        &mut self,
        heap: &mut PlatinumHeapRuntime,
    ) -> Result<(), NitroFsGuestContextError> {
        self.session.unload_tables_from_main_arena(heap)?;
        Ok(())
    }

    /// Desregistra o archive ROM depois do fechamento de arquivos e tabelas.
    pub fn unregister_main_rom(&mut self) -> Result<ArchiveBinding, NitroFsGuestContextError> {
        Ok(self.session.unregister_main_rom_wire(&mut self.memory)?)
    }

    /// Inicializa um objeto FSFile na memória guest.
    pub fn init_file(
        &mut self,
        file_address: GuestAddress,
    ) -> Result<(), NitroFsGuestContextError> {
        let session = &self.session;
        let memory = &mut self.memory;
        session.with_guest_files(|runtime| {
            GuestNitroFsFileBridge::init_file(runtime, memory, file_address)
        })??;
        Ok(())
    }

    /// Resolve caminho guest NUL-terminated e grava o par FSFileID.
    pub fn convert_path_to_file_id(
        &mut self,
        output_file_id: GuestAddress,
        path_address: GuestAddress,
    ) -> Result<bool, NitroFsGuestContextError> {
        let session = &self.session;
        let memory = &mut self.memory;
        Ok(session.with_guest_files(|runtime| {
            GuestNitroFsFileBridge::convert_path_to_file_id(
                runtime,
                memory,
                output_file_id,
                path_address,
            )
        })??)
    }

    /// Abre um FSFile por caminho NUL-terminated na memória guest.
    pub fn open_file_path(
        &mut self,
        file_address: GuestAddress,
        path_address: GuestAddress,
    ) -> Result<bool, NitroFsGuestContextError> {
        let session = &self.session;
        let memory = &mut self.memory;
        Ok(session.with_guest_files(|runtime| {
            GuestNitroFsFileBridge::open_file_path(runtime, memory, file_address, path_address)
        })??)
    }

    /// Abre um FSFile pelo FSFileID wire de oito bytes.
    pub fn open_file_fast(
        &mut self,
        file_address: GuestAddress,
        file_id_address: GuestAddress,
    ) -> Result<bool, NitroFsGuestContextError> {
        let session = &self.session;
        let memory = &mut self.memory;
        Ok(session.with_guest_files(|runtime| {
            GuestNitroFsFileBridge::open_file_fast_from_guest(
                runtime,
                memory,
                file_address,
                file_id_address,
            )
        })??)
    }

    /// Abre uma faixa ROM no FSFile guest usando FS_OpenFileDirect.
    ///
    /// A operação aceita somente o token do archive ROM principal desta sessão.
    /// O File ID hint continua no wire mesmo quando a busca FAT usa fallback.
    pub fn open_file_direct(
        &mut self,
        file_address: GuestAddress,
        archive_token: GuestArchiveToken,
        image_top: u32,
        image_bottom: u32,
        file_index: u32,
    ) -> Result<bool, NitroFsGuestContextError> {
        let session = &self.session;
        let memory = &mut self.memory;
        Ok(session.with_guest_files(|runtime| {
            GuestNitroFsFileBridge::open_file_direct(
                runtime,
                memory,
                file_address,
                archive_token.get(),
                image_top,
                image_bottom,
                file_index,
            )
        })??)
    }

    /// Lê bytes de um arquivo para uma faixa mapeada no espaço guest.
    pub fn read_file(
        &mut self,
        file_address: GuestAddress,
        destination: GuestAddress,
        length: i32,
    ) -> Result<i32, NitroFsGuestContextError> {
        let session = &self.session;
        let memory = &mut self.memory;
        Ok(session.with_guest_files(|runtime| {
            GuestNitroFsFileBridge::read_file(runtime, memory, file_address, destination, length)
        })??)
    }

    /// Move o cursor do arquivo e atualiza o wire FSFile.
    pub fn seek_file(
        &mut self,
        file_address: GuestAddress,
        offset: i32,
        origin: u32,
    ) -> Result<u32, NitroFsGuestContextError> {
        let session = &self.session;
        let memory = &mut self.memory;
        Ok(session.with_guest_files(|runtime| {
            GuestNitroFsFileBridge::seek_file(runtime, memory, file_address, offset, origin)
        })??)
    }

    /// Reposiciona o cursor no início do arquivo.
    pub fn rewind_file(
        &mut self,
        file_address: GuestAddress,
    ) -> Result<u32, NitroFsGuestContextError> {
        self.seek_file(file_address, 0, FS_SEEK_SET)
    }

    /// Fecha o FSFile e libera o lease persistente quando for o último aberto.
    pub fn close_file(
        &mut self,
        file_address: GuestAddress,
    ) -> Result<(), NitroFsGuestContextError> {
        let session = &self.session;
        let memory = &mut self.memory;
        session.with_guest_files(|runtime| {
            GuestNitroFsFileBridge::close_file(runtime, memory, file_address)
        })??;
        Ok(())
    }

    /// Retorna o comprimento relativo do arquivo no wire FSFile.
    pub fn get_length(&self, file_address: GuestAddress) -> Result<u32, NitroFsGuestContextError> {
        Ok(GuestNitroFsFileBridge::get_length(
            &self.memory,
            file_address,
        )?)
    }

    /// Retorna a posição relativa do cursor no wire FSFile.
    pub fn get_position(
        &self,
        file_address: GuestAddress,
    ) -> Result<u32, NitroFsGuestContextError> {
        Ok(GuestNitroFsFileBridge::get_position(
            &self.memory,
            file_address,
        )?)
    }

    /// Acessa o mapa guest para leitura e diagnóstico.
    #[must_use]
    pub fn memory(&self) -> &GuestMemoryMap<'guest> {
        &self.memory
    }

    /// Acessa o mapa guest para registrar novas regiões.
    pub fn memory_mut(&mut self) -> &mut GuestMemoryMap<'guest> {
        &mut self.memory
    }

    /// Monta uma raiz de mod para novas aberturas nesta sessão.
    ///
    /// Arquivos já abertos mantêm o conteúdo que receberam no momento da abertura.
    /// O archive ROM precisa estar registrado antes de alterar as raízes do VFS.
    pub fn add_mod_root(&self, root: impl AsRef<Path>) -> Result<(), NitroFsGuestContextError> {
        self.session
            .with_files(|files| files.add_mod_root(root))?
            .map_err(NitroFsArchiveSessionError::from)?;
        Ok(())
    }

    /// Desmonta uma raiz de mod e informa se ela estava montada.
    pub fn remove_mod_root(
        &self,
        root: impl AsRef<Path>,
    ) -> Result<bool, NitroFsGuestContextError> {
        let removed = self
            .session
            .with_files(|files| files.remove_mod_root(root))?
            .map_err(NitroFsArchiveSessionError::from)?;
        Ok(removed)
    }

    /// Desmonta todas as raízes de mod; handles já abertos continuam válidos.
    pub fn clear_mod_roots(&self) -> Result<usize, NitroFsGuestContextError> {
        Ok(self.session.with_files(|files| files.clear_mod_roots())?)
    }

    /// Substitui a raiz de dados extraídos aplicada às próximas aberturas.
    pub fn set_data_root(&self, root: Option<&Path>) -> Result<(), NitroFsGuestContextError> {
        self.session
            .with_files(|files| files.set_data_root(root))?
            .map_err(NitroFsArchiveSessionError::from)?;
        Ok(())
    }

    /// Quantidade de raízes de mod montadas na sessão.
    pub fn mod_count(&self) -> Result<usize, NitroFsGuestContextError> {
        Ok(self.session.with_files(|files| files.mod_count())?)
    }

    /// Consulta o estado da sessão NitroFS mantida pelo contexto.
    #[must_use]
    pub fn session(&self) -> &NitroFsArchiveSession<'reader, R> {
        &self.session
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Cursor;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};

    use arkeon_cartridge::crc16_nintendo_ds;
    use arkeon_pokeplatinum::{FS_ARCHIVE_WIRE_SIZE, FS_FILE_WIRE_SIZE, FS_SEEK_SET};

    use crate::data_vfs::DataVfs;
    use crate::guest_memory::{GuestAddress, GuestMemoryMap};
    use crate::nitro_fs_archive_registry::{FsArchiveTokenRegistry, GuestArchiveToken};
    use crate::nitro_fs_archive_session::NitroFsArchiveSession;

    use super::NitroFsGuestContext;

    static NEXT_TEST_ROOT_ID: AtomicU64 = AtomicU64::new(1);

    struct TestRoot(PathBuf);

    impl TestRoot {
        fn new(label: &str) -> Self {
            let id = NEXT_TEST_ROOT_ID.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "arkeon-guest-context-{label}-{}-{id}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("criar raiz temporária de teste");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }

        fn write(&self, relative: &str, bytes: &[u8]) {
            let path = self.0.join(relative);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).expect("criar diretório temporário");
            }
            fs::write(path, bytes).expect("escrever arquivo de teste");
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

    #[test]
    fn context_mod_mounts_affect_new_guest_opens_without_changing_open_files() {
        let first_mod = TestRoot::new("first");
        first_mod.write("a.b", b"FIRST");
        let second_mod = TestRoot::new("second");
        second_mod.write("a.b", b"SECOND");

        let mut vfs = DataVfs::empty();
        vfs.add_mod_root(first_mod.path())
            .expect("montar primeiro mod");

        let mut reader = Cursor::new(synthetic_rom());
        let session = NitroFsArchiveSession::new_with_vfs(
            &mut reader,
            Arc::new(FsArchiveTokenRegistry::new()),
            vfs,
        )
        .expect("criar sessão com VFS");

        let archive_address = GuestAddress::new(0x0200_0000);
        let first_file_address = GuestAddress::new(0x0200_0100);
        let second_file_address = GuestAddress::new(0x0200_0180);
        let path_address = GuestAddress::new(0x0200_0300);
        let buffer_address = GuestAddress::new(0x0200_0400);

        let mut archive_backing = [0_u8; FS_ARCHIVE_WIRE_SIZE];
        let mut first_file_backing = [0_u8; FS_FILE_WIRE_SIZE];
        let mut second_file_backing = [0_u8; FS_FILE_WIRE_SIZE];
        let mut path_backing = *b"ROM:/A.B\0";
        let mut buffer_backing = [0_u8; 8];

        let mut memory = GuestMemoryMap::new();
        memory
            .map_region(archive_address, &mut archive_backing)
            .unwrap();
        memory
            .map_region(first_file_address, &mut first_file_backing)
            .unwrap();
        memory
            .map_region(second_file_address, &mut second_file_backing)
            .unwrap();
        memory.map_region(path_address, &mut path_backing).unwrap();
        memory
            .map_region(buffer_address, &mut buffer_backing)
            .unwrap();

        let token = GuestArchiveToken::new(archive_address.get()).unwrap();
        let mut context = NitroFsGuestContext::new(session, memory);
        context.init(1).expect("FS_Init");
        context
            .register_main_rom(token)
            .expect("registrar archive rom");

        assert_eq!(context.mod_count().expect("contar mods"), 1);
        context
            .init_file(first_file_address)
            .expect("inicializar primeiro FSFile");
        assert!(
            context
                .open_file_path(first_file_address, path_address)
                .expect("abrir arquivo do primeiro mod")
        );
        assert_eq!(
            context
                .get_length(first_file_address)
                .expect("comprimento do primeiro mod"),
            5
        );

        context
            .add_mod_root(second_mod.path())
            .expect("montar segundo mod");
        assert_eq!(context.mod_count().expect("contar mods"), 2);
        context
            .init_file(second_file_address)
            .expect("inicializar segundo FSFile");
        assert!(
            context
                .open_file_path(second_file_address, path_address)
                .expect("abrir arquivo do segundo mod")
        );

        assert_eq!(
            context
                .read_file(first_file_address, buffer_address, 8)
                .expect("ler handle aberto antes da alteração"),
            5
        );
        let mut observed = [0_u8; 8];
        context
            .memory()
            .read(buffer_address, &mut observed)
            .expect("ler buffer guest");
        assert_eq!(&observed[..5], b"FIRST");

        assert_eq!(
            context
                .read_file(second_file_address, buffer_address, 8)
                .expect("ler handle aberto depois da alteração"),
            6
        );
        context
            .memory()
            .read(buffer_address, &mut observed)
            .expect("ler buffer guest atualizado");
        assert_eq!(&observed[..6], b"SECOND");

        context
            .close_file(first_file_address)
            .expect("fechar primeiro FSFile");
        context
            .close_file(second_file_address)
            .expect("fechar segundo FSFile");

        assert!(
            context
                .remove_mod_root(second_mod.path())
                .expect("desmontar segundo mod")
        );
        assert_eq!(context.mod_count().expect("contar mods restantes"), 1);

        assert!(
            context
                .open_file_direct(first_file_address, token, 0x200, 0x204, 0)
                .expect("abrir extensão FAT completa com FS_OpenFileDirect")
        );
        assert_eq!(
            context
                .get_length(first_file_address)
                .expect("comprimento da abertura direta"),
            5
        );
        assert_eq!(
            context
                .read_file(first_file_address, buffer_address, 8)
                .expect("ler override via abertura direta"),
            5
        );
        context
            .memory()
            .read(buffer_address, &mut observed)
            .expect("ler conteúdo do override direto");
        assert_eq!(&observed[..5], b"FIRST");
        context
            .close_file(first_file_address)
            .expect("fechar abertura direta");

        assert_eq!(context.clear_mod_roots().expect("limpar raízes de mods"), 1);
        assert_eq!(context.mod_count().expect("confirmar VFS limpo"), 0);
        assert!(
            context
                .open_file_path(second_file_address, path_address)
                .expect("reabrir arquivo original")
        );
        assert_eq!(
            context
                .read_file(second_file_address, buffer_address, 8)
                .expect("ler conteúdo do cartucho"),
            4
        );
        context
            .memory()
            .read(buffer_address, &mut observed)
            .expect("ler conteúdo original");
        assert_eq!(&observed[..4], b"DATA");
        context
            .close_file(second_file_address)
            .expect("fechar arquivo original");

        context
            .unregister_main_rom()
            .expect("desregistrar archive ROM");
    }

    #[test]
    fn context_runs_archive_and_fsfile_lifecycle_through_one_session() {
        let mut reader = Cursor::new(synthetic_rom());
        let session =
            NitroFsArchiveSession::new(&mut reader, Arc::new(FsArchiveTokenRegistry::new()))
                .expect("criar sessão NitroFS");

        let archive_address = GuestAddress::new(0x0200_0000);
        let file_address = GuestAddress::new(0x0200_0100);
        let file_id_address = GuestAddress::new(0x0200_0200);
        let path_address = GuestAddress::new(0x0200_0300);
        let buffer_address = GuestAddress::new(0x0200_0400);

        let mut archive_backing = [0_u8; FS_ARCHIVE_WIRE_SIZE];
        let mut file_backing = [0_u8; FS_FILE_WIRE_SIZE];
        let mut file_id_backing = [0_u8; 8];
        let mut path_backing = *b"ROM:/A.B\0";
        let mut buffer_backing = [0_u8; 8];

        let mut memory = GuestMemoryMap::new();
        memory
            .map_region(archive_address, &mut archive_backing)
            .unwrap();
        memory.map_region(file_address, &mut file_backing).unwrap();
        memory
            .map_region(file_id_address, &mut file_id_backing)
            .unwrap();
        memory.map_region(path_address, &mut path_backing).unwrap();
        memory
            .map_region(buffer_address, &mut buffer_backing)
            .unwrap();

        let token = GuestArchiveToken::new(archive_address.get()).unwrap();
        let mut context = NitroFsGuestContext::new(session, memory);

        context.init(1).expect("FS_Init");
        assert!(context.is_initialized());
        context
            .register_main_rom(token)
            .expect("registrar archive rom");
        let layout = context.configure_main_rom().expect("configurar FSArchive");
        assert_eq!(layout.fat_image_offset, 0x194);
        assert_eq!(layout.fnt_image_offset, 0x180);

        context.init_file(file_address).expect("FS_InitFile");
        assert!(
            context
                .convert_path_to_file_id(file_id_address, path_address)
                .expect("converter caminho")
        );
        assert!(
            context
                .open_file_fast(file_address, file_id_address)
                .unwrap()
        );
        assert_eq!(context.get_length(file_address).unwrap(), 4);
        assert_eq!(
            context.read_file(file_address, buffer_address, 8).unwrap(),
            4
        );

        let mut bytes = [0_u8; 4];
        context.memory().read(buffer_address, &mut bytes).unwrap();
        assert_eq!(&bytes, b"DATA");
        assert_eq!(context.get_position(file_address).unwrap(), 4);

        assert_eq!(context.seek_file(file_address, 0, FS_SEEK_SET).unwrap(), 0);
        assert_eq!(
            context.read_file(file_address, buffer_address, 4).unwrap(),
            4
        );
        context.close_file(file_address).expect("fechar FSFile");

        assert!(
            context
                .open_file_direct(file_address, token, 0x201, 0x204, u32::MAX)
                .expect("abrir janela guest por FS_OpenFileDirect")
        );
        assert_eq!(context.get_length(file_address).unwrap(), 3);
        assert_eq!(context.get_position(file_address).unwrap(), 0);
        assert_eq!(
            context.read_file(file_address, buffer_address, 3).unwrap(),
            3
        );
        let mut direct_bytes = [0_u8; 3];
        context
            .memory()
            .read(buffer_address, &mut direct_bytes)
            .unwrap();
        assert_eq!(&direct_bytes, b"ATA");
        context
            .close_file(file_address)
            .expect("fechar janela direta");

        assert!(
            !context
                .open_file_direct(
                    file_address,
                    GuestArchiveToken::new(0x0200_1004).unwrap(),
                    0x200,
                    0x204,
                    0
                )
                .expect("archive diferente deve resultar false")
        );
        context.unregister_main_rom().expect("desregistrar archive");
    }
}
