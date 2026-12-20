//! Resolução de cenas para o modo One Screen de Pokémon Platinum.
//!
//! As receitas selecionam motores/camadas lógicos, não a posição física TOP
//! ou BOTTOM. Isso é importante porque GX_SetDispSelect pode inverter os dois
//! motores durante menus e aplicativos do jogo.

use crate::battle_remaster::{BattleFormat, BattleRemasterLayout, BattleUiPage};
use crate::display_layout::{REMASTER_UI_LOGICAL_HEIGHT, REMASTER_UI_LOGICAL_WIDTH, Rect};

/// Política de apresentação escolhida nas configurações do aplicativo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentationMode {
    /// Preserva as duas telas físicas do Nintendo DS.
    DualScreen,
    /// Tenta uma receita de cena em um único canvas Remaster.
    OneScreenRemaster,
}

/// Cena de Platinum identificada pelo runtime do jogo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatinumScene {
    /// Campo e exploração.
    Field,
    /// Cena principal de batalha.
    Battle,
    /// Aplicativo, overlay ou estado ainda sem receita específica.
    Unmapped,
}

/// Fonte lógica de um elemento da receita.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneLayerSource {
    /// Composição do motor principal, incluindo BG, OBJ, janelas e 3D.
    MainEngineComposite,
    /// Widgets de interface redesenhados a partir do estado real de batalha.
    BattleRemasterUi,
}

/// Camada ordenada de uma receita de cena.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SceneLayer {
    /// Origem lógica do conteúdo.
    pub source: SceneLayerSource,
    /// Retângulo de destino na grade Remaster.
    pub destination: Rect,
}

/// Receita de uma cena reconhecida no modo One Screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneRecipe {
    scene: PlatinumScene,
    canvas_width: u32,
    canvas_height: u32,
    layers: Vec<SceneLayer>,
    battle_layout: Option<BattleRemasterLayout>,
}

impl SceneRecipe {
    /// Cena da receita.
    #[must_use]
    pub const fn scene(&self) -> PlatinumScene {
        self.scene
    }

    /// Dimensões lógicas do canvas.
    #[must_use]
    pub const fn canvas_size(&self) -> (u32, u32) {
        (self.canvas_width, self.canvas_height)
    }

    /// Camadas na ordem de desenho, do fundo para a frente.
    #[must_use]
    pub fn layers(&self) -> &[SceneLayer] {
        &self.layers
    }

    /// Layout de HUD/controles quando a receita é uma batalha.
    #[must_use]
    pub fn battle_layout(&self) -> Option<&BattleRemasterLayout> {
        self.battle_layout.as_ref()
    }
}

/// Resultado da resolução de uma cena.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScenePlan {
    /// Apresentação clássica com as duas telas.
    DualScreen,
    /// Receita One Screen reconhecida.
    OneScreen(SceneRecipe),
    /// A cena ainda não tem receita: preservar a apresentação dual.
    DualScreenFallback {
        /// Cena que não possui uma receita One Screen aprovada.
        scene: PlatinumScene,
    },
}

/// Resolve a apresentação sem adivinhar cenas por amostragem de pixels.
///
/// O runtime deve obter scene do estado/processo real de Platinum. Uma cena
/// desconhecida volta ao modo dual em vez de perder conteúdo silenciosamente.
#[must_use]
pub fn resolve_scene(
    mode: PresentationMode,
    scene: PlatinumScene,
    battle_format: BattleFormat,
    battle_page: BattleUiPage,
) -> ScenePlan {
    if mode == PresentationMode::DualScreen {
        return ScenePlan::DualScreen;
    }

    let full_canvas = Rect::new(0, 0, REMASTER_UI_LOGICAL_WIDTH, REMASTER_UI_LOGICAL_HEIGHT);
    let centered_ds_view = Rect::new(80, 0, 480, REMASTER_UI_LOGICAL_HEIGHT);

    match scene {
        PlatinumScene::Field => ScenePlan::OneScreen(SceneRecipe {
            scene,
            canvas_width: REMASTER_UI_LOGICAL_WIDTH,
            canvas_height: REMASTER_UI_LOGICAL_HEIGHT,
            layers: vec![SceneLayer {
                source: SceneLayerSource::MainEngineComposite,
                destination: centered_ds_view,
            }],
            battle_layout: None,
        }),
        PlatinumScene::Battle => {
            let Ok(layout) = BattleRemasterLayout::new(battle_format, battle_page) else {
                return ScenePlan::DualScreenFallback { scene };
            };
            ScenePlan::OneScreen(SceneRecipe {
                scene,
                canvas_width: REMASTER_UI_LOGICAL_WIDTH,
                canvas_height: REMASTER_UI_LOGICAL_HEIGHT,
                layers: vec![
                    SceneLayer {
                        source: SceneLayerSource::MainEngineComposite,
                        destination: centered_ds_view,
                    },
                    SceneLayer {
                        source: SceneLayerSource::BattleRemasterUi,
                        destination: full_canvas,
                    },
                ],
                battle_layout: Some(layout),
            })
        }
        PlatinumScene::Unmapped => ScenePlan::DualScreenFallback { scene },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_mode_always_keeps_both_ds_screens() {
        assert_eq!(
            resolve_scene(
                PresentationMode::DualScreen,
                PlatinumScene::Battle,
                BattleFormat::Double,
                BattleUiPage::Moves,
            ),
            ScenePlan::DualScreen
        );
    }

    #[test]
    fn field_recipe_uses_the_main_engine_without_assuming_top_or_bottom() {
        let ScenePlan::OneScreen(recipe) = resolve_scene(
            PresentationMode::OneScreenRemaster,
            PlatinumScene::Field,
            BattleFormat::Single,
            BattleUiPage::Action,
        ) else {
            panic!("campo tem uma receita One Screen");
        };

        assert_eq!(recipe.canvas_size(), (640, 360));
        assert_eq!(recipe.layers().len(), 1);
        assert_eq!(
            recipe.layers()[0].source,
            SceneLayerSource::MainEngineComposite
        );
        assert_eq!(recipe.layers()[0].destination, Rect::new(80, 0, 480, 360));
        assert!(recipe.battle_layout().is_none());
    }

    #[test]
    fn battle_recipe_combines_the_main_engine_with_a_remaster_ui_overlay() {
        let ScenePlan::OneScreen(recipe) = resolve_scene(
            PresentationMode::OneScreenRemaster,
            PlatinumScene::Battle,
            BattleFormat::Double,
            BattleUiPage::Action,
        ) else {
            panic!("batalha tem uma receita One Screen");
        };

        assert_eq!(recipe.layers().len(), 2);
        assert_eq!(
            recipe.layers()[0].source,
            SceneLayerSource::MainEngineComposite
        );
        assert_eq!(
            recipe.layers()[1].source,
            SceneLayerSource::BattleRemasterUi
        );
        assert_eq!(
            recipe.battle_layout().unwrap().format(),
            BattleFormat::Double
        );
    }

    #[test]
    fn unmapped_scenes_fall_back_to_dual_screen() {
        assert_eq!(
            resolve_scene(
                PresentationMode::OneScreenRemaster,
                PlatinumScene::Unmapped,
                BattleFormat::Single,
                BattleUiPage::Entry,
            ),
            ScenePlan::DualScreenFallback {
                scene: PlatinumScene::Unmapped
            }
        );
    }

    #[test]
    fn battle_modal_pages_are_resolved_without_changing_battle_logic() {
        for page in [BattleUiPage::Bag, BattleUiPage::Party, BattleUiPage::Prompt] {
            let ScenePlan::OneScreen(recipe) = resolve_scene(
                PresentationMode::OneScreenRemaster,
                PlatinumScene::Battle,
                BattleFormat::Single,
                page,
            ) else {
                panic!("página de batalha deve permanecer em One Screen");
            };
            assert_eq!(recipe.battle_layout().unwrap().page(), page);
        }
    }
}
