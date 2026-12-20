//! Descompressão limitada dos formatos LZ10 e LZ11 usados em recursos Nitro.
//!
//! A API é explícita: o chamador escolhe executar a descompressão sobre um
//! recurso que já identificou como LZ. O byte inicial, sozinho, não é uma
//! identificação suficiente porque dados não comprimidos podem coincidir
//! com os valores de assinatura.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Variante do formato LZ Nintendo identificada no cabeçalho.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NintendoLzFormat {
    /// LZ10, assinatura 0x10 e referências de dois bytes.
    Lz10,
    /// LZ11, assinatura 0x11 e referências de dois, três ou quatro bytes.
    Lz11,
}

/// Erros ao interpretar ou expandir um fluxo LZ Nintendo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NintendoLzError {
    /// O buffer não contém bytes suficientes para o cabeçalho.
    TruncatedHeader {
        /// Quantidade real de bytes disponível.
        actual: usize,
        /// Quantidade mínima necessária.
        required: usize,
    },
    /// O byte de assinatura não identifica LZ10 nem LZ11.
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
    /// Uma referência tenta copiar bytes anteriores ao início da saída.
    InvalidBackReference {
        /// Distância indicada pelo fluxo.
        distance: usize,
        /// Quantidade de bytes produzidos até o erro.
        produced: usize,
    },
    /// Não foi possível reservar o buffer de saída.
    AllocationFailed {
        /// Tamanho solicitado.
        size: usize,
    },
}

impl Display for NintendoLzError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::TruncatedHeader { actual, required } => write!(
                formatter,
                "cabeçalho LZ truncado: {actual} bytes disponíveis, {required} necessários"
            ),
            Self::UnsupportedMagic(magic) => {
                write!(
                    formatter,
                    "assinatura LZ Nintendo não suportada: {magic:#04x}"
                )
            }
            Self::OutputTooLarge { declared, maximum } => write!(
                formatter,
                "saída LZ declarada de {declared} bytes excede o limite de {maximum}"
            ),
            Self::TruncatedInput { offset } => {
                write!(formatter, "fluxo LZ truncado no offset {offset:#x}")
            }
            Self::InvalidBackReference { distance, produced } => write!(
                formatter,
                "referência LZ inválida: distância {distance}, apenas {produced} bytes produzidos"
            ),
            Self::AllocationFailed { size } => {
                write!(
                    formatter,
                    "não foi possível reservar {size} bytes para descompressão"
                )
            }
        }
    }
}

impl Error for NintendoLzError {}

/// Resultado da descompressão de um único recurso.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NintendoLzOutput {
    format: NintendoLzFormat,
    bytes: Vec<u8>,
    input_consumed: usize,
    input_size: usize,
}

impl NintendoLzOutput {
    /// Formato LZ que foi interpretado.
    #[must_use]
    pub const fn format(&self) -> NintendoLzFormat {
        self.format
    }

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

/// Descomprime um fluxo Nintendo LZ10/LZ11 com limite explícito de saída.
///
/// LZ10 usa assinatura 0x10. LZ11 usa assinatura 0x11 e pode armazenar
/// o tamanho de saída em 32 bits adicionais quando os 24 bits do cabeçalho
/// forem zero. A saída nunca ultrapassa o limite configurado.
///
/// O decodificador para exatamente no tamanho declarado e informa quantos
/// bytes consumiu; bytes finais podem ser padding do recurso ou do NARC.
pub fn decompress_nintendo_lz(
    input: &[u8],
    maximum_output_size: usize,
) -> Result<NintendoLzOutput, NintendoLzError> {
    if input.len() < 4 {
        return Err(NintendoLzError::TruncatedHeader {
            actual: input.len(),
            required: 4,
        });
    }

    let format = match input[0] {
        0x10 => NintendoLzFormat::Lz10,
        0x11 => NintendoLzFormat::Lz11,
        magic => return Err(NintendoLzError::UnsupportedMagic(magic)),
    };

    let mut cursor = 4;
    let mut output_size = read_u24_le(input, 1);

    if format == NintendoLzFormat::Lz11 && output_size == 0 {
        if input.len() < 8 {
            return Err(NintendoLzError::TruncatedHeader {
                actual: input.len(),
                required: 8,
            });
        }
        output_size = read_u32_le(input, 4);
        cursor = 8;
    }

    let output_capacity =
        usize::try_from(output_size).map_err(|_| NintendoLzError::OutputTooLarge {
            declared: output_size,
            maximum: maximum_output_size,
        })?;
    if output_capacity > maximum_output_size {
        return Err(NintendoLzError::OutputTooLarge {
            declared: output_size,
            maximum: maximum_output_size,
        });
    }

    let mut output = Vec::new();
    output
        .try_reserve_exact(output_capacity)
        .map_err(|_| NintendoLzError::AllocationFailed {
            size: output_capacity,
        })?;

    while output.len() < output_capacity {
        let flags = read_u8(input, &mut cursor)?;
        for bit in (0..8).rev() {
            if output.len() >= output_capacity {
                break;
            }

            if flags & (1 << bit) == 0 {
                output.push(read_u8(input, &mut cursor)?);
                continue;
            }

            let (length, distance) = match format {
                NintendoLzFormat::Lz10 => read_lz10_reference(input, &mut cursor)?,
                NintendoLzFormat::Lz11 => read_lz11_reference(input, &mut cursor)?,
            };

            copy_back_reference(&mut output, length, distance, output_capacity)?;
        }
    }

    Ok(NintendoLzOutput {
        format,
        bytes: output,
        input_consumed: cursor,
        input_size: input.len(),
    })
}

fn read_lz10_reference(
    input: &[u8],
    cursor: &mut usize,
) -> Result<(usize, usize), NintendoLzError> {
    let first = read_u8(input, cursor)?;
    let second = read_u8(input, cursor)?;
    let length = usize::from(first >> 4) + 3;
    let distance = (usize::from(first & 0x0F) << 8) | usize::from(second);
    Ok((length, distance + 1))
}

fn read_lz11_reference(
    input: &[u8],
    cursor: &mut usize,
) -> Result<(usize, usize), NintendoLzError> {
    let first = read_u8(input, cursor)?;
    let mode = first >> 4;

    match mode {
        0 => {
            let second = read_u8(input, cursor)?;
            let third = read_u8(input, cursor)?;
            let length = ((usize::from(first & 0x0F) << 4) | usize::from(second >> 4)) + 0x11;
            let distance = (usize::from(second & 0x0F) << 8) | usize::from(third);
            Ok((length, distance + 1))
        }
        1 => {
            let second = read_u8(input, cursor)?;
            let third = read_u8(input, cursor)?;
            let fourth = read_u8(input, cursor)?;
            let length = ((usize::from(first & 0x0F) << 12)
                | (usize::from(second) << 4)
                | usize::from(third >> 4))
                + 0x111;
            let distance = (usize::from(third & 0x0F) << 8) | usize::from(fourth);
            Ok((length, distance + 1))
        }
        _ => {
            let second = read_u8(input, cursor)?;
            let length = usize::from(mode) + 1;
            let distance = (usize::from(first & 0x0F) << 8) | usize::from(second);
            Ok((length, distance + 1))
        }
    }
}

fn copy_back_reference(
    output: &mut Vec<u8>,
    length: usize,
    distance: usize,
    output_capacity: usize,
) -> Result<(), NintendoLzError> {
    if distance == 0 || distance > output.len() {
        return Err(NintendoLzError::InvalidBackReference {
            distance,
            produced: output.len(),
        });
    }

    let copy_length = length.min(output_capacity - output.len());
    for _ in 0..copy_length {
        let value = output[output.len() - distance];
        output.push(value);
    }
    Ok(())
}

fn read_u8(input: &[u8], cursor: &mut usize) -> Result<u8, NintendoLzError> {
    let value = input
        .get(*cursor)
        .copied()
        .ok_or(NintendoLzError::TruncatedInput { offset: *cursor })?;
    *cursor += 1;
    Ok(value)
}

fn read_u24_le(input: &[u8], offset: usize) -> u32 {
    u32::from(input[offset])
        | (u32::from(input[offset + 1]) << 8)
        | (u32::from(input[offset + 2]) << 16)
}

fn read_u32_le(input: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        input[offset],
        input[offset + 1],
        input[offset + 2],
        input[offset + 3],
    ])
}

#[cfg(test)]
mod tests {
    use super::{NintendoLzError, NintendoLzFormat, decompress_nintendo_lz};

    #[test]
    fn decodes_lz10_literals() {
        let input = [0x10, 4, 0, 0, 0x00, b'T', b'E', b'S', b'T'];
        let output = decompress_nintendo_lz(&input, 1024).expect("LZ10 válido");

        assert_eq!(output.format(), NintendoLzFormat::Lz10);
        assert_eq!(output.bytes(), b"TEST");
        assert_eq!(output.input_consumed(), input.len());
        assert_eq!(output.trailing_bytes(), 0);
    }

    #[test]
    fn decodes_lz10_overlapping_back_reference() {
        let input = [0x10, 9, 0, 0, 0x10, b'A', b'B', b'C', 0x30, 0x02];
        let output = decompress_nintendo_lz(&input, 1024).expect("LZ10 com repetição");

        assert_eq!(output.bytes(), b"ABCABCABC");
    }

    #[test]
    fn reports_lz10_padding_after_declared_output() {
        let input = [0x10, 4, 0, 0, 0x00, b'T', b'E', b'S', b'T', 0x00, 0x00];
        let output = decompress_nintendo_lz(&input, 1024).expect("LZ10 alinhado");

        assert_eq!(output.bytes(), b"TEST");
        assert_eq!(output.input_consumed(), 9);
        assert_eq!(output.trailing_bytes(), 2);
    }

    #[test]
    fn decodes_lz11_short_back_reference() {
        let input = [0x11, 4, 0, 0, 0x40, b'A', 0x20, 0x00];
        let output = decompress_nintendo_lz(&input, 1024).expect("LZ11 curto");

        assert_eq!(output.format(), NintendoLzFormat::Lz11);
        assert_eq!(output.bytes(), b"AAAA");
    }

    #[test]
    fn decodes_lz11_three_byte_back_reference() {
        let input = [0x11, 18, 0, 0, 0x40, b'B', 0x00, 0x00, 0x00];
        let output = decompress_nintendo_lz(&input, 1024).expect("LZ11 de três bytes");

        assert_eq!(output.bytes(), vec![b'B'; 18]);
    }

    #[test]
    fn decodes_lz11_four_byte_back_reference() {
        let input = [0x11, 0x12, 0x01, 0x00, 0x40, b'C', 0x10, 0x00, 0x00, 0x00];
        let output = decompress_nintendo_lz(&input, 1024).expect("LZ11 de quatro bytes");

        assert_eq!(output.bytes(), vec![b'C'; 274]);
    }

    #[test]
    fn decodes_lz11_extended_size_header() {
        let input = [0x11, 0, 0, 0, 4, 0, 0, 0, 0x00, b'D', b'A', b'T', b'A'];
        let output = decompress_nintendo_lz(&input, 1024).expect("LZ11 com tamanho estendido");

        assert_eq!(output.bytes(), b"DATA");
        assert_eq!(output.input_consumed(), input.len());
    }

    #[test]
    fn rejects_output_larger_than_configured_limit() {
        let input = [0x10, 0x00, 0x10, 0x00];
        assert!(matches!(
            decompress_nintendo_lz(&input, 1024),
            Err(NintendoLzError::OutputTooLarge {
                declared: 0x001000,
                maximum: 1024
            })
        ));
    }

    #[test]
    fn rejects_invalid_back_reference() {
        let input = [0x10, 3, 0, 0, 0x80, 0x00, 0x00];
        assert!(matches!(
            decompress_nintendo_lz(&input, 1024),
            Err(NintendoLzError::InvalidBackReference {
                distance: 1,
                produced: 0
            })
        ));
    }

    #[test]
    fn rejects_truncated_literal_stream() {
        let input = [0x10, 1, 0, 0, 0x00];
        assert!(matches!(
            decompress_nintendo_lz(&input, 1024),
            Err(NintendoLzError::TruncatedInput { offset: 5 })
        ));
    }

    #[test]
    fn rejects_unknown_magic() {
        let input = [0x30, 0, 0, 0];
        assert_eq!(
            decompress_nintendo_lz(&input, 1024),
            Err(NintendoLzError::UnsupportedMagic(0x30))
        );
    }
}
