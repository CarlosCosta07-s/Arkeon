//! Persistência versionada e recuperável das preferências do Arkeon.
//!
//! O arquivo pertence ao aplicativo e nunca contém dados do save de Pokémon
//! Platinum. A codificação é textual, determinística e independente de backend.
//! Gravações usam arquivo temporário sincronizado e uma cópia de recuperação.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::{self, Display, Formatter, Write as FmtWrite};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as IoRead, Write as IoWrite};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::settings::{
    AccelerationMode, AntiAliasing, ApplicationSettings, AudioOutputMode, BattleBackdrop,
    ButtonGlyphStyle, DiagnosticsSettings, DualScreenOrientation, FastForwardMode,
    FastForwardSpeed, GraphicsBackend, InputAction, InputBinding, InputDevice, InterfaceTheme,
    PixelFilter, PresentationMode, ResolutionScale, SettingsValidationError, TransitionStyle,
    UiScale, WindowMode,
};

/// Versão do formato textual persistido pelo Arkeon.
pub const SETTINGS_FILE_VERSION: u32 = 1;
/// Limite de tamanho para impedir alocação excessiva ao ler um arquivo inválido.
pub const MAX_SETTINGS_FILE_BYTES: usize = 1024 * 1024;
/// Limite defensivo de associações físicas salvas.
pub const MAX_PERSISTED_BINDINGS: usize = 256;

static TEMP_FILE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Indica a origem das preferências devolvidas durante a inicialização.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsLoadSource {
    /// Preferências válidas carregadas do arquivo principal.
    PrimaryFile,
    /// Preferências restauradas da cópia de recuperação.
    RecoveryBackup,
    /// Preferências antigas convertidas para o esquema atual.
    MigratedLegacyFile,
    /// Nenhum arquivo foi encontrado; foram usados os valores padrão.
    DefaultsNoFile,
    /// Arquivos existentes estavam inválidos; foram usados os valores padrão.
    DefaultsAfterCorruption,
}

/// Resultado do carregamento, incluindo avisos que podem ser exibidos no diagnóstico.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsLoadOutcome {
    /// Preferências validadas que podem ser entregues ao aplicativo.
    pub settings: ApplicationSettings,
    /// Origem efetiva das preferências.
    pub source: SettingsLoadSource,
    /// Explicação de recuperação ou migração, quando aplicável.
    pub warning: Option<String>,
}

/// Erro de sintaxe, versão ou conteúdo do arquivo de preferências.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsFileError {
    /// Cabeçalho ausente ou diferente do formato conhecido.
    InvalidHeader,
    /// Versão do arquivo não possui leitor nem migrador.
    UnsupportedFileVersion(u32),
    /// Uma linha não possui separador chave/valor.
    MalformedLine(usize),
    /// Campo obrigatório ausente.
    MissingField(&'static str),
    /// Campo escalar repetido.
    DuplicateField(String),
    /// Campo não reconhecido pelo esquema atual.
    UnknownField(String),
    /// Valor não pode ser interpretado no campo indicado.
    InvalidValue {
        /// Nome do campo que contém o valor inválido.
        field: &'static str,
        /// Texto recebido no arquivo.
        value: String,
    },
    /// Linha de associação de controle inválida.
    InvalidBinding(String),
    /// Arquivo excede o limite defensivo.
    FileTooLarge(usize),
    /// Codificação hexadecimal de texto inválida.
    InvalidHexText,
    /// Texto codificado não é UTF-8.
    InvalidUtf8Text,
    /// Quantidade de associações excede o limite.
    TooManyBindings(usize),
    /// Preferências decodificadas falharam na validação de domínio.
    InvalidSettings(SettingsValidationError),
}

impl Display for SettingsFileError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidHeader => {
                formatter.write_str("cabeçalho do arquivo de preferências inválido")
            }
            Self::UnsupportedFileVersion(version) => {
                write!(formatter, "versão de arquivo {version} não suportada")
            }
            Self::MalformedLine(line) => write!(formatter, "linha {line} sem chave/valor"),
            Self::MissingField(field) => write!(formatter, "campo obrigatório ausente: {field}"),
            Self::DuplicateField(field) => write!(formatter, "campo repetido: {field}"),
            Self::UnknownField(field) => write!(formatter, "campo desconhecido: {field}"),
            Self::InvalidValue { field, value } => {
                write!(formatter, "valor inválido para {field}: {value}")
            }
            Self::InvalidBinding(value) => {
                write!(formatter, "associação de controle inválida: {value}")
            }
            Self::FileTooLarge(size) => write!(
                formatter,
                "arquivo de preferências grande demais: {size} bytes"
            ),
            Self::InvalidHexText => formatter.write_str("texto hexadecimal inválido"),
            Self::InvalidUtf8Text => {
                formatter.write_str("identificador de dispositivo não é UTF-8")
            }
            Self::TooManyBindings(count) => write!(
                formatter,
                "quantidade de associações excede o limite: {count}"
            ),
            Self::InvalidSettings(error) => write!(formatter, "preferências inválidas: {error}"),
        }
    }
}

impl Error for SettingsFileError {}

/// Erro de gravação no armazenamento de preferências.
#[derive(Debug)]
pub enum SettingsStoreError {
    /// Falha de sistema de arquivos.
    Io(io::Error),
    /// Preferências inválidas foram recusadas antes da gravação.
    Validation(SettingsValidationError),
    /// A codificação textual não pôde ser construída.
    Encoding(SettingsFileError),
}

impl Display for SettingsStoreError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "falha de armazenamento: {error}"),
            Self::Validation(error) => write!(formatter, "preferências inválidas: {error}"),
            Self::Encoding(error) => write!(formatter, "falha ao codificar preferências: {error}"),
        }
    }
}

impl Error for SettingsStoreError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Validation(error) => Some(error),
            Self::Encoding(error) => Some(error),
        }
    }
}

/// Armazenamento das preferências de uma instalação ou perfil do aplicativo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    /// Cria um armazenamento apontando para o arquivo principal escolhido pelo host.
    ///
    /// A escolha do diretório de configuração é responsabilidade do launcher ou
    /// adaptador da plataforma; o armazenamento não presume um caminho global.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Caminho do arquivo principal.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Caminho da cópia de recuperação.
    #[must_use]
    pub fn backup_path(&self) -> PathBuf {
        append_suffix(&self.path, ".bak")
    }

    /// Carrega o arquivo principal, tenta a cópia de recuperação e, por fim,
    /// retorna os padrões sem impedir a inicialização do aplicativo.
    ///
    /// Quando um arquivo legado válido é encontrado, ele é migrado para o
    /// esquema atual e uma cópia de recuperação é mantida antes da atualização.
    pub fn load_or_default(&self) -> SettingsLoadOutcome {
        let mut warnings = Vec::new();

        match read_candidate(&self.path) {
            Ok(Some((settings, migrated))) => {
                if migrated {
                    if let Err(error) = self.save(&settings) {
                        warnings.push(format!("preferências antigas carregadas, mas a migração não pôde ser gravada: {error}"));
                    }
                    return SettingsLoadOutcome {
                        settings,
                        source: SettingsLoadSource::MigratedLegacyFile,
                        warning: join_warnings(warnings),
                    };
                }

                return SettingsLoadOutcome {
                    settings,
                    source: SettingsLoadSource::PrimaryFile,
                    warning: None,
                };
            }
            Ok(None) => {}
            Err(error) => warnings.push(format!("arquivo principal ignorado: {error}")),
        }

        match read_candidate(&self.backup_path()) {
            Ok(Some((settings, migrated))) => {
                let warning = if migrated {
                    warnings.push("a cópia de recuperação usa um esquema antigo".to_owned());
                    if let Err(error) = self.save(&settings) {
                        warnings.push(format!("a migração da cópia não pôde ser gravada: {error}"));
                    }
                    join_warnings(warnings)
                } else {
                    join_warnings(warnings)
                };

                return SettingsLoadOutcome {
                    settings,
                    source: SettingsLoadSource::RecoveryBackup,
                    warning,
                };
            }
            Ok(None) => {}
            Err(error) => warnings.push(format!("cópia de recuperação ignorada: {error}")),
        }

        let source = if warnings.is_empty() {
            SettingsLoadSource::DefaultsNoFile
        } else {
            SettingsLoadSource::DefaultsAfterCorruption
        };

        SettingsLoadOutcome {
            settings: ApplicationSettings::default(),
            source,
            warning: join_warnings(warnings),
        }
    }

    /// Valida e grava as preferências, preservando uma cópia recuperável do arquivo anterior.
    ///
    /// A gravação do conteúdo novo é concluída e sincronizada antes de substituir
    /// o arquivo principal. Se a substituição falhar, o backup é usado para tentar
    /// restaurar o arquivo anterior.
    pub fn save(&self, settings: &ApplicationSettings) -> Result<(), SettingsStoreError> {
        settings
            .validate()
            .map_err(SettingsStoreError::Validation)?;

        let encoded = encode_settings(settings).map_err(SettingsStoreError::Encoding)?;
        let parent = self
            .path
            .parent()
            .filter(|value| !value.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent).map_err(SettingsStoreError::Io)?;

        let temp_path = unique_temp_path(&self.path, ".tmp");
        write_new_synced(&temp_path, encoded.as_bytes()).map_err(SettingsStoreError::Io)?;

        let backup = self.backup_path();
        if self.path.exists()
            && let Err(error) = preserve_previous_file(&self.path, &backup)
        {
            let _ = fs::remove_file(&temp_path);
            return Err(SettingsStoreError::Io(error));
        }

        if self.path.exists()
            && let Err(error) = fs::remove_file(&self.path)
        {
            let _ = fs::remove_file(&temp_path);
            return Err(SettingsStoreError::Io(error));
        }

        if let Err(error) = fs::rename(&temp_path, &self.path) {
            let _ = fs::remove_file(&temp_path);
            if backup.exists() {
                let _ = fs::copy(&backup, &self.path);
            }
            return Err(SettingsStoreError::Io(error));
        }

        Ok(())
    }
}

fn join_warnings(warnings: Vec<String>) -> Option<String> {
    if warnings.is_empty() {
        None
    } else {
        Some(warnings.join("; "))
    }
}

fn read_candidate(path: &Path) -> Result<Option<(ApplicationSettings, bool)>, String> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };

    let size = file.metadata().map_err(|error| error.to_string())?.len();
    if size > MAX_SETTINGS_FILE_BYTES as u64 {
        return Err(
            SettingsFileError::FileTooLarge(usize::try_from(size).unwrap_or(usize::MAX))
                .to_string(),
        );
    }

    let mut content = String::new();
    file.take(MAX_SETTINGS_FILE_BYTES as u64 + 1)
        .read_to_string(&mut content)
        .map_err(|error| error.to_string())?;
    if content.len() > MAX_SETTINGS_FILE_BYTES {
        return Err(SettingsFileError::FileTooLarge(content.len()).to_string());
    }

    decode_settings(&content)
        .map(Some)
        .map_err(|error| error.to_string())
}

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    path.parent().unwrap_or_else(|| Path::new(".")).join(name)
}

fn unique_temp_path(path: &Path, suffix: &str) -> PathBuf {
    let sequence = TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let unique_suffix = format!("{suffix}.{}.{}", std::process::id(), sequence);
    append_suffix(path, &unique_suffix)
}

fn write_new_synced(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn preserve_previous_file(current: &Path, backup: &Path) -> io::Result<()> {
    let size = fs::metadata(current)?.len();

    // Não leia nem preserve um arquivo acima do limite defensivo. Um backup
    // já existente continua intacto e pode conter a última geração válida.
    if size > MAX_SETTINGS_FILE_BYTES as u64 {
        return Ok(());
    }

    let current_bytes = fs::read(current)?;
    let current_is_valid = std::str::from_utf8(&current_bytes)
        .ok()
        .and_then(|text| decode_settings(text).ok())
        .is_some();

    // O backup guarda somente uma geração que o próprio leitor consegue
    // validar. Conteúdo corrompido nunca substitui uma recuperação válida.
    if !current_is_valid {
        return Ok(());
    }

    let temp_backup = unique_temp_path(backup, ".tmp");
    write_new_synced(&temp_backup, &current_bytes)?;

    if backup.exists() {
        fs::remove_file(backup)?;
    }

    if let Err(error) = fs::rename(&temp_backup, backup) {
        let _ = fs::remove_file(&temp_backup);
        return Err(error);
    }

    Ok(())
}

fn encode_settings(settings: &ApplicationSettings) -> Result<String, SettingsFileError> {
    settings
        .validate()
        .map_err(SettingsFileError::InvalidSettings)?;
    if settings.controls.bindings.len() > MAX_PERSISTED_BINDINGS {
        return Err(SettingsFileError::TooManyBindings(
            settings.controls.bindings.len(),
        ));
    }

    let mut output = String::new();
    writeln!(&mut output, "arkeon_settings={SETTINGS_FILE_VERSION}")
        .expect("String aceita escrita");
    let fields = [
        (
            "window.mode",
            window_mode_name(settings.window.mode).to_owned(),
        ),
        ("window.width", settings.window.width.to_string()),
        ("window.height", settings.window.height.to_string()),
        (
            "window.remember_geometry",
            bool_name(settings.window.remember_geometry).to_owned(),
        ),
        (
            "screen.presentation",
            presentation_name(settings.screen.presentation).to_owned(),
        ),
        (
            "screen.orientation",
            orientation_name(settings.screen.dual_orientation).to_owned(),
        ),
        (
            "screen.swap",
            bool_name(settings.screen.swap_screens).to_owned(),
        ),
        ("screen.gap", settings.screen.gap.to_string()),
        (
            "screen.integer_scaling",
            bool_name(settings.screen.integer_scaling).to_owned(),
        ),
        (
            "graphics.backend",
            graphics_backend_name(settings.graphics.backend).to_owned(),
        ),
        (
            "graphics.acceleration_2d",
            acceleration_name(settings.graphics.acceleration_2d).to_owned(),
        ),
        (
            "graphics.acceleration_3d",
            acceleration_name(settings.graphics.acceleration_3d).to_owned(),
        ),
        (
            "graphics.resolution_2d",
            resolution_name(settings.graphics.resolution_2d),
        ),
        (
            "graphics.resolution_3d",
            resolution_name(settings.graphics.resolution_3d),
        ),
        (
            "graphics.pixel_filter",
            pixel_filter_name(settings.graphics.pixel_filter).to_owned(),
        ),
        (
            "graphics.anti_aliasing",
            anti_aliasing_name(settings.graphics.anti_aliasing).to_owned(),
        ),
        (
            "graphics.edge_marking",
            bool_name(settings.graphics.edge_marking).to_owned(),
        ),
        (
            "graphics.weather_haze",
            bool_name(settings.graphics.weather_haze).to_owned(),
        ),
        (
            "audio.master_volume_percent",
            settings.audio.master_volume_percent.to_string(),
        ),
        (
            "audio.stereo_balance",
            settings.audio.stereo_balance.to_string(),
        ),
        ("audio.latency_ms", settings.audio.latency_ms.to_string()),
        (
            "audio.output_mode",
            audio_output_name(settings.audio.output_mode).to_owned(),
        ),
        (
            "audio.output_device_id",
            encode_optional_text(settings.audio.output_device_id.as_deref()),
        ),
        (
            "performance.vsync",
            bool_name(settings.performance.vsync).to_owned(),
        ),
        (
            "performance.drop_late_presentations",
            bool_name(settings.performance.drop_late_presentations).to_owned(),
        ),
        (
            "performance.fast_forward_mode",
            fast_forward_mode_name(settings.performance.fast_forward_mode).to_owned(),
        ),
        (
            "performance.fast_forward_speed",
            fast_forward_speed_name(settings.performance.fast_forward_speed).to_owned(),
        ),
        (
            "interface.theme",
            theme_name(settings.interface.theme).to_owned(),
        ),
        ("interface.scale", ui_scale_name(settings.interface.scale)),
        (
            "interface.button_glyphs",
            glyph_name(settings.interface.button_glyphs).to_owned(),
        ),
        (
            "interface.instant_text",
            bool_name(settings.interface.instant_text).to_owned(),
        ),
        (
            "interface.transitions",
            transition_name(settings.interface.transitions).to_owned(),
        ),
        (
            "interface.battle_backdrop",
            battle_backdrop_name(settings.interface.battle_backdrop).to_owned(),
        ),
        (
            "controls.touch_enabled",
            bool_name(settings.controls.touch_enabled).to_owned(),
        ),
        (
            "controls.vibration_enabled",
            bool_name(settings.controls.vibration_enabled).to_owned(),
        ),
        (
            "diagnostics.show_fps",
            bool_name(settings.diagnostics.show_fps).to_owned(),
        ),
        (
            "diagnostics.show_frame_time",
            bool_name(settings.diagnostics.show_frame_time).to_owned(),
        ),
        (
            "diagnostics.show_graphics_backend",
            bool_name(settings.diagnostics.show_graphics_backend).to_owned(),
        ),
        (
            "diagnostics.verbose_runtime_logs",
            bool_name(settings.diagnostics.verbose_runtime_logs).to_owned(),
        ),
    ];

    for (key, value) in fields {
        writeln!(&mut output, "{key}={value}").expect("String aceita escrita");
    }

    for binding in &settings.controls.bindings {
        writeln!(
            &mut output,
            "binding={},{},{},{}",
            action_name(binding.action),
            device_name(binding.device),
            binding.control_code,
            binding
                .device_slot
                .map_or_else(|| "-".to_owned(), |slot| slot.to_string())
        )
        .expect("String aceita escrita");
    }

    if output.len() > MAX_SETTINGS_FILE_BYTES {
        return Err(SettingsFileError::FileTooLarge(output.len()));
    }
    Ok(output)
}

fn decode_settings(content: &str) -> Result<(ApplicationSettings, bool), SettingsFileError> {
    if content.len() > MAX_SETTINGS_FILE_BYTES {
        return Err(SettingsFileError::FileTooLarge(content.len()));
    }

    let mut lines = content.lines();
    let header = lines.next().ok_or(SettingsFileError::InvalidHeader)?;
    let (header_key, header_value) = header
        .split_once('=')
        .ok_or(SettingsFileError::InvalidHeader)?;
    if header_key != "arkeon_settings" {
        return Err(SettingsFileError::InvalidHeader);
    }
    let version = header_value
        .parse::<u32>()
        .map_err(|_| SettingsFileError::InvalidHeader)?;

    let mut fields = BTreeMap::new();
    let mut bindings = Vec::new();

    for (index, line) in lines.enumerate() {
        let line_number = index + 2;
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        let (key, value) = line
            .split_once('=')
            .ok_or(SettingsFileError::MalformedLine(line_number))?;
        if key == "binding" {
            if bindings.len() >= MAX_PERSISTED_BINDINGS {
                return Err(SettingsFileError::TooManyBindings(bindings.len() + 1));
            }
            bindings.push(value.to_owned());
        } else if fields.insert(key.to_owned(), value.to_owned()).is_some() {
            return Err(SettingsFileError::DuplicateField(key.to_owned()));
        }
    }

    match version {
        0 => {
            if !bindings.is_empty() {
                return Err(SettingsFileError::InvalidBinding(
                    "o esquema legado não possui associações de controle".to_owned(),
                ));
            }
            decode_legacy_v0(fields)
        }
        SETTINGS_FILE_VERSION => decode_v1(fields, bindings).map(|settings| (settings, false)),
        other => Err(SettingsFileError::UnsupportedFileVersion(other)),
    }
}

fn decode_legacy_v0(
    mut fields: BTreeMap<String, String>,
) -> Result<(ApplicationSettings, bool), SettingsFileError> {
    // O esquema 0 foi a configuração mínima do protótipo: largura, altura,
    // tela cheia, volume e layout. Campos ausentes recebem defaults do Arkeon.
    let mut settings = ApplicationSettings::default();

    if fields.contains_key("width") {
        settings.window.width = take_number(&mut fields, "width")?;
    }
    if fields.contains_key("height") {
        settings.window.height = take_number(&mut fields, "height")?;
    }
    if fields.contains_key("fullscreen") {
        settings.window.mode = if take_bool(&mut fields, "fullscreen")? {
            WindowMode::Fullscreen
        } else {
            WindowMode::Windowed
        };
    }
    if fields.contains_key("volume") {
        settings.audio.master_volume_percent = take_number(&mut fields, "volume")?;
    }
    if fields.contains_key("layout") {
        settings.screen.presentation = take_choice(
            &mut fields,
            "layout",
            &[
                ("dual", PresentationMode::DualScreen),
                ("remaster", PresentationMode::Remaster),
            ],
        )?;
    }
    if fields.contains_key("orientation") {
        settings.screen.dual_orientation = take_choice(
            &mut fields,
            "orientation",
            &[
                ("vertical", DualScreenOrientation::Vertical),
                ("horizontal", DualScreenOrientation::Horizontal),
            ],
        )?;
    }
    if fields.contains_key("gap") {
        settings.screen.gap = take_number(&mut fields, "gap")?;
    }
    if let Some((unknown, _)) = fields.into_iter().next() {
        return Err(SettingsFileError::UnknownField(unknown));
    }

    settings
        .validate()
        .map_err(SettingsFileError::InvalidSettings)?;
    Ok((settings, true))
}

fn decode_v1(
    mut fields: BTreeMap<String, String>,
    raw_bindings: Vec<String>,
) -> Result<ApplicationSettings, SettingsFileError> {
    let mut settings = ApplicationSettings::default();

    settings.window.mode = take_choice(
        &mut fields,
        "window.mode",
        &[
            ("windowed", WindowMode::Windowed),
            ("borderless", WindowMode::Borderless),
            ("fullscreen", WindowMode::Fullscreen),
        ],
    )?;
    settings.window.width = take_number(&mut fields, "window.width")?;
    settings.window.height = take_number(&mut fields, "window.height")?;
    settings.window.remember_geometry = take_bool(&mut fields, "window.remember_geometry")?;

    settings.screen.presentation = take_choice(
        &mut fields,
        "screen.presentation",
        &[
            ("dual", PresentationMode::DualScreen),
            ("remaster", PresentationMode::Remaster),
        ],
    )?;
    settings.screen.dual_orientation = take_choice(
        &mut fields,
        "screen.orientation",
        &[
            ("vertical", DualScreenOrientation::Vertical),
            ("horizontal", DualScreenOrientation::Horizontal),
        ],
    )?;
    settings.screen.swap_screens = take_bool(&mut fields, "screen.swap")?;
    settings.screen.gap = take_number(&mut fields, "screen.gap")?;
    settings.screen.integer_scaling = take_bool(&mut fields, "screen.integer_scaling")?;

    settings.graphics.backend = take_choice(
        &mut fields,
        "graphics.backend",
        &[
            ("automatic", GraphicsBackend::Automatic),
            ("opengl", GraphicsBackend::OpenGl),
            ("vulkan", GraphicsBackend::Vulkan),
            ("direct3d12", GraphicsBackend::Direct3D12),
        ],
    )?;
    settings.graphics.acceleration_2d = take_choice(
        &mut fields,
        "graphics.acceleration_2d",
        &[
            ("automatic", AccelerationMode::Automatic),
            ("software", AccelerationMode::Software),
            ("hardware", AccelerationMode::Hardware),
        ],
    )?;
    settings.graphics.acceleration_3d = take_choice(
        &mut fields,
        "graphics.acceleration_3d",
        &[
            ("automatic", AccelerationMode::Automatic),
            ("software", AccelerationMode::Software),
            ("hardware", AccelerationMode::Hardware),
        ],
    )?;
    settings.graphics.resolution_2d = take_resolution(&mut fields, "graphics.resolution_2d")?;
    settings.graphics.resolution_3d = take_resolution(&mut fields, "graphics.resolution_3d")?;
    settings.graphics.pixel_filter = take_choice(
        &mut fields,
        "graphics.pixel_filter",
        &[
            ("nearest", PixelFilter::Nearest),
            ("linear", PixelFilter::Linear),
        ],
    )?;
    settings.graphics.anti_aliasing = take_choice(
        &mut fields,
        "graphics.anti_aliasing",
        &[
            ("off", AntiAliasing::Off),
            ("msaa2x", AntiAliasing::Msaa2x),
            ("msaa4x", AntiAliasing::Msaa4x),
            ("msaa8x", AntiAliasing::Msaa8x),
        ],
    )?;
    settings.graphics.edge_marking = take_bool(&mut fields, "graphics.edge_marking")?;
    settings.graphics.weather_haze = take_bool(&mut fields, "graphics.weather_haze")?;

    settings.audio.master_volume_percent = take_number(&mut fields, "audio.master_volume_percent")?;
    settings.audio.stereo_balance = take_number(&mut fields, "audio.stereo_balance")?;
    settings.audio.latency_ms = take_number(&mut fields, "audio.latency_ms")?;
    settings.audio.output_mode = take_choice(
        &mut fields,
        "audio.output_mode",
        &[
            ("automatic", AudioOutputMode::Automatic),
            ("mono", AudioOutputMode::Mono),
            ("stereo", AudioOutputMode::Stereo),
        ],
    )?;
    settings.audio.output_device_id =
        decode_optional_text(&take_string(&mut fields, "audio.output_device_id")?)?;

    settings.performance.vsync = take_bool(&mut fields, "performance.vsync")?;
    settings.performance.drop_late_presentations =
        take_bool(&mut fields, "performance.drop_late_presentations")?;
    settings.performance.fast_forward_mode = take_choice(
        &mut fields,
        "performance.fast_forward_mode",
        &[
            ("hold", FastForwardMode::Hold),
            ("toggle", FastForwardMode::Toggle),
        ],
    )?;
    settings.performance.fast_forward_speed = take_choice(
        &mut fields,
        "performance.fast_forward_speed",
        &[
            ("2x", FastForwardSpeed::TwoX),
            ("4x", FastForwardSpeed::FourX),
            ("unlimited", FastForwardSpeed::Unlimited),
        ],
    )?;

    settings.interface.theme = take_choice(
        &mut fields,
        "interface.theme",
        &[
            ("classic", InterfaceTheme::Classic),
            ("modern", InterfaceTheme::Modern),
            ("remaster", InterfaceTheme::Remaster),
        ],
    )?;
    settings.interface.scale = take_ui_scale(&mut fields, "interface.scale")?;
    settings.interface.button_glyphs = take_choice(
        &mut fields,
        "interface.button_glyphs",
        &[
            ("automatic", ButtonGlyphStyle::Automatic),
            ("generic", ButtonGlyphStyle::Generic),
            ("nintendo", ButtonGlyphStyle::Nintendo),
            ("xbox", ButtonGlyphStyle::Xbox),
            ("playstation", ButtonGlyphStyle::PlayStation),
        ],
    )?;
    settings.interface.instant_text = take_bool(&mut fields, "interface.instant_text")?;
    settings.interface.transitions = take_choice(
        &mut fields,
        "interface.transitions",
        &[
            ("original", TransitionStyle::Original),
            ("fast", TransitionStyle::Fast),
            ("seamless", TransitionStyle::Seamless),
        ],
    )?;
    settings.interface.battle_backdrop = take_choice(
        &mut fields,
        "interface.battle_backdrop",
        &[
            ("original", BattleBackdrop::Original),
            ("map_remaster", BattleBackdrop::MapRemaster),
        ],
    )?;

    settings.controls.touch_enabled = take_bool(&mut fields, "controls.touch_enabled")?;
    settings.controls.vibration_enabled = take_bool(&mut fields, "controls.vibration_enabled")?;
    settings.controls.bindings = raw_bindings
        .iter()
        .map(|value| decode_binding(value))
        .collect::<Result<Vec<_>, _>>()?;

    settings.diagnostics = DiagnosticsSettings {
        show_fps: take_bool(&mut fields, "diagnostics.show_fps")?,
        show_frame_time: take_bool(&mut fields, "diagnostics.show_frame_time")?,
        show_graphics_backend: take_bool(&mut fields, "diagnostics.show_graphics_backend")?,
        verbose_runtime_logs: take_bool(&mut fields, "diagnostics.verbose_runtime_logs")?,
    };

    if let Some((unknown, _)) = fields.into_iter().next() {
        return Err(SettingsFileError::UnknownField(unknown));
    }

    settings
        .validate()
        .map_err(SettingsFileError::InvalidSettings)?;
    Ok(settings)
}

fn take_string(
    fields: &mut BTreeMap<String, String>,
    key: &'static str,
) -> Result<String, SettingsFileError> {
    fields
        .remove(key)
        .ok_or(SettingsFileError::MissingField(key))
}

fn take_number<T: FromStr>(
    fields: &mut BTreeMap<String, String>,
    key: &'static str,
) -> Result<T, SettingsFileError> {
    let value = take_string(fields, key)?;
    value
        .parse::<T>()
        .map_err(|_| SettingsFileError::InvalidValue { field: key, value })
}

fn take_bool(
    fields: &mut BTreeMap<String, String>,
    key: &'static str,
) -> Result<bool, SettingsFileError> {
    let value = take_string(fields, key)?;
    match value.as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(SettingsFileError::InvalidValue { field: key, value }),
    }
}

fn take_choice<T: Copy>(
    fields: &mut BTreeMap<String, String>,
    key: &'static str,
    choices: &[(&str, T)],
) -> Result<T, SettingsFileError> {
    let value = take_string(fields, key)?;
    choices
        .iter()
        .find(|(name, _)| *name == value)
        .map(|(_, choice)| *choice)
        .ok_or(SettingsFileError::InvalidValue { field: key, value })
}

fn take_resolution(
    fields: &mut BTreeMap<String, String>,
    key: &'static str,
) -> Result<ResolutionScale, SettingsFileError> {
    let value = take_string(fields, key)?;
    if value == "automatic" {
        return Ok(ResolutionScale::Automatic);
    }
    if let Some(multiplier) = value.strip_prefix("multiplier:") {
        return multiplier
            .parse::<u8>()
            .map(ResolutionScale::Multiplier)
            .map_err(|_| SettingsFileError::InvalidValue { field: key, value });
    }
    Err(SettingsFileError::InvalidValue { field: key, value })
}

fn take_ui_scale(
    fields: &mut BTreeMap<String, String>,
    key: &'static str,
) -> Result<UiScale, SettingsFileError> {
    let value = take_string(fields, key)?;
    if value == "automatic" {
        return Ok(UiScale::Automatic);
    }
    if let Some(integer) = value.strip_prefix("integer:") {
        return integer
            .parse::<u8>()
            .map(UiScale::Integer)
            .map_err(|_| SettingsFileError::InvalidValue { field: key, value });
    }
    Err(SettingsFileError::InvalidValue { field: key, value })
}

fn decode_binding(value: &str) -> Result<InputBinding, SettingsFileError> {
    let mut parts = value.split(',');
    let action = parts
        .next()
        .ok_or_else(|| SettingsFileError::InvalidBinding(value.to_owned()))?;
    let device = parts
        .next()
        .ok_or_else(|| SettingsFileError::InvalidBinding(value.to_owned()))?;
    let control = parts
        .next()
        .ok_or_else(|| SettingsFileError::InvalidBinding(value.to_owned()))?;
    let slot = parts
        .next()
        .ok_or_else(|| SettingsFileError::InvalidBinding(value.to_owned()))?;
    if parts.next().is_some() {
        return Err(SettingsFileError::InvalidBinding(value.to_owned()));
    }

    let action =
        parse_action(action).ok_or_else(|| SettingsFileError::InvalidBinding(value.to_owned()))?;
    let device =
        parse_device(device).ok_or_else(|| SettingsFileError::InvalidBinding(value.to_owned()))?;
    let control_code = control
        .parse::<u32>()
        .map_err(|_| SettingsFileError::InvalidBinding(value.to_owned()))?;
    let device_slot = if slot == "-" {
        None
    } else {
        Some(
            slot.parse::<u8>()
                .map_err(|_| SettingsFileError::InvalidBinding(value.to_owned()))?,
        )
    };

    Ok(InputBinding {
        action,
        device,
        control_code,
        device_slot,
    })
}

fn encode_optional_text(value: Option<&str>) -> String {
    match value {
        None => "-".to_owned(),
        Some(value) => {
            let mut encoded = String::from("hex:");
            for byte in value.as_bytes() {
                write!(&mut encoded, "{byte:02x}").expect("String aceita escrita");
            }
            encoded
        }
    }
}

fn decode_optional_text(value: &str) -> Result<Option<String>, SettingsFileError> {
    if value == "-" {
        return Ok(None);
    }
    let hex = value
        .strip_prefix("hex:")
        .ok_or(SettingsFileError::InvalidHexText)?;
    if hex.len() % 2 != 0 {
        return Err(SettingsFileError::InvalidHexText);
    }

    let mut bytes = Vec::with_capacity(hex.len() / 2);
    let (pairs, remainder) = hex.as_bytes().as_chunks::<2>();
    if !remainder.is_empty() {
        return Err(SettingsFileError::InvalidHexText);
    }
    for pair in pairs {
        let pair = std::str::from_utf8(pair).map_err(|_| SettingsFileError::InvalidHexText)?;
        bytes.push(u8::from_str_radix(pair, 16).map_err(|_| SettingsFileError::InvalidHexText)?);
    }

    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| SettingsFileError::InvalidUtf8Text)
}

fn bool_name(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}

fn window_mode_name(value: WindowMode) -> &'static str {
    match value {
        WindowMode::Windowed => "windowed",
        WindowMode::Borderless => "borderless",
        WindowMode::Fullscreen => "fullscreen",
    }
}
fn presentation_name(value: PresentationMode) -> &'static str {
    match value {
        PresentationMode::DualScreen => "dual",
        PresentationMode::Remaster => "remaster",
    }
}
fn orientation_name(value: DualScreenOrientation) -> &'static str {
    match value {
        DualScreenOrientation::Vertical => "vertical",
        DualScreenOrientation::Horizontal => "horizontal",
    }
}
fn graphics_backend_name(value: GraphicsBackend) -> &'static str {
    match value {
        GraphicsBackend::Automatic => "automatic",
        GraphicsBackend::OpenGl => "opengl",
        GraphicsBackend::Vulkan => "vulkan",
        GraphicsBackend::Direct3D12 => "direct3d12",
    }
}
fn acceleration_name(value: AccelerationMode) -> &'static str {
    match value {
        AccelerationMode::Automatic => "automatic",
        AccelerationMode::Software => "software",
        AccelerationMode::Hardware => "hardware",
    }
}
fn resolution_name(value: ResolutionScale) -> String {
    match value {
        ResolutionScale::Automatic => "automatic".to_owned(),
        ResolutionScale::Multiplier(scale) => format!("multiplier:{scale}"),
    }
}
fn pixel_filter_name(value: PixelFilter) -> &'static str {
    match value {
        PixelFilter::Nearest => "nearest",
        PixelFilter::Linear => "linear",
    }
}
fn anti_aliasing_name(value: AntiAliasing) -> &'static str {
    match value {
        AntiAliasing::Off => "off",
        AntiAliasing::Msaa2x => "msaa2x",
        AntiAliasing::Msaa4x => "msaa4x",
        AntiAliasing::Msaa8x => "msaa8x",
    }
}
fn audio_output_name(value: AudioOutputMode) -> &'static str {
    match value {
        AudioOutputMode::Automatic => "automatic",
        AudioOutputMode::Mono => "mono",
        AudioOutputMode::Stereo => "stereo",
    }
}
fn fast_forward_mode_name(value: FastForwardMode) -> &'static str {
    match value {
        FastForwardMode::Hold => "hold",
        FastForwardMode::Toggle => "toggle",
    }
}
fn fast_forward_speed_name(value: FastForwardSpeed) -> &'static str {
    match value {
        FastForwardSpeed::TwoX => "2x",
        FastForwardSpeed::FourX => "4x",
        FastForwardSpeed::Unlimited => "unlimited",
    }
}
fn theme_name(value: InterfaceTheme) -> &'static str {
    match value {
        InterfaceTheme::Classic => "classic",
        InterfaceTheme::Modern => "modern",
        InterfaceTheme::Remaster => "remaster",
    }
}
fn ui_scale_name(value: UiScale) -> String {
    match value {
        UiScale::Automatic => "automatic".to_owned(),
        UiScale::Integer(scale) => format!("integer:{scale}"),
    }
}
fn glyph_name(value: ButtonGlyphStyle) -> &'static str {
    match value {
        ButtonGlyphStyle::Automatic => "automatic",
        ButtonGlyphStyle::Generic => "generic",
        ButtonGlyphStyle::Nintendo => "nintendo",
        ButtonGlyphStyle::Xbox => "xbox",
        ButtonGlyphStyle::PlayStation => "playstation",
    }
}
fn transition_name(value: TransitionStyle) -> &'static str {
    match value {
        TransitionStyle::Original => "original",
        TransitionStyle::Fast => "fast",
        TransitionStyle::Seamless => "seamless",
    }
}
fn battle_backdrop_name(value: BattleBackdrop) -> &'static str {
    match value {
        BattleBackdrop::Original => "original",
        BattleBackdrop::MapRemaster => "map_remaster",
    }
}
fn action_name(value: InputAction) -> &'static str {
    match value {
        InputAction::Up => "up",
        InputAction::Down => "down",
        InputAction::Left => "left",
        InputAction::Right => "right",
        InputAction::A => "a",
        InputAction::B => "b",
        InputAction::X => "x",
        InputAction::Y => "y",
        InputAction::L => "l",
        InputAction::R => "r",
        InputAction::Start => "start",
        InputAction::Select => "select",
        InputAction::FastForward => "fast_forward",
        InputAction::Screenshot => "screenshot",
        InputAction::ToggleFullscreen => "toggle_fullscreen",
        InputAction::Pause => "pause",
    }
}
fn parse_action(value: &str) -> Option<InputAction> {
    Some(match value {
        "up" => InputAction::Up,
        "down" => InputAction::Down,
        "left" => InputAction::Left,
        "right" => InputAction::Right,
        "a" => InputAction::A,
        "b" => InputAction::B,
        "x" => InputAction::X,
        "y" => InputAction::Y,
        "l" => InputAction::L,
        "r" => InputAction::R,
        "start" => InputAction::Start,
        "select" => InputAction::Select,
        "fast_forward" => InputAction::FastForward,
        "screenshot" => InputAction::Screenshot,
        "toggle_fullscreen" => InputAction::ToggleFullscreen,
        "pause" => InputAction::Pause,
        _ => return None,
    })
}
fn device_name(value: InputDevice) -> &'static str {
    match value {
        InputDevice::Keyboard => "keyboard",
        InputDevice::Gamepad => "gamepad",
        InputDevice::Mouse => "mouse",
        InputDevice::Touch => "touch",
    }
}
fn parse_device(value: &str) -> Option<InputDevice> {
    Some(match value {
        "keyboard" => InputDevice::Keyboard,
        "gamepad" => InputDevice::Gamepad,
        "mouse" => InputDevice::Mouse,
        "touch" => InputDevice::Touch,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let unique = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("relógio monotônico de teste")
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "arkeon-settings-store-{}-{unique}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("criar diretório de teste");
            Self(path)
        }

        fn file(&self) -> PathBuf {
            self.0.join("settings.ini")
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn round_trips_every_preference_group_and_input_binding() {
        let mut settings = ApplicationSettings::default();
        settings.window.mode = WindowMode::Borderless;
        settings.window.width = 1920;
        settings.window.height = 1080;
        settings.screen.presentation = PresentationMode::Remaster;
        settings.screen.dual_orientation = DualScreenOrientation::Horizontal;
        settings.screen.swap_screens = true;
        settings.screen.gap = 12;
        settings.graphics.backend = GraphicsBackend::Vulkan;
        settings.graphics.resolution_2d = ResolutionScale::Multiplier(3);
        settings.graphics.resolution_3d = ResolutionScale::Multiplier(2);
        settings.graphics.anti_aliasing = AntiAliasing::Msaa4x;
        settings.audio.master_volume_percent = 73;
        settings.audio.stereo_balance = -25;
        settings.audio.latency_ms = 90;
        settings.audio.output_mode = AudioOutputMode::Stereo;
        settings.audio.output_device_id = Some("device=áudio;primary".to_owned());
        settings.performance.fast_forward_mode = FastForwardMode::Toggle;
        settings.performance.fast_forward_speed = FastForwardSpeed::FourX;
        settings.interface.theme = InterfaceTheme::Modern;
        settings.interface.scale = UiScale::Integer(2);
        settings.interface.button_glyphs = ButtonGlyphStyle::Xbox;
        settings.interface.instant_text = true;
        settings.interface.transitions = TransitionStyle::Fast;
        settings.interface.battle_backdrop = BattleBackdrop::MapRemaster;
        settings.controls.bindings.push(InputBinding {
            action: InputAction::FastForward,
            device: InputDevice::Keyboard,
            control_code: 0x2a,
            device_slot: None,
        });
        settings.controls.bindings.push(InputBinding {
            action: InputAction::A,
            device: InputDevice::Gamepad,
            control_code: 1,
            device_slot: Some(2),
        });
        settings.controls.vibration_enabled = false;
        settings.diagnostics.show_fps = true;
        settings.diagnostics.show_frame_time = true;
        settings.diagnostics.verbose_runtime_logs = true;

        let encoded = encode_settings(&settings).expect("codificar preferências");
        let (decoded, migrated) = decode_settings(&encoded).expect("decodificar preferências");
        assert!(!migrated);
        assert_eq!(decoded, settings);
    }

    #[test]
    fn rejects_duplicate_and_unknown_fields() {
        let mut encoded = encode_settings(&ApplicationSettings::default()).unwrap();
        encoded.push_str("window.width=1280\n");
        assert!(matches!(
            decode_settings(&encoded),
            Err(SettingsFileError::DuplicateField(_))
        ));

        let mut encoded = encode_settings(&ApplicationSettings::default()).unwrap();
        encoded.push_str("mystery.option=true\n");
        assert!(matches!(
            decode_settings(&encoded),
            Err(SettingsFileError::UnknownField(_))
        ));
    }

    #[test]
    fn migrates_legacy_v0_settings_and_preserves_current_defaults() {
        let legacy = "arkeon_settings=0\nwidth=1600\nheight=900\nfullscreen=true\nvolume=65\nlayout=remaster\norientation=horizontal\ngap=8\n";
        let (settings, migrated) = decode_settings(legacy).expect("migrar esquema legado");
        assert!(migrated);
        assert_eq!(settings.window.mode, WindowMode::Fullscreen);
        assert_eq!(settings.window.width, 1600);
        assert_eq!(settings.audio.master_volume_percent, 65);
        assert_eq!(settings.screen.presentation, PresentationMode::Remaster);
        assert_eq!(
            settings.screen.dual_orientation,
            DualScreenOrientation::Horizontal
        );
        assert_eq!(settings.screen.gap, 8);
        assert!(settings.controls.touch_enabled);
    }

    #[test]
    fn loads_defaults_when_no_file_exists() {
        let directory = TestDirectory::new();
        let outcome = SettingsStore::new(directory.file()).load_or_default();
        assert_eq!(outcome.source, SettingsLoadSource::DefaultsNoFile);
        assert_eq!(outcome.settings, ApplicationSettings::default());
        assert!(outcome.warning.is_none());
    }

    #[test]
    fn saves_and_loads_settings_and_keeps_previous_generation_as_backup() {
        let directory = TestDirectory::new();
        let store = SettingsStore::new(directory.file());
        let first = ApplicationSettings::default();
        store.save(&first).expect("gravar defaults");

        let mut second = first.clone();
        second.audio.master_volume_percent = 42;
        store.save(&second).expect("gravar segunda geração");

        assert!(store.backup_path().exists());
        let outcome = store.load_or_default();
        assert_eq!(outcome.source, SettingsLoadSource::PrimaryFile);
        assert_eq!(outcome.settings, second);
        let (backup, _) =
            decode_settings(&fs::read_to_string(store.backup_path()).unwrap()).unwrap();
        assert_eq!(backup, first);
    }

    #[test]
    fn recovers_from_a_corrupt_primary_using_the_last_good_backup() {
        let directory = TestDirectory::new();
        let store = SettingsStore::new(directory.file());
        let first_generation = ApplicationSettings::default();
        store
            .save(&first_generation)
            .expect("gravar primeira geração");
        let mut second_generation = first_generation.clone();
        second_generation.audio.master_volume_percent = 33;
        store
            .save(&second_generation)
            .expect("gravar segunda geração");
        fs::write(store.path(), "arquivo quebrado").expect("corromper arquivo principal");

        let outcome = store.load_or_default();
        assert_eq!(outcome.source, SettingsLoadSource::RecoveryBackup);
        assert_eq!(outcome.settings, first_generation);
        assert!(outcome.warning.is_some());
    }

    #[test]
    fn uses_defaults_if_primary_and_backup_are_corrupt() {
        let directory = TestDirectory::new();
        let store = SettingsStore::new(directory.file());
        fs::write(store.path(), "primário inválido").expect("criar primário inválido");
        fs::write(store.backup_path(), "backup inválido").expect("criar backup inválido");

        let outcome = store.load_or_default();
        assert_eq!(outcome.source, SettingsLoadSource::DefaultsAfterCorruption);
        assert_eq!(outcome.settings, ApplicationSettings::default());
        assert!(outcome.warning.is_some());
    }

    #[test]
    fn migrates_legacy_file_on_load_and_keeps_legacy_backup() {
        let directory = TestDirectory::new();
        let store = SettingsStore::new(directory.file());
        fs::write(
            store.path(),
            "arkeon_settings=0\nwidth=1600\nheight=900\nfullscreen=false\nvolume=55\n",
        )
        .expect("criar arquivo legado");

        let outcome = store.load_or_default();
        assert_eq!(outcome.source, SettingsLoadSource::MigratedLegacyFile);
        assert_eq!(outcome.settings.window.width, 1600);
        let current = fs::read_to_string(store.path()).expect("ler migração");
        assert!(current.starts_with("arkeon_settings=1\n"));
        assert!(store.backup_path().exists());
    }

    #[test]
    fn refuses_to_read_primary_file_above_the_size_limit() {
        let directory = TestDirectory::new();
        let store = SettingsStore::new(directory.file());
        let oversized = vec![b'x'; MAX_SETTINGS_FILE_BYTES + 1];
        fs::write(store.path(), oversized).expect("criar arquivo maior que o limite");

        let outcome = store.load_or_default();
        assert_eq!(outcome.source, SettingsLoadSource::DefaultsAfterCorruption);
        assert_eq!(outcome.settings, ApplicationSettings::default());
        assert!(
            outcome
                .warning
                .as_deref()
                .is_some_and(|warning| warning.contains("grande demais"))
        );
    }

    #[test]
    fn does_not_replace_a_valid_backup_with_a_corrupt_primary_during_save() {
        let directory = TestDirectory::new();
        let store = SettingsStore::new(directory.file());

        let first_generation = ApplicationSettings::default();
        store
            .save(&first_generation)
            .expect("gravar primeira geração");

        let mut second_generation = first_generation.clone();
        second_generation.audio.master_volume_percent = 65;
        store
            .save(&second_generation)
            .expect("gravar segunda geração");

        fs::write(store.path(), "arquivo corrompido").expect("corromper arquivo principal");

        let mut third_generation = second_generation.clone();
        third_generation.audio.master_volume_percent = 45;
        store
            .save(&third_generation)
            .expect("gravar terceira geração");

        let (backup, _) = decode_settings(
            &fs::read_to_string(store.backup_path()).expect("ler backup preservado"),
        )
        .expect("backup ainda válido");
        assert_eq!(backup, first_generation);
        assert_eq!(store.load_or_default().settings, third_generation);
    }

    #[test]
    fn refuses_invalid_settings_without_overwriting_existing_file() {
        let directory = TestDirectory::new();
        let store = SettingsStore::new(directory.file());
        let defaults = ApplicationSettings::default();
        store.save(&defaults).expect("gravar arquivo inicial");
        let before = fs::read(store.path()).expect("ler arquivo inicial");

        let mut invalid = defaults;
        invalid.audio.master_volume_percent = 101;
        assert!(matches!(
            store.save(&invalid),
            Err(SettingsStoreError::Validation(_))
        ));
        assert_eq!(fs::read(store.path()).unwrap(), before);
    }
}
