//! Descompressão limitada do formato RLE Nintendo (assinatura 0x30).
//!
//! O decodificador para exatamente no tamanho declarado pelo cabeçalho,
//! limita a alocação e informa o consumo do fluxo. A assinatura não deve ser
//! usada isoladamente para classificar dados: o chamador precisa identificar
//! previamente o recurso como RLE.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Erros ao interpretar ou expandir um fluxo RLE Nintendo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NintendoRleError {
    /// O buffer não contém bytes suficientes para o cabeçalho.
    TruncatedHeader {
        /// Quantidade real de bytes disponível.
        actual: usize,
        /// Quantidade mínima necessária.
        required: usize,
    },
    /// O byte de assinatura não identifica RLE Nintendo.
    UnsupportedMagic(u8),
    /// O tamanho declarado excede o limite de saída configurado.
    OutputTooLarge {
        /// Tamanho declarado no cabeçalho.
        declared: u32,
        /// Limite configurado pelo chamador.
        maximum: usize,
    },
    /// Faltou um byte para completar um token ou literal.
    TruncatedInput {
        /// Offset em que o próximo byte era esperado.
        offset: usize,
    },
    /// Não foi possível reservar o buffer de saída.
    AllocationFailed {
        /// Tamanho solicitado.
        size: usize,
    },
}

impl Display for NintendoRleError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::TruncatedHeader { actual, required } => write!(
                formatter,
                "cabeçalho RLE truncado: {actual} bytes disponíveis, {required} necessários"
            ),
            Self::UnsupportedMagic(magic) => {
                write!(
                    formatter,
                    "assinatura RLE Nintendo não suportada: {magic:#04x}"
                )
            }
            Self::OutputTooLarge { declared, maximum } => write!(
                formatter,
                "saída RLE declarada de {declared} bytes excede o limite de {maximum}"
            ),
            Self::TruncatedInput { offset } => {
                write!(formatter, "fluxo RLE truncado no offset {offset:#x}")
            }
            Self::AllocationFailed { size } => {
                write!(
                    formatter,
                    "não foi possível reservar {size} bytes para descompressão"
                )
            }
        }
    }
}

impl Error for NintendoRleError {}

/// Resultado da descompressão de um recurso RLE.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NintendoRleOutput {
    bytes: Vec<u8>,
    input_consumed: usize,
    input_size: usize,
}

impl NintendoRleOutput {
    /// Bytes descomprimidos.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Consumo do fluxo comprimido até completar o tamanho declarado.
    #[must_use]
    pub const fn input_consumed(&self) -> usize {
        self.input_consumed
    }

    /// Quantidade de bytes restantes, normalmente alinhamento ou padding.
    #[must_use]
    pub const fn trailing_bytes(&self) -> usize {
        self.input_size - self.input_consumed
    }

    /// Transfere o buffer descomprimido para o chamador.
    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

/// Descomprime um fluxo RLE Nintendo (\`0x30\`) com limite explícito de saída.
///
/// O cabeçalho contém o tamanho descomprimido em 24 bits little-endian. Cada
/// token usa o bit mais alto do controle: valores com esse bit ativo repetem
/// o próximo byte por \`(controle & 0x7F) + 3\` posições; os demais copiam
/// \`(controle & 0x7F) + 1\` bytes literais. O último token é limitado ao tamanho
/// declarado, sem expandir além da capacidade reservada.
///
/// O chamador deve decidir quando aplicar este formato. Um primeiro byte
/// \`0x30\` isolado não comprova que o recurso seja RLE.
pub fn decompress_nintendo_rle(
    input: &[u8],
    maximum_output_size: usize,
) -> Result<NintendoRleOutput, NintendoRleError> {
    if input.len() < 4 {
        return Err(NintendoRleError::TruncatedHeader {
            actual: input.len(),
            required: 4,
        });
    }

    if input[0] != 0x30 {
        return Err(NintendoRleError::UnsupportedMagic(input[0]));
    }

    let declared = read_u24_le(input, 1);
    let output_capacity =
        usize::try_from(declared).map_err(|_| NintendoRleError::OutputTooLarge {
            declared,
            maximum: maximum_output_size,
        })?;
    if output_capacity > maximum_output_size {
        return Err(NintendoRleError::OutputTooLarge {
            declared,
            maximum: maximum_output_size,
        });
    }

    let mut output = Vec::new();
    output
        .try_reserve_exact(output_capacity)
        .map_err(|_| NintendoRleError::AllocationFailed {
            size: output_capacity,
        })?;

    let mut cursor = 4;
    while output.len() < output_capacity {
        let control = read_u8(input, &mut cursor)?;
        let remaining = output_capacity - output.len();

        if control & 0x80 != 0 {
            let value = read_u8(input, &mut cursor)?;
            let run_length = (usize::from(control & 0x7F) + 3).min(remaining);
            output.resize(output.len() + run_length, value);
        } else {
            let literal_length = (usize::from(control & 0x7F) + 1).min(remaining);
            let end = cursor
                .checked_add(literal_length)
                .ok_or(NintendoRleError::TruncatedInput { offset: cursor })?;
            let literals = input
                .get(cursor..end)
                .ok_or(NintendoRleError::TruncatedInput { offset: cursor })?;
            output.extend_from_slice(literals);
            cursor = end;
        }
    }

    Ok(NintendoRleOutput {
        bytes: output,
        input_consumed: cursor,
        input_size: input.len(),
    })
}

fn read_u8(input: &[u8], cursor: &mut usize) -> Result<u8, NintendoRleError> {
    let value = input
        .get(*cursor)
        .copied()
        .ok_or(NintendoRleError::TruncatedInput { offset: *cursor })?;
    *cursor += 1;
    Ok(value)
}

fn read_u24_le(input: &[u8], offset: usize) -> u32 {
    u32::from(input[offset])
        | (u32::from(input[offset + 1]) << 8)
        | (u32::from(input[offset + 2]) << 16)
}

#[cfg(test)]
mod tests {
    use super::{NintendoRleError, decompress_nintendo_rle};

    #[test]
    fn decodes_literal_block() {
        let input = [0x30, 3, 0, 0, 0x02, b'A', b'B', b'C'];
        let output = decompress_nintendo_rle(&input, 1024).expect("RLE literal válido");

        assert_eq!(output.bytes(), b"ABC");
        assert_eq!(output.input_consumed(), input.len());
        assert_eq!(output.trailing_bytes(), 0);
    }

    #[test]
    fn decodes_repeat_block() {
        let input = [0x30, 5, 0, 0, 0x82, b'Z'];
        let output = decompress_nintendo_rle(&input, 1024).expect("RLE repetido válido");

        assert_eq!(output.bytes(), b"ZZZZZ");
        assert_eq!(output.input_consumed(), input.len());
    }

    #[test]
    fn decodes_mixed_blocks() {
        let input = [0x30, 8, 0, 0, 0x02, b'A', b'B', b'C', 0x82, b'Z'];
        let output = decompress_nintendo_rle(&input, 1024).expect("RLE misto válido");

        assert_eq!(output.bytes(), b"ABCZZZZZ");
    }

    #[test]
    fn clips_last_run_to_declared_output_size() {
        let input = [0x30, 4, 0, 0, 0xFF, b'Q'];
        let output = decompress_nintendo_rle(&input, 1024).expect("último token limitado");

        assert_eq!(output.bytes(), b"QQQQ");
        assert_eq!(output.input_consumed(), input.len());
    }

    #[test]
    fn reports_trailing_padding() {
        let input = [0x30, 1, 0, 0, 0x00, b'P', 0xAA, 0xBB];
        let output = decompress_nintendo_rle(&input, 1024).expect("RLE com padding");

        assert_eq!(output.bytes(), b"P");
        assert_eq!(output.input_consumed(), 6);
        assert_eq!(output.trailing_bytes(), 2);
    }

    #[test]
    fn accepts_empty_output_without_reading_tokens() {
        let input = [0x30, 0, 0, 0, 0xFF, b'X'];
        let output = decompress_nintendo_rle(&input, 1024).expect("saída vazia");

        assert!(output.bytes().is_empty());
        assert_eq!(output.input_consumed(), 4);
        assert_eq!(output.trailing_bytes(), 2);
    }

    #[test]
    fn rejects_truncated_header() {
        assert_eq!(
            decompress_nintendo_rle(&[0x30, 1, 0], 1024),
            Err(NintendoRleError::TruncatedHeader {
                actual: 3,
                required: 4
            })
        );
    }

    #[test]
    fn rejects_unknown_magic() {
        assert_eq!(
            decompress_nintendo_rle(&[0x10, 0, 0, 0], 1024),
            Err(NintendoRleError::UnsupportedMagic(0x10))
        );
    }

    #[test]
    fn rejects_output_larger_than_configured_limit() {
        assert!(matches!(
            decompress_nintendo_rle(&[0x30, 0x00, 0x10, 0x00], 1024),
            Err(NintendoRleError::OutputTooLarge {
                declared: 0x001000,
                maximum: 1024
            })
        ));
    }

    #[test]
    fn rejects_truncated_repeat_value() {
        assert_eq!(
            decompress_nintendo_rle(&[0x30, 3, 0, 0, 0x80], 1024),
            Err(NintendoRleError::TruncatedInput { offset: 5 })
        );
    }

    #[test]
    fn rejects_truncated_literal_block() {
        assert_eq!(
            decompress_nintendo_rle(&[0x30, 4, 0, 0, 0x03, b'A', b'B'], 1024),
            Err(NintendoRleError::TruncatedInput { offset: 5 })
        );
    }
}
