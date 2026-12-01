//! Conversão de paletas BGR555 do DS para RGBA8.

/// Converte uma cor BGR555 (bit 15 ignorado) em RGBA8 opaco.
///
/// Cada canal de 5 bits é expandido replicando os bits altos, de modo que 0
/// vira 0 e 31 vira 255.
#[must_use]
pub const fn bgr555_to_rgba(color: u16) -> [u8; 4] {
    let r = (color & 0x1F) as u8;
    let g = ((color >> 5) & 0x1F) as u8;
    let b = ((color >> 10) & 0x1F) as u8;
    [
        (r << 3) | (r >> 2),
        (g << 3) | (g >> 2),
        (b << 3) | (b >> 2),
        255,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_extremes_and_order() {
        assert_eq!(bgr555_to_rgba(0x0000), [0, 0, 0, 255]);
        assert_eq!(bgr555_to_rgba(0x7FFF), [255, 255, 255, 255]);
        assert_eq!(bgr555_to_rgba(0x001F), [255, 0, 0, 255]);
        assert_eq!(bgr555_to_rgba(0x03E0), [0, 255, 0, 255]);
        assert_eq!(bgr555_to_rgba(0x7C00), [0, 0, 255, 255]);
    }

    #[test]
    fn bit_15_is_ignored() {
        assert_eq!(bgr555_to_rgba(0x8000), bgr555_to_rgba(0x0000));
        assert_eq!(bgr555_to_rgba(0xFFFF), bgr555_to_rgba(0x7FFF));
    }

    #[test]
    fn mid_values_replicate_high_bits() {
        // 16 = 0b10000 -> 0b10000100 = 132
        assert_eq!(bgr555_to_rgba(16)[0], 132);
        assert_eq!(bgr555_to_rgba(1)[0], 8);
    }
}
