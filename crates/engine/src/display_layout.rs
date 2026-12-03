//! Composição de telas: dual, uma tela e visão unificada, com mapeamento de toque.
//!
//! Este módulo é matemática pura, sem janela, GPU ou dados do jogo. O desenho
//! segue a ideia documentada do Eidos de "receita" por cena (lista ordenada de
//! camadas tiradas das duas telas do DS sobre um canvas lógico), mas a
//! implementação é própria do Arkeon. Nenhuma receita específica de cena do
//! Platinum existe ainda; isso depende de o jogo rodar.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Largura de uma tela do DS em pixels.
pub const SCREEN_WIDTH: u32 = 256;
/// Altura de uma tela do DS em pixels.
pub const SCREEN_HEIGHT: u32 = 192;

/// Largura lógica do canvas de interface redesenhada no modo Remaster.
pub const REMASTER_UI_LOGICAL_WIDTH: u32 = 640;
/// Altura lógica do canvas de interface redesenhada no modo Remaster.
pub const REMASTER_UI_LOGICAL_HEIGHT: u32 = 360;

/// Tela de origem de uma camada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// Tela superior.
    Top,
    /// Tela inferior (a única com painel de toque).
    Bottom,
}

/// Retângulo em pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    /// Coluna do canto superior esquerdo.
    pub x: u32,
    /// Linha do canto superior esquerdo.
    pub y: u32,
    /// Largura.
    pub w: u32,
    /// Altura.
    pub h: u32,
}

impl Rect {
    /// Retângulo da tela inteira do DS.
    pub const FULL_SCREEN: Self = Self::new(0, 0, SCREEN_WIDTH, SCREEN_HEIGHT);

    /// Cria um retângulo.
    #[must_use]
    pub const fn new(x: u32, y: u32, w: u32, h: u32) -> Self {
        Self { x, y, w, h }
    }

    fn contains(&self, px: u32, py: u32) -> bool {
        px >= self.x
            && py >= self.y
            && u64::from(px) < u64::from(self.x) + u64::from(self.w)
            && u64::from(py) < u64::from(self.y) + u64::from(self.h)
    }

    fn fits_within(&self, width: u32, height: u32) -> bool {
        self.w > 0
            && self.h > 0
            && u64::from(self.x) + u64::from(self.w) <= u64::from(width)
            && u64::from(self.y) + u64::from(self.h) <= u64::from(height)
    }
}

/// Uma camada: um recorte de uma tela do DS colocado no canvas lógico.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    /// Tela de origem.
    pub screen: Screen,
    /// Recorte na tela de origem.
    pub source: Rect,
    /// Destino no canvas lógico (pode esticar o recorte).
    pub dest: Rect,
    /// Se a camada responde ao toque (só faz sentido para a tela inferior).
    pub interactive: bool,
}

/// Disposição das duas telas no modo dual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DualArrangement {
    /// Superior acima da inferior.
    Stacked,
    /// Superior à esquerda e inferior à direita.
    SideBySide,
}

/** Opções configuráveis para o layout clássico de duas telas. */
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DualLayoutOptions {
    /// Orientação das telas.
    pub arrangement: DualArrangement,
    /// Coloca a tela inferior antes da superior no canvas.
    pub swap_screens: bool,
    /// Espaço em pixels lógicos entre as telas.
    pub gap: u16,
}

impl DualLayoutOptions {
    /// Opções padrão: tela superior primeiro e sem espaço adicional.
    #[must_use]
    pub const fn new(arrangement: DualArrangement) -> Self {
        Self {
            arrangement,
            swap_screens: false,
            gap: 0,
        }
    }
}

/// Erros de uma receita inválida.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutError {
    /// O canvas tem dimensão zero.
    EmptyCanvas,
    /// Nenhuma camada foi informada.
    NoPlacements,
    /// O recorte de origem sai da tela do DS ou tem tamanho zero.
    SourceOutOfBounds(usize),
    /// O destino sai do canvas ou tem tamanho zero.
    DestOutOfBounds(usize),
    /// Camada da tela superior marcada como interativa.
    InteractiveTopScreen(usize),
}

impl Display for LayoutError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyCanvas => write!(formatter, "canvas com dimensão zero"),
            Self::NoPlacements => write!(formatter, "receita sem camadas"),
            Self::SourceOutOfBounds(i) => write!(formatter, "camada {i}: origem fora da tela"),
            Self::DestOutOfBounds(i) => write!(formatter, "camada {i}: destino fora do canvas"),
            Self::InteractiveTopScreen(i) => {
                write!(formatter, "camada {i}: a tela superior não tem toque")
            }
        }
    }
}

impl Error for LayoutError {}

/// Composição completa: canvas lógico e camadas, da mais ao fundo à mais ao topo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    canvas_width: u32,
    canvas_height: u32,
    placements: Vec<Placement>,
}

impl Layout {
    /// Monta uma composição validando todas as camadas.
    pub fn new(
        canvas_width: u32,
        canvas_height: u32,
        placements: Vec<Placement>,
    ) -> Result<Self, LayoutError> {
        if canvas_width == 0 || canvas_height == 0 {
            return Err(LayoutError::EmptyCanvas);
        }
        if placements.is_empty() {
            return Err(LayoutError::NoPlacements);
        }
        for (index, placement) in placements.iter().enumerate() {
            if !placement.source.fits_within(SCREEN_WIDTH, SCREEN_HEIGHT) {
                return Err(LayoutError::SourceOutOfBounds(index));
            }
            if !placement.dest.fits_within(canvas_width, canvas_height) {
                return Err(LayoutError::DestOutOfBounds(index));
            }
            if placement.interactive && placement.screen == Screen::Top {
                return Err(LayoutError::InteractiveTopScreen(index));
            }
        }
        Ok(Self {
            canvas_width,
            canvas_height,
            placements,
        })
    }

    /// Modo clássico com as duas telas e opções padrão.
    #[must_use]
    pub fn dual(arrangement: DualArrangement) -> Self {
        Self::dual_with_options(DualLayoutOptions::new(arrangement))
    }

    /// Modo clássico configurável: orientação, ordem das telas e espaço entre elas.
    ///
    /// O toque continua ligado à tela inferior do DS, independentemente de sua
    /// posição visual. A faixa de espaço entre telas não recebe entrada.
    #[must_use]
    pub fn dual_with_options(options: DualLayoutOptions) -> Self {
        let gap = u32::from(options.gap);
        let (width, height, first, second) = match options.arrangement {
            DualArrangement::Stacked => (
                SCREEN_WIDTH,
                SCREEN_HEIGHT * 2 + gap,
                (0, 0),
                (0, SCREEN_HEIGHT + gap),
            ),
            DualArrangement::SideBySide => (
                SCREEN_WIDTH * 2 + gap,
                SCREEN_HEIGHT,
                (0, 0),
                (SCREEN_WIDTH + gap, 0),
            ),
        };
        let (top_at, bottom_at) = if options.swap_screens {
            (second, first)
        } else {
            (first, second)
        };
        let top = Placement {
            screen: Screen::Top,
            source: Rect::FULL_SCREEN,
            dest: Rect::new(top_at.0, top_at.1, SCREEN_WIDTH, SCREEN_HEIGHT),
            interactive: false,
        };
        let bottom = Placement {
            screen: Screen::Bottom,
            source: Rect::FULL_SCREEN,
            dest: Rect::new(bottom_at.0, bottom_at.1, SCREEN_WIDTH, SCREEN_HEIGHT),
            interactive: true,
        };
        Self {
            canvas_width: width,
            canvas_height: height,
            placements: vec![top, bottom],
        }
    }

    /// Modo de uma tela mostrando somente `screen` em 256x192.
    #[must_use]
    pub fn single(screen: Screen) -> Self {
        Self {
            canvas_width: SCREEN_WIDTH,
            canvas_height: SCREEN_HEIGHT,
            placements: vec![Placement {
                screen,
                source: Rect::FULL_SCREEN,
                dest: Rect::new(0, 0, SCREEN_WIDTH, SCREEN_HEIGHT),
                interactive: screen == Screen::Bottom,
            }],
        }
    }

    /// Largura do canvas lógico.
    #[must_use]
    pub const fn canvas_width(&self) -> u32 {
        self.canvas_width
    }

    /// Altura do canvas lógico.
    #[must_use]
    pub const fn canvas_height(&self) -> u32 {
        self.canvas_height
    }

    /// Camadas, da mais ao fundo à mais ao topo.
    #[must_use]
    pub fn placements(&self) -> &[Placement] {
        &self.placements
    }

    /// Converte um ponto do canvas lógico em coordenadas do painel de toque.
    ///
    /// A camada interativa mais ao topo que contém o ponto decide o resultado.
    #[must_use]
    pub fn canvas_to_touch(&self, cx: u32, cy: u32) -> Option<TouchPoint> {
        let placement = self
            .placements
            .iter()
            .rev()
            .find(|p| p.interactive && p.dest.contains(cx, cy))?;
        let dx = u64::from(cx - placement.dest.x);
        let dy = u64::from(cy - placement.dest.y);
        let sx = u64::from(placement.source.x)
            + dx * u64::from(placement.source.w) / u64::from(placement.dest.w);
        let sy = u64::from(placement.source.y)
            + dy * u64::from(placement.source.h) / u64::from(placement.dest.h);
        Some(TouchPoint {
            x: u16::try_from(sx).ok()?,
            y: u16::try_from(sy).ok()?,
        })
    }
}

/// Canvas lógico do modo uma tela que preenche a janela.
///
/// A altura continua a do DS (192) e a largura cresce com a proporção da
/// janela, nunca abaixo de 256. É o princípio "o canvas preenche a janela" da
/// visão unificada, sem manter o 4:3 do DS.
#[must_use]
pub fn widescreen_canvas(window_width: u32, window_height: u32) -> Option<(u32, u32)> {
    if window_width == 0 || window_height == 0 {
        return None;
    }
    let numerator = u64::from(SCREEN_HEIGHT) * u64::from(window_width);
    let denominator = u64::from(window_height);
    // Arredonda ao inteiro mais próximo.
    let width = (numerator + denominator / 2) / denominator;
    let width = u32::try_from(width).ok()?.max(SCREEN_WIDTH);
    Some((width, SCREEN_HEIGHT))
}

/// Fator de alargamento horizontal da projeção 3D em relação ao 4:3 do DS,
/// como fração `(numerador, denominador)` irredutível e nunca menor que 1.
///
/// O 3D do campo e da batalha deve ser renderizado na forma da janela: amplia-se
/// o campo de visão horizontal e mantém-se o vertical, sem esticar a imagem.
#[must_use]
pub fn horizontal_widening(window_width: u32, window_height: u32) -> Option<(u64, u64)> {
    if window_width == 0 || window_height == 0 {
        return None;
    }
    // (largura/altura) / (4/3) = largura*3 / (altura*4)
    let numerator = u64::from(window_width) * 3;
    let denominator = u64::from(window_height) * 4;
    if numerator <= denominator {
        return Some((1, 1));
    }
    let divisor = gcd(numerator, denominator);
    Some((numerator / divisor, denominator / divisor))
}

/// Maior múltiplo inteiro do pixel do DS para a interface, dado quantos pixels
/// lógicos de altura ela ocupa; no mínimo 1.
#[must_use]
pub fn ui_scale(window_height: u32, ui_logical_height: u32) -> u32 {
    if ui_logical_height == 0 {
        return 1;
    }
    (window_height / ui_logical_height).max(1)
}

/// Ajusta a interface redesenhada do Remaster à janela usando escala inteira.
///
/// O canvas de referência é 640×360: isso produz 2× em 1280×720, 3× em
/// 1920×1080 e 4× em 2560×1440. Em janelas com outra proporção, o maior
/// múltiplo inteiro que cabe é centralizado; em janelas menores que o canvas,
/// Viewport::fit usa escala fracionária para manter a interface acessível.
///
/// A viewport também é a transformação única para converter ponteiros da
/// janela de volta às coordenadas lógicas da interface. Esta função não altera
/// a escala de camadas 2D originais de Pokémon Platinum.
#[must_use]
pub fn remaster_ui_viewport(window_width: u32, window_height: u32) -> Option<Viewport> {
    Viewport::fit(
        REMASTER_UI_LOGICAL_WIDTH,
        REMASTER_UI_LOGICAL_HEIGHT,
        window_width,
        window_height,
        true,
    )
}

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// Posição do estilete no painel de toque (0..256, 0..192).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TouchPoint {
    /// Coordenada horizontal.
    pub x: u16,
    /// Coordenada vertical.
    pub y: u16,
}

/// Área da janela onde o canvas é apresentado, preservando a proporção.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Viewport {
    /// Retângulo na janela, em pixels.
    pub dest: Rect,
    canvas_width: u32,
    canvas_height: u32,
}

impl Viewport {
    /// Ajusta o canvas à janela com bordas, sem distorcer.
    ///
    /// Com `integer_scale`, usa o maior fator inteiro que cabe (mínimo 1 se
    /// couber; senão recai no ajuste fracionário).
    #[must_use]
    pub fn fit(
        canvas_width: u32,
        canvas_height: u32,
        window_width: u32,
        window_height: u32,
        integer_scale: bool,
    ) -> Option<Self> {
        if canvas_width == 0 || canvas_height == 0 || window_width == 0 || window_height == 0 {
            return None;
        }
        let integer = (window_width / canvas_width).min(window_height / canvas_height);
        let (w, h) = if integer_scale && integer >= 1 {
            (canvas_width * integer, canvas_height * integer)
        } else if u64::from(window_width) * u64::from(canvas_height)
            <= u64::from(window_height) * u64::from(canvas_width)
        {
            let h = u64::from(canvas_height) * u64::from(window_width) / u64::from(canvas_width);
            (window_width, u32::try_from(h).ok()?.max(1))
        } else {
            let w = u64::from(canvas_width) * u64::from(window_height) / u64::from(canvas_height);
            (u32::try_from(w).ok()?.max(1), window_height)
        };
        Some(Self {
            dest: Rect::new((window_width - w) / 2, (window_height - h) / 2, w, h),
            canvas_width,
            canvas_height,
        })
    }

    /// Converte um ponto da janela em coordenadas do canvas; `None` nas bordas.
    #[must_use]
    pub fn window_to_canvas(&self, wx: i32, wy: i32) -> Option<(u32, u32)> {
        let px = u32::try_from(wx).ok()?;
        let py = u32::try_from(wy).ok()?;
        if !self.dest.contains(px, py) {
            return None;
        }
        let cx =
            u64::from(px - self.dest.x) * u64::from(self.canvas_width) / u64::from(self.dest.w);
        let cy =
            u64::from(py - self.dest.y) * u64::from(self.canvas_height) / u64::from(self.dest.h);
        Some((u32::try_from(cx).ok()?, u32::try_from(cy).ok()?))
    }

    /// Atalho: ponto da janela direto para o painel de toque.
    #[must_use]
    pub fn window_to_touch(&self, layout: &Layout, wx: i32, wy: i32) -> Option<TouchPoint> {
        let (cx, cy) = self.window_to_canvas(wx, wy)?;
        layout.canvas_to_touch(cx, cy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn viewport(layout: &Layout, w: u32, h: u32, integer: bool) -> Viewport {
        Viewport::fit(layout.canvas_width(), layout.canvas_height(), w, h, integer).unwrap()
    }

    #[test]
    fn dual_stacked_dimensions_and_touch() {
        let layout = Layout::dual(DualArrangement::Stacked);
        assert_eq!((layout.canvas_width(), layout.canvas_height()), (256, 384));
        assert_eq!(layout.canvas_to_touch(10, 10), None);
        assert_eq!(
            layout.canvas_to_touch(10, 192 + 20),
            Some(TouchPoint { x: 10, y: 20 })
        );
        assert_eq!(
            layout.canvas_to_touch(255, 383),
            Some(TouchPoint { x: 255, y: 191 })
        );
    }

    #[test]
    fn dual_side_by_side_touch() {
        let layout = Layout::dual(DualArrangement::SideBySide);
        assert_eq!((layout.canvas_width(), layout.canvas_height()), (512, 192));
        assert_eq!(layout.canvas_to_touch(100, 50), None);
        assert_eq!(
            layout.canvas_to_touch(256 + 7, 9),
            Some(TouchPoint { x: 7, y: 9 })
        );
    }

    #[test]
    fn dual_options_add_a_gap_without_making_it_interactive() {
        let layout = Layout::dual_with_options(DualLayoutOptions {
            arrangement: DualArrangement::Stacked,
            swap_screens: false,
            gap: 12,
        });
        assert_eq!((layout.canvas_width(), layout.canvas_height()), (256, 396));
        assert_eq!(layout.placements()[0].dest, Rect::new(0, 0, 256, 192));
        assert_eq!(layout.placements()[1].dest, Rect::new(0, 204, 256, 192));
        assert_eq!(layout.canvas_to_touch(8, 191), None);
        assert_eq!(layout.canvas_to_touch(8, 192), None);
        assert_eq!(layout.canvas_to_touch(8, 203), None);
        assert_eq!(
            layout.canvas_to_touch(8, 204),
            Some(TouchPoint { x: 8, y: 0 })
        );
    }

    #[test]
    fn dual_options_can_swap_screens_without_swapping_touch_identity() {
        let layout = Layout::dual_with_options(DualLayoutOptions {
            arrangement: DualArrangement::Stacked,
            swap_screens: true,
            gap: 8,
        });
        assert_eq!((layout.canvas_width(), layout.canvas_height()), (256, 392));
        assert_eq!(layout.placements()[0].dest, Rect::new(0, 200, 256, 192));
        assert_eq!(layout.placements()[1].dest, Rect::new(0, 0, 256, 192));
        assert_eq!(
            layout.canvas_to_touch(10, 20),
            Some(TouchPoint { x: 10, y: 20 })
        );
        assert_eq!(layout.canvas_to_touch(10, 201), None);
        assert_eq!(layout.canvas_to_touch(10, 199), None);
    }

    #[test]
    fn dual_options_support_horizontal_spacing_and_swapping() {
        let layout = Layout::dual_with_options(DualLayoutOptions {
            arrangement: DualArrangement::SideBySide,
            swap_screens: true,
            gap: 16,
        });
        assert_eq!((layout.canvas_width(), layout.canvas_height()), (528, 192));
        assert_eq!(layout.placements()[0].dest, Rect::new(272, 0, 256, 192));
        assert_eq!(layout.placements()[1].dest, Rect::new(0, 0, 256, 192));
        assert_eq!(
            layout.canvas_to_touch(255, 100),
            Some(TouchPoint { x: 255, y: 100 })
        );
        assert_eq!(layout.canvas_to_touch(256, 100), None);
        assert_eq!(layout.canvas_to_touch(271, 100), None);
        assert_eq!(layout.canvas_to_touch(272, 100), None);
    }

    #[test]
    fn single_top_has_no_touch_single_bottom_does() {
        assert_eq!(Layout::single(Screen::Top).canvas_to_touch(5, 5), None);
        assert_eq!(
            Layout::single(Screen::Bottom).canvas_to_touch(5, 5),
            Some(TouchPoint { x: 5, y: 5 })
        );
    }

    #[test]
    fn fractional_fit_letterboxes_and_centres() {
        let layout = Layout::single(Screen::Bottom);
        let vp = viewport(&layout, 1920, 1080, false);
        assert_eq!(vp.dest, Rect::new(240, 0, 1440, 1080));
        let tall = viewport(&layout, 600, 1000, false);
        assert_eq!(tall.dest.w, 600);
        assert_eq!(tall.dest.h, 450);
        assert_eq!(tall.dest.y, 275);
    }

    #[test]
    fn integer_scale_uses_largest_factor() {
        let layout = Layout::single(Screen::Bottom);
        let vp = viewport(&layout, 1000, 1000, true);
        assert_eq!(vp.dest, Rect::new(116, 212, 768, 576));
        let small = viewport(&layout, 100, 100, true);
        assert_eq!(small.dest.w, 100); // não cabe 1x: recai no ajuste fracionário
    }

    #[test]
    fn window_borders_do_not_touch() {
        let layout = Layout::single(Screen::Bottom);
        let vp = viewport(&layout, 1920, 1080, false);
        assert_eq!(vp.window_to_touch(&layout, 10, 500), None);
        assert_eq!(vp.window_to_touch(&layout, -1, 5), None);
        assert_eq!(
            vp.window_to_touch(&layout, 240, 0),
            Some(TouchPoint { x: 0, y: 0 })
        );
        assert_eq!(
            vp.window_to_touch(&layout, 1679, 1079),
            Some(TouchPoint { x: 255, y: 191 })
        );
    }

    #[test]
    fn window_to_touch_never_exceeds_panel() {
        let layout = Layout::dual(DualArrangement::Stacked);
        let vp = viewport(&layout, 777, 1313, false);
        for wy in 0..1313 {
            for wx in (0..777).step_by(7) {
                if let Some(t) = vp.window_to_touch(&layout, wx, wy) {
                    assert!(u32::from(t.x) < SCREEN_WIDTH && u32::from(t.y) < SCREEN_HEIGHT);
                }
            }
        }
    }

    #[test]
    fn unified_recipe_maps_stretched_bottom_layer() {
        // Canvas 512x192: topo à esquerda, inferior esticada 2x à direita.
        let layout = Layout::new(
            512,
            192,
            vec![
                Placement {
                    screen: Screen::Top,
                    source: Rect::FULL_SCREEN,
                    dest: Rect::new(0, 0, 256, 192),
                    interactive: false,
                },
                Placement {
                    screen: Screen::Bottom,
                    source: Rect::new(0, 0, 128, 96),
                    dest: Rect::new(256, 0, 256, 192),
                    interactive: true,
                },
            ],
        )
        .unwrap();
        assert_eq!(
            layout.canvas_to_touch(256 + 100, 50),
            Some(TouchPoint { x: 50, y: 25 })
        );
    }

    #[test]
    fn topmost_interactive_layer_wins() {
        let full = |interactive| Placement {
            screen: Screen::Bottom,
            source: Rect::FULL_SCREEN,
            dest: Rect::new(0, 0, 256, 192),
            interactive,
        };
        let overlay = Placement {
            screen: Screen::Bottom,
            source: Rect::new(100, 100, 64, 64),
            dest: Rect::new(0, 0, 64, 64),
            interactive: true,
        };
        let layout = Layout::new(256, 192, vec![full(true), overlay]).unwrap();
        assert_eq!(
            layout.canvas_to_touch(1, 1),
            Some(TouchPoint { x: 101, y: 101 })
        );
        assert_eq!(
            layout.canvas_to_touch(200, 150),
            Some(TouchPoint { x: 200, y: 150 })
        );
    }

    #[test]
    fn invalid_recipes_are_rejected() {
        let ok = Placement {
            screen: Screen::Bottom,
            source: Rect::FULL_SCREEN,
            dest: Rect::new(0, 0, 256, 192),
            interactive: true,
        };
        assert_eq!(Layout::new(0, 192, vec![ok]), Err(LayoutError::EmptyCanvas));
        assert_eq!(
            Layout::new(256, 192, vec![]),
            Err(LayoutError::NoPlacements)
        );
        let bad_source = Placement {
            source: Rect::new(200, 0, 100, 10),
            ..ok
        };
        assert_eq!(
            Layout::new(256, 192, vec![bad_source]),
            Err(LayoutError::SourceOutOfBounds(0))
        );
        let bad_dest = Placement {
            dest: Rect::new(200, 0, 100, 10),
            ..ok
        };
        assert_eq!(
            Layout::new(256, 192, vec![bad_dest]),
            Err(LayoutError::DestOutOfBounds(0))
        );
        let zero = Placement {
            dest: Rect::new(0, 0, 0, 10),
            ..ok
        };
        assert_eq!(
            Layout::new(256, 192, vec![zero]),
            Err(LayoutError::DestOutOfBounds(0))
        );
        let top_touch = Placement {
            screen: Screen::Top,
            ..ok
        };
        assert_eq!(
            Layout::new(256, 192, vec![top_touch]),
            Err(LayoutError::InteractiveTopScreen(0))
        );
    }

    #[test]
    fn overflowing_rects_are_rejected_not_wrapped() {
        let huge = Placement {
            screen: Screen::Bottom,
            source: Rect::FULL_SCREEN,
            dest: Rect::new(u32::MAX, 0, 2, 2),
            interactive: true,
        };
        assert_eq!(
            Layout::new(256, 192, vec![huge]),
            Err(LayoutError::DestOutOfBounds(0))
        );
    }

    #[test]
    fn widescreen_canvas_follows_window_aspect() {
        assert_eq!(widescreen_canvas(1920, 1080), Some((341, 192)));
        assert_eq!(widescreen_canvas(1280, 720), Some((341, 192)));
        assert_eq!(widescreen_canvas(2560, 1080), Some((455, 192)));
        // 4:3 e janelas mais estreitas não ficam abaixo de 256.
        assert_eq!(widescreen_canvas(1024, 768), Some((256, 192)));
        assert_eq!(widescreen_canvas(600, 1000), Some((256, 192)));
        assert_eq!(widescreen_canvas(0, 720), None);
        assert_eq!(widescreen_canvas(720, 0), None);
    }

    #[test]
    fn widening_is_exact_and_never_narrows() {
        assert_eq!(horizontal_widening(1920, 1080), Some((4, 3)));
        assert_eq!(horizontal_widening(2560, 1080), Some((16, 9)));
        assert_eq!(horizontal_widening(1024, 768), Some((1, 1)));
        assert_eq!(horizontal_widening(600, 1000), Some((1, 1)));
        assert_eq!(horizontal_widening(0, 10), None);
    }

    #[test]
    fn widescreen_canvas_maps_touch_through_a_recipe() {
        // Receita: toda a tela inferior (interativa) no canto direito do canvas largo.
        let (width, height) = widescreen_canvas(1920, 1080).unwrap();
        let layout = Layout::new(
            width,
            height,
            vec![Placement {
                screen: Screen::Bottom,
                source: Rect::FULL_SCREEN,
                dest: Rect::new(width - SCREEN_WIDTH, 0, SCREEN_WIDTH, SCREEN_HEIGHT),
                interactive: true,
            }],
        )
        .unwrap();
        let vp = Viewport::fit(width, height, 1920, 1080, false).unwrap();
        assert_eq!(vp.window_to_touch(&layout, 10, 10), None);
        let touch = vp.window_to_touch(&layout, 1917, 1079).unwrap();
        assert!(touch.x >= 250 && touch.y >= 188);
    }

    #[test]
    fn ui_scale_is_whole_multiple() {
        assert_eq!(ui_scale(720, 192), 3);
        assert_eq!(ui_scale(1080, 192), 5);
        assert_eq!(ui_scale(1080, 270), 4);
        assert_eq!(ui_scale(100, 192), 1);
        assert_eq!(ui_scale(720, 0), 1);
    }

    #[test]
    fn fit_rejects_zero_sizes() {
        assert!(Viewport::fit(0, 192, 100, 100, false).is_none());
        assert!(Viewport::fit(256, 192, 0, 100, false).is_none());
    }
    #[test]
    fn remaster_ui_uses_the_reference_integer_scale_at_standard_resolutions() {
        for (width, height, scale) in [
            (1280, 720, 2),
            (1920, 1080, 3),
            (2560, 1440, 4),
        ] {
            let viewport = remaster_ui_viewport(width, height).unwrap();
            assert_eq!(
                viewport.dest,
                Rect::new(
                    0,
                    0,
                    REMASTER_UI_LOGICAL_WIDTH * scale,
                    REMASTER_UI_LOGICAL_HEIGHT * scale,
                )
            );
            assert_eq!(
                viewport.window_to_canvas((width / 2) as i32, (height / 2) as i32),
                Some((
                    REMASTER_UI_LOGICAL_WIDTH / 2,
                    REMASTER_UI_LOGICAL_HEIGHT / 2,
                ))
            );
        }
    }

    #[test]
    fn remaster_ui_letterboxes_without_changing_its_design_scale() {
        let wide = remaster_ui_viewport(1920, 1200).unwrap();
        assert_eq!(wide.dest, Rect::new(0, 60, 1920, 1080));
        assert_eq!(wide.window_to_canvas(960, 59), None);
        assert_eq!(wide.window_to_canvas(960, 60), Some((320, 0)));

        let small = remaster_ui_viewport(320, 180).unwrap();
        assert_eq!(small.dest, Rect::new(0, 0, 320, 180));
        assert_eq!(small.window_to_canvas(160, 90), Some((320, 180)));
    }

}
