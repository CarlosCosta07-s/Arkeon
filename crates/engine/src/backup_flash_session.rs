//! Sessão que conecta o dispositivo Nitro backup flash a um arquivo .sav.
//!
//! O chip é carregado integralmente ao abrir e só é persistido por substituição
//! atômica depois que uma operação CARD host já foi concluída e verificada.
//! Esta camada ainda não executa callbacks assíncronos nem exporta símbolos C CARD_*.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::path::{Path, PathBuf};

use arkeon_ds_services::{
    BackupFlashDevice, BackupFlashError, BackupFlashType,
};

use crate::save_file_store::{SaveFileStore, SaveFileStoreError};

/// Erros ao abrir, operar ou persistir a sessão de backup flash.
#[derive(Debug)]
pub enum BackupFlashFileSessionError {
    /// Erro ao acessar o arquivo .sav.
    Storage(SaveFileStoreError),
    /// Erro ao identificar ou acessar o chip backup flash.
    Device(BackupFlashError),
}

impl Display for BackupFlashFileSessionError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Storage(error) => Display::fmt(error, formatter),
            Self::Device(error) => Display::fmt(error, formatter),
        }
    }
}

impl Error for BackupFlashFileSessionError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Storage(error) => Some(error),
            Self::Device(error) => Some(error),
        }
    }
}

impl From<SaveFileStoreError> for BackupFlashFileSessionError {
    fn from(error: SaveFileStoreError) -> Self {
        Self::Storage(error)
    }
}

impl From<BackupFlashError> for BackupFlashFileSessionError {
    fn from(error: BackupFlashError) -> Self {
        Self::Device(error)
    }
}

/// Uma imagem de backup flash aberta sobre um arquivo privado do usuário.
///
/// Arquivo ausente produz um chip apagado apenas em memória; ele só é criado
/// quando persist é chamado. Arquivos existentes precisam ter exatamente a
/// capacidade física selecionada. Escritas concorrentes usam snapshot CAS para
/// impedir que uma sessão antiga sobrescreva alterações mais recentes.
#[derive(Debug)]
pub struct BackupFlashFileSession {
    store: SaveFileStore,
    device: BackupFlashDevice,
    expected_snapshot: Option<Vec<u8>>,
}

impl BackupFlashFileSession {
    /// Abre um backup existente ou prepara um chip apagado sem criar arquivo.
    pub fn open(
        path: impl Into<PathBuf>,
        flash_type: BackupFlashType,
    ) -> Result<Self, BackupFlashFileSessionError> {
        let store = SaveFileStore::new(path);
        let image = store.read(flash_type.capacity_bytes())?;
        let (device, expected_snapshot) = match image {
            Some(image) => {
                let device = BackupFlashDevice::from_image(flash_type, image.clone())?;
                (device, Some(image))
            }
            None => (BackupFlashDevice::new_erased(flash_type), None),
        };

        Ok(Self {
            store,
            device,
            expected_snapshot,
        })
    }

    /// Caminho do arquivo .sav associado à sessão.
    #[must_use]
    pub fn path(&self) -> &Path {
        self.store.path()
    }

    /// Tipo físico do dispositivo backup flash.
    #[must_use]
    pub const fn flash_type(&self) -> BackupFlashType {
        self.device.flash_type()
    }

    /// Capacidade física do dispositivo, em bytes.
    #[must_use]
    pub const fn capacity_bytes(&self) -> usize {
        self.device.capacity_bytes()
    }

    /// Informa se a sessão foi aberta a partir de um arquivo existente.
    #[must_use]
    pub fn has_persisted_image(&self) -> bool {
        self.expected_snapshot.is_some()
    }

    /// Obtém o lock lógico do chip para o identificador CARD/Nitro informado.
    pub fn lock(&self, owner_id: u32) -> Result<(), BackupFlashFileSessionError> {
        self.device.lock(owner_id)?;
        Ok(())
    }

    /// Libera o chip somente para o proprietário atual.
    pub fn unlock(&self, owner_id: u32) -> Result<(), BackupFlashFileSessionError> {
        self.device.unlock(owner_id)?;
        Ok(())
    }

    /// Implementa a semântica de identificação por tipo do NitroSDK.
    pub fn identify(
        &self,
        owner_id: u32,
        requested_type: BackupFlashType,
    ) -> Result<bool, BackupFlashFileSessionError> {
        Ok(self.device.identify(owner_id, requested_type)?)
    }

    /// Lê uma região do chip sob o lock do proprietário.
    pub fn read_into(
        &self,
        owner_id: u32,
        address: u32,
        destination: &mut [u8],
    ) -> Result<(), BackupFlashFileSessionError> {
        self.device.read_into(owner_id, address, destination)?;
        Ok(())
    }

    /// Grava e verifica uma região do chip em memória.
    ///
    /// A persistência no arquivo .sav é separada e explícita por persist.
    pub fn write_and_verify(
        &self,
        owner_id: u32,
        address: u32,
        source: &[u8],
    ) -> Result<(), BackupFlashFileSessionError> {
        self.device.write_and_verify(owner_id, address, source)?;
        Ok(())
    }

    /// Persiste a imagem integral somente se o snapshot de origem não mudou.
    ///
    /// Para um arquivo inexistente, usa criação condicional. Para um arquivo
    /// existente, usa substituição condicionada ao snapshot original. O snapshot
    /// interno só é atualizado depois de a gravação atômica ter sucesso.
    pub fn persist(
        &mut self,
        owner_id: u32,
    ) -> Result<(), BackupFlashFileSessionError> {
        let image = self.device.image_snapshot(owner_id)?;
        match self.expected_snapshot.as_deref() {
            Some(expected) => self.store.write_atomic_if_unchanged(expected, &image)?,
            None => self.store.write_atomic_if_absent(&image)?,
        }
        self.expected_snapshot = Some(image);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{BackupFlashFileSession, BackupFlashFileSessionError};
    use arkeon_ds_services::{
        BACKUP_FLASH_2MBIT_BYTES, BackupFlashType,
    };
    use crate::save_file_store::{SaveFileStore, SaveFileStoreError};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "arkeon-backup-flash-session-{}-{sequence}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("criar diretório temporário");
            Self(path)
        }

        fn save_path(&self) -> PathBuf {
            self.0.join("pokemon-platinum.sav")
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn creates_a_new_erased_flash_only_when_first_persisted() {
        let directory = TestDirectory::new();
        let path = directory.save_path();
        let mut session =
            BackupFlashFileSession::open(&path, BackupFlashType::Flash2Mbit)
                .expect("abrir flash inexistente");

        assert!(!session.has_persisted_image());
        assert!(!path.exists());
        assert_eq!(session.capacity_bytes(), BACKUP_FLASH_2MBIT_BYTES);

        session.lock(11).expect("bloquear flash");
        assert!(session
            .identify(11, BackupFlashType::Flash2Mbit)
            .expect("identificar 2 Mbit"));
        session
            .write_and_verify(11, 0x120, b"PLATINUM")
            .expect("gravar dados de teste");
        session.persist(11).expect("persistir imagem completa");
        session.unlock(11).expect("liberar flash");

        assert!(session.has_persisted_image());
        let image = SaveFileStore::new(&path)
            .read(BACKUP_FLASH_2MBIT_BYTES)
            .expect("ler arquivo .sav")
            .expect("arquivo foi criado");
        assert_eq!(image.len(), BACKUP_FLASH_2MBIT_BYTES);
        assert_eq!(&image[0x120..0x128], b"PLATINUM");
        assert!(image[..0x120].iter().all(|byte| *byte == 0xFF));
    }

    #[test]
    fn reopens_a_persisted_flash_image_and_reads_the_same_bytes() {
        let directory = TestDirectory::new();
        let path = directory.save_path();
        let mut first =
            BackupFlashFileSession::open(&path, BackupFlashType::Flash2Mbit)
                .expect("abrir chip novo");
        first.lock(1).expect("bloquear primeira sessão");
        first
            .write_and_verify(1, 0x200, b"SAVE-DATA")
            .expect("gravar conteúdo");
        first.persist(1).expect("persistir conteúdo");
        first.unlock(1).expect("desbloquear primeira sessão");

        let second =
            BackupFlashFileSession::open(&path, BackupFlashType::Flash2Mbit)
                .expect("reabrir chip persistido");
        assert!(second.has_persisted_image());
        second.lock(2).expect("bloquear segunda sessão");
        let mut readback = [0; 9];
        second
            .read_into(2, 0x200, &mut readback)
            .expect("ler bytes restaurados");
        assert_eq!(&readback, b"SAVE-DATA");
        second.unlock(2).expect("desbloquear segunda sessão");
    }

    #[test]
    fn stale_sessions_cannot_overwrite_a_newer_save_image() {
        let directory = TestDirectory::new();
        let path = directory.save_path();
        let mut first =
            BackupFlashFileSession::open(&path, BackupFlashType::Flash2Mbit)
                .expect("abrir primeira sessão");
        let mut stale =
            BackupFlashFileSession::open(&path, BackupFlashType::Flash2Mbit)
                .expect("abrir sessão concorrente");

        first.lock(1).expect("bloquear primeira");
        stale.lock(2).expect("bloquear segunda");
        first
            .write_and_verify(1, 0x40, b"NEW-VERSION")
            .expect("escrever versão mais recente");
        first.persist(1).expect("confirmar versão mais recente");
        stale
            .write_and_verify(2, 0x40, b"STALE-VALUE")
            .expect("alterar cópia antiga em memória");

        assert!(matches!(
            stale.persist(2),
            Err(BackupFlashFileSessionError::Storage(
                SaveFileStoreError::SourceSnapshotMismatch
            ))
        ));
        first.unlock(1).expect("liberar primeira");
        stale.unlock(2).expect("liberar segunda");

        let persisted = SaveFileStore::new(&path)
            .read(BACKUP_FLASH_2MBIT_BYTES)
            .expect("ler imagem final")
            .expect("imagem final existente");
        assert_eq!(&persisted[0x40..0x4B], b"NEW-VERSION");
    }

    #[test]
    fn concurrent_initial_sessions_cannot_both_create_the_same_save_file() {
        let directory = TestDirectory::new();
        let path = directory.save_path();
        let mut first =
            BackupFlashFileSession::open(&path, BackupFlashType::Flash2Mbit)
                .expect("abrir sessão inicial A");
        let mut second =
            BackupFlashFileSession::open(&path, BackupFlashType::Flash2Mbit)
                .expect("abrir sessão inicial B");

        first.lock(1).expect("bloquear A");
        second.lock(2).expect("bloquear B");
        first
            .write_and_verify(1, 0, b"A")
            .expect("alterar A em memória");
        second
            .write_and_verify(2, 0, b"B")
            .expect("alterar B em memória");
        first.persist(1).expect("A cria o save");
        assert!(matches!(
            second.persist(2),
            Err(BackupFlashFileSessionError::Storage(
                SaveFileStoreError::SourceSnapshotMismatch
            ))
        ));
        first.unlock(1).expect("desbloquear A");
        second.unlock(2).expect("desbloquear B");

        let persisted = SaveFileStore::new(&path)
            .read(BACKUP_FLASH_2MBIT_BYTES)
            .expect("ler arquivo criado")
            .expect("arquivo deve existir");
        assert_eq!(persisted[0], b'A');
    }

    #[test]
    fn rejects_an_existing_file_with_the_wrong_physical_capacity() {
        let directory = TestDirectory::new();
        let path = directory.save_path();
        fs::write(&path, [0xA5; 32]).expect("criar arquivo curto");

        assert!(matches!(
            BackupFlashFileSession::open(&path, BackupFlashType::Flash2Mbit),
            Err(BackupFlashFileSessionError::Device(
                arkeon_ds_services::BackupFlashError::ImageLengthMismatch {
                    actual: 32,
                    expected: BACKUP_FLASH_2MBIT_BYTES
                }
            ))
        ));
        assert_eq!(fs::read(&path).expect("arquivo original intacto"), [0xA5; 32]);
    }
}
