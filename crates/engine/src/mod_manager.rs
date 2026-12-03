//! Catálogo por perfil e operações locais para mods de dados do Arkeon.
//!
//! Mantém pacotes habilitados e desabilitados em árvores separadas. A ativação
//! move o diretório e atualiza o DataVfs, revertendo o movimento se a montagem
//! falhar. Não instala bibliotecas nativas nem executa código de mods.

use std::collections::BTreeSet;
use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::fs::{self, DirEntry, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::data_vfs::{DataVfs, DataVfsError};

/// Diretório dos mods carregados pelo perfil.
pub const ENABLED_MODS_DIRECTORY: &str = "enabled";
/// Diretório dos mods instalados, mas desativados.
pub const DISABLED_MODS_DIRECTORY: &str = "disabled";
/// Diretório temporário usado durante importações.
pub const MOD_STAGING_DIRECTORY: &str = ".staging";

static NEXT_STAGING_ID: AtomicU64 = AtomicU64::new(1);

/// Diretório temporário do sistema usado somente para preparar um ZIP antes
/// de delegar a troca à rotina transacional de atualização por pasta.
struct TemporaryArchiveDirectory(PathBuf);

impl TemporaryArchiveDirectory {
    fn create() -> io::Result<Self> {
        let parent = fs::canonicalize(std::env::temp_dir())?;
        loop {
            let sequence = NEXT_STAGING_ID.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!(
                "arkeon-mod-update-{}-{sequence}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TemporaryArchiveDirectory {
    fn drop(&mut self) {
        // A pasta contém apenas a extração temporária do pacote recebido.
        // A atualização persistente já foi copiada para o staging do perfil.
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Descrição validada de um mod de dados instalado no perfil.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledMod {
    /// Identificador portátil da pasta, único dentro do perfil.
    pub id: String,
    /// Nome de exibição vindo do manifesto ou do diretório.
    pub name: String,
    /// Prioridade usada pelo DataVfs para ordenar as camadas.
    pub priority: i32,
    /// Indica se o mod está na árvore habilitada.
    pub enabled: bool,
    /// Caminho canônico do diretório atualmente instalado.
    pub path: PathBuf,
}

/// Resultado de uma tentativa de ativar ou desativar um mod.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModToggleResult {
    /// O estado solicitado foi aplicado.
    Changed,
    /// O mod já estava no estado solicitado.
    Unchanged,
}

/// Resultado da desinstalação de um pacote local.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModRemovalResult {
    /// O pacote foi removido e a quarentena temporária foi apagada.
    Removed,
    /// O pacote saiu do catálogo, mas a limpeza da quarentena precisa ser repetida.
    CleanupPending {
        /// Pasta isolada que pode ser removida em uma tentativa posterior.
        quarantine_path: PathBuf,
        /// Motivo informado pelo sistema de arquivos.
        reason: String,
    },
}

/// Resultado da substituição de uma versão local de mod.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModUpdateResult {
    /// A nova versão foi instalada e a versão anterior foi apagada.
    Updated(InstalledMod),
    /// A nova versão está ativa, mas a pasta anterior aguarda limpeza.
    CleanupPending {
        /// Mod atualmente instalado após a atualização.
        installed: InstalledMod,
        /// Pasta isolada que contém a versão anterior.
        previous_version_path: PathBuf,
        /// Motivo informado pelo sistema de arquivos.
        reason: String,
    },
}

/// Erros do catálogo e do armazenamento de mods.
#[derive(Debug)]
pub enum ModManagerError {
    /// A raiz ou uma subpasta do armazenamento não é segura.
    InvalidStoreRoot(PathBuf),
    /// O identificador não atende ao formato portátil aceito.
    InvalidModId(String),
    /// Já existe um mod com esse identificador no perfil.
    DuplicateModId(String),
    /// Não existe um mod instalado com o identificador solicitado.
    ModNotFound(String),
    /// Um arquivo ou diretório especial não permitido foi encontrado.
    UnsafeEntry(PathBuf),
    /// O manifesto ou a estrutura do mod não passou na validação do DataVfs.
    InvalidMod {
        /// Identificador da pasta recusada.
        id: String,
        /// Motivo retornado pelo validador do DataVfs.
        reason: String,
    },
    /// Há um backup de atualização sem destino instalado; requer recuperação no próximo open.
    UpdateRecoveryRequired(PathBuf),
    /// A origem da importação sobrepõe a própria árvore do armazenamento.
    SourceOverlapsStore(PathBuf),
    /// A cópia importada não corresponde à árvore de origem.
    VerificationFailed(PathBuf),
    /// Falha de entrada/saída.
    Io {
        /// Ação que falhou.
        operation: &'static str,
        /// Caminho envolvido.
        path: PathBuf,
        /// Erro original do sistema de arquivos.
        source: io::Error,
    },
    /// O arquivo ZIP ou uma das entradas foi recusado pelo importador seguro.
    Archive {
        /// Caminho do arquivo de origem.
        path: PathBuf,
        /// Motivo legível da recusa ou falha de leitura.
        reason: String,
    },
    /// O DataVfs recusou a montagem ou desmontagem.
    DataVfs(DataVfsError),
    /// Uma operação falhou e também não foi possível restaurar o estado anterior.
    RollbackFailed {
        /// Operação cuja recuperação falhou.
        operation: &'static str,
        /// Caminho que precisava ser restaurado.
        path: PathBuf,
        /// Falha que iniciou a recuperação.
        primary: String,
        /// Falha ao restaurar o estado anterior.
        rollback: String,
    },
}

impl Display for ModManagerError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidStoreRoot(path) => write!(
                formatter,
                "raiz do gerenciador de mods inválida ou insegura: {}",
                path.display()
            ),
            Self::InvalidModId(id) => write!(formatter, "identificador de mod inválido: {id}"),
            Self::DuplicateModId(id) => {
                write!(
                    formatter,
                    "já existe um mod instalado com o identificador {id}"
                )
            }
            Self::ModNotFound(id) => write!(formatter, "mod instalado não encontrado: {id}"),
            Self::UnsafeEntry(path) => write!(
                formatter,
                "entrada de mod não permitida (link simbólico ou arquivo especial): {}",
                path.display()
            ),
            Self::InvalidMod { id, reason } => {
                write!(formatter, "mod {id} recusado pelo DataVfs: {reason}")
            }
            Self::UpdateRecoveryRequired(path) => write!(
                formatter,
                "atualização interrompida precisa ser recuperada ao reabrir o perfil: {}",
                path.display()
            ),
            Self::SourceOverlapsStore(path) => write!(
                formatter,
                "a origem da importação sobrepõe a árvore do perfil: {}",
                path.display()
            ),
            Self::VerificationFailed(path) => write!(
                formatter,
                "a cópia importada não corresponde à origem: {}",
                path.display()
            ),
            Self::Io {
                operation,
                path,
                source,
            } => write!(
                formatter,
                "{operation} em {} falhou: {source}",
                path.display()
            ),
            Self::Archive { path, reason } => write!(
                formatter,
                "pacote ZIP recusado em {}: {reason}",
                path.display()
            ),
            Self::DataVfs(error) => write!(formatter, "DataVfs: {error}"),
            Self::RollbackFailed {
                operation,
                path,
                primary,
                rollback,
            } => write!(
                formatter,
                "{operation} em {} falhou ({primary}) e a restauração também falhou ({rollback})",
                path.display()
            ),
        }
    }
}

impl Error for ModManagerError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::DataVfs(error) => Some(error),
            _ => None,
        }
    }
}

impl From<DataVfsError> for ModManagerError {
    fn from(error: DataVfsError) -> Self {
        Self::DataVfs(error)
    }
}

/// Armazenamento de mods de dados pertencente a um perfil de jogador.
#[derive(Debug, Clone)]
pub struct ModManager {
    root: PathBuf,
    enabled_root: PathBuf,
    disabled_root: PathBuf,
    staging_root: PathBuf,
}

impl ModManager {
    /// Abre ou cria o armazenamento privado de mods de um perfil.
    pub fn open(root: impl AsRef<Path>) -> Result<Self, ModManagerError> {
        let requested_root = root.as_ref();
        fs::create_dir_all(requested_root)
            .map_err(|error| io_error("criar raiz do perfil", requested_root, error))?;
        let root = fs::canonicalize(requested_root)
            .map_err(|error| io_error("canonicalizar raiz do perfil", requested_root, error))?;
        if !root.is_dir() {
            return Err(ModManagerError::InvalidStoreRoot(root));
        }

        let enabled_root = create_store_directory(&root, ENABLED_MODS_DIRECTORY)?;
        let disabled_root = create_store_directory(&root, DISABLED_MODS_DIRECTORY)?;
        let staging_root = create_store_directory(&root, MOD_STAGING_DIRECTORY)?;
        let manager = Self {
            root,
            enabled_root,
            disabled_root,
            staging_root,
        };
        manager.recover_interrupted_updates()?;
        Ok(manager)
    }

    /// Caminho canônico da raiz de mods do perfil.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Recupera transações de atualização interrompidas antes da abertura do perfil.
    ///
    /// Se o backup existe e o caminho original está vazio, a nova versão ainda
    /// não havia sido instalada: restaura o backup e descarta o staging novo.
    /// Se o caminho original existe e passa na validação, a troca foi concluída:
    /// mantém a nova versão e deixa o backup isolado para limpeza explícita.
    /// Se a validação falhar, restaura o backup anterior. O bucket
    /// (enabled/disabled) faz parte do nome para preservar o estado anterior.
    fn recover_interrupted_updates(&self) -> Result<usize, ModManagerError> {
        let mut recovered = 0;
        for entry in read_sorted_entries(&self.staging_root)? {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let Some((enabled, id, process_id, sequence)) = parse_update_backup_name(name) else {
                continue;
            };

            let backup_path = entry.path();
            let file_type = entry
                .file_type()
                .map_err(|error| io_error("inspecionar backup pendente", &backup_path, error))?;
            if file_type.is_symlink() || !file_type.is_dir() {
                return Err(ModManagerError::UnsafeEntry(backup_path));
            }
            let backup = fs::canonicalize(&backup_path)
                .map_err(|error| io_error("canonicalizar backup pendente", &backup_path, error))?;
            if !backup.starts_with(&self.staging_root) || !backup.is_dir() {
                return Err(ModManagerError::UnsafeEntry(backup));
            }

            let bucket = if enabled {
                &self.enabled_root
            } else {
                &self.disabled_root
            };
            let destination = bucket.join(&id);
            let staging = self
                .staging_root
                .join(format!("update-stage-{id}-{process_id}-{sequence}"));
            match fs::symlink_metadata(&destination) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    fs::rename(&backup, &destination).map_err(|error| {
                        io_error("restaurar versão interrompida", &destination, error)
                    })?;
                }
                Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                    return Err(ModManagerError::UnsafeEntry(destination));
                }
                Ok(_) => {
                    if inspect_mod(&id, &destination, enabled).is_ok() {
                        // O pacote novo está válido. O backup permanece isolado até
                        // cleanup_pending_updates conseguir apagá-lo com segurança.
                    } else {
                        match fs::symlink_metadata(&staging) {
                            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                            Ok(_) => return Err(ModManagerError::UnsafeEntry(staging)),
                            Err(error) => {
                                return Err(io_error(
                                    "verificar staging para recuperação",
                                    &staging,
                                    error,
                                ));
                            }
                        }
                        fs::rename(&destination, &staging).map_err(|error| {
                            io_error("isolar versão inválida da atualização", &staging, error)
                        })?;
                        if let Err(primary) = fs::rename(&backup, &destination) {
                            if let Err(rollback) = fs::rename(&staging, &destination) {
                                return Err(ModManagerError::RollbackFailed {
                                    operation: "restaurar atualização inválida",
                                    path: destination,
                                    primary: primary.to_string(),
                                    rollback: rollback.to_string(),
                                });
                            }
                            return Err(io_error(
                                "restaurar versão anterior após falha de validação",
                                &destination,
                                primary,
                            ));
                        }
                        let _ = fs::remove_dir_all(&staging);
                    }
                }
                Err(error) => {
                    return Err(io_error(
                        "verificar destino da atualização",
                        &destination,
                        error,
                    ));
                }
            }
            match fs::symlink_metadata(&staging) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                    return Err(ModManagerError::UnsafeEntry(staging));
                }
                Ok(_) => {
                    // Staging de uma atualização interrompida é descartável.
                    // Uma falha de limpeza não pode impedir a abertura do perfil.
                    let _ = fs::remove_dir_all(&staging);
                }
                Err(error) => {
                    return Err(io_error("verificar staging interrompido", &staging, error));
                }
            }
            recovered += 1;
        }
        Ok(recovered)
    }

    /// Examina as árvores habilitada/desabilitada e valida todos os manifestos.
    ///
    /// Entradas que não sejam diretórios são ignoradas. Links simbólicos,
    /// IDs repetidos e manifestos inválidos fazem a varredura falhar.
    pub fn scan(&self) -> Result<Vec<InstalledMod>, ModManagerError> {
        let mut ids = BTreeSet::new();
        let mut mods = Vec::new();
        self.scan_bucket(&self.enabled_root, true, &mut ids, &mut mods)?;
        self.scan_bucket(&self.disabled_root, false, &mut ids, &mut mods)?;
        mods.sort_by(|left, right| left.id.cmp(&right.id));
        Ok(mods)
    }

    /// Monta no DataVfs todos os mods que permanecem habilitados no perfil.
    ///
    /// A varredura valida todas as entradas antes da primeira montagem. Se uma
    /// raiz não puder ser montada, as raízes adicionadas por esta chamada são
    /// removidas em ordem inversa, preservando as camadas que já estavam no VFS.
    /// A ordem inicial é determinística pelo ID; a prioridade do manifesto
    /// continua sendo aplicada pelo próprio DataVfs.
    pub fn mount_enabled(&self, vfs: &mut DataVfs) -> Result<usize, ModManagerError> {
        let enabled = self
            .scan()?
            .into_iter()
            .filter(|installed| installed.enabled)
            .collect::<Vec<_>>();
        let mut mounted: Vec<PathBuf> = Vec::new();

        for installed in enabled {
            if let Err(primary) = vfs.add_mod_root(&installed.path) {
                for path in mounted.iter().rev() {
                    if let Err(rollback) = vfs.remove_mod_root(path) {
                        return Err(ModManagerError::RollbackFailed {
                            operation: "restaurar montagem dos mods do perfil",
                            path: path.clone(),
                            primary: primary.to_string(),
                            rollback: rollback.to_string(),
                        });
                    }
                }
                return Err(ModManagerError::DataVfs(primary));
            }
            mounted.push(installed.path);
        }

        Ok(mounted.len())
    }

    /// Desinstala um pacote do perfil sem deixar uma camada ativa no DataVfs.
    ///
    /// O pacote é primeiro desmontado (quando habilitado) e movido atomicamente
    /// para .staging. Só então a árvore em quarentena é apagada. Se a exclusão
    /// falhar, o pacote já não aparece no catálogo e o caminho é retornado para
    /// que cleanup_pending_removals possa repetir a limpeza com segurança.
    pub fn uninstall(
        &self,
        id: &str,
        vfs: &mut DataVfs,
    ) -> Result<ModRemovalResult, ModManagerError> {
        validate_mod_id(id)?;
        let installed = self
            .scan()?
            .into_iter()
            .find(|entry| entry.id == id)
            .ok_or_else(|| ModManagerError::ModNotFound(id.to_owned()))?;

        let quarantine = loop {
            let staging_id = NEXT_STAGING_ID.fetch_add(1, Ordering::Relaxed);
            let candidate = self.staging_root.join(format!(
                "uninstall-{id}-{}-{staging_id}",
                std::process::id()
            ));
            match fs::symlink_metadata(&candidate) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => break candidate,
                Ok(_) => continue,
                Err(error) => {
                    return Err(io_error("verificar pasta de quarentena", &candidate, error));
                }
            }
        };

        let was_mounted = if installed.enabled {
            vfs.remove_mod_root(&installed.path)?
        } else {
            false
        };

        if let Err(primary) = fs::rename(&installed.path, &quarantine) {
            if was_mounted && let Err(rollback) = vfs.add_mod_root(&installed.path) {
                return Err(ModManagerError::RollbackFailed {
                    operation: "desinstalar mod",
                    path: installed.path,
                    primary: primary.to_string(),
                    rollback: rollback.to_string(),
                });
            }
            return Err(io_error(
                "isolar pacote para desinstalação",
                &quarantine,
                primary,
            ));
        }

        match fs::remove_dir_all(&quarantine) {
            Ok(()) => Ok(ModRemovalResult::Removed),
            Err(error) => Ok(ModRemovalResult::CleanupPending {
                quarantine_path: quarantine,
                reason: error.to_string(),
            }),
        }
    }

    /// Repete a remoção de pastas deixadas em quarentena por desinstalações.
    ///
    /// Somente entradas de primeiro nível com o prefixo reservado
    /// "uninstall-" são consideradas. Pastas de importação incompleta não são
    /// tocadas por este método.
    pub fn cleanup_pending_removals(&self) -> Result<usize, ModManagerError> {
        let mut cleaned = 0;
        for entry in read_sorted_entries(&self.staging_root)? {
            let name = entry.file_name();
            if !name.to_string_lossy().starts_with("uninstall-") {
                continue;
            }
            let path = entry.path();
            let file_type = entry
                .file_type()
                .map_err(|error| io_error("inspecionar quarentena", &path, error))?;
            if file_type.is_symlink() || !file_type.is_dir() {
                return Err(ModManagerError::UnsafeEntry(path));
            }
            let canonical = fs::canonicalize(&path)
                .map_err(|error| io_error("canonicalizar quarentena", &path, error))?;
            if !canonical.starts_with(&self.staging_root) || !canonical.is_dir() {
                return Err(ModManagerError::UnsafeEntry(canonical));
            }
            fs::remove_dir_all(&canonical).map_err(|error| {
                io_error("limpar quarentena de desinstalação", &canonical, error)
            })?;
            cleaned += 1;
        }
        Ok(cleaned)
    }

    /// Importa um pacote ZIP comum, inicialmente desativado, sem executar código.
    ///
    /// O arquivo é extraído manualmente para .staging, submetido aos mesmos
    /// controles de estrutura e manifesto de uma pasta local e movido para
    /// disabled/<id> somente após a validação completa. O ZIP precisa conter a
    /// raiz do mod diretamente, não uma pasta externa envolvendo todo o pacote.
    pub fn install_from_archive(
        &self,
        source: impl AsRef<Path>,
        id: &str,
    ) -> Result<InstalledMod, ModManagerError> {
        validate_mod_id(id)?;
        let source_requested = source.as_ref();
        let metadata = fs::symlink_metadata(source_requested)
            .map_err(|error| io_error("localizar arquivo ZIP", source_requested, error))?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(ModManagerError::UnsafeEntry(source_requested.to_path_buf()));
        }
        let source = fs::canonicalize(source_requested)
            .map_err(|error| io_error("canonicalizar arquivo ZIP", source_requested, error))?;
        if source.starts_with(&self.root) {
            return Err(ModManagerError::SourceOverlapsStore(source));
        }
        if self.scan()?.iter().any(|installed| installed.id == id) {
            return Err(ModManagerError::DuplicateModId(id.to_owned()));
        }

        let staging_id = NEXT_STAGING_ID.fetch_add(1, Ordering::Relaxed);
        let staging = self
            .staging_root
            .join(format!("install-{}-{staging_id}", std::process::id()));
        fs::create_dir(&staging)
            .map_err(|error| io_error("criar staging para pacote ZIP", &staging, error))?;

        let destination = self.disabled_root.join(id);
        let result = (|| {
            crate::mod_archive::extract_zip_archive(&source, &staging).map_err(|error| {
                ModManagerError::Archive {
                    path: source.clone(),
                    reason: error.to_string(),
                }
            })?;
            inspect_mod(id, &staging, false)?;
            match fs::symlink_metadata(&destination) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Ok(_) => return Err(ModManagerError::DuplicateModId(id.to_owned())),
                Err(error) => {
                    return Err(io_error(
                        "verificar destino da importação ZIP",
                        &destination,
                        error,
                    ));
                }
            }
            fs::rename(&staging, &destination)
                .map_err(|error| io_error("finalizar importação ZIP", &destination, error))?;
            inspect_mod(id, &destination, false)
        })();

        if staging.exists() {
            let _ = fs::remove_dir_all(&staging);
        }
        result
    }

    /// Importa o conteúdo de uma pasta para o perfil, inicialmente desativado.
    /// Atualiza um mod instalado a partir de um pacote ZIP comum.
    ///
    /// A extração ocorre primeiro em um diretório temporário isolado do sistema.
    /// Em seguida, a árvore é entregue a update_from_folder, que faz a cópia
    /// verificada para o staging do perfil e executa a mesma troca transacional,
    /// preservando o estado enabled/disabled e o mount atual do DataVfs.
    /// O diretório temporário é removido quando a operação termina.
    ///
    /// O CRC do ZIP detecta corrupção durante a leitura, mas não autentica o
    /// autor nem a origem do pacote. Não há download nem execução de código.
    pub fn update_from_archive(
        &self,
        source: impl AsRef<Path>,
        id: &str,
        vfs: &mut DataVfs,
    ) -> Result<ModUpdateResult, ModManagerError> {
        validate_mod_id(id)?;
        let source_requested = source.as_ref();
        let metadata = fs::symlink_metadata(source_requested)
            .map_err(|error| io_error("localizar ZIP da atualização", source_requested, error))?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(ModManagerError::UnsafeEntry(source_requested.to_path_buf()));
        }
        let source = fs::canonicalize(source_requested).map_err(|error| {
            io_error("canonicalizar ZIP da atualização", source_requested, error)
        })?;
        if source.starts_with(&self.root) {
            return Err(ModManagerError::SourceOverlapsStore(source));
        }

        if !self.scan()?.iter().any(|installed| installed.id == id) {
            return Err(ModManagerError::ModNotFound(id.to_owned()));
        }

        let temporary = TemporaryArchiveDirectory::create().map_err(|error| {
            io_error(
                "criar diretório temporário da atualização ZIP",
                &std::env::temp_dir(),
                error,
            )
        })?;
        crate::mod_archive::extract_zip_archive(&source, temporary.path()).map_err(|error| {
            ModManagerError::Archive {
                path: source.clone(),
                reason: error.to_string(),
            }
        })?;

        self.update_from_folder(temporary.path(), id, vfs)
    }

    /// Substitui a versão instalada por uma pasta local validada.
    ///
    /// A nova árvore é copiada e verificada em staging antes de tocar na versão
    /// atual. A versão anterior é então renomeada para um backup no mesmo
    /// armazenamento, a nova pasta ocupa o caminho original e, se o mod já
    /// estava montado, o DataVfs recebe a nova camada. Qualquer falha antes da
    /// conclusão tenta restaurar a versão anterior e seu estado de montagem.
    ///
    /// Uma pasta de backup que não puder ser apagada não desfaz a atualização:
    /// retorna CleanupPending e pode ser removida por cleanup_pending_updates.
    /// Esta operação não baixa nem autentica pacotes remotos.
    pub fn update_from_folder(
        &self,
        source: impl AsRef<Path>,
        id: &str,
        vfs: &mut DataVfs,
    ) -> Result<ModUpdateResult, ModManagerError> {
        validate_mod_id(id)?;
        let source_requested = source.as_ref();
        let source = fs::canonicalize(source_requested)
            .map_err(|error| io_error("localizar pasta da atualização", source_requested, error))?;
        if !source.is_dir() {
            return Err(ModManagerError::InvalidStoreRoot(source));
        }
        if source.starts_with(&self.root) || self.root.starts_with(&source) {
            return Err(ModManagerError::SourceOverlapsStore(source));
        }

        let installed = self
            .scan()?
            .into_iter()
            .find(|entry| entry.id == id)
            .ok_or_else(|| ModManagerError::ModNotFound(id.to_owned()))?;
        let destination = installed.path.clone();

        let (staging, backup) = loop {
            let sequence = NEXT_STAGING_ID.fetch_add(1, Ordering::Relaxed);
            let suffix = format!("{}-{sequence}", std::process::id());
            let staging = self
                .staging_root
                .join(format!("update-stage-{id}-{suffix}"));
            let backup = self.staging_root.join(format!(
                "update-backup-{}-{id}-{suffix}",
                if installed.enabled {
                    "enabled"
                } else {
                    "disabled"
                }
            ));

            match fs::create_dir(&staging) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(io_error("criar staging da atualização", &staging, error));
                }
            }

            match fs::symlink_metadata(&backup) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    break (staging, backup);
                }
                Ok(_) => {
                    let _ = fs::remove_dir_all(&staging);
                }
                Err(error) => {
                    let _ = fs::remove_dir_all(&staging);
                    return Err(io_error("verificar backup da atualização", &backup, error));
                }
            }
        };

        let staged_mod = (|| {
            copy_directory_contents(&source, &staging)?;
            if !directories_match(&source, &staging)? {
                return Err(ModManagerError::VerificationFailed(staging.clone()));
            }
            inspect_mod(id, &staging, installed.enabled)
        })();
        let mut staged_mod = match staged_mod {
            Ok(mod_info) => mod_info,
            Err(error) => {
                let _ = fs::remove_dir_all(&staging);
                return Err(error);
            }
        };

        let was_mounted = if installed.enabled {
            match vfs.remove_mod_root(&destination) {
                Ok(was_mounted) => was_mounted,
                Err(error) => {
                    let _ = fs::remove_dir_all(&staging);
                    return Err(ModManagerError::DataVfs(error));
                }
            }
        } else {
            false
        };

        if let Err(primary) = fs::rename(&destination, &backup) {
            if was_mounted && let Err(rollback) = vfs.add_mod_root(&destination) {
                let _ = fs::remove_dir_all(&staging);
                return Err(ModManagerError::RollbackFailed {
                    operation: "atualizar mod",
                    path: destination,
                    primary: primary.to_string(),
                    rollback: rollback.to_string(),
                });
            }
            let _ = fs::remove_dir_all(&staging);
            return Err(io_error("isolar versão anterior do mod", &backup, primary));
        }

        if let Err(primary) = fs::rename(&staging, &destination) {
            if let Err(rollback) = fs::rename(&backup, &destination) {
                return Err(ModManagerError::RollbackFailed {
                    operation: "restaurar versão anterior do mod",
                    path: backup,
                    primary: primary.to_string(),
                    rollback: rollback.to_string(),
                });
            }
            if was_mounted && let Err(rollback) = vfs.add_mod_root(&destination) {
                return Err(ModManagerError::RollbackFailed {
                    operation: "remontar versão anterior do mod",
                    path: destination,
                    primary: primary.to_string(),
                    rollback: rollback.to_string(),
                });
            }
            let _ = fs::remove_dir_all(&staging);
            return Err(io_error(
                "instalar nova versão do mod",
                &destination,
                primary,
            ));
        }

        if was_mounted && let Err(primary) = vfs.add_mod_root(&destination) {
            if let Err(rollback) = fs::rename(&destination, &staging) {
                return Err(ModManagerError::RollbackFailed {
                    operation: "isolar versão nova após falha de montagem",
                    path: destination,
                    primary: primary.to_string(),
                    rollback: rollback.to_string(),
                });
            }
            if let Err(rollback) = fs::rename(&backup, &destination) {
                return Err(ModManagerError::RollbackFailed {
                    operation: "restaurar versão anterior após falha de montagem",
                    path: backup,
                    primary: primary.to_string(),
                    rollback: rollback.to_string(),
                });
            }
            if let Err(rollback) = vfs.add_mod_root(&destination) {
                return Err(ModManagerError::RollbackFailed {
                    operation: "remontar versão anterior após falha de montagem",
                    path: destination,
                    primary: primary.to_string(),
                    rollback: rollback.to_string(),
                });
            }
            let _ = fs::remove_dir_all(&staging);
            return Err(ModManagerError::DataVfs(primary));
        }

        staged_mod.path = destination;
        match fs::remove_dir_all(&backup) {
            Ok(()) => Ok(ModUpdateResult::Updated(staged_mod)),
            Err(error) => Ok(ModUpdateResult::CleanupPending {
                installed: staged_mod,
                previous_version_path: backup,
                reason: error.to_string(),
            }),
        }
    }

    /// Remove backups de atualizações já concluídas.
    ///
    /// O destino precisa existir e passar novamente pela validação do DataVfs.
    /// Se estiver ausente, o método preserva o backup e informa que a
    /// recuperação deve ocorrer reabrindo o perfil.
    pub fn cleanup_pending_updates(&self) -> Result<usize, ModManagerError> {
        let mut cleaned = 0;
        for entry in read_sorted_entries(&self.staging_root)? {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let Some((enabled, id, _, _)) = parse_update_backup_name(name) else {
                continue;
            };
            let path = entry.path();
            let file_type = entry
                .file_type()
                .map_err(|error| io_error("inspecionar backup de atualização", &path, error))?;
            if file_type.is_symlink() || !file_type.is_dir() {
                return Err(ModManagerError::UnsafeEntry(path));
            }
            let backup = fs::canonicalize(&path)
                .map_err(|error| io_error("canonicalizar backup", &path, error))?;
            if !backup.starts_with(&self.staging_root) || !backup.is_dir() {
                return Err(ModManagerError::UnsafeEntry(backup));
            }
            let bucket = if enabled {
                &self.enabled_root
            } else {
                &self.disabled_root
            };
            let destination = bucket.join(&id);
            match fs::symlink_metadata(&destination) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    return Err(ModManagerError::UpdateRecoveryRequired(backup));
                }
                Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                    return Err(ModManagerError::UnsafeEntry(destination));
                }
                Ok(_) => {
                    inspect_mod(&id, &destination, enabled)?;
                    fs::remove_dir_all(&backup).map_err(|error| {
                        io_error("limpar versão anterior do mod", &backup, error)
                    })?;
                    cleaned += 1;
                }
                Err(error) => {
                    return Err(io_error("verificar destino do backup", &destination, error));
                }
            }
        }
        Ok(cleaned)
    }

    /// Importa o conteúdo de uma pasta para o perfil, inicialmente desativado.
    ///
    /// A pasta é copiada para .staging, comparada recursivamente com a origem,
    /// validada pelo DataVfs e movida atomicamente para disabled/<id>.
    /// Links simbólicos e arquivos especiais são recusados.
    pub fn install_from_folder(
        &self,
        source: impl AsRef<Path>,
        id: &str,
    ) -> Result<InstalledMod, ModManagerError> {
        validate_mod_id(id)?;
        let source_requested = source.as_ref();
        let source = fs::canonicalize(source_requested)
            .map_err(|error| io_error("localizar pasta de origem", source_requested, error))?;
        if !source.is_dir() {
            return Err(ModManagerError::InvalidStoreRoot(source));
        }
        if source.starts_with(&self.root) || self.root.starts_with(&source) {
            return Err(ModManagerError::SourceOverlapsStore(source));
        }
        if self.scan()?.iter().any(|installed| installed.id == id) {
            return Err(ModManagerError::DuplicateModId(id.to_owned()));
        }

        let staging_id = NEXT_STAGING_ID.fetch_add(1, Ordering::Relaxed);
        let staging = self
            .staging_root
            .join(format!("install-{}-{staging_id}", std::process::id()));
        fs::create_dir(&staging)
            .map_err(|error| io_error("criar pasta temporária", &staging, error))?;

        let destination = self.disabled_root.join(id);
        let result = (|| {
            copy_directory_contents(&source, &staging)?;
            if !directories_match(&source, &staging)? {
                return Err(ModManagerError::VerificationFailed(staging.clone()));
            }
            inspect_mod(id, &staging, false)?;
            if destination.exists() {
                return Err(ModManagerError::DuplicateModId(id.to_owned()));
            }
            fs::rename(&staging, &destination)
                .map_err(|error| io_error("finalizar importação", &destination, error))?;
            inspect_mod(id, &destination, false)
        })();

        if staging.exists() {
            let _ = fs::remove_dir_all(&staging);
        }
        result
    }

    /// Ativa ou desativa um mod e mantém o DataVfs sincronizado com a mudança.
    ///
    /// Ativar move a pasta para enabled e só retorna sucesso depois de montá-la.
    /// Desativar desmonta primeiro e então move a pasta para disabled. Se o
    /// movimento ou a montagem falhar, a operação tenta restaurar o estado
    /// anterior; uma falha dupla é reportada como RollbackFailed.
    pub fn set_enabled(
        &self,
        id: &str,
        enabled: bool,
        vfs: &mut DataVfs,
    ) -> Result<ModToggleResult, ModManagerError> {
        validate_mod_id(id)?;
        let installed = self
            .scan()?
            .into_iter()
            .find(|entry| entry.id == id)
            .ok_or_else(|| ModManagerError::ModNotFound(id.to_owned()))?;
        if installed.enabled == enabled {
            return Ok(ModToggleResult::Unchanged);
        }

        let destination_root = if enabled {
            &self.enabled_root
        } else {
            &self.disabled_root
        };
        let destination = destination_root.join(id);
        if destination.exists() {
            return Err(ModManagerError::DuplicateModId(id.to_owned()));
        }
        let was_mounted = if enabled {
            false
        } else {
            vfs.remove_mod_root(&installed.path)?
        };

        if let Err(primary) = fs::rename(&installed.path, &destination) {
            if was_mounted && let Err(rollback) = vfs.add_mod_root(&installed.path) {
                return Err(ModManagerError::RollbackFailed {
                    operation: "desativar mod",
                    path: installed.path,
                    primary: primary.to_string(),
                    rollback: rollback.to_string(),
                });
            }
            return Err(io_error("mover mod entre estados", &destination, primary));
        }

        if enabled && let Err(primary) = vfs.add_mod_root(&destination) {
            if let Err(rollback) = fs::rename(&destination, &installed.path) {
                return Err(ModManagerError::RollbackFailed {
                    operation: "ativar mod",
                    path: destination,
                    primary: primary.to_string(),
                    rollback: rollback.to_string(),
                });
            }
            return Err(ModManagerError::DataVfs(primary));
        }
        Ok(ModToggleResult::Changed)
    }

    fn scan_bucket(
        &self,
        bucket: &Path,
        enabled: bool,
        ids: &mut BTreeSet<String>,
        output: &mut Vec<InstalledMod>,
    ) -> Result<(), ModManagerError> {
        for entry in read_sorted_entries(bucket)? {
            let path = entry.path();
            let file_type = entry
                .file_type()
                .map_err(|error| io_error("inspecionar entrada", &path, error))?;
            if file_type.is_symlink() {
                return Err(ModManagerError::UnsafeEntry(path));
            }
            if !file_type.is_dir() {
                continue;
            }
            let id = entry
                .file_name()
                .into_string()
                .map_err(|_| ModManagerError::InvalidModId(path.to_string_lossy().into_owned()))?;
            validate_mod_id(&id)?;
            if !ids.insert(id.clone()) {
                return Err(ModManagerError::DuplicateModId(id));
            }
            let canonical = fs::canonicalize(&path)
                .map_err(|error| io_error("canonicalizar diretório de mod", &path, error))?;
            if !canonical.starts_with(bucket) || !canonical.is_dir() {
                return Err(ModManagerError::UnsafeEntry(canonical));
            }
            output.push(inspect_mod(&id, &canonical, enabled)?);
        }
        Ok(())
    }
}

fn create_store_directory(root: &Path, name: &str) -> Result<PathBuf, ModManagerError> {
    let requested = root.join(name);
    fs::create_dir_all(&requested)
        .map_err(|error| io_error("criar subpasta do armazenamento", &requested, error))?;
    let canonical = fs::canonicalize(&requested)
        .map_err(|error| io_error("canonicalizar subpasta", &requested, error))?;
    if !canonical.starts_with(root) || !canonical.is_dir() {
        return Err(ModManagerError::InvalidStoreRoot(canonical));
    }
    Ok(canonical)
}

fn parse_update_backup_name(name: &str) -> Option<(bool, String, String, String)> {
    let remainder = name.strip_prefix("update-backup-")?;
    let (enabled, remainder) = if let Some(remainder) = remainder.strip_prefix("enabled-") {
        (true, remainder)
    } else {
        (false, remainder.strip_prefix("disabled-")?)
    };
    let (remainder, sequence) = remainder.rsplit_once('-')?;
    let (id, process_id) = remainder.rsplit_once('-')?;
    validate_mod_id(id).ok()?;
    if process_id.is_empty()
        || sequence.is_empty()
        || !process_id.bytes().all(|byte| byte.is_ascii_digit())
        || !sequence.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    Some((
        enabled,
        id.to_owned(),
        process_id.to_owned(),
        sequence.to_owned(),
    ))
}

fn validate_mod_id(id: &str) -> Result<(), ModManagerError> {
    let bytes = id.as_bytes();
    let valid_first = bytes
        .first()
        .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
    let valid_rest = bytes.iter().all(|byte| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-' || *byte == b'_'
    });
    if bytes.is_empty() || bytes.len() > 64 || !valid_first || !valid_rest {
        return Err(ModManagerError::InvalidModId(id.to_owned()));
    }
    Ok(())
}

fn inspect_mod(id: &str, path: &Path, enabled: bool) -> Result<InstalledMod, ModManagerError> {
    let mut validator = DataVfs::empty();
    validator
        .add_mod_root(path)
        .map_err(|error| ModManagerError::InvalidMod {
            id: id.to_owned(),
            reason: error.to_string(),
        })?;
    let Some((name, priority)) = validator.mods_in_load_order().into_iter().next() else {
        return Err(ModManagerError::InvalidMod {
            id: id.to_owned(),
            reason: "DataVfs não registrou a raiz validada".to_owned(),
        });
    };
    Ok(InstalledMod {
        id: id.to_owned(),
        name,
        priority,
        enabled,
        path: path.to_path_buf(),
    })
}

fn read_sorted_entries(directory: &Path) -> Result<Vec<DirEntry>, ModManagerError> {
    let entries =
        fs::read_dir(directory).map_err(|error| io_error("listar diretório", directory, error))?;
    let mut entries = entries
        .map(|entry| entry.map_err(|error| io_error("ler entrada", directory, error)))
        .collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(DirEntry::file_name);
    Ok(entries)
}

fn copy_directory_contents(source: &Path, destination: &Path) -> Result<(), ModManagerError> {
    for entry in read_sorted_entries(source)? {
        let source_path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|error| io_error("inspecionar arquivo de origem", &source_path, error))?;
        if file_type.is_symlink() {
            return Err(ModManagerError::UnsafeEntry(source_path));
        }
        let destination_path = destination.join(entry.file_name());
        if file_type.is_dir() {
            fs::create_dir(&destination_path).map_err(|error| {
                io_error(
                    "criar diretório durante a importação",
                    &destination_path,
                    error,
                )
            })?;
            copy_directory_contents(&source_path, &destination_path)?;
        } else if file_type.is_file() {
            fs::copy(&source_path, &destination_path).map_err(|error| {
                io_error(
                    "copiar arquivo durante a importação",
                    &destination_path,
                    error,
                )
            })?;
        } else {
            return Err(ModManagerError::UnsafeEntry(source_path));
        }
    }
    Ok(())
}

fn directories_match(source: &Path, copied: &Path) -> Result<bool, ModManagerError> {
    let source_entries = read_sorted_entries(source)?;
    let copied_entries = read_sorted_entries(copied)?;
    if source_entries.len() != copied_entries.len() {
        return Ok(false);
    }
    for (source_entry, copied_entry) in source_entries.iter().zip(&copied_entries) {
        if source_entry.file_name() != copied_entry.file_name() {
            return Ok(false);
        }
        let source_path = source_entry.path();
        let copied_path = copied_entry.path();
        let source_type = source_entry.file_type().map_err(|error| {
            io_error("inspecionar origem para verificação", &source_path, error)
        })?;
        let copied_type = copied_entry
            .file_type()
            .map_err(|error| io_error("inspecionar cópia para verificação", &copied_path, error))?;
        if source_type.is_symlink() || copied_type.is_symlink() {
            return Err(ModManagerError::UnsafeEntry(source_path));
        }
        if source_type.is_dir() != copied_type.is_dir()
            || source_type.is_file() != copied_type.is_file()
        {
            return Ok(false);
        }
        if source_type.is_dir() {
            if !directories_match(&source_path, &copied_path)? {
                return Ok(false);
            }
        } else if source_type.is_file() {
            if !files_match(&source_path, &copied_path)? {
                return Ok(false);
            }
        } else {
            return Err(ModManagerError::UnsafeEntry(source_path));
        }
    }
    Ok(true)
}

fn files_match(left: &Path, right: &Path) -> Result<bool, ModManagerError> {
    let mut left_file =
        File::open(left).map_err(|error| io_error("abrir origem para verificação", left, error))?;
    let mut right_file = File::open(right)
        .map_err(|error| io_error("abrir cópia para verificação", right, error))?;
    let mut left_buffer = [0_u8; 16 * 1024];
    let mut right_buffer = [0_u8; 16 * 1024];
    loop {
        let left_count = left_file
            .read(&mut left_buffer)
            .map_err(|error| io_error("ler origem para verificação", left, error))?;
        let right_count = right_file
            .read(&mut right_buffer)
            .map_err(|error| io_error("ler cópia para verificação", right, error))?;
        if left_count != right_count || left_buffer[..left_count] != right_buffer[..right_count] {
            return Ok(false);
        }
        if left_count == 0 {
            return Ok(true);
        }
    }
}

fn io_error(operation: &'static str, path: &Path, source: io::Error) -> ModManagerError {
    ModManagerError::Io {
        operation,
        path: path.to_path_buf(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Read;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::{
        DISABLED_MODS_DIRECTORY, MOD_STAGING_DIRECTORY, ModManager, ModManagerError,
        ModRemovalResult, ModToggleResult, ModUpdateResult,
    };
    use crate::data_vfs::{DataVfs, DataVfsError};

    static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(1);

    struct TestRoot(PathBuf);

    impl TestRoot {
        fn new(label: &str) -> Self {
            let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "arkeon-mod-manager-{label}-{}-{id}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("criar diretório temporário");
            Self(path)
        }
        fn path(&self) -> &Path {
            &self.0
        }
        fn write(&self, relative: &str, bytes: &[u8]) {
            let path = self.0.join(relative);
            fs::create_dir_all(path.parent().expect("diretório pai")).unwrap();
            fs::write(path, bytes).unwrap();
        }
    }

    impl Drop for TestRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn read_all(mut file: fs::File) -> Vec<u8> {
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        bytes
    }

    #[test]
    fn imports_a_folder_verified_and_disabled_then_enables_and_disables_it() {
        let profile = TestRoot::new("profile");
        let source = TestRoot::new("source");
        source.write("arkeon.mod", b"name = \"UI polish\"\npriority = 7\n");
        source.write("a/0/0/0", b"override-data");
        let manager = ModManager::open(profile.path()).unwrap();
        let mut vfs = DataVfs::empty();

        let installed = manager
            .install_from_folder(source.path(), "ui-polish")
            .unwrap();
        assert_eq!(installed.name, "UI polish");
        assert_eq!(installed.priority, 7);
        assert!(!installed.enabled);
        assert!(
            installed
                .path
                .starts_with(manager.root().join(DISABLED_MODS_DIRECTORY))
        );
        assert!(vfs.open_file("a/0/0/0").unwrap().is_none());

        assert_eq!(
            manager.set_enabled("ui-polish", true, &mut vfs).unwrap(),
            ModToggleResult::Changed
        );
        assert_eq!(
            read_all(vfs.open_file("a/0/0/0").unwrap().unwrap()),
            b"override-data"
        );
        assert!(manager.scan().unwrap()[0].enabled);

        assert_eq!(
            manager.set_enabled("ui-polish", false, &mut vfs).unwrap(),
            ModToggleResult::Changed
        );
        assert!(vfs.open_file("a/0/0/0").unwrap().is_none());
        assert!(!manager.scan().unwrap()[0].enabled);
    }

    #[test]
    fn uninstalling_an_enabled_mod_unmounts_it_before_removing_the_package() {
        let profile = TestRoot::new("profile-uninstall-enabled");
        let source = TestRoot::new("source-uninstall-enabled");
        source.write("arkeon.mod", b"name = Temporary\n");
        source.write("a/0/0/0", b"temporary-override");

        let manager = ModManager::open(profile.path()).unwrap();
        let mut vfs = DataVfs::empty();
        manager
            .install_from_folder(source.path(), "temporary")
            .unwrap();
        manager.set_enabled("temporary", true, &mut vfs).unwrap();
        assert_eq!(vfs.mod_count(), 1);
        assert_eq!(
            read_all(vfs.open_file("a/0/0/0").unwrap().unwrap()),
            b"temporary-override"
        );

        assert_eq!(
            manager.uninstall("temporary", &mut vfs).unwrap(),
            ModRemovalResult::Removed
        );
        assert!(manager.scan().unwrap().is_empty());
        assert_eq!(vfs.mod_count(), 0);
        assert!(vfs.open_file("a/0/0/0").unwrap().is_none());
        assert!(
            !manager
                .root()
                .join(super::ENABLED_MODS_DIRECTORY)
                .join("temporary")
                .exists()
        );
    }

    #[test]
    fn uninstalling_a_disabled_mod_removes_it_without_changing_the_vfs() {
        let profile = TestRoot::new("profile-uninstall-disabled");
        let source = TestRoot::new("source-uninstall-disabled");
        source.write("arkeon.mod", b"name = Disabled\n");

        let manager = ModManager::open(profile.path()).unwrap();
        let mut vfs = DataVfs::empty();
        manager
            .install_from_folder(source.path(), "disabled-mod")
            .unwrap();
        assert_eq!(vfs.mod_count(), 0);

        assert_eq!(
            manager.uninstall("disabled-mod", &mut vfs).unwrap(),
            ModRemovalResult::Removed
        );
        assert!(manager.scan().unwrap().is_empty());
        assert_eq!(vfs.mod_count(), 0);
    }

    #[test]
    fn cleanup_retries_only_quarantined_uninstalls() {
        let profile = TestRoot::new("profile-uninstall-cleanup");
        let manager = ModManager::open(profile.path()).unwrap();
        let pending = manager.staging_root.join("uninstall-old-123-1");
        let unrelated = manager.staging_root.join("install-old-123-2");
        fs::create_dir_all(&pending).unwrap();
        fs::create_dir_all(&unrelated).unwrap();
        fs::write(pending.join("partial.bin"), b"partial").unwrap();
        fs::write(unrelated.join("partial.bin"), b"keep").unwrap();

        assert_eq!(manager.cleanup_pending_removals().unwrap(), 1);
        assert!(!pending.exists());
        assert!(unrelated.exists());
    }

    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        use std::io::Write;
        use zip::write::SimpleFileOptions;
        use zip::{CompressionMethod, ZipWriter};

        let file = fs::File::create(path).unwrap();
        let mut writer = ZipWriter::new(file);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, bytes) in entries {
            writer.start_file(*name, options).unwrap();
            writer.write_all(bytes).unwrap();
        }
        writer.finish().unwrap();
    }

    #[test]
    fn update_from_archive_replaces_an_enabled_mod_without_losing_its_mount() {
        let profile = TestRoot::new("profile-update-archive-enabled");
        let initial_source = TestRoot::new("source-update-archive-enabled");
        let package = TestRoot::new("zip-update-archive-enabled");
        let archive_path = package.path().join("updated.zip");
        initial_source.write("arkeon.mod", b"name = Initial\npriority = 1\n");
        initial_source.write("a/0/0/0", b"old-zip-override");
        write_zip(
            &archive_path,
            &[
                ("arkeon.mod", b"name = \"Updated ZIP\"\npriority = 12\n"),
                ("a/0/0/0", b"new-zip-override"),
            ],
        );

        let manager = ModManager::open(profile.path()).unwrap();
        let mut vfs = DataVfs::empty();
        manager
            .install_from_folder(initial_source.path(), "archive-update")
            .unwrap();
        manager
            .set_enabled("archive-update", true, &mut vfs)
            .unwrap();

        let result = manager
            .update_from_archive(&archive_path, "archive-update", &mut vfs)
            .unwrap();
        let installed = match result {
            ModUpdateResult::Updated(installed) => installed,
            ModUpdateResult::CleanupPending { .. } => {
                panic!("o backup da versão anterior deveria ter sido removido")
            }
        };
        assert_eq!(installed.name, "Updated ZIP");
        assert_eq!(installed.priority, 12);
        assert!(installed.enabled);
        assert_eq!(
            read_all(vfs.open_file("a/0/0/0").unwrap().unwrap()),
            b"new-zip-override"
        );
        assert_eq!(
            vfs.mods_in_load_order(),
            vec![("Updated ZIP".to_owned(), 12)]
        );
        assert_eq!(manager.scan().unwrap(), vec![installed]);
        assert_eq!(manager.cleanup_pending_updates().unwrap(), 0);
    }

    #[test]
    fn update_from_archive_preserves_disabled_state() {
        let profile = TestRoot::new("profile-update-archive-disabled");
        let initial_source = TestRoot::new("source-update-archive-disabled");
        let package = TestRoot::new("zip-update-archive-disabled");
        let archive_path = package.path().join("updated.zip");
        initial_source.write("arkeon.mod", b"name = \"Old disabled\"\n");
        write_zip(
            &archive_path,
            &[
                ("arkeon.mod", b"name = \"New disabled\"\npriority = -3\n"),
                ("a/0/0/0", b"not-mounted"),
            ],
        );

        let manager = ModManager::open(profile.path()).unwrap();
        let mut vfs = DataVfs::empty();
        manager
            .install_from_folder(initial_source.path(), "disabled-archive")
            .unwrap();

        let result = manager
            .update_from_archive(&archive_path, "disabled-archive", &mut vfs)
            .unwrap();
        let installed = match result {
            ModUpdateResult::Updated(installed) => installed,
            ModUpdateResult::CleanupPending { .. } => {
                panic!("o backup da versão anterior deveria ter sido removido")
            }
        };
        assert_eq!(installed.name, "New disabled");
        assert_eq!(installed.priority, -3);
        assert!(!installed.enabled);
        assert_eq!(vfs.mod_count(), 0);
        assert!(vfs.open_file("a/0/0/0").unwrap().is_none());
    }

    #[test]
    fn invalid_zip_update_keeps_the_previous_package_and_vfs_mount() {
        let profile = TestRoot::new("profile-update-archive-invalid");
        let initial_source = TestRoot::new("source-update-archive-stable");
        let package = TestRoot::new("zip-update-archive-invalid");
        let archive_path = package.path().join("invalid.zip");
        initial_source.write("arkeon.mod", b"name = \"Stable ZIP\"\npriority = 5\n");
        initial_source.write("a/0/0/0", b"previous-zip-override");
        write_zip(
            &archive_path,
            &[("arkeon.mod", b"priority = not-an-integer\n")],
        );

        let manager = ModManager::open(profile.path()).unwrap();
        let mut vfs = DataVfs::empty();
        manager
            .install_from_folder(initial_source.path(), "stable-archive")
            .unwrap();
        manager
            .set_enabled("stable-archive", true, &mut vfs)
            .unwrap();
        let previous = manager.scan().unwrap();

        assert!(matches!(
            manager.update_from_archive(&archive_path, "stable-archive", &mut vfs),
            Err(ModManagerError::InvalidMod { .. })
        ));
        assert_eq!(manager.scan().unwrap(), previous);
        assert_eq!(vfs.mod_count(), 1);
        assert_eq!(
            read_all(vfs.open_file("a/0/0/0").unwrap().unwrap()),
            b"previous-zip-override"
        );
    }

    #[test]
    fn update_replaces_an_enabled_mod_and_keeps_the_new_version_mounted() {
        let profile = TestRoot::new("profile-update-enabled");
        let initial_source = TestRoot::new("source-update-initial");
        let next_source = TestRoot::new("source-update-next");
        initial_source.write("arkeon.mod", b"name = Initial\npriority = 1\n");
        initial_source.write("a/0/0/0", b"old-override");
        next_source.write("arkeon.mod", b"name = Updated\npriority = 9\n");
        next_source.write("a/0/0/0", b"new-override");

        let manager = ModManager::open(profile.path()).unwrap();
        let mut vfs = DataVfs::empty();
        manager
            .install_from_folder(initial_source.path(), "sample")
            .unwrap();
        manager.set_enabled("sample", true, &mut vfs).unwrap();

        let updated = manager
            .update_from_folder(next_source.path(), "sample", &mut vfs)
            .unwrap();
        let installed = match updated {
            ModUpdateResult::Updated(installed) => installed,
            ModUpdateResult::CleanupPending { .. } => {
                panic!("a versão anterior deveria ter sido removida")
            }
        };
        assert_eq!(installed.name, "Updated");
        assert_eq!(installed.priority, 9);
        assert!(installed.enabled);
        assert_eq!(
            read_all(vfs.open_file("a/0/0/0").unwrap().unwrap()),
            b"new-override"
        );
        assert_eq!(vfs.mods_in_load_order(), vec![("Updated".to_owned(), 9)]);
        let catalog = manager.scan().unwrap();
        assert_eq!(catalog.len(), 1);
        assert_eq!(catalog[0], installed);
        assert_eq!(manager.cleanup_pending_updates().unwrap(), 0);
    }

    #[test]
    fn invalid_update_keeps_the_installed_version_and_mount_unchanged() {
        let profile = TestRoot::new("profile-update-invalid");
        let initial_source = TestRoot::new("source-update-valid");
        let invalid_source = TestRoot::new("source-update-invalid");
        initial_source.write("arkeon.mod", b"name = Stable\npriority = 3\n");
        initial_source.write("a/0/0/0", b"stable-override");
        invalid_source.write("arkeon.mod", b"priority = not-an-integer\n");
        invalid_source.write("a/0/0/0", b"invalid-override");

        let manager = ModManager::open(profile.path()).unwrap();
        let mut vfs = DataVfs::empty();
        manager
            .install_from_folder(initial_source.path(), "stable")
            .unwrap();
        manager.set_enabled("stable", true, &mut vfs).unwrap();
        let previous = manager.scan().unwrap()[0].clone();

        assert!(matches!(
            manager.update_from_folder(invalid_source.path(), "stable", &mut vfs),
            Err(ModManagerError::InvalidMod { .. })
        ));
        assert_eq!(manager.scan().unwrap(), vec![previous]);
        assert_eq!(vfs.mod_count(), 1);
        assert_eq!(
            read_all(vfs.open_file("a/0/0/0").unwrap().unwrap()),
            b"stable-override"
        );
    }

    #[test]
    fn update_of_a_disabled_mod_keeps_it_disabled_and_does_not_mount_it() {
        let profile = TestRoot::new("profile-update-disabled");
        let initial_source = TestRoot::new("source-update-disabled-old");
        let next_source = TestRoot::new("source-update-disabled-new");
        initial_source.write("arkeon.mod", b"name = Old\n");
        next_source.write("arkeon.mod", b"name = New\npriority = -2\n");
        next_source.write("a/0/0/0", b"disabled-override");

        let manager = ModManager::open(profile.path()).unwrap();
        let mut vfs = DataVfs::empty();
        manager
            .install_from_folder(initial_source.path(), "disabled")
            .unwrap();
        let result = manager
            .update_from_folder(next_source.path(), "disabled", &mut vfs)
            .unwrap();

        let installed = match result {
            ModUpdateResult::Updated(installed) => installed,
            ModUpdateResult::CleanupPending { .. } => {
                panic!("a versão anterior deveria ter sido removida")
            }
        };
        assert_eq!(installed.name, "New");
        assert_eq!(installed.priority, -2);
        assert!(!installed.enabled);
        assert_eq!(vfs.mod_count(), 0);
        assert!(vfs.open_file("a/0/0/0").unwrap().is_none());
    }

    #[test]
    fn reopening_profile_restores_old_version_if_update_crashed_before_swap() {
        let profile = TestRoot::new("profile-update-recovery-rollback");
        let old_backup = profile
            .path()
            .join(MOD_STAGING_DIRECTORY)
            .join("update-backup-enabled-restore-me-123-7");
        let new_staging = profile
            .path()
            .join(MOD_STAGING_DIRECTORY)
            .join("update-stage-restore-me-123-7");
        fs::create_dir_all(&old_backup).unwrap();
        fs::create_dir_all(&new_staging).unwrap();
        fs::write(old_backup.join("arkeon.mod"), b"name = Previous\n").unwrap();
        fs::write(old_backup.join("a.bin"), b"old").unwrap();
        fs::write(new_staging.join("arkeon.mod"), b"name = Next\n").unwrap();

        let manager = ModManager::open(profile.path()).unwrap();
        let catalog = manager.scan().unwrap();
        assert_eq!(catalog.len(), 1);
        assert_eq!(catalog[0].id, "restore-me");
        assert_eq!(catalog[0].name, "Previous");
        assert!(catalog[0].enabled);
        assert!(!old_backup.exists());
        assert!(!new_staging.exists());
    }

    #[test]
    fn reopening_profile_keeps_new_version_if_swap_finished_before_crash() {
        let profile = TestRoot::new("profile-update-recovery-commit");
        let destination = profile
            .path()
            .join(super::ENABLED_MODS_DIRECTORY)
            .join("finish-me");
        let old_backup = profile
            .path()
            .join(MOD_STAGING_DIRECTORY)
            .join("update-backup-enabled-finish-me-456-8");
        fs::create_dir_all(&destination).unwrap();
        fs::create_dir_all(&old_backup).unwrap();
        fs::write(destination.join("arkeon.mod"), b"name = \"New Version\"\n").unwrap();
        fs::write(destination.join("current.bin"), b"new").unwrap();
        fs::write(old_backup.join("arkeon.mod"), b"name = \"Old Version\"\n").unwrap();
        fs::write(old_backup.join("old.bin"), b"old").unwrap();

        let manager = ModManager::open(profile.path()).unwrap();
        let catalog = manager.scan().unwrap();
        assert_eq!(catalog.len(), 1);
        assert_eq!(catalog[0].name, "New Version");
        assert!(catalog[0].enabled);
        assert!(old_backup.exists());
        assert_eq!(fs::read(destination.join("current.bin")).unwrap(), b"new");
        assert_eq!(manager.cleanup_pending_updates().unwrap(), 1);
        assert!(!old_backup.exists());
    }

    #[test]
    fn cleanup_preserves_missing_destination_backup_until_profile_reopens() {
        let profile = TestRoot::new("profile-update-recovery-missing");
        let manager = ModManager::open(profile.path()).unwrap();
        let backup = manager
            .staging_root
            .join("update-backup-disabled-previous-123-9");
        let staging = manager.staging_root.join("update-stage-previous-123-9");
        fs::create_dir_all(&backup).unwrap();
        fs::create_dir_all(&staging).unwrap();
        fs::write(backup.join("arkeon.mod"), b"name = Previous\n").unwrap();

        assert!(matches!(
            manager.cleanup_pending_updates(),
            Err(ModManagerError::UpdateRecoveryRequired(_))
        ));
        assert!(backup.exists());

        let reopened = ModManager::open(profile.path()).unwrap();
        let catalog = reopened.scan().unwrap();
        assert_eq!(catalog.len(), 1);
        assert_eq!(catalog[0].id, "previous");
        assert_eq!(catalog[0].name, "Previous");
        assert!(!catalog[0].enabled);
        assert!(!backup.exists());
        assert!(!staging.exists());
    }

    #[test]
    fn update_cleanup_only_removes_previous_version_backups() {
        let profile = TestRoot::new("profile-update-cleanup");
        let manager = ModManager::open(profile.path()).unwrap();
        let destination = manager.enabled_root.join("sample");
        let backup = manager
            .staging_root
            .join("update-backup-enabled-sample-456-1");
        let staged = manager.staging_root.join("update-stage-sample-456-1");
        let unrelated = manager.staging_root.join("install-old-3");
        fs::create_dir_all(&destination).unwrap();
        fs::create_dir_all(&backup).unwrap();
        fs::create_dir_all(&staged).unwrap();
        fs::create_dir_all(&unrelated).unwrap();
        fs::write(destination.join("arkeon.mod"), b"name = New\n").unwrap();
        fs::write(backup.join("arkeon.mod"), b"name = Old\n").unwrap();
        fs::write(staged.join("new.bin"), b"staged").unwrap();
        fs::write(unrelated.join("partial.bin"), b"keep").unwrap();

        assert_eq!(manager.cleanup_pending_updates().unwrap(), 1);
        assert!(!backup.exists());
        assert!(staged.exists());
        assert!(unrelated.exists());
        assert_eq!(manager.scan().unwrap()[0].name, "New");
    }

    #[test]
    fn repeated_state_requests_are_idempotent_and_duplicate_ids_are_rejected() {
        let profile = TestRoot::new("profile-idempotent");
        let source = TestRoot::new("source-idempotent");
        source.write("arkeon.mod", b"name = Existing\n");
        let manager = ModManager::open(profile.path()).unwrap();
        let mut vfs = DataVfs::empty();
        manager
            .install_from_folder(source.path(), "existing")
            .unwrap();

        assert!(matches!(
            manager.install_from_folder(source.path(), "existing"),
            Err(ModManagerError::DuplicateModId(_))
        ));
        assert_eq!(
            manager.set_enabled("existing", false, &mut vfs).unwrap(),
            ModToggleResult::Unchanged
        );
        assert!(matches!(
            manager.set_enabled("missing", true, &mut vfs),
            Err(ModManagerError::ModNotFound(_))
        ));
    }

    #[test]
    fn reopens_profile_and_mounts_mods_that_remained_enabled() {
        let profile = TestRoot::new("profile-reopen");
        let source = TestRoot::new("source-reopen");
        source.write("arkeon.mod", b"name = Persistent\n");
        source.write("a/0/0/0", b"persisted-override");

        {
            let manager = ModManager::open(profile.path()).unwrap();
            let mut initial_vfs = DataVfs::empty();
            manager
                .install_from_folder(source.path(), "persistent")
                .unwrap();
            manager
                .set_enabled("persistent", true, &mut initial_vfs)
                .unwrap();
        }

        let reopened = ModManager::open(profile.path()).unwrap();
        let mut new_vfs = DataVfs::empty();
        assert_eq!(reopened.mount_enabled(&mut new_vfs).unwrap(), 1);
        assert_eq!(
            read_all(new_vfs.open_file("a/0/0/0").unwrap().unwrap()),
            b"persisted-override"
        );
        assert!(reopened.scan().unwrap()[0].enabled);
    }

    #[test]
    fn enabled_mount_rolls_back_only_roots_added_by_a_failed_call() {
        let profile = TestRoot::new("profile-mount-rollback");
        let first_source = TestRoot::new("source-mount-first");
        let second_source = TestRoot::new("source-mount-second");
        first_source.write("arkeon.mod", b"name = First\n");
        second_source.write("arkeon.mod", b"name = Second\n");

        let manager = ModManager::open(profile.path()).unwrap();
        let mut seed_vfs = DataVfs::empty();
        manager
            .install_from_folder(first_source.path(), "a-first")
            .unwrap();
        manager
            .install_from_folder(second_source.path(), "b-second")
            .unwrap();
        manager.set_enabled("a-first", true, &mut seed_vfs).unwrap();
        manager
            .set_enabled("b-second", true, &mut seed_vfs)
            .unwrap();
        drop(seed_vfs);

        let enabled = manager.scan().unwrap();
        let second = enabled.iter().find(|item| item.id == "b-second").unwrap();
        let mut partially_preloaded_vfs = DataVfs::empty();
        partially_preloaded_vfs.add_mod_root(&second.path).unwrap();

        assert!(matches!(
            manager.mount_enabled(&mut partially_preloaded_vfs),
            Err(ModManagerError::DataVfs(DataVfsError::DuplicateModRoot(_)))
        ));
        // "a-first" was rolled back; the pre-existing "b-second" stays mounted.
        assert_eq!(partially_preloaded_vfs.mod_count(), 1);
        assert_eq!(
            partially_preloaded_vfs.mods_in_load_order(),
            vec![("Second".to_owned(), 0)]
        );
    }

    #[test]
    fn imports_a_zip_package_into_disabled_catalog_and_only_mounts_when_enabled() {
        use std::io::{Cursor, Write};
        use zip::write::SimpleFileOptions;
        use zip::{CompressionMethod, ZipWriter};

        let profile = TestRoot::new("profile-archive-install");
        let package = TestRoot::new("source-archive-install");
        let archive_path = package.path().join("mod.zip");
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        writer.start_file("arkeon.mod", options).unwrap();
        writer
            .write_all(b"name = \"Archive mod\"\npriority = 4\n")
            .unwrap();
        writer.start_file("a/0/0/0", options).unwrap();
        writer.write_all(b"zip-override").unwrap();
        fs::write(&archive_path, writer.finish().unwrap().into_inner()).unwrap();

        let manager = ModManager::open(profile.path()).unwrap();
        let mut vfs = DataVfs::empty();
        let installed = manager
            .install_from_archive(&archive_path, "archive-mod")
            .unwrap();
        assert_eq!(installed.name, "Archive mod");
        assert_eq!(installed.priority, 4);
        assert!(!installed.enabled);
        assert_eq!(vfs.mod_count(), 0);
        assert!(vfs.open_file("a/0/0/0").unwrap().is_none());

        manager.set_enabled("archive-mod", true, &mut vfs).unwrap();
        assert_eq!(
            read_all(vfs.open_file("a/0/0/0").unwrap().unwrap()),
            b"zip-override"
        );
        assert_eq!(manager.scan().unwrap().len(), 1);
    }

    #[test]
    fn invalid_zip_import_does_not_leave_a_partial_catalog_entry() {
        use std::io::{Cursor, Write};
        use zip::ZipWriter;
        use zip::write::SimpleFileOptions;

        let profile = TestRoot::new("profile-archive-invalid");
        let package = TestRoot::new("source-archive-invalid");
        let archive_path = package.path().join("invalid.zip");
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        writer
            .start_file("arkeon.mod", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"priority = not-an-integer\n").unwrap();
        fs::write(&archive_path, writer.finish().unwrap().into_inner()).unwrap();

        let manager = ModManager::open(profile.path()).unwrap();
        assert!(matches!(
            manager.install_from_archive(&archive_path, "invalid-archive"),
            Err(ModManagerError::InvalidMod { .. })
        ));
        assert!(manager.scan().unwrap().is_empty());
    }

    #[test]
    fn invalid_manifest_does_not_leave_a_partial_install() {
        let profile = TestRoot::new("profile-invalid");
        let source = TestRoot::new("source-invalid");
        source.write("arkeon.mod", b"priority = not-an-integer\n");
        source.write("a/data.bin", b"ignored");
        let manager = ModManager::open(profile.path()).unwrap();
        assert!(matches!(
            manager.install_from_folder(source.path(), "broken"),
            Err(ModManagerError::InvalidMod { .. })
        ));
        assert!(manager.scan().unwrap().is_empty());
    }

    #[test]
    fn invalid_ids_and_store_overlapping_sources_are_rejected() {
        let profile = TestRoot::new("profile-paths");
        let source = TestRoot::new("source-paths");
        source.write("arkeon.mod", b"name = Test\n");
        let manager = ModManager::open(profile.path()).unwrap();

        assert!(matches!(
            manager.install_from_folder(source.path(), "../escape"),
            Err(ModManagerError::InvalidModId(_))
        ));
        assert!(matches!(
            manager.install_from_folder(manager.root(), "inside-store"),
            Err(ModManagerError::SourceOverlapsStore(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn import_rejects_symbolic_links_instead_of_copying_external_content() {
        use std::os::unix::fs::symlink;
        let profile = TestRoot::new("profile-symlink");
        let source = TestRoot::new("source-symlink");
        let external = TestRoot::new("outside-symlink");
        source.write("arkeon.mod", b"name = Test\n");
        external.write("private.bin", b"outside");
        symlink(
            external.path().join("private.bin"),
            source.path().join("external.bin"),
        )
        .unwrap();

        let manager = ModManager::open(profile.path()).unwrap();
        assert!(matches!(
            manager.install_from_folder(source.path(), "linked"),
            Err(ModManagerError::UnsafeEntry(_))
        ));
        assert!(manager.scan().unwrap().is_empty());
    }
}
