//! Planejamento das transições de áudio definidas por Pokémon Platinum.
//!
//! O roteamento é derivado dos contratos públicos de SoundScene em
//! pret/pokeplatinum/include/sound.h e Sound_SetSceneAndPlayBGM em
//! pret/pokeplatinum/src/sound.c na revisão fixada pelo Arkeon. Este módulo
//! não carrega grupos SDAT nem inicia playback por conta própria.

/// Primeiro valor após as cenas principais, SOUND_SCENE_MAX na fonte.
pub const PLATINUM_SOUND_SCENE_MAX: u8 = 51;
/// Primeira subcena com carregamento de recursos próprio.
pub const PLATINUM_SOUND_SUBSCENE_FIRST: u8 = PLATINUM_SOUND_SCENE_MAX;
/// Última subcena roteada pelo controlador fixado.
pub const PLATINUM_SOUND_SUBSCENE_LAST: u8 = 68;

/// Perfil de canais/reverb selecionado pelo código de cena Platinum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatinumAudioSceneChannelProfile {
    /// Mantém a configuração atual; a cena não a altera diretamente.
    Preserve,
    /// Perfil normal aplicado à cena de campo e à cena 2.
    Default,
    /// Perfil do título.
    Title,
    /// Perfil do encerramento.
    Ending,
}

/// Ação que o dispatcher Platinum precisa realizar para a cena solicitada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatinumAudioSceneAction {
    /// Reconfigura áudio de campo, toca BGM e zera o atraso de fanfarra.
    FieldBgm,
    /// Executa a troca de música de batalha.
    BattleBgm,
    /// Executa a rota especial da cena 11.
    Scene11Bgm,
    /// Executa a troca de música do Contest.
    ContestBgm,
    /// Executa a rota especial da cena 7.
    Scene7Bgm,
    /// Carrega os recursos da subcena sem iniciar o BGM recebido.
    LoadSubSceneSoundData,
    /// Toca o BGM de título com o perfil de canais do título.
    TitleBgm,
    /// Toca o BGM de encerramento com o perfil de canais de ending.
    EndingBgm,
    /// Toca o BGM da cena 2 com o perfil normal.
    Scene2Bgm,
    /// Toca o BGM pela rota genérica de cutscene.
    CutsceneBgm,
    /// A fonte retorna sucesso para a mudança, mas não executa ação neste switch.
    NoAudioOperation,
}

/// Plano da mudança aceita pelo controlador de cenas Platinum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumAudioScenePlan {
    /// Identificador de cena solicitado pelo jogo.
    pub scene: u8,
    /// Sequência SDAT recebida pelo callsite; subcenas de recursos não a tocam.
    pub bgm_id: u16,
    /// Rota de áudio observada para a cena.
    pub action: PlatinumAudioSceneAction,
    /// Perfil de canais/reverb pedido para a cena.
    pub channel_profile: PlatinumAudioSceneChannelProfile,
    /// Indica que a rota de campo zera o atraso de fanfarra.
    pub reset_fanfare_delay: bool,
}

/// Resultado de uma solicitação de mudança de cena.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatinumAudioSceneDecision {
    /// A cena principal ou a subcena já era a solicitada; o jogo não reinicia o áudio.
    Unchanged,
    /// A cena mudou e este plano descreve a rota correspondente.
    Changed(PlatinumAudioScenePlan),
}

/// Estado principal/subcena mantido pelo áudio de Pokémon Platinum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumAudioSceneController {
    main_scene: u8,
    sub_scene: u8,
}

impl Default for PlatinumAudioSceneController {
    fn default() -> Self {
        Self::new()
    }
}

impl PlatinumAudioSceneController {
    /// Cria o estado de cena zerado, como os parâmetros iniciais do SoundSystem.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            main_scene: 0,
            sub_scene: 0,
        }
    }

    /// Cena principal atualmente registrada.
    #[must_use]
    pub const fn main_scene(&self) -> u8 {
        self.main_scene
    }

    /// Subcena atualmente registrada.
    #[must_use]
    pub const fn sub_scene(&self) -> u8 {
        self.sub_scene
    }

    /// Aplica as regras de identidade de cena e produz a rota observada no jogo.
    ///
    /// Cenas abaixo de SOUND_SCENE_MAX comparam/substituem a cena principal e
    /// limpam a subcena. Valores a partir de SOUND_SCENE_MAX comparam e trocam
    /// somente a subcena. Solicitar novamente a cena corrente não produz plano.
    pub fn request(&mut self, scene: u8, bgm_id: u16) -> PlatinumAudioSceneDecision {
        if scene < PLATINUM_SOUND_SCENE_MAX {
            if self.main_scene == scene {
                return PlatinumAudioSceneDecision::Unchanged;
            }
            self.main_scene = scene;
            self.sub_scene = 0;
        } else {
            if self.sub_scene == scene {
                return PlatinumAudioSceneDecision::Unchanged;
            }
            self.sub_scene = scene;
        }

        let (action, channel_profile, reset_fanfare_delay) = match scene {
            4 => (
                PlatinumAudioSceneAction::FieldBgm,
                PlatinumAudioSceneChannelProfile::Default,
                true,
            ),
            5 => (
                PlatinumAudioSceneAction::BattleBgm,
                PlatinumAudioSceneChannelProfile::Preserve,
                false,
            ),
            6 => (
                PlatinumAudioSceneAction::ContestBgm,
                PlatinumAudioSceneChannelProfile::Preserve,
                false,
            ),
            7 => (
                PlatinumAudioSceneAction::Scene7Bgm,
                PlatinumAudioSceneChannelProfile::Preserve,
                false,
            ),
            11 => (
                PlatinumAudioSceneAction::Scene11Bgm,
                PlatinumAudioSceneChannelProfile::Preserve,
                false,
            ),
            1 => (
                PlatinumAudioSceneAction::TitleBgm,
                PlatinumAudioSceneChannelProfile::Title,
                false,
            ),
            14 => (
                PlatinumAudioSceneAction::EndingBgm,
                PlatinumAudioSceneChannelProfile::Ending,
                false,
            ),
            2 => (
                PlatinumAudioSceneAction::Scene2Bgm,
                PlatinumAudioSceneChannelProfile::Default,
                false,
            ),
            3 | 8..=10 | 12..=23 => (
                PlatinumAudioSceneAction::CutsceneBgm,
                PlatinumAudioSceneChannelProfile::Preserve,
                false,
            ),
            PLATINUM_SOUND_SUBSCENE_FIRST..=PLATINUM_SOUND_SUBSCENE_LAST => (
                PlatinumAudioSceneAction::LoadSubSceneSoundData,
                PlatinumAudioSceneChannelProfile::Preserve,
                false,
            ),
            _ => (
                PlatinumAudioSceneAction::NoAudioOperation,
                PlatinumAudioSceneChannelProfile::Preserve,
                false,
            ),
        };

        PlatinumAudioSceneDecision::Changed(PlatinumAudioScenePlan {
            scene,
            bgm_id,
            action,
            channel_profile,
            reset_fanfare_delay,
        })
    }
}
