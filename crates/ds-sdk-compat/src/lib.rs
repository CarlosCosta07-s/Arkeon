//! Primitivas de memória compatíveis com as funções MI do SDK Nintendo DS.
//!
//! O crate mantém os símbolos C internos do SDK para futuras unidades do jogo
//! e oferece wrappers Rust seguros que verificam tamanho e alinhamento.

mod fx_arith;
mod fx_trig;
pub mod fx_vec;
mod mtx;
pub use fx_arith::{fx_div, fx_mul, fx_sqrt};
pub use fx_trig::{fx_cos_idx, fx_sin_idx};
pub use fx_vec::{VecFx32, vec_add, vec_angle_between, vec_magnitude, vec_normalize, vec_subtract};
pub use mtx::{
    MtxFx22, MtxFx33, MtxFx43, MtxFx44, mtx_copy44_to43, mtx_identity22, mtx_identity33,
    mtx_rot33_vec,
    mtx_identity43, mtx_identity44, mtx_rot_x33, mtx_rot_x43, mtx_rot_y33, mtx_rot_y43,
    mtx_rot_z33, mtx_rot22, mtx_scale43,
};

use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Callback do Arkeon para resolver um endereço DS guest em memória host.
///
/// O callback é usado somente para ponteiros numéricos dentro do espaço de
/// endereços Nintendo DS; ponteiros nativos do host passam sem alteração.
pub type DsAddressTranslator = extern "C" fn(
    guest_address: u32,
    access_size: u32,
    required_alignment: u32,
) -> *mut core::ffi::c_void;

/// Instala um tradutor de endereço DS na thread atual e devolve o callback anterior.
///
/// Use o valor retornado para restaurar o binding anterior ao encerrar a sessão.
/// A função existe para adaptar primitivas C genéricas do NitroSDK sem fazer
/// o crate de compatibilidade depender do runtime de alto nível.
pub fn exchange_ds_address_translator(
    next: Option<DsAddressTranslator>,
) -> Option<DsAddressTranslator> {
    ffi::exchange_ds_address_translator(next)
}

/// Quantidade de falhas ao traduzir ponteiros DS solicitados por primitivas MI.
#[must_use]
pub fn mi_address_translation_failure_count() -> u64 {
    ffi::mi_address_translation_failure_count()
}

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
    /// O comprimento não é múltiplo do tamanho da unidade de transferência.
    InvalidLengthMultiple {
        /// Múltiplo exigido em bytes.
        required_multiple: usize,
        /// Comprimento efetivamente recebido.
        actual: usize,
    },
    /// O endereço do buffer não satisfaz o alinhamento exigido pelo SDK.
    MisalignedBuffer {
        /// Alinhamento obrigatório em bytes.
        required_alignment: usize,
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
            Self::InvalidLengthMultiple {
                required_multiple,
                actual,
            } => write!(
                formatter,
                "comprimento {actual} não é múltiplo de {required_multiple} bytes"
            ),
            Self::MisalignedBuffer { required_alignment } => write!(
                formatter,
                "endereço do buffer não está alinhado a {required_alignment} bytes"
            ),
        }
    }
}

impl Error for MiMemoryError {}

fn sdk_length(length: usize) -> Result<u32, MiMemoryError> {
    u32::try_from(length).map_err(|_| MiMemoryError::BufferTooLarge { length })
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

fn validate_multiple(length: usize, required_multiple: usize) -> Result<(), MiMemoryError> {
    if !length.is_multiple_of(required_multiple) {
        return Err(MiMemoryError::InvalidLengthMultiple {
            required_multiple,
            actual: length,
        });
    }
    Ok(())
}

fn validate_alignment(
    address: usize,
    length: usize,
    required_alignment: usize,
) -> Result<(), MiMemoryError> {
    if length != 0 && !address.is_multiple_of(required_alignment) {
        return Err(MiMemoryError::MisalignedBuffer { required_alignment });
    }
    Ok(())
}

/// Copia bytes usando MI_CpuCopy8.
///
/// A API Rust exige buffers distintos e garante que o destino tenha espaço
/// para todos os bytes solicitados.
pub fn cpu_copy8(source: &[u8], destination: &mut [u8]) -> Result<(), MiMemoryError> {
    validate_destination(source.len(), destination.len())?;
    let size = sdk_length(source.len())?;
    if size != 0 {
        ffi::copy8(source.as_ptr(), destination.as_mut_ptr(), size);
    }
    Ok(())
}

/// Copia unidades completas de 16 bits usando MIi_CpuCopy16.
///
/// O endereço de origem e o de destino devem ser alinhados a 2 bytes, e o
/// comprimento deve ser múltiplo de 2 bytes.
pub fn cpu_copy16(source: &[u8], destination: &mut [u8]) -> Result<(), MiMemoryError> {
    validate_destination(source.len(), destination.len())?;
    validate_multiple(source.len(), 2)?;
    validate_alignment(source.as_ptr() as usize, source.len(), 2)?;
    validate_alignment(destination.as_ptr() as usize, source.len(), 2)?;
    let size = sdk_length(source.len())?;
    if size != 0 {
        ffi::copy16(source.as_ptr(), destination.as_mut_ptr(), size);
    }
    Ok(())
}

/// Copia unidades completas de 32 bits usando MIi_CpuCopy32.
///
/// O endereço de origem e o de destino devem ser alinhados a 4 bytes, e o
/// comprimento deve ser múltiplo de 4 bytes.
pub fn cpu_copy32(source: &[u8], destination: &mut [u8]) -> Result<(), MiMemoryError> {
    validate_destination(source.len(), destination.len())?;
    validate_multiple(source.len(), 4)?;
    validate_alignment(source.as_ptr() as usize, source.len(), 4)?;
    validate_alignment(destination.as_ptr() as usize, source.len(), 4)?;
    let size = sdk_length(source.len())?;
    if size != 0 {
        ffi::copy32(source.as_ptr(), destination.as_mut_ptr(), size);
    }
    Ok(())
}

/// Copia unidades de 32 bits com a rotina rápida MI_CpuCopyFast.
///
/// A origem e o destino devem estar alinhados a 4 bytes, e o comprimento
/// precisa ser múltiplo de 4. Blocos de 32 bytes são processados em lote;
/// a parte restante é copiada em palavras de 32 bits.
pub fn cpu_copy_fast(source: &[u8], destination: &mut [u8]) -> Result<(), MiMemoryError> {
    validate_destination(source.len(), destination.len())?;
    validate_multiple(source.len(), 4)?;
    validate_alignment(source.as_ptr() as usize, source.len(), 4)?;
    validate_alignment(destination.as_ptr() as usize, source.len(), 4)?;
    let size = sdk_length(source.len())?;
    if size != 0 {
        ffi::copy_fast(source.as_ptr(), destination.as_mut_ptr(), size);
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

/// Preenche unidades de 16 bits usando MI_CpuFill16.
///
/// O endereço de destino deve estar alinhado a 2 bytes e o comprimento deve
/// ser múltiplo de 2 bytes. O valor é armazenado em little-endian.
pub fn cpu_fill16(destination: &mut [u8], value: u16) -> Result<(), MiMemoryError> {
    validate_multiple(destination.len(), 2)?;
    validate_alignment(destination.as_ptr() as usize, destination.len(), 2)?;
    let size = sdk_length(destination.len())?;
    if size != 0 {
        ffi::fill16(destination.as_mut_ptr(), value, size);
    }
    Ok(())
}

/// Zera unidades de 16 bits usando MI_CpuClear16.
pub fn cpu_clear16(destination: &mut [u8]) -> Result<(), MiMemoryError> {
    validate_multiple(destination.len(), 2)?;
    validate_alignment(destination.as_ptr() as usize, destination.len(), 2)?;
    let size = sdk_length(destination.len())?;
    if size != 0 {
        ffi::clear16(destination.as_mut_ptr(), size);
    }
    Ok(())
}

/// Preenche unidades de 32 bits usando MI_CpuFill32.
///
/// O endereço de destino deve estar alinhado a 4 bytes e o comprimento deve
/// ser múltiplo de 4 bytes. O valor é armazenado em little-endian.
pub fn cpu_fill32(destination: &mut [u8], value: u32) -> Result<(), MiMemoryError> {
    validate_multiple(destination.len(), 4)?;
    validate_alignment(destination.as_ptr() as usize, destination.len(), 4)?;
    let size = sdk_length(destination.len())?;
    if size != 0 {
        ffi::fill32(destination.as_mut_ptr(), value, size);
    }
    Ok(())
}

/// Zera unidades de 32 bits usando MI_CpuClear32.
pub fn cpu_clear32(destination: &mut [u8]) -> Result<(), MiMemoryError> {
    validate_multiple(destination.len(), 4)?;
    validate_alignment(destination.as_ptr() as usize, destination.len(), 4)?;
    let size = sdk_length(destination.len())?;
    if size != 0 {
        ffi::clear32(destination.as_mut_ptr(), size);
    }
    Ok(())
}

/// Preenche unidades de 32 bits com MI_CpuFillFast.
///
/// O destino deve estar alinhado a 4 bytes e o comprimento deve ser múltiplo
/// de 4. A implementação usa lotes de 32 bytes e uma cauda de palavras.
pub fn cpu_fill_fast(destination: &mut [u8], value: u32) -> Result<(), MiMemoryError> {
    validate_multiple(destination.len(), 4)?;
    validate_alignment(destination.as_ptr() as usize, destination.len(), 4)?;
    let size = sdk_length(destination.len())?;
    if size != 0 {
        ffi::fill_fast(destination.as_mut_ptr(), value, size);
    }
    Ok(())
}

/// Zera unidades de 32 bits usando MI_CpuClearFast.
pub fn cpu_clear_fast(destination: &mut [u8]) -> Result<(), MiMemoryError> {
    validate_multiple(destination.len(), 4)?;
    validate_alignment(destination.as_ptr() as usize, destination.len(), 4)?;
    let size = sdk_length(destination.len())?;
    if size != 0 {
        ffi::clear_fast(destination.as_mut_ptr(), size);
    }
    Ok(())
}

#[allow(unsafe_code)]
mod ffi {
    unsafe extern "C" {
        fn Arkeon_ExchangeDsAddressTranslator(
            translator: Option<super::DsAddressTranslator>,
        ) -> Option<super::DsAddressTranslator>;
        fn Arkeon_MiAddressTranslationFailureCount() -> u64;
        #[cfg(test)]
        fn MI_GetUncompressedSize(source: *const u8) -> u32;
        #[cfg(test)]
        fn MI_UncompressLZ8(source: *const u8, destination: *mut u8);
        #[cfg(test)]
        fn Arkeon_MiDecompressionFailureCount() -> u64;
        fn MI_CpuCopy8(source: *const u8, destination: *mut u8, size: u32);
        fn MIi_CpuCopy16(source: *const u8, destination: *mut u8, size: u32);
        fn MIi_CpuCopy32(source: *const u8, destination: *mut u8, size: u32);
        fn MI_CpuCopyFast(source: *const u8, destination: *mut u8, size: u32);
        fn MI_CpuFill8(destination: *mut u8, value: u8, size: u32);
        fn MI_CpuClear8(destination: *mut u8, size: u32);
        fn MI_CpuFill16(destination: *mut u8, value: u16, size: u32);
        fn MI_CpuClear16(destination: *mut u8, size: u32);
        fn MIi_CpuClear32(destination_value: u32, destination: *mut u8, size: u32);
        fn MI_CpuFillFast(destination: *mut u8, value: u32, size: u32);
        fn MI_CpuClearFast(destination: *mut u8, size: u32);
    }

    pub(super) fn exchange_ds_address_translator(
        translator: Option<super::DsAddressTranslator>,
    ) -> Option<super::DsAddressTranslator> {
        // SAFETY: the function pointer is stored and returned as an opaque C callback.
        // The caller keeps any captured state alive in its thread-local session binding.
        unsafe { Arkeon_ExchangeDsAddressTranslator(translator) }
    }

    pub(super) fn mi_address_translation_failure_count() -> u64 {
        // SAFETY: this getter reads only a thread-local counter.
        unsafe { Arkeon_MiAddressTranslationFailureCount() }
    }

    #[cfg(test)]
    pub(super) fn mi_get_uncompressed_size(source: *const u8) -> u32 {
        // SAFETY: Nitro's source pointer addresses a readable LZ header.
        unsafe { MI_GetUncompressedSize(source) }
    }

    #[cfg(test)]
    pub(super) fn mi_uncompress_lz8(source: *const u8, destination: *mut u8) {
        // SAFETY: test/native caller supplies readable source and writable destination.
        unsafe { MI_UncompressLZ8(source, destination) }
    }

    #[cfg(test)]
    pub(super) fn mi_decompression_failure_count() -> u64 {
        // SAFETY: this getter only reads an atomic diagnostic counter.
        unsafe { Arkeon_MiDecompressionFailureCount() }
    }

    pub(super) fn copy8(source: *const u8, destination: *mut u8, size: u32) {
        // SAFETY: wrappers validam os comprimentos e recebem slices distintos.
        unsafe { MI_CpuCopy8(source, destination, size) }
    }

    pub(super) fn copy16(source: *const u8, destination: *mut u8, size: u32) {
        // SAFETY: o wrapper valida alinhamento, comprimento e capacidade.
        unsafe { MIi_CpuCopy16(source, destination, size) }
    }

    pub(super) fn copy32(source: *const u8, destination: *mut u8, size: u32) {
        // SAFETY: o wrapper valida alinhamento, comprimento e capacidade.
        unsafe { MIi_CpuCopy32(source, destination, size) }
    }

    pub(super) fn copy_fast(source: *const u8, destination: *mut u8, size: u32) {
        // SAFETY: o wrapper valida alinhamento, comprimento e capacidade.
        unsafe { MI_CpuCopyFast(source, destination, size) }
    }

    pub(super) fn fill8(destination: *mut u8, value: u8, size: u32) {
        // SAFETY: o wrapper mantém o slice mutável vivo durante a chamada.
        unsafe { MI_CpuFill8(destination, value, size) }
    }

    pub(super) fn clear8(destination: *mut u8, size: u32) {
        // SAFETY: o wrapper mantém o slice mutável vivo durante a chamada.
        unsafe { MI_CpuClear8(destination, size) }
    }

    pub(super) fn fill16(destination: *mut u8, value: u16, size: u32) {
        // SAFETY: o wrapper valida alinhamento e múltiplo de 2 bytes.
        unsafe { MI_CpuFill16(destination, value, size) }
    }

    pub(super) fn clear16(destination: *mut u8, size: u32) {
        // SAFETY: o wrapper valida alinhamento e múltiplo de 2 bytes.
        unsafe { MI_CpuClear16(destination, size) }
    }

    pub(super) fn fill32(destination: *mut u8, value: u32, size: u32) {
        // SAFETY: o wrapper valida alinhamento e múltiplo de 4 bytes.
        unsafe { MIi_CpuClear32(value, destination, size) }
    }

    pub(super) fn clear32(destination: *mut u8, size: u32) {
        // SAFETY: o wrapper valida alinhamento e múltiplo de 4 bytes.
        unsafe { MIi_CpuClear32(0, destination, size) }
    }

    pub(super) fn fill_fast(destination: *mut u8, value: u32, size: u32) {
        // SAFETY: o wrapper valida alinhamento e múltiplo de 4 bytes.
        unsafe { MI_CpuFillFast(destination, value, size) }
    }

    pub(super) fn clear_fast(destination: *mut u8, size: u32) {
        // SAFETY: o wrapper valida alinhamento e múltiplo de 4 bytes.
        unsafe { MI_CpuClearFast(destination, size) }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        MiMemoryError, cpu_clear_fast, cpu_clear8, cpu_clear16, cpu_clear32, cpu_copy_fast,
        cpu_copy8, cpu_copy16, cpu_copy32, cpu_fill_fast, cpu_fill8, cpu_fill16, cpu_fill32,
        ffi::{mi_decompression_failure_count, mi_get_uncompressed_size, mi_uncompress_lz8},
    };

    #[repr(align(4))]
    struct AlignedBytes([u8; 64]);

    #[test]
    fn nitro_lz8_decodes_literal_stream_and_preserves_destination_tail() {
        // 0x10 = LZ10, decompressed size 3, one flag byte followed by ABC.
        let source = [0x10_u8, 3, 0, 0, 0, b'A', b'B', b'C'];
        let mut destination = [0xCC_u8; 5];

        assert_eq!(mi_get_uncompressed_size(source.as_ptr()), 3);
        mi_uncompress_lz8(source.as_ptr(), destination.as_mut_ptr());

        assert_eq!(destination, [b'A', b'B', b'C', 0xCC, 0xCC]);
    }

    #[test]
    fn nitro_lz8_decodes_back_reference_copy() {
        // Three literal bytes "ABC", then length=3/displacement=3.
        let source = [0x10_u8, 6, 0, 0, 0x10, b'A', b'B', b'C', 0x00, 0x02];
        let mut destination = [0xCC_u8; 8];

        mi_uncompress_lz8(source.as_ptr(), destination.as_mut_ptr());

        assert_eq!(&destination[..6], b"ABCABC");
        assert_eq!(&destination[6..], &[0xCC, 0xCC]);
    }

    #[test]
    fn nitro_lz8_rejects_invalid_header_and_impossible_back_reference_without_partial_write() {
        let invalid_header = [0x11_u8, 3, 0, 0, 0, b'A', b'B', b'C'];
        let impossible_reference = [0x10_u8, 3, 0, 0, 0x80, 0x00, 0x00];
        let mut destination = [0xCC_u8; 4];
        let failures_before = mi_decompression_failure_count();

        mi_uncompress_lz8(invalid_header.as_ptr(), destination.as_mut_ptr());
        assert_eq!(destination, [0xCC; 4]);

        mi_uncompress_lz8(impossible_reference.as_ptr(), destination.as_mut_ptr());
        assert_eq!(destination, [0xCC; 4]);
        assert!(mi_decompression_failure_count() >= failures_before + 2);
    }

    #[test]
    fn copy8_handles_odd_destination_alignment_and_preserves_guards() {
        let source = [1, 2, 3, 4, 5];
        let mut destination = [0xCC; 8];

        cpu_copy8(&source, &mut destination[1..6]).expect("buffers compatíveis");

        assert_eq!(destination, [0xCC, 1, 2, 3, 4, 5, 0xCC, 0xCC]);
    }

    #[test]
    fn copy16_uses_aligned_halfwords() {
        let mut source = AlignedBytes([0; 64]);
        source.0[..8].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let mut destination = AlignedBytes([0xCC; 64]);

        cpu_copy16(&source.0[..8], &mut destination.0[..8]).expect("buffers alinhados");

        assert_eq!(&destination.0[..8], &[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(destination.0[8], 0xCC);
    }

    #[test]
    fn copy32_uses_aligned_words() {
        let mut source = AlignedBytes([0; 64]);
        source.0[..8].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let mut destination = AlignedBytes([0xCC; 64]);

        cpu_copy32(&source.0[..8], &mut destination.0[..8]).expect("buffers alinhados");

        assert_eq!(&destination.0[..8], &[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(destination.0[8], 0xCC);
    }

    #[test]
    fn copy_fast_handles_32_byte_batches_and_word_tail() {
        let mut source = AlignedBytes([0; 64]);
        for (index, byte) in source.0[..36].iter_mut().enumerate() {
            *byte = index as u8;
        }
        let mut destination = AlignedBytes([0xCC; 64]);

        cpu_copy_fast(&source.0[..36], &mut destination.0[..36]).expect("buffers alinhados");

        assert_eq!(&destination.0[..36], &source.0[..36]);
        assert_eq!(destination.0[36], 0xCC);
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
    fn fill16_writes_little_endian_halfwords() {
        let mut destination = AlignedBytes([0xCC; 64]);

        cpu_fill16(&mut destination.0[..8], 0xA1B2).expect("buffer alinhado");

        assert_eq!(
            &destination.0[..8],
            &[0xB2, 0xA1, 0xB2, 0xA1, 0xB2, 0xA1, 0xB2, 0xA1]
        );
        assert_eq!(destination.0[8], 0xCC);
    }

    #[test]
    fn clear16_zeros_complete_halfwords() {
        let mut destination = AlignedBytes([0xCC; 64]);

        cpu_clear16(&mut destination.0[..6]).expect("buffer alinhado");

        assert_eq!(&destination.0[..6], &[0; 6]);
        assert_eq!(destination.0[6], 0xCC);
    }

    #[test]
    fn fill32_writes_little_endian_words() {
        let mut destination = AlignedBytes([0xCC; 64]);

        cpu_fill32(&mut destination.0[..8], 0xA1B2_C3D4).expect("buffer alinhado");

        assert_eq!(
            &destination.0[..8],
            &[0xD4, 0xC3, 0xB2, 0xA1, 0xD4, 0xC3, 0xB2, 0xA1]
        );
        assert_eq!(destination.0[8], 0xCC);
    }

    #[test]
    fn clear32_zeros_only_the_requested_words() {
        let mut destination = AlignedBytes([0xCC; 64]);

        cpu_clear32(&mut destination.0[..8]).expect("buffer alinhado");

        assert_eq!(&destination.0[..8], &[0; 8]);
        assert_eq!(destination.0[8], 0xCC);
    }

    #[test]
    fn fill_fast_handles_batch_and_word_tail() {
        let mut destination = AlignedBytes([0xCC; 64]);

        cpu_fill_fast(&mut destination.0[..36], 0xA1B2_C3D4).expect("buffer alinhado");

        for word in destination.0[..36].as_chunks::<4>().0 {
            assert_eq!(word, &[0xD4, 0xC3, 0xB2, 0xA1]);
        }
        assert_eq!(destination.0[36], 0xCC);
    }

    #[test]
    fn clear_fast_zeros_batch_and_word_tail() {
        let mut destination = AlignedBytes([0xCC; 64]);

        cpu_clear_fast(&mut destination.0[..36]).expect("buffer alinhado");

        assert_eq!(&destination.0[..36], &[0; 36]);
        assert_eq!(destination.0[36], 0xCC);
    }

    #[test]
    fn rejects_invalid_length_and_alignment() {
        let source = AlignedBytes([0x11; 64]);
        let mut destination = AlignedBytes([0xCC; 64]);

        assert_eq!(
            cpu_copy16(&source.0[..3], &mut destination.0[..3]),
            Err(MiMemoryError::InvalidLengthMultiple {
                required_multiple: 2,
                actual: 3
            })
        );
        assert_eq!(
            cpu_fill32(&mut destination.0[..6], 0),
            Err(MiMemoryError::InvalidLengthMultiple {
                required_multiple: 4,
                actual: 6
            })
        );
        assert_eq!(
            cpu_copy_fast(&source.0[1..5], &mut destination.0[..4]),
            Err(MiMemoryError::MisalignedBuffer {
                required_alignment: 4
            })
        );
    }

    #[test]
    fn copy_rejects_a_short_destination_without_writing() {
        let source = [1, 2, 3];
        let mut destination = [0xCC; 2];

        assert_eq!(
            cpu_copy8(&source, &mut destination),
            Err(MiMemoryError::DestinationTooSmall {
                required: 3,
                available: 2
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

        let mut aligned = AlignedBytes([0; 64]);
        cpu_copy16(&[], &mut aligned.0[..0]).expect("cópia vazia válida");
        cpu_copy32(&[], &mut aligned.0[..0]).expect("cópia vazia válida");
        cpu_copy_fast(&[], &mut aligned.0[..0]).expect("cópia vazia válida");
        cpu_fill16(&mut aligned.0[..0], 1).expect("preenchimento vazio válido");
        cpu_clear16(&mut aligned.0[..0]).expect("limpeza vazia válida");
        cpu_fill32(&mut aligned.0[..0], 1).expect("preenchimento vazio válido");
        cpu_clear32(&mut aligned.0[..0]).expect("limpeza vazia válida");
        cpu_fill_fast(&mut aligned.0[..0], 1).expect("preenchimento vazio válido");
        cpu_clear_fast(&mut aligned.0[..0]).expect("limpeza vazia válida");
    }
}
