//! Descompressão BLZ (Nintendo backward LZ) usada em código e overlays NDS.
//!
//! O fluxo é lido do fim para o começo. O decodificador valida o trailer e
//! limita a saída antes de alocar memória; ele não executa nem mapeia código.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Tamanho máximo da cauda de dados anexados que o detector de trailer reconhece.
pub const MAX_BLZ_APPENDED_DATA: usize = 28;

/// Erros ao interpretar ou expandir um fluxo BLZ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NintendoBlzError {
    /// O fluxo não contém um trailer BLZ reconhecível.
    FooterNotFound,
    /// O comprimento comprimido é menor que o próprio cabeçalho.
    HeaderLongerThanCompressedRegion {
        /// Comprimento informado para a região comprimida.
        compressed_length: usize,
        /// Comprimento informado para o cabeçalho.
        header_length: usize,
    },
    /// O trailer informa uma região comprimida maior que o payload disponível.
    CompressedRegionOutOfBounds {
        /// Comprimento comprimido indicado pelo trailer.
        compressed_length: usize,
        /// Payload disponível antes dos dados anexados.
        payload_length: usize,
    },
    /// A soma do tamanho de entrada e da expansão excede usize.
    OutputSizeOverflow,
    /// A saída expandida excede o limite informado pelo chamador.
    OutputTooLarge {
        /// Tamanho final solicitado.
        requested: usize,
        /// Limite máximo permitido.
        maximum: usize,
    },
    /// Não há bytes suficientes na região comprimida para completar uma unidade.
    TruncatedInput {
        /// Quantidade de bytes consumidos da direita para a esquerda.
        consumed: usize,
    },
    /// Uma referência exige bytes anteriores ao início já produzido.
    InvalidBackReference {
        /// Distância codificada pela referência.
        distance: usize,
        /// Quantidade de bytes já produzidos na região reversa.
        produced: usize,
    },
    /// Uma referência produziria mais bytes que a região de saída restante.
    OutputOverrun {
        /// Comprimento da referência.
        length: usize,
        /// Capacidade restante.
        remaining: usize,
    },
    /// Não foi possível reservar o buffer de saída.
    AllocationFailed {
        /// Tamanho solicitado.
        size: usize,
    },
}

impl Display for NintendoBlzError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::FooterNotFound => formatter.write_str("trailer BLZ não encontrado"),
            Self::HeaderLongerThanCompressedRegion {
                compressed_length,
                header_length,
            } => write!(
                formatter,
                "cabeçalho BLZ de {header_length} bytes excede a região comprimida de {compressed_length} bytes"
            ),
            Self::CompressedRegionOutOfBounds {
                compressed_length,
                payload_length,
            } => write!(
                formatter,
                "região BLZ de {compressed_length} bytes excede o payload de {payload_length} bytes"
            ),
            Self::OutputSizeOverflow => {
                formatter.write_str("tamanho expandido BLZ excede o intervalo de usize")
            }
            Self::OutputTooLarge { requested, maximum } => write!(
                formatter,
                "saída BLZ de {requested} bytes excede o limite de {maximum}"
            ),
            Self::TruncatedInput { consumed } => write!(
                formatter,
                "fluxo BLZ truncado após consumir {consumed} bytes da direita para a esquerda"
            ),
            Self::InvalidBackReference { distance, produced } => write!(
                formatter,
                "referência BLZ inválida: distância {distance}, apenas {produced} bytes produzidos"
            ),
            Self::OutputOverrun { length, remaining } => write!(
                formatter,
                "referência BLZ de {length} bytes excede os {remaining} bytes restantes"
            ),
            Self::AllocationFailed { size } => {
                write!(formatter, "não foi possível reservar {size} bytes para BLZ")
            }
        }
    }
}

impl Error for NintendoBlzError {}

/// Resultado de uma tentativa de descompressão BLZ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NintendoBlzOutput {
    bytes: Vec<u8>,
    was_compressed: bool,
    passthrough_length: usize,
    compressed_length: usize,
    header_length: usize,
    appended_data_length: usize,
    compressed_bytes_consumed: usize,
}

impl NintendoBlzOutput {
    /// Bytes finais; prefixo e dados anexados são preservados.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Informa se o trailer declarou uma expansão BLZ efetiva.
    #[must_use]
    pub const fn was_compressed(&self) -> bool {
        self.was_compressed
    }

    /// Quantidade de bytes do início copiada sem descompressão.
    #[must_use]
    pub const fn passthrough_length(&self) -> usize {
        self.passthrough_length
    }

    /// Comprimento comprimido informado no trailer, incluindo o cabeçalho.
    #[must_use]
    pub const fn compressed_length(&self) -> usize {
        self.compressed_length
    }

    /// Comprimento total do cabeçalho/trailer final.
    #[must_use]
    pub const fn header_length(&self) -> usize {
        self.header_length
    }

    /// Quantidade de bytes finais preservados após o payload BLZ.
    #[must_use]
    pub const fn appended_data_length(&self) -> usize {
        self.appended_data_length
    }

    /// Quantidade de bytes do fluxo BLZ consumidos pelo decodificador reverso.
    #[must_use]
    pub const fn compressed_bytes_consumed(&self) -> usize {
        self.compressed_bytes_consumed
    }

    /// Transfere o buffer final para o chamador.
    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

#[derive(Debug, Clone, Copy)]
struct BlzFooter {
    payload_length: usize,
    compressed_length: usize,
    header_length: usize,
    extra_size: usize,
    appended_length: usize,
}

/// Expande um fluxo BLZ com limite explícito para o tamanho final.
///
/// O trailer é procurado no fim do arquivo ou até 28 bytes antes do fim,
/// em incrementos de quatro bytes. Se o tamanho extra for zero, o fluxo é
/// devolvido sem alteração. Prefixo não comprimido e dados anexados são
/// preservados. Referências reversas que excedam a distância já produzida
/// usam a distância de compatibilidade 2 quando ao menos dois bytes existem;
/// antes disso, são rejeitadas.
pub fn decompress_nintendo_blz(
    input: &[u8],
    maximum_output_size: usize,
) -> Result<NintendoBlzOutput, NintendoBlzError> {
    let footer = find_footer(input)?;
    if footer.extra_size == 0 {
        if input.len() > maximum_output_size {
            return Err(NintendoBlzError::OutputTooLarge {
                requested: input.len(),
                maximum: maximum_output_size,
            });
        }
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(input.len())
            .map_err(|_| NintendoBlzError::AllocationFailed { size: input.len() })?;
        bytes.extend_from_slice(input);
        return Ok(NintendoBlzOutput {
            bytes,
            was_compressed: false,
            passthrough_length: input.len(),
            compressed_length: footer.compressed_length,
            header_length: footer.header_length,
            appended_data_length: footer.appended_length,
            compressed_bytes_consumed: 0,
        });
    }

    if footer.compressed_length > footer.payload_length {
        return Err(NintendoBlzError::CompressedRegionOutOfBounds {
            compressed_length: footer.compressed_length,
            payload_length: footer.payload_length,
        });
    }
    if footer.header_length > footer.compressed_length {
        return Err(NintendoBlzError::HeaderLongerThanCompressedRegion {
            compressed_length: footer.compressed_length,
            header_length: footer.header_length,
        });
    }

    let output_payload_length = footer
        .payload_length
        .checked_add(footer.extra_size)
        .ok_or(NintendoBlzError::OutputSizeOverflow)?;
    let output_length = output_payload_length
        .checked_add(footer.appended_length)
        .ok_or(NintendoBlzError::OutputSizeOverflow)?;
    if output_length > maximum_output_size {
        return Err(NintendoBlzError::OutputTooLarge {
            requested: output_length,
            maximum: maximum_output_size,
        });
    }

    let passthrough_length = footer.payload_length - footer.compressed_length;
    let compressed_data_start = passthrough_length;
    let compressed_data_end = footer.payload_length - footer.header_length;
    let decoded_tail_length = output_payload_length - passthrough_length;

    let mut output = Vec::new();
    output
        .try_reserve_exact(output_length)
        .map_err(|_| NintendoBlzError::AllocationFailed {
            size: output_length,
        })?;
    output.resize(output_length, 0);

    output[..passthrough_length].copy_from_slice(&input[..passthrough_length]);
    output[output_payload_length..].copy_from_slice(&input[footer.payload_length..]);

    let mut read_cursor = compressed_data_end;
    let mut produced = 0_usize;
    let mut flags = 0_u8;
    let mut mask = 0_u8;

    while produced < decoded_tail_length {
        if mask == 0 {
            flags = read_reverse_byte(input, &mut read_cursor, compressed_data_start)?;
            mask = 0x80;
        }

        let is_reference = flags & mask != 0;
        mask >>= 1;

        if is_reference {
            let first = read_reverse_byte(input, &mut read_cursor, compressed_data_start)?;
            let second = read_reverse_byte(input, &mut read_cursor, compressed_data_start)?;
            let length = usize::from(first >> 4) + 3;
            let encoded_distance =
                ((usize::from(first & 0x0F) << 8) | usize::from(second)) + 3;

            let distance = if encoded_distance > produced {
                if produced < 2 {
                    return Err(NintendoBlzError::InvalidBackReference {
                        distance: encoded_distance,
                        produced,
                    });
                }
                2
            } else {
                encoded_distance
            };

            let remaining = decoded_tail_length - produced;
            if length > remaining {
                return Err(NintendoBlzError::OutputOverrun { length, remaining });
            }

            for _ in 0..length {
                let source_offset = produced - distance;
                let source_index = output_payload_length - 1 - source_offset;
                let destination_index = output_payload_length - 1 - produced;
                output[destination_index] = output[source_index];
                produced += 1;
            }
        } else {
            let literal = read_reverse_byte(input, &mut read_cursor, compressed_data_start)?;
            let destination_index = output_payload_length - 1 - produced;
            output[destination_index] = literal;
            produced += 1;
        }
    }

    Ok(NintendoBlzOutput {
        bytes: output,
        was_compressed: true,
        passthrough_length,
        compressed_length: footer.compressed_length,
        header_length: footer.header_length,
        appended_data_length: footer.appended_length,
        compressed_bytes_consumed: compressed_data_end - read_cursor,
    })
}

fn find_footer(input: &[u8]) -> Result<BlzFooter, NintendoBlzError> {
    for appended_length in (0..=MAX_BLZ_APPENDED_DATA).step_by(4) {
        let Some(payload_length) = input.len().checked_sub(appended_length) else {
            continue;
        };
        if payload_length < 8 {
            continue;
        }

        let footer_offset = payload_length - 8;
        let packed = read_u32_le(input, footer_offset);
        let extra_size = read_u32_le(input, footer_offset + 4) as usize;
        let header_length = (packed >> 24) as usize;
        let compressed_length = (packed & 0x00FF_FFFF) as usize;

        if header_length < 8 || header_length > payload_length {
            continue;
        }

        let padding_start = payload_length - header_length;
        if input[padding_start..footer_offset]
            .iter()
            .any(|byte| *byte != 0xFF)
        {
            continue;
        }

        if compressed_length > payload_length && extra_size != 0 {
            return Err(NintendoBlzError::CompressedRegionOutOfBounds {
                compressed_length,
                payload_length,
            });
        }
        if extra_size != 0 && compressed_length < header_length {
            return Err(NintendoBlzError::HeaderLongerThanCompressedRegion {
                compressed_length,
                header_length,
            });
        }

        return Ok(BlzFooter {
            payload_length,
            compressed_length,
            header_length,
            extra_size,
            appended_length,
        });
    }

    Err(NintendoBlzError::FooterNotFound)
}

fn read_reverse_byte(
    input: &[u8],
    cursor: &mut usize,
    lower_bound: usize,
) -> Result<u8, NintendoBlzError> {
    if *cursor <= lower_bound {
        return Err(NintendoBlzError::TruncatedInput {
            consumed: input.len().saturating_sub(*cursor),
        });
    }
    *cursor -= 1;
    Ok(input[*cursor])
}

fn read_u32_le(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

#[cfg(test)]
mod tests {
    use super::{NintendoBlzError, decompress_nintendo_blz};

    fn make_repeat_stream(
        prefix: &[u8],
        appended: &[u8],
        extra_size: u32,
    ) -> Vec<u8> {
        let compressed_data = [0x00, 0xF0, b'A', b'A', 0x20];
        let compressed_length = u32::try_from(compressed_data.len() + 8).unwrap();
        let mut bytes = prefix.to_vec();
        bytes.extend_from_slice(&compressed_data);
        bytes.extend_from_slice(&((8_u32 << 24) | compressed_length).to_le_bytes());
        bytes.extend_from_slice(&extra_size.to_le_bytes());
        bytes.extend_from_slice(appended);
        bytes
    }

    #[test]
    fn decodes_backward_stream_with_passthrough_prefix() {
        let prefix = b"ROM";
        let input = make_repeat_stream(prefix, &[], 7);
        let output = decompress_nintendo_blz(&input, 1024).expect("BLZ repetitivo");

        let mut expected = prefix.to_vec();
        expected.extend_from_slice(&[b'A'; 20]);
        assert_eq!(output.bytes(), expected);
        assert!(output.was_compressed());
        assert_eq!(output.passthrough_length(), 3);
        assert_eq!(output.compressed_length(), 13);
        assert_eq!(output.header_length(), 8);
        assert_eq!(output.compressed_bytes_consumed(), 5);
    }

    #[test]
    fn preserves_appended_data_after_the_expanded_payload() {
        let appended = b"TAIL";
        let input = make_repeat_stream(b"ROM", appended, 7);
        let output = decompress_nintendo_blz(&input, 1024).expect("BLZ com dados anexados");

        let mut expected = b"ROM".to_vec();
        expected.extend_from_slice(&[b'A'; 20]);
        expected.extend_from_slice(appended);
        assert_eq!(output.bytes(), expected);
        assert_eq!(output.appended_data_length(), appended.len());
    }

    #[test]
    fn returns_unmodified_data_when_extra_size_is_zero() {
        let input = make_repeat_stream(b"", &[], 0);
        let output = decompress_nintendo_blz(&input, 1024).expect("BLZ sem expansão");
        assert_eq!(output.bytes(), input);
        assert!(!output.was_compressed());
    }

    #[test]
    fn enforces_the_output_limit_before_allocating() {
        let input = make_repeat_stream(b"", &[], 7);
        assert_eq!(
            decompress_nintendo_blz(&input, 19),
            Err(NintendoBlzError::OutputTooLarge {
                requested: 20,
                maximum: 19,
            })
        );
    }

    #[test]
    fn rejects_a_reference_before_any_output_was_produced() {
        let compressed_data = [0x00, 0xF0, 0x80];
        let compressed_length = u32::try_from(compressed_data.len() + 8).unwrap();
        let mut input = compressed_data.to_vec();
        input.extend_from_slice(&((8_u32 << 24) | compressed_length).to_le_bytes());
        input.extend_from_slice(&3_u32.to_le_bytes());

        assert!(matches!(
            decompress_nintendo_blz(&input, 1024),
            Err(NintendoBlzError::InvalidBackReference {
                distance: 3,
                produced: 0
            })
        ));
    }

    #[test]
    fn decodes_header_padding_before_the_eight_byte_footer() {
        let prefix = b"ROM";
        let compressed_data = [0x00, 0xF0, b'A', b'A', 0x20];
        let header_length = 12_u32;
        let compressed_length = u32::try_from(compressed_data.len()).unwrap() + header_length;
        let mut input = prefix.to_vec();
        input.extend_from_slice(&compressed_data);
        input.extend_from_slice(&[0xFF; 4]);
        input.extend_from_slice(&((header_length << 24) | compressed_length).to_le_bytes());
        input.extend_from_slice(&3_u32.to_le_bytes());

        let output = decompress_nintendo_blz(&input, 1024).expect("BLZ com padding de cabeçalho");
        let mut expected = prefix.to_vec();
        expected.extend_from_slice(&[b'A'; 20]);
        assert_eq!(output.bytes(), expected);
        assert_eq!(output.header_length(), 12);
    }

    #[test]
    fn rejects_a_compressed_region_larger_than_the_payload() {
        let mut input = vec![0_u8; 9];
        input[1..5].copy_from_slice(&((8_u32 << 24) | 10).to_le_bytes());
        input[5..9].copy_from_slice(&1_u32.to_le_bytes());

        assert_eq!(
            decompress_nintendo_blz(&input, 1024),
            Err(NintendoBlzError::CompressedRegionOutOfBounds {
                compressed_length: 10,
                payload_length: 9,
            })
        );
    }

    #[test]
    fn rejects_a_header_larger_than_the_compressed_region() {
        let mut input = vec![0_u8; 8];
        input[..4].copy_from_slice(&((8_u32 << 24) | 7).to_le_bytes());
        input[4..8].copy_from_slice(&1_u32.to_le_bytes());

        assert_eq!(
            decompress_nintendo_blz(&input, 1024),
            Err(NintendoBlzError::HeaderLongerThanCompressedRegion {
                compressed_length: 7,
                header_length: 8,
            })
        );
    }

    #[test]
    fn rejects_a_truncated_reverse_stream() {
        let compressed_data = [0x80];
        let compressed_length = u32::try_from(compressed_data.len() + 8).unwrap();
        let mut input = compressed_data.to_vec();
        input.extend_from_slice(&((8_u32 << 24) | compressed_length).to_le_bytes());
        input.extend_from_slice(&1_u32.to_le_bytes());

        assert!(matches!(
            decompress_nintendo_blz(&input, 1024),
            Err(NintendoBlzError::TruncatedInput { .. })
        ));
    }

    #[test]
    fn rejects_a_back_reference_that_would_overrun_the_declared_output() {
        let compressed_data = [0x00, 0xF0, b'B', b'A', 0x20];
        let compressed_length = u32::try_from(compressed_data.len() + 8).unwrap();
        let mut input = compressed_data.to_vec();
        input.extend_from_slice(&((8_u32 << 24) | compressed_length).to_le_bytes());
        input.extend_from_slice(&1_u32.to_le_bytes());

        assert!(matches!(
            decompress_nintendo_blz(&input, 1024),
            Err(NintendoBlzError::OutputOverrun {
                length: 18,
                remaining: 12,
            })
        ));
    }

    #[test]
    fn enforces_output_limit_for_uncompressed_streams_too() {
        let input = make_repeat_stream(b"", &[], 0);
        assert_eq!(
            decompress_nintendo_blz(&input, input.len() - 1),
            Err(NintendoBlzError::OutputTooLarge {
                requested: input.len(),
                maximum: input.len() - 1,
            })
        );
    }

    #[test]
    fn rejects_an_unrecognized_or_truncated_footer() {
        assert_eq!(
            decompress_nintendo_blz(b"not-blz", 1024),
            Err(NintendoBlzError::FooterNotFound)
        );
    }
}
