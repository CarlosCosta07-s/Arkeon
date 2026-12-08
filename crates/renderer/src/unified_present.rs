//! Composição RGBA por camadas para receitas One Screen/Remaster.
//!
//! Diferentemente de compose_presented_frame, esta camada não presume duas
//! telas DS lado a lado ou empilhadas. Cada fonte pode representar um motor
//! lógico já composto, uma camada BG/OBJ isolada ou uma camada de interface.

use crate::present::PresentedFrame;

/// Retângulo inteiro utilizado como origem ou destino de um blit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerRect {
    /// Coordenada horizontal.
    pub x: u32,
    /// Coordenada vertical.
    pub y: u32,
    /// Largura em pixels.
    pub width: u32,
    /// Altura em pixels.
    pub height: u32,
}

impl LayerRect {
    /// Cria um retângulo de origem/destino.
    #[must_use]
    pub const fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    fn fits(self, width: u32, height: u32) -> bool {
        self.width != 0
            && self.height != 0
            && self
                .x
                .checked_add(self.width)
                .is_some_and(|right| right <= width)
            && self
                .y
                .checked_add(self.height)
                .is_some_and(|bottom| bottom <= height)
    }
}

/// Buffer RGBA8 usado como uma das fontes da composição.
#[derive(Debug, Clone, Copy)]
pub struct LayerSourceFrame<'a> {
    /// Largura do buffer.
    pub width: u32,
    /// Altura do buffer.
    pub height: u32,
    /// Pixels RGBA8 em ordem de linhas.
    pub pixels: &'a [[u8; 4]],
}

/// Uma camada recortada e redimensionada sobre o canvas final.
///
/// A ordem do slice de camadas é a ordem de desenho: a última camada fica no
/// topo. A opacidade multiplica o alpha presente nos pixels da fonte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerBlit {
    /// Índice no slice de fontes recebido por compose_layered_frame.
    pub source_index: usize,
    /// Região lida da fonte.
    pub source: LayerRect,
    /// Região escrita no canvas.
    pub destination: LayerRect,
    /// Opacidade global de 0 (invisível) a 255 (opaca).
    pub opacity: u8,
}

/// Falhas ao validar ou executar uma composição por camadas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerComposeError {
    /// O canvas final tem uma dimensão vazia.
    EmptyCanvas,
    /// A quantidade de pixels da fonte difere de width × height.
    SourcePixelCountMismatch {
        /// Índice da fonte inválida.
        source_index: usize,
        /// Quantidade de pixels fornecida.
        actual: usize,
        /// Quantidade de pixels esperada.
        expected: usize,
    },
    /// A camada referencia uma fonte inexistente.
    SourceIndexOutOfRange {
        /// Índice solicitado.
        source_index: usize,
        /// Quantidade de fontes disponíveis.
        source_count: usize,
    },
    /// O recorte de origem sai dos limites da fonte ou tem tamanho zero.
    SourceRectOutOfBounds {
        /// Índice da camada inválida.
        layer_index: usize,
    },
    /// O destino sai dos limites do canvas ou tem tamanho zero.
    DestinationRectOutOfBounds {
        /// Índice da camada inválida.
        layer_index: usize,
    },
    /// As dimensões do canvas excedem os limites representáveis.
    CanvasSizeOverflow,
    /// O host não conseguiu reservar o buffer final.
    AllocationFailed,
}

impl std::fmt::Display for LayerComposeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyCanvas => formatter.write_str("canvas de composição vazio"),
            Self::SourcePixelCountMismatch {
                source_index,
                actual,
                expected,
            } => write!(
                formatter,
                "fonte {source_index} tem {actual} pixels; esperado {expected}"
            ),
            Self::SourceIndexOutOfRange {
                source_index,
                source_count,
            } => write!(
                formatter,
                "camada referencia fonte {source_index}; existem {source_count} fontes"
            ),
            Self::SourceRectOutOfBounds { layer_index } => {
                write!(
                    formatter,
                    "recorte de origem inválido na camada {layer_index}"
                )
            }
            Self::DestinationRectOutOfBounds { layer_index } => {
                write!(formatter, "destino inválido na camada {layer_index}")
            }
            Self::CanvasSizeOverflow => {
                formatter.write_str("dimensões do canvas excedem os limites do host")
            }
            Self::AllocationFailed => {
                formatter.write_str("não foi possível reservar o canvas composto")
            }
        }
    }
}

impl std::error::Error for LayerComposeError {}

/// Compõe fontes RGBA em um canvas lógico de tamanho arbitrário.
///
/// Usa nearest-neighbour para preservar a natureza pixel-art do DS. Os
/// retângulos de origem permitem recortar apenas a parte necessária de uma
/// tela/camada; os de destino reposicionam ou ampliam esse recorte. O alpha da
/// fonte e a opacidade global são combinados por source-over.
///
/// # Errors
///
/// Retorna erro para fontes, recortes, destinos ou dimensões inválidas, e caso
/// o host não consiga representar/reservar o canvas final.
pub fn compose_layered_frame(
    width: u32,
    height: u32,
    sources: &[LayerSourceFrame<'_>],
    layers: &[LayerBlit],
    clear_color: [u8; 4],
) -> Result<PresentedFrame, LayerComposeError> {
    if width == 0 || height == 0 {
        return Err(LayerComposeError::EmptyCanvas);
    }

    let pixel_count = usize::try_from(width)
        .ok()
        .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
        .ok_or(LayerComposeError::CanvasSizeOverflow)?;

    for (source_index, source) in sources.iter().enumerate() {
        let expected = u64::from(source.width)
            .checked_mul(u64::from(source.height))
            .and_then(|count| usize::try_from(count).ok())
            .ok_or(LayerComposeError::CanvasSizeOverflow)?;
        if source.pixels.len() != expected {
            return Err(LayerComposeError::SourcePixelCountMismatch {
                source_index,
                actual: source.pixels.len(),
                expected,
            });
        }
    }

    for (layer_index, layer) in layers.iter().enumerate() {
        let Some(source) = sources.get(layer.source_index) else {
            return Err(LayerComposeError::SourceIndexOutOfRange {
                source_index: layer.source_index,
                source_count: sources.len(),
            });
        };
        if !layer.source.fits(source.width, source.height) {
            return Err(LayerComposeError::SourceRectOutOfBounds { layer_index });
        }
        if !layer.destination.fits(width, height) {
            return Err(LayerComposeError::DestinationRectOutOfBounds { layer_index });
        }
    }

    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(pixel_count)
        .map_err(|_| LayerComposeError::AllocationFailed)?;
    pixels.resize(pixel_count, clear_color);

    for layer in layers {
        let source = &sources[layer.source_index];
        let source_width = source.width as usize;
        let destination_width = width as usize;

        for dy in 0..layer.destination.height {
            let source_y = layer.source.y
                + ((u64::from(dy) * u64::from(layer.source.height))
                    / u64::from(layer.destination.height)) as u32;
            for dx in 0..layer.destination.width {
                let source_x = layer.source.x
                    + ((u64::from(dx) * u64::from(layer.source.width))
                        / u64::from(layer.destination.width)) as u32;

                let source_index = source_y as usize * source_width + source_x as usize;
                let destination_x = layer.destination.x + dx;
                let destination_y = layer.destination.y + dy;
                let destination_index =
                    destination_y as usize * destination_width + destination_x as usize;

                let source_pixel = source.pixels[source_index];
                if source_pixel[3] == 0 || layer.opacity == 0 {
                    continue;
                }

                pixels[destination_index] =
                    source_over(source_pixel, pixels[destination_index], layer.opacity);
            }
        }
    }

    Ok(PresentedFrame {
        width,
        height,
        pixels,
    })
}

fn source_over(source: [u8; 4], destination: [u8; 4], opacity: u8) -> [u8; 4] {
    let source_alpha = (u32::from(source[3]) * u32::from(opacity) + 127) / 255;
    let destination_alpha = u32::from(destination[3]);
    let inverse_source_alpha = 255 - source_alpha;

    let output_alpha = source_alpha + (destination_alpha * inverse_source_alpha + 127) / 255;
    if output_alpha == 0 {
        return [0, 0, 0, 0];
    }

    let mut output = [0_u8; 4];
    for channel in 0..3 {
        let source_premultiplied = u32::from(source[channel]) * source_alpha;
        let destination_premultiplied =
            (u32::from(destination[channel]) * destination_alpha * inverse_source_alpha + 127)
                / 255;
        let value =
            (source_premultiplied + destination_premultiplied + output_alpha / 2) / output_alpha;
        output[channel] = value.min(255) as u8;
    }
    output[3] = output_alpha.min(255) as u8;
    output
}

#[cfg(test)]
mod tests {
    use super::{LayerBlit, LayerComposeError, LayerRect, LayerSourceFrame, compose_layered_frame};

    #[test]
    fn overlays_a_transparent_hud_over_a_logical_main_engine_frame() {
        let main = vec![[20, 40, 60, 255]; 4 * 4];
        let mut hud = vec![[0, 0, 0, 0]; 2 * 2];
        hud[0] = [220, 100, 20, 255];
        let sources = [
            LayerSourceFrame {
                width: 4,
                height: 4,
                pixels: &main,
            },
            LayerSourceFrame {
                width: 2,
                height: 2,
                pixels: &hud,
            },
        ];
        let layers = [
            LayerBlit {
                source_index: 0,
                source: LayerRect::new(0, 0, 4, 4),
                destination: LayerRect::new(0, 0, 8, 8),
                opacity: 255,
            },
            LayerBlit {
                source_index: 1,
                source: LayerRect::new(0, 0, 2, 2),
                destination: LayerRect::new(2, 2, 4, 4),
                opacity: 255,
            },
        ];

        let frame = compose_layered_frame(8, 8, &sources, &layers, [0, 0, 0, 255]).unwrap();
        assert_eq!((frame.width, frame.height), (8, 8));
        assert_eq!(frame.pixels[0], [20, 40, 60, 255]);
        assert_eq!(frame.pixels[2 * 8 + 2], [220, 100, 20, 255]);
        assert_eq!(frame.pixels[7 * 8 + 7], [20, 40, 60, 255]);
    }

    #[test]
    fn source_crop_and_nearest_neighbour_scaling_select_the_requested_quadrant() {
        let source = [
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [0, 0, 255, 255],
            [255, 255, 0, 255],
        ];
        let sources = [LayerSourceFrame {
            width: 2,
            height: 2,
            pixels: &source,
        }];
        let layers = [LayerBlit {
            source_index: 0,
            source: LayerRect::new(1, 0, 1, 1),
            destination: LayerRect::new(0, 0, 2, 2),
            opacity: 255,
        }];

        let frame = compose_layered_frame(2, 2, &sources, &layers, [0, 0, 0, 0]).unwrap();
        assert_eq!(frame.pixels, vec![[0, 255, 0, 255]; 4]);
    }

    #[test]
    fn later_layers_are_drawn_over_earlier_layers_with_source_over_alpha() {
        let background = [[0, 0, 255, 255]];
        let overlay = [[255, 0, 0, 128]];
        let sources = [
            LayerSourceFrame {
                width: 1,
                height: 1,
                pixels: &background,
            },
            LayerSourceFrame {
                width: 1,
                height: 1,
                pixels: &overlay,
            },
        ];
        let layers = [
            LayerBlit {
                source_index: 0,
                source: LayerRect::new(0, 0, 1, 1),
                destination: LayerRect::new(0, 0, 1, 1),
                opacity: 255,
            },
            LayerBlit {
                source_index: 1,
                source: LayerRect::new(0, 0, 1, 1),
                destination: LayerRect::new(0, 0, 1, 1),
                opacity: 255,
            },
        ];

        let frame = compose_layered_frame(1, 1, &sources, &layers, [0, 0, 0, 0]).unwrap();
        assert_eq!(frame.pixels[0], [128, 0, 127, 255]);
    }

    #[test]
    fn rejects_missing_sources_and_out_of_bounds_rectangles() {
        let source = [[1, 2, 3, 255]; 4];
        let sources = [LayerSourceFrame {
            width: 2,
            height: 2,
            pixels: &source,
        }];
        let missing_source = [LayerBlit {
            source_index: 1,
            source: LayerRect::new(0, 0, 1, 1),
            destination: LayerRect::new(0, 0, 1, 1),
            opacity: 255,
        }];
        assert_eq!(
            compose_layered_frame(2, 2, &sources, &missing_source, [0; 4]),
            Err(LayerComposeError::SourceIndexOutOfRange {
                source_index: 1,
                source_count: 1,
            })
        );

        let bad_source = [LayerBlit {
            source_index: 0,
            source: LayerRect::new(1, 1, 2, 2),
            destination: LayerRect::new(0, 0, 1, 1),
            opacity: 255,
        }];
        assert_eq!(
            compose_layered_frame(2, 2, &sources, &bad_source, [0; 4]),
            Err(LayerComposeError::SourceRectOutOfBounds { layer_index: 0 })
        );

        let bad_destination = [LayerBlit {
            source_index: 0,
            source: LayerRect::new(0, 0, 1, 1),
            destination: LayerRect::new(2, 0, 1, 1),
            opacity: 255,
        }];
        assert_eq!(
            compose_layered_frame(2, 2, &sources, &bad_destination, [0; 4]),
            Err(LayerComposeError::DestinationRectOutOfBounds { layer_index: 0 })
        );
    }

    #[test]
    fn opacity_can_leave_the_source_invisible() {
        let source = [[255, 255, 255, 255]];
        let sources = [LayerSourceFrame {
            width: 1,
            height: 1,
            pixels: &source,
        }];
        let layer = [LayerBlit {
            source_index: 0,
            source: LayerRect::new(0, 0, 1, 1),
            destination: LayerRect::new(0, 0, 1, 1),
            opacity: 0,
        }];

        let frame = compose_layered_frame(1, 1, &sources, &layer, [7, 8, 9, 255]).unwrap();
        assert_eq!(frame.pixels, vec![[7, 8, 9, 255]]);
    }
}
