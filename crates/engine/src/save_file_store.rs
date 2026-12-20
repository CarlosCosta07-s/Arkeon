//! Armazenamento de imagens completas de save do jogo.
//!
//! O formato interno (setores, cópias, contadores e checksums) é responsabilidade
//! de arkeon-pokeplatinum. Este módulo cuida somente da fronteira com o arquivo:
//! lê com limite explícito e substitui a imagem inteira por uma gravação atômica.
//! O temporário fica no mesmo diretório do destino para que a troca não atravesse
//! sistemas de arquivos.
//!
//! A troca usa rename em POSIX e MoveFileExW(REPLACE_EXISTING | WRITE_THROUGH)
//! no Windows. Assim, uma interrupção durante a troca deixa a imagem antiga ou a
//! nova, nunca uma mistura escrita por cima do arquivo ativo.

use std::error::Error;
use std::ffi::OsString;
use std::fmt::{self, Display, Formatter};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_FILE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Falhas ao ler ou substituir uma imagem completa de save.
#[derive(Debug)]
pub enum SaveFileStoreError {
    /// O caminho não identifica um arquivo de destino.
    InvalidPath,
    /// O arquivo excedeu o limite escolhido pelo chamador.
    FileTooLarge {
        /// Tamanho observado em bytes.
        actual: u64,
        /// Limite máximo aceito em bytes.
        maximum: usize,
    },
    /// A imagem no destino não corresponde ao snapshot esperado pelo chamador.
    SourceSnapshotMismatch,
    /// Erro do sistema de arquivos.
    Io(io::Error),
}

impl Display for SaveFileStoreError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath => formatter.write_str("o caminho não identifica um arquivo"),
            Self::FileTooLarge { actual, maximum } => write!(
                formatter,
                "imagem de save tem {actual} bytes; o limite é {maximum}"
            ),
            Self::SourceSnapshotMismatch => {
                formatter.write_str("o arquivo de save mudou desde a leitura do snapshot")
            }
            Self::Io(error) => write!(formatter, "falha no arquivo de save: {error}"),
        }
    }
}

impl Error for SaveFileStoreError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::InvalidPath | Self::FileTooLarge { .. } | Self::SourceSnapshotMismatch => None,
        }
    }
}

impl From<io::Error> for SaveFileStoreError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// Armazenamento de uma imagem de save escolhida pelo host ou pelo perfil.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveFileStore {
    path: PathBuf,
}

impl SaveFileStore {
    /// Cria um armazenamento para o caminho privado escolhido pelo host.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Caminho da imagem de save.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Lê a imagem inteira, recusando arquivos maiores que maximum_bytes.
    ///
    /// Retorna Ok(None) quando o arquivo ainda não existe. O limite é
    /// obrigatório para que o chamador escolha um teto coerente com o formato
    /// e não aloque memória sem limite ao abrir um arquivo externo.
    pub fn read(&self, maximum_bytes: usize) -> Result<Option<Vec<u8>>, SaveFileStoreError> {
        let file = match File::open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };

        let maximum_u64 = u64::try_from(maximum_bytes).unwrap_or(u64::MAX);
        let initial_size = file.metadata()?.len();
        if initial_size > maximum_u64 {
            return Err(SaveFileStoreError::FileTooLarge {
                actual: initial_size,
                maximum: maximum_bytes,
            });
        }

        let capacity = usize::try_from(initial_size).unwrap_or(maximum_bytes);
        let read_limit = maximum_u64.saturating_add(1);
        let mut bytes = Vec::with_capacity(capacity);
        file.take(read_limit).read_to_end(&mut bytes)?;

        // O arquivo pode ter crescido depois da leitura do metadata.
        if bytes.len() > maximum_bytes {
            return Err(SaveFileStoreError::FileTooLarge {
                actual: u64::try_from(bytes.len()).unwrap_or(u64::MAX),
                maximum: maximum_bytes,
            });
        }

        Ok(Some(bytes))
    }

    /// Substitui a imagem inteira sem sobrescrever o arquivo ativo em partes.
    ///
    /// Primeiro grava um temporário exclusivo no mesmo diretório e sincroniza
    /// seus bytes. Somente depois troca o nome do temporário pelo destino.
    /// Qualquer falha anterior à troca mantém o arquivo anterior intacto e
    /// remove o temporário. Não cria backup paralelo: as cópias e os footers
    /// redundantes de Pokémon Platinum pertencem ao formato interno do save.
    pub fn write_atomic(&self, image: &[u8]) -> Result<(), SaveFileStoreError> {
        let _lock = self.acquire_exclusive_lock()?;
        self.write_atomic_unlocked(image)
    }

    /// Substitui a imagem somente quando o arquivo ainda corresponde ao snapshot.
    ///
    /// O bloqueio é adquirido antes da comparação e permanece ativo até o fim
    /// da troca atômica. Duas sessões Arkeon abertas sobre a mesma versão não
    /// conseguem confirmar ambas a gravação: a primeira substitui o arquivo;
    /// a segunda observa a divergência e recebe SourceSnapshotMismatch.
    pub fn write_atomic_if_unchanged(
        &self,
        expected_snapshot: &[u8],
        image: &[u8],
    ) -> Result<(), SaveFileStoreError> {
        let _lock = self.acquire_exclusive_lock()?;
        if !self.matches_snapshot(expected_snapshot)? {
            return Err(SaveFileStoreError::SourceSnapshotMismatch);
        }
        self.write_atomic_unlocked(image)
    }

    /// Cria uma imagem somente quando o caminho ainda não existe.
    ///
    /// O mesmo lock de arquivo usado pelas substituições condicionais é mantido
    /// durante a verificação de ausência e a troca atômica. Um arquivo ou link
    /// simbólico existente nunca é sobrescrito por esta operação.
    pub fn write_atomic_if_absent(&self, image: &[u8]) -> Result<(), SaveFileStoreError> {
        let _lock = self.acquire_exclusive_lock()?;
        match fs::symlink_metadata(&self.path) {
            Ok(_) => Err(SaveFileStoreError::SourceSnapshotMismatch),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                self.write_atomic_unlocked(image)
            }
            Err(error) => Err(error.into()),
        }
    }

    fn acquire_exclusive_lock(&self) -> Result<File, SaveFileStoreError> {
        validate_file_path(&self.path)?;
        let parent = parent_directory(&self.path);
        fs::create_dir_all(parent)?;

        let target_name = self
            .path
            .file_name()
            .ok_or(SaveFileStoreError::InvalidPath)?;
        let mut lock_name = OsString::from(".");
        lock_name.push(target_name);
        lock_name.push(".arkeon-lock");
        let lock_path = parent.join(lock_name);

        // O arquivo de lock permanece no diretório. Removê-lo ao liberar o
        // lock permitiria que um processo aguardasse no inode antigo enquanto
        // outro criasse e bloqueasse um inode novo para o mesmo caminho.
        let lock_file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(lock_path)?;
        lock_file.lock()?;
        Ok(lock_file)
    }

    fn matches_snapshot(&self, expected_snapshot: &[u8]) -> Result<bool, SaveFileStoreError> {
        let file = match File::open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error.into()),
        };

        let expected_size = u64::try_from(expected_snapshot.len()).unwrap_or(u64::MAX);
        if file.metadata()?.len() != expected_size {
            return Ok(false);
        }

        // Limita a leitura a um byte além do tamanho esperado para detectar
        // também crescimento ocorrido depois da consulta ao metadata.
        let mut current = Vec::with_capacity(expected_snapshot.len());
        file.take(expected_size.saturating_add(1))
            .read_to_end(&mut current)?;
        Ok(current == expected_snapshot)
    }

    fn write_atomic_unlocked(&self, image: &[u8]) -> Result<(), SaveFileStoreError> {
        validate_file_path(&self.path)?;
        let parent = parent_directory(&self.path);
        fs::create_dir_all(parent)?;

        let temporary = write_synced_temporary(&self.path, image)?;
        replace_file(temporary.path(), &self.path)?;
        // Depois de rename/MoveFileExW, o caminho temporário já não existe.
        drop(temporary);
        Ok(())
    }
}

fn validate_file_path(path: &Path) -> Result<(), SaveFileStoreError> {
    match path.file_name() {
        Some(name) if !name.is_empty() => Ok(()),
        _ => Err(SaveFileStoreError::InvalidPath),
    }
}

fn parent_directory(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

struct TemporaryFile {
    path: PathBuf,
}

impl TemporaryFile {
    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn write_synced_temporary(target: &Path, image: &[u8]) -> io::Result<TemporaryFile> {
    let parent = parent_directory(target);
    let target_name = target.file_name().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "caminho de destino inválido")
    })?;

    // create_new impede que dois escritores reutilizem o mesmo temporário.
    for _ in 0..128 {
        let sequence = TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let mut temporary_name = OsString::from(".");
        temporary_name.push(target_name);
        temporary_name.push(format!(".arkeon-tmp-{}-{sequence}", std::process::id()));
        let temporary_path = parent.join(temporary_name);

        let mut file = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary_path)
        {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };

        let temporary = TemporaryFile {
            path: temporary_path,
        };
        let write_result = file.write_all(image).and_then(|()| file.sync_all());
        drop(file);
        if let Err(error) = write_result {
            drop(temporary);
            return Err(error);
        }
        return Ok(temporary);
    }

    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "não foi possível reservar um nome temporário exclusivo",
    ))
}

#[cfg(unix)]
fn replace_file(from: &Path, to: &Path) -> io::Result<()> {
    // O temporário é irmão do destino: rename permanece no mesmo filesystem.
    fs::rename(from, to)
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn replace_file(from: &Path, to: &Path) -> io::Result<()> {
    use std::iter::once;
    use std::os::windows::ffi::OsStrExt;

    const MOVEFILE_REPLACE_EXISTING: u32 = 0x0000_0001;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x0000_0008;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(
            existing_file_name: *const u16,
            new_file_name: *const u16,
            flags: u32,
        ) -> i32;
    }

    let from_wide: Vec<u16> = from.as_os_str().encode_wide().chain(once(0)).collect();
    let to_wide: Vec<u16> = to.as_os_str().encode_wide().chain(once(0)).collect();
    if from_wide[..from_wide.len() - 1].contains(&0) || to_wide[..to_wide.len() - 1].contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "caminho Windows contém NUL",
        ));
    }

    // SAFETY: ambos os caminhos são strings UTF-16 terminadas em NUL e vivem
    // durante a chamada síncrona. Os flags solicitam substituição e write-through.
    let succeeded = unsafe {
        MoveFileExW(
            from_wide.as_ptr(),
            to_wide.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if succeeded == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(any(unix, windows)))]
fn replace_file(_from: &Path, _to: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "substituição atômica não implementada nesta plataforma",
    ))
}

#[cfg(test)]
mod tests {
    use super::{SaveFileStore, SaveFileStoreError};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_SEQUENCE: AtomicU64 = AtomicU64::new(0);

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let sequence = TEST_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "arkeon-save-store-test-{}-{sequence}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("criar diretório temporário de teste");
            Self(path)
        }

        fn path(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn reads_missing_empty_and_bounded_images() {
        let directory = TestDirectory::new();
        let path = directory.path().join("platinum.sav");
        let store = SaveFileStore::new(&path);

        assert_eq!(store.read(16).expect("arquivo ausente"), None);
        store.write_atomic(&[]).expect("gravar imagem vazia");
        assert_eq!(store.read(0).expect("ler imagem vazia"), Some(Vec::new()));

        store
            .write_atomic(b"12345")
            .expect("gravar fixture sintética");
        assert_eq!(
            store.read(5).expect("ler dentro do limite"),
            Some(b"12345".to_vec())
        );
        assert!(matches!(
            store.read(4),
            Err(SaveFileStoreError::FileTooLarge {
                actual: 5,
                maximum: 4
            })
        ));
    }

    #[test]
    fn atomically_replaces_an_existing_complete_image() {
        let directory = TestDirectory::new();
        let path = directory.path().join("platinum.sav");
        let store = SaveFileStore::new(&path);

        store
            .write_atomic(b"old-complete-image")
            .expect("primeira gravação");
        store
            .write_atomic(b"new-complete-image")
            .expect("substituir imagem");

        assert_eq!(
            store.read(64).expect("ler imagem substituída"),
            Some(b"new-complete-image".to_vec())
        );
        let entries: Vec<_> = fs::read_dir(directory.path())
            .expect("listar diretório")
            .map(|entry| entry.expect("entrada do diretório").file_name())
            .collect();
        assert!(entries.contains(&std::ffi::OsString::from(".platinum.sav.arkeon-lock")));
        assert_eq!(
            entries
                .iter()
                .filter(|name| name.to_string_lossy().contains(".arkeon-tmp-"))
                .count(),
            0,
            "nenhum temporário deve permanecer"
        );
    }

    #[test]
    fn failed_replace_preserves_existing_target_and_cleans_temporary() {
        let directory = TestDirectory::new();
        let target = directory.path().join("platinum.sav");
        fs::create_dir(&target).expect("criar diretório com o nome do destino");
        fs::write(target.join("sentinel"), b"keep").expect("criar sentinela");
        let store = SaveFileStore::new(&target);

        assert!(store.write_atomic(b"new-image").is_err());
        assert_eq!(
            fs::read(target.join("sentinel")).expect("sentinela preservada"),
            b"keep"
        );
        let entries: Vec<_> = fs::read_dir(directory.path())
            .expect("listar diretório pai")
            .map(|entry| entry.expect("entrada do diretório").file_name())
            .collect();
        assert!(entries.contains(&std::ffi::OsString::from(".platinum.sav.arkeon-lock")));
        assert_eq!(
            entries
                .iter()
                .filter(|name| name.to_string_lossy().contains(".arkeon-tmp-"))
                .count(),
            0,
            "temporário precisa ser removido após falha"
        );
    }

    #[test]
    fn conditional_create_never_overwrites_an_existing_image() {
        let directory = TestDirectory::new();
        let path = directory.path().join("platinum.sav");
        let store = SaveFileStore::new(&path);

        store
            .write_atomic_if_absent(b"first-image")
            .expect("criar somente quando ausente");
        assert!(matches!(
            store.write_atomic_if_absent(b"second-image"),
            Err(SaveFileStoreError::SourceSnapshotMismatch)
        ));
        assert_eq!(
            store.read(64).expect("ler imagem preservada"),
            Some(b"first-image".to_vec())
        );
    }

    #[test]
    fn conditional_replace_rejects_a_stale_snapshot() {
        let directory = TestDirectory::new();
        let path = directory.path().join("platinum.sav");
        let store = SaveFileStore::new(&path);
        let original = b"original-save-image";
        store.write_atomic(original).expect("gravar imagem inicial");

        store
            .write_atomic(b"updated-by-another-session")
            .expect("simular outra sessão");

        assert!(matches!(
            store.write_atomic_if_unchanged(original, b"stale-replacement"),
            Err(SaveFileStoreError::SourceSnapshotMismatch)
        ));
        assert_eq!(
            store.read(128).expect("ler imagem preservada"),
            Some(b"updated-by-another-session".to_vec())
        );
    }

    #[test]
    fn concurrent_conditional_writers_cannot_both_commit_the_same_snapshot() {
        use std::sync::{Arc, Barrier};
        use std::thread;

        let directory = TestDirectory::new();
        let path = directory.path().join("platinum.sav");
        SaveFileStore::new(&path)
            .write_atomic(b"shared-snapshot")
            .expect("gravar snapshot inicial");

        let barrier = Arc::new(Barrier::new(3));
        let first_path = path.clone();
        let first_barrier = Arc::clone(&barrier);
        let first = thread::spawn(move || {
            first_barrier.wait();
            SaveFileStore::new(first_path)
                .write_atomic_if_unchanged(b"shared-snapshot", b"writer-one")
        });

        let second_path = path.clone();
        let second_barrier = Arc::clone(&barrier);
        let second = thread::spawn(move || {
            second_barrier.wait();
            SaveFileStore::new(second_path)
                .write_atomic_if_unchanged(b"shared-snapshot", b"writer-two")
        });

        barrier.wait();
        let first_result = first.join().expect("primeiro escritor terminou");
        let second_result = second.join().expect("segundo escritor terminou");

        assert_ne!(
            first_result.is_ok(),
            second_result.is_ok(),
            "exatamente um escritor pode confirmar o mesmo snapshot"
        );
        let losing_result = if first_result.is_err() {
            first_result
        } else {
            second_result
        };
        assert!(matches!(
            losing_result,
            Err(SaveFileStoreError::SourceSnapshotMismatch)
        ));

        let final_image = SaveFileStore::new(&path)
            .read(64)
            .expect("ler imagem final")
            .expect("imagem final presente");
        assert!(
            final_image == b"writer-one" || final_image == b"writer-two",
            "o arquivo deve conter integralmente o vencedor"
        );
    }

    #[test]
    fn rejects_a_path_without_a_file_name() {
        let store = SaveFileStore::new(PathBuf::from("/"));
        assert!(matches!(
            store.write_atomic(b"image"),
            Err(SaveFileStoreError::InvalidPath)
        ));
    }
}
