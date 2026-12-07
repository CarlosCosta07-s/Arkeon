//! Montagem dos dois framebuffers DS em um canvas RGBA8 para apresentação host.
//!
//! O módulo não cria janela nem escala pixels: entrega um canvas pronto para
//! upload por um backend de desktop ou Android. A transformação de coordenadas
//! de toque permanece no módulo de layout do engine.

/// Dimensões físicas de cada tela Nintendo DS.
pub const DS_SCREEN_WIDTH: u32 = 256;
/// Altura física de cada tela Nintendo DS.
pub const DS_SCREEN_HEIGHT: u32 = 192;
/// Espaçamento máximo permitido entre telas.
pub const MAX_SCREEN_GAP: u16 = 64;

/// Tela de origem selecionada para apresentação.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// Tela superior do DS.
    Top,
    /// Tela inferior sensível ao toque.
    Bottom,
}

/// Organização das duas telas no canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenArrangement {
    /// Telas uma sobre a outra.
    Stacked,
    /// Telas lado a lado.
    SideBySide,
}

/// Configuração de apresentação das telas DS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentationLayout {
    /// Apresenta ambas as telas, com orientação, intervalo e ordem configuráveis.
    Dual {
        /// Organização do par de telas.
        arrangement: ScreenArrangement,
        /// Espaço em pixels entre as telas.
        gap: u16,
        /// Troca a posição visual das telas sem alterar sua identidade.
        swap_screens: bool,
    },
    /// Apresenta somente uma das telas em resolução nativa.
    Single {
        /// Tela que permanecerá visível.
        screen: Screen,
    },
}

impl Default for PresentationLayout {
    fn default() -> Self {
        Self::Dual {
            arrangement: ScreenArrangement::Stacked,
            gap: 0,
            swap_screens: false,
        }
    }
}

/// Canvas RGBA8 pronto para ser enviado ao presenter da plataforma.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresentedFrame {
    /// Largura do canvas.
    pub width: u32,
    /// Altura do canvas.
    pub height: u32,
    /// Pixels RGBA8 em ordem de linhas.
    pub pixels: Vec<[u8; 4]>,
}

/// Erros ao montar o canvas de apresentação.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentationError {
    /// Um framebuffer não contém exatamente 256 × 192 pixels.
    InvalidScreenBuffer {
        /// Tela com tamanho incorreto.
        screen: Screen,
        /// Quantidade de pixels recebida.
        actual: usize,
        /// Quantidade de pixels esperada.
        expected: usize,
    },
    /// O intervalo excede o limite suportado.
    GapTooLarge(u16),
    /// A dimensão ou a quantidade de pixels excedeu os limites do host.
    CanvasTooLarge,
}

impl std::fmt::Display for PresentationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidScreenBuffer {
                screen,
                actual,
                expected,
            } => {
                write!(
                    formatter,
                    "framebuffer {screen:?} tem {actual} pixels; esperado {expected}"
                )
            }
            Self::GapTooLarge(gap) => write!(
                formatter,
                "intervalo entre telas excede {MAX_SCREEN_GAP}: {gap}"
            ),
            Self::CanvasTooLarge => {
                formatter.write_str("canvas de apresentação excede os limites do host")
            }
        }
    }
}

impl std::error::Error for PresentationError {}

/// Monta um canvas a partir dos dois framebuffers DS.
///
/// O fundo do intervalo entre telas é preto opaco. Os buffers de entrada não
/// são modificados e a ordem visual nunca altera qual buffer representa o
/// painel inferior sensível ao toque.
///
/// # Errors
///
/// Retorna erro para buffers com dimensões incorretas, intervalos excessivos
/// ou dimensões que não podem ser representadas/alocadas pelo host.
pub fn compose_presented_frame(
    top: &[[u8; 4]],
    bottom: &[[u8; 4]],
    layout: PresentationLayout,
) -> Result<PresentedFrame, PresentationError> {
    validate_screen_buffer(Screen::Top, top)?;
    validate_screen_buffer(Screen::Bottom, bottom)?;

    match layout {
        PresentationLayout::Single { screen } => {
            let source = match screen {
                Screen::Top => top,
                Screen::Bottom => bottom,
            };
            Ok(PresentedFrame {
                width: DS_SCREEN_WIDTH,
                height: DS_SCREEN_HEIGHT,
                pixels: source.to_vec(),
            })
        }
        PresentationLayout::Dual {
            arrangement,
            gap,
            swap_screens,
        } => {
            if gap > MAX_SCREEN_GAP {
                return Err(PresentationError::GapTooLarge(gap));
            }
            let gap = u32::from(gap);
            let (width, height, first_origin, second_origin) = match arrangement {
                ScreenArrangement::Stacked => (
                    DS_SCREEN_WIDTH,
                    DS_SCREEN_HEIGHT * 2 + gap,
                    (0, 0),
                    (0, DS_SCREEN_HEIGHT + gap),
                ),
                ScreenArrangement::SideBySide => (
                    DS_SCREEN_WIDTH * 2 + gap,
                    DS_SCREEN_HEIGHT,
                    (0, 0),
                    (DS_SCREEN_WIDTH + gap, 0),
                ),
            };
            let pixel_count = usize::try_from(width)
                .ok()
                .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
                .ok_or(PresentationError::CanvasTooLarge)?;
            let mut pixels = vec![[0, 0, 0, 255]; pixel_count];
            let (top_origin, bottom_origin) = if swap_screens {
                (second_origin, first_origin)
            } else {
                (first_origin, second_origin)
            };
            blit_native(top, width, &mut pixels, top_origin);
            blit_native(bottom, width, &mut pixels, bottom_origin);
            Ok(PresentedFrame {
                width,
                height,
                pixels,
            })
        }
    }
}

fn validate_screen_buffer(screen: Screen, pixels: &[[u8; 4]]) -> Result<(), PresentationError> {
    let expected = (DS_SCREEN_WIDTH * DS_SCREEN_HEIGHT) as usize;
    if pixels.len() != expected {
        return Err(PresentationError::InvalidScreenBuffer {
            screen,
            actual: pixels.len(),
            expected,
        });
    }
    Ok(())
}

fn blit_native(
    source: &[[u8; 4]],
    destination_width: u32,
    destination: &mut [[u8; 4]],
    origin: (u32, u32),
) {
    let source_width = DS_SCREEN_WIDTH as usize;
    let destination_width = destination_width as usize;
    let origin_x = origin.0 as usize;
    let origin_y = origin.1 as usize;
    for row in 0..DS_SCREEN_HEIGHT as usize {
        let source_start = row * source_width;
        let destination_start = (origin_y + row) * destination_width + origin_x;
        destination[destination_start..destination_start + source_width]
            .copy_from_slice(&source[source_start..source_start + source_width]);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DS_SCREEN_HEIGHT, DS_SCREEN_WIDTH, MAX_SCREEN_GAP, PresentationError, PresentationLayout,
        Screen, ScreenArrangement, compose_presented_frame,
    };

    fn solid(color: [u8; 4]) -> Vec<[u8; 4]> {
        vec![color; (DS_SCREEN_WIDTH * DS_SCREEN_HEIGHT) as usize]
    }

    #[test]
    fn stacks_both_screens_and_keeps_gap_opaque_black() {
        let top = solid([255, 0, 0, 255]);
        let bottom = solid([0, 0, 255, 255]);
        let frame = compose_presented_frame(
            &top,
            &bottom,
            PresentationLayout::Dual {
                arrangement: ScreenArrangement::Stacked,
                gap: 4,
                swap_screens: false,
            },
        )
        .expect("canvas empilhado");
        assert_eq!(frame.width, DS_SCREEN_WIDTH);
        assert_eq!(frame.height, DS_SCREEN_HEIGHT * 2 + 4);
        assert_eq!(frame.pixels[0], [255, 0, 0, 255]);
        let gap_start = (DS_SCREEN_HEIGHT as usize) * frame.width as usize;
        assert_eq!(frame.pixels[gap_start], [0, 0, 0, 255]);
        let bottom_start = (DS_SCREEN_HEIGHT as usize + 4) * frame.width as usize;
        assert_eq!(frame.pixels[bottom_start], [0, 0, 255, 255]);
    }

    #[test]
    fn side_by_side_swap_changes_position_not_screen_identity() {
        let top = solid([255, 0, 0, 255]);
        let bottom = solid([0, 0, 255, 255]);
        let frame = compose_presented_frame(
            &top,
            &bottom,
            PresentationLayout::Dual {
                arrangement: ScreenArrangement::SideBySide,
                gap: 0,
                swap_screens: true,
            },
        )
        .expect("canvas horizontal");
        assert_eq!(frame.width, DS_SCREEN_WIDTH * 2);
        assert_eq!(frame.height, DS_SCREEN_HEIGHT);
        assert_eq!(frame.pixels[0], [0, 0, 255, 255]);
        assert_eq!(frame.pixels[DS_SCREEN_WIDTH as usize], [255, 0, 0, 255]);
    }

    #[test]
    fn single_screen_returns_only_the_selected_native_buffer() {
        let top = solid([255, 0, 0, 255]);
        let bottom = solid([0, 0, 255, 255]);
        let frame = compose_presented_frame(
            &top,
            &bottom,
            PresentationLayout::Single {
                screen: Screen::Bottom,
            },
        )
        .expect("tela inferior");
        assert_eq!(frame.width, DS_SCREEN_WIDTH);
        assert_eq!(frame.height, DS_SCREEN_HEIGHT);
        assert_eq!(frame.pixels, bottom);
    }

    #[test]
    fn rejects_invalid_buffers_and_excessive_gap() {
        let top = solid([255, 0, 0, 255]);
        let bottom = solid([0, 0, 255, 255]);
        assert!(matches!(
            compose_presented_frame(&top[..10], &bottom, PresentationLayout::default()),
            Err(PresentationError::InvalidScreenBuffer {
                screen: Screen::Top,
                ..
            })
        ));
        assert_eq!(
            compose_presented_frame(
                &top,
                &bottom,
                PresentationLayout::Dual {
                    arrangement: ScreenArrangement::Stacked,
                    gap: MAX_SCREEN_GAP + 1,
                    swap_screens: false,
                },
            ),
            Err(PresentationError::GapTooLarge(MAX_SCREEN_GAP + 1))
        );
    }
}
