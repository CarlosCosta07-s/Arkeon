//! Leitor seguro para bancos de mensagens do formato Platinum/Nitro.
//!
//! O banco é um membro de NARC. O parser valida a tabela de entradas e os
//! intervalos de texto antes de decodificar qualquer código UTF-16 do jogo.
//! Os bytes de ROM permanecem pertencentes ao chamador.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

const HEADER_SIZE: usize = 4;
const ENTRY_SIZE: usize = 8;
const STRING_KEY_START: u32 = 596_947;
const STRING_KEY_INCREMENT: u32 = 18_749;

/// Falhas ao ler um banco de mensagens Nitro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessageBankError {
    /// O membro não contém o cabeçalho de quatro bytes.
    TooShort(usize),
    /// A tabela declarada ultrapassa o tamanho do membro.
    TruncatedEntryTable {
        /// Quantidade de entradas declarada pelo banco.
        entry_count: u16,
        /// Tamanho mínimo exigido pelo cabeçalho e tabela.
        required: usize,
        /// Tamanho real do membro.
        actual: usize,
    },
    /// Um intervalo de mensagem está fora do membro.
    InvalidEntryExtent {
        /// Índice da mensagem no banco.
        entry_index: usize,
        /// Offset em bytes decodificado do banco.
        offset: u32,
        /// Comprimento decodificado em unidades de 16 bits.
        char_count: u32,
        /// Tamanho real do membro.
        member_size: usize,
    },
    /// O índice solicitado não existe no banco.
    EntryIndexOutOfRange {
        /// Índice solicitado.
        requested: usize,
        /// Quantidade de entradas disponíveis.
        entry_count: usize,
    },
    /// Não foi possível reservar a memória do vetor decodificado.
    AllocationFailed,
}

impl Display for MessageBankError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort(size) => {
                write!(formatter, "banco de mensagens truncado: {size} bytes")
            }
            Self::TruncatedEntryTable {
                entry_count,
                required,
                actual,
            } => write!(
                formatter,
                "tabela de mensagens truncada: {entry_count} entradas exigem {required} bytes, disponíveis {actual}"
            ),
            Self::InvalidEntryExtent {
                entry_index,
                offset,
                char_count,
                member_size,
            } => write!(
                formatter,
                "mensagem {entry_index} fora do banco: offset {offset:#x}, {char_count} unidades UTF-16, membro {member_size} bytes"
            ),
            Self::EntryIndexOutOfRange {
                requested,
                entry_count,
            } => write!(
                formatter,
                "índice de mensagem {requested} fora do banco com {entry_count} entradas"
            ),
            Self::AllocationFailed => {
                formatter.write_str("não foi possível reservar memória para a mensagem")
            }
        }
    }
}

impl Error for MessageBankError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MessageEntry {
    offset: usize,
    char_count: usize,
}

/// Banco de mensagens validado, emprestando o membro NARC original.
#[derive(Debug)]
pub struct MessageBank<'a> {
    bytes: &'a [u8],
    entries: Vec<MessageEntry>,
}

impl<'a> MessageBank<'a> {
    /// Valida o cabeçalho, a tabela criptografada e todos os intervalos de texto.
    ///
    /// O formato armazena count e seed como u16 little-endian. Cada entrada
    /// contém offset em bytes e comprimento em unidades de 16 bits; os dois
    /// campos são protegidos pelo XOR derivado do seed e do índice.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, MessageBankError> {
        if bytes.len() < HEADER_SIZE {
            return Err(MessageBankError::TooShort(bytes.len()));
        }

        let entry_count = read_u16(bytes, 0);
        let seed = read_u16(bytes, 2);
        let table_size = usize::from(entry_count)
            .checked_mul(ENTRY_SIZE)
            .and_then(|size| size.checked_add(HEADER_SIZE))
            .ok_or(MessageBankError::TruncatedEntryTable {
                entry_count,
                required: usize::MAX,
                actual: bytes.len(),
            })?;

        if table_size > bytes.len() {
            return Err(MessageBankError::TruncatedEntryTable {
                entry_count,
                required: table_size,
                actual: bytes.len(),
            });
        }

        let mut entries = Vec::new();
        entries
            .try_reserve_exact(usize::from(entry_count))
            .map_err(|_| MessageBankError::AllocationFailed)?;

        for entry_index in 0..usize::from(entry_count) {
            let entry_offset = HEADER_SIZE + entry_index * ENTRY_SIZE;
            let mask_seed = u32::from(seed)
                .wrapping_mul(765)
                .wrapping_mul((entry_index as u32).wrapping_add(1))
                & 0xFFFF;
            let mask = mask_seed | (mask_seed << 16);

            let offset = read_u32(bytes, entry_offset) ^ mask;
            let char_count = read_u32(bytes, entry_offset + 4) ^ mask;
            let length_bytes = usize::try_from(char_count)
                .ok()
                .and_then(|count| count.checked_mul(2));
            let start = usize::try_from(offset).ok();
            let end = start
                .zip(length_bytes)
                .and_then(|(start, len)| start.checked_add(len));

            let Some((start, end)) = start.zip(end) else {
                return Err(MessageBankError::InvalidEntryExtent {
                    entry_index,
                    offset,
                    char_count,
                    member_size: bytes.len(),
                });
            };
            if end > bytes.len() {
                return Err(MessageBankError::InvalidEntryExtent {
                    entry_index,
                    offset,
                    char_count,
                    member_size: bytes.len(),
                });
            }

            entries.push(MessageEntry {
                offset: start,
                char_count: usize::try_from(char_count).map_err(|_| {
                    MessageBankError::InvalidEntryExtent {
                        entry_index,
                        offset,
                        char_count,
                        member_size: bytes.len(),
                    }
                })?,
            });
        }

        Ok(Self { bytes, entries })
    }

    /// Quantidade de mensagens disponíveis no banco.
    #[must_use]
    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }

    /// Decodifica uma mensagem como unidades UTF-16 Nintendo DS.
    ///
    /// Preserva inclusive o terminador CHAR_EOS quando ele está incluído no
    /// comprimento da entrada; a conversão para texto Unicode pertence à
    /// camada de apresentação e não é feita aqui.
    pub fn decode_entry(&self, entry_index: usize) -> Result<Vec<u16>, MessageBankError> {
        let entry = self.entries.get(entry_index).ok_or(
            MessageBankError::EntryIndexOutOfRange {
                requested: entry_index,
                entry_count: self.entries.len(),
            },
        )?;

        let mut decoded = Vec::new();
        decoded
            .try_reserve_exact(entry.char_count)
            .map_err(|_| MessageBankError::AllocationFailed)?;

        let mut key = (entry_index as u32 + 1).wrapping_mul(STRING_KEY_START);
        for index in 0..entry.char_count {
            let byte_offset = entry.offset + index * 2;
            let encoded = read_u16(self.bytes, byte_offset);
            decoded.push(encoded ^ key as u16);
            key = key.wrapping_add(STRING_KEY_INCREMENT);
        }

        Ok(decoded)
    }
}

fn read_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

#[cfg(test)]
mod tests {
    use super::{
        MessageBank, MessageBankError, ENTRY_SIZE, HEADER_SIZE, STRING_KEY_INCREMENT,
        STRING_KEY_START,
    };

    fn encode_entry(
        offset: u32,
        char_count: u32,
        seed: u16,
        entry_index: usize,
    ) -> [u8; ENTRY_SIZE] {
        let mask_seed = u32::from(seed)
            .wrapping_mul(765)
            .wrapping_mul((entry_index as u32).wrapping_add(1))
            & 0xFFFF;
        let mask = mask_seed | (mask_seed << 16);
        let mut entry = [0_u8; ENTRY_SIZE];
        entry[..4].copy_from_slice(&(offset ^ mask).to_le_bytes());
        entry[4..].copy_from_slice(&(char_count ^ mask).to_le_bytes());
        entry
    }

    fn encode_message(chars: &[u16], entry_index: usize) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(chars.len() * 2);
        let mut key = (entry_index as u32 + 1).wrapping_mul(STRING_KEY_START);
        for character in chars {
            bytes.extend_from_slice(&(*character ^ key as u16).to_le_bytes());
            key = key.wrapping_add(STRING_KEY_INCREMENT);
        }
        bytes
    }

    fn synthetic_bank(seed: u16, messages: &[&[u16]]) -> Vec<u8> {
        let table_size = HEADER_SIZE + messages.len() * ENTRY_SIZE;
        let mut output = vec![0_u8; table_size];
        output[..2].copy_from_slice(&(messages.len() as u16).to_le_bytes());
        output[2..4].copy_from_slice(&seed.to_le_bytes());

        for (index, message) in messages.iter().enumerate() {
            let offset = output.len() as u32;
            let entry = encode_entry(offset, message.len() as u32, seed, index);
            let table_offset = HEADER_SIZE + index * ENTRY_SIZE;
            output[table_offset..table_offset + ENTRY_SIZE].copy_from_slice(&entry);
            output.extend_from_slice(&encode_message(message, index));
        }

        output
    }

    #[test]
    fn parses_and_decodes_multiple_messages_without_rewriting_the_member() {
        let first = [0x0123, 0xABCD, 0xFFFF];
        let second = [0x0456, 0x0789];
        let member = synthetic_bank(0xA35C, &[&first, &second]);
        let original = member.clone();

        let bank = MessageBank::parse(&member).expect("banco sintético válido");
        assert_eq!(bank.entry_count(), 2);
        assert_eq!(bank.decode_entry(0).expect("mensagem 0"), first);
        assert_eq!(bank.decode_entry(1).expect("mensagem 1"), second);
        assert_eq!(member, original);
    }

    #[test]
    fn accepts_an_empty_bank_with_a_valid_header() {
        let member = [0_u8, 0, 0x34, 0x12];
        let bank = MessageBank::parse(&member).expect("cabeçalho válido");
        assert_eq!(bank.entry_count(), 0);
        assert!(matches!(
            bank.decode_entry(0),
            Err(MessageBankError::EntryIndexOutOfRange {
                requested: 0,
                entry_count: 0
            })
        ));
    }

    #[test]
    fn rejects_a_truncated_entry_table() {
        let member = [1_u8, 0, 0, 0, 0, 0, 0, 0];
        assert!(matches!(
            MessageBank::parse(&member),
            Err(MessageBankError::TruncatedEntryTable {
                entry_count: 1,
                ..
            })
        ));
    }

    #[test]
    fn rejects_a_decoded_entry_extent_outside_the_member() {
        let seed = 0x1357;
        let mut member = vec![0_u8; HEADER_SIZE + ENTRY_SIZE];
        member[..2].copy_from_slice(&1_u16.to_le_bytes());
        member[2..4].copy_from_slice(&seed.to_le_bytes());
        let encoded = encode_entry(0x1000, 4, seed, 0);
        member[HEADER_SIZE..].copy_from_slice(&encoded);

        assert!(matches!(
            MessageBank::parse(&member),
            Err(MessageBankError::InvalidEntryExtent { entry_index: 0, .. })
        ));
    }
}
