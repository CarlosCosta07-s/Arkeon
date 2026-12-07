//! Modelo das janelas 2D WIN0, WIN1, OBJ window e região externa.
//!
//! A resolução é por pixel e segue a prioridade do DS:
//! WIN0 > WIN1 > OBJ window > outside. Cada região fornece os bits que
//! habilitam BG0..BG3, OBJ e efeitos de cor. Quando não há janela habilitada,
//! todas as camadas e efeitos ficam liberados.
//!
//! O OBJ window é uma máscara fornecida pelo rasterizador OBJ; sua geração a
//! partir do modo OAM 2 pertence a `obj.rs`.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Bit de visibilidade do background BG0.
pub const WINDOW_BG0: u8 = 1 << 0;
/// Bit de visibilidade do background BG1.
pub const WINDOW_BG1: u8 = 1 << 1;
/// Bit de visibilidade do background BG2.
pub const WINDOW_BG2: u8 = 1 << 2;
/// Bit de visibilidade do background BG3.
pub const WINDOW_BG3: u8 = 1 << 3;
/// Bit de visibilidade de OBJ.
pub const WINDOW_OBJ: u8 = 1 << 4;
/// Bit de habilitação dos efeitos de cor.
pub const WINDOW_EFFECT: u8 = 1 << 5;
/// Todos os BGs, OBJ e efeitos liberados.
pub const WINDOW_ALL: u8 = 0x3F;

/// Erros ao construir uma configuração de janelas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowError {
    /// Largura ou altura do alvo é zero.
    EmptyTarget,
    /// As dimensões da máscara OBJ não representam exatamente o quadro.
    ObjMaskSizeMismatch {
        /// Quantidade de bytes esperada.
        expected: usize,
        /// Quantidade de bytes recebida.
        actual: usize,
    },
    /// A multiplicação das dimensões excedeu o tamanho suportado.
    TargetSizeOverflow,
}

impl Display for WindowError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyTarget => {
                formatter.write_str("alvo de janelas precisa ter dimensões positivas")
            }
            Self::ObjMaskSizeMismatch { expected, actual } => {
                write!(
                    formatter,
                    "máscara OBJ com {actual} bytes; esperado {expected}"
                )
            }
            Self::TargetSizeOverflow => {
                formatter.write_str("dimensões do alvo de janelas excedem o limite de memória")
            }
        }
    }
}

impl Error for WindowError {}

/// Janela retangular WIN0 ou WIN1.
///
/// A área é semiaberta: `[x1, x2) × [y1, y2)`. Um limite direito/inferior
/// além da tela, ou antes do limite esquerdo/superior, é interpretado como
/// a borda final da tela, como ocorre com os registradores de 8 bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RectWindow {
    /// Se a janela está habilitada.
    pub enabled: bool,
    /// Borda esquerda inclusiva.
    pub x1: u32,
    /// Borda direita exclusiva.
    pub x2: u32,
    /// Borda superior inclusiva.
    pub y1: u32,
    /// Borda inferior exclusiva.
    pub y2: u32,
    /// Bits WININ para BG0..BG3, OBJ e efeitos.
    pub layers: u8,
}

impl RectWindow {
    /// Cria uma janela ativa com limites e máscara de camada.
    #[must_use]
    pub const fn new(x1: u32, x2: u32, y1: u32, y2: u32, layers: u8) -> Self {
        Self {
            enabled: true,
            x1,
            x2,
            y1,
            y2,
            layers: layers & WINDOW_ALL,
        }
    }

    /// Janela desabilitada.
    #[must_use]
    pub const fn disabled() -> Self {
        Self {
            enabled: false,
            x1: 0,
            x2: 0,
            y1: 0,
            y2: 0,
            layers: WINDOW_ALL,
        }
    }

    fn contains(self, width: u32, height: u32, x: i32, y: i32) -> bool {
        if !self.enabled || x < 0 || y < 0 {
            return false;
        }
        let x = x as u32;
        let y = y as u32;
        axis_contains(x, self.x1, self.x2, width)
            && axis_contains(y, self.y1, self.y2, height)
    }
}

/// Máscara gerada pelos OBJ cujo modo OAM seleciona OBJ window.
#[derive(Debug, Clone, Copy)]
pub struct ObjWindowMask<'a> {
    /// Bytes não-zero indicam que o pixel pertence ao OBJ window.
    pub pixels: &'a [u8],
    /// Largura da máscara.
    pub width: u32,
    /// Altura da máscara.
    pub height: u32,
    /// WINOUT bits 8..13: camadas liberadas dentro da máscara.
    pub layers: u8,
}

/// Bits de WININ/WINOUT ativos para uma coordenada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowMask {
    /// BG0..BG3, OBJ e efeito.
    pub layers: u8,
}

impl WindowMask {
    /// Informa se BGn é visível neste pixel.
    #[must_use]
    pub const fn allows_bg(self, bg_index: u8) -> bool {
        if bg_index > 3 {
            return false;
        }
        self.layers & (1 << bg_index) != 0
    }

    /// Informa se OBJ é visível neste pixel.
    #[must_use]
    pub const fn allows_obj(self) -> bool {
        self.layers & WINDOW_OBJ != 0
    }

    /// Informa se BLDCNT/efeitos de cor estão habilitados neste pixel.
    #[must_use]
    pub const fn allows_color_effect(self) -> bool {
        self.layers & WINDOW_EFFECT != 0
    }
}

/// Sistema WIN0/WIN1/OBJ/outside para um único engine/tela.
#[derive(Debug, Clone, Copy)]
pub struct WindowSystem<'a> {
    width: u32,
    height: u32,
    win0: RectWindow,
    win1: RectWindow,
    obj_window: Option<ObjWindowMask<'a>>,
    outside_layers: u8,
}

impl<'a> WindowSystem<'a> {
    /// Cria o sistema e valida a dimensão da máscara OBJ opcional.
    ///
    /// A máscara deve ter exatamente `width * height` bytes, um por pixel.
    /// Um valor diferente de zero marca a região de OBJ window.
    ///
    /// # Errors
    ///
    /// Retorna erro para dimensões vazias, overflow ou tamanho de máscara
    /// incompatível com o quadro.
    pub fn new(
        width: u32,
        height: u32,
        win0: RectWindow,
        win1: RectWindow,
        obj_window: Option<ObjWindowMask<'a>>,
        outside_layers: u8,
    ) -> Result<Self, WindowError> {
        if width == 0 || height == 0 {
            return Err(WindowError::EmptyTarget);
        }
        let count = usize::try_from(width)
            .ok()
            .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
            .ok_or(WindowError::TargetSizeOverflow)?;
        if let Some(mask) = obj_window
            && (mask.width != width || mask.height != height || mask.pixels.len() != count)
        {
            return Err(WindowError::ObjMaskSizeMismatch {
                expected: count,
                actual: mask.pixels.len(),
            });
        }
        Ok(Self {
            width,
            height,
            win0,
            win1,
            obj_window,
            outside_layers: outside_layers & WINDOW_ALL,
        })
    }

    /// Retorna a dimensão do quadro.
    #[must_use]
    pub const fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Resolve a região de janela ativa na coordenada.
    ///
    /// A primeira região aplicável ganha: WIN0, WIN1, OBJ window e outside.
    /// Se nenhuma janela está habilitada, todas as camadas/efeitos são
    /// liberados, independentemente de `outside_layers`.
    #[must_use]
    pub fn mask_at(&self, x: i32, y: i32) -> WindowMask {
        if !self.win0.enabled && !self.win1.enabled && self.obj_window.is_none() {
            return WindowMask { layers: WINDOW_ALL };
        }
        if self.win0.contains(self.width, self.height, x, y) {
            return WindowMask {
                layers: self.win0.layers,
            };
        }
        if self.win1.contains(self.width, self.height, x, y) {
            return WindowMask {
                layers: self.win1.layers,
            };
        }
        if let Some(mask) = self.obj_window
            && x >= 0
            && y >= 0
            && (x as u32) < self.width
            && (y as u32) < self.height
            && mask.pixels[y as usize * self.width as usize + x as usize] != 0
        {
            return WindowMask {
                layers: mask.layers & WINDOW_ALL,
            };
        }
        WindowMask {
            layers: self.outside_layers,
        }
    }
}


fn axis_contains(position: u32, start: u32, end: u32, limit: u32) -> bool {
    let start = start.min(limit);
    let end = end.min(limit);
    if start <= end {
        position >= start && position < end
    } else {
        position >= start || position < end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: u8 = WINDOW_ALL;

    #[test]
    fn no_enabled_window_releases_all_layers_and_effects() {
        let windows = WindowSystem::new(
            4,
            4,
            RectWindow::disabled(),
            RectWindow::disabled(),
            None,
            0,
        )
        .unwrap();
        assert_eq!(windows.mask_at(1, 1), WindowMask { layers: ALL });
        assert!(windows.mask_at(1, 1).allows_bg(3));
        assert!(windows.mask_at(1, 1).allows_obj());
        assert!(windows.mask_at(1, 1).allows_color_effect());
    }

    #[test]
    fn win0_precedes_win1_and_win1_precedes_obj_window() {
        let obj_mask = [1_u8; 16];
        let windows = WindowSystem::new(
            4,
            4,
            RectWindow::new(1, 3, 1, 3, WINDOW_BG1),
            RectWindow::new(0, 4, 0, 4, WINDOW_BG2),
            Some(ObjWindowMask {
                pixels: &obj_mask,
                width: 4,
                height: 4,
                layers: WINDOW_BG3,
            }),
            WINDOW_BG0,
        )
        .unwrap();
        assert_eq!(windows.mask_at(1, 1).layers, WINDOW_BG1);
        assert_eq!(windows.mask_at(0, 0).layers, WINDOW_BG2);
    }

    #[test]
    fn obj_window_mask_precedes_outside_and_uses_its_own_layer_bits() {
        let mut obj_mask = [0_u8; 16];
        obj_mask[3 * 4 + 3] = 1;
        let windows = WindowSystem::new(
            4,
            4,
            RectWindow::disabled(),
            RectWindow::disabled(),
            Some(ObjWindowMask {
                pixels: &obj_mask,
                width: 4,
                height: 4,
                layers: WINDOW_BG3 | WINDOW_EFFECT,
            }),
            WINDOW_BG0,
        )
        .unwrap();
        assert_eq!(
            windows.mask_at(3, 3),
            WindowMask {
                layers: WINDOW_BG3 | WINDOW_EFFECT
            }
        );
        assert_eq!(windows.mask_at(0, 0).layers, WINDOW_BG0);
    }

    #[test]
    fn window_edges_are_half_open_and_wrap_to_screen_edge_when_invalid() {
        let window = RectWindow::new(2, 0, 1, 0, WINDOW_BG1);
        let windows =
            WindowSystem::new(4, 4, window, RectWindow::disabled(), None, WINDOW_BG0).unwrap();
        assert_eq!(windows.mask_at(2, 1).layers, WINDOW_BG1);
        assert_eq!(windows.mask_at(3, 3).layers, WINDOW_BG1);
        assert_eq!(windows.mask_at(1, 1).layers, WINDOW_BG0);
        assert_eq!(windows.mask_at(2, 0).layers, WINDOW_BG0);
        assert_eq!(windows.mask_at(4, 1).layers, WINDOW_BG0);
    }

    #[test]
    fn validates_empty_targets_and_obj_mask_dimensions() {
        assert_eq!(
            WindowSystem::new(
                0,
                4,
                RectWindow::disabled(),
                RectWindow::disabled(),
                None,
                ALL
            )
            .unwrap_err(),
            WindowError::EmptyTarget
        );
        assert_eq!(
            WindowSystem::new(
                2,
                2,
                RectWindow::disabled(),
                RectWindow::disabled(),
                Some(ObjWindowMask {
                    pixels: &[0; 3],
                    width: 2,
                    height: 2,
                    layers: ALL,
                }),
                ALL,
            )
            .unwrap_err(),
            WindowError::ObjMaskSizeMismatch {
                expected: 4,
                actual: 3
            }
        );
    }

    #[test]
    fn window_edges_wrap_across_the_screen_origin() {
        let window = RectWindow::new(6, 2, 5, 1, WINDOW_BG1);
        let windows = WindowSystem::new(
            8,
            8,
            window,
            RectWindow::disabled(),
            None,
            WINDOW_BG0,
        )
        .unwrap();

        assert_eq!(windows.mask_at(7, 7).layers, WINDOW_BG1);
        assert_eq!(windows.mask_at(0, 0).layers, WINDOW_BG1);
        assert_eq!(windows.mask_at(3, 3).layers, WINDOW_BG0);
        assert_eq!(windows.mask_at(6, 4).layers, WINDOW_BG0);
    }


}
