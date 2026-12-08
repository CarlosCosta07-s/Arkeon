//! Geometria independente de apresentação para batalhas Remaster de Pokémon Platinum.
//!
//! O módulo não altera BattleContext, comandos do jogador ou cálculos de combate.
//! Ele produz posições de HUD e regiões de entrada que um adaptador visual pode
//! desenhar usando os dados reais expostos pelo BattleSystem.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::display_layout::{REMASTER_UI_LOGICAL_HEIGHT, REMASTER_UI_LOGICAL_WIDTH, Rect};

/// Formação de batalha existente no escopo de Pokémon Platinum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BattleFormat {
    /// Um Pokémon de cada lado.
    Single,
    /// Dois Pokémon ativos por lado.
    Double,
}

impl BattleFormat {
    /// Quantidade de posições de combatente que a apresentação precisa reservar.
    #[must_use]
    pub const fn battler_count(self) -> usize {
        match self {
            Self::Single => 2,
            Self::Double => 4,
        }
    }
}

/// Página de interface atualmente aberta na batalha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BattleUiPage {
    /// Entrada e animação de apresentação, antes dos comandos.
    Entry,
    /// Fight, Bag, Pokémon e Run.
    Action,
    /// Seleção de um dos quatro golpes.
    Moves,
    /// Seleção de alvo.
    Target,
    /// Bolsa aberta durante a batalha.
    Bag,
    /// Seleção de Pokémon durante a batalha.
    Party,
    /// Confirmação ou pergunta modal.
    Prompt,
}

/// Comando principal solicitado pelo jogador.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BattleCommand {
    /// Escolher um golpe.
    Fight,
    /// Abrir a bolsa.
    Bag,
    /// Abrir a equipe.
    Pokemon,
    /// Tentar fugir.
    Run,
}

/// Elemento visual posicionado pelo layout Remaster.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BattleWidgetKind {
    /// Painel de estado de um combatente adversário.
    OpponentStatus {
        /// Slot inimigo, 0 ou 1 conforme a formação.
        slot: u8,
    },
    /// Painel de estado de um combatente aliado.
    PlayerStatus {
        /// Slot aliado, 0 ou 1 conforme a formação.
        slot: u8,
    },
    /// Caixa única para mensagens e prompts do combate.
    Message,
    /// Botão do menu principal.
    Command(BattleCommand),
    /// Linha de golpe, de 0 a 3.
    MoveRow {
        /// Slot do golpe na ordem original de Platinum.
        slot: u8,
    },
    /// Linha de alvo, indexada pelo identificador de combatente.
    TargetRow {
        /// Identificador do combatente escolhido como alvo.
        battler: u8,
    },
    /// Área modal da bolsa.
    BagModal,
    /// Área modal da equipe.
    PartyModal,
    /// Botão explícito de retorno de uma página modal.
    ModalBackButton,
    /// Escolha de confirmação.
    PromptChoice {
        /// True para aceitar; false para recusar.
        accepted: bool,
    },
}

/// Ação semântica produzida por um toque em um widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BattleUiAction {
    /// Entrega o comando principal à camada de entrada da batalha.
    ChooseCommand(BattleCommand),
    /// Escolhe um golpe pelo slot original.
    ChooseMove(u8),
    /// Escolhe um combatente como alvo.
    ChooseTarget(u8),
    /// Confirma a pergunta atual.
    Confirm,
    /// Cancela ou retorna ao painel anterior.
    Cancel,
}

impl BattleUiAction {
    /// Converte ações verificadas em pontos do touch panel original de Platinum.
    ///
    /// As coordenadas são pixels da tela DS 256×192. Só são convertidas ações
    /// cujas regiões originais foram conferidas em sActionMenuTouchRects e
    /// sMoveSelectMenuTouchRects; seleção de alvo e modais permanecem sem mapa
    /// até validar seus layouts por formação/página.
    #[must_use]
    pub const fn platinum_touch_point(self) -> Option<BattleTouchPoint> {
        match self {
            Self::ChooseCommand(BattleCommand::Fight) => Some(BattleTouchPoint { x: 128, y: 84 }),
            Self::ChooseCommand(BattleCommand::Bag) => Some(BattleTouchPoint { x: 40, y: 168 }),
            Self::ChooseCommand(BattleCommand::Pokemon) => {
                Some(BattleTouchPoint { x: 216, y: 168 })
            }
            Self::ChooseCommand(BattleCommand::Run) => Some(BattleTouchPoint { x: 128, y: 172 }),
            Self::ChooseMove(0) => Some(BattleTouchPoint { x: 64, y: 52 }),
            Self::ChooseMove(1) => Some(BattleTouchPoint { x: 192, y: 52 }),
            Self::ChooseMove(2) => Some(BattleTouchPoint { x: 64, y: 116 }),
            Self::ChooseMove(3) => Some(BattleTouchPoint { x: 192, y: 116 }),
            Self::ChooseMove(_) | Self::ChooseTarget(_) | Self::Confirm | Self::Cancel => None,
        }
    }

    /// Converte ações dependentes da página usando as regiões nativas corretas.
    ///
    /// Prompt usa sYesNoMenuTouchRects; Moves e Target usam a região de retorno
    /// de suas tabelas específicas. A seleção de alvo continua sem ponto porque
    /// o layout visual dos combatentes depende do estado/flags da formação.
    #[must_use]
    pub const fn platinum_touch_point_for_page(
        self,
        page: BattleUiPage,
    ) -> Option<BattleTouchPoint> {
        match (self, page) {
            (Self::ChooseCommand(_), BattleUiPage::Action)
            | (Self::ChooseMove(_), BattleUiPage::Moves) => self.platinum_touch_point(),
            (Self::Confirm, BattleUiPage::Prompt) => {
                Some(BattleTouchPoint { x: 128, y: 68 })
            }
            (Self::Cancel, BattleUiPage::Prompt) => {
                Some(BattleTouchPoint { x: 128, y: 140 })
            }
            (Self::Cancel, BattleUiPage::Moves | BattleUiPage::Target) => {
                Some(BattleTouchPoint { x: 128, y: 172 })
            }
            _ => None,
        }
    }
}

/// Ponto dentro da tela de toque do Nintendo DS, em pixels 256×192.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BattleTouchPoint {
    /// Coordenada horizontal, entre 0 e 255.
    pub x: u16,
    /// Coordenada vertical, entre 0 e 191.
    pub y: u16,
}

/// Widget e sua região de toque na grade Remaster 640×360.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BattleWidgetPlacement {
    /// Elemento que deve ser desenhado.
    pub kind: BattleWidgetKind,
    /// Retângulo na grade lógica Remaster.
    pub bounds: Rect,
    /// Ação emitida ao tocar no retângulo, se for interativo.
    pub action: Option<BattleUiAction>,
}

/// Erro ao montar ou validar uma composição de batalha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BattleLayoutError {
    /// O retângulo de um widget saiu da grade lógica.
    WidgetOutOfBounds(usize),
    /// Um widget possui tamanho zero.
    EmptyWidget(usize),
    /// Uma formação ou página solicitou um slot não existente.
    InvalidSlot(usize),
}

impl Display for BattleLayoutError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::WidgetOutOfBounds(index) => {
                write!(formatter, "widget de batalha {index} fora da grade")
            }
            Self::EmptyWidget(index) => write!(formatter, "widget de batalha {index} vazio"),
            Self::InvalidSlot(index) => write!(formatter, "slot de batalha {index} inválido"),
        }
    }
}

impl Error for BattleLayoutError {}

/// Plano geométrico de uma página de batalha Remaster.
///
/// O palco ocupa sempre o canvas inteiro. HUD e controles são sobreposições;
/// a apresentação não reduz nem recorta o campo de batalha para abrir espaço.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BattleRemasterLayout {
    format: BattleFormat,
    page: BattleUiPage,
    battlefield: Rect,
    widgets: Vec<BattleWidgetPlacement>,
}

impl BattleRemasterLayout {
    /// Cria o layout na grade lógica de 640×360.
    pub fn new(format: BattleFormat, page: BattleUiPage) -> Result<Self, BattleLayoutError> {
        let mut widgets = Vec::new();

        match page {
            BattleUiPage::Entry => {
                Self::push_status_widgets(&mut widgets, format, false);
                widgets.push(widget(
                    BattleWidgetKind::Message,
                    Rect::new(24, 294, 592, 48),
                    None,
                ));
            }
            BattleUiPage::Action => {
                Self::push_status_widgets(&mut widgets, format, true);
                widgets.push(widget(
                    BattleWidgetKind::Message,
                    Rect::new(24, 296, 370, 48),
                    None,
                ));
                let commands = [
                    (BattleCommand::Fight, 428, 176),
                    (BattleCommand::Bag, 524, 176),
                    (BattleCommand::Pokemon, 428, 218),
                    (BattleCommand::Run, 524, 218),
                ];
                for (command, x, y) in commands {
                    widgets.push(widget(
                        BattleWidgetKind::Command(command),
                        Rect::new(x, y, 92, 36),
                        Some(BattleUiAction::ChooseCommand(command)),
                    ));
                }
            }
            BattleUiPage::Moves => {
                Self::push_status_widgets(&mut widgets, format, false);
                for slot in 0..4_u8 {
                    let y = 160 + u32::from(slot) * 34;
                    widgets.push(widget(
                        BattleWidgetKind::MoveRow { slot },
                        Rect::new(220, y, 396, 30),
                        Some(BattleUiAction::ChooseMove(slot)),
                    ));
                }
                widgets.push(widget(
                    BattleWidgetKind::Message,
                    Rect::new(24, 296, 176, 48),
                    None,
                ));
            }
            BattleUiPage::Target => {
                Self::push_status_widgets(&mut widgets, format, false);
                for battler in 0..format.battler_count() as u8 {
                    let y = 160 + u32::from(battler) * 34;
                    widgets.push(widget(
                        BattleWidgetKind::TargetRow { battler },
                        Rect::new(220, y, 396, 30),
                        Some(BattleUiAction::ChooseTarget(battler)),
                    ));
                }
                widgets.push(widget(
                    BattleWidgetKind::Message,
                    Rect::new(24, 296, 176, 48),
                    None,
                ));
            }
            BattleUiPage::Bag => {
                widgets.push(widget(
                    BattleWidgetKind::BagModal,
                    Rect::new(40, 36, 560, 288),
                    None,
                ));
                widgets.push(widget(
                    BattleWidgetKind::ModalBackButton,
                    Rect::new(552, 42, 32, 32),
                    Some(BattleUiAction::Cancel),
                ));
            }
            BattleUiPage::Party => {
                widgets.push(widget(
                    BattleWidgetKind::PartyModal,
                    Rect::new(40, 36, 560, 288),
                    None,
                ));
                widgets.push(widget(
                    BattleWidgetKind::ModalBackButton,
                    Rect::new(552, 42, 32, 32),
                    Some(BattleUiAction::Cancel),
                ));
            }
            BattleUiPage::Prompt => {
                Self::push_status_widgets(&mut widgets, format, false);
                widgets.push(widget(
                    BattleWidgetKind::Message,
                    Rect::new(24, 250, 592, 58),
                    None,
                ));
                widgets.push(widget(
                    BattleWidgetKind::PromptChoice { accepted: true },
                    Rect::new(428, 210, 88, 32),
                    Some(BattleUiAction::Confirm),
                ));
                widgets.push(widget(
                    BattleWidgetKind::PromptChoice { accepted: false },
                    Rect::new(524, 210, 88, 32),
                    Some(BattleUiAction::Cancel),
                ));
            }
        }

        let layout = Self {
            format,
            page,
            battlefield: Rect::new(0, 0, REMASTER_UI_LOGICAL_WIDTH, REMASTER_UI_LOGICAL_HEIGHT),
            widgets,
        };
        layout.validate()?;
        Ok(layout)
    }

    fn push_status_widgets(
        widgets: &mut Vec<BattleWidgetPlacement>,
        format: BattleFormat,
        keep_player_on_lower_right: bool,
    ) {
        widgets.push(widget(
            BattleWidgetKind::OpponentStatus { slot: 0 },
            Rect::new(24, 18, 188, 42),
            None,
        ));
        if format == BattleFormat::Double {
            widgets.push(widget(
                BattleWidgetKind::OpponentStatus { slot: 1 },
                Rect::new(220, 18, 188, 42),
                None,
            ));
        }

        if keep_player_on_lower_right {
            widgets.push(widget(
                BattleWidgetKind::PlayerStatus { slot: 0 },
                Rect::new(428, 264, 188, 40),
                None,
            ));
            if format == BattleFormat::Double {
                widgets.push(widget(
                    BattleWidgetKind::PlayerStatus { slot: 1 },
                    Rect::new(428, 308, 188, 36),
                    None,
                ));
            }
        } else {
            widgets.push(widget(
                BattleWidgetKind::PlayerStatus { slot: 0 },
                Rect::new(428, 18, 188, 42),
                None,
            ));
            if format == BattleFormat::Double {
                widgets.push(widget(
                    BattleWidgetKind::PlayerStatus { slot: 1 },
                    Rect::new(428, 64, 188, 42),
                    None,
                ));
            }
        }
    }

    /// Formação para a qual o layout foi calculado.
    #[must_use]
    pub const fn format(&self) -> BattleFormat {
        self.format
    }

    /// Página que o layout representa.
    #[must_use]
    pub const fn page(&self) -> BattleUiPage {
        self.page
    }

    /// Região total reservada ao palco do combate.
    #[must_use]
    pub const fn battlefield(&self) -> Rect {
        self.battlefield
    }

    /// Widgets na ordem de desenho, do fundo para a frente.
    #[must_use]
    pub fn widgets(&self) -> &[BattleWidgetPlacement] {
        &self.widgets
    }

    /// Encontra a ação do widget interativo no ponto lógico.
    #[must_use]
    pub fn hit_test(&self, x: u32, y: u32) -> Option<BattleUiAction> {
        self.widgets.iter().rev().find_map(|placement| {
            let bounds = placement.bounds;
            let contains = x >= bounds.x
                && y >= bounds.y
                && x < bounds.x.saturating_add(bounds.w)
                && y < bounds.y.saturating_add(bounds.h);
            if contains { placement.action } else { None }
        })
    }

    fn validate(&self) -> Result<(), BattleLayoutError> {
        for (index, placement) in self.widgets.iter().enumerate() {
            let bounds = placement.bounds;
            if bounds.w == 0 || bounds.h == 0 {
                return Err(BattleLayoutError::EmptyWidget(index));
            }
            if bounds.x.saturating_add(bounds.w) > REMASTER_UI_LOGICAL_WIDTH
                || bounds.y.saturating_add(bounds.h) > REMASTER_UI_LOGICAL_HEIGHT
            {
                return Err(BattleLayoutError::WidgetOutOfBounds(index));
            }

            match placement.kind {
                BattleWidgetKind::OpponentStatus { slot }
                | BattleWidgetKind::PlayerStatus { slot } => {
                    let status_slots = match self.format {
                        BattleFormat::Single => 1,
                        BattleFormat::Double => 2,
                    };
                    if usize::from(slot) >= status_slots {
                        return Err(BattleLayoutError::InvalidSlot(usize::from(slot)));
                    }
                }
                BattleWidgetKind::MoveRow { slot } if slot >= 4 => {
                    return Err(BattleLayoutError::InvalidSlot(usize::from(slot)));
                }
                BattleWidgetKind::TargetRow { battler }
                    if usize::from(battler) >= self.format.battler_count() =>
                {
                    return Err(BattleLayoutError::InvalidSlot(usize::from(battler)));
                }
                _ => {}
            }
        }
        Ok(())
    }
}

fn widget(
    kind: BattleWidgetKind,
    bounds: Rect,
    action: Option<BattleUiAction>,
) -> BattleWidgetPlacement {
    BattleWidgetPlacement {
        kind,
        bounds,
        action,
    }
}

/// Posição em unidades de mundo fornecidas pelo sistema de campo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BattleWorldPoint {
    /// Coordenada X do mapa.
    pub x: f32,
    /// Coordenada Y do mapa.
    pub y: f32,
    /// Coordenada Z do mapa.
    pub z: f32,
}

impl BattleWorldPoint {
    fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }

    fn distance_squared(self, other: Self) -> f32 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        let dz = self.z - other.z;
        dx * dx + dy * dy + dz * dz
    }
}

/// Câmera ajustada manualmente para um local e uma formação de Platinum.
///
/// Não há valores pré-preenchidos: cada registro deve vir de uma medição
/// explícita do mapa Platinum e de uma revisão visual do combate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BattleCameraPose {
    /// Posição da câmera no espaço do mapa.
    pub eye: BattleWorldPoint,
    /// Ponto para o qual a câmera olha.
    pub target: BattleWorldPoint,
    /// Campo de visão vertical em graus.
    pub vertical_fov_degrees: f32,
}

impl BattleCameraPose {
    /// Verifica se a pose pode ser usada pelo renderer.
    #[must_use]
    pub fn is_valid(self) -> bool {
        self.eye.is_finite()
            && self.target.is_finite()
            && self.eye.distance_squared(self.target) > 0.0001
            && self.vertical_fov_degrees.is_finite()
            && (15.0..=110.0).contains(&self.vertical_fov_degrees)
    }
}

/// Ponto de câmera calibrado para um cabeçalho de mapa de Platinum.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BattleCameraSpot {
    /// Identificador original do cabeçalho do mapa.
    pub map_header_id: u32,
    /// Identificador estável do ponto dentro do mapa.
    pub spot_id: u16,
    /// Formação de batalha coberta.
    pub format: BattleFormat,
    /// Posição do jogador usada como âncora desta composição.
    pub player_anchor: BattleWorldPoint,
    /// Distância máxima da âncora para reutilizar o enquadramento.
    pub anchor_radius: f32,
    /// Pose de câmera aprovada para este local.
    pub camera: BattleCameraPose,
}

/// Erro ao registrar um ponto de câmera.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BattleCameraSpotError {
    /// Âncora, raio ou pose contém valores inválidos.
    InvalidGeometry,
    /// O mesmo identificador já existe para o mapa e a formação.
    DuplicateSpot,
}

impl Display for BattleCameraSpotError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidGeometry => write!(formatter, "geometria de câmera inválida"),
            Self::DuplicateSpot => write!(formatter, "ponto de câmera duplicado"),
        }
    }
}

impl Error for BattleCameraSpotError {}

/// Catálogo de câmeras específicas dos mapas de Pokémon Platinum.
///
/// O catálogo começa vazio deliberadamente. Na ausência de um ponto validado,
/// o chamador deve manter o fundo/câmera original da batalha.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BattleCameraCatalog {
    spots: Vec<BattleCameraSpot>,
}

impl BattleCameraCatalog {
    /// Registra uma câmera calibrada; rejeita IDs duplicados e geometria inválida.
    pub fn insert(&mut self, spot: BattleCameraSpot) -> Result<(), BattleCameraSpotError> {
        if !spot.player_anchor.is_finite()
            || !spot.anchor_radius.is_finite()
            || spot.anchor_radius <= 0.0
            || !spot.camera.is_valid()
        {
            return Err(BattleCameraSpotError::InvalidGeometry);
        }
        if self.spots.iter().any(|existing| {
            existing.map_header_id == spot.map_header_id
                && existing.spot_id == spot.spot_id
                && existing.format == spot.format
        }) {
            return Err(BattleCameraSpotError::DuplicateSpot);
        }
        self.spots.push(spot);
        Ok(())
    }

    /// Encontra o ponto aprovado mais próximo da posição atual do jogador.
    ///
    /// Retorna None se o mapa ainda não tem dados ou se o jogador está fora de
    /// todos os raios aprovados. Não inventa uma câmera genérica para o mapa.
    #[must_use]
    pub fn resolve(
        &self,
        map_header_id: u32,
        format: BattleFormat,
        player_position: BattleWorldPoint,
    ) -> Option<&BattleCameraSpot> {
        if !player_position.is_finite() {
            return None;
        }

        self.spots
            .iter()
            .filter(|spot| spot.map_header_id == map_header_id && spot.format == format)
            .filter_map(|spot| {
                let distance = spot.player_anchor.distance_squared(player_position);
                let radius_squared = spot.anchor_radius * spot.anchor_radius;
                (distance <= radius_squared).then_some((spot, distance))
            })
            .min_by(|left, right| {
                left.1
                    .total_cmp(&right.1)
                    .then_with(|| left.0.spot_id.cmp(&right.0.spot_id))
            })
            .map(|(spot, _)| spot)
    }

    /// Quantidade de pontos explícitos já calibrados.
    #[must_use]
    pub fn len(&self) -> usize {
        self.spots.len()
    }

    /// Informa se nenhum ponto de câmera foi calibrado.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.spots.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot(map_header_id: u32, spot_id: u16, x: f32) -> BattleCameraSpot {
        BattleCameraSpot {
            map_header_id,
            spot_id,
            format: BattleFormat::Single,
            player_anchor: BattleWorldPoint { x, y: 0.0, z: 0.0 },
            anchor_radius: 8.0,
            camera: BattleCameraPose {
                eye: BattleWorldPoint {
                    x: x + 4.0,
                    y: 3.0,
                    z: 6.0,
                },
                target: BattleWorldPoint { x, y: 0.0, z: 0.0 },
                vertical_fov_degrees: 45.0,
            },
        }
    }

    #[test]
    fn action_layout_exposes_four_commands_and_preserves_the_full_battlefield() {
        let layout = BattleRemasterLayout::new(BattleFormat::Single, BattleUiPage::Action).unwrap();
        assert_eq!(
            layout.battlefield(),
            Rect::new(0, 0, REMASTER_UI_LOGICAL_WIDTH, REMASTER_UI_LOGICAL_HEIGHT)
        );
        assert_eq!(
            layout.hit_test(440, 188),
            Some(BattleUiAction::ChooseCommand(BattleCommand::Fight))
        );
        assert_eq!(
            layout.hit_test(540, 188),
            Some(BattleUiAction::ChooseCommand(BattleCommand::Bag))
        );
        assert_eq!(
            layout.hit_test(440, 230),
            Some(BattleUiAction::ChooseCommand(BattleCommand::Pokemon))
        );
        assert_eq!(
            layout.hit_test(540, 230),
            Some(BattleUiAction::ChooseCommand(BattleCommand::Run))
        );
        assert_eq!(layout.hit_test(400, 180), None);
    }

    #[test]
    fn verified_commands_and_move_slots_map_to_platinum_touch_regions() {
        assert_eq!(
            BattleUiAction::ChooseCommand(BattleCommand::Fight).platinum_touch_point(),
            Some(BattleTouchPoint { x: 128, y: 84 })
        );
        assert_eq!(
            BattleUiAction::ChooseCommand(BattleCommand::Bag).platinum_touch_point(),
            Some(BattleTouchPoint { x: 40, y: 168 })
        );
        assert_eq!(
            BattleUiAction::ChooseCommand(BattleCommand::Pokemon).platinum_touch_point(),
            Some(BattleTouchPoint { x: 216, y: 168 })
        );
        assert_eq!(
            BattleUiAction::ChooseCommand(BattleCommand::Run).platinum_touch_point(),
            Some(BattleTouchPoint { x: 128, y: 172 })
        );
        assert_eq!(
            BattleUiAction::ChooseMove(0).platinum_touch_point(),
            Some(BattleTouchPoint { x: 64, y: 52 })
        );
        assert_eq!(
            BattleUiAction::ChooseMove(1).platinum_touch_point(),
            Some(BattleTouchPoint { x: 192, y: 52 })
        );
        assert_eq!(
            BattleUiAction::ChooseMove(2).platinum_touch_point(),
            Some(BattleTouchPoint { x: 64, y: 116 })
        );
        assert_eq!(
            BattleUiAction::ChooseMove(3).platinum_touch_point(),
            Some(BattleTouchPoint { x: 192, y: 116 })
        );
    }

    #[test]
    fn prompt_and_selection_cancel_use_page_specific_platinum_touch_regions() {
        assert_eq!(
            BattleUiAction::Confirm.platinum_touch_point_for_page(BattleUiPage::Prompt),
            Some(BattleTouchPoint { x: 128, y: 68 })
        );
        assert_eq!(
            BattleUiAction::Cancel.platinum_touch_point_for_page(BattleUiPage::Prompt),
            Some(BattleTouchPoint { x: 128, y: 140 })
        );
        assert_eq!(
            BattleUiAction::Cancel.platinum_touch_point_for_page(BattleUiPage::Moves),
            Some(BattleTouchPoint { x: 128, y: 172 })
        );
        assert_eq!(
            BattleUiAction::Cancel.platinum_touch_point_for_page(BattleUiPage::Target),
            Some(BattleTouchPoint { x: 128, y: 172 })
        );
        assert_eq!(
            BattleUiAction::Confirm.platinum_touch_point_for_page(BattleUiPage::Action),
            None
        );
    }

    #[test]
    fn unverified_target_and_modal_actions_do_not_fabricate_touch_points() {
        assert_eq!(BattleUiAction::ChooseMove(4).platinum_touch_point(), None);
        assert_eq!(BattleUiAction::ChooseTarget(0).platinum_touch_point(), None);
        assert_eq!(BattleUiAction::Confirm.platinum_touch_point(), None);
        assert_eq!(BattleUiAction::Cancel.platinum_touch_point(), None);
    }

    #[test]
    fn double_battle_reserves_four_status_slots() {
        let layout = BattleRemasterLayout::new(BattleFormat::Double, BattleUiPage::Action).unwrap();
        let statuses = layout
            .widgets()
            .iter()
            .filter(|entry| {
                matches!(
                    entry.kind,
                    BattleWidgetKind::OpponentStatus { .. } | BattleWidgetKind::PlayerStatus { .. }
                )
            })
            .count();
        assert_eq!(statuses, 4);
    }

    #[test]
    fn modal_pages_expose_a_distinct_back_hit_region() {
        for page in [BattleUiPage::Bag, BattleUiPage::Party] {
            let layout = BattleRemasterLayout::new(BattleFormat::Single, page).unwrap();
            assert_eq!(layout.hit_test(560, 50), Some(BattleUiAction::Cancel));
            assert_eq!(layout.hit_test(300, 160), None);
        }
    }

    #[test]
    fn move_page_preserves_four_original_move_slots() {
        let layout = BattleRemasterLayout::new(BattleFormat::Single, BattleUiPage::Moves).unwrap();
        for slot in 0..4 {
            assert_eq!(
                layout.hit_test(240, 174 + slot * 34),
                Some(BattleUiAction::ChooseMove(slot as u8))
            );
        }
    }

    #[test]
    fn target_page_reserves_only_the_active_battlers() {
        let single = BattleRemasterLayout::new(BattleFormat::Single, BattleUiPage::Target).unwrap();
        let double = BattleRemasterLayout::new(BattleFormat::Double, BattleUiPage::Target).unwrap();
        assert_eq!(
            single
                .widgets()
                .iter()
                .filter(|w| matches!(w.kind, BattleWidgetKind::TargetRow { .. }))
                .count(),
            2
        );
        assert_eq!(
            double
                .widgets()
                .iter()
                .filter(|w| matches!(w.kind, BattleWidgetKind::TargetRow { .. }))
                .count(),
            4
        );
    }

    #[test]
    fn camera_catalog_selects_nearest_approved_spot_for_exact_map_and_format() {
        let mut catalog = BattleCameraCatalog::default();
        catalog.insert(spot(12, 1, 0.0)).unwrap();
        catalog.insert(spot(12, 2, 10.0)).unwrap();
        catalog.insert(spot(13, 3, 0.0)).unwrap();

        let resolved = catalog
            .resolve(
                12,
                BattleFormat::Single,
                BattleWorldPoint {
                    x: 9.0,
                    y: 0.0,
                    z: 0.0,
                },
            )
            .unwrap();
        assert_eq!(resolved.spot_id, 2);
        assert!(
            catalog
                .resolve(
                    12,
                    BattleFormat::Double,
                    BattleWorldPoint {
                        x: 9.0,
                        y: 0.0,
                        z: 0.0,
                    },
                )
                .is_none()
        );
        assert!(
            catalog
                .resolve(
                    12,
                    BattleFormat::Single,
                    BattleWorldPoint {
                        x: 30.0,
                        y: 0.0,
                        z: 0.0,
                    },
                )
                .is_none()
        );
    }

    #[test]
    fn camera_catalog_rejects_invalid_or_duplicate_spots() {
        let mut catalog = BattleCameraCatalog::default();
        let valid = spot(4, 1, 0.0);
        catalog.insert(valid).unwrap();
        assert_eq!(
            catalog.insert(valid),
            Err(BattleCameraSpotError::DuplicateSpot)
        );

        let mut invalid = spot(4, 2, 0.0);
        invalid.camera.vertical_fov_degrees = 0.0;
        assert_eq!(
            catalog.insert(invalid),
            Err(BattleCameraSpotError::InvalidGeometry)
        );
    }

    #[test]
    fn empty_or_unmatched_camera_catalog_leaves_the_platinum_battle_background_unchanged() {
        let catalog = BattleCameraCatalog::default();
        assert!(catalog.is_empty());
        assert!(
            catalog
                .resolve(
                    0xFFFF,
                    BattleFormat::Single,
                    BattleWorldPoint {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    },
                )
                .is_none()
        );
    }
}
