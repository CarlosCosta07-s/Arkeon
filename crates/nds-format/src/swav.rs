//! Leitores zero-copy de amostras SWAV do áudio Nintendo DS.
//!
//! O parser trata a amostra como metadados de codec mais uma faixa emprestada
//! de bytes. Ele não decodifica PCM nem IMA-ADPCM e não abre dispositivos.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::{NitroResourceError, NitroResourceFile};

const SWAV_SIGNATURE: [u8; 4] = *b"SWAV";
const DATA_SIGNATURE: [u8; 4] = *b"DATA";
const SWAV_VERSION: u16 = 0x0100;
const SWAV_HEADER_SIZE: usize = 0x10;
const SWAV_DATA_HEADER_SIZE: usize = 0x08;
const SWAV_INFO_SIZE: usize = 0x0C;
const ADPCM_PREDICTOR_HEADER_SIZE: usize = 4;
const SAMPLE_WORD_SIZE: usize = 4;

/// Codificação de uma amostra mono Nintendo DS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwavEncoding {
    /// PCM assinado de oito bits.
    Pcm8,
    /// PCM assinado de dezesseis bits little-endian.
    Pcm16,
    /// IMA-ADPCM com estado inicial de quatro bytes.
    ImaAdpcm,
}

impl SwavEncoding {
    /// Valor bruto do campo waveType.
    #[must_use]
    pub const fn raw_value(self) -> u8 {
        match self {
            Self::Pcm8 => 0,
            Self::Pcm16 => 1,
            Self::ImaAdpcm => 2,
        }
    }

    /// Identifica uma codificação pelo valor do campo waveType.
    pub const fn from_raw(value: u8) -> Result<Self, SwavError> {
        match value {
            0 => Ok(Self::Pcm8),
            1 => Ok(Self::Pcm16),
            2 => Ok(Self::ImaAdpcm),
            other => Err(SwavError::UnsupportedEncoding(other)),
        }
    }

    /// Calcula os bytes ocupados pela área de dados declarada.
    ///
    /// non_loop_length_words conta palavras de 32 bits. Em IMA-ADPCM, o
    /// cabeçalho de estado inicial de quatro bytes fica fora dessa contagem.
    pub fn data_size(self, non_loop_length_words: u32) -> Result<usize, SwavError> {
        let words = usize::try_from(non_loop_length_words)
            .map_err(|_| SwavError::SampleDataSizeOverflow)?;
        let encoded_size = words
            .checked_mul(SAMPLE_WORD_SIZE)
            .ok_or(SwavError::SampleDataSizeOverflow)?;
        if self == Self::ImaAdpcm {
            encoded_size
                .checked_add(ADPCM_PREDICTOR_HEADER_SIZE)
                .ok_or(SwavError::SampleDataSizeOverflow)
        } else {
            Ok(encoded_size)
        }
    }
}

/// Erro estrutural encontrado em um arquivo ou bloco de amostra SWAV.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwavError {
    /// O contêiner Nitro não pôde ser interpretado.
    Nitro(NitroResourceError),
    /// A assinatura principal não corresponde a SWAV.
    WrongFileSignature([u8; 4]),
    /// A versão do formato SWAV não é a versão 1.0 esperada.
    UnsupportedVersion(u16),
    /// O cabeçalho principal não possui 16 bytes.
    InvalidHeaderSize(u16),
    /// SWAV deve declarar exatamente um bloco DATA.
    InvalidBlockCount(u16),
    /// O arquivo não contém exatamente um bloco DATA.
    MissingDataBlock,
    /// A assinatura do único bloco não é DATA.
    WrongDataSignature([u8; 4]),
    /// O registro SWAVINFO não contém os doze bytes necessários.
    TruncatedSampleInfo {
        /// Bytes disponíveis para SWAVINFO.
        available: usize,
        /// Bytes exigidos.
        required: usize,
    },
    /// O identificador da codificação não é conhecido.
    UnsupportedEncoding(u8),
    /// O sinalizador de loop não é zero nem um.
    InvalidLoopFlag(u8),
    /// A frequência de amostragem é zero.
    ZeroSampleRate,
    /// Uma amostra com loop começa fora da extensão declarada.
    LoopOffsetOutOfRange {
        /// Offset de loop em palavras de 32 bits.
        loop_offset_words: u16,
        /// Comprimento declarado em palavras de 32 bits.
        non_loop_length_words: u32,
    },
    /// O cálculo da quantidade de bytes da amostra excedeu o limite do host.
    SampleDataSizeOverflow,
    /// A área de dados é menor que a quantidade declarada em SWAVINFO.
    TruncatedSampleData {
        /// Quantidade de bytes exigida pelos metadados.
        required: usize,
        /// Quantidade de bytes disponíveis.
        available: usize,
    },
}

impl Display for SwavError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nitro(error) => write!(formatter, "contêiner Nitro inválido: {error}"),
            Self::WrongFileSignature(signature) => write!(
                formatter,
                "assinatura SWAV inválida: {}",
                String::from_utf8_lossy(signature)
            ),
            Self::UnsupportedVersion(version) => {
                write!(formatter, "versão SWAV não suportada: {version:#06x}")
            }
            Self::InvalidHeaderSize(size) => {
                write!(
                    formatter,
                    "cabeçalho SWAV deve ter 0x10 bytes, recebeu {size:#x}"
                )
            }
            Self::InvalidBlockCount(count) => {
                write!(formatter, "SWAV deve conter um bloco DATA, recebeu {count}")
            }
            Self::MissingDataBlock => formatter.write_str("bloco DATA ausente no arquivo SWAV"),
            Self::WrongDataSignature(signature) => write!(
                formatter,
                "assinatura de bloco SWAV inválida: {}",
                String::from_utf8_lossy(signature)
            ),
            Self::TruncatedSampleInfo {
                available,
                required,
            } => write!(
                formatter,
                "SWAVINFO truncado: {available} bytes disponíveis, {required} necessários"
            ),
            Self::UnsupportedEncoding(value) => {
                write!(formatter, "codificação SWAV não suportada: {value}")
            }
            Self::InvalidLoopFlag(value) => {
                write!(formatter, "sinalizador de loop SWAV inválido: {value}")
            }
            Self::ZeroSampleRate => formatter.write_str("frequência de amostragem SWAV é zero"),
            Self::LoopOffsetOutOfRange {
                loop_offset_words,
                non_loop_length_words,
            } => write!(
                formatter,
                "loop SWAV inicia na palavra {loop_offset_words}, fora das {non_loop_length_words} palavras declaradas"
            ),
            Self::SampleDataSizeOverflow => {
                formatter.write_str("tamanho de dados SWAV excede o limite do host")
            }
            Self::TruncatedSampleData {
                required,
                available,
            } => write!(
                formatter,
                "dados SWAV truncados: {available} bytes disponíveis, {required} necessários"
            ),
        }
    }
}

impl Error for SwavError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Nitro(error) => Some(error),
            _ => None,
        }
    }
}

impl From<NitroResourceError> for SwavError {
    fn from(error: NitroResourceError) -> Self {
        Self::Nitro(error)
    }
}

/// Registro SWAVINFO e seus dados codificados, todos emprestados da entrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SwavSample<'a> {
    encoding: SwavEncoding,
    looping: bool,
    sample_rate: u16,
    timer_period: u16,
    loop_offset_words: u16,
    non_loop_length_words: u32,
    data: &'a [u8],
    padding: &'a [u8],
}

impl<'a> SwavSample<'a> {
    /// Lê um registro SWAVINFO seguido de seus bytes de amostra.
    ///
    /// A entrada pode ser o payload do bloco DATA de SWAV ou um recorte de
    /// amostra extraído de SWAR. Bytes após o tamanho declarado são preservados
    /// como padding, sem serem tratados como parte da amostra.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, SwavError> {
        if bytes.len() < SWAV_INFO_SIZE {
            return Err(SwavError::TruncatedSampleInfo {
                available: bytes.len(),
                required: SWAV_INFO_SIZE,
            });
        }

        let encoding = SwavEncoding::from_raw(bytes[0])?;
        let looping = match bytes[1] {
            0 => false,
            1 => true,
            other => return Err(SwavError::InvalidLoopFlag(other)),
        };
        let sample_rate = read_u16_le(bytes, 2);
        if sample_rate == 0 {
            return Err(SwavError::ZeroSampleRate);
        }

        let timer_period = read_u16_le(bytes, 4);
        let loop_offset_words = read_u16_le(bytes, 6);
        let non_loop_length_words = read_u32_le(bytes, 8);

        if looping && u32::from(loop_offset_words) >= non_loop_length_words {
            return Err(SwavError::LoopOffsetOutOfRange {
                loop_offset_words,
                non_loop_length_words,
            });
        }

        let required_data_size = encoding.data_size(non_loop_length_words)?;
        let available_data_size = bytes.len() - SWAV_INFO_SIZE;
        if available_data_size < required_data_size {
            return Err(SwavError::TruncatedSampleData {
                required: required_data_size,
                available: available_data_size,
            });
        }

        let data_end = SWAV_INFO_SIZE
            .checked_add(required_data_size)
            .ok_or(SwavError::SampleDataSizeOverflow)?;

        Ok(Self {
            encoding,
            looping,
            sample_rate,
            timer_period,
            loop_offset_words,
            non_loop_length_words,
            data: &bytes[SWAV_INFO_SIZE..data_end],
            padding: &bytes[data_end..],
        })
    }

    /// Codec da amostra.
    #[must_use]
    pub const fn encoding(self) -> SwavEncoding {
        self.encoding
    }

    /// Se a amostra repete a partir de loop_offset_words.
    #[must_use]
    pub const fn looping(self) -> bool {
        self.looping
    }

    /// Frequência nominal da amostra em hertz.
    #[must_use]
    pub const fn sample_rate(self) -> u16 {
        self.sample_rate
    }

    /// Período bruto de timer armazenado no SWAVINFO.
    #[must_use]
    pub const fn timer_period(self) -> u16 {
        self.timer_period
    }

    /// Posição inicial do loop em palavras de 32 bits.
    #[must_use]
    pub const fn loop_offset_words(self) -> u16 {
        self.loop_offset_words
    }

    /// Comprimento declarado em palavras de 32 bits, sem o cabeçalho ADPCM.
    #[must_use]
    pub const fn non_loop_length_words(self) -> u32 {
        self.non_loop_length_words
    }

    /// Bytes codificados da amostra, sem SWAVINFO nem padding.
    #[must_use]
    pub const fn data(self) -> &'a [u8] {
        self.data
    }

    /// Bytes residuais após o tamanho determinado por SWAVINFO.
    #[must_use]
    pub const fn padding(self) -> &'a [u8] {
        self.padding
    }
}

/// Arquivo SWAV standalone validado, com acesso zero-copy à amostra.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SwavFile<'a> {
    file_size: usize,
    unclaimed_file_bytes: usize,
    input_padding_bytes: usize,
    sample: SwavSample<'a>,
}

impl<'a> SwavFile<'a> {
    /// Valida um arquivo SWAV standalone com um único bloco DATA.
    pub fn parse(input: &'a [u8]) -> Result<Self, SwavError> {
        if input.len() >= SWAV_HEADER_SIZE
            && input[..4] == SWAV_SIGNATURE
            && input[4..6] == [0xFF, 0xFE]
        {
            let declared_blocks = read_u16_le(input, 0x0E);
            if declared_blocks != 1 {
                return Err(SwavError::InvalidBlockCount(declared_blocks));
            }
        }

        let resource = NitroResourceFile::parse(input)?;
        let signature = resource.signature();
        if signature != SWAV_SIGNATURE {
            return Err(SwavError::WrongFileSignature(signature));
        }
        if resource.version() != SWAV_VERSION {
            return Err(SwavError::UnsupportedVersion(resource.version()));
        }
        if resource.header_size() != SWAV_HEADER_SIZE {
            return Err(SwavError::InvalidHeaderSize(
                u16::try_from(resource.header_size()).unwrap_or(u16::MAX),
            ));
        }
        if resource.sections().len() != 1 {
            return Err(SwavError::InvalidBlockCount(
                u16::try_from(resource.sections().len()).unwrap_or(u16::MAX),
            ));
        }

        let section = resource
            .sections()
            .first()
            .ok_or(SwavError::MissingDataBlock)?;
        if section.signature() != DATA_SIGNATURE {
            return Err(SwavError::WrongDataSignature(section.signature()));
        }
        if section.size() < SWAV_DATA_HEADER_SIZE + SWAV_INFO_SIZE {
            return Err(SwavError::TruncatedSampleInfo {
                available: section.payload().len(),
                required: SWAV_INFO_SIZE,
            });
        }

        let sample = SwavSample::parse(section.payload())?;
        Ok(Self {
            file_size: resource.file_size(),
            unclaimed_file_bytes: resource.unclaimed_file_bytes(),
            input_padding_bytes: resource.input_padding_bytes(),
            sample,
        })
    }

    /// Tamanho declarado pelo cabeçalho Nitro.
    #[must_use]
    pub const fn file_size(self) -> usize {
        self.file_size
    }

    /// Bytes declarados no arquivo, mas não cobertos pelo bloco DATA.
    #[must_use]
    pub const fn unclaimed_file_bytes(self) -> usize {
        self.unclaimed_file_bytes
    }

    /// Bytes após o tamanho declarado pelo cabeçalho Nitro.
    #[must_use]
    pub const fn input_padding_bytes(self) -> usize {
        self.input_padding_bytes
    }

    /// Amostra validada e emprestada do arquivo original.
    #[must_use]
    pub const fn sample(self) -> SwavSample<'a> {
        self.sample
    }
}

fn read_u16_le(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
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
    use super::*;

    fn put_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn put_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn make_sample_info(
        encoding: SwavEncoding,
        looping: u8,
        sample_rate: u16,
        loop_offset_words: u16,
        non_loop_length_words: u32,
        data: &[u8],
    ) -> Vec<u8> {
        let mut bytes = vec![0; SWAV_INFO_SIZE + data.len()];
        bytes[0] = encoding.raw_value();
        bytes[1] = looping;
        put_u16(&mut bytes, 2, sample_rate);
        put_u16(&mut bytes, 4, 100);
        put_u16(&mut bytes, 6, loop_offset_words);
        put_u32(&mut bytes, 8, non_loop_length_words);
        bytes[SWAV_INFO_SIZE..].copy_from_slice(data);
        bytes
    }

    fn make_swav(
        encoding: SwavEncoding,
        looping: u8,
        sample_rate: u16,
        loop_offset_words: u16,
        non_loop_length_words: u32,
        data: &[u8],
    ) -> Vec<u8> {
        let section_size = SWAV_DATA_HEADER_SIZE + SWAV_INFO_SIZE + data.len();
        let file_size = SWAV_HEADER_SIZE + section_size;
        let mut bytes = vec![0; file_size];

        bytes[..4].copy_from_slice(b"SWAV");
        put_u16(&mut bytes, 4, 0xFEFF);
        put_u16(&mut bytes, 6, SWAV_VERSION);
        put_u32(&mut bytes, 8, u32::try_from(file_size).unwrap());
        put_u16(&mut bytes, 0x0C, SWAV_HEADER_SIZE as u16);
        put_u16(&mut bytes, 0x0E, 1);

        bytes[SWAV_HEADER_SIZE..SWAV_HEADER_SIZE + 4].copy_from_slice(b"DATA");
        put_u32(
            &mut bytes,
            SWAV_HEADER_SIZE + 4,
            u32::try_from(section_size).unwrap(),
        );
        let info = make_sample_info(
            encoding,
            looping,
            sample_rate,
            loop_offset_words,
            non_loop_length_words,
            data,
        );
        bytes[SWAV_HEADER_SIZE + SWAV_DATA_HEADER_SIZE..].copy_from_slice(&info);
        bytes
    }

    #[test]
    fn parses_pcm8_and_keeps_sample_bytes_zero_copy() {
        let data = [0x10, 0x20, 0x30, 0x40, 0x50, 0x60, 0x70, 0x80];
        let bytes = make_swav(SwavEncoding::Pcm8, 0, 22_050, 0, 2, &data);
        let file = SwavFile::parse(&bytes).unwrap();

        assert_eq!(file.file_size(), bytes.len());
        assert_eq!(file.sample().encoding(), SwavEncoding::Pcm8);
        assert_eq!(file.sample().sample_rate(), 22_050);
        assert_eq!(file.sample().data(), &data);
        assert!(std::ptr::eq(
            file.sample().data().as_ptr(),
            bytes[SWAV_HEADER_SIZE + SWAV_DATA_HEADER_SIZE + SWAV_INFO_SIZE..].as_ptr()
        ));
    }

    #[test]
    fn parses_pcm16_sample_and_loop_metadata() {
        let data = [0x01, 0x02, 0x03, 0x04];
        let bytes = make_swav(SwavEncoding::Pcm16, 1, 32_768, 0, 1, &data);
        let file = SwavFile::parse(&bytes).unwrap();

        assert_eq!(file.sample().encoding(), SwavEncoding::Pcm16);
        assert!(file.sample().looping());
        assert_eq!(file.sample().loop_offset_words(), 0);
        assert_eq!(file.sample().data(), &data);
    }

    #[test]
    fn includes_adpcm_initial_state_header_outside_declared_length() {
        let data = [0x00, 0x00, 0x00, 0x00, 0x11, 0x22, 0x33, 0x44];
        let sample = make_sample_info(SwavEncoding::ImaAdpcm, 0, 16_000, 0, 1, &data);
        let parsed = SwavSample::parse(&sample).unwrap();

        assert_eq!(parsed.encoding(), SwavEncoding::ImaAdpcm);
        assert_eq!(parsed.data(), &data);
    }

    #[test]
    fn preserves_bytes_after_declared_sample_as_padding() {
        let mut sample = make_sample_info(SwavEncoding::Pcm8, 0, 11_025, 0, 1, &[1, 2, 3, 4]);
        sample.extend_from_slice(&[0xAA, 0xBB]);
        let parsed = SwavSample::parse(&sample).unwrap();

        assert_eq!(parsed.data(), &[1, 2, 3, 4]);
        assert_eq!(parsed.padding(), &[0xAA, 0xBB]);
    }

    #[test]
    fn rejects_wrong_file_signature_and_version() {
        let mut bytes = make_swav(SwavEncoding::Pcm8, 0, 22_050, 0, 1, &[1, 2, 3, 4]);
        bytes[..4].copy_from_slice(b"NOPE");
        assert!(matches!(
            SwavFile::parse(&bytes),
            Err(SwavError::WrongFileSignature(_))
        ));

        let mut bytes = make_swav(SwavEncoding::Pcm8, 0, 22_050, 0, 1, &[1, 2, 3, 4]);
        put_u16(&mut bytes, 6, 0x0200);
        assert!(matches!(
            SwavFile::parse(&bytes),
            Err(SwavError::UnsupportedVersion(0x0200))
        ));
    }

    #[test]
    fn rejects_missing_or_multiple_data_blocks() {
        let mut bytes = make_swav(SwavEncoding::Pcm8, 0, 22_050, 0, 1, &[1, 2, 3, 4]);
        bytes[SWAV_HEADER_SIZE..SWAV_HEADER_SIZE + 4].copy_from_slice(b"JUNK");
        assert!(matches!(
            SwavFile::parse(&bytes),
            Err(SwavError::WrongDataSignature(_))
        ));

        let mut bytes = make_swav(SwavEncoding::Pcm8, 0, 22_050, 0, 1, &[1, 2, 3, 4]);
        put_u16(&mut bytes, 0x0E, 2);
        assert!(matches!(
            SwavFile::parse(&bytes),
            Err(SwavError::InvalidBlockCount(2))
        ));
    }

    #[test]
    fn rejects_unknown_encoding_and_invalid_loop_flag() {
        let mut sample = make_sample_info(SwavEncoding::Pcm8, 0, 22_050, 0, 1, &[1, 2, 3, 4]);
        sample[0] = 3;
        assert!(matches!(
            SwavSample::parse(&sample),
            Err(SwavError::UnsupportedEncoding(3))
        ));

        let mut sample = make_sample_info(SwavEncoding::Pcm8, 0, 22_050, 0, 1, &[1, 2, 3, 4]);
        sample[1] = 2;
        assert!(matches!(
            SwavSample::parse(&sample),
            Err(SwavError::InvalidLoopFlag(2))
        ));
    }

    #[test]
    fn rejects_zero_rate_and_loop_outside_declared_length() {
        let sample = make_sample_info(SwavEncoding::Pcm8, 0, 0, 0, 1, &[1, 2, 3, 4]);
        assert!(matches!(
            SwavSample::parse(&sample),
            Err(SwavError::ZeroSampleRate)
        ));

        let sample = make_sample_info(SwavEncoding::Pcm8, 1, 22_050, 1, 1, &[1, 2, 3, 4]);
        assert!(matches!(
            SwavSample::parse(&sample),
            Err(SwavError::LoopOffsetOutOfRange { .. })
        ));
    }

    #[test]
    fn rejects_truncated_sample_info_and_data() {
        assert!(matches!(
            SwavSample::parse(&[0; 11]),
            Err(SwavError::TruncatedSampleInfo {
                available: 11,
                required: SWAV_INFO_SIZE
            })
        ));

        let sample = make_sample_info(SwavEncoding::Pcm16, 0, 22_050, 0, 2, &[1, 2, 3, 4]);
        assert!(matches!(
            SwavSample::parse(&sample),
            Err(SwavError::TruncatedSampleData {
                required: 8,
                available: 4
            })
        ));
    }

    #[test]
    fn accepts_padding_after_the_declared_nitro_file() {
        let mut bytes = make_swav(SwavEncoding::Pcm8, 0, 22_050, 0, 1, &[1, 2, 3, 4]);
        bytes.extend_from_slice(&[0xCC, 0xDD]);
        let file = SwavFile::parse(&bytes).unwrap();
        assert_eq!(file.input_padding_bytes(), 2);
    }
}
