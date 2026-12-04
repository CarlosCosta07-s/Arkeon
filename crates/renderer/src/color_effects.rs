//! Efeitos de cor BGR555 para o compositor 2D do Arkeon.
//!
//! Os coeficientes são os valores inteiros do hardware no intervalo 0..=16.
//! As máscaras identificam BG0..BG3, OBJ e backdrop. A seleção das camadas
//! visíveis fica no compositor; este módulo aplica somente a operação de cor.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

pub const TARGET_BG0: u8 = 1 << 0;
pub const TARGET_BG1: u8 = 1 << 1;
pub const TARGET_BG2: u8 = 1 << 2;
pub const TARGET_BG3: u8 = 1 << 3;
pub const TARGET_OBJ: u8 = 1 << 4;
pub const TARGET_BACKDROP: u8 = 1 << 5;

/// Erros ao construir uma configuração de efeito.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorEffectError {
    CoefficientOutOfRange { name: &'static str, value: u8 },
}

impl Display for ColorEffectError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::CoefficientOutOfRange { name, value } => {
                write!(formatter, "coeficiente {name}={value} fora de 0..=16")
            }
        }
    }
}

impl Error for ColorEffectError {}

/// Operação de cor suportada por este estágio do compositor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorEffectMode {
    None,
    AlphaBlend { eva: u8, evb: u8 },
    Brighten { evy: u8 },
    Darken { evy: u8 },
}

/// Configuração imutável de operação e máscaras de alvo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorEffectConfig {
    mode: ColorEffectMode,
    first_targets: u8,
    second_targets: u8,
}

impl ColorEffectConfig {
    /// Cria configuração validada. Bits desconhecidos nas máscaras são ignorados.
    pub fn new(
        mode: ColorEffectMode,
        first_targets: u8,
        second_targets: u8,
    ) -> Result<Self, ColorEffectError> {
        let coefficients: [(&str, u8); 2] = match mode {
            ColorEffectMode::None => [("", 0), ("", 0)],
            ColorEffectMode::AlphaBlend { eva, evb } => [("EVA", eva), ("EVB", evb)],
            ColorEffectMode::Brighten { evy } | ColorEffectMode::Darken { evy } => {
                [("EVY", evy), ("", 0)]
            }
        };
        for (name, value) in coefficients {
            if !name.is_empty() && value > 16 {
                return Err(ColorEffectError::CoefficientOutOfRange { name, value });
            }
        }
        Ok(Self {
            mode,
            first_targets,
            second_targets,
        })
    }

    #[must_use]
    pub const fn none() -> Self {
        Self {
            mode: ColorEffectMode::None,
            first_targets: 0,
            second_targets: 0,
        }
    }

    #[must_use]
    pub const fn mode(self) -> ColorEffectMode {
        self.mode
    }

    #[must_use]
    pub const fn first_targets(self) -> u8 {
        self.first_targets
    }

    #[must_use]
    pub const fn second_targets(self) -> u8 {
        self.second_targets
    }

    /// Aplica a operação às cores BGR555 selecionadas pelo compositor.
    #[must_use]
    pub const fn apply_bgr555(
        self,
        first: u16,
        second: u16,
        first_target: u8,
        second_target: u8,
    ) -> u16 {
        if self.first_targets & first_target == 0 {
            return first & 0x7FFF;
        }
        match self.mode {
            ColorEffectMode::None => first & 0x7FFF,
            ColorEffectMode::AlphaBlend { eva, evb } => {
                if self.second_targets & second_target == 0 {
                    first & 0x7FFF
                } else {
                    blend_bgr555(first, second, eva, evb)
                }
            }
            ColorEffectMode::Brighten { evy } => brighten_bgr555(first, evy),
            ColorEffectMode::Darken { evy } => darken_bgr555(first, evy),
        }
    }
}

/// Mistura duas cores BGR555 usando coeficientes de 4 bits.
#[must_use]
pub const fn blend_bgr555(first: u16, second: u16, eva: u8, evb: u8) -> u16 {
    let r = blend_channel(first & 0x1F, second & 0x1F, eva, evb);
    let g = blend_channel((first >> 5) & 0x1F, (second >> 5) & 0x1F, eva, evb);
    let b = blend_channel((first >> 10) & 0x1F, (second >> 10) & 0x1F, eva, evb);
    r | (g << 5) | (b << 10)
}

const fn blend_channel(first: u16, second: u16, eva: u8, evb: u8) -> u16 {
    let value = (first * eva as u16 + second * evb as u16) >> 4;
    if value > 31 { 31 } else { value }
}

/// Aproxima os canais da cor branca segundo EVY.
#[must_use]
pub const fn brighten_bgr555(color: u16, evy: u8) -> u16 {
    let r = brighten_channel(color & 0x1F, evy);
    let g = brighten_channel((color >> 5) & 0x1F, evy);
    let b = brighten_channel((color >> 10) & 0x1F, evy);
    r | (g << 5) | (b << 10)
}

const fn brighten_channel(channel: u16, evy: u8) -> u16 {
    channel + (((31 - channel) * evy as u16) >> 4)
}

/// Aproxima os canais da cor preta segundo EVY.
#[must_use]
pub const fn darken_bgr555(color: u16, evy: u8) -> u16 {
    let r = darken_channel(color & 0x1F, evy);
    let g = darken_channel((color >> 5) & 0x1F, evy);
    let b = darken_channel((color >> 10) & 0x1F, evy);
    r | (g << 5) | (b << 10)
}

const fn darken_channel(channel: u16, evy: u8) -> u16 {
    channel - ((channel * evy as u16) >> 4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blend_combines_channels_and_saturates() {
        assert_eq!(blend_bgr555(0x001F, 0x03E0, 8, 8), 0x01EF);
        assert_eq!(blend_bgr555(0x7FFF, 0x7FFF, 16, 16), 0x7FFF);
        assert_eq!(blend_bgr555(0x001F, 0x03E0, 16, 0), 0x001F);
    }

    #[test]
    fn brightness_endpoints_are_exact() {
        assert_eq!(brighten_bgr555(0x1234, 0), 0x1234);
        assert_eq!(darken_bgr555(0x1234, 0), 0x1234);
        assert_eq!(brighten_bgr555(0, 16), 0x7FFF);
        assert_eq!(darken_bgr555(0x7FFF, 16), 0);
    }

    #[test]
    fn target_masks_gate_effect_application() {
        let effect =
            ColorEffectConfig::new(ColorEffectMode::Brighten { evy: 16 }, TARGET_BG0, 0).unwrap();
        assert_eq!(
            effect.apply_bgr555(0x001F, 0, TARGET_BG0, TARGET_BACKDROP),
            0x7FFF
        );
        assert_eq!(
            effect.apply_bgr555(0x001F, 0, TARGET_BG1, TARGET_BACKDROP),
            0x001F
        );
    }

    #[test]
    fn rejects_coefficients_above_sixteen() {
        assert_eq!(
            ColorEffectConfig::new(ColorEffectMode::AlphaBlend { eva: 17, evb: 0 }, 1, 2),
            Err(ColorEffectError::CoefficientOutOfRange {
                name: "EVA",
                value: 17
            })
        );
    }
}
