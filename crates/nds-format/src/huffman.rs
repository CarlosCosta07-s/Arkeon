//! Descompressão limitada do Huffman do Nintendo DS (4 e 8 bits).
//!
//! A API é explícita: recursos só são decodificados depois que o chamador
//! identifica o formato. O tamanho do cabeçalho é a quantidade de bytes
//! produzidos; na variante de 4 bits, cada byte recebe dois símbolos, com o
//! primeiro símbolo no nibble baixo.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Largura dos símbolos Huffman definida pela assinatura do recurso.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NintendoHuffmanFormat {
    /// Dois símbolos de 4 bits são empacotados em cada byte de saída.
    FourBit,
    /// Cada símbolo Huffman ocupa um byte de saída.
    EightBit,
}

/// Erros ao interpretar ou expandir um fluxo Huffman Nintendo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NintendoHuffmanError {
    /// O buffer não contém o cabeçalho e o tamanho da árvore.
    TruncatedHeader {
        /// Quantidade real de bytes disponíveis.
        actual: usize,
        /// Quantidade mínima de bytes necessária.
        required: usize,
    },
    /// A assinatura não identifica Huffman de 4 ou 8 bits.
    UnsupportedMagic(u8),
    /// O tamanho declarado excede o limite configurado.
    OutputTooLarge {
        /// Tamanho de saída declarado no cabeçalho.
        declared: u32,
        /// Limite definido pelo chamador.
        maximum: usize,
    },
    /// A tabela da árvore termina antes da quantidade declarada.
    TruncatedTree {
        /// Bytes de árvore disponíveis após o cabeçalho.
        actual: usize,
        /// Bytes de árvore exigidos pelo campo de tamanho.
        required: usize,
    },
    /// Um ramo da árvore aponta para um par inexistente.
    InvalidTreeChild {
        /// Índice do par que contém o descritor.
        parent_pair: usize,
        /// Índice calculado para o par filho.
        child_pair: usize,
        /// Quantidade de pares existentes na árvore.
        tree_pairs: usize,
    },
    /// O fluxo de bits não contém uma palavra completa de 32 bits.
    TruncatedBitstream {
        /// Offset em que a próxima palavra era esperada.
        offset: usize,
    },
    /// Não foi possível reservar o buffer de saída.
    AllocationFailed {
        /// Tamanho solicitado.
        size: usize,
    },
}

impl Display for NintendoHuffmanError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::TruncatedHeader { actual, required } => write!(
                formatter,
                "cabeçalho Huffman truncado: {actual} bytes disponíveis, {required} necessários"
            ),
            Self::UnsupportedMagic(magic) => {
                write!(
                    formatter,
                    "assinatura Huffman Nintendo não suportada: {magic:#04x}"
                )
            }
            Self::OutputTooLarge { declared, maximum } => write!(
                formatter,
                "saída Huffman declarada de {declared} bytes excede o limite de {maximum}"
            ),
            Self::TruncatedTree { actual, required } => write!(
                formatter,
                "árvore Huffman truncada: {actual} bytes disponíveis, {required} necessários"
            ),
            Self::InvalidTreeChild {
                parent_pair,
                child_pair,
                tree_pairs,
            } => write!(
                formatter,
                "árvore Huffman inválida: par {parent_pair} aponta para {child_pair}, mas existem {tree_pairs} pares"
            ),
            Self::TruncatedBitstream { offset } => {
                write!(formatter, "fluxo de bits Huffman truncado no offset {offset:#x}")
            }
            Self::AllocationFailed { size } => {
                write!(
                    formatter,
                    "não foi possível reservar {size} bytes para descompressão Huffman"
                )
            }
        }
    }
}

impl Error for NintendoHuffmanError {}

/// Resultado da descompressão de um único recurso Huffman.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NintendoHuffmanOutput {
    format: NintendoHuffmanFormat,
    bytes: Vec<u8>,
    input_consumed: usize,
    input_size: usize,
}

impl NintendoHuffmanOutput {
    /// Variante Huffman interpretada.
    #[must_use]
    pub const fn format(&self) -> NintendoHuffmanFormat {
        self.format
    }

    /// Bytes descomprimidos.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Bytes do fluxo comprimido consumidos, incluindo cabeçalho, árvore,
    /// alinhamento e palavras de bits lidas.
    #[must_use]
    pub const fn input_consumed(&self) -> usize {
        self.input_consumed
    }

    /// Bytes finais não consumidos, normalmente padding do contêiner.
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

/// Descomprime Huffman Nintendo de 4 bits (0x24) ou 8 bits (0x28).
///
/// O cabeçalho contém o tamanho de saída em bytes. A árvore começa no offset
/// 5 e usa pares de bytes; o fluxo de bits começa após o alinhamento seguinte
/// a quatro bytes. As palavras do fluxo são little-endian, mas seus bits são
/// consumidos do mais significativo para o menos significativo.
///
/// A variante de 4 bits gera dois símbolos por byte, primeiro no nibble baixo.
/// A saída nunca ultrapassa `maximum_output_size`. Bytes finais não usados
/// são preservados como informação de padding no resultado.
pub fn decompress_nintendo_huffman(
    input: &[u8],
    maximum_output_size: usize,
) -> Result<NintendoHuffmanOutput, NintendoHuffmanError> {
    if input.len() < 5 {
        return Err(NintendoHuffmanError::TruncatedHeader {
            actual: input.len(),
            required: 5,
        });
    }

    let format = match input[0] {
        0x24 => NintendoHuffmanFormat::FourBit,
        0x28 => NintendoHuffmanFormat::EightBit,
        magic => return Err(NintendoHuffmanError::UnsupportedMagic(magic)),
    };

    let output_size = read_u24_le(input, 1);
    let output_capacity =
        usize::try_from(output_size).map_err(|_| NintendoHuffmanError::OutputTooLarge {
            declared: output_size,
            maximum: maximum_output_size,
        })?;
    if output_capacity > maximum_output_size {
        return Err(NintendoHuffmanError::OutputTooLarge {
            declared: output_size,
            maximum: maximum_output_size,
        });
    }

    let tree_pairs = usize::from(input[4]) + 1;
    let tree_size = tree_pairs * 2;
    let tree_start = 5;
    let tree_end = tree_start + tree_size;
    if input.len() < tree_end {
        return Err(NintendoHuffmanError::TruncatedTree {
            actual: input.len().saturating_sub(tree_start),
            required: tree_size,
        });
    }
    let tree = &input[tree_start..tree_end];

    let mut output = Vec::new();
    output
        .try_reserve_exact(output_capacity)
        .map_err(|_| NintendoHuffmanError::AllocationFailed {
            size: output_capacity,
        })?;

    if output_capacity == 0 {
        return Ok(NintendoHuffmanOutput {
            format,
            bytes: output,
            input_consumed: tree_end,
            input_size: input.len(),
        });
    }

    let bitstream_start = align_up_to_word(tree_end);
    let mut bits = BitReader::new(input, bitstream_start);
    let symbol_count = match format {
        NintendoHuffmanFormat::FourBit => output_capacity * 2,
        NintendoHuffmanFormat::EightBit => output_capacity,
    };

    for symbol_index in 0..symbol_count {
        let symbol = read_symbol(tree, tree_pairs, &mut bits)?;
        match format {
            NintendoHuffmanFormat::FourBit if symbol_index % 2 == 0 => {
                output.push(symbol & 0x0F);
            }
            NintendoHuffmanFormat::FourBit => {
                let last = output
                    .last_mut()
                    .expect("um símbolo ímpar sempre sucede um nibble baixo");
                *last |= (symbol & 0x0F) << 4;
            }
            NintendoHuffmanFormat::EightBit => output.push(symbol),
        }
    }

    Ok(NintendoHuffmanOutput {
        format,
        bytes: output,
        input_consumed: bits.input_consumed(),
        input_size: input.len(),
    })
}

fn read_symbol(
    tree: &[u8],
    tree_pairs: usize,
    bits: &mut BitReader<'_>,
) -> Result<u8, NintendoHuffmanError> {
    let mut pair_index = 0_usize;

    loop {
        let pair_offset = pair_index * 2;
        let left_descriptor = tree[pair_offset];
        let right_descriptor = tree[pair_offset + 1];
        let bit = bits.read_bit()?;

        let (descriptor, is_leaf) = if bit == 0 {
            (left_descriptor, left_descriptor & 0x80 != 0)
        } else {
            // As duas flags de folha ficam no descritor esquerdo do par:
            // bit 7 marca o ramo esquerdo e bit 6 o ramo direito.
            (
                right_descriptor,
                left_descriptor & 0x40 != 0,
            )
        };

        let child_pair = pair_index + 1 + usize::from(descriptor & 0x3F);
        if child_pair >= tree_pairs {
            return Err(NintendoHuffmanError::InvalidTreeChild {
                parent_pair: pair_index,
                child_pair,
                tree_pairs,
            });
        }

        if is_leaf {
            return Ok(tree[child_pair * 2]);
        }

        // O deslocamento é relativo ao par seguinte, portanto cada passo
        // avança na árvore. Um ramo interno fora da tabela foi rejeitado acima.
        pair_index = child_pair;
    }
}

struct BitReader<'a> {
    input: &'a [u8],
    cursor: usize,
    word: u32,
    remaining_bits: u8,
}

impl<'a> BitReader<'a> {
    const fn new(input: &'a [u8], cursor: usize) -> Self {
        Self {
            input,
            cursor,
            word: 0,
            remaining_bits: 0,
        }
    }

    fn read_bit(&mut self) -> Result<u8, NintendoHuffmanError> {
        if self.remaining_bits == 0 {
            let end = self.cursor.saturating_add(4);
            let bytes = self.input.get(self.cursor..end).ok_or(
                NintendoHuffmanError::TruncatedBitstream {
                    offset: self.cursor,
                },
            )?;
            self.word = u32::from_le_bytes([
                bytes[0], bytes[1], bytes[2], bytes[3],
            ]);
            self.cursor = end;
            self.remaining_bits = 32;
        }

        let bit = (self.word >> 31) as u8;
        self.word <<= 1;
        self.remaining_bits -= 1;
        Ok(bit)
    }

    const fn input_consumed(&self) -> usize {
        self.cursor
    }
}

const fn align_up_to_word(value: usize) -> usize {
    (value + 3) & !3
}

fn read_u24_le(input: &[u8], offset: usize) -> u32 {
    u32::from(input[offset])
        | (u32::from(input[offset + 1]) << 8)
        | (u32::from(input[offset + 2]) << 16)
}

#[cfg(test)]
mod tests {
    use super::{
        NintendoHuffmanError, NintendoHuffmanFormat, decompress_nintendo_huffman,
    };

    fn eight_bit_fixture() -> Vec<u8> {
        let mut input = vec![
            0x28, 2, 0, 0, 3, // magic, two output bytes, four node pairs
            0x81, 0x00, // root: left is leaf, right is internal
            0xC0, 0x01, // internal node: both children are leaves
            0x41, 0x00, // leaf symbol 'A'
            0x42, 0x00, // leaf symbol 'B'
            0x00, 0x00, 0x00, // alignment to the next 32-bit word
            0x00, 0x00, 0x00, 0xA0, // bits 1,0,1 -> 'A','B'
        ];
        input
    }

    #[test]
    fn decodes_eight_bit_symbols_from_little_endian_words_msb_first() {
        let input = eight_bit_fixture();
        let output = decompress_nintendo_huffman(&input, 1024).expect("Huffman 8-bit válido");

        assert_eq!(output.format(), NintendoHuffmanFormat::EightBit);
        assert_eq!(output.bytes(), b"AB");
        assert_eq!(output.input_consumed(), input.len());
        assert_eq!(output.trailing_bytes(), 0);
    }

    #[test]
    fn decodes_four_bit_symbols_with_low_nibble_first() {
        let input = [
            0x24, 1, 0, 0, 3, // magic, one output byte, four node pairs
            0xC1, 0x02, // root: both children are leaves
            0x00, 0x00, // unused pair
            0x03, 0x00, // first symbol: low nibble 3
            0x0A, 0x00, // second symbol: high nibble A
            0x00, 0x00, 0x00, // alignment
            0x00, 0x00, 0x00, 0x40, // bits 0,1
        ];
        let output = decompress_nintendo_huffman(&input, 1024).expect("Huffman 4-bit válido");

        assert_eq!(output.format(), NintendoHuffmanFormat::FourBit);
        assert_eq!(output.bytes(), &[0xA3]);
    }

    #[test]
    fn reports_trailing_padding_after_the_last_word() {
        let mut input = eight_bit_fixture();
        input.push(0xEE);
        let output = decompress_nintendo_huffman(&input, 1024).expect("Huffman com padding");

        assert_eq!(output.bytes(), b"AB");
        assert_eq!(output.input_consumed(), 20);
        assert_eq!(output.trailing_bytes(), 1);
    }

    #[test]
    fn rejects_output_larger_than_configured_limit() {
        let input = [0x28, 3, 0, 0, 0, 0, 0];
        assert!(matches!(
            decompress_nintendo_huffman(&input, 2),
            Err(NintendoHuffmanError::OutputTooLarge {
                declared: 3,
                maximum: 2
            })
        ));
    }

    #[test]
    fn rejects_truncated_header() {
        assert_eq!(
            decompress_nintendo_huffman(&[0x28, 1, 0, 0], 1024),
            Err(NintendoHuffmanError::TruncatedHeader {
                actual: 4,
                required: 5
            })
        );
    }

    #[test]
    fn rejects_truncated_tree() {
        assert_eq!(
            decompress_nintendo_huffman(&[0x28, 1, 0, 0, 2, 0], 1024),
            Err(NintendoHuffmanError::TruncatedTree {
                actual: 1,
                required: 6
            })
        );
    }

    #[test]
    fn rejects_child_offsets_outside_the_tree() {
        let input = [
            0x28, 1, 0, 0, 0, // one node pair
            0xBF, 0x00, // left child points beyond the one-pair tree
            0x00, // alignment
            0x00, 0x00, 0x00, 0x00,
        ];
        assert!(matches!(
            decompress_nintendo_huffman(&input, 1024),
            Err(NintendoHuffmanError::InvalidTreeChild {
                parent_pair: 0,
                child_pair: 64,
                tree_pairs: 1
            })
        ));
    }

    #[test]
    fn rejects_truncated_bitstream() {
        let mut input = eight_bit_fixture();
        input.truncate(16);
        assert_eq!(
            decompress_nintendo_huffman(&input, 1024),
            Err(NintendoHuffmanError::TruncatedBitstream { offset: 16 })
        );
    }

    #[test]
    fn rejects_unknown_magic() {
        assert_eq!(
            decompress_nintendo_huffman(&[0x30, 0, 0, 0, 0], 1024),
            Err(NintendoHuffmanError::UnsupportedMagic(0x30))
        );
    }

    #[test]
    fn accepts_empty_output_without_reading_a_bitstream() {
        let input = [0x28, 0, 0, 0, 0, 0x00, 0x00];
        let output = decompress_nintendo_huffman(&input, 0).expect("saída vazia válida");

        assert!(output.bytes().is_empty());
        assert_eq!(output.input_consumed(), 7);
    }
}
