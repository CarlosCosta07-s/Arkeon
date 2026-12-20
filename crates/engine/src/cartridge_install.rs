//! Extração local e transacional dos arquivos NitroFS de um cartucho Platinum.
//!
//! O módulo nunca grava dados do jogo no repositório. O host escolhe a raiz
//! privada de cache; cada imagem recebe uma pasta versionada pelo fingerprint.
//! A extração usa staging no mesmo volume, hashes por arquivo, manifesto,
//! verificação ao reutilizar e cancelamento cooperativo.

use std::collections::BTreeSet;
use std::error::Error;
use std::fmt::{self, Display, Formatter, Write as FmtWrite};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Read, Seek, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use arkeon_cartridge::{
    CartridgeAssessmentError, CartridgeVerdict, KnownImageFingerprint, MAX_NDS_OVERLAY_TABLE_SIZE,
    NDS_OVERLAY_ENTRY_SIZE, NdsOverlayEntry, NitroFs, NitroFsError, OverlayProcessor, Sha1Digest,
    Sha1Hasher, assess_platinum_image,
};

const CACHE_FORMAT_VERSION: u32 = 2;
const MANIFEST_FILE_NAME: &str = "arkeon-data-cache.tsv";
const MAX_MANIFEST_BYTES: u64 = 64 * 1024 * 1024;
const MAX_CACHE_ENTRIES: usize = u16::MAX as usize + 1;
const MAX_OVERLAY_ENTRIES: usize =
    2 * (MAX_NDS_OVERLAY_TABLE_SIZE as usize / NDS_OVERLAY_ENTRY_SIZE);
const COPY_BUFFER_BYTES: usize = 64 * 1024;

static TEMPORARY_DIRECTORY_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Progresso de uma extração de dados.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CartridgeInstallProgress {
    /// Arquivos integralmente gravados até este evento.
    pub files_completed: usize,
    /// Total de entradas FAT, incluindo arquivos sem nome no FNT.
    pub files_total: usize,
    /// Bytes gravados até este evento.
    pub bytes_completed: u64,
    /// Soma dos tamanhos das entradas FAT.
    pub bytes_total: u64,
    /// Caminho NitroFS atual ou None durante a preparação inicial.
    pub current_path: Option<String>,
}

/// Resultado de uma instalação ou reutilização de cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CartridgeInstallReport {
    /// Diretório versionado da instalação.
    pub cache_directory: PathBuf,
    /// Raiz data que pode ser conectada ao VFS.
    pub data_root: PathBuf,
    /// Código de jogo identificado no cabeçalho.
    pub game_code: String,
    /// Revisão indicada no cabeçalho.
    pub revision: u8,
    /// SHA-1 da imagem física completa.
    pub image_digest: Sha1Digest,
    /// Resultado da comparação com o catálogo fornecido.
    pub source_verdict: CartridgeVerdict,
    /// Quantidade de arquivos extraídos ou verificados.
    pub files: usize,
    /// Quantidade total de bytes extraídos ou verificados.
    pub bytes: u64,
    /// Quantidade de registros ARM9/ARM7 catalogados a partir do cartucho.
    pub overlays: usize,
    /// Informa se a instalação existente foi reutilizada.
    pub reused_existing_cache: bool,
}

/// Falhas durante a preparação ou verificação de dados locais.
#[derive(Debug)]
pub enum CartridgeInstallError {
    /// Erro ao identificar e validar o cartucho.
    Assessment(CartridgeAssessmentError),
    /// O cabeçalho não identifica uma edição Platinum suportada.
    InvalidCartridge {
        /// Classificação retornada pela avaliação.
        verdict: CartridgeVerdict,
        /// Explicação estrutural, quando disponível.
        reason: Option<String>,
    },
    /// A avaliação não forneceu identidade ou fingerprint.
    MissingCartridgeIdentity,
    /// Estrutura NitroFS inválida ou leitura de arquivo recusada.
    NitroFs(NitroFsError),
    /// Falha do sistema de arquivos local.
    Io(io::Error),
    /// Caminho proveniente do FNT não pode ser escrito com segurança.
    UnsafeNitroPath(String),
    /// Dois IDs FAT resultariam no mesmo caminho de destino.
    DuplicateOutputPath(String),
    /// Outro processo está preparando o mesmo cache.
    CacheBusy(PathBuf),
    /// Um cache existente não corresponde ao manifesto ou ao conteúdo esperado.
    InvalidExistingCache(String),
    /// A operação foi cancelada pelo chamador.
    Cancelled,
    /// Quantidade de entradas excede a capacidade do identificador FAT.
    TooManyFatEntries(usize),
    /// O catálogo e as entradas FAT excedem o limite do manifesto versionado.
    ManifestTooLarge(usize),
    /// Soma de tamanhos ultrapassou o intervalo suportado.
    TotalSizeOverflow,
}

impl Display for CartridgeInstallError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Assessment(error) => write!(formatter, "avaliação do cartucho: {error}"),
            Self::InvalidCartridge { verdict, reason } => {
                write!(formatter, "cartucho recusado ({verdict:?})")?;
                if let Some(reason) = reason {
                    write!(formatter, ": {reason}")?;
                }
                Ok(())
            }
            Self::MissingCartridgeIdentity => {
                formatter.write_str("a avaliação não retornou identidade Platinum nem fingerprint")
            }
            Self::NitroFs(error) => write!(formatter, "NitroFS: {error}"),
            Self::Io(error) => write!(formatter, "armazenamento local: {error}"),
            Self::UnsafeNitroPath(path) => {
                write!(
                    formatter,
                    "caminho NitroFS inseguro ou incompatível: {path}"
                )
            }
            Self::DuplicateOutputPath(path) => {
                write!(formatter, "mais de uma entrada FAT aponta para {path}")
            }
            Self::CacheBusy(path) => {
                write!(
                    formatter,
                    "já existe uma instalação em andamento: {}",
                    path.display()
                )
            }
            Self::InvalidExistingCache(reason) => {
                write!(formatter, "cache existente recusado: {reason}")
            }
            Self::Cancelled => formatter.write_str("extração cancelada"),
            Self::TooManyFatEntries(count) => {
                write!(
                    formatter,
                    "quantidade de entradas FAT fora do limite: {count}"
                )
            }
            Self::ManifestTooLarge(size) => {
                write!(
                    formatter,
                    "manifesto com {size} bytes excede o limite de {MAX_MANIFEST_BYTES} bytes"
                )
            }
            Self::TotalSizeOverflow => formatter.write_str("tamanho total da extração excede u64"),
        }
    }
}

impl Error for CartridgeInstallError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Assessment(error) => Some(error),
            Self::NitroFs(error) => Some(error),
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<CartridgeAssessmentError> for CartridgeInstallError {
    fn from(error: CartridgeAssessmentError) -> Self {
        Self::Assessment(error)
    }
}

impl From<NitroFsError> for CartridgeInstallError {
    fn from(error: NitroFsError) -> Self {
        Self::NitroFs(error)
    }
}

impl From<io::Error> for CartridgeInstallError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

#[derive(Debug, Clone)]
struct ExtractionItem {
    file_id: u16,
    size: u64,
    relative_path: String,
}

#[derive(Debug, Clone)]
struct ManifestEntry {
    file_id: u16,
    size: u64,
    digest: Sha1Digest,
    relative_path: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct OverlayInventoryEntry {
    processor: OverlayProcessor,
    entry: NdsOverlayEntry,
}

#[derive(Debug)]
struct CacheManifest {
    game_code: String,
    revision: u8,
    image_size: u64,
    image_digest: Sha1Digest,
    total_bytes: u64,
    entries: Vec<ManifestEntry>,
    overlays: Vec<OverlayInventoryEntry>,
}

struct FileLock {
    _file: File,
}

struct StagingDirectory {
    path: PathBuf,
    committed: bool,
}

impl Drop for StagingDirectory {
    fn drop(&mut self) {
        if !self.committed {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

/// Extrai os dados NitroFS para uma cache privada, versionada e verificável.
///
/// A pasta final é calculada a partir do código de jogo, revisão e SHA-1 da
/// imagem completa. A extração escreve primeiro em uma pasta parcial no mesmo
/// volume e só publica o resultado por rename depois de concluir todos os
/// arquivos e o manifesto.
///
/// Uma cache já existente só é reutilizada depois de conferir o manifesto,
/// tamanho e SHA-1 de todos os arquivos; uma cache divergente nunca é apagada
/// nem sobrescrita. Entradas FAT sem nome são preservadas em _fat/.
///
/// O chamador escolhe a raiz privada do aplicativo e pode cancelar retornando
/// false no callback de progresso. O callback também pode atualizar a UI.
pub fn install_platinum_data<R, F>(
    reader: R,
    cache_root: impl AsRef<Path>,
    known_fingerprints: &[KnownImageFingerprint],
    mut progress: F,
) -> Result<CartridgeInstallReport, CartridgeInstallError>
where
    R: Read + Seek,
    F: FnMut(&CartridgeInstallProgress) -> bool,
{
    let mut reader = reader;
    let assessment = assess_platinum_image(&mut reader, known_fingerprints)?;
    if matches!(
        assessment.verdict(),
        CartridgeVerdict::Damaged | CartridgeVerdict::Unsupported
    ) {
        return Err(CartridgeInstallError::InvalidCartridge {
            verdict: assessment.verdict(),
            reason: assessment.problem().map(ToString::to_string),
        });
    }

    let identity = assessment
        .identity()
        .ok_or(CartridgeInstallError::MissingCartridgeIdentity)?;
    let digest = assessment
        .digest()
        .ok_or(CartridgeInstallError::MissingCartridgeIdentity)?;
    let header = assessment
        .header()
        .ok_or(CartridgeInstallError::MissingCartridgeIdentity)?;
    let game_code = header.game_code_text();
    let cache_key = format!(
        "cache-v{CACHE_FORMAT_VERSION}-platinum-{}-r{}-{}",
        game_code,
        identity.revision,
        digest.to_hex()
    );

    let mut filesystem = NitroFs::open(reader)?;
    let items = build_extraction_plan(&filesystem)?;
    let overlays = build_overlay_inventory(&filesystem)?;
    let total_bytes = items.iter().try_fold(0_u64, |total, item| {
        total
            .checked_add(item.size)
            .ok_or(CartridgeInstallError::TotalSizeOverflow)
    })?;
    let files_total = items.len();
    let overlays_total = overlays.len();

    let cache_root = cache_root.as_ref();
    fs::create_dir_all(cache_root)?;
    let lock_path = cache_root.join(format!(".{cache_key}.lock"));
    let _lock = acquire_cache_lock(lock_path)?;
    let cache_directory = cache_root.join(&cache_key);
    let data_root = cache_directory.join("data");

    match fs::symlink_metadata(&cache_directory) {
        Ok(_) => {
            let (files, bytes, verified_overlays) = verify_existing_cache(
                &cache_directory,
                &game_code,
                identity.revision,
                assessment.image_length(),
                digest,
                &overlays,
            )?;
            return Ok(CartridgeInstallReport {
                cache_directory,
                data_root,
                game_code,
                revision: identity.revision,
                image_digest: digest,
                source_verdict: assessment.verdict(),
                files,
                bytes,
                overlays: verified_overlays,
                reused_existing_cache: true,
            });
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }

    let initial_progress = CartridgeInstallProgress {
        files_completed: 0,
        files_total,
        bytes_completed: 0,
        bytes_total: total_bytes,
        current_path: None,
    };
    if !progress(&initial_progress) {
        return Err(CartridgeInstallError::Cancelled);
    }

    let staging_path = create_staging_directory(cache_root, &cache_key)?;
    let mut staging = StagingDirectory {
        path: staging_path,
        committed: false,
    };
    let staged_data_root = staging.path.join("data");
    fs::create_dir(&staged_data_root)?;

    let mut entries = Vec::with_capacity(items.len());
    let mut bytes_completed = 0_u64;
    let mut buffer = [0_u8; COPY_BUFFER_BYTES];

    for (index, item) in items.iter().enumerate() {
        let output_path = create_output_file(&staged_data_root, &item.relative_path)?;
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&output_path)?;
        let mut hasher = Sha1Hasher::new();
        let mut file_offset = 0_u64;

        while file_offset < item.size {
            let remaining = item.size - file_offset;
            let chunk_size = usize::try_from(remaining.min(COPY_BUFFER_BYTES as u64))
                .unwrap_or(COPY_BUFFER_BYTES);
            let offset =
                u32::try_from(file_offset).map_err(|_| CartridgeInstallError::TotalSizeOverflow)?;
            let read = filesystem.read_file_range_by_id(
                item.file_id,
                offset,
                &mut buffer[..chunk_size],
            )?;
            if read != chunk_size {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    format!(
                        "entrada FAT {} terminou em {file_offset} de {} bytes",
                        item.file_id, item.size
                    ),
                )
                .into());
            }

            let bytes = &buffer[..read];
            output.write_all(bytes)?;
            hasher.update(bytes);
            file_offset += read as u64;
            bytes_completed = bytes_completed
                .checked_add(read as u64)
                .ok_or(CartridgeInstallError::TotalSizeOverflow)?;

            let update = CartridgeInstallProgress {
                files_completed: index,
                files_total,
                bytes_completed,
                bytes_total: total_bytes,
                current_path: Some(item.relative_path.clone()),
            };
            if !progress(&update) {
                return Err(CartridgeInstallError::Cancelled);
            }
        }

        output.sync_all()?;
        let file_digest = hasher.finish();
        entries.push(ManifestEntry {
            file_id: item.file_id,
            size: item.size,
            digest: file_digest,
            relative_path: item.relative_path.clone(),
        });

        let update = CartridgeInstallProgress {
            files_completed: index + 1,
            files_total,
            bytes_completed,
            bytes_total: total_bytes,
            current_path: Some(item.relative_path.clone()),
        };
        if !progress(&update) {
            return Err(CartridgeInstallError::Cancelled);
        }
    }

    let manifest = CacheManifest {
        game_code: game_code.clone(),
        revision: identity.revision,
        image_size: assessment.image_length(),
        image_digest: digest,
        total_bytes,
        entries,
        overlays,
    };
    write_manifest(&staging.path, &manifest)?;

    if fs::symlink_metadata(&cache_directory).is_ok() {
        return Err(CartridgeInstallError::InvalidExistingCache(
            "o destino apareceu durante a extração".to_owned(),
        ));
    }
    fs::rename(&staging.path, &cache_directory)?;
    staging.committed = true;

    Ok(CartridgeInstallReport {
        cache_directory,
        data_root,
        game_code,
        revision: identity.revision,
        image_digest: digest,
        source_verdict: assessment.verdict(),
        files: files_total,
        bytes: total_bytes,
        overlays: overlays_total,
        reused_existing_cache: false,
    })
}

fn acquire_cache_lock(path: PathBuf) -> Result<FileLock, CartridgeInstallError> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)?;
    match file.try_lock() {
        Ok(()) => Ok(FileLock { _file: file }),
        Err(TryLockError::WouldBlock) => Err(CartridgeInstallError::CacheBusy(path)),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

fn create_staging_directory(
    cache_root: &Path,
    cache_key: &str,
) -> Result<PathBuf, CartridgeInstallError> {
    for _ in 0..128 {
        let sequence = TEMPORARY_DIRECTORY_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = cache_root.join(format!(
            ".{cache_key}.partial-{}-{sequence}",
            std::process::id()
        ));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "não foi possível reservar um diretório temporário exclusivo",
    )
    .into())
}

fn build_overlay_inventory<R: Read + Seek>(
    filesystem: &NitroFs<R>,
) -> Result<Vec<OverlayInventoryEntry>, CartridgeInstallError> {
    let mut overlays = Vec::new();
    for (processor, table) in [
        (OverlayProcessor::Arm9, filesystem.arm9_overlays()),
        (OverlayProcessor::Arm7, filesystem.arm7_overlays()),
    ] {
        for entry in table.entries() {
            let file_id = u16::try_from(entry.file_id).map_err(|_| {
                CartridgeInstallError::NitroFs(NitroFsError::FileIdOutOfRange {
                    file_id: entry.file_id,
                    fat_entries: filesystem.file_count(),
                })
            })?;
            let fat_size = filesystem.file_size_by_id(file_id)?;
            let required_size = if entry.is_compressed() {
                entry.compressed_size
            } else {
                entry.ram_size
            };
            if required_size > fat_size {
                return Err(CartridgeInstallError::NitroFs(
                    NitroFsError::OverlayStoredSizeExceedsFat {
                        overlay_id: entry.id,
                        requested_size: required_size,
                        fat_size,
                    },
                ));
            }
            overlays.push(OverlayInventoryEntry {
                processor,
                entry: *entry,
            });
        }
    }
    if overlays.len() > MAX_OVERLAY_ENTRIES {
        return Err(CartridgeInstallError::InvalidExistingCache(
            "quantidade de overlays excede o limite das tabelas NDS".to_owned(),
        ));
    }
    Ok(overlays)
}

fn build_extraction_plan<R: Read + Seek>(
    filesystem: &NitroFs<R>,
) -> Result<Vec<ExtractionItem>, CartridgeInstallError> {
    let file_count = filesystem.file_count();
    if file_count > MAX_CACHE_ENTRIES {
        return Err(CartridgeInstallError::TooManyFatEntries(file_count));
    }

    let mut items = Vec::with_capacity(file_count);
    let mut paths = BTreeSet::new();
    for index in 0..file_count {
        let file_id = u16::try_from(index)
            .map_err(|_| CartridgeInstallError::TooManyFatEntries(file_count))?;
        let relative_path = match filesystem.file_path_by_id(file_id) {
            Some(path) => safe_relative_nitro_path(path)?,
            None => format!("_fat/{file_id:05}.bin"),
        };
        let folded = relative_path.to_ascii_lowercase();
        if !paths.insert(folded) {
            return Err(CartridgeInstallError::DuplicateOutputPath(relative_path));
        }
        let size = u64::from(filesystem.file_size_by_id(file_id)?);
        items.push(ExtractionItem {
            file_id,
            size,
            relative_path,
        });
    }
    Ok(items)
}

fn safe_relative_nitro_path(path: &str) -> Result<String, CartridgeInstallError> {
    let original = path;
    let relative = path.strip_prefix('/').unwrap_or(path);
    if relative.is_empty()
        || relative.starts_with('/')
        || relative.contains('\\')
        || relative.contains(':')
        || relative.chars().any(char::is_control)
    {
        return Err(CartridgeInstallError::UnsafeNitroPath(original.to_owned()));
    }

    let mut segments = Vec::new();
    for segment in relative.split('/') {
        if segment.is_empty()
            || segment == "."
            || segment == ".."
            || segment.ends_with('.')
            || segment.ends_with(' ')
        {
            return Err(CartridgeInstallError::UnsafeNitroPath(original.to_owned()));
        }

        let stem = segment.split('.').next().unwrap_or(segment);
        let upper = stem.to_ascii_uppercase();
        let reserved = matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || (upper.len() == 4
                && (upper.starts_with("COM") || upper.starts_with("LPT"))
                && upper.as_bytes()[3].is_ascii_digit());
        if reserved {
            return Err(CartridgeInstallError::UnsafeNitroPath(original.to_owned()));
        }
        segments.push(segment);
    }

    let path = Path::new(relative);
    if path.is_absolute()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(CartridgeInstallError::UnsafeNitroPath(original.to_owned()));
    }

    Ok(segments.join("/"))
}

fn create_output_file(
    data_root: &Path,
    relative_path: &str,
) -> Result<PathBuf, CartridgeInstallError> {
    let mut current = data_root.to_path_buf();
    let segments: Vec<_> = relative_path.split('/').collect();
    for segment in &segments[..segments.len().saturating_sub(1)] {
        current.push(segment);
        match fs::create_dir(&current) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                let metadata = fs::symlink_metadata(&current)?;
                if metadata.file_type().is_symlink() || !metadata.is_dir() {
                    return Err(CartridgeInstallError::UnsafeNitroPath(
                        relative_path.to_owned(),
                    ));
                }
            }
            Err(error) => return Err(error.into()),
        }
    }
    let file_name = segments
        .last()
        .ok_or_else(|| CartridgeInstallError::UnsafeNitroPath(relative_path.to_owned()))?;
    current.push(file_name);
    Ok(current)
}

fn write_manifest(
    staging_directory: &Path,
    manifest: &CacheManifest,
) -> Result<(), CartridgeInstallError> {
    let mut text = String::new();
    writeln!(&mut text, "ARKEON_DATA_CACHE\t{CACHE_FORMAT_VERSION}")
        .expect("String writes are infallible");
    writeln!(&mut text, "game_code\t{}", manifest.game_code).expect("String writes are infallible");
    writeln!(&mut text, "revision\t{}", manifest.revision).expect("String writes are infallible");
    writeln!(&mut text, "image_size\t{}", manifest.image_size)
        .expect("String writes are infallible");
    writeln!(&mut text, "image_sha1\t{}", manifest.image_digest.to_hex())
        .expect("String writes are infallible");
    writeln!(&mut text, "file_count\t{}", manifest.entries.len())
        .expect("String writes are infallible");
    writeln!(&mut text, "total_bytes\t{}", manifest.total_bytes)
        .expect("String writes are infallible");

    writeln!(&mut text, "overlay_count\t{}", manifest.overlays.len())
        .expect("String writes are infallible");

    for entry in &manifest.entries {
        writeln!(
            &mut text,
            "file\t{}\t{}\t{}\t{}",
            entry.file_id,
            entry.size,
            entry.digest.to_hex(),
            encode_hex(entry.relative_path.as_bytes())
        )
        .expect("String writes are infallible");
    }

    for overlay in &manifest.overlays {
        let entry = overlay.entry;
        writeln!(
            &mut text,
            "overlay\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            overlay.processor,
            entry.id,
            entry.ram_address,
            entry.ram_size,
            entry.bss_size,
            entry.static_init_start,
            entry.static_init_end,
            entry.file_id,
            entry.compressed_size,
            entry.flags
        )
        .expect("String writes are infallible");
    }
    if u64::try_from(text.len()).map_or(true, |size| size > MAX_MANIFEST_BYTES) {
        return Err(CartridgeInstallError::ManifestTooLarge(text.len()));
    }

    let manifest_path = staging_directory.join(MANIFEST_FILE_NAME);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(manifest_path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    Ok(())
}

fn verify_existing_cache(
    cache_directory: &Path,
    game_code: &str,
    revision: u8,
    image_size: u64,
    image_digest: Sha1Digest,
    expected_overlays: &[OverlayInventoryEntry],
) -> Result<(usize, u64, usize), CartridgeInstallError> {
    let root_metadata = fs::symlink_metadata(cache_directory)?;
    if root_metadata.file_type().is_symlink() || !root_metadata.is_dir() {
        return Err(CartridgeInstallError::InvalidExistingCache(
            "o diretório raiz não é um diretório regular".to_owned(),
        ));
    }

    let manifest_path = cache_directory.join(MANIFEST_FILE_NAME);
    let manifest_metadata = fs::symlink_metadata(&manifest_path).map_err(|error| {
        CartridgeInstallError::InvalidExistingCache(format!(
            "manifesto ausente ou inacessível: {error}"
        ))
    })?;
    if manifest_metadata.file_type().is_symlink()
        || !manifest_metadata.is_file()
        || manifest_metadata.len() > MAX_MANIFEST_BYTES
    {
        return Err(CartridgeInstallError::InvalidExistingCache(
            "manifesto não é um arquivo regular ou excede o limite".to_owned(),
        ));
    }

    let text = fs::read_to_string(&manifest_path).map_err(|error| {
        CartridgeInstallError::InvalidExistingCache(format!("manifesto inválido: {error}"))
    })?;
    let manifest = parse_manifest(&text)?;

    if manifest.game_code != game_code
        || manifest.revision != revision
        || manifest.image_size != image_size
        || manifest.image_digest != image_digest
    {
        return Err(CartridgeInstallError::InvalidExistingCache(
            "identidade da imagem não corresponde ao cache".to_owned(),
        ));
    }
    if manifest.overlays != expected_overlays {
        return Err(CartridgeInstallError::InvalidExistingCache(
            "o catálogo de overlays difere das tabelas do cartucho selecionado".to_owned(),
        ));
    }

    let data_root = cache_directory.join("data");
    let data_metadata = fs::symlink_metadata(&data_root).map_err(|error| {
        CartridgeInstallError::InvalidExistingCache(format!("pasta data ausente: {error}"))
    })?;
    if data_metadata.file_type().is_symlink() || !data_metadata.is_dir() {
        return Err(CartridgeInstallError::InvalidExistingCache(
            "pasta data não é um diretório regular".to_owned(),
        ));
    }

    let mut expected_paths = BTreeSet::new();
    let mut seen_ids = BTreeSet::new();
    let mut total_bytes = 0_u64;
    for entry in &manifest.entries {
        validate_relative_manifest_path(&entry.relative_path)?;
        if !expected_paths.insert(entry.relative_path.clone()) || !seen_ids.insert(entry.file_id) {
            return Err(CartridgeInstallError::InvalidExistingCache(
                "manifesto contém IDs ou caminhos duplicados".to_owned(),
            ));
        }
        total_bytes = total_bytes
            .checked_add(entry.size)
            .ok_or(CartridgeInstallError::TotalSizeOverflow)?;

        let file_path = existing_regular_file_path(&data_root, &entry.relative_path)?;
        let metadata = fs::metadata(&file_path)?;
        if metadata.len() != entry.size {
            return Err(CartridgeInstallError::InvalidExistingCache(format!(
                "tamanho divergente em {}",
                entry.relative_path
            )));
        }
        let digest = hash_file(&file_path)?;
        if digest != entry.digest {
            return Err(CartridgeInstallError::InvalidExistingCache(format!(
                "digest divergente em {}",
                entry.relative_path
            )));
        }
    }

    let actual_paths = collect_regular_files(&data_root, &data_root)?;
    if actual_paths != expected_paths {
        return Err(CartridgeInstallError::InvalidExistingCache(
            "o conteúdo da pasta data difere da lista do manifesto".to_owned(),
        ));
    }
    if manifest.total_bytes != total_bytes {
        return Err(CartridgeInstallError::InvalidExistingCache(
            "tamanho total não corresponde às entradas do manifesto".to_owned(),
        ));
    }

    Ok((manifest.entries.len(), total_bytes, manifest.overlays.len()))
}

fn parse_manifest(text: &str) -> Result<CacheManifest, CartridgeInstallError> {
    let mut lines = text.lines();
    let expected_header = format!("ARKEON_DATA_CACHE\t{CACHE_FORMAT_VERSION}");
    if lines.next() != Some(expected_header.as_str()) {
        return Err(CartridgeInstallError::InvalidExistingCache(
            "versão do manifesto não suportada".to_owned(),
        ));
    }
    let game_code = take_manifest_value(&mut lines, "game_code")?.to_owned();
    if game_code.len() != 4 || !game_code.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return Err(CartridgeInstallError::InvalidExistingCache(
            "código de jogo inválido no manifesto".to_owned(),
        ));
    }
    let revision = parse_manifest_number(take_manifest_value(&mut lines, "revision")?, "revision")?;
    let revision = u8::try_from(revision).map_err(|_| {
        CartridgeInstallError::InvalidExistingCache("revision fora do limite".to_owned())
    })?;
    let image_size =
        parse_manifest_number(take_manifest_value(&mut lines, "image_size")?, "image_size")?;
    let image_digest = Sha1Digest::from_hex(take_manifest_value(&mut lines, "image_sha1")?)
        .ok_or_else(|| {
            CartridgeInstallError::InvalidExistingCache("SHA-1 do manifesto inválido".to_owned())
        })?;
    let file_count =
        parse_manifest_number(take_manifest_value(&mut lines, "file_count")?, "file_count")?;
    let file_count = usize::try_from(file_count).map_err(|_| {
        CartridgeInstallError::InvalidExistingCache("file_count fora do limite".to_owned())
    })?;
    if file_count > MAX_CACHE_ENTRIES {
        return Err(CartridgeInstallError::InvalidExistingCache(
            "file_count excede o limite FAT".to_owned(),
        ));
    }
    let total_bytes = parse_manifest_number(
        take_manifest_value(&mut lines, "total_bytes")?,
        "total_bytes",
    )?;
    let overlay_count = parse_manifest_number(
        take_manifest_value(&mut lines, "overlay_count")?,
        "overlay_count",
    )?;
    let overlay_count = usize::try_from(overlay_count).map_err(|_| {
        CartridgeInstallError::InvalidExistingCache("overlay_count fora do limite".to_owned())
    })?;
    if overlay_count > MAX_OVERLAY_ENTRIES {
        return Err(CartridgeInstallError::InvalidExistingCache(
            "overlay_count excede o limite de tabelas NDS".to_owned(),
        ));
    }

    let mut entries = Vec::with_capacity(file_count);
    for _ in 0..file_count {
        let line = lines.next().ok_or_else(|| {
            CartridgeInstallError::InvalidExistingCache(
                "manifesto termina antes das entradas declaradas".to_owned(),
            )
        })?;
        let fields: Vec<_> = line.split('\t').collect();
        if fields.len() != 5 || fields[0] != "file" {
            return Err(CartridgeInstallError::InvalidExistingCache(
                "linha de arquivo malformada".to_owned(),
            ));
        }
        let file_id = parse_manifest_number(fields[1], "file_id")?;
        let file_id = u16::try_from(file_id).map_err(|_| {
            CartridgeInstallError::InvalidExistingCache("file_id fora do limite".to_owned())
        })?;
        let size = parse_manifest_number(fields[2], "file_size")?;
        let digest = Sha1Digest::from_hex(fields[3]).ok_or_else(|| {
            CartridgeInstallError::InvalidExistingCache("digest de arquivo inválido".to_owned())
        })?;
        let decoded_path = decode_hex(fields[4])?;
        let relative_path = String::from_utf8(decoded_path).map_err(|_| {
            CartridgeInstallError::InvalidExistingCache("caminho não é UTF-8".to_owned())
        })?;
        entries.push(ManifestEntry {
            file_id,
            size,
            digest,
            relative_path,
        });
    }

    let mut overlays = Vec::with_capacity(overlay_count);
    let mut seen_overlay_ids = BTreeSet::new();
    for _ in 0..overlay_count {
        let line = lines.next().ok_or_else(|| {
            CartridgeInstallError::InvalidExistingCache(
                "manifesto termina antes dos overlays declarados".to_owned(),
            )
        })?;
        let fields: Vec<_> = line.split('\t').collect();
        if fields.len() != 11 || fields[0] != "overlay" {
            return Err(CartridgeInstallError::InvalidExistingCache(
                "linha de overlay malformada".to_owned(),
            ));
        }
        let processor = match fields[1] {
            "ARM9" => OverlayProcessor::Arm9,
            "ARM7" => OverlayProcessor::Arm7,
            _ => {
                return Err(CartridgeInstallError::InvalidExistingCache(
                    "processador de overlay inválido".to_owned(),
                ));
            }
        };
        let parse_u32 = |field_index: usize, field_name: &str| {
            let parsed = parse_manifest_number(fields[field_index], field_name)?;
            u32::try_from(parsed).map_err(|_| {
                CartridgeInstallError::InvalidExistingCache(format!(
                    "{field_name} excede u32 no catálogo de overlays"
                ))
            })
        };
        let id = parse_u32(2, "overlay_id")?;
        let ram_address = parse_u32(3, "ram_address")?;
        let ram_size = parse_u32(4, "ram_size")?;
        let bss_size = parse_u32(5, "bss_size")?;
        let static_init_start = parse_u32(6, "static_init_start")?;
        let static_init_end = parse_u32(7, "static_init_end")?;
        let file_id = parse_u32(8, "file_id")?;
        let compressed_size = parse_u32(9, "compressed_size")?;
        let flags =
            u8::try_from(parse_manifest_number(fields[10], "overlay_flags")?).map_err(|_| {
                CartridgeInstallError::InvalidExistingCache(
                    "flags fora do intervalo de byte no catálogo de overlays".to_owned(),
                )
            })?;
        let processor_key = match processor {
            OverlayProcessor::Arm9 => 0_u8,
            OverlayProcessor::Arm7 => 1_u8,
        };
        if !seen_overlay_ids.insert((processor_key, id)) {
            return Err(CartridgeInstallError::InvalidExistingCache(
                "ID de overlay duplicado para o mesmo processador".to_owned(),
            ));
        }
        let entry = NdsOverlayEntry {
            id,
            ram_address,
            ram_size,
            bss_size,
            static_init_start,
            static_init_end,
            file_id,
            compressed_size,
            flags,
        };
        if entry.ram_end().is_none() {
            return Err(CartridgeInstallError::InvalidExistingCache(
                "região RAM de overlay transborda u32".to_owned(),
            ));
        }
        let file_entry = entries
            .iter()
            .find(|file| u32::from(file.file_id) == file_id)
            .ok_or_else(|| {
                CartridgeInstallError::InvalidExistingCache(
                    "overlay referencia File ID ausente no manifesto FAT".to_owned(),
                )
            })?;
        let stored_size = if entry.is_compressed() {
            entry.compressed_size
        } else {
            entry.ram_size
        };
        if u64::from(stored_size) > file_entry.size {
            return Err(CartridgeInstallError::InvalidExistingCache(
                "payload de overlay excede o arquivo FAT catalogado".to_owned(),
            ));
        }
        overlays.push(OverlayInventoryEntry { processor, entry });
    }

    if lines.next().is_some() {
        return Err(CartridgeInstallError::InvalidExistingCache(
            "manifesto contém linhas extras".to_owned(),
        ));
    }

    Ok(CacheManifest {
        game_code,
        revision,
        image_size,
        image_digest,
        total_bytes,
        entries,
        overlays,
    })
}

fn take_manifest_value<'a>(
    lines: &mut impl Iterator<Item = &'a str>,
    expected_key: &str,
) -> Result<&'a str, CartridgeInstallError> {
    let line = lines.next().ok_or_else(|| {
        CartridgeInstallError::InvalidExistingCache(format!(
            "campo ausente no manifesto: {expected_key}"
        ))
    })?;
    let (key, value) = line.split_once('\t').ok_or_else(|| {
        CartridgeInstallError::InvalidExistingCache("campo malformado no manifesto".to_owned())
    })?;
    if key != expected_key || value.contains('\t') {
        return Err(CartridgeInstallError::InvalidExistingCache(format!(
            "campo inesperado no manifesto: {expected_key}"
        )));
    }
    Ok(value)
}

fn parse_manifest_number(value: &str, field: &str) -> Result<u64, CartridgeInstallError> {
    value.parse::<u64>().map_err(|_| {
        CartridgeInstallError::InvalidExistingCache(format!(
            "valor numérico inválido no manifesto: {field}"
        ))
    })
}

fn validate_relative_manifest_path(path: &str) -> Result<(), CartridgeInstallError> {
    if safe_relative_nitro_path(path)? != path {
        return Err(CartridgeInstallError::UnsafeNitroPath(path.to_owned()));
    }
    Ok(())
}

fn existing_regular_file_path(
    root: &Path,
    relative_path: &str,
) -> Result<PathBuf, CartridgeInstallError> {
    let mut current = root.to_path_buf();
    let segments: Vec<_> = relative_path.split('/').collect();
    for (index, segment) in segments.iter().enumerate() {
        current.push(segment);
        let metadata = fs::symlink_metadata(&current).map_err(|error| {
            CartridgeInstallError::InvalidExistingCache(format!(
                "arquivo ausente em {relative_path}: {error}"
            ))
        })?;
        if metadata.file_type().is_symlink() {
            return Err(CartridgeInstallError::InvalidExistingCache(format!(
                "link simbólico em {relative_path}"
            )));
        }
        if index + 1 == segments.len() {
            if !metadata.is_file() {
                return Err(CartridgeInstallError::InvalidExistingCache(format!(
                    "entrada não é arquivo regular: {relative_path}"
                )));
            }
        } else if !metadata.is_dir() {
            return Err(CartridgeInstallError::InvalidExistingCache(format!(
                "componente não é diretório regular: {relative_path}"
            )));
        }
    }
    Ok(current)
}

fn collect_regular_files(
    root: &Path,
    current: &Path,
) -> Result<BTreeSet<String>, CartridgeInstallError> {
    let mut files = BTreeSet::new();
    for entry in fs::read_dir(current)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            return Err(CartridgeInstallError::InvalidExistingCache(
                "link simbólico encontrado na pasta data".to_owned(),
            ));
        }
        let path = entry.path();
        if file_type.is_dir() {
            files.extend(collect_regular_files(root, &path)?);
        } else if file_type.is_file() {
            let relative = path
                .strip_prefix(root)
                .map_err(|_| {
                    CartridgeInstallError::InvalidExistingCache(
                        "caminho saiu da pasta data".to_owned(),
                    )
                })?
                .to_str()
                .ok_or_else(|| {
                    CartridgeInstallError::InvalidExistingCache(
                        "nome de arquivo não é UTF-8".to_owned(),
                    )
                })?
                .replace(std::path::MAIN_SEPARATOR, "/");
            files.insert(relative);
        } else {
            return Err(CartridgeInstallError::InvalidExistingCache(
                "tipo de entrada inesperado na pasta data".to_owned(),
            ));
        }
    }
    Ok(files)
}

fn hash_file(path: &Path) -> Result<Sha1Digest, CartridgeInstallError> {
    let mut file = File::open(path)?;
    let mut hasher = Sha1Hasher::new();
    let mut buffer = [0_u8; COPY_BUFFER_BYTES];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(hasher.finish())
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(char::from(HEX[usize::from(byte >> 4)]));
        output.push(char::from(HEX[usize::from(byte & 0x0F)]));
    }
    output
}

fn decode_hex(value: &str) -> Result<Vec<u8>, CartridgeInstallError> {
    if !value.len().is_multiple_of(2) {
        return Err(CartridgeInstallError::InvalidExistingCache(
            "caminho hexadecimal com comprimento ímpar".to_owned(),
        ));
    }
    let (pairs, remainder) = value.as_bytes().as_chunks::<2>();
    if !remainder.is_empty() {
        return Err(CartridgeInstallError::InvalidExistingCache(
            "caminho hexadecimal com comprimento ímpar".to_owned(),
        ));
    }
    let mut output = Vec::with_capacity(pairs.len());
    for pair in pairs {
        let high = decode_hex_nibble(pair[0]).ok_or_else(|| {
            CartridgeInstallError::InvalidExistingCache("caminho hexadecimal inválido".to_owned())
        })?;
        let low = decode_hex_nibble(pair[1]).ok_or_else(|| {
            CartridgeInstallError::InvalidExistingCache("caminho hexadecimal inválido".to_owned())
        })?;
        output.push((high << 4) | low);
    }
    Ok(output)
}

fn decode_hex_nibble(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Cursor;

    use arkeon_cartridge::crc16_nintendo_ds;

    use super::{CartridgeInstallError, install_platinum_data};

    fn write_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn write_overlay_entry(
        image: &mut [u8],
        offset: usize,
        id: u32,
        ram_address: u32,
        ram_size: u32,
        bss_size: u32,
        file_id: u32,
    ) {
        write_u32(image, offset, id);
        write_u32(image, offset + 4, ram_address);
        write_u32(image, offset + 8, ram_size);
        write_u32(image, offset + 12, bss_size);
        write_u32(image, offset + 16, 0);
        write_u32(image, offset + 20, 0);
        write_u32(image, offset + 24, file_id);
        write_u32(image, offset + 28, 0);
    }

    fn synthetic_platinum_rom() -> Vec<u8> {
        const FNT_OFFSET: usize = 0x200;
        const FNT_SIZE: usize = 20;
        const FAT_OFFSET: usize = 0x214;
        const FAT_SIZE: usize = 32;
        const ARM9_OVERLAY_TABLE: usize = 0x240;
        const ARM7_OVERLAY_TABLE: usize = 0x260;
        const DATA_OFFSET: usize = 0x280;
        const DATA_END: usize = 0x28C;

        let mut image = vec![0_u8; DATA_END];
        image[..10].copy_from_slice(b"POKEMON PL");
        image[0x0C..0x10].copy_from_slice(b"CPUE");
        image[0x10..0x12].copy_from_slice(b"01");
        image[0x14] = 10;
        image[0x1E] = 1;
        write_u32(&mut image, 0x20, 0x160);
        write_u32(&mut image, 0x24, 0x0200_0000);
        write_u32(&mut image, 0x28, 0x0200_0000);
        write_u32(&mut image, 0x2C, 0x20);
        write_u32(&mut image, 0x30, 0x180);
        write_u32(&mut image, 0x34, 0x0238_0000);
        write_u32(&mut image, 0x38, 0x0238_0000);
        write_u32(&mut image, 0x3C, 0x20);
        write_u32(&mut image, 0x40, FNT_OFFSET as u32);
        write_u32(&mut image, 0x44, FNT_SIZE as u32);
        write_u32(&mut image, 0x48, FAT_OFFSET as u32);
        write_u32(&mut image, 0x4C, FAT_SIZE as u32);
        write_u32(&mut image, 0x50, ARM9_OVERLAY_TABLE as u32);
        write_u32(&mut image, 0x54, 32);
        write_u32(&mut image, 0x58, ARM7_OVERLAY_TABLE as u32);
        write_u32(&mut image, 0x5C, 32);
        write_u32(&mut image, 0x80, DATA_END as u32);

        // Diretório raiz com um arquivo; os demais IDs FAT ficam sem nome.
        write_u32(&mut image, FNT_OFFSET, 8);
        write_u16(&mut image, FNT_OFFSET + 4, 0);
        write_u16(&mut image, FNT_OFFSET + 6, 1);
        image[FNT_OFFSET + 8..FNT_OFFSET + 20].copy_from_slice(&[
            10, b's', b'a', b'm', b'p', b'l', b'e', b'.', b'b', b'i', b'n', 0,
        ]);

        write_u32(&mut image, FAT_OFFSET, DATA_OFFSET as u32);
        write_u32(&mut image, FAT_OFFSET + 4, (DATA_OFFSET + 4) as u32);
        write_u32(&mut image, FAT_OFFSET + 8, (DATA_OFFSET + 4) as u32);
        write_u32(&mut image, FAT_OFFSET + 12, (DATA_OFFSET + 4) as u32);
        write_u32(&mut image, FAT_OFFSET + 16, (DATA_OFFSET + 4) as u32);
        write_u32(&mut image, FAT_OFFSET + 20, (DATA_OFFSET + 8) as u32);
        write_u32(&mut image, FAT_OFFSET + 24, (DATA_OFFSET + 8) as u32);
        write_u32(&mut image, FAT_OFFSET + 28, DATA_END as u32);
        image[DATA_OFFSET..DATA_OFFSET + 4].copy_from_slice(b"DATA");
        image[DATA_OFFSET + 4..DATA_OFFSET + 8].copy_from_slice(b"OVL9");
        image[DATA_OFFSET + 8..DATA_END].copy_from_slice(b"OVL7");

        write_overlay_entry(&mut image, ARM9_OVERLAY_TABLE, 5, 0x0220_0000, 4, 4, 2);
        write_overlay_entry(&mut image, ARM7_OVERLAY_TABLE, 9, 0x0238_0000, 4, 0, 3);

        let crc = crc16_nintendo_ds(&image[..0x15E]);
        write_u16(&mut image, 0x15E, crc);
        image
    }

    struct TestDirectory(std::path::PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let sequence = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "arkeon-install-test-{}-{sequence}",
                std::process::id()
            ));
            fs::create_dir(&path).expect("diretório temporário exclusivo");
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
    fn extracts_named_and_unlisted_fat_files_into_a_versioned_cache() {
        let directory = TestDirectory::new();
        let mut progress_events = 0;
        let report = install_platinum_data(
            Cursor::new(synthetic_platinum_rom()),
            directory.path(),
            &[],
            |_| {
                progress_events += 1;
                true
            },
        )
        .expect("extração sintética");

        assert_eq!(report.game_code, "CPUE");
        assert_eq!(report.revision, 1);
        assert_eq!(report.files, 4);
        assert_eq!(report.bytes, 12);
        assert_eq!(report.overlays, 2);
        assert!(!report.reused_existing_cache);
        assert!(progress_events >= 3);
        assert_eq!(
            fs::read(report.data_root.join("sample.bin")).expect("arquivo nomeado"),
            b"DATA"
        );
        assert_eq!(
            fs::read(report.data_root.join("_fat/00001.bin")).expect("arquivo vazio"),
            b""
        );
        assert_eq!(
            fs::read(report.data_root.join("_fat/00002.bin")).expect("payload ARM9 preservado"),
            b"OVL9"
        );
        assert_eq!(
            fs::read(report.data_root.join("_fat/00003.bin")).expect("payload ARM7 preservado"),
            b"OVL7"
        );
        let manifest = fs::read_to_string(report.cache_directory.join("arkeon-data-cache.tsv"))
            .expect("manifesto com catálogo");
        assert!(manifest.contains("overlay_count\t2"));
        assert!(manifest.contains("overlay\tARM9\t5\t35651584\t4\t4\t0\t0\t2\t0\t0"));
        assert!(manifest.contains("overlay\tARM7\t9\t37224448\t4\t0\t0\t0\t3\t0\t0"));
    }

    #[test]
    fn reuses_only_a_cache_whose_manifest_and_file_hashes_match() {
        let directory = TestDirectory::new();
        let rom = synthetic_platinum_rom();
        let first =
            install_platinum_data(Cursor::new(rom.clone()), directory.path(), &[], |_| true)
                .expect("primeira extração");
        let second = install_platinum_data(Cursor::new(rom), directory.path(), &[], |_| true)
            .expect("reutilização da cache");
        assert!(!first.reused_existing_cache);
        assert!(second.reused_existing_cache);

        fs::write(first.data_root.join("sample.bin"), b"EVIL").expect("alterar arquivo local");
        let error = install_platinum_data(
            Cursor::new(synthetic_platinum_rom()),
            directory.path(),
            &[],
            |_| true,
        )
        .expect_err("cache alterada deve ser recusada");
        assert!(matches!(
            error,
            CartridgeInstallError::InvalidExistingCache(_)
        ));
    }

    #[test]
    fn refuses_a_cache_when_the_overlay_catalog_is_changed() {
        let directory = TestDirectory::new();
        let first = install_platinum_data(
            Cursor::new(synthetic_platinum_rom()),
            directory.path(),
            &[],
            |_| true,
        )
        .expect("primeira extração");
        let manifest_path = first.cache_directory.join("arkeon-data-cache.tsv");
        let manifest = fs::read_to_string(&manifest_path).expect("manifesto");
        let changed = manifest.replace("overlay\tARM9\t5\t35651584", "overlay\tARM9\t6\t35651584");
        assert_ne!(manifest, changed);
        fs::write(&manifest_path, changed).expect("alterar catálogo");

        let error = install_platinum_data(
            Cursor::new(synthetic_platinum_rom()),
            directory.path(),
            &[],
            |_| true,
        )
        .expect_err("catálogo incompatível não deve ser reutilizado");
        assert!(matches!(
            error,
            CartridgeInstallError::InvalidExistingCache(_)
        ));
    }

    #[test]
    fn cancellation_removes_the_partial_installation() {
        let directory = TestDirectory::new();
        let error = install_platinum_data(
            Cursor::new(synthetic_platinum_rom()),
            directory.path(),
            &[],
            |progress| progress.current_path.is_none(),
        )
        .expect_err("cancelamento durante a cópia");
        assert!(matches!(error, CartridgeInstallError::Cancelled));
        let remaining: Vec<_> = fs::read_dir(directory.path())
            .expect("listar raiz de cache")
            .map(|entry| entry.expect("entrada de cache").file_name())
            .collect();
        assert!(remaining.iter().all(|name| {
            !name.to_string_lossy().contains(".partial")
                && !name.to_string_lossy().starts_with("cache-v")
        }));
    }

    #[test]
    fn invalid_images_are_rejected_before_any_cache_is_published() {
        let directory = TestDirectory::new();
        let mut image = synthetic_platinum_rom();
        image[0x30] ^= 0x80;
        let error = install_platinum_data(Cursor::new(image), directory.path(), &[], |_| true)
            .expect_err("CRC inválido");
        assert!(matches!(
            error,
            CartridgeInstallError::InvalidCartridge {
                verdict: arkeon_cartridge::CartridgeVerdict::Damaged,
                ..
            }
        ));
        assert_eq!(
            fs::read_dir(directory.path())
                .expect("listar raiz de cache")
                .count(),
            0
        );
    }
}
