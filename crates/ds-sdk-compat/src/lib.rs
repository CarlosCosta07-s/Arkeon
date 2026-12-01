//! Primitivas de memória compatíveis com as funções MI do SDK Nintendo DS.
//!
//! O crate mantém os símbolos C originais para futuras unidades C do jogo e
//! oferece wrappers Rust seguros para testes e código hospedeiro.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Falhas ao chamar uma primitiva MI com buffers Rust.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MiMemoryError {
    /// O buffer de destino é menor que o buffer de origem.
    DestinationTooSmall {
        /// Comprimento exigido pela operação.
        required: usize,
        /// Comprimento disponível no destino.
        available: usize,
    },
    /// O comprimento não cabe no parâmetro de 32 bits da ABI do SDK.
    BufferTooLarge {
        /// Comprimento recebido.
        length: usize,
    },
}

impl Display for MiMemoryError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::DestinationTooSmall {
                required,
                available,
            } => write!(
                formatter,
                "destino insuficiente: necessários {required} bytes, disponíveis {available}"
            ),
            Self::BufferTooLarge { length } => write!(
                formatter,
                "buffer de {length} bytes excede o limite de 32 bits da ABI MI"
            ),
        }
    }
}

impl Error for MiMemoryError {}

fn sdk_length(length: usize) -> Result<u32, MiMemoryError> {
    u32::try_from(length).map_err(|_| MiMemoryError::BufferTooLarge { length })
}

/// Copia bytes usando MI_CpuCopy8.
///
/// A operação reproduz a rotina de cópia do SDK. A API Rust exige buffers
/// separados e garante que o destino tenha espaço para todos os bytes.
pub fn cpu_copy8(source: &[u8], destination: &mut [u8]) -> Result<(), MiMemoryError> {
    validate_destination(source.len(), destination.len())?;
    let size = sdk_length(source.len())?;
    if size != 0 {
        ffi::copy8(source.as_ptr(), destination.as_mut_ptr(), size);
    }
    Ok(())
}

/// Copia unidades completas de 16 bits usando MI_CpuCopy16.
///
/// Um comprimento ímpar copia apenas os bytes pertencentes a unidades
/// completas de 16 bits; o byte final do destino permanece inalterado.
pub fn cpu_copy16(source: &[u8], destination: &mut [u8]) -> Result<(), MiMemoryError> {
    validate_destination(source.len(), destination.len())?;
    let size = sdk_length(source.len())?;
    if size >= 2 {
        ffi::copy16(source.as_ptr(), destination.as_mut_ptr(), size);
    }
    Ok(())
}

/// Copia unidades completas de 32 bits usando MI_CpuCopy32.
///
/// Um comprimento que não seja múltiplo de quatro é arredondado para baixo,
/// conforme a rotina MI utilizada.
pub fn cpu_copy32(source: &[u8], destination: &mut [u8]) -> Result<(), MiMemoryError> {
    validate_destination(source.len(), destination.len())?;
    let size = sdk_length(source.len())?;
    if size >= 4 {
        ffi::copy32(source.as_ptr(), destination.as_mut_ptr(), size);
    }
    Ok(())
}

/// Preenche todo o destino com um byte usando MI_CpuFill8.
pub fn cpu_fill8(destination: &mut [u8], value: u8) -> Result<(), MiMemoryError> {
    let size = sdk_length(destination.len())?;
    if size != 0 {
        ffi::fill8(destination.as_mut_ptr(), value, size);
    }
    Ok(())
}

/// Zera todo o destino usando MI_CpuClear8.
pub fn cpu_clear8(destination: &mut [u8]) -> Result<(), MiMemoryError> {
    let size = sdk_length(destination.len())?;
    if size != 0 {
        ffi::clear8(destination.as_mut_ptr(), size);
    }
    Ok(())
}

/// Preenche unidades completas de 32 bits usando MI_CpuFill32.
///
/// O valor é armazenado em little-endian, como no Nintendo DS. Os últimos
/// um a três bytes não formam uma unidade completa e permanecem inalterados.
pub fn cpu_fill32(destination: &mut [u8], value: u32) -> Result<(), MiMemoryError> {
    let size = sdk_length(destination.len())?;
    if size >= 4 {
        ffi::fill32(destination.as_mut_ptr(), value, size);
    }
    Ok(())
}

/// Zera unidades completas de 32 bits usando MI_CpuClear32.
pub fn cpu_clear32(destination: &mut [u8]) -> Result<(), MiMemoryError> {
    let size = sdk_length(destination.len())?;
    if size >= 4 {
        ffi::clear32(destination.as_mut_ptr(), size);
    }
    Ok(())
}

fn validate_destination(required: usize, available: usize) -> Result<(), MiMemoryError> {
    if available < required {
        return Err(MiMemoryError::DestinationTooSmall {
            required,
            available,
        });
    }
    Ok(())
}

#[allow(unsafe_code)]
mod ffi {
    unsafe extern "C" {
        fn MI_CpuCopy8(source: *const u8, destination: *mut u8, size: u32);
        fn MI_CpuCopy16(source: *const u8, destination: *mut u8, size: u32);
        fn MI_CpuCopy32(source: *const u8, destination: *mut u8, size: u32);
        fn MI_CpuFill8(destination: *mut u8, value: u8, size: u32);
        fn MI_CpuClear8(destination: *mut u8, size: u32);
        fn MI_CpuFill32(destination: *mut u8, value: u32, size: u32);
        fn MI_CpuClear32(destination: *mut u8, size: u32);
    }

    pub(super) fn copy8(source: *const u8, destination: *mut u8, size: u32) {
        // SAFETY: wrappers validam os comprimentos e recebem slices distintos.
        unsafe { MI_CpuCopy8(source, destination, size) }
    }

    pub(super) fn copy16(source: *const u8, destination: *mut u8, size: u32) {
        // SAFETY: wrappers validam os comprimentos e a cópia é limitada ao size.
        unsafe { MI_CpuCopy16(source, destination, size) }
    }

    pub(super) fn copy32(source: *const u8, destination: *mut u8, size: u32) {
        // SAFETY: wrappers validam os comprimentos e a cópia é limitada ao size.
        unsafe { MI_CpuCopy32(source, destination, size) }
    }

    pub(super) fn fill8(destination: *mut u8, value: u8, size: u32) {
        // SAFETY: o wrapper mantém o slice mutável vivo durante a chamada.
        unsafe { MI_CpuFill8(destination, value, size) }
    }

    pub(super) fn clear8(destination: *mut u8, size: u32) {
        // SAFETY: o wrapper mantém o slice mutável vivo durante a chamada.
        unsafe { MI_CpuClear8(destination, size) }
    }

    pub(super) fn fill32(destination: *mut u8, value: u32, size: u32) {
        // SAFETY: o wrapper mantém o slice mutável vivo durante a chamada.
        unsafe { MI_CpuFill32(destination, value, size) }
    }

    pub(super) fn clear32(destination: *mut u8, size: u32) {
        // SAFETY: o wrapper mantém o slice mutável vivo durante a chamada.
        unsafe { MI_CpuClear32(destination, size) }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        MiMemoryError, cpu_clear8, cpu_clear32, cpu_copy8, cpu_copy16, cpu_copy32, cpu_fill8,
        cpu_fill32,
    };

    #[test]
    fn copy8_handles_odd_destination_alignment_and_preserves_guards() {
        let source = [1, 2, 3, 4, 5];
        let mut destination = [0xCC; 8];

        cpu_copy8(&source, &mut destination[1..6]).expect("buffers compatíveis");

        assert_eq!(destination, [0xCC, 1, 2, 3, 4, 5, 0xCC, 0xCC]);
    }

    #[test]
    fn copy16_rounds_odd_length_down_to_full_halfwords() {
        let source = [1, 2, 3, 4, 5];
        let mut destination = [0xCC; 5];

        cpu_copy16(&source, &mut destination).expect("buffers compatíveis");

        assert_eq!(destination, [1, 2, 3, 4, 0xCC]);
    }

    #[test]
    fn copy32_rounds_length_down_to_full_words() {
        let source = [1, 2, 3, 4, 5, 6];
        let mut destination = [0xCC; 6];

        cpu_copy32(&source, &mut destination).expect("buffers compatíveis");

        assert_eq!(destination, [1, 2, 3, 4, 0xCC, 0xCC]);
    }

    #[test]
    fn fill8_changes_only_the_requested_slice() {
        let mut destination = [0xCC; 9];

        cpu_fill8(&mut destination[2..7], 0x5A).expect("comprimento suportado");

        assert_eq!(
            destination,
            [0xCC, 0xCC, 0x5A, 0x5A, 0x5A, 0x5A, 0x5A, 0xCC, 0xCC]
        );
    }

    #[test]
    fn clear8_zeros_the_entire_slice() {
        let mut destination = [0xCC; 5];

        cpu_clear8(&mut destination).expect("comprimento suportado");

        assert_eq!(destination, [0, 0, 0, 0, 0]);
    }

    #[test]
    fn fill32_writes_little_endian_words_and_leaves_tail_untouched() {
        let mut destination = [0xCC; 7];

        cpu_fill32(&mut destination, 0xA1B2_C3D4).expect("comprimento suportado");

        assert_eq!(destination, [0xD4, 0xC3, 0xB2, 0xA1, 0xCC, 0xCC, 0xCC]);
    }

    #[test]
    fn clear32_zeros_only_complete_words() {
        let mut destination = [0xCC; 6];

        cpu_clear32(&mut destination).expect("comprimento suportado");

        assert_eq!(destination, [0, 0, 0, 0, 0xCC, 0xCC]);
    }

    #[test]
    fn copy_rejects_a_short_destination_without_writing() {
        let source = [1, 2, 3];
        let mut destination = [0xCC; 2];

        assert_eq!(
            cpu_copy8(&source, &mut destination),
            Err(MiMemoryError::DestinationTooSmall {
                required: 3,
                available: 2,
            })
        );
        assert_eq!(destination, [0xCC, 0xCC]);
    }

    #[test]
    fn empty_buffers_are_noops() {
        let mut destination = [];
        cpu_copy8(&[], &mut destination).expect("cópia vazia válida");
        cpu_clear8(&mut destination).expect("limpeza vazia válida");
        cpu_fill8(&mut destination, 0xFF).expect("preenchimento vazio válido");
        cpu_fill32(&mut destination, 0x1234_5678).expect("preenchimento vazio válido");
        assert!(destination.is_empty());
    }
}
