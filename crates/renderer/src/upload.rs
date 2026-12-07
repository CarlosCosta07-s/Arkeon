//! Preparação de frame RGBA8 para cópias buffer→texture em wgpu.
//!
//! Cada linha é alinhada a 256 bytes, como exigido por
//! CommandEncoder::copy_buffer_to_texture. O buffer pode ser mantido e
//! reutilizado pelo presenter quando largura e altura não mudarem.

use crate::present::PresentedFrame;

/// Alinhamento de bytes por linha exigido por cópias buffer→texture do wgpu.
pub const GPU_COPY_BYTES_PER_ROW_ALIGNMENT: u32 = 256;

/// Frame RGBA8 preparado para uma cópia GPU com pitch alinhado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuUploadFrame {
    width: u32,
    height: u32,
    bytes_per_row: u32,
    rows_per_image: u32,
    bytes: Vec<u8>,
}

impl GpuUploadFrame {
    /// Converte um canvas RGBA8 em buffer de upload alinhado.
    ///
    /// O padding ao final de cada linha é zerado. Os pixels visíveis preservam
    /// exatamente a ordem e os quatro canais do canvas de origem.
    ///
    /// # Errors
    ///
    /// Retorna erro para dimensões vazias, quantidade incorreta de pixels,
    /// overflow no pitch/tamanho ou falha ao reservar memória.
    pub fn from_presented_frame(frame: &PresentedFrame) -> Result<Self, GpuUploadError> {
        let (unpadded_row_bytes, bytes_per_row, total_bytes) = validated_layout(frame)?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(total_bytes)
            .map_err(|_| GpuUploadError::AllocationFailed)?;
        bytes.resize(total_bytes, 0);
        copy_frame_pixels(frame, unpadded_row_bytes, bytes_per_row, &mut bytes);

        Ok(Self {
            width: frame.width,
            height: frame.height,
            bytes_per_row,
            rows_per_image: frame.height,
            bytes,
        })
    }

    /// Atualiza este buffer preservando a alocação quando as dimensões não mudam.
    ///
    /// Uma alteração de layout substitui o buffer somente depois que a nova
    /// alocação e a cópia forem concluídas, mantendo o estado anterior em falhas.
    ///
    /// # Errors
    ///
    /// Retorna os mesmos erros de from_presented_frame.
    pub fn update_from_presented_frame(
        &mut self,
        frame: &PresentedFrame,
    ) -> Result<(), GpuUploadError> {
        let (unpadded_row_bytes, bytes_per_row, total_bytes) = validated_layout(frame)?;

        if self.width == frame.width
            && self.height == frame.height
            && self.bytes_per_row == bytes_per_row
            && self.bytes.len() == total_bytes
        {
            copy_frame_pixels(frame, unpadded_row_bytes, bytes_per_row, &mut self.bytes);
            self.rows_per_image = frame.height;
            return Ok(());
        }

        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(total_bytes)
            .map_err(|_| GpuUploadError::AllocationFailed)?;
        bytes.resize(total_bytes, 0);
        copy_frame_pixels(frame, unpadded_row_bytes, bytes_per_row, &mut bytes);

        self.width = frame.width;
        self.height = frame.height;
        self.bytes_per_row = bytes_per_row;
        self.rows_per_image = frame.height;
        self.bytes = bytes;
        Ok(())
    }

    /// Largura da imagem em texels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Altura da imagem em texels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Pitch da linha, múltiplo de 256 bytes.
    #[must_use]
    pub const fn bytes_per_row(&self) -> u32 {
        self.bytes_per_row
    }

    /// Quantidade de linhas em uma imagem.
    #[must_use]
    pub const fn rows_per_image(&self) -> u32 {
        self.rows_per_image
    }

    /// Bytes RGBA8 com padding zero ao fim de cada linha.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

fn validated_layout(frame: &PresentedFrame) -> Result<(u32, u32, usize), GpuUploadError> {
    if frame.width == 0 || frame.height == 0 {
        return Err(GpuUploadError::EmptyDimensions);
    }

    let expected_pixels = u64::from(frame.width)
        .checked_mul(u64::from(frame.height))
        .and_then(|count| usize::try_from(count).ok())
        .ok_or(GpuUploadError::BufferSizeOverflow)?;
    if frame.pixels.len() != expected_pixels {
        return Err(GpuUploadError::PixelCountMismatch {
            actual: frame.pixels.len(),
            expected: expected_pixels,
        });
    }

    let unpadded_row_bytes = frame
        .width
        .checked_mul(4)
        .ok_or(GpuUploadError::RowBytesOverflow)?;
    let alignment = GPU_COPY_BYTES_PER_ROW_ALIGNMENT;
    let bytes_per_row = unpadded_row_bytes
        .checked_add(alignment - 1)
        .map(|row| row / alignment * alignment)
        .ok_or(GpuUploadError::RowPitchOverflow)?;
    let total_bytes = usize::try_from(bytes_per_row)
        .ok()
        .and_then(|pitch| pitch.checked_mul(frame.height as usize))
        .ok_or(GpuUploadError::BufferSizeOverflow)?;
    Ok((unpadded_row_bytes, bytes_per_row, total_bytes))
}

fn copy_frame_pixels(
    frame: &PresentedFrame,
    unpadded_row_bytes: u32,
    bytes_per_row: u32,
    destination: &mut [u8],
) {
    destination.fill(0);
    let row_pixels = frame.width as usize;
    let source_row_bytes = unpadded_row_bytes as usize;
    let destination_pitch = bytes_per_row as usize;
    for row in 0..frame.height as usize {
        let source_start = row * row_pixels;
        let source_end = source_start + row_pixels;
        let destination_start = row * destination_pitch;
        let destination_end = destination_start + source_row_bytes;
        let output_row = &mut destination[destination_start..destination_end];

        for (output, pixel) in output_row
            .chunks_exact_mut(4)
            .zip(&frame.pixels[source_start..source_end])
        {
            output.copy_from_slice(pixel);
        }
    }
}

/// Falhas ao preparar os bytes do canvas para a GPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuUploadError {
    /// Largura ou altura igual a zero.
    EmptyDimensions,
    /// O vetor de origem não tem width × height pixels.
    PixelCountMismatch {
        /// Pixels presentes no vetor.
        actual: usize,
        /// Pixels exigidos pelas dimensões.
        expected: usize,
    },
    /// A largura multiplicada por quatro não cabe em u32.
    RowBytesOverflow,
    /// O pitch alinhado excedeu a faixa de u32.
    RowPitchOverflow,
    /// A quantidade total de bytes não pode ser representada por usize.
    BufferSizeOverflow,
    /// O host não conseguiu reservar o buffer de upload.
    AllocationFailed,
}

impl std::fmt::Display for GpuUploadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyDimensions => formatter.write_str("dimensões de upload vazias"),
            Self::PixelCountMismatch { actual, expected } => write!(
                formatter,
                "canvas tem {actual} pixels; as dimensões exigem {expected}"
            ),
            Self::RowBytesOverflow => formatter.write_str("bytes da linha excedem u32"),
            Self::RowPitchOverflow => formatter.write_str("pitch alinhado excede u32"),
            Self::BufferSizeOverflow => {
                formatter.write_str("buffer de upload excede a faixa do host")
            }
            Self::AllocationFailed => {
                formatter.write_str("não foi possível reservar o buffer de upload")
            }
        }
    }
}

impl std::error::Error for GpuUploadError {}

#[cfg(test)]
mod tests {
    use super::{GPU_COPY_BYTES_PER_ROW_ALIGNMENT, GpuUploadError, GpuUploadFrame};
    use crate::present::PresentedFrame;

    #[test]
    fn native_ds_canvas_uses_tightly_aligned_rows_without_padding() {
        let frame = PresentedFrame {
            width: 256,
            height: 192,
            pixels: vec![[1, 2, 3, 4]; 256 * 192],
        };

        let upload = GpuUploadFrame::from_presented_frame(&frame).unwrap();

        assert_eq!(upload.width(), 256);
        assert_eq!(upload.height(), 192);
        assert_eq!(upload.bytes_per_row(), 1024);
        assert_eq!(upload.rows_per_image(), 192);
        assert_eq!(upload.bytes().len(), 1024 * 192);
        assert_eq!(&upload.bytes()[..4], &[1, 2, 3, 4]);
        assert_eq!(upload.bytes().last_chunk::<4>(), Some(&[1, 2, 3, 4]));
    }

    #[test]
    fn unaligned_width_pads_each_row_without_leaking_into_the_next() {
        let frame = PresentedFrame {
            width: 257,
            height: 2,
            pixels: vec![[7, 8, 9, 10]; 257 * 2],
        };

        let upload = GpuUploadFrame::from_presented_frame(&frame).unwrap();
        let row_bytes = 257 * 4;
        let pitch = upload.bytes_per_row() as usize;

        assert_eq!(pitch, 1280);
        assert_eq!(pitch % GPU_COPY_BYTES_PER_ROW_ALIGNMENT as usize, 0);
        assert_eq!(&upload.bytes()[..4], &[7, 8, 9, 10]);
        assert_eq!(&upload.bytes()[row_bytes - 4..row_bytes], &[7, 8, 9, 10]);
        assert!(
            upload.bytes()[row_bytes..pitch]
                .iter()
                .all(|byte| *byte == 0)
        );
        assert_eq!(&upload.bytes()[pitch..pitch + 4], &[7, 8, 9, 10]);
        assert_eq!(upload.bytes().len(), pitch * 2);
    }

    #[test]
    fn update_reuses_allocation_for_unchanged_layout_and_rewrites_padding() {
        let first = PresentedFrame {
            width: 257,
            height: 2,
            pixels: vec![[1, 2, 3, 4]; 257 * 2],
        };
        let second = PresentedFrame {
            width: 257,
            height: 2,
            pixels: vec![[9, 8, 7, 6]; 257 * 2],
        };
        let mut upload = GpuUploadFrame::from_presented_frame(&first).unwrap();
        let allocation = upload.bytes.as_ptr();

        upload.update_from_presented_frame(&second).unwrap();

        assert_eq!(upload.bytes.as_ptr(), allocation);
        assert_eq!(&upload.bytes()[..4], &[9, 8, 7, 6]);
        let visible_row_bytes = 257 * 4;
        let pitch = upload.bytes_per_row() as usize;
        assert!(
            upload.bytes()[visible_row_bytes..pitch]
                .iter()
                .all(|byte| *byte == 0)
        );
        assert_eq!(&upload.bytes()[pitch..pitch + 4], &[9, 8, 7, 6]);
    }

    #[test]
    fn rejects_empty_dimensions_and_wrong_pixel_count() {
        let empty = PresentedFrame {
            width: 0,
            height: 192,
            pixels: Vec::new(),
        };
        assert_eq!(
            GpuUploadFrame::from_presented_frame(&empty),
            Err(GpuUploadError::EmptyDimensions)
        );

        let truncated = PresentedFrame {
            width: 2,
            height: 2,
            pixels: vec![[0, 0, 0, 255]; 3],
        };
        assert_eq!(
            GpuUploadFrame::from_presented_frame(&truncated),
            Err(GpuUploadError::PixelCountMismatch {
                actual: 3,
                expected: 4,
            })
        );
    }
}
