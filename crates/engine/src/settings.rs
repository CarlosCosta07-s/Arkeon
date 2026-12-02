//! Modelo tipado das preferências do aplicativo Arkeon.
//!
//! Este módulo descreve somente preferências do host. Opções originais salvas
//! no arquivo de progresso de Pokémon Platinum permanecem em um modelo separado
//! e só serão conectadas depois da auditoria dos respectivos campos do save.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Versão atual do esquema de preferências do aplicativo.
pub const SETTINGS_SCHEMA_VERSION: u32 = 1;
/// Limite inferior de largura e altura aceito para a geometria da janela.
pub const MIN_WINDOW_DIMENSION: u32 = 320;
/// Limite superior de largura e altura aceito para a geometria da janela.
pub const MAX_WINDOW_DIMENSION: u32 = 16_384;
/// Maior escala inteira de composição 2D configurável.
pub const MAX_2D_SCALE: u8 = 10;
/// Maior multiplicador de resolução interna 3D configurável.
pub const MAX_3D_SCALE: u8 = 6;
/// Maior espaço lógico entre as telas DS.
pub const MAX_SCREEN_GAP: u16 = 64;
/// Maior volume principal em porcentagem.
pub const MAX_VOLUME_PERCENT: u8 = 100;
/// Menor latência de áudio configurável em milissegundos.
pub const MIN_AUDIO_LATENCY_MS: u16 = 10;
/// Maior latência de áudio configurável em milissegundos.
pub const MAX_AUDIO_LATENCY_MS: u16 = 250;
/// Tamanho máximo do identificador de dispositivo de áudio.
pub const MAX_AUDIO_DEVICE_ID_LENGTH: usize = 256;

/// Modo de janela escolhido pelo usuário.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WindowMode {
    /// Janela redimensionável com bordas e controles do sistema.
    #[default]
    Windowed,
    /// Janela sem bordas que ocupa a área de trabalho.
    Borderless,
    /// Tela cheia exclusiva ou equivalente fornecido pela plataforma.
    Fullscreen,
}

/// Preferências de apresentação da janela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowSettings {
    /// Modo de janela solicitado.
    pub mode: WindowMode,
    /// Largura lógica solicitada, em pixels.
    pub width: u32,
    /// Altura lógica solicitada, em pixels.
    pub height: u32,
    /// Se a geometria deve ser lembrada entre execuções.
    pub remember_geometry: bool,
}

impl Default for WindowSettings {
    fn default() -> Self {
        Self {
            mode: WindowMode::Windowed,
            width: 1280,
            height: 720,
            remember_geometry: true,
        }
    }
}

/// Modo de apresentação das telas Nintendo DS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PresentationMode {
    /// Duas telas preservadas, com orientação e ordem configuráveis.
    #[default]
    DualScreen,
    /// Canvas único widescreen com composição específica por cena.
    Remaster,
}

/// Orientação das duas telas no modo clássico.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DualScreenOrientation {
    /// Tela superior acima da inferior.
    #[default]
    Vertical,
    /// Tela superior à esquerda da inferior.
    Horizontal,
}

/// Preferências do layout de apresentação.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenSettings {
    /// Modo Dual ou Remaster.
    pub presentation: PresentationMode,
    /// Orientação usada quando o modo Dual está ativo.
    pub dual_orientation: DualScreenOrientation,
    /// Inverte a posição visual das telas sem alterar a identidade do toque.
    pub swap_screens: bool,
    /// Espaço lógico entre as telas no modo Dual.
    pub gap: u16,
    /// Se deve preferir escala inteira quando ela couber na janela.
    pub integer_scaling: bool,
}

impl Default for ScreenSettings {
    fn default() -> Self {
        Self {
            presentation: PresentationMode::DualScreen,
            dual_orientation: DualScreenOrientation::Vertical,
            swap_screens: false,
            gap: 0,
            integer_scaling: true,
        }
    }
}

/// Backend gráfico solicitado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GraphicsBackend {
    /// Deixa a plataforma selecionar o backend disponível e validado.
    #[default]
    Automatic,
    /// Backend OpenGL.
    OpenGl,
    /// Backend Vulkan.
    Vulkan,
    /// Backend Direct3D 12.
    Direct3D12,
}

/// Política para composição acelerada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AccelerationMode {
    /// Seleção automática por capacidade e compatibilidade.
    #[default]
    Automatic,
    /// Usar composição em software.
    Software,
    /// Solicitar caminho acelerado quando implementado.
    Hardware,
}

/// Escala de resolução interna.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResolutionScale {
    /// A plataforma escolhe uma resolução adequada ao espaço disponível.
    #[default]
    Automatic,
    /// Multiplicador inteiro da resolução nativa.
    Multiplier(u8),
}

/// Filtro aplicado ao ampliar a imagem 2D.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PixelFilter {
    /// Preserva pixels nítidos sem interpolação.
    #[default]
    Nearest,
    /// Usa interpolação linear.
    Linear,
}

/// Nível de antialiasing solicitado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AntiAliasing {
    /// Sem antialiasing adicional.
    #[default]
    Off,
    /// Multisampling 2×.
    Msaa2x,
    /// Multisampling 4×.
    Msaa4x,
    /// Multisampling 8×.
    Msaa8x,
}

/// Preferências de renderização.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GraphicsSettings {
    /// Backend gráfico solicitado.
    pub backend: GraphicsBackend,
    /// Política de aceleração da composição 2D.
    pub acceleration_2d: AccelerationMode,
    /// Política de aceleração da renderização 3D.
    pub acceleration_3d: AccelerationMode,
    /// Resolução interna 2D.
    pub resolution_2d: ResolutionScale,
    /// Resolução interna 3D.
    pub resolution_3d: ResolutionScale,
    /// Filtro de ampliação 2D.
    pub pixel_filter: PixelFilter,
    /// Nível de antialiasing.
    pub anti_aliasing: AntiAliasing,
    /// Se o efeito de contorno 3D deve ser solicitado.
    pub edge_marking: bool,
    /// Se a névoa climática deve ser mostrada quando a cena a suportar.
    pub weather_haze: bool,
}

impl Default for GraphicsSettings {
    fn default() -> Self {
        Self {
            backend: GraphicsBackend::Automatic,
            acceleration_2d: AccelerationMode::Automatic,
            acceleration_3d: AccelerationMode::Automatic,
            resolution_2d: ResolutionScale::Automatic,
            resolution_3d: ResolutionScale::Automatic,
            pixel_filter: PixelFilter::Nearest,
            anti_aliasing: AntiAliasing::Off,
            edge_marking: false,
            weather_haze: true,
        }
    }
}

/// Modo de saída de áudio solicitado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AudioOutputMode {
    /// Deixa o host escolher a saída disponível.
    #[default]
    Automatic,
    /// Solicita saída mono.
    Mono,
    /// Solicita saída estéreo.
    Stereo,
}

/// Preferências do dispositivo e da mistura de áudio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioSettings {
    /// Volume principal, de 0 a 100.
    pub master_volume_percent: u8,
    /// Balanço estéreo de -100 (esquerda) a 100 (direita).
    pub stereo_balance: i8,
    /// Latência desejada do buffer em milissegundos.
    pub latency_ms: u16,
    /// Modo de saída mono/estéreo.
    pub output_mode: AudioOutputMode,
    /// Identificador fornecido pelo host, ou None para seleção automática.
    pub output_device_id: Option<String>,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            master_volume_percent: 100,
            stereo_balance: 0,
            latency_ms: 60,
            output_mode: AudioOutputMode::Automatic,
            output_device_id: None,
        }
    }
}

/// Política de acionamento do avanço rápido.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FastForwardMode {
    /// Avanço rápido somente enquanto o comando estiver pressionado.
    #[default]
    Hold,
    /// Alterna entre ligado e desligado a cada acionamento.
    Toggle,
}

/// Velocidade de avanço rápido.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FastForwardSpeed {
    /// Duas vezes a cadência de simulação, quando seguro.
    #[default]
    TwoX,
    /// Quatro vezes a cadência de simulação, quando seguro.
    FourX,
    /// Sem limite de apresentação imposto pelo avanço rápido.
    Unlimited,
}

/// Preferências de sincronização e cadência.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PerformanceSettings {
    /// Sincroniza a apresentação com a atualização do monitor quando disponível.
    pub vsync: bool,
    /// Permite descartar somente apresentações atrasadas; a lógica não é pulada.
    pub drop_late_presentations: bool,
    /// Modo de acionamento do avanço rápido.
    pub fast_forward_mode: FastForwardMode,
    /// Velocidade solicitada pelo avanço rápido.
    pub fast_forward_speed: FastForwardSpeed,
}

impl Default for PerformanceSettings {
    fn default() -> Self {
        Self {
            vsync: true,
            drop_late_presentations: true,
            fast_forward_mode: FastForwardMode::Hold,
            fast_forward_speed: FastForwardSpeed::TwoX,
        }
    }
}

/// Tema visual próprio do Arkeon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InterfaceTheme {
    /// Tema que prioriza a apresentação clássica das duas telas.
    #[default]
    Classic,
    /// Tema moderno, com painéis e navegação adaptáveis.
    Modern,
    /// Tema integrado ao canvas único widescreen.
    Remaster,
}

/// Escala da interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UiScale {
    /// Seleciona escala conforme DPI e tamanho de janela.
    #[default]
    Automatic,
    /// Multiplicador inteiro fixo.
    Integer(u8),
}

/// Família visual dos ícones de botões.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonGlyphStyle {
    /// Usa automaticamente o dispositivo de entrada ativo.
    #[default]
    Automatic,
    /// Símbolos genéricos.
    Generic,
    /// Ícones associados à família Nintendo.
    Nintendo,
    /// Ícones associados à família Xbox.
    Xbox,
    /// Ícones associados à família PlayStation.
    PlayStation,
}

/// Política de transição entre cenas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TransitionStyle {
    /// Usa a transição definida pelo jogo.
    #[default]
    Original,
    /// Solicita transições mais rápidas sem omitir etapas de lógica.
    Fast,
    /// Solicita transições contínuas quando a cena permitir.
    Seamless,
}

/// Fundo solicitado para batalhas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BattleBackdrop {
    /// Usa o fundo original de batalha de Pokémon Platinum.
    #[default]
    Original,
    /// Usa o mapa 3D local quando existir uma composição Remaster validada.
    MapRemaster,
}

/// Preferências de interface e acessibilidade visual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InterfaceSettings {
    /// Tema visual selecionado.
    pub theme: InterfaceTheme,
    /// Escala dos elementos de interface.
    pub scale: UiScale,
    /// Família de ícones de botões.
    pub button_glyphs: ButtonGlyphStyle,
    /// Se o texto do jogo pode ser apresentado imediatamente quando seguro.
    pub instant_text: bool,
    /// Política de transição de cenas solicitada.
    pub transitions: TransitionStyle,
    /// Fundo de batalha solicitado quando a cena Remaster estiver pronta.
    pub battle_backdrop: BattleBackdrop,
}

impl Default for InterfaceSettings {
    fn default() -> Self {
        Self {
            theme: InterfaceTheme::Classic,
            scale: UiScale::Automatic,
            button_glyphs: ButtonGlyphStyle::Automatic,
            instant_text: false,
            transitions: TransitionStyle::Original,
            battle_backdrop: BattleBackdrop::Original,
        }
    }
}

/// Ação lógica do jogo ou do aplicativo que pode receber uma entrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputAction {
    /// Direção para cima.
    Up,
    /// Direção para baixo.
    Down,
    /// Direção para a esquerda.
    Left,
    /// Direção para a direita.
    Right,
    /// Botão A.
    A,
    /// Botão B.
    B,
    /// Botão X.
    X,
    /// Botão Y.
    Y,
    /// Botão L.
    L,
    /// Botão R.
    R,
    /// Botão Start.
    Start,
    /// Botão Select.
    Select,
    /// Avanço rápido do aplicativo.
    FastForward,
    /// Captura de tela do aplicativo.
    Screenshot,
    /// Alterna janela e tela cheia.
    ToggleFullscreen,
    /// Pausa ou retoma a sessão.
    Pause,
}

/// Tipo físico de dispositivo que pode fornecer uma entrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputDevice {
    /// Teclado físico.
    Keyboard,
    /// Controle de jogo.
    Gamepad,
    /// Botão de mouse.
    Mouse,
    /// Região lógica da tela de toque.
    Touch,
}

/// Associação de uma entrada física a uma ação lógica.
///
/// O código é normalizado pelo adaptador de plataforma; não é um código bruto
/// de SDL, DirectInput, Android ou de qualquer backend específico.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputBinding {
    /// Ação que será acionada.
    pub action: InputAction,
    /// Tipo do dispositivo.
    pub device: InputDevice,
    /// Código normalizado da tecla, botão ou região.
    pub control_code: u32,
    /// Índice do dispositivo, ou None para qualquer dispositivo desse tipo.
    pub device_slot: Option<u8>,
}

/// Preferências de controles, remapeamento e toque.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlsSettings {
    /// Associações configuradas pelo usuário.
    pub bindings: Vec<InputBinding>,
    /// Habilita entrada pela tela de toque quando a plataforma a oferece.
    pub touch_enabled: bool,
    /// Habilita vibração quando o dispositivo e a plataforma oferecem suporte.
    pub vibration_enabled: bool,
}

impl Default for ControlsSettings {
    fn default() -> Self {
        Self {
            bindings: Vec::new(),
            touch_enabled: true,
            vibration_enabled: true,
        }
    }
}

/// Preferências dos indicadores de diagnóstico.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DiagnosticsSettings {
    /// Mostra o contador de quadros por segundo.
    pub show_fps: bool,
    /// Mostra o tempo de composição e apresentação do frame.
    pub show_frame_time: bool,
    /// Mostra informações do backend gráfico ativo.
    pub show_graphics_backend: bool,
    /// Habilita logs detalhados do runtime.
    pub verbose_runtime_logs: bool,
}

/// Preferências do aplicativo, separadas dos dados do save do jogo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplicationSettings {
    /// Versão do esquema de preferências.
    pub schema_version: u32,
    /// Configuração da janela.
    pub window: WindowSettings,
    /// Composição das telas DS.
    pub screen: ScreenSettings,
    /// Preferências de renderização.
    pub graphics: GraphicsSettings,
    /// Preferências de áudio.
    pub audio: AudioSettings,
    /// Cadência e avanço rápido.
    pub performance: PerformanceSettings,
    /// Preferências de interface.
    pub interface: InterfaceSettings,
    /// Preferências de entrada.
    pub controls: ControlsSettings,
    /// Preferências de diagnóstico.
    pub diagnostics: DiagnosticsSettings,
}

impl Default for ApplicationSettings {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            window: WindowSettings::default(),
            screen: ScreenSettings::default(),
            graphics: GraphicsSettings::default(),
            audio: AudioSettings::default(),
            performance: PerformanceSettings::default(),
            interface: InterfaceSettings::default(),
            controls: ControlsSettings::default(),
            diagnostics: DiagnosticsSettings::default(),
        }
    }
}

/// Erro encontrado ao validar preferências antes de aplicá-las.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsValidationError {
    /// A versão armazenada não é suportada pelo leitor atual.
    UnsupportedSchemaVersion {
        /// Versão encontrada.
        actual: u32,
        /// Versão aceita por esta implementação.
        supported: u32,
    },
    /// Largura da janela fora do intervalo seguro.
    InvalidWindowWidth(u32),
    /// Altura da janela fora do intervalo seguro.
    InvalidWindowHeight(u32),
    /// Espaço entre telas maior que o intervalo definido.
    ScreenGapTooLarge(u16),
    /// Escala 2D fora do intervalo suportado pelo modelo.
    Invalid2dScale(u8),
    /// Escala 3D fora do intervalo suportado pelo modelo.
    Invalid3dScale(u8),
    /// Escala de interface fora do intervalo suportado pelo modelo.
    InvalidUiScale(u8),
    /// Volume principal maior que 100%.
    InvalidMasterVolume(u8),
    /// Balanço estéreo fora de -100..=100.
    InvalidStereoBalance(i8),
    /// Latência fora do intervalo configurável.
    InvalidAudioLatency(u16),
    /// Identificador de dispositivo de áudio inválido.
    InvalidAudioDeviceId,
    /// Duas ações diferentes disputam a mesma entrada física.
    ConflictingInputBindings {
        /// Índice da primeira associação.
        first: usize,
        /// Índice da associação conflitante.
        second: usize,
    },
}

impl Display for SettingsValidationError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedSchemaVersion { actual, supported } => write!(
                formatter,
                "versão de preferências {actual} não suportada (versão atual: {supported})"
            ),
            Self::InvalidWindowWidth(value) => {
                write!(formatter, "largura de janela inválida: {value}")
            }
            Self::InvalidWindowHeight(value) => {
                write!(formatter, "altura de janela inválida: {value}")
            }
            Self::ScreenGapTooLarge(value) => {
                write!(formatter, "espaço entre telas inválido: {value}")
            }
            Self::Invalid2dScale(value) => write!(formatter, "escala 2D inválida: {value}"),
            Self::Invalid3dScale(value) => write!(formatter, "escala 3D inválida: {value}"),
            Self::InvalidUiScale(value) => {
                write!(formatter, "escala de interface inválida: {value}")
            }
            Self::InvalidMasterVolume(value) => {
                write!(formatter, "volume principal inválido: {value}")
            }
            Self::InvalidStereoBalance(value) => {
                write!(formatter, "balanço estéreo inválido: {value}")
            }
            Self::InvalidAudioLatency(value) => {
                write!(formatter, "latência de áudio inválida: {value} ms")
            }
            Self::InvalidAudioDeviceId => {
                formatter.write_str("identificador de dispositivo de áudio inválido")
            }
            Self::ConflictingInputBindings { first, second } => write!(
                formatter,
                "associações de entrada conflitantes nos índices {first} e {second}"
            ),
        }
    }
}

impl Error for SettingsValidationError {}

impl ApplicationSettings {
    /// Valida o esquema e todos os valores antes de aplicá-los ao host.
    pub fn validate(&self) -> Result<(), SettingsValidationError> {
        if self.schema_version != SETTINGS_SCHEMA_VERSION {
            return Err(SettingsValidationError::UnsupportedSchemaVersion {
                actual: self.schema_version,
                supported: SETTINGS_SCHEMA_VERSION,
            });
        }

        if !(MIN_WINDOW_DIMENSION..=MAX_WINDOW_DIMENSION).contains(&self.window.width) {
            return Err(SettingsValidationError::InvalidWindowWidth(
                self.window.width,
            ));
        }
        if !(MIN_WINDOW_DIMENSION..=MAX_WINDOW_DIMENSION).contains(&self.window.height) {
            return Err(SettingsValidationError::InvalidWindowHeight(
                self.window.height,
            ));
        }
        if self.screen.gap > MAX_SCREEN_GAP {
            return Err(SettingsValidationError::ScreenGapTooLarge(self.screen.gap));
        }
        if let ResolutionScale::Multiplier(value) = self.graphics.resolution_2d {
            if !(1..=MAX_2D_SCALE).contains(&value) {
                return Err(SettingsValidationError::Invalid2dScale(value));
            }
        }
        if let ResolutionScale::Multiplier(value) = self.graphics.resolution_3d {
            if !(1..=MAX_3D_SCALE).contains(&value) {
                return Err(SettingsValidationError::Invalid3dScale(value));
            }
        }
        if let UiScale::Integer(value) = self.interface.scale {
            if !(1..=8).contains(&value) {
                return Err(SettingsValidationError::InvalidUiScale(value));
            }
        }
        if self.audio.master_volume_percent > MAX_VOLUME_PERCENT {
            return Err(SettingsValidationError::InvalidMasterVolume(
                self.audio.master_volume_percent,
            ));
        }
        if !(-100..=100).contains(&self.audio.stereo_balance) {
            return Err(SettingsValidationError::InvalidStereoBalance(
                self.audio.stereo_balance,
            ));
        }
        if !(MIN_AUDIO_LATENCY_MS..=MAX_AUDIO_LATENCY_MS).contains(&self.audio.latency_ms) {
            return Err(SettingsValidationError::InvalidAudioLatency(
                self.audio.latency_ms,
            ));
        }
        if self
            .audio
            .output_device_id
            .as_ref()
            .is_some_and(|id| id.trim().is_empty() || id.len() > MAX_AUDIO_DEVICE_ID_LENGTH)
        {
            return Err(SettingsValidationError::InvalidAudioDeviceId);
        }

        for (second, binding) in self.controls.bindings.iter().enumerate() {
            for (first, previous) in self.controls.bindings[..second].iter().enumerate() {
                let same_physical_input = binding.device == previous.device
                    && binding.control_code == previous.control_code
                    && (binding.device_slot.is_none()
                        || previous.device_slot.is_none()
                        || binding.device_slot == previous.device_slot);
                if same_physical_input && binding.action != previous.action {
                    return Err(SettingsValidationError::ConflictingInputBindings {
                        first,
                        second,
                    });
                }
            }
        }

        Ok(())
    }

    /// Restaura todas as preferências do aplicativo para os valores padrão.
    ///
    /// Opções originais do jogo, saves e dados de mods não são alterados.
    pub fn reset_to_defaults(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_application_settings_are_valid() {
        let settings = ApplicationSettings::default();
        assert_eq!(settings.schema_version, SETTINGS_SCHEMA_VERSION);
        assert_eq!(settings.validate(), Ok(()));
        assert!(settings.controls.touch_enabled);
    }

    #[test]
    fn rejects_unsupported_schema_version() {
        let mut settings = ApplicationSettings::default();
        settings.schema_version += 1;
        assert_eq!(
            settings.validate(),
            Err(SettingsValidationError::UnsupportedSchemaVersion {
                actual: SETTINGS_SCHEMA_VERSION + 1,
                supported: SETTINGS_SCHEMA_VERSION,
            })
        );
    }

    #[test]
    fn rejects_window_geometry_outside_safe_range() {
        let mut settings = ApplicationSettings::default();
        settings.window.width = 100;
        assert_eq!(
            settings.validate(),
            Err(SettingsValidationError::InvalidWindowWidth(100))
        );

        settings.window.width = 1280;
        settings.window.height = MAX_WINDOW_DIMENSION + 1;
        assert_eq!(
            settings.validate(),
            Err(SettingsValidationError::InvalidWindowHeight(
                MAX_WINDOW_DIMENSION + 1
            ))
        );
    }

    #[test]
    fn rejects_unsupported_render_and_ui_scales() {
        let mut settings = ApplicationSettings::default();
        settings.graphics.resolution_2d = ResolutionScale::Multiplier(MAX_2D_SCALE + 1);
        assert_eq!(
            settings.validate(),
            Err(SettingsValidationError::Invalid2dScale(MAX_2D_SCALE + 1))
        );

        settings.graphics.resolution_2d = ResolutionScale::Automatic;
        settings.graphics.resolution_3d = ResolutionScale::Multiplier(MAX_3D_SCALE + 1);
        assert_eq!(
            settings.validate(),
            Err(SettingsValidationError::Invalid3dScale(MAX_3D_SCALE + 1))
        );

        settings.graphics.resolution_3d = ResolutionScale::Automatic;
        settings.interface.scale = UiScale::Integer(0);
        assert_eq!(
            settings.validate(),
            Err(SettingsValidationError::InvalidUiScale(0))
        );
    }

    #[test]
    fn rejects_audio_values_outside_their_ranges() {
        let mut settings = ApplicationSettings::default();
        settings.audio.master_volume_percent = MAX_VOLUME_PERCENT + 1;
        assert_eq!(
            settings.validate(),
            Err(SettingsValidationError::InvalidMasterVolume(
                MAX_VOLUME_PERCENT + 1
            ))
        );

        settings.audio.master_volume_percent = MAX_VOLUME_PERCENT;
        settings.audio.stereo_balance = 101;
        assert_eq!(
            settings.validate(),
            Err(SettingsValidationError::InvalidStereoBalance(101))
        );

        settings.audio.stereo_balance = 0;
        settings.audio.latency_ms = MAX_AUDIO_LATENCY_MS + 1;
        assert_eq!(
            settings.validate(),
            Err(SettingsValidationError::InvalidAudioLatency(
                MAX_AUDIO_LATENCY_MS + 1
            ))
        );
    }

    #[test]
    fn rejects_two_actions_bound_to_the_same_physical_input() {
        let mut settings = ApplicationSettings::default();
        settings.controls.bindings = vec![
            InputBinding {
                action: InputAction::A,
                device: InputDevice::Keyboard,
                control_code: 42,
                device_slot: None,
            },
            InputBinding {
                action: InputAction::B,
                device: InputDevice::Keyboard,
                control_code: 42,
                device_slot: None,
            },
        ];
        assert_eq!(
            settings.validate(),
            Err(SettingsValidationError::ConflictingInputBindings {
                first: 0,
                second: 1,
            })
        );
    }

    #[test]
    fn reset_restores_application_preferences_without_touching_game_save_data() {
        let mut settings = ApplicationSettings::default();
        settings.audio.master_volume_percent = 17;
        settings.screen.presentation = PresentationMode::Remaster;
        settings.reset_to_defaults();

        assert_eq!(settings.audio.master_volume_percent, 100);
        assert_eq!(settings.screen.presentation, PresentationMode::DualScreen);
        assert_eq!(settings.validate(), Ok(()));
    }
}
