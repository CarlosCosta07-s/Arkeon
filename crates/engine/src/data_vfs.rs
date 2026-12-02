//! Camada VFS de dados locais e mods do Arkeon.
//!
//! A resolução é independente do parser NitroFS: primeiro são consultadas as
//! camadas de mods em ordem de prioridade (a última vence), depois a raiz de
//! dados extraídos. O chamador mantém o NitroFS original como fallback.
//!
//! Cada raiz de mod pode conter um manifesto opcional `arkeon.mod` com
//! `name = "..." ` e `priority = inteiro`. Este formato é próprio do Arkeon.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use arkeon_cartridge::normalize_nitrofs_path;

/// Nome do manifesto próprio de uma raiz de mod.
pub const MOD_MANIFEST_FILE: &str = "arkeon.mod";

#[derive(Debug, Clone)]
struct ModRoot {
    root: PathBuf,
    name: String,
    priority: i32,
    load_order: u64,
}

/// Erros ao montar ou consultar as raízes de dados locais.
#[derive(Debug)]
pub enum DataVfsError {
    /// O caminho NitroFS não é relativo ou contém componentes inválidos.
    InvalidNitroPath(String),
    /// A raiz escolhida não existe ou não é um diretório.
    InvalidRoot(PathBuf),
    /// Um manifesto possui uma linha, chave ou valor inválido.
    InvalidManifest {
        /// Arquivo de manifesto.
        path: PathBuf,
        /// Linha de origem, começando em um.
        line: usize,
        /// Motivo legível da rejeição.
        reason: String,
    },
    /// Um caminho de dados tenta sair da raiz por meio de um link simbólico.
    PathEscapesRoot {
        /// Caminho resolvido fora da raiz permitida.
        path: PathBuf,
    },
    /// Houve falha de acesso ao sistema de arquivos.
    Io(io::Error),
}

impl Display for DataVfsError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidNitroPath(path) => {
                write!(formatter, "caminho NitroFS inválido para VFS: {path}")
            }
            Self::InvalidRoot(path) => {
                write!(formatter, "raiz VFS não é um diretório válido: {}", path.display())
            }
            Self::InvalidManifest { path, line, reason } => write!(
                formatter,
                "manifesto {} inválido na linha {line}: {reason}",
                path.display()
            ),
            Self::PathEscapesRoot { path } => write!(
                formatter,
                "caminho VFS resolve fora da raiz autorizada: {}",
                path.display()
            ),
            Self::Io(error) => write!(formatter, "erro de I/O no VFS: {error}"),
        }
    }
}

impl Error for DataVfsError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for DataVfsError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// VFS de arquivos completos, com mods acima da raiz de dados extraídos.
///
/// A FAT/FNT e os bytes originais do cartucho não são alterados. Quando nenhuma
/// camada local fornece um arquivo, o serviço NitroFS do Arkeon continua sendo
/// a origem de fallback. Roots já montadas são imutáveis nesta primeira etapa.
#[derive(Debug, Default)]
pub struct DataVfs {
    data_root: Option<PathBuf>,
    mods: Vec<ModRoot>,
    next_load_order: u64,
}

impl DataVfs {
    /// Cria um VFS sem dados extraídos ou mods.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            data_root: None,
            mods: Vec::new(),
            next_load_order: 0,
        }
    }

    /// Cria um VFS com uma raiz opcional de dados extraídos.
    pub fn new(data_root: Option<&Path>) -> Result<Self, DataVfsError> {
        let data_root = data_root.map(canonical_directory).transpose()?;
        Ok(Self {
            data_root,
            mods: Vec::new(),
            next_load_order: 0,
        })
    }

    /// Adiciona uma raiz de mod. A ordem de montagem é preservada em empates.
    ///
    /// O manifesto `arkeon.mod` é opcional. Sem ele, o nome vem do diretório e
    /// a prioridade é zero. Prioridade maior vence; em igualdade, a raiz
    /// adicionada por último vence.
    pub fn add_mod_root(&mut self, root: impl AsRef<Path>) -> Result<(), DataVfsError> {
        let root = canonical_directory(root.as_ref())?;
        let manifest_path = root.join(MOD_MANIFEST_FILE);
        let (name, priority) = read_mod_manifest(&root, &manifest_path)?;
        let load_order = self.next_load_order;
        self.next_load_order = self
            .next_load_order
            .checked_add(1)
            .ok_or_else(|| DataVfsError::InvalidManifest {
                path: manifest_path,
                line: 0,
                reason: "contador de ordem de montagem esgotado".to_owned(),
            })?;

        self.mods.push(ModRoot {
            root,
            name,
            priority,
            load_order,
        });
        self.mods
            .sort_by_key(|mount| (mount.priority, mount.load_order));
        Ok(())
    }

    /// Quantidade de raízes de mods montadas.
    #[must_use]
    pub fn mod_count(&self) -> usize {
        self.mods.len()
    }

    /// Abre um arquivo na camada de maior precedência, se existir.
    ///
    /// Diretórios não são tratados como arquivos. O caminho é normalizado com
    /// as mesmas regras usadas pelo FNT NitroFS: prefixo opcional `rom:`,
    /// segmentos `.` e `..` sem escape da raiz e comparação ASCII sem caixa.
    pub fn open_file(&self, path: &str) -> Result<Option<File>, DataVfsError> {
        let Some(relative) = normalize_nitrofs_path(path) else {
            return Err(DataVfsError::InvalidNitroPath(path.to_owned()));
        };

        for mount in self.mods.iter().rev() {
            if let Some(file) = open_from_root(&mount.root, &relative)? {
                return Ok(Some(file));
            }
        }

        match &self.data_root {
            Some(root) => open_from_root(root, &relative),
            None => Ok(None),
        }
    }

    /// Nome/prioridade de um mod montado na ordem de precedência crescente.
    #[must_use]
    pub fn mods_in_load_order(&self) -> Vec<(String, i32)> {
        self.mods
            .iter()
            .map(|mount| (mount.name.clone(), mount.priority))
            .collect()
    }
}

fn canonical_directory(path: &Path) -> Result<PathBuf, DataVfsError> {
    let canonical =
        fs::canonicalize(path).map_err(|_| DataVfsError::InvalidRoot(path.to_path_buf()))?;
    if !canonical.is_dir() {
        return Err(DataVfsError::InvalidRoot(path.to_path_buf()));
    }
    Ok(canonical)
}

fn read_mod_manifest(
    root: &Path,
    manifest_path: &Path,
) -> Result<(String, i32), DataVfsError> {
    let fallback_name = root
        .file_name()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .unwrap_or("mod")
        .to_owned();

    let canonical_manifest = match fs::canonicalize(manifest_path) {
        Ok(path) => path,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok((fallback_name, 0));
        }
        Err(error) => return Err(error.into()),
    };
    if !canonical_manifest.starts_with(root) {
        return Err(DataVfsError::PathEscapesRoot {
            path: canonical_manifest,
        });
    }

    let text = fs::read_to_string(canonical_manifest)?;

    let mut name = None;
    let mut priority = None;
    for (index, original) in text.lines().enumerate() {
        let line_number = index + 1;
        let line = strip_manifest_comment(original).trim();
        if line.is_empty() {
            continue;
        }
        let Some((key, raw_value)) = line.split_once('=') else {
            return Err(invalid_manifest(
                manifest_path,
                line_number,
                "esperado formato chave = valor",
            ));
        };
        let key = key.trim();
        let raw_value = raw_value.trim();
        match key {
            "name" => {
                if name.is_some() {
                    return Err(invalid_manifest(
                        manifest_path,
                        line_number,
                        "chave name repetida",
                    ));
                }
                let value = parse_manifest_string(raw_value).ok_or_else(|| {
                    invalid_manifest(
                        manifest_path,
                        line_number,
                        "name deve ser texto não vazio, entre aspas duplas ou sem espaços",
                    )
                })?;
                if value.is_empty() || value.chars().any(char::is_control) {
                    return Err(invalid_manifest(
                        manifest_path,
                        line_number,
                        "name não pode ser vazio nem conter caracteres de controle",
                    ));
                }
                name = Some(value);
            }
            "priority" => {
                if priority.is_some() {
                    return Err(invalid_manifest(
                        manifest_path,
                        line_number,
                        "chave priority repetida",
                    ));
                }
                priority = Some(raw_value.parse::<i32>().map_err(|_| {
                    invalid_manifest(
                        manifest_path,
                        line_number,
                        "priority deve ser um inteiro assinado de 32 bits",
                    )
                })?);
            }
            _ => {
                return Err(invalid_manifest(
                    manifest_path,
                    line_number,
                    "chave desconhecida; use name ou priority",
                ));
            }
        }
    }

    Ok((name.unwrap_or(fallback_name), priority.unwrap_or(0)))
}

fn strip_manifest_comment(line: &str) -> &str {
    let mut quoted = false;
    for (index, character) in line.char_indices() {
        if character == '"' {
            quoted = !quoted;
        } else if character == '#' && !quoted {
            return &line[..index];
        }
    }
    line
}

fn parse_manifest_string(value: &str) -> Option<String> {
    if let Some(inner) = value
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
    {
        if inner.contains('"') || inner.contains('\\') {
            return None;
        }
        Some(inner.to_owned())
    } else if !value.is_empty()
        && !value.chars().any(char::is_whitespace)
        && !value.contains('"')
    {
        Some(value.to_owned())
    } else {
        None
    }
}

fn invalid_manifest(path: &Path, line: usize, reason: &str) -> DataVfsError {
    DataVfsError::InvalidManifest {
        path: path.to_path_buf(),
        line,
        reason: reason.to_owned(),
    }
}

fn open_from_root(root: &Path, relative: &str) -> Result<Option<File>, DataVfsError> {
    let mut candidate = root.to_path_buf();
    for segment in relative.split('/') {
        candidate.push(segment);
    }

    let canonical = match fs::canonicalize(&candidate) {
        Ok(path) => path,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) if error.kind() == io::ErrorKind::NotADirectory => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if !canonical.starts_with(root) {
        return Err(DataVfsError::PathEscapesRoot { path: canonical });
    }

    let metadata = fs::metadata(&canonical)?;
    if !metadata.is_file() {
        return Ok(None);
    }
    Ok(Some(File::open(canonical)?))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::{Read, Write};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::{DataVfs, DataVfsError};

    static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(1);

    struct TestRoot(PathBuf);

    impl TestRoot {
        fn new(label: &str) -> Self {
            let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "arkeon-vfs-{label}-{}-{id}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("criar diretório temporário de teste");
            Self(path)
        }

        fn write(&self, relative: &str, bytes: &[u8]) {
            let path = self.0.join(relative);
            fs::create_dir_all(path.parent().expect("diretório pai")).unwrap();
            let mut file = fs::File::create(path).unwrap();
            file.write_all(bytes).unwrap();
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

    fn read_all(mut file: fs::File) -> Vec<u8> {
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).expect("ler arquivo de teste");
        bytes
    }

    #[test]
    fn later_mod_wins_stably_and_data_root_is_the_fallback() {
        let data = TestRoot::new("data");
        let first = TestRoot::new("first");
        let second = TestRoot::new("second");
        let highest = TestRoot::new("highest");
        data.write("a/0/0/0", b"base");
        first.write("a/0/0/0", b"first");
        second.write("a/0/0/0", b"second");
        highest.write("a/0/0/0", b"highest");
        fs::write(
            first.path().join("arkeon.mod"),
            "name = \"First\"\npriority = 0\n",
        )
        .unwrap();
        fs::write(
            second.path().join("arkeon.mod"),
            "name = \"Second\"\npriority = 0\n",
        )
        .unwrap();
        fs::write(
            highest.path().join("arkeon.mod"),
            "name = \"Highest\"\npriority = 10\n",
        )
        .unwrap();

        let mut vfs = DataVfs::new(Some(data.path())).unwrap();
        vfs.add_mod_root(first.path()).unwrap();
        vfs.add_mod_root(second.path()).unwrap();
        vfs.add_mod_root(highest.path()).unwrap();

        assert_eq!(
            vfs.mods_in_load_order(),
            vec![
                ("First".to_owned(), 0),
                ("Second".to_owned(), 0),
                ("Highest".to_owned(), 10),
            ]
        );
        assert_eq!(
            read_all(vfs.open_file("rom:/a/0/0/0").unwrap().unwrap()),
            b"highest"
        );

        data.write("a/base-only.bin", b"base-only");
        assert_eq!(
            read_all(vfs.open_file("a/base-only.bin").unwrap().unwrap()),
            b"base-only"
        );
    }

    #[test]
    fn later_equal_priority_mod_overrides_earlier_mod() {
        let first = TestRoot::new("equal-first");
        let second = TestRoot::new("equal-second");
        first.write("a/resource.bin", b"one");
        second.write("a/resource.bin", b"two");
        let mut vfs = DataVfs::new(None).unwrap();
        vfs.add_mod_root(first.path()).unwrap();
        vfs.add_mod_root(second.path()).unwrap();

        assert_eq!(
            read_all(vfs.open_file("a/resource.bin").unwrap().unwrap()),
            b"two"
        );
    }

    #[test]
    fn rejects_paths_that_escape_the_nitrofs_root() {
        let root = TestRoot::new("escape");
        let vfs = DataVfs::new(Some(root.path())).unwrap();

        assert!(matches!(
            vfs.open_file("rom:/../../outside.bin"),
            Err(DataVfsError::InvalidNitroPath(_))
        ));
        assert!(matches!(
            vfs.open_file("rom:/folder/"),
            Err(DataVfsError::InvalidNitroPath(_))
        ));
        assert!(matches!(
            vfs.open_file("rom:\\folder\\file.bin"),
            Err(DataVfsError::InvalidNitroPath(_))
        ));
    }

    #[test]
    fn rejects_a_malformed_or_unknown_manifest_key() {
        let root = TestRoot::new("bad-manifest");
        fs::write(
            root.path().join("arkeon.mod"),
            "priority = not-a-number\n",
        )
        .unwrap();
        let mut vfs = DataVfs::empty();
        assert!(matches!(
            vfs.add_mod_root(root.path()),
            Err(DataVfsError::InvalidManifest { line: 1, .. })
        ));
    }

    #[test]
    fn ignores_directories_and_missing_files_as_file_overrides() {
        let root = TestRoot::new("directory");
        fs::create_dir_all(root.path().join("a/directory-only")).unwrap();
        let vfs = DataVfs::new(Some(root.path())).unwrap();
        assert!(vfs.open_file("a/directory-only").unwrap().is_none());
        assert!(vfs.open_file("a/missing.bin").unwrap().is_none());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_a_manifest_symlink_that_escapes_the_mod_root() {
        use std::os::unix::fs::symlink;

        let root = TestRoot::new("manifest-link-root");
        let outside = TestRoot::new("manifest-link-outside");
        fs::write(outside.path().join("external.txt"), "priority = 99").unwrap();
        symlink(
            outside.path().join("external.txt"),
            root.path().join("arkeon.mod"),
        )
        .expect("criar link simbólico do manifesto");

        let mut vfs = DataVfs::empty();
        assert!(matches!(
            vfs.add_mod_root(root.path()),
            Err(DataVfsError::PathEscapesRoot { .. })
        ));
    }

}
