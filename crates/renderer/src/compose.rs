//! Composição por prioridade de BGs, sprites e cor de fundo de uma engine 2D.
//!
//! Regra do hardware: para cada pixel vence a camada de menor prioridade (0 no
//! topo); em empate de prioridade, sprites ficam acima dos BGs, e entre BGs o
//! de menor número fica acima. Sem nenhum pixel opaco aparece a cor de fundo,
//! que é a entrada 0 da paleta de BG.
//!
//! O compositor oferece caminhos separados para janelas, mosaic rasterizado
//! e efeitos de cor. O coordenador hardware_2d reúne esses estágios a partir
//! dos registradores, VRAM, palette RAM e OAM de um frame.

use crate::bg_text::IndexedPixel;
use crate::obj::ObjPixel;
use crate::palette::bgr555_to_rgba;

/// Camada de BG já renderizada, com a prioridade do registrador BGnCNT.
#[derive(Debug, Clone, Copy)]
pub struct BgInput<'a> {
    /// Pixels `largura x altura`, linha a linha.
    pub pixels: &'a [IndexedPixel],
    /// Prioridade 0-3.
    pub priority: u8,
}

/// Par de paletas usadas pelo compositor para BG indexado e OBJ indexado.
#[derive(Debug, Clone, Copy)]
pub struct ComposePalettes<'a> {
    /// Paleta BG em BGR555 (mínimo de 256 entradas).
    pub background: &'a [u16],
    /// Paleta OBJ em BGR555 (mínimo de 256 entradas).
    pub objects: &'a [u16],
}

/// Camada BG já rasterizada em RGBA8, por exemplo um bitmap direct-color affine.
///
/// `bg_index` é o número real BG0..BG3. Diferentemente de `BgInput`, que
/// mantém a convenção histórica de BGs contíguos começando em BG0, esta forma
/// permite misturar camadas indexadas e camadas RGBA sem perder a ordem de BG.
#[derive(Debug, Clone, Copy)]
pub struct RgbaBgInput<'a> {
    /// Pixels RGBA8 `largura x altura`, linha a linha; alpha zero é transparente.
    pub pixels: &'a [[u8; 4]],
    /// Prioridade 0-3 do BGnCNT.
    pub priority: u8,
    /// Índice real do background (0..=3).
    pub bg_index: u8,
}

/// Conjunto completo de rasters e paletas enviado ao compositor com janelas.
#[derive(Debug, Clone, Copy)]
pub struct RgbaComposeScene<'a> {
    /// BGs indexados, em ordem BG0, BG1, BG2, BG3.
    pub indexed_bgs: &'a [BgInput<'a>],
    /// BGs RGBA, com índice BG explícito.
    pub rgba_bgs: &'a [RgbaBgInput<'a>],
    /// Linha de pixels OBJ já resolvida por prioridade/OAM.
    pub objects: Option<&'a [ObjPixel]>,
    /// Paletas BG e OBJ em BGR555.
    pub palettes: ComposePalettes<'a>,
}

#[derive(Debug, Clone, Copy)]
struct ComposeCandidate {
    color_bgr555: u16,
    rgba: [u8; 4],
    target: u8,
}

/// Erros de composição.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComposeError {
    /// Alguma camada não tem `largura x altura` pixels.
    LayerSizeMismatch,
    /// Uma paleta tem menos de 256 entradas.
    PaletteTooSmall,
    /// Prioridade fora de 0-3.
    BadPriority,
    /// Mais de quatro camadas de fundo foram fornecidas.
    TooManyBackgrounds,
    /// O índice do BG RGBA não está em 0..=3.
    BadBackgroundIndex(u8),
    /// Duas camadas tentam ocupar o mesmo BG0..BG3.
    DuplicateBackgroundIndex(u8),
    /// Não foi possível reservar a memória do quadro composto.
    AllocationFailed,
    /// As dimensões do sistema de janelas não correspondem ao quadro.
    WindowDimensionsMismatch {
        /// Dimensão esperada do compositor.
        expected: (u32, u32),
        /// Dimensão configurada no sistema de janelas.
        actual: (u32, u32),
    },
}

impl std::fmt::Display for ComposeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::LayerSizeMismatch => "camada com tamanho diferente do quadro",
            Self::PaletteTooSmall => "paleta com menos de 256 entradas",
            Self::BadPriority => "prioridade fora de 0-3",
            Self::TooManyBackgrounds => "o compositor DS aceita até quatro camadas BG",
            Self::BadBackgroundIndex(_) => "índice de BG RGBA fora de 0..=3",
            Self::DuplicateBackgroundIndex(_) => "duas camadas usam o mesmo índice BG",
            Self::AllocationFailed => "não foi possível reservar o quadro composto",
            Self::WindowDimensionsMismatch { .. } => {
                "dimensões do sistema de janelas diferentes do quadro"
            }
        };
        formatter.write_str(text)
    }
}

impl std::error::Error for ComposeError {}

/// Compõe um quadro RGBA8. Os BGs são dados na ordem do número (BG0 primeiro).
///
/// A cor de um pixel é `paleta[banco * 16 + índice]`, o que serve a 4 bpp
/// (índice até 15) e a 8 bpp (banco 0).
pub fn compose_rgba(
    width: u32,
    height: u32,
    bgs: &[BgInput<'_>],
    objs: Option<&[ObjPixel]>,
    bg_palette: &[u16],
    obj_palette: &[u16],
) -> Result<Vec<[u8; 4]>, ComposeError> {
    let count = width as usize * height as usize;
    if bgs.iter().any(|bg| bg.pixels.len() != count)
        || objs.is_some_and(|layer| layer.len() != count)
    {
        return Err(ComposeError::LayerSizeMismatch);
    }
    if bg_palette.len() < 256 || obj_palette.len() < 256 {
        return Err(ComposeError::PaletteTooSmall);
    }
    if bgs.iter().any(|bg| bg.priority > 3)
        || objs.is_some_and(|l| l.iter().any(|o| o.priority > 3))
    {
        return Err(ComposeError::BadPriority);
    }
    let slot = |pixel: IndexedPixel| usize::from(pixel.bank) * 16 + usize::from(pixel.index);
    let backdrop = bgr555_to_rgba(bg_palette[0]);
    let mut out = Vec::with_capacity(count);
    for position in 0..count {
        let mut color = backdrop;
        'priorities: for priority in 0..4u8 {
            if let Some(layer) = objs {
                let sprite = layer[position];
                if sprite.pixel.is_opaque() && sprite.priority == priority {
                    color = bgr555_to_rgba(obj_palette[slot(sprite.pixel)]);
                    break 'priorities;
                }
            }
            for bg in bgs {
                let pixel = bg.pixels[position];
                if bg.priority == priority && pixel.is_opaque() {
                    color = bgr555_to_rgba(bg_palette[slot(pixel)]);
                    break 'priorities;
                }
            }
        }
        out.push(color);
    }
    Ok(out)
}

/// Compõe BGs indexados e BGs RGBA na mesma ordenação de prioridade DS.
///
/// `bgs` mantém a convenção legada de posições contíguas BG0, BG1...
/// `rgba_bgs` permite indicar explicitamente o número do BG para camadas
/// produzidas por bitmap affine ou outros rasterizadores direct-color.
/// OBJ vence BG no empate de prioridade; entre BGs, vence o menor índice.
///
/// # Errors
///
/// Retorna erro quando os buffers não correspondem ao tamanho do quadro,
/// quando existem prioridades/índices inválidos ou quando há mais de quatro BGs.
pub fn compose_rgba_with_rasters(
    width: u32,
    height: u32,
    bgs: &[BgInput<'_>],
    rgba_bgs: &[RgbaBgInput<'_>],
    objs: Option<&[ObjPixel]>,
    bg_palette: &[u16],
    obj_palette: &[u16],
) -> Result<Vec<[u8; 4]>, ComposeError> {
    if bgs.len() + rgba_bgs.len() > 4 {
        return Err(ComposeError::TooManyBackgrounds);
    }
    let count = usize::try_from(width)
        .ok()
        .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
        .ok_or(ComposeError::LayerSizeMismatch)?;
    if bgs.iter().any(|bg| bg.pixels.len() != count)
        || rgba_bgs.iter().any(|bg| bg.pixels.len() != count)
        || objs.is_some_and(|layer| layer.len() != count)
    {
        return Err(ComposeError::LayerSizeMismatch);
    }
    if bg_palette.len() < 256 || obj_palette.len() < 256 {
        return Err(ComposeError::PaletteTooSmall);
    }
    if bgs.iter().any(|bg| bg.priority > 3)
        || rgba_bgs.iter().any(|bg| bg.priority > 3)
        || objs.is_some_and(|layer| layer.iter().any(|pixel| pixel.priority > 3))
    {
        return Err(ComposeError::BadPriority);
    }

    let mut bg_present = [false; 4];
    for present in bg_present.iter_mut().take(bgs.len()) {
        *present = true;
    }
    for bg in rgba_bgs {
        if bg.bg_index >= 4 {
            return Err(ComposeError::BadBackgroundIndex(bg.bg_index));
        }
        let slot = usize::from(bg.bg_index);
        if bg_present[slot] {
            return Err(ComposeError::DuplicateBackgroundIndex(bg.bg_index));
        }
        bg_present[slot] = true;
    }

    let palette_slot =
        |pixel: IndexedPixel| usize::from(pixel.bank) * 16 + usize::from(pixel.index);
    let backdrop = bgr555_to_rgba(bg_palette[0]);
    let mut output = Vec::new();
    output
        .try_reserve_exact(count)
        .map_err(|_| ComposeError::AllocationFailed)?;

    for position in 0..count {
        let mut color = backdrop;
        'priorities: for priority in 0..4_u8 {
            if let Some(layer) = objs {
                let sprite = layer[position];
                if sprite.pixel.is_opaque() && sprite.priority == priority {
                    color = bgr555_to_rgba(obj_palette[palette_slot(sprite.pixel)]);
                    break 'priorities;
                }
            }

            for bg_index in 0..4 {
                if bg_index < bgs.len() {
                    let bg = bgs[bg_index];
                    let pixel = bg.pixels[position];
                    if bg.priority == priority && pixel.is_opaque() {
                        color = bgr555_to_rgba(bg_palette[palette_slot(pixel)]);
                        break 'priorities;
                    }
                    continue;
                }

                if let Some(bg) = rgba_bgs
                    .iter()
                    .find(|bg| usize::from(bg.bg_index) == bg_index)
                    && bg.priority == priority
                {
                    let rgba = bg.pixels[position];
                    if rgba[3] != 0 {
                        color = rgba;
                        break 'priorities;
                    }
                }
            }
        }
        output.push(color);
    }
    Ok(output)
}

/// Converte RGBA8 para o domínio BGR555 dos efeitos de cor do DS.
fn rgba_to_bgr555(pixel: [u8; 4]) -> u16 {
    u16::from(pixel[0] >> 3) | (u16::from(pixel[1] >> 3) << 5) | (u16::from(pixel[2] >> 3) << 10)
}

/// Compõe BGs indexados e rasterizados aplicando efeitos de cor BGR555.
///
/// Esta variante permite que bitmap affine direct-color participe como
/// primeiro/segundo alvo de alpha blend, brighten e darken. A camada RGBA é
/// quantizada para BGR555 no ponto de aplicação do efeito, conforme o domínio
/// de cor do hardware.
pub fn compose_rgba_with_rasters_and_effects(
    width: u32,
    height: u32,
    bgs: &[BgInput<'_>],
    rgba_bgs: &[RgbaBgInput<'_>],
    objs: Option<&[ObjPixel]>,
    palettes: ComposePalettes<'_>,
    effects: crate::color_effects::ColorEffectConfig,
) -> Result<Vec<[u8; 4]>, ComposeError> {
    use crate::color_effects::{
        TARGET_BACKDROP, TARGET_BG0, TARGET_BG1, TARGET_BG2, TARGET_BG3, TARGET_OBJ,
    };

    if bgs.len() + rgba_bgs.len() > 4 {
        return Err(ComposeError::TooManyBackgrounds);
    }
    let count = usize::try_from(width)
        .ok()
        .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
        .ok_or(ComposeError::LayerSizeMismatch)?;
    if bgs.iter().any(|bg| bg.pixels.len() != count)
        || rgba_bgs.iter().any(|bg| bg.pixels.len() != count)
        || objs.is_some_and(|layer| layer.len() != count)
    {
        return Err(ComposeError::LayerSizeMismatch);
    }
    if palettes.background.len() < 256 || palettes.objects.len() < 256 {
        return Err(ComposeError::PaletteTooSmall);
    }
    if bgs.iter().any(|bg| bg.priority > 3)
        || rgba_bgs.iter().any(|bg| bg.priority > 3)
        || objs.is_some_and(|layer| layer.iter().any(|pixel| pixel.priority > 3))
    {
        return Err(ComposeError::BadPriority);
    }

    let mut bg_present = [false; 4];
    for present in bg_present.iter_mut().take(bgs.len()) {
        *present = true;
    }
    for bg in rgba_bgs {
        if bg.bg_index >= 4 {
            return Err(ComposeError::BadBackgroundIndex(bg.bg_index));
        }
        let slot = usize::from(bg.bg_index);
        if bg_present[slot] {
            return Err(ComposeError::DuplicateBackgroundIndex(bg.bg_index));
        }
        bg_present[slot] = true;
    }

    let bg_targets = [TARGET_BG0, TARGET_BG1, TARGET_BG2, TARGET_BG3];
    let palette_slot =
        |pixel: IndexedPixel| usize::from(pixel.bank) * 16 + usize::from(pixel.index);
    let mut output = Vec::new();
    output
        .try_reserve_exact(count)
        .map_err(|_| ComposeError::AllocationFailed)?;

    for position in 0..count {
        // Até quatro BGs, um OBJ e o backdrop: seis candidatos no máximo.
        let mut candidates = [(0_u16, 0_u8); 6];
        let mut candidate_count = 0;

        for priority in 0..4_u8 {
            if let Some(layer) = objs {
                let sprite = layer[position];
                if sprite.pixel.is_opaque() && sprite.priority == priority {
                    candidates[candidate_count] =
                        (palettes.objects[palette_slot(sprite.pixel)], TARGET_OBJ);
                    candidate_count += 1;
                }
            }

            for bg_index in 0..4 {
                if bg_index < bgs.len() {
                    let bg = bgs[bg_index];
                    let pixel = bg.pixels[position];
                    if bg.priority == priority && pixel.is_opaque() {
                        candidates[candidate_count] = (
                            palettes.background[palette_slot(pixel)],
                            bg_targets[bg_index],
                        );
                        candidate_count += 1;
                    }
                    continue;
                }

                if let Some(bg) = rgba_bgs
                    .iter()
                    .find(|bg| usize::from(bg.bg_index) == bg_index)
                    && bg.priority == priority
                {
                    let rgba = bg.pixels[position];
                    if rgba[3] != 0 {
                        candidates[candidate_count] = (rgba_to_bgr555(rgba), bg_targets[bg_index]);
                        candidate_count += 1;
                    }
                }
            }
        }

        candidates[candidate_count] = (palettes.background[0], TARGET_BACKDROP);
        candidate_count += 1;
        let (first, first_target) = candidates[0];
        let (second, second_target) = candidates[1.min(candidate_count - 1)];
        let color = effects.apply_bgr555(first, second, first_target, second_target);
        output.push(bgr555_to_rgba(color));
    }
    Ok(output)
}

/// Compõe o cenário aplicando WIN0/WIN1/OBJ window/outside a cada pixel.
///
/// As camadas indexadas, RGBA e OBJ permanecem na mesma pilha de prioridade.
/// Uma máscara que esconde uma camada remove-a antes da escolha do pixel
/// superior; portanto a camada logo abaixo passa a ser a visível.
///
/// Pixels com alpha zero nas camadas RGBA não participam da pilha.
pub fn compose_rgba_with_windows(
    width: u32,
    height: u32,
    scene: RgbaComposeScene<'_>,
    windows: &crate::windows::WindowSystem<'_>,
) -> Result<Vec<[u8; 4]>, ComposeError> {
    compose_windowed_scene(width, height, scene, windows, None)
}

/// Compõe o cenário com janelas e efeitos BGR555 habilitados por WININ/WINOUT.
///
/// O bit EFFECT da região ativa controla se o efeito é aplicado naquele
/// pixel. A fonte secundária do alpha blend é sempre a camada visível
/// diretamente abaixo da primeira, após a filtragem de janela.
pub fn compose_rgba_with_windows_and_effects(
    width: u32,
    height: u32,
    scene: RgbaComposeScene<'_>,
    windows: &crate::windows::WindowSystem<'_>,
    effects: crate::color_effects::ColorEffectConfig,
) -> Result<Vec<[u8; 4]>, ComposeError> {
    compose_windowed_scene(width, height, scene, windows, Some(effects))
}

fn compose_windowed_scene(
    width: u32,
    height: u32,
    scene: RgbaComposeScene<'_>,
    windows: &crate::windows::WindowSystem<'_>,
    effects: Option<crate::color_effects::ColorEffectConfig>,
) -> Result<Vec<[u8; 4]>, ComposeError> {
    use crate::color_effects::{
        TARGET_BACKDROP, TARGET_BG0, TARGET_BG1, TARGET_BG2, TARGET_BG3, TARGET_OBJ,
    };
    use crate::windows::{WINDOW_BG0, WINDOW_BG1, WINDOW_BG2, WINDOW_BG3};

    if scene.indexed_bgs.len() + scene.rgba_bgs.len() > 4 {
        return Err(ComposeError::TooManyBackgrounds);
    }
    let count = usize::try_from(width)
        .ok()
        .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
        .ok_or(ComposeError::LayerSizeMismatch)?;
    if windows.dimensions() != (width, height) {
        return Err(ComposeError::WindowDimensionsMismatch {
            expected: (width, height),
            actual: windows.dimensions(),
        });
    }
    if scene.indexed_bgs.iter().any(|bg| bg.pixels.len() != count)
        || scene.rgba_bgs.iter().any(|bg| bg.pixels.len() != count)
        || scene.objects.is_some_and(|layer| layer.len() != count)
    {
        return Err(ComposeError::LayerSizeMismatch);
    }
    if scene.palettes.background.len() < 256 || scene.palettes.objects.len() < 256 {
        return Err(ComposeError::PaletteTooSmall);
    }
    if scene.indexed_bgs.iter().any(|bg| bg.priority > 3)
        || scene.rgba_bgs.iter().any(|bg| bg.priority > 3)
        || scene
            .objects
            .is_some_and(|layer| layer.iter().any(|pixel| pixel.priority > 3))
    {
        return Err(ComposeError::BadPriority);
    }

    let mut bg_present = [false; 4];
    for present in bg_present.iter_mut().take(scene.indexed_bgs.len()) {
        *present = true;
    }
    for bg in scene.rgba_bgs {
        if bg.bg_index >= 4 {
            return Err(ComposeError::BadBackgroundIndex(bg.bg_index));
        }
        let index = usize::from(bg.bg_index);
        if bg_present[index] {
            return Err(ComposeError::DuplicateBackgroundIndex(bg.bg_index));
        }
        bg_present[index] = true;
    }

    let bg_targets = [TARGET_BG0, TARGET_BG1, TARGET_BG2, TARGET_BG3];
    let bg_window_bits = [WINDOW_BG0, WINDOW_BG1, WINDOW_BG2, WINDOW_BG3];
    let palette_slot =
        |pixel: IndexedPixel| usize::from(pixel.bank) * 16 + usize::from(pixel.index);
    let mut output = Vec::new();
    output
        .try_reserve_exact(count)
        .map_err(|_| ComposeError::AllocationFailed)?;

    for y in 0..height {
        for x in 0..width {
            let mask = windows.mask_at(x as i32, y as i32);
            let mut candidates = [ComposeCandidate {
                color_bgr555: 0,
                rgba: [0, 0, 0, 0],
                target: 0,
            }; 6];
            let mut candidate_count = 0;

            for priority in 0..4_u8 {
                if let Some(objects) = scene.objects
                    && mask.allows_obj()
                {
                    let sprite = objects[(y * width + x) as usize];
                    if sprite.pixel.is_opaque() && sprite.priority == priority {
                        let color = scene.palettes.objects[palette_slot(sprite.pixel)] & 0x7FFF;
                        candidates[candidate_count] = ComposeCandidate {
                            color_bgr555: color,
                            rgba: bgr555_to_rgba(color),
                            target: TARGET_OBJ,
                        };
                        candidate_count += 1;
                    }
                }

                for bg_index in 0..4 {
                    if mask.layers & bg_window_bits[bg_index] == 0 {
                        continue;
                    }
                    if bg_index < scene.indexed_bgs.len() {
                        let bg = scene.indexed_bgs[bg_index];
                        let pixel = bg.pixels[(y * width + x) as usize];
                        if bg.priority == priority && pixel.is_opaque() {
                            let color = scene.palettes.background[palette_slot(pixel)] & 0x7FFF;
                            candidates[candidate_count] = ComposeCandidate {
                                color_bgr555: color,
                                rgba: bgr555_to_rgba(color),
                                target: bg_targets[bg_index],
                            };
                            candidate_count += 1;
                        }
                        continue;
                    }

                    if let Some(bg) = scene
                        .rgba_bgs
                        .iter()
                        .find(|bg| usize::from(bg.bg_index) == bg_index)
                        && bg.priority == priority
                    {
                        let rgba = bg.pixels[(y * width + x) as usize];
                        if rgba[3] != 0 {
                            candidates[candidate_count] = ComposeCandidate {
                                color_bgr555: rgba_to_bgr555(rgba),
                                rgba,
                                target: bg_targets[bg_index],
                            };
                            candidate_count += 1;
                        }
                    }
                }
            }

            let backdrop = scene.palettes.background[0] & 0x7FFF;
            candidates[candidate_count] = ComposeCandidate {
                color_bgr555: backdrop,
                rgba: bgr555_to_rgba(backdrop),
                target: TARGET_BACKDROP,
            };
            candidate_count += 1;

            let first = candidates[0];
            if let Some(effect) = effects
                && mask.allows_color_effect()
            {
                let second = candidates[1.min(candidate_count - 1)];
                let color = effect.apply_bgr555(
                    first.color_bgr555,
                    second.color_bgr555,
                    first.target,
                    second.target,
                );
                output.push(bgr555_to_rgba(color));
            } else {
                output.push(first.rgba);
            }
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(index: u8) -> IndexedPixel {
        IndexedPixel { bank: 0, index }
    }

    fn palettes() -> (Vec<u16>, Vec<u16>) {
        let mut bg = vec![0u16; 256];
        let mut obj = vec![0u16; 256];
        bg[0] = 0x7C00; // fundo azul
        bg[1] = 0x001F; // vermelho
        bg[2] = 0x03E0; // verde
        obj[1] = 0x7FFF; // branco
        (bg, obj)
    }

    const RED: [u8; 4] = [255, 0, 0, 255];
    const GREEN: [u8; 4] = [0, 255, 0, 255];
    const WHITE: [u8; 4] = [255, 255, 255, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];

    #[test]
    fn win0_hides_upper_bg_and_reveals_the_layer_below() {
        use crate::windows::{RectWindow, WINDOW_ALL, WINDOW_BG1, WindowSystem};

        let (bg_palette, obj_palette) = palettes();
        let bg0 = [px(1)];
        let bg1 = [px(2)];
        let windows = WindowSystem::new(
            1,
            1,
            RectWindow::new(0, 1, 0, 1, WINDOW_BG1),
            RectWindow::disabled(),
            None,
            WINDOW_ALL,
        )
        .unwrap();
        let scene = RgbaComposeScene {
            indexed_bgs: &[
                BgInput {
                    pixels: &bg0,
                    priority: 0,
                },
                BgInput {
                    pixels: &bg1,
                    priority: 1,
                },
            ],
            rgba_bgs: &[],
            objects: None,
            palettes: ComposePalettes {
                background: &bg_palette,
                objects: &obj_palette,
            },
        };
        let output = compose_rgba_with_windows(1, 1, scene, &windows).unwrap();
        assert_eq!(output[0], GREEN);
    }

    #[test]
    fn window_effect_bit_gates_alpha_blending_for_that_pixel() {
        use crate::color_effects::{ColorEffectConfig, ColorEffectMode, TARGET_BG0, TARGET_BG1};
        use crate::windows::{RectWindow, WINDOW_ALL, WINDOW_BG0, WINDOW_BG1, WindowSystem};

        let (bg_palette, obj_palette) = palettes();
        let bg0 = [px(1)];
        let bg1 = [px(2)];
        let scene = RgbaComposeScene {
            indexed_bgs: &[
                BgInput {
                    pixels: &bg0,
                    priority: 0,
                },
                BgInput {
                    pixels: &bg1,
                    priority: 1,
                },
            ],
            rgba_bgs: &[],
            objects: None,
            palettes: ComposePalettes {
                background: &bg_palette,
                objects: &obj_palette,
            },
        };
        let effect = ColorEffectConfig::new(
            ColorEffectMode::AlphaBlend { eva: 8, evb: 8 },
            TARGET_BG0,
            TARGET_BG1,
        )
        .unwrap();
        let hidden_effects = WindowSystem::new(
            1,
            1,
            RectWindow::new(0, 1, 0, 1, WINDOW_BG0 | WINDOW_BG1),
            RectWindow::disabled(),
            None,
            WINDOW_ALL,
        )
        .unwrap();
        let allowed_effects = WindowSystem::new(
            1,
            1,
            RectWindow::new(
                0,
                1,
                0,
                1,
                WINDOW_BG0 | WINDOW_BG1 | crate::windows::WINDOW_EFFECT,
            ),
            RectWindow::disabled(),
            None,
            WINDOW_ALL,
        )
        .unwrap();

        let unblended =
            compose_rgba_with_windows_and_effects(1, 1, scene, &hidden_effects, effect).unwrap();
        let blended =
            compose_rgba_with_windows_and_effects(1, 1, scene, &allowed_effects, effect).unwrap();
        assert_eq!(unblended[0], RED);
        assert_eq!(blended[0], bgr555_to_rgba(0x01EF));
    }

    #[test]
    fn backdrop_when_nothing_is_opaque() {
        let (bg, obj) = palettes();
        let layer = [px(0)];
        let out = compose_rgba(
            1,
            1,
            &[BgInput {
                pixels: &layer,
                priority: 0,
            }],
            None,
            &bg,
            &obj,
        )
        .unwrap();
        assert_eq!(out[0], BLUE);
    }

    #[test]
    fn lower_priority_number_is_on_top_and_ties_go_to_lower_bg() {
        let (bg, obj) = palettes();
        let bg0 = [px(1)];
        let bg1 = [px(2)];
        let same = compose_rgba(
            1,
            1,
            &[
                BgInput {
                    pixels: &bg0,
                    priority: 2,
                },
                BgInput {
                    pixels: &bg1,
                    priority: 2,
                },
            ],
            None,
            &bg,
            &obj,
        )
        .unwrap();
        assert_eq!(same[0], RED); // empate: BG0
        let swapped = compose_rgba(
            1,
            1,
            &[
                BgInput {
                    pixels: &bg0,
                    priority: 3,
                },
                BgInput {
                    pixels: &bg1,
                    priority: 1,
                },
            ],
            None,
            &bg,
            &obj,
        )
        .unwrap();
        assert_eq!(swapped[0], GREEN); // BG1 tem prioridade menor
    }

    #[test]
    fn sprite_wins_ties_against_bg_but_not_lower_priority_bg() {
        let (bg, obj) = palettes();
        let bg0 = [px(1)];
        let sprite = [ObjPixel {
            pixel: px(1),
            priority: 1,
        }];
        let tie = compose_rgba(
            1,
            1,
            &[BgInput {
                pixels: &bg0,
                priority: 1,
            }],
            Some(&sprite),
            &bg,
            &obj,
        )
        .unwrap();
        assert_eq!(tie[0], WHITE);
        let behind = compose_rgba(
            1,
            1,
            &[BgInput {
                pixels: &bg0,
                priority: 0,
            }],
            Some(&sprite),
            &bg,
            &obj,
        )
        .unwrap();
        assert_eq!(behind[0], RED);
    }

    #[test]
    fn transparent_sprite_pixel_shows_what_is_behind() {
        let (bg, obj) = palettes();
        let bg0 = [px(2)];
        let sprite = [ObjPixel {
            pixel: px(0),
            priority: 0,
        }];
        let out = compose_rgba(
            1,
            1,
            &[BgInput {
                pixels: &bg0,
                priority: 3,
            }],
            Some(&sprite),
            &bg,
            &obj,
        )
        .unwrap();
        assert_eq!(out[0], GREEN);
    }

    #[test]
    fn banked_4bpp_colors_use_bank_times_16() {
        let (mut bg, obj) = palettes();
        bg[2 * 16 + 3] = 0x001F;
        let layer = [IndexedPixel { bank: 2, index: 3 }];
        let out = compose_rgba(
            1,
            1,
            &[BgInput {
                pixels: &layer,
                priority: 0,
            }],
            None,
            &bg,
            &obj,
        )
        .unwrap();
        assert_eq!(out[0], RED);
    }

    #[test]
    fn rgba_bitmap_layers_compete_with_indexed_bgs_and_keep_transparency() {
        let (bg_palette, obj_palette) = palettes();
        let base = [px(1), px(1), px(1)];
        let rgba = [[0, 0, 0, 0], [0, 255, 0, 255], [0, 255, 0, 255]];
        let output = compose_rgba_with_rasters(
            3,
            1,
            &[BgInput {
                pixels: &base,
                priority: 2,
            }],
            &[RgbaBgInput {
                pixels: &rgba,
                priority: 0,
                bg_index: 1,
            }],
            None,
            &bg_palette,
            &obj_palette,
        )
        .unwrap();
        assert_eq!(output[0], RED); // alpha zero revela o BG indexado
        assert_eq!(output[1], [0, 255, 0, 255]); // BG RGBA de prioridade 0 vence
        assert_eq!(output[2], [0, 255, 0, 255]);
    }

    #[test]
    fn obj_wins_rgba_bg_ties_and_lower_bg_number_wins_bg_ties() {
        let (bg_palette, obj_palette) = palettes();
        let indexed = [px(1)];
        let rgba = [[0, 255, 0, 255]];
        let tied_bgs = compose_rgba_with_rasters(
            1,
            1,
            &[BgInput {
                pixels: &indexed,
                priority: 1,
            }],
            &[RgbaBgInput {
                pixels: &rgba,
                priority: 1,
                bg_index: 2,
            }],
            None,
            &bg_palette,
            &obj_palette,
        )
        .unwrap();
        assert_eq!(tied_bgs[0], RED);

        let sprite = [ObjPixel {
            pixel: px(1),
            priority: 1,
        }];
        let tied_obj = compose_rgba_with_rasters(
            1,
            1,
            &[BgInput {
                pixels: &indexed,
                priority: 1,
            }],
            &[RgbaBgInput {
                pixels: &rgba,
                priority: 1,
                bg_index: 2,
            }],
            Some(&sprite),
            &bg_palette,
            &obj_palette,
        )
        .unwrap();
        assert_eq!(tied_obj[0], WHITE);
    }

    #[test]
    fn alpha_blend_uses_direct_color_rgba_bg_as_second_source() {
        use crate::color_effects::{ColorEffectConfig, ColorEffectMode, TARGET_BG0, TARGET_BG2};

        let (bg_palette, obj_palette) = palettes();
        let indexed = [px(1)];
        let direct_color = [bgr555_to_rgba(0x03E0)];
        let effect = ColorEffectConfig::new(
            ColorEffectMode::AlphaBlend { eva: 8, evb: 8 },
            TARGET_BG0,
            TARGET_BG2,
        )
        .unwrap();

        let output = compose_rgba_with_rasters_and_effects(
            1,
            1,
            &[BgInput {
                pixels: &indexed,
                priority: 0,
            }],
            &[RgbaBgInput {
                pixels: &direct_color,
                priority: 1,
                bg_index: 2,
            }],
            None,
            ComposePalettes {
                background: &bg_palette,
                objects: &obj_palette,
            },
            effect,
        )
        .unwrap();
        assert_eq!(output[0], bgr555_to_rgba(0x01EF));
    }

    #[test]
    fn brighten_and_darken_apply_to_rgba_direct_color_targets() {
        use crate::color_effects::{ColorEffectConfig, ColorEffectMode, TARGET_BG1};

        let (bg_palette, obj_palette) = palettes();
        let direct_color = [bgr555_to_rgba(0x001F)];
        let layer = [RgbaBgInput {
            pixels: &direct_color,
            priority: 0,
            bg_index: 1,
        }];

        let brighten = compose_rgba_with_rasters_and_effects(
            1,
            1,
            &[],
            &layer,
            None,
            ComposePalettes {
                background: &bg_palette,
                objects: &obj_palette,
            },
            ColorEffectConfig::new(ColorEffectMode::Brighten { evy: 16 }, TARGET_BG1, 0).unwrap(),
        )
        .unwrap();
        assert_eq!(brighten[0], bgr555_to_rgba(0x7FFF));

        let darken = compose_rgba_with_rasters_and_effects(
            1,
            1,
            &[],
            &layer,
            None,
            ComposePalettes {
                background: &bg_palette,
                objects: &obj_palette,
            },
            ColorEffectConfig::new(ColorEffectMode::Darken { evy: 16 }, TARGET_BG1, 0).unwrap(),
        )
        .unwrap();
        assert_eq!(darken[0], bgr555_to_rgba(0));
    }

    #[test]
    fn rgba_compositor_rejects_duplicate_indices_bad_priorities_and_sizes() {
        let (bg_palette, obj_palette) = palettes();
        let indexed = [px(1)];
        let rgba = [[0, 255, 0, 255]];
        let duplicate = compose_rgba_with_rasters(
            1,
            1,
            &[BgInput {
                pixels: &indexed,
                priority: 1,
            }],
            &[RgbaBgInput {
                pixels: &rgba,
                priority: 1,
                bg_index: 0,
            }],
            None,
            &bg_palette,
            &obj_palette,
        );
        assert_eq!(duplicate, Err(ComposeError::DuplicateBackgroundIndex(0)));

        let invalid = compose_rgba_with_rasters(
            1,
            1,
            &[],
            &[RgbaBgInput {
                pixels: &rgba,
                priority: 0,
                bg_index: 4,
            }],
            None,
            &bg_palette,
            &obj_palette,
        );
        assert_eq!(invalid, Err(ComposeError::BadBackgroundIndex(4)));

        let bad_priority = compose_rgba_with_rasters(
            1,
            1,
            &[],
            &[RgbaBgInput {
                pixels: &rgba,
                priority: 4,
                bg_index: 0,
            }],
            None,
            &bg_palette,
            &obj_palette,
        );
        assert_eq!(bad_priority, Err(ComposeError::BadPriority));

        let wrong_size = compose_rgba_with_rasters(
            1,
            1,
            &[],
            &[RgbaBgInput {
                pixels: &[],
                priority: 0,
                bg_index: 0,
            }],
            None,
            &bg_palette,
            &obj_palette,
        );
        assert_eq!(wrong_size, Err(ComposeError::LayerSizeMismatch));
    }

    #[test]
    fn validates_sizes_palettes_and_priorities() {
        let (bg, obj) = palettes();
        let layer = [px(1), px(1)];
        assert_eq!(
            compose_rgba(
                1,
                1,
                &[BgInput {
                    pixels: &layer,
                    priority: 0
                }],
                None,
                &bg,
                &obj
            ),
            Err(ComposeError::LayerSizeMismatch)
        );
        let one = [px(1)];
        assert_eq!(
            compose_rgba(
                1,
                1,
                &[BgInput {
                    pixels: &one,
                    priority: 0
                }],
                None,
                &bg[..16],
                &obj
            ),
            Err(ComposeError::PaletteTooSmall)
        );
        assert_eq!(
            compose_rgba(
                1,
                1,
                &[BgInput {
                    pixels: &one,
                    priority: 4
                }],
                None,
                &bg,
                &obj
            ),
            Err(ComposeError::BadPriority)
        );
    }
}

/// Compõe RGBA8 aplicando os efeitos de cor BGR555 às duas camadas visíveis.
///
/// O segundo alvo é a próxima camada opaca disponível; o backdrop é sempre
/// considerado por último. Esta API preserva a função compose_rgba existente.
pub fn compose_rgba_with_effects(
    width: u32,
    height: u32,
    bgs: &[BgInput<'_>],
    objs: Option<&[ObjPixel]>,
    bg_palette: &[u16],
    obj_palette: &[u16],
    effects: crate::color_effects::ColorEffectConfig,
) -> Result<Vec<[u8; 4]>, ComposeError> {
    use crate::color_effects::{
        TARGET_BACKDROP, TARGET_BG0, TARGET_BG1, TARGET_BG2, TARGET_BG3, TARGET_OBJ,
    };

    if bgs.len() > 4 {
        return Err(ComposeError::TooManyBackgrounds);
    }
    let count = (width as usize)
        .checked_mul(height as usize)
        .ok_or(ComposeError::LayerSizeMismatch)?;
    if bgs.iter().any(|bg| bg.pixels.len() != count)
        || objs.is_some_and(|layer| layer.len() != count)
    {
        return Err(ComposeError::LayerSizeMismatch);
    }
    if bg_palette.len() < 256 || obj_palette.len() < 256 {
        return Err(ComposeError::PaletteTooSmall);
    }
    if bgs.iter().any(|bg| bg.priority > 3)
        || objs.is_some_and(|layer| layer.iter().any(|pixel| pixel.priority > 3))
    {
        return Err(ComposeError::BadPriority);
    }

    let bg_targets = [TARGET_BG0, TARGET_BG1, TARGET_BG2, TARGET_BG3];
    let palette_slot =
        |pixel: IndexedPixel| usize::from(pixel.bank) * 16 + usize::from(pixel.index);
    let mut output = Vec::with_capacity(count);
    for position in 0..count {
        let mut candidates = [(0_u16, 0_u8); 6];
        let mut candidate_count = 0;

        for priority in 0..4_u8 {
            if let Some(layer) = objs {
                let sprite = layer[position];
                if sprite.pixel.is_opaque() && sprite.priority == priority {
                    candidates[candidate_count] =
                        (obj_palette[palette_slot(sprite.pixel)], TARGET_OBJ);
                    candidate_count += 1;
                }
            }
            for (bg_index, bg) in bgs.iter().enumerate() {
                let pixel = bg.pixels[position];
                if bg.priority == priority && pixel.is_opaque() {
                    candidates[candidate_count] =
                        (bg_palette[palette_slot(pixel)], bg_targets[bg_index]);
                    candidate_count += 1;
                }
            }
        }

        candidates[candidate_count] = (bg_palette[0], TARGET_BACKDROP);
        candidate_count += 1;
        let (first_color, first_target) = candidates[0];
        let (second_color, second_target) = candidates[1.min(candidate_count - 1)];
        let color = effects.apply_bgr555(first_color, second_color, first_target, second_target);
        output.push(bgr555_to_rgba(color));
    }
    Ok(output)
}

#[cfg(test)]
mod color_effect_composition_tests {
    use super::*;
    use crate::color_effects::{ColorEffectConfig, ColorEffectMode, TARGET_BG0, TARGET_BG1};

    #[test]
    fn alpha_blend_uses_the_next_visible_background_layer() {
        let mut bg_palette = vec![0_u16; 256];
        let obj_palette = vec![0_u16; 256];
        bg_palette[0] = 0x7C00;
        bg_palette[1] = 0x001F;
        bg_palette[2] = 0x03E0;
        let bg0 = [IndexedPixel { bank: 0, index: 1 }];
        let bg1 = [IndexedPixel { bank: 0, index: 2 }];
        let effect = ColorEffectConfig::new(
            ColorEffectMode::AlphaBlend { eva: 8, evb: 8 },
            TARGET_BG0,
            TARGET_BG1,
        )
        .unwrap();

        let output = compose_rgba_with_effects(
            1,
            1,
            &[
                BgInput {
                    pixels: &bg0,
                    priority: 0,
                },
                BgInput {
                    pixels: &bg1,
                    priority: 1,
                },
            ],
            None,
            &bg_palette,
            &obj_palette,
            effect,
        )
        .unwrap();

        assert_eq!(output[0], bgr555_to_rgba(0x01EF));
    }

    #[test]
    fn brighten_effect_changes_only_selected_target_layers() {
        let bg_palette = [0x001F_u16; 256];
        let obj_palette = [0_u16; 256];
        let layer = [IndexedPixel { bank: 0, index: 1 }];
        let effect =
            ColorEffectConfig::new(ColorEffectMode::Brighten { evy: 16 }, TARGET_BG1, 0).unwrap();

        let not_selected = compose_rgba_with_effects(
            1,
            1,
            &[BgInput {
                pixels: &layer,
                priority: 0,
            }],
            None,
            &bg_palette,
            &obj_palette,
            effect,
        )
        .unwrap();
        assert_eq!(not_selected[0], bgr555_to_rgba(0x001F));

        let selected = compose_rgba_with_effects(
            1,
            1,
            &[BgInput {
                pixels: &layer,
                priority: 0,
            }],
            None,
            &bg_palette,
            &obj_palette,
            ColorEffectConfig::new(ColorEffectMode::Brighten { evy: 16 }, TARGET_BG0, 0).unwrap(),
        )
        .unwrap();
        assert_eq!(selected[0], bgr555_to_rgba(0x7FFF));
    }
}
