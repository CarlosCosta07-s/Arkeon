//! Decodificação dos sete formatos de textura da Geometry Engine do DS.
//!
//! O decodificador recebe bytes já resolvidos dos slots Texture e TexturePalette.
//! Não acessa VRAM, arquivos do cartucho ou plataforma; a resolução de endereços
//! e o cache pertencem ao host GX. A saída é RGBA8 para o rasterizador.
//!
//! O formato comprimido 4x4 espera os blocos de índices (4 bytes por bloco)
//! seguidos pela tabela de índices de paleta (2 bytes por bloco), conforme a
//! organização produzida pelo adaptador de VRAM.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::palette::bgr555_to_rgba;

/// Limite defensivo de texels em uma textura decodificada.
pub const G3D_TEXTURE_MAX_TEXELS: usize = 1 << 22;

/// Formato selecionado pelos bits 26–28 de TEXIMAGE_PARAM.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum GxTextureFormat {
    /// Textura desabilitada; não possui dados.
    None = 0,
    /// Um byte: alpha de 3 bits e índice de paleta de 5 bits.
    A3I5 = 1,
    /// Quatro índices de 2 bits por byte.
    Palette4 = 2,
    /// Dois índices de 4 bits por byte.
    Palette16 = 3,
    /// Um índice de 8 bits por byte.
    Palette256 = 4,
    /// Índices de 2 bits em blocos 4×4, com paleta por bloco.
    Compressed4x4 = 5,
    /// Um byte: alpha de 5 bits e índice de paleta de 3 bits.
    A5I3 = 6,
    /// Cor BGR555 direta com alpha no bit 15.
    Direct = 7,
}

impl GxTextureFormat {
    /// Decodifica o campo de formato de TEXIMAGE_PARAM.
    #[must_use]
    pub const fn from_raw(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::None),
            1 => Some(Self::A3I5),
            2 => Some(Self::Palette4),
            3 => Some(Self::Palette16),
            4 => Some(Self::Palette256),
            5 => Some(Self::Compressed4x4),
            6 => Some(Self::A5I3),
            7 => Some(Self::Direct),
            _ => None,
        }
    }

    /// Quantidade mínima de bytes de texel para largura e altura informadas.
    ///
    /// O retorno é `None` para dimensões inválidas, overflow ou formato sem
    /// dados (None).
    #[must_use]
    pub fn data_size(self, width: u32, height: u32) -> Option<usize> {
        let pixels = usize::try_from(width)
            .ok()?
            .checked_mul(usize::try_from(height).ok()?)?;
        if width == 0 || height == 0 {
            return None;
        }
        match self {
            Self::None => None,
            Self::A3I5 | Self::Palette256 | Self::A5I3 => Some(pixels),
            Self::Palette4 => pixels.checked_add(3).map(|value| value / 4),
            Self::Palette16 => pixels.checked_add(1).map(|value| value / 2),
            Self::Direct => pixels.checked_mul(2),
            Self::Compressed4x4 => {
                if !width.is_multiple_of(4) || !height.is_multiple_of(4) {
                    return None;
                }
                let blocks = usize::try_from(width / 4)
                    .ok()?
                    .checked_mul(usize::try_from(height / 4).ok()?)?;
                blocks.checked_mul(6)
            }
        }
    }

    /// Quantidade de bytes de paleta necessária para o formato.
    ///
    /// Para formatos indexados, a paleta é fornecida já iniciada no endereço
    /// calculado pelo PLTT_BASE. O modo 4x4 comprimido usa offsets próprios
    /// contidos nos words de índice e, portanto, recebe a janela de paleta toda.
    #[must_use]
    pub const fn minimum_palette_bytes(self) -> usize {
        match self {
            Self::None | Self::Direct => 0,
            Self::A3I5 => 32 * 2,
            Self::Palette4 => 4 * 2,
            Self::Palette16 => 16 * 2,
            Self::Palette256 => 256 * 2,
            Self::Compressed4x4 => 0x10004,
            Self::A5I3 => 8 * 2,
        }
    }
}

/// Erros de formato, limites ou alocação durante a decodificação 3D.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum G3dTextureError {
    /// Formato zero não produz imagem decodificada.
    TextureDisabled,
    /// Dimensão zero ou inválida para o formato.
    InvalidDimensions,
    /// A área solicitada excede o limite de segurança.
    TooManyTexels,
    /// O tamanho calculado excedeu o domínio de usize.
    SizeOverflow,
    /// O buffer de texels é menor que o exigido pelo formato.
    TexelDataTooShort {
        /// Bytes exigidos.
        required: usize,
        /// Bytes recebidos.
        actual: usize,
    },
    /// O buffer de paleta não contém uma entrada solicitada.
    PaletteDataTooShort {
        /// Índice de cor solicitado.
        index: usize,
        /// Bytes disponíveis.
        available: usize,
    },
    /// O formato numérico não pertence a 0..=7.
    InvalidFormat(u8),
    /// Não foi possível reservar o framebuffer RGBA.
    AllocationFailed,
}

impl Display for G3dTextureError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::TextureDisabled => formatter.write_str("textura GX desabilitada"),
            Self::InvalidDimensions => {
                formatter.write_str("dimensões de textura 3D inválidas para o formato")
            }
            Self::TooManyTexels => {
                formatter.write_str("textura 3D excede o limite de texels suportado")
            }
            Self::SizeOverflow => {
                formatter.write_str("tamanho de textura 3D excedeu o domínio numérico")
            }
            Self::TexelDataTooShort { required, actual } => write!(
                formatter,
                "dados de texel 3D insuficientes: necessários {required}, recebidos {actual}"
            ),
            Self::PaletteDataTooShort { index, available } => write!(
                formatter,
                "entrada de paleta 3D {index} fora dos {available} bytes disponíveis"
            ),
            Self::InvalidFormat(format) => {
                write!(formatter, "formato de textura GX inválido: {format}")
            }
            Self::AllocationFailed => {
                formatter.write_str("não foi possível reservar a imagem RGBA da textura 3D")
            }
        }
    }
}

impl Error for G3dTextureError {}

/// Textura decodificada RGBA8, com armazenamento row-major.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct G3dTexture {
    width: u32,
    height: u32,
    format: GxTextureFormat,
    pixels: Vec<[u8; 4]>,
}

impl G3dTexture {
    /// Decodifica uma imagem DS para RGBA8.
    ///
    /// `texels` deve conter os dados do formato selecionado. Para o formato
    /// 4x4 comprimido, os primeiros quatro bytes de cada bloco armazenam os
    /// dezesseis índices de 2 bits; a tabela de words de índice vem depois de
    /// todos esses blocos. `palette` é a janela já iniciada no PLTT_BASE
    /// calculado pelo chamador, exceto no formato comprimido, que usa os
    /// offsets por bloco gravados nos próprios words.
    ///
    /// # Errors
    ///
    /// Retorna erro para dimensões, tamanhos, paletas ou alocação inválidos.
    pub fn decode(
        format: GxTextureFormat,
        width: u32,
        height: u32,
        texels: &[u8],
        palette: &[u8],
        color0_transparent: bool,
    ) -> Result<Self, G3dTextureError> {
        if format == GxTextureFormat::None {
            return Err(G3dTextureError::TextureDisabled);
        }
        let count = usize::try_from(width)
            .ok()
            .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
            .ok_or(G3dTextureError::SizeOverflow)?;
        if width == 0 || height == 0 || width > i32::MAX as u32 || height > i32::MAX as u32 {
            return Err(G3dTextureError::InvalidDimensions);
        }
        if count > G3D_TEXTURE_MAX_TEXELS {
            return Err(G3dTextureError::TooManyTexels);
        }
        let required = format
            .data_size(width, height)
            .ok_or(G3dTextureError::InvalidDimensions)?;
        if texels.len() < required {
            return Err(G3dTextureError::TexelDataTooShort {
                required,
                actual: texels.len(),
            });
        }

        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(count)
            .map_err(|_| G3dTextureError::AllocationFailed)?;
        pixels.resize(count, [0, 0, 0, 0]);

        match format {
            GxTextureFormat::None => return Err(G3dTextureError::TextureDisabled),
            GxTextureFormat::A3I5 => {
                for (index, byte) in texels[..count].iter().copied().enumerate() {
                    let color_index = usize::from(byte & 0x1F);
                    let alpha = u32::from(byte >> 5) * 255 / 7;
                    let mut color = palette_color(palette, color_index)?;
                    color[3] = alpha as u8;
                    pixels[index] = color;
                }
            }
            GxTextureFormat::Palette4 => {
                for (index, pixel) in pixels.iter_mut().enumerate() {
                    let packed = texels[index / 4];
                    let color_index = usize::from((packed >> ((index % 4) * 2)) & 0x03);
                    *pixel = palette_color_with_zero(palette, color_index, color0_transparent)?;
                }
            }
            GxTextureFormat::Palette16 => {
                for (index, pixel) in pixels.iter_mut().enumerate() {
                    let packed = texels[index / 2];
                    let color_index = usize::from((packed >> ((index % 2) * 4)) & 0x0F);
                    *pixel = palette_color_with_zero(palette, color_index, color0_transparent)?;
                }
            }
            GxTextureFormat::Palette256 => {
                for (index, color_index) in texels[..count].iter().copied().enumerate() {
                    pixels[index] = palette_color_with_zero(
                        palette,
                        usize::from(color_index),
                        color0_transparent,
                    )?;
                }
            }
            GxTextureFormat::Compressed4x4 => {
                decode_compressed_4x4(width, height, texels, palette, &mut pixels)?;
            }
            GxTextureFormat::A5I3 => {
                for (index, byte) in texels[..count].iter().copied().enumerate() {
                    let color_index = usize::from(byte & 0x07);
                    let alpha = u32::from(byte >> 3) * 255 / 31;
                    let mut color = palette_color(palette, color_index)?;
                    color[3] = alpha as u8;
                    pixels[index] = color;
                }
            }
            GxTextureFormat::Direct => {
                for (index, pair) in texels[..count * 2].chunks_exact(2).enumerate() {
                    let value = u16::from_le_bytes([pair[0], pair[1]]);
                    let mut color = bgr555_to_rgba(value & 0x7FFF);
                    color[3] = if value & 0x8000 != 0 { 255 } else { 0 };
                    pixels[index] = color;
                }
            }
        }

        Ok(Self {
            width,
            height,
            format,
            pixels,
        })
    }

    /// Largura em pixels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Altura em pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Formato DS original.
    #[must_use]
    pub const fn format(&self) -> GxTextureFormat {
        self.format
    }

    /// Pixels RGBA8 em ordem de linha.
    #[must_use]
    pub fn pixels(&self) -> &[[u8; 4]] {
        &self.pixels
    }

    /// Amostra uma coordenada inteira aplicando repeat e flip do eixo S/T.
    ///
    /// Coordenadas negativas são tratadas com o mesmo wrap binário do DS.
    #[must_use]
    pub fn sample(
        &self,
        s: i32,
        t: i32,
        repeat_s: bool,
        repeat_t: bool,
        flip_s: bool,
        flip_t: bool,
    ) -> [u8; 4] {
        let x = wrap_coordinate(s, self.width, repeat_s, flip_s);
        let y = wrap_coordinate(t, self.height, repeat_t, flip_t);
        self.pixels[y as usize * self.width as usize + x as usize]
    }
}

fn palette_color(palette: &[u8], index: usize) -> Result<[u8; 4], G3dTextureError> {
    let offset = index.checked_mul(2).ok_or(G3dTextureError::SizeOverflow)?;
    let end = offset.checked_add(2).ok_or(G3dTextureError::SizeOverflow)?;
    let pair = palette
        .get(offset..end)
        .ok_or(G3dTextureError::PaletteDataTooShort {
            index,
            available: palette.len(),
        })?;
    Ok(bgr555_to_rgba(u16::from_le_bytes([pair[0], pair[1]])))
}

fn palette_color_with_zero(
    palette: &[u8],
    index: usize,
    color0_transparent: bool,
) -> Result<[u8; 4], G3dTextureError> {
    let mut color = palette_color(palette, index)?;
    if color0_transparent && index == 0 {
        color[3] = 0;
    }
    Ok(color)
}

fn decode_compressed_4x4(
    width: u32,
    height: u32,
    texels: &[u8],
    palette: &[u8],
    pixels: &mut [[u8; 4]],
) -> Result<(), G3dTextureError> {
    let blocks_wide = usize::try_from(width / 4).map_err(|_| G3dTextureError::SizeOverflow)?;
    let blocks_high = usize::try_from(height / 4).map_err(|_| G3dTextureError::SizeOverflow)?;
    let block_count = blocks_wide
        .checked_mul(blocks_high)
        .ok_or(G3dTextureError::SizeOverflow)?;
    let index_table_offset = block_count
        .checked_mul(4)
        .ok_or(G3dTextureError::SizeOverflow)?;
    let index_table = &texels[index_table_offset..index_table_offset + block_count * 2];

    for block_y in 0..blocks_high {
        for block_x in 0..blocks_wide {
            let block = block_y * blocks_wide + block_x;
            let selector_offset = block * 4;
            let selectors = u32::from_le_bytes([
                texels[selector_offset],
                texels[selector_offset + 1],
                texels[selector_offset + 2],
                texels[selector_offset + 3],
            ]);
            let word_offset = block * 2;
            let info = u16::from_le_bytes([index_table[word_offset], index_table[word_offset + 1]]);
            let palette_base = usize::from(info & 0x3FFF);
            let palette_index = palette_base
                .checked_mul(2)
                .ok_or(G3dTextureError::SizeOverflow)?;
            let mode = info >> 14;
            let mut colors = [[0_u8; 4]; 4];
            colors[0] = palette_color_at_byte_offset(palette, palette_index)?;
            colors[1] = palette_color_at_byte_offset(palette, palette_index + 2)?;

            match mode {
                0 => {
                    colors[2] = weighted_blend(colors[0], colors[1], 5, 3);
                    colors[3] = weighted_blend(colors[0], colors[1], 3, 5);
                }
                1 => {
                    colors[2] = weighted_blend(colors[0], colors[1], 1, 1);
                    colors[3] = [0, 0, 0, 0];
                }
                2 => {
                    colors[2] = palette_color_at_byte_offset(palette, palette_index + 4)?;
                    colors[3] = palette_color_at_byte_offset(palette, palette_index + 6)?;
                }
                _ => {
                    colors[2] = weighted_blend(colors[0], colors[1], 5, 3);
                    colors[3] = [0, 0, 0, 0];
                }
            }

            for local_y in 0..4 {
                for local_x in 0..4 {
                    let selector = ((selectors >> ((local_y * 4 + local_x) * 2)) & 0x03) as usize;
                    let x = block_x * 4 + local_x;
                    let y = block_y * 4 + local_y;
                    pixels[y * width as usize + x] = colors[selector];
                }
            }
        }
    }

    Ok(())
}

fn palette_color_at_byte_offset(palette: &[u8], offset: usize) -> Result<[u8; 4], G3dTextureError> {
    let end = offset.checked_add(2).ok_or(G3dTextureError::SizeOverflow)?;
    let pair = palette
        .get(offset..end)
        .ok_or(G3dTextureError::PaletteDataTooShort {
            index: offset / 2,
            available: palette.len(),
        })?;
    Ok(bgr555_to_rgba(u16::from_le_bytes([pair[0], pair[1]])))
}

fn weighted_blend(
    first: [u8; 4],
    second: [u8; 4],
    first_weight: u32,
    second_weight: u32,
) -> [u8; 4] {
    let denominator = first_weight + second_weight;
    let mut output = [0_u8; 4];
    for channel in 0..3 {
        output[channel] = ((u32::from(first[channel]) * first_weight
            + u32::from(second[channel]) * second_weight)
            / denominator) as u8;
    }
    output[3] = 255;
    output
}

fn wrap_coordinate(value: i32, size: u32, repeat: bool, flip: bool) -> u32 {
    if size == 0 {
        return 0;
    }
    if !repeat {
        return value.clamp(0, size as i32 - 1) as u32;
    }
    let period = if flip { size.saturating_mul(2) } else { size };
    let coordinate = (value as u32) & (period - 1);
    if flip && coordinate >= size {
        period - 1 - coordinate
    } else {
        coordinate
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette(colors: &[u16]) -> Vec<u8> {
        colors
            .iter()
            .flat_map(|color| color.to_le_bytes())
            .collect()
    }

    #[test]
    fn maps_all_seven_hardware_format_codes() {
        assert_eq!(GxTextureFormat::from_raw(0), Some(GxTextureFormat::None));
        assert_eq!(GxTextureFormat::from_raw(1), Some(GxTextureFormat::A3I5));
        assert_eq!(
            GxTextureFormat::from_raw(2),
            Some(GxTextureFormat::Palette4)
        );
        assert_eq!(
            GxTextureFormat::from_raw(3),
            Some(GxTextureFormat::Palette16)
        );
        assert_eq!(
            GxTextureFormat::from_raw(4),
            Some(GxTextureFormat::Palette256)
        );
        assert_eq!(
            GxTextureFormat::from_raw(5),
            Some(GxTextureFormat::Compressed4x4)
        );
        assert_eq!(GxTextureFormat::from_raw(6), Some(GxTextureFormat::A5I3));
        assert_eq!(GxTextureFormat::from_raw(7), Some(GxTextureFormat::Direct));
        assert_eq!(GxTextureFormat::from_raw(8), None);
    }

    #[test]
    fn decodes_direct_color_and_uses_bit_15_as_alpha() {
        let image = G3dTexture::decode(
            GxTextureFormat::Direct,
            2,
            1,
            &[0x1F, 0x80, 0xE0, 0x03],
            &[],
            false,
        )
        .unwrap();
        assert_eq!(image.pixels(), &[[255, 0, 0, 255], [0, 255, 0, 0]]);
    }

    #[test]
    fn decodes_a3i5_and_a5i3_alpha_ranges() {
        let colors = palette(&[0x001F, 0x03E0, 0x7C00, 0x7FFF, 0x0000]);
        let a3i5 = G3dTexture::decode(GxTextureFormat::A3I5, 1, 1, &[0b1110_0001], &colors, false)
            .unwrap();
        assert_eq!(a3i5.pixels()[0], [0, 255, 0, 255]);

        let a5i3 = G3dTexture::decode(GxTextureFormat::A5I3, 1, 1, &[0b1111_1010], &colors, false)
            .unwrap();
        assert_eq!(a5i3.pixels()[0], [0, 0, 255, 255]);
    }

    #[test]
    fn decodes_packed_palette4_palette16_and_palette256() {
        let colors = palette(&[0x001F, 0x03E0, 0x7C00, 0x7FFF]);
        let p4 = G3dTexture::decode(
            GxTextureFormat::Palette4,
            4,
            1,
            &[0b11_10_01_00],
            &colors,
            false,
        )
        .unwrap();
        assert_eq!(
            p4.pixels(),
            &[
                [255, 0, 0, 255],
                [0, 255, 0, 255],
                [0, 0, 255, 255],
                [255, 255, 255, 255]
            ]
        );

        let p16 =
            G3dTexture::decode(GxTextureFormat::Palette16, 2, 1, &[0x21], &colors, false).unwrap();
        assert_eq!(p16.pixels()[0], [0, 255, 0, 255]);
        assert_eq!(p16.pixels()[1], [255, 0, 0, 255]);

        let mut palette256 = vec![0_u8; 512];
        palette256[..8].copy_from_slice(&colors);
        let p256 = G3dTexture::decode(GxTextureFormat::Palette256, 1, 1, &[2], &palette256, false)
            .unwrap();
        assert_eq!(p256.pixels()[0], [0, 0, 255, 255]);
    }

    #[test]
    fn palette_zero_can_be_transparent_for_paletted_formats() {
        let image = G3dTexture::decode(
            GxTextureFormat::Palette16,
            2,
            1,
            &[0x10],
            &palette(&[0x7FFF, 0x001F]),
            true,
        )
        .unwrap();
        assert_eq!(image.pixels()[0][3], 0);
        assert_eq!(image.pixels()[1], [255, 0, 0, 255]);
    }

    #[test]
    fn decodes_compressed_4x4_blocks_and_transparent_interpolation_mode() {
        // Selector zero at all pixels, followed by one palette-index word.
        // Mode 1 sets index 3 transparent; this block uses palette entries 0/1.
        let mut texels = vec![0_u8; 6];
        texels[4..6].copy_from_slice(&(1_u16 << 14).to_le_bytes());
        let palette = palette(&[0x001F, 0x03E0]);
        let image = G3dTexture::decode(
            GxTextureFormat::Compressed4x4,
            4,
            4,
            &texels,
            &palette,
            false,
        )
        .unwrap();
        assert!(
            image
                .pixels()
                .iter()
                .all(|pixel| *pixel == [255, 0, 0, 255])
        );
        assert_eq!(GxTextureFormat::Compressed4x4.data_size(4, 4), Some(6));
    }

    #[test]
    fn compressed_mode_uses_palette_offset_and_four_selector_values() {
        // Selectors: 0, 1, 2, 3 in the first row. Remaining values select 0.
        let selectors = 0_u32 | (1 << 2) | (2 << 4) | (3 << 6);
        let mut texels = selectors.to_le_bytes().to_vec();
        texels.extend_from_slice(&(2_u16 << 14).to_le_bytes());
        let palette = palette(&[0, 0x001F, 0x03E0, 0x7C00]);
        let image = G3dTexture::decode(
            GxTextureFormat::Compressed4x4,
            4,
            4,
            &texels,
            &palette,
            false,
        )
        .unwrap();
        assert_eq!(image.pixels()[0], [0, 0, 0, 255]);
        assert_eq!(image.pixels()[1], [255, 0, 0, 255]);
        assert_eq!(image.pixels()[2], [0, 255, 0, 255]);
        assert_eq!(image.pixels()[3], [0, 0, 255, 255]);
    }

    #[test]
    fn samples_with_clamp_repeat_and_mirrored_repeat() {
        let image = G3dTexture::decode(
            GxTextureFormat::Direct,
            2,
            1,
            &[0x1F, 0x80, 0xE0, 0x83],
            &[],
            false,
        )
        .unwrap();
        assert_eq!(
            image.sample(-1, 0, false, false, false, false),
            [255, 0, 0, 255]
        );
        assert_eq!(
            image.sample(2, 0, true, false, false, false),
            [255, 0, 0, 255]
        );
        assert_eq!(
            image.sample(2, 0, true, false, true, false),
            [0, 255, 0, 255]
        );
    }

    #[test]
    fn rejects_short_texels_palette_and_invalid_compressed_dimensions() {
        assert!(matches!(
            G3dTexture::decode(GxTextureFormat::Direct, 1, 1, &[0], &[], false),
            Err(G3dTextureError::TexelDataTooShort { .. })
        ));
        assert!(matches!(
            G3dTexture::decode(GxTextureFormat::Palette256, 1, 1, &[1], &[0, 0], false),
            Err(G3dTextureError::PaletteDataTooShort { .. })
        ));
        assert_eq!(
            G3dTextureFormat::Compressed4x4.data_size(6, 4),
            None
        );
        assert_eq!(
            G3dTextureFormat::Direct.data_size(u32::MAX, u32::MAX),
            None
        );
    }
}        assert_eq!(GxTextureFormat::Compressed4x4.data_size(6, 4), None);
        }
        let count = usize::try_from(width)
            .ok()
            .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
            .ok_or(G3dTextureError::SizeOverflow)?;
        if width == 0 || height == 0 || width > i32::MAX as u32 || height > i32::MAX as u32 {
            return Err(G3dTextureError::InvalidDimensions);
        }
        if count > G3D_TEXTURE_MAX_TEXELS {
            return Err(G3dTextureError::TooManyTexels);
        }
        let required = format
            .data_size(width, height)
            .ok_or(G3dTextureError::InvalidDimensions)?;
        if texels.len() < required {
            return Err(G3dTextureError::TexelDataTooShort {
                required,
                actual: texels.len(),
            });
        }

        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(count)
            .map_err(|_| G3dTextureError::AllocationFailed)?;
        pixels.resize(count, [0, 0, 0, 0]);

        match format {
            GxTextureFormat::None => return Err(G3dTextureError::TextureDisabled),
            GxTextureFormat::A3I5 => {
                for (index, byte) in texels[..count].iter().copied().enumerate() {
                    let color_index = usize::from(byte & 0x1F);
                    let alpha = u32::from(byte >> 5) * 255 / 7;
                    let mut color = palette_color(palette, color_index)?;
                    color[3] = alpha as u8;
                    pixels[index] = color;
                }
            }
            GxTextureFormat::Palette4 => {
                for (index, pixel) in pixels.iter_mut().enumerate() {
                    let packed = texels[index / 4];
                    let color_index = usize::from((packed >> ((index % 4) * 2)) & 0x03);
                    *pixel = palette_color_with_zero(palette, color_index, color0_transparent)?;
                }
            }
            GxTextureFormat::Palette16 => {
                for (index, pixel) in pixels.iter_mut().enumerate() {
                    let packed = texels[index / 2];
                    let color_index = usize::from((packed >> ((index % 2) * 4)) & 0x0F);
                    *pixel = palette_color_with_zero(palette, color_index, color0_transparent)?;
                }
            }
            GxTextureFormat::Palette256 => {
                for (index, color_index) in texels[..count].iter().copied().enumerate() {
                    pixels[index] = palette_color_with_zero(
                        palette,
                        usize::from(color_index),
                        color0_transparent,
                    )?;
                }
            }
            GxTextureFormat::Compressed4x4 => {
                decode_compressed_4x4(width, height, texels, palette, &mut pixels)?;
            }
            GxTextureFormat::A5I3 => {
                for (index, byte) in texels[..count].iter().copied().enumerate() {
                    let color_index = usize::from(byte & 0x07);
                    let alpha = u32::from(byte >> 3) * 255 / 31;
                    let mut color = palette_color(palette, color_index)?;
                    color[3] = alpha as u8;
                    pixels[index] = color;
                }
            }
            GxTextureFormat::Direct => {
                for (index, pair) in texels[..count * 2].chunks_exact(2).enumerate() {
                    let value = u16::from_le_bytes([pair[0], pair[1]]);
                    let mut color = bgr555_to_rgba(value & 0x7FFF);
                    color[3] = if value & 0x8000 != 0 { 255 } else { 0 };
                    pixels[index] = color;
                }
            }
        }

        Ok(Self {
            width,
            height,
            format,
            pixels,
        })
    }

    /// Largura em pixels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Altura em pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Formato DS original.
    #[must_use]
    pub const fn format(&self) -> GxTextureFormat {
        self.format
    }

    /// Pixels RGBA8 em ordem de linha.
    #[must_use]
    pub fn pixels(&self) -> &[[u8; 4]] {
        &self.pixels
    }

    /// Amostra uma coordenada inteira aplicando repeat e flip do eixo S/T.
    ///
    /// Coordenadas negativas são tratadas com o mesmo wrap binário do DS.
    #[must_use]
    pub fn sample(
        &self,
        s: i32,
        t: i32,
        repeat_s: bool,
        repeat_t: bool,
        flip_s: bool,
        flip_t: bool,
    ) -> [u8; 4] {
        let x = wrap_coordinate(s, self.width, repeat_s, flip_s);
        let y = wrap_coordinate(t, self.height, repeat_t, flip_t);
        self.pixels[y as usize * self.width as usize + x as usize]
    }
}

fn palette_color(palette: &[u8], index: usize) -> Result<[u8; 4], G3dTextureError> {
    let offset = index.checked_mul(2).ok_or(G3dTextureError::SizeOverflow)?;
    let end = offset.checked_add(2).ok_or(G3dTextureError::SizeOverflow)?;
    let pair = palette
        .get(offset..end)
        .ok_or(G3dTextureError::PaletteDataTooShort {
            index,
            available: palette.len(),
        })?;
    Ok(bgr555_to_rgba(u16::from_le_bytes([pair[0], pair[1]])))
}

fn palette_color_with_zero(
    palette: &[u8],
    index: usize,
    color0_transparent: bool,
) -> Result<[u8; 4], G3dTextureError> {
    let mut color = palette_color(palette, index)?;
    if color0_transparent && index == 0 {
        color[3] = 0;
    }
    Ok(color)
}

fn decode_compressed_4x4(
    width: u32,
    height: u32,
    texels: &[u8],
    palette: &[u8],
    pixels: &mut [[u8; 4]],
) -> Result<(), G3dTextureError> {
    let blocks_wide = usize::try_from(width / 4).map_err(|_| G3dTextureError::SizeOverflow)?;
    let blocks_high = usize::try_from(height / 4).map_err(|_| G3dTextureError::SizeOverflow)?;
    let block_count = blocks_wide
        .checked_mul(blocks_high)
        .ok_or(G3dTextureError::SizeOverflow)?;
    let index_table_offset = block_count
        .checked_mul(4)
        .ok_or(G3dTextureError::SizeOverflow)?;
    let index_table = &texels[index_table_offset..index_table_offset + block_count * 2];

    for block_y in 0..blocks_high {
        for block_x in 0..blocks_wide {
            let block = block_y * blocks_wide + block_x;
            let selector_offset = block * 4;
            let selectors = u32::from_le_bytes([
                texels[selector_offset],
                texels[selector_offset + 1],
                texels[selector_offset + 2],
                texels[selector_offset + 3],
            ]);
            let word_offset = block * 2;
            let info = u16::from_le_bytes([index_table[word_offset], index_table[word_offset + 1]]);
            let palette_base = usize::from(info & 0x3FFF);
            let palette_index = palette_base
                .checked_mul(2)
                .ok_or(G3dTextureError::SizeOverflow)?;
            let mode = info >> 14;
            let mut colors = [[0_u8; 4]; 4];
            colors[0] = palette_color_at_byte_offset(palette, palette_index)?;
            colors[1] = palette_color_at_byte_offset(palette, palette_index + 2)?;

            match mode {
                0 => {
                    colors[2] = weighted_blend(colors[0], colors[1], 5, 3);
                    colors[3] = weighted_blend(colors[0], colors[1], 3, 5);
                }
                1 => {
                    colors[2] = weighted_blend(colors[0], colors[1], 1, 1);
                    colors[3] = [0, 0, 0, 0];
                }
                2 => {
                    colors[2] = palette_color_at_byte_offset(palette, palette_index + 4)?;
                    colors[3] = palette_color_at_byte_offset(palette, palette_index + 6)?;
                }
                _ => {
                    colors[2] = weighted_blend(colors[0], colors[1], 5, 3);
                    colors[3] = [0, 0, 0, 0];
                }
            }

            for local_y in 0..4 {
                for local_x in 0..4 {
                    let selector = ((selectors >> ((local_y * 4 + local_x) * 2)) & 0x03) as usize;
                    let x = block_x * 4 + local_x;
                    let y = block_y * 4 + local_y;
                    pixels[y * width as usize + x] = colors[selector];
                }
            }
        }
    }

    Ok(())
}

fn palette_color_at_byte_offset(palette: &[u8], offset: usize) -> Result<[u8; 4], G3dTextureError> {
    let end = offset.checked_add(2).ok_or(G3dTextureError::SizeOverflow)?;
    let pair = palette
        .get(offset..end)
        .ok_or(G3dTextureError::PaletteDataTooShort {
            index: offset / 2,
            available: palette.len(),
        })?;
    Ok(bgr555_to_rgba(u16::from_le_bytes([pair[0], pair[1]])))
}

fn weighted_blend(
    first: [u8; 4],
    second: [u8; 4],
    first_weight: u32,
    second_weight: u32,
) -> [u8; 4] {
    let denominator = first_weight + second_weight;
    let mut output = [0_u8; 4];
    for channel in 0..3 {
        output[channel] = ((u32::from(first[channel]) * first_weight
            + u32::from(second[channel]) * second_weight)
            / denominator) as u8;
    }
    output[3] = 255;
    output
}

fn wrap_coordinate(value: i32, size: u32, repeat: bool, flip: bool) -> u32 {
    if size == 0 {
        return 0;
    }
    if !repeat {
        return value.clamp(0, size as i32 - 1) as u32;
    }
    let period = if flip { size.saturating_mul(2) } else { size };
    let coordinate = (value as u32) & (period - 1);
    if flip && coordinate >= size {
        period - 1 - coordinate
    } else {
        coordinate
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette(colors: &[u16]) -> Vec<u8> {
        colors
            .iter()
            .flat_map(|color| color.to_le_bytes())
            .collect()
    }

    #[test]
    fn maps_all_seven_hardware_format_codes() {
        assert_eq!(GxTextureFormat::from_raw(0), Some(GxTextureFormat::None));
        assert_eq!(GxTextureFormat::from_raw(1), Some(GxTextureFormat::A3I5));
        assert_eq!(
            GxTextureFormat::from_raw(2),
            Some(GxTextureFormat::Palette4)
        );
        assert_eq!(
            GxTextureFormat::from_raw(3),
            Some(GxTextureFormat::Palette16)
        );
        assert_eq!(
            GxTextureFormat::from_raw(4),
            Some(GxTextureFormat::Palette256)
        );
        assert_eq!(
            GxTextureFormat::from_raw(5),
            Some(GxTextureFormat::Compressed4x4)
        );
        assert_eq!(GxTextureFormat::from_raw(6), Some(GxTextureFormat::A5I3));
        assert_eq!(GxTextureFormat::from_raw(7), Some(GxTextureFormat::Direct));
        assert_eq!(GxTextureFormat::from_raw(8), None);
    }

    #[test]
    fn decodes_direct_color_and_uses_bit_15_as_alpha() {
        let image = G3dTexture::decode(
            GxTextureFormat::Direct,
            2,
            1,
            &[0x1F, 0x80, 0xE0, 0x03],
            &[],
            false,
        )
        .unwrap();
        assert_eq!(image.pixels(), &[[255, 0, 0, 255], [0, 255, 0, 0]]);
    }

    #[test]
    fn decodes_a3i5_and_a5i3_alpha_ranges() {
        let colors = palette(&[0x001F, 0x03E0, 0x7C00, 0x7FFF, 0x0000]);
        let a3i5 = G3dTexture::decode(GxTextureFormat::A3I5, 1, 1, &[0b1110_0001], &colors, false)
            .unwrap();
        assert_eq!(a3i5.pixels()[0], [0, 255, 0, 255]);

        let a5i3 = G3dTexture::decode(GxTextureFormat::A5I3, 1, 1, &[0b1111_1010], &colors, false)
            .unwrap();
        assert_eq!(a5i3.pixels()[0], [0, 0, 255, 255]);
    }

    #[test]
    fn decodes_packed_palette4_palette16_and_palette256() {
        let colors = palette(&[0x001F, 0x03E0, 0x7C00, 0x7FFF]);
        let p4 = G3dTexture::decode(
            GxTextureFormat::Palette4,
            4,
            1,
            &[0b11_10_01_00],
            &colors,
            false,
        )
        .unwrap();
        assert_eq!(
            p4.pixels(),
            &[
                [255, 0, 0, 255],
                [0, 255, 0, 255],
                [0, 0, 255, 255],
                [255, 255, 255, 255]
            ]
        );

        let p16 =
            G3dTexture::decode(GxTextureFormat::Palette16, 2, 1, &[0x21], &colors, false).unwrap();
        assert_eq!(p16.pixels()[0], [0, 255, 0, 255]);
        assert_eq!(p16.pixels()[1], [255, 0, 0, 255]);

        let mut palette256 = vec![0_u8; 512];
        palette256[..8].copy_from_slice(&colors);
        let p256 = G3dTexture::decode(GxTextureFormat::Palette256, 1, 1, &[2], &palette256, false)
            .unwrap();
        assert_eq!(p256.pixels()[0], [0, 0, 255, 255]);
    }

    #[test]
    fn palette_zero_can_be_transparent_for_paletted_formats() {
        let image = G3dTexture::decode(
            GxTextureFormat::Palette16,
            2,
            1,
            &[0x10],
            &palette(&[0x7FFF, 0x001F]),
            true,
        )
        .unwrap();
        assert_eq!(image.pixels()[0][3], 0);
        assert_eq!(image.pixels()[1], [255, 0, 0, 255]);
    }

    #[test]
    fn decodes_compressed_4x4_blocks_and_transparent_interpolation_mode() {
        // Selector zero at all pixels, followed by one palette-index word.
        // Mode 1 sets index 3 transparent; this block uses palette entries 0/1.
        let mut texels = vec![0_u8; 6];
        texels[4..6].copy_from_slice(&(1_u16 << 14).to_le_bytes());
        let palette = palette(&[0x001F, 0x03E0]);
        let image = G3dTexture::decode(
            GxTextureFormat::Compressed4x4,
            4,
            4,
            &texels,
            &palette,
            false,
        )
        .unwrap();
        assert!(
            image
                .pixels()
                .iter()
                .all(|pixel| *pixel == [255, 0, 0, 255])
        );
        assert_eq!(GxTextureFormat::Compressed4x4.data_size(4, 4), Some(6));
    }

    #[test]
    fn compressed_mode_uses_palette_offset_and_four_selector_values() {
        // Selectors: 0, 1, 2, 3 in the first row. Remaining values select 0.
        let selectors = 0_u32 | (1 << 2) | (2 << 4) | (3 << 6);
        let mut texels = selectors.to_le_bytes().to_vec();
        texels.extend_from_slice(&(2_u16 << 14).to_le_bytes());
        let palette = palette(&[0, 0x001F, 0x03E0, 0x7C00]);
        let image = G3dTexture::decode(
            GxTextureFormat::Compressed4x4,
            4,
            4,
            &texels,
            &palette,
            false,
        )
        .unwrap();
        assert_eq!(image.pixels()[0], [0, 0, 0, 255]);
        assert_eq!(image.pixels()[1], [255, 0, 0, 255]);
        assert_eq!(image.pixels()[2], [0, 255, 0, 255]);
        assert_eq!(image.pixels()[3], [0, 0, 255, 255]);
    }

    #[test]
    fn samples_with_clamp_repeat_and_mirrored_repeat() {
        let image = G3dTexture::decode(
            GxTextureFormat::Direct,
            2,
            1,
            &[0x1F, 0x80, 0xE0, 0x83],
            &[],
            false,
        )
        .unwrap();
        assert_eq!(
            image.sample(-1, 0, false, false, false, false),
            [255, 0, 0, 255]
        );
        assert_eq!(
            image.sample(2, 0, true, false, false, false),
            [255, 0, 0, 255]
        );
        assert_eq!(
            image.sample(2, 0, true, false, true, false),
            [0, 255, 0, 255]
        );
    }

    #[test]
    fn rejects_short_texels_palette_and_invalid_compressed_dimensions() {
        assert!(matches!(
            G3dTexture::decode(GxTextureFormat::Direct, 1, 1, &[0], &[], false),
            Err(G3dTextureError::TexelDataTooShort { .. })
        ));
        assert!(matches!(
            G3dTexture::decode(GxTextureFormat::Palette256, 1, 1, &[1], &[0, 0], false),
            Err(G3dTextureError::PaletteDataTooShort { .. })
        ));
        assert_eq!(
            G3dTextureFormat::Compressed4x4.data_size(6, 4),
            None
        );
        assert_eq!(
            G3dTextureFormat::Direct.data_size(u32::MAX, u32::MAX),
            None
        );
    }
}        assert_eq!(GxTextureFormat::Direct.data_size(u32::MAX, u32::MAX), None);
        }
        let count = usize::try_from(width)
            .ok()
            .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
            .ok_or(G3dTextureError::SizeOverflow)?;
        if width == 0 || height == 0 || width > i32::MAX as u32 || height > i32::MAX as u32 {
            return Err(G3dTextureError::InvalidDimensions);
        }
        if count > G3D_TEXTURE_MAX_TEXELS {
            return Err(G3dTextureError::TooManyTexels);
        }
        let required = format
            .data_size(width, height)
            .ok_or(G3dTextureError::InvalidDimensions)?;
        if texels.len() < required {
            return Err(G3dTextureError::TexelDataTooShort {
                required,
                actual: texels.len(),
            });
        }

        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(count)
            .map_err(|_| G3dTextureError::AllocationFailed)?;
        pixels.resize(count, [0, 0, 0, 0]);

        match format {
            GxTextureFormat::None => return Err(G3dTextureError::TextureDisabled),
            GxTextureFormat::A3I5 => {
                for (index, byte) in texels[..count].iter().copied().enumerate() {
                    let color_index = usize::from(byte & 0x1F);
                    let alpha = u32::from(byte >> 5) * 255 / 7;
                    let mut color = palette_color(palette, color_index)?;
                    color[3] = alpha as u8;
                    pixels[index] = color;
                }
            }
            GxTextureFormat::Palette4 => {
                for (index, pixel) in pixels.iter_mut().enumerate() {
                    let packed = texels[index / 4];
                    let color_index = usize::from((packed >> ((index % 4) * 2)) & 0x03);
                    *pixel = palette_color_with_zero(palette, color_index, color0_transparent)?;
                }
            }
            GxTextureFormat::Palette16 => {
                for (index, pixel) in pixels.iter_mut().enumerate() {
                    let packed = texels[index / 2];
                    let color_index = usize::from((packed >> ((index % 2) * 4)) & 0x0F);
                    *pixel = palette_color_with_zero(palette, color_index, color0_transparent)?;
                }
            }
            GxTextureFormat::Palette256 => {
                for (index, color_index) in texels[..count].iter().copied().enumerate() {
                    pixels[index] = palette_color_with_zero(
                        palette,
                        usize::from(color_index),
                        color0_transparent,
                    )?;
                }
            }
            GxTextureFormat::Compressed4x4 => {
                decode_compressed_4x4(width, height, texels, palette, &mut pixels)?;
            }
            GxTextureFormat::A5I3 => {
                for (index, byte) in texels[..count].iter().copied().enumerate() {
                    let color_index = usize::from(byte & 0x07);
                    let alpha = u32::from(byte >> 3) * 255 / 31;
                    let mut color = palette_color(palette, color_index)?;
                    color[3] = alpha as u8;
                    pixels[index] = color;
                }
            }
            GxTextureFormat::Direct => {
                for (index, pair) in texels[..count * 2].chunks_exact(2).enumerate() {
                    let value = u16::from_le_bytes([pair[0], pair[1]]);
                    let mut color = bgr555_to_rgba(value & 0x7FFF);
                    color[3] = if value & 0x8000 != 0 { 255 } else { 0 };
                    pixels[index] = color;
                }
            }
        }

        Ok(Self {
            width,
            height,
            format,
            pixels,
        })
    }

    /// Largura em pixels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Altura em pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Formato DS original.
    #[must_use]
    pub const fn format(&self) -> GxTextureFormat {
        self.format
    }

    /// Pixels RGBA8 em ordem de linha.
    #[must_use]
    pub fn pixels(&self) -> &[[u8; 4]] {
        &self.pixels
    }

    /// Amostra uma coordenada inteira aplicando repeat e flip do eixo S/T.
    ///
    /// Coordenadas negativas são tratadas com o mesmo wrap binário do DS.
    #[must_use]
    pub fn sample(
        &self,
        s: i32,
        t: i32,
        repeat_s: bool,
        repeat_t: bool,
        flip_s: bool,
        flip_t: bool,
    ) -> [u8; 4] {
        let x = wrap_coordinate(s, self.width, repeat_s, flip_s);
        let y = wrap_coordinate(t, self.height, repeat_t, flip_t);
        self.pixels[y as usize * self.width as usize + x as usize]
    }
}

fn palette_color(palette: &[u8], index: usize) -> Result<[u8; 4], G3dTextureError> {
    let offset = index.checked_mul(2).ok_or(G3dTextureError::SizeOverflow)?;
    let end = offset.checked_add(2).ok_or(G3dTextureError::SizeOverflow)?;
    let pair = palette
        .get(offset..end)
        .ok_or(G3dTextureError::PaletteDataTooShort {
            index,
            available: palette.len(),
        })?;
    Ok(bgr555_to_rgba(u16::from_le_bytes([pair[0], pair[1]])))
}

fn palette_color_with_zero(
    palette: &[u8],
    index: usize,
    color0_transparent: bool,
) -> Result<[u8; 4], G3dTextureError> {
    let mut color = palette_color(palette, index)?;
    if color0_transparent && index == 0 {
        color[3] = 0;
    }
    Ok(color)
}

fn decode_compressed_4x4(
    width: u32,
    height: u32,
    texels: &[u8],
    palette: &[u8],
    pixels: &mut [[u8; 4]],
) -> Result<(), G3dTextureError> {
    let blocks_wide = usize::try_from(width / 4).map_err(|_| G3dTextureError::SizeOverflow)?;
    let blocks_high = usize::try_from(height / 4).map_err(|_| G3dTextureError::SizeOverflow)?;
    let block_count = blocks_wide
        .checked_mul(blocks_high)
        .ok_or(G3dTextureError::SizeOverflow)?;
    let index_table_offset = block_count
        .checked_mul(4)
        .ok_or(G3dTextureError::SizeOverflow)?;
    let index_table = &texels[index_table_offset..index_table_offset + block_count * 2];

    for block_y in 0..blocks_high {
        for block_x in 0..blocks_wide {
            let block = block_y * blocks_wide + block_x;
            let selector_offset = block * 4;
            let selectors = u32::from_le_bytes([
                texels[selector_offset],
                texels[selector_offset + 1],
                texels[selector_offset + 2],
                texels[selector_offset + 3],
            ]);
            let word_offset = block * 2;
            let info = u16::from_le_bytes([index_table[word_offset], index_table[word_offset + 1]]);
            let palette_base = usize::from(info & 0x3FFF);
            let palette_index = palette_base
                .checked_mul(2)
                .ok_or(G3dTextureError::SizeOverflow)?;
            let mode = info >> 14;
            let mut colors = [[0_u8; 4]; 4];
            colors[0] = palette_color_at_byte_offset(palette, palette_index)?;
            colors[1] = palette_color_at_byte_offset(palette, palette_index + 2)?;

            match mode {
                0 => {
                    colors[2] = weighted_blend(colors[0], colors[1], 5, 3);
                    colors[3] = weighted_blend(colors[0], colors[1], 3, 5);
                }
                1 => {
                    colors[2] = weighted_blend(colors[0], colors[1], 1, 1);
                    colors[3] = [0, 0, 0, 0];
                }
                2 => {
                    colors[2] = palette_color_at_byte_offset(palette, palette_index + 4)?;
                    colors[3] = palette_color_at_byte_offset(palette, palette_index + 6)?;
                }
                _ => {
                    colors[2] = weighted_blend(colors[0], colors[1], 5, 3);
                    colors[3] = [0, 0, 0, 0];
                }
            }

            for local_y in 0..4 {
                for local_x in 0..4 {
                    let selector = ((selectors >> ((local_y * 4 + local_x) * 2)) & 0x03) as usize;
                    let x = block_x * 4 + local_x;
                    let y = block_y * 4 + local_y;
                    pixels[y * width as usize + x] = colors[selector];
                }
            }
        }
    }

    Ok(())
}

fn palette_color_at_byte_offset(palette: &[u8], offset: usize) -> Result<[u8; 4], G3dTextureError> {
    let end = offset.checked_add(2).ok_or(G3dTextureError::SizeOverflow)?;
    let pair = palette
        .get(offset..end)
        .ok_or(G3dTextureError::PaletteDataTooShort {
            index: offset / 2,
            available: palette.len(),
        })?;
    Ok(bgr555_to_rgba(u16::from_le_bytes([pair[0], pair[1]])))
}

fn weighted_blend(
    first: [u8; 4],
    second: [u8; 4],
    first_weight: u32,
    second_weight: u32,
) -> [u8; 4] {
    let denominator = first_weight + second_weight;
    let mut output = [0_u8; 4];
    for channel in 0..3 {
        output[channel] = ((u32::from(first[channel]) * first_weight
            + u32::from(second[channel]) * second_weight)
            / denominator) as u8;
    }
    output[3] = 255;
    output
}

fn wrap_coordinate(value: i32, size: u32, repeat: bool, flip: bool) -> u32 {
    if size == 0 {
        return 0;
    }
    if !repeat {
        return value.clamp(0, size as i32 - 1) as u32;
    }
    let period = if flip { size.saturating_mul(2) } else { size };
    let coordinate = (value as u32) & (period - 1);
    if flip && coordinate >= size {
        period - 1 - coordinate
    } else {
        coordinate
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette(colors: &[u16]) -> Vec<u8> {
        colors
            .iter()
            .flat_map(|color| color.to_le_bytes())
            .collect()
    }

    #[test]
    fn maps_all_seven_hardware_format_codes() {
        assert_eq!(GxTextureFormat::from_raw(0), Some(GxTextureFormat::None));
        assert_eq!(GxTextureFormat::from_raw(1), Some(GxTextureFormat::A3I5));
        assert_eq!(
            GxTextureFormat::from_raw(2),
            Some(GxTextureFormat::Palette4)
        );
        assert_eq!(
            GxTextureFormat::from_raw(3),
            Some(GxTextureFormat::Palette16)
        );
        assert_eq!(
            GxTextureFormat::from_raw(4),
            Some(GxTextureFormat::Palette256)
        );
        assert_eq!(
            GxTextureFormat::from_raw(5),
            Some(GxTextureFormat::Compressed4x4)
        );
        assert_eq!(GxTextureFormat::from_raw(6), Some(GxTextureFormat::A5I3));
        assert_eq!(GxTextureFormat::from_raw(7), Some(GxTextureFormat::Direct));
        assert_eq!(GxTextureFormat::from_raw(8), None);
    }

    #[test]
    fn decodes_direct_color_and_uses_bit_15_as_alpha() {
        let image = G3dTexture::decode(
            GxTextureFormat::Direct,
            2,
            1,
            &[0x1F, 0x80, 0xE0, 0x03],
            &[],
            false,
        )
        .unwrap();
        assert_eq!(image.pixels(), &[[255, 0, 0, 255], [0, 255, 0, 0]]);
    }

    #[test]
    fn decodes_a3i5_and_a5i3_alpha_ranges() {
        let colors = palette(&[0x001F, 0x03E0, 0x7C00, 0x7FFF, 0x0000]);
        let a3i5 = G3dTexture::decode(GxTextureFormat::A3I5, 1, 1, &[0b1110_0001], &colors, false)
            .unwrap();
        assert_eq!(a3i5.pixels()[0], [0, 255, 0, 255]);

        let a5i3 = G3dTexture::decode(GxTextureFormat::A5I3, 1, 1, &[0b1111_1010], &colors, false)
            .unwrap();
        assert_eq!(a5i3.pixels()[0], [0, 0, 255, 255]);
    }

    #[test]
    fn decodes_packed_palette4_palette16_and_palette256() {
        let colors = palette(&[0x001F, 0x03E0, 0x7C00, 0x7FFF]);
        let p4 = G3dTexture::decode(
            GxTextureFormat::Palette4,
            4,
            1,
            &[0b11_10_01_00],
            &colors,
            false,
        )
        .unwrap();
        assert_eq!(
            p4.pixels(),
            &[
                [255, 0, 0, 255],
                [0, 255, 0, 255],
                [0, 0, 255, 255],
                [255, 255, 255, 255]
            ]
        );

        let p16 =
            G3dTexture::decode(GxTextureFormat::Palette16, 2, 1, &[0x21], &colors, false).unwrap();
        assert_eq!(p16.pixels()[0], [0, 255, 0, 255]);
        assert_eq!(p16.pixels()[1], [255, 0, 0, 255]);

        let mut palette256 = vec![0_u8; 512];
        palette256[..8].copy_from_slice(&colors);
        let p256 = G3dTexture::decode(GxTextureFormat::Palette256, 1, 1, &[2], &palette256, false)
            .unwrap();
        assert_eq!(p256.pixels()[0], [0, 0, 255, 255]);
    }

    #[test]
    fn palette_zero_can_be_transparent_for_paletted_formats() {
        let image = G3dTexture::decode(
            GxTextureFormat::Palette16,
            2,
            1,
            &[0x10],
            &palette(&[0x7FFF, 0x001F]),
            true,
        )
        .unwrap();
        assert_eq!(image.pixels()[0][3], 0);
        assert_eq!(image.pixels()[1], [255, 0, 0, 255]);
    }

    #[test]
    fn decodes_compressed_4x4_blocks_and_transparent_interpolation_mode() {
        // Selector zero at all pixels, followed by one palette-index word.
        // Mode 1 sets index 3 transparent; this block uses palette entries 0/1.
        let mut texels = vec![0_u8; 6];
        texels[4..6].copy_from_slice(&(1_u16 << 14).to_le_bytes());
        let palette = palette(&[0x001F, 0x03E0]);
        let image = G3dTexture::decode(
            GxTextureFormat::Compressed4x4,
            4,
            4,
            &texels,
            &palette,
            false,
        )
        .unwrap();
        assert!(
            image
                .pixels()
                .iter()
                .all(|pixel| *pixel == [255, 0, 0, 255])
        );
        assert_eq!(GxTextureFormat::Compressed4x4.data_size(4, 4), Some(6));
    }

    #[test]
    fn compressed_mode_uses_palette_offset_and_four_selector_values() {
        // Selectors: 0, 1, 2, 3 in the first row. Remaining values select 0.
        let selectors = 0_u32 | (1 << 2) | (2 << 4) | (3 << 6);
        let mut texels = selectors.to_le_bytes().to_vec();
        texels.extend_from_slice(&(2_u16 << 14).to_le_bytes());
        let palette = palette(&[0, 0x001F, 0x03E0, 0x7C00]);
        let image = G3dTexture::decode(
            GxTextureFormat::Compressed4x4,
            4,
            4,
            &texels,
            &palette,
            false,
        )
        .unwrap();
        assert_eq!(image.pixels()[0], [0, 0, 0, 255]);
        assert_eq!(image.pixels()[1], [255, 0, 0, 255]);
        assert_eq!(image.pixels()[2], [0, 255, 0, 255]);
        assert_eq!(image.pixels()[3], [0, 0, 255, 255]);
    }

    #[test]
    fn samples_with_clamp_repeat_and_mirrored_repeat() {
        let image = G3dTexture::decode(
            GxTextureFormat::Direct,
            2,
            1,
            &[0x1F, 0x80, 0xE0, 0x83],
            &[],
            false,
        )
        .unwrap();
        assert_eq!(
            image.sample(-1, 0, false, false, false, false),
            [255, 0, 0, 255]
        );
        assert_eq!(
            image.sample(2, 0, true, false, false, false),
            [255, 0, 0, 255]
        );
        assert_eq!(
            image.sample(2, 0, true, false, true, false),
            [0, 255, 0, 255]
        );
    }

    #[test]
    fn rejects_short_texels_palette_and_invalid_compressed_dimensions() {
        assert!(matches!(
            G3dTexture::decode(GxTextureFormat::Direct, 1, 1, &[0], &[], false),
            Err(G3dTextureError::TexelDataTooShort { .. })
        ));
        assert!(matches!(
            G3dTexture::decode(GxTextureFormat::Palette256, 1, 1, &[1], &[0, 0], false),
            Err(G3dTextureError::PaletteDataTooShort { .. })
        ));
        assert_eq!(
            G3dTextureFormat::Compressed4x4.data_size(6, 4),
            None
        );
        assert_eq!(
            G3dTextureFormat::Direct.data_size(u32::MAX, u32::MAX),
            None
        );
    }
}
