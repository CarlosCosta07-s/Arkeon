//! Camada nativa C99 reutilizada do Eidos e isolada para integração com o Arkeon.
//!
//! O crate compila os motores 2D/3D, áudio e frame do Eidos. A interface Rust
//! publica somente operações pequenas e estáveis; os leitores de formatos e
//! serviços específicos de Pokémon Platinum continuam nos crates existentes.
//!
//! A plataforma SDL3/OpenGL/SDL3 GPU está preservada em `third_party/eidos`,
//! mas seu host ainda precisa de um adaptador para substituir a janela Winit/WGPU
//! sem importar a interface ou os fluxos de jogo específicos de Black/White.

use std::fmt::{self, Display, Formatter};

/// Matriz 4x4 fx32 produzida pelo motor nativo do Eidos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EidosMatrix4 {
    /// Dezesseis elementos em armazenamento row-major, com 12 bits fracionários.
    pub elements: [i32; 16],
}

/// Erro retornado pela camada de integração nativa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EidosNativeError {
    /// O tamanho calculado pela biblioteca nativa é zero ou não representável.
    InvalidTextureSize,
}

impl Display for EidosNativeError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidTextureSize => {
                formatter.write_str("o motor Eidos recusou as dimensões/formato de textura")
            }
        }
    }
}

impl std::error::Error for EidosNativeError {}

#[allow(unsafe_code)]
mod ffi {
    unsafe extern "C" {
        fn arkeon_eidos_matrix_identity(output: *mut i32);
        fn arkeon_eidos_texture_byte_size(format: u32, width: u32, height: u32) -> u32;
        fn arkeon_eidos_note_frequency_hz(played_note: i32) -> f64;
        fn arkeon_eidos_ticks_to_ms(ticks: u64) -> u64;
    }

    pub(super) fn matrix_identity() -> [i32; 16] {
        let mut output = [0_i32; 16];
        // SAFETY: output aponta para 16 elementos i32 graváveis, conforme o contrato C.
        unsafe { arkeon_eidos_matrix_identity(output.as_mut_ptr()) };
        output
    }

    pub(super) fn texture_byte_size(format: u32, width: u32, height: u32) -> u32 {
        // SAFETY: a função C recebe apenas valores escalares e não retém ponteiros.
        unsafe { arkeon_eidos_texture_byte_size(format, width, height) }
    }

    pub(super) fn note_frequency_hz(played_note: i32) -> f64 {
        // SAFETY: a função C recebe apenas um inteiro e devolve um double por valor.
        unsafe { arkeon_eidos_note_frequency_hz(played_note) }
    }

    pub(super) fn ticks_to_ms(ticks: u64) -> u64 {
        // SAFETY: a função C recebe e devolve inteiros de 64 bits por valor.
        unsafe { arkeon_eidos_ticks_to_ms(ticks) }
    }
}

/// Retorna a matriz identidade 4x4 do motor C99 do Eidos.
#[must_use]
pub fn matrix_identity() -> EidosMatrix4 {
    EidosMatrix4 {
        elements: ffi::matrix_identity(),
    }
}

/// Calcula o tamanho dos dados de textura DS usando a implementação do Eidos.
///
/// Retorna erro para dimensões/formato recusados pela implementação nativa.
pub fn texture_byte_size(
    format: u32,
    width: u32,
    height: u32,
) -> Result<usize, EidosNativeError> {
    let size = ffi::texture_byte_size(format, width, height);
    if size == 0 {
        return Err(EidosNativeError::InvalidTextureSize);
    }
    usize::try_from(size).map_err(|_| EidosNativeError::InvalidTextureSize)
}

/// Retorna a frequência de uma nota SSEQ segundo a implementação de áudio do Eidos.
#[must_use]
pub fn note_frequency_hz(played_note: i32) -> f64 {
    ffi::note_frequency_hz(played_note)
}

/// Converte ticks do relógio DS em milissegundos usando a implementação do Eidos.
#[must_use]
pub fn ticks_to_millis(ticks: u64) -> u64 {
    ffi::ticks_to_ms(ticks)
}

#[cfg(test)]
mod tests {
    use super::{matrix_identity, note_frequency_hz, texture_byte_size, ticks_to_millis};

    #[test]
    fn native_matrix_identity_uses_fx32_layout() {
        let matrix = matrix_identity();
        let one = 1_i32 << 12;
        assert_eq!(
            matrix.elements,
            [
                one, 0, 0, 0,
                0, one, 0, 0,
                0, 0, one, 0,
                0, 0, 0, one,
            ]
        );
    }

    #[test]
    fn native_texture_sizes_cover_all_ds_formats() {
        let pixels = 8_u32 * 8;
        let expected = [
            (1, pixels),
            (2, pixels / 4),
            (3, pixels / 2),
            (4, pixels),
            (5, 4 * 6),
            (6, pixels),
            (7, pixels * 2),
        ];
        for (format, expected_size) in expected {
            assert_eq!(
                texture_byte_size(format, 8, 8),
                Ok(expected_size as usize),
                "texture format {format}"
            );
        }
    }

    #[test]
    fn native_audio_and_clock_helpers_return_valid_values() {
        let frequency = note_frequency_hz(69);
        assert!(frequency.is_finite());
        assert!(frequency > 0.0);
        assert_eq!(ticks_to_millis(0), 0);
        assert!(ticks_to_millis(560_190) > 0);
    }
}
