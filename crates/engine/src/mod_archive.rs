//! Leitura controlada de pacotes ZIP de mods de dados.
//!
//! A extração é manual: entradas não confiáveis nunca escolhem caminhos fora
//! do staging e não podem criar links simbólicos ou arquivos especiais.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};

use zip::read::ZipFile;
use zip::{CompressionMethod, ZipArchive};

const MAX_ARCHIVE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_ENTRIES: usize = 8_192;
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_TOTAL_UNCOMPRESSED_BYTES: u64 = 256 * 1024 * 1024;
const MAX_COMPRESSION_RATIO: u64 = 1_000;
const MAX_PATH_BYTES: usize = 1_024;
const MAX_COMPONENT_BYTES: usize = 255;
const MAX_PATH_DEPTH: usize = 32;

#[derive(Debug)]
pub(crate) enum ArchiveError {
    Io(io::Error),
    Zip(zip::result::ZipError),
    InvalidEntry { name: String, reason: String },
    LimitExceeded(&'static str),
    InvalidDestination(PathBuf),
}

impl Display for ArchiveError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "falha de arquivo: {error}"),
            Self::Zip(error) => write!(formatter, "estrutura ZIP inválida: {error}"),
            Self::InvalidEntry { name, reason } => {
                write!(formatter, "entrada ZIP {name:?} recusada: {reason}")
            }
            Self::LimitExceeded(limit) => {
                write!(formatter, "limite de segurança excedido: {limit}")
            }
            Self::InvalidDestination(path) => write!(
                formatter,
                "destino temporário de extração inválido ou inseguro: {}",
                path.display()
            ),
        }
    }
}

impl Error for ArchiveError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Zip(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for ArchiveError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<zip::result::ZipError> for ArchiveError {
    fn from(error: zip::result::ZipError) -> Self {
        Self::Zip(error)
    }
}

#[derive(Debug)]
struct EntryPlan {
    index: usize,
    relative_path: PathBuf,
    key: String,
    is_directory: bool,
    uncompressed_size: u64,
}

/// Extrai um ZIP comum para um diretório de staging já criado e vazio.
///
/// Só aceita Stored e Deflate. Os nomes são validados em sintaxe portátil,
/// links, criptografia, tipos especiais, colisões e limites são recusados.
/// Ler cada entrada até EOF também faz o leitor validar o CRC-32 declarado.
pub(crate) fn extract_zip_archive(
    archive_path: &Path,
    destination: &Path,
) -> Result<(), ArchiveError> {
    let archive_metadata = fs::metadata(archive_path)?;
    if !archive_metadata.is_file() {
        return Err(ArchiveError::InvalidDestination(archive_path.to_path_buf()));
    }
    if archive_metadata.len() > MAX_ARCHIVE_BYTES {
        return Err(ArchiveError::LimitExceeded("ZIP maior que 128 MiB"));
    }

    let destination_metadata = fs::symlink_metadata(destination)?;
    if destination_metadata.file_type().is_symlink() || !destination_metadata.is_dir() {
        return Err(ArchiveError::InvalidDestination(destination.to_path_buf()));
    }
    if fs::read_dir(destination)?.next().is_some() {
        return Err(ArchiveError::InvalidDestination(destination.to_path_buf()));
    }
    let destination = fs::canonicalize(destination)?;

    let file = File::open(archive_path)?;
    let mut archive = ZipArchive::new(file)?;
    if archive.len() == 0 {
        return Err(ArchiveError::LimitExceeded("o ZIP não contém entradas"));
    }
    if archive.len() > MAX_ENTRIES {
        return Err(ArchiveError::LimitExceeded("mais de 8192 entradas ZIP"));
    }

    let mut plans = Vec::with_capacity(archive.len());
    let mut total_uncompressed = 0_u64;
    let mut names = BTreeMap::<String, bool>::new();

    for index in 0..archive.len() {
        let entry = archive.by_index(index)?;
        let plan = plan_entry(&entry, index)?;
        if names.insert(plan.key.clone(), plan.is_directory).is_some() {
            return Err(invalid_entry(
                plan.key,
                "caminho duplicado ou colisão de maiúsculas/minúsculas",
            ));
        }
        if !plan.is_directory {
            if plan.uncompressed_size > MAX_FILE_BYTES {
                return Err(ArchiveError::LimitExceeded(
                    "arquivo descompactado maior que 64 MiB",
                ));
            }
            total_uncompressed = total_uncompressed
                .checked_add(plan.uncompressed_size)
                .ok_or(ArchiveError::LimitExceeded(
                    "soma de tamanhos descompactados",
                ))?;
            if total_uncompressed > MAX_TOTAL_UNCOMPRESSED_BYTES {
                return Err(ArchiveError::LimitExceeded(
                    "conteúdo total descompactado maior que 256 MiB",
                ));
            }
            let compressed = entry.compressed_size();
            if plan.uncompressed_size > 0
                && (compressed == 0
                    || plan.uncompressed_size > compressed.saturating_mul(MAX_COMPRESSION_RATIO))
            {
                return Err(ArchiveError::LimitExceeded(
                    "razão de compressão maior que 1000:1",
                ));
            }
        } else if plan.uncompressed_size != 0 || entry.compressed_size() != 0 {
            return Err(invalid_entry(
                plan.key,
                "diretório ZIP não pode carregar conteúdo",
            ));
        }
        plans.push(plan);
    }

    validate_path_collisions(&names)?;

    for plan in plans {
        let target = destination.join(&plan.relative_path);
        if plan.is_directory {
            fs::create_dir_all(&target)?;
            continue;
        }

        let parent = target.parent().ok_or_else(|| {
            invalid_entry(
                plan.key.clone(),
                "arquivo sem diretório pai dentro do staging",
            )
        })?;
        fs::create_dir_all(parent)?;
        let mut input = archive.by_index(plan.index)?;
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)?;
        let copied = io::copy(&mut input, &mut output)?;
        if copied != plan.uncompressed_size {
            return Err(invalid_entry(
                plan.key,
                "tamanho descompactado não corresponde ao cabeçalho ZIP",
            ));
        }
        output.flush()?;
    }

    Ok(())
}

fn plan_entry<R: Read + Seek>(
    entry: &ZipFile<'_, R>,
    index: usize,
) -> Result<EntryPlan, ArchiveError> {
    let raw_name = entry.name()?.into_owned();
    if raw_name.len() > MAX_PATH_BYTES {
        return Err(ArchiveError::LimitExceeded(
            "caminho ZIP maior que 1024 bytes",
        ));
    }
    if raw_name.is_empty()
        || raw_name.starts_with('/')
        || raw_name.starts_with('\\')
        || raw_name.contains('\\')
        || raw_name.contains(':')
        || raw_name.chars().any(char::is_control)
    {
        return Err(invalid_entry(
            raw_name,
            "caminho absoluto ou caractere proibido",
        ));
    }
    if entry.encrypted() {
        return Err(invalid_entry(
            raw_name,
            "arquivos criptografados não são aceitos",
        ));
    }
    if entry.is_symlink() {
        return Err(invalid_entry(raw_name, "links simbólicos não são aceitos"));
    }
    match entry.compression() {
        CompressionMethod::Stored | CompressionMethod::Deflated => {}
        _ => {
            return Err(invalid_entry(
                raw_name,
                "método de compressão não suportado",
            ));
        }
    }

    let is_directory = entry.is_dir();
    if !is_directory && !entry.is_file() {
        return Err(invalid_entry(
            raw_name,
            "tipo de arquivo especial não é aceito",
        ));
    }
    if let Some(mode) = entry.unix_mode() {
        let file_type = mode & 0o170000;
        let accepted_type = if is_directory { 0o040000 } else { 0o100000 };
        if file_type != 0 && file_type != accepted_type {
            return Err(invalid_entry(raw_name, "tipo POSIX especial não é aceito"));
        }
    }

    let relative_name = if is_directory {
        raw_name.strip_suffix('/').unwrap_or(&raw_name)
    } else {
        raw_name.as_str()
    };
    if relative_name.is_empty() {
        return Err(invalid_entry(
            raw_name,
            "raiz do arquivo não pode ser extraída",
        ));
    }
    let mut relative_path = PathBuf::new();
    let mut portable_components = Vec::new();
    for component in relative_name.split('/') {
        if component.is_empty() || component == "." || component == ".." {
            return Err(invalid_entry(
                raw_name,
                "segmento de caminho vazio ou relativo",
            ));
        }
        if component.len() > MAX_COMPONENT_BYTES {
            return Err(ArchiveError::LimitExceeded(
                "componente de caminho maior que 255 bytes",
            ));
        }
        if component.ends_with('.') || component.ends_with(' ') {
            return Err(invalid_entry(raw_name, "nome incompatível com Windows"));
        }
        if component
            .chars()
            .any(|character| "<>\"|?*".contains(character))
        {
            return Err(invalid_entry(
                raw_name,
                "caractere incompatível com Windows",
            ));
        }
        if is_reserved_windows_name(component) {
            return Err(invalid_entry(raw_name, "nome de dispositivo reservado"));
        }
        relative_path.push(component);
        portable_components.push(component.to_lowercase());
    }
    if portable_components.len() > MAX_PATH_DEPTH {
        return Err(ArchiveError::LimitExceeded(
            "profundidade do caminho maior que 32",
        ));
    }
    let enclosed = entry
        .enclosed_name()
        .ok_or_else(|| invalid_entry(raw_name.clone(), "caminho sai da pasta de destino"))?;
    if enclosed != relative_path {
        return Err(invalid_entry(
            raw_name,
            "caminho não possui representação relativa estável",
        ));
    }
    Ok(EntryPlan {
        index,
        relative_path,
        key: portable_components.join("/"),
        is_directory,
        uncompressed_size: entry.size(),
    })
}

fn validate_path_collisions(names: &BTreeMap<String, bool>) -> Result<(), ArchiveError> {
    for (path, is_directory) in names {
        let components = path.split('/').collect::<Vec<_>>();
        let mut parent = String::new();
        for component in components.iter().take(components.len().saturating_sub(1)) {
            if !parent.is_empty() {
                parent.push('/');
            }
            parent.push_str(component);
            if names
                .get(&parent)
                .is_some_and(|parent_is_directory| !parent_is_directory)
            {
                return Err(invalid_entry(
                    path.clone(),
                    "um arquivo do pacote também é usado como diretório pai",
                ));
            }
        }
        if !is_directory
            && names
                .keys()
                .any(|candidate| candidate.starts_with(&format!("{path}/")))
        {
            return Err(invalid_entry(
                path.clone(),
                "um arquivo do pacote possui entradas filhas",
            ));
        }
    }
    Ok(())
}

fn is_reserved_windows_name(component: &str) -> bool {
    let stem = component
        .split('.')
        .next()
        .unwrap_or(component)
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || (stem.len() == 4
        && (stem.starts_with("COM") || stem.starts_with("LPT"))
        && matches!(stem.as_bytes()[3], b'1'..=b'9'))
}

fn invalid_entry(name: impl Into<String>, reason: impl Into<String>) -> ArchiveError {
    ArchiveError::InvalidEntry {
        name: name.into(),
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::{Cursor, Write};
    use std::path::Path;
    use std::sync::atomic::{AtomicU64, Ordering};

    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    use super::{ArchiveError, extract_zip_archive};

    static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(1);

    struct TestRoot(std::path::PathBuf);

    impl TestRoot {
        fn new(label: &str) -> Self {
            let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "arkeon-mod-archive-{label}-{}-{id}",
                std::process::id()
            ));
            fs::create_dir_all(&path).unwrap();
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

    fn zip_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, content) in entries {
            writer.start_file(*name, options).unwrap();
            writer.write_all(content).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn extracts_deflated_and_nested_files() {
        let root = TestRoot::new("valid");
        let archive = root.path().join("package.zip");
        let output = root.path().join("out");
        fs::write(
            &archive,
            zip_bytes(&[
                ("arkeon.mod", b"name = Test\n"),
                ("data/asset.bin", b"payload"),
            ]),
        )
        .unwrap();
        fs::create_dir(&output).unwrap();

        extract_zip_archive(&archive, &output).unwrap();
        assert_eq!(
            fs::read(output.join("arkeon.mod")).unwrap(),
            b"name = Test\n"
        );
        assert_eq!(fs::read(output.join("data/asset.bin")).unwrap(), b"payload");
    }

    #[test]
    fn rejects_parent_traversal_without_writing_outside_staging() {
        let root = TestRoot::new("traversal");
        let archive = root.path().join("attack.zip");
        let output = root.path().join("out");
        fs::write(&archive, zip_bytes(&[("../escape.bin", b"escape")])).unwrap();
        fs::create_dir(&output).unwrap();

        assert!(matches!(
            extract_zip_archive(&archive, &output),
            Err(ArchiveError::InvalidEntry { .. })
        ));
        assert!(!root.path().join("escape.bin").exists());
    }

    #[test]
    fn rejects_windows_drive_paths_and_reserved_device_names() {
        for (label, name) in [
            ("drive", "C:/escape.bin"),
            ("device", "mods/CON.txt"),
            ("backslash", "mods\\escape.bin"),
        ] {
            let root = TestRoot::new(label);
            let archive = root.path().join("attack.zip");
            let output = root.path().join("out");
            fs::write(&archive, zip_bytes(&[(name, b"escape")])).unwrap();
            fs::create_dir(&output).unwrap();
            assert!(matches!(
                extract_zip_archive(&archive, &output),
                Err(ArchiveError::InvalidEntry { .. })
            ));
        }
    }

    #[test]
    fn rejects_case_insensitive_duplicate_paths() {
        let root = TestRoot::new("duplicates");
        let archive = root.path().join("duplicates.zip");
        let output = root.path().join("out");
        fs::write(
            &archive,
            zip_bytes(&[("Data.bin", b"one"), ("data.BIN", b"two")]),
        )
        .unwrap();
        fs::create_dir(&output).unwrap();

        assert!(matches!(
            extract_zip_archive(&archive, &output),
            Err(ArchiveError::InvalidEntry { .. })
        ));
    }

    #[test]
    fn rejects_crc_mismatch() {
        let root = TestRoot::new("crc");
        let archive = root.path().join("corrupt.zip");
        let output = root.path().join("out");
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        let options =
            SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        writer.start_file("payload.bin", options).unwrap();
        writer.write_all(b"unique-payload-for-crc").unwrap();
        let mut bytes = writer.finish().unwrap().into_inner();
        let payload = b"unique-payload-for-crc";
        let index = bytes
            .windows(payload.len())
            .position(|window| window == payload)
            .unwrap();
        bytes[index] ^= 0x01;
        fs::write(&archive, bytes).unwrap();
        fs::create_dir(&output).unwrap();

        assert!(extract_zip_archive(&archive, &output).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symbolic_link_entries() {
        let root = TestRoot::new("symlink");
        let archive = root.path().join("symlink.zip");
        let output = root.path().join("out");
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        writer
            .start_file("external-link", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"../../outside").unwrap();
        let mut bytes = writer.finish().unwrap().into_inner();
        let central_header = bytes
            .windows(4)
            .position(|window| window == b"PK\x01\x02")
            .unwrap();
        bytes[central_header + 5] = 3; // Unix creator system in "version made by".
        bytes[central_header + 38..central_header + 42]
            .copy_from_slice(&(0o120777_u32 << 16).to_le_bytes());
        fs::write(&archive, bytes).unwrap();
        fs::create_dir(&output).unwrap();

        assert!(matches!(
            extract_zip_archive(&archive, &output),
            Err(ArchiveError::InvalidEntry { .. })
        ));
    }
}
