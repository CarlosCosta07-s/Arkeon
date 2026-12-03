//! Leitores zero-copy de amostras SWAV do áudio Nintendo DS.
//!
//! O parser mantém os bytes codificados emprestados; o decodificador produz PCM16
//! e o cursor reproduz uma amostra em blocos sem depender de dispositivo de áudio.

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

/// Limite padrão de amostras PCM decodificadas por chamada.
pub const MAX_SWAV_DECODED_SAMPLES: usize = 16 * 1024 * 1024;

const IMA_STEP_TABLE: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];
const IMA_INDEX_TABLE: [i8; 16] = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];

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
    /// O índice inicial da tabela ADPCM excede o índice máximo 88.
    InvalidAdpcmStepIndex(u8),
    /// A amostra decodificada excede o limite solicitado.
    DecodedSampleLimitExceeded {
        /// Amostras que seriam produzidas.
        sample_count: usize,
        /// Limite máximo permitido.
        maximum: usize,
    },
    /// O host não conseguiu reservar memória para a saída PCM.
    SampleDecodeAllocationFailed,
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
            Self::InvalidAdpcmStepIndex(index) => write!(
                formatter,
                "índice inicial da tabela IMA-ADPCM inválido: {index} (máximo 88)"
            ),
            Self::DecodedSampleLimitExceeded {
                sample_count,
                maximum,
            } => write!(
                formatter,
                "decodificação SWAV produziria {sample_count} amostras, acima do limite {maximum}"
            ),
            Self::SampleDecodeAllocationFailed => {
                formatter.write_str("não foi possível reservar memória para a saída PCM SWAV")
            }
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

        let valid_loop_offset = match encoding {
            SwavEncoding::Pcm8 | SwavEncoding::Pcm16 => {
                u32::from(loop_offset_words) < non_loop_length_words
            }
            // ADPCM loop offsets count the four-byte predictor header as word 0.
            // Word 0 is not a sample-data position; the final encoded word is valid.
            SwavEncoding::ImaAdpcm => {
                loop_offset_words != 0
                    && u32::from(loop_offset_words) <= non_loop_length_words
            }
        };
        if looping && !valid_loop_offset {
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

    /// Posição inicial do loop como índice da primeira amostra PCM16 decodificada.
    ///
    /// PCM8 e PCM16 contam palavras de dados diretamente. Em IMA-ADPCM, a
    /// palavra zero é o cabeçalho de estado de quatro bytes; por isso o ponto
    /// decodificado é `loop_offset_words * 8 - 7`.
    /// Retorna `None` quando a amostra não está marcada para repetição.
    #[must_use]
    pub fn loop_start_sample_index(self) -> Option<usize> {
        if !self.looping {
            return None;
        }

        match self.encoding {
            SwavEncoding::Pcm8 => Some(usize::from(self.loop_offset_words) * 4),
            SwavEncoding::Pcm16 => Some(usize::from(self.loop_offset_words) * 2),
            SwavEncoding::ImaAdpcm => usize::from(self.loop_offset_words)
                .checked_mul(8)
                .and_then(|offset| offset.checked_sub(7)),
        }
    }

    /// Cria um cursor sem alocação para reproduzir a amostra em blocos PCM16.
    ///
    /// O cursor mantém o estado do decodificador entre chamadas. Em samples
    /// ADPCM com loop, captura o preditor e o índice no ponto de repetição e
    /// restaura esse estado ao alcançar o fim da amostra.
    pub fn playback_cursor(self) -> Result<SwavPlaybackCursor<'a>, SwavError> {
        let sample_count = self.decoded_sample_count()?;
        let loop_start_sample_index = self.loop_start_sample_index();

        if self.looping
            && loop_start_sample_index.is_none_or(|index| index >= sample_count)
        {
            return Err(SwavError::LoopOffsetOutOfRange {
                loop_offset_words: self.loop_offset_words,
                non_loop_length_words: self.non_loop_length_words,
            });
        }

        let adpcm_state = if self.encoding == SwavEncoding::ImaAdpcm {
            Some(ImaAdpcmState::from_sample_data(self.data)?)
        } else {
            None
        };

        Ok(SwavPlaybackCursor {
            sample: self,
            sample_count,
            position: 0,
            loop_start_sample_index,
            adpcm_state,
            loop_adpcm_state: None,
            finished: sample_count == 0,
        })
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

    /// Quantidade de amostras PCM16 que uma passagem decodificada produzirá.
    ///
    /// O estado inicial ADPCM não é emitido como uma amostra; cada nibble
    /// codificado produz exatamente um valor PCM16.
    pub fn decoded_sample_count(self) -> Result<usize, SwavError> {
        match self.encoding {
            SwavEncoding::Pcm8 => Ok(self.data.len()),
            SwavEncoding::Pcm16 => Ok(self.data.len() / 2),
            SwavEncoding::ImaAdpcm => self
                .data
                .len()
                .checked_sub(ADPCM_PREDICTOR_HEADER_SIZE)
                .and_then(|length| length.checked_mul(2))
                .ok_or(SwavError::SampleDataSizeOverflow),
        }
    }

    /// Decodifica uma passagem da amostra para PCM16 assinado.
    ///
    /// A saída não repete o ponto de loop nem faz reamostragem. A chamada usa
    /// MAX_SWAV_DECODED_SAMPLES como limite defensivo de alocação.
    pub fn decode(self) -> Result<Vec<i16>, SwavError> {
        self.decode_with_limit(MAX_SWAV_DECODED_SAMPLES)
    }

    /// Decodifica uma passagem com limite explícito de amostras PCM16.
    ///
    /// PCM8 assinado é expandido por 256, PCM16 é lido em little-endian e
    /// IMA-ADPCM usa o estado de quatro bytes seguido por nibbles low-first.
    /// O estado preditor inicial não é incluído na saída.
    pub fn decode_with_limit(self, maximum_samples: usize) -> Result<Vec<i16>, SwavError> {
        let sample_count = self.decoded_sample_count()?;
        if sample_count > maximum_samples {
            return Err(SwavError::DecodedSampleLimitExceeded {
                sample_count,
                maximum: maximum_samples,
            });
        }

        let mut output = Vec::new();
        output
            .try_reserve_exact(sample_count)
            .map_err(|_| SwavError::SampleDecodeAllocationFailed)?;

        match self.encoding {
            SwavEncoding::Pcm8 => {
                output.extend(
                    self.data
                        .iter()
                        .map(|sample| i16::from(*sample as i8) * 256),
                );
            }
            SwavEncoding::Pcm16 => {
                output.extend(
                    self.data
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|sample| i16::from_le_bytes(*sample)),
                );
            }
            SwavEncoding::ImaAdpcm => decode_ima_adpcm(self.data, &mut output)?,
        }

        Ok(output)
    }
}

/// Cursor de reprodução SWAV que produz PCM16 em blocos sem alocar buffers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwavPlaybackCursor<'a> {
    sample: SwavSample<'a>,
    sample_count: usize,
    position: usize,
    loop_start_sample_index: Option<usize>,
    adpcm_state: Option<ImaAdpcmState>,
    loop_adpcm_state: Option<ImaAdpcmState>,
    finished: bool,
}

impl SwavPlaybackCursor<'_> {
    /// Escreve até `output.len()` amostras PCM16 e retorna quantas foram escritas.
    ///
    /// Samples sem loop param no fim e deixam o restante do buffer inalterado.
    /// Samples com loop repetem a região declarada, inclusive quando o fim
    /// ocorre no meio de uma chamada. O estado do ADPCM é mantido entre blocos.
    pub fn render(&mut self, output: &mut [i16]) -> usize {
        let mut written = 0;

        while written < output.len() && !self.finished {
            if self.position >= self.sample_count {
                let Some(loop_start) = self.loop_start_sample_index else {
                    self.finished = true;
                    break;
                };

                self.position = loop_start;
                if self.sample.encoding == SwavEncoding::ImaAdpcm {
                    let Some(loop_state) = self.loop_adpcm_state else {
                        // A loop state must have been captured while decoding
                        // the intro. Stop safely rather than restart from a
                        // different ADPCM predictor and click at the boundary.
                        self.finished = true;
                        break;
                    };
                    self.adpcm_state = Some(loop_state);
                }
            }

            let Some(value) = self.next_sample() else {
                self.finished = true;
                break;
            };
            output[written] = value;
            written += 1;
            self.position += 1;

            if self.loop_start_sample_index == Some(self.position)
                && self.sample.encoding == SwavEncoding::ImaAdpcm
            {
                self.loop_adpcm_state = self.adpcm_state;
            }

            if self.position >= self.sample_count && self.loop_start_sample_index.is_none() {
                self.finished = true;
            }
        }

        written
    }

    /// Índice PCM16 da próxima amostra a ser emitida.
    #[must_use]
    pub const fn position(&self) -> usize {
        self.position
    }

    /// Indica que um sample sem loop já foi inteiramente emitido.
    #[must_use]
    pub const fn is_finished(&self) -> bool {
        self.finished
    }

    fn next_sample(&mut self) -> Option<i16> {
        match self.sample.encoding {
            SwavEncoding::Pcm8 => {
                let value = *self.sample.data.get(self.position)?;
                Some(i16::from(value as i8) * 256)
            }
            SwavEncoding::Pcm16 => {
                let offset = self.position.checked_mul(2)?;
                let bytes = self.sample.data.get(offset..offset + 2)?;
                Some(i16::from_le_bytes([bytes[0], bytes[1]]))
            }
            SwavEncoding::ImaAdpcm => {
                let encoded = self.sample.data.get(ADPCM_PREDICTOR_HEADER_SIZE..)?;
                let byte = *encoded.get(self.position / 2)?;
                let nibble = if self.position & 1 == 0 {
                    byte & 0x0F
                } else {
                    byte >> 4
                };
                self.adpcm_state.as_mut().map(|state| state.decode_nibble(nibble))
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ImaAdpcmState {
    predictor: i32,
    step_index: u8,
}

impl ImaAdpcmState {
    fn from_sample_data(data: &[u8]) -> Result<Self, SwavError> {
        if data.len() < ADPCM_PREDICTOR_HEADER_SIZE {
            return Err(SwavError::TruncatedSampleData {
                required: ADPCM_PREDICTOR_HEADER_SIZE,
                available: data.len(),
            });
        }

        let step_index = data[2];
        if usize::from(step_index) >= IMA_STEP_TABLE.len() {
            return Err(SwavError::InvalidAdpcmStepIndex(step_index));
        }

        Ok(Self {
            predictor: i32::from(i16::from_le_bytes([data[0], data[1]])),
            step_index,
        })
    }

    fn decode_nibble(&mut self, nibble: u8) -> i16 {
        let step = IMA_STEP_TABLE[usize::from(self.step_index)];
        let mut difference = step >> 3;
        if nibble & 0x01 != 0 {
            difference += step >> 2;
        }
        if nibble & 0x02 != 0 {
            difference += step >> 1;
        }
        if nibble & 0x04 != 0 {
            difference += step;
        }

        if nibble & 0x08 != 0 {
            // A subtraction saturates at -0x7FFF; an initial -0x8000
            // remains possible until a negative difference is applied.
            self.predictor = (self.predictor - difference).max(-0x7FFF);
        } else {
            self.predictor = (self.predictor + difference).min(0x7FFF);
        }

        let adjustment = i16::from(IMA_INDEX_TABLE[usize::from(nibble)]);
        self.step_index = (i16::from(self.step_index) + adjustment).clamp(0, 88) as u8;
        self.predictor as i16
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

fn decode_ima_adpcm(data: &[u8], output: &mut Vec<i16>) -> Result<(), SwavError> {
    let mut state = ImaAdpcmState::from_sample_data(data)?;
    for byte in &data[ADPCM_PREDICTOR_HEADER_SIZE..] {
        let value = *byte;
        output.push(state.decode_nibble(value & 0x0F));
        output.push(state.decode_nibble(value >> 4));
    }
    Ok(())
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

    #[test]
    fn decodes_signed_pcm8_and_little_endian_pcm16() {
        let pcm8 = make_sample_info(
            SwavEncoding::Pcm8,
            0,
            22_050,
            0,
            1,
            &[0x80, 0xFF, 0x00, 0x7F],
        );
        assert_eq!(
            SwavSample::parse(&pcm8).unwrap().decode().unwrap(),
            [-32_768, -256, 0, 32_512]
        );

        let pcm16 = make_sample_info(
            SwavEncoding::Pcm16,
            0,
            22_050,
            0,
            1,
            &[0x00, 0x80, 0xFF, 0x7F],
        );
        assert_eq!(
            SwavSample::parse(&pcm16).unwrap().decode().unwrap(),
            [-32_768, 32_767]
        );
    }

    #[test]
    fn converts_loop_word_offsets_to_pcm_sample_indices_per_encoding() {
        let pcm8 = make_sample_info(SwavEncoding::Pcm8, 1, 22_050, 1, 2, &[0; 8]);
        let pcm16 = make_sample_info(SwavEncoding::Pcm16, 1, 22_050, 1, 2, &[0; 8]);
        let adpcm = make_sample_info(SwavEncoding::ImaAdpcm, 1, 22_050, 2, 2, &[0; 12]);

        assert_eq!(
            SwavSample::parse(&pcm8).unwrap().loop_start_sample_index(),
            Some(4)
        );
        assert_eq!(
            SwavSample::parse(&pcm16).unwrap().loop_start_sample_index(),
            Some(2)
        );
        assert_eq!(
            SwavSample::parse(&adpcm).unwrap().loop_start_sample_index(),
            Some(9)
        );

        let one_shot = make_sample_info(SwavEncoding::Pcm8, 0, 22_050, 0, 1, &[0; 4]);
        assert_eq!(
            SwavSample::parse(&one_shot)
                .unwrap()
                .loop_start_sample_index(),
            None
        );
    }

    #[test]
    fn decodes_ima_adpcm_low_nibble_first_without_emitting_initial_state() {
        let data = [0xE8, 0x03, 0x00, 0x00, 0x10, 0x00, 0x00, 0x00];
        let sample = make_sample_info(SwavEncoding::ImaAdpcm, 0, 22_050, 0, 1, &data);
        let decoded = SwavSample::parse(&sample).unwrap().decode().unwrap();

        assert_eq!(decoded.len(), 8);
        assert_eq!(&decoded[..2], &[1_000, 1_001]);
        assert!(decoded[2..].iter().all(|value| *value == 1_001));
    }

    #[test]
    fn adpcm_preserves_initial_negative_full_scale_until_negative_saturation() {
        let data = [0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00];
        let sample = make_sample_info(SwavEncoding::ImaAdpcm, 0, 22_050, 0, 1, &data);
        assert_eq!(
            SwavSample::parse(&sample).unwrap().decode().unwrap(),
            [-32_768; 8]
        );
    }

    #[test]
    fn rejects_invalid_adpcm_step_index_and_excessive_decode_size() {
        let data = [0x00, 0x00, 89, 0x00, 0x00, 0x00, 0x00, 0x00];
        let sample = make_sample_info(SwavEncoding::ImaAdpcm, 0, 22_050, 0, 1, &data);
        assert!(matches!(
            SwavSample::parse(&sample).unwrap().decode(),
            Err(SwavError::InvalidAdpcmStepIndex(89))
        ));

        let pcm8 = make_sample_info(SwavEncoding::Pcm8, 0, 22_050, 0, 1, &[0, 1, 2, 3]);
        assert!(matches!(
            SwavSample::parse(&pcm8).unwrap().decode_with_limit(3),
            Err(SwavError::DecodedSampleLimitExceeded {
                sample_count: 4,
                maximum: 3
            })
        ));
    }
    #[test]
    fn rejects_adpcm_loop_offsets_that_point_into_the_state_header_or_past_data() {
        let zero_offset = make_sample_info(
            SwavEncoding::ImaAdpcm,
            1,
            22_050,
            0,
            1,
            &[0; 8],
        );
        assert!(matches!(
            SwavSample::parse(&zero_offset),
            Err(SwavError::LoopOffsetOutOfRange { .. })
        ));

        let past_end = make_sample_info(
            SwavEncoding::ImaAdpcm,
            1,
            22_050,
            2,
            1,
            &[0; 8],
        );
        assert!(matches!(
            SwavSample::parse(&past_end),
            Err(SwavError::LoopOffsetOutOfRange { .. })
        ));
    }

    #[test]
    fn pcm_playback_cursor_repeats_only_the_declared_region_across_chunks() {
        let data = [0, 1, 2, 3, 4, 5, 6, 7];
        let sample_bytes = make_sample_info(SwavEncoding::Pcm8, 1, 22_050, 1, 2, &data);
        let sample = SwavSample::parse(&sample_bytes).unwrap();
        let mut cursor = sample.playback_cursor().unwrap();
        let mut output = [i16::MIN; 12];

        assert_eq!(cursor.render(&mut output[..6]), 6);
        assert_eq!(cursor.render(&mut output[6..]), 6);
        assert_eq!(
            output,
            [0, 256, 512, 768, 1024, 1280, 1536, 1792, 1024, 1280, 1536, 1792]
        );
        assert!(!cursor.is_finished());
    }

    #[test]
    fn adpcm_loop_restores_predictor_and_step_index_at_the_loop_point() {
        let data = [0xE8, 0x03, 0x00, 0x00, 0x10, 0x32, 0x54, 0x76, 0x10, 0x32, 0x54, 0x76];
        let sample_bytes = make_sample_info(
            SwavEncoding::ImaAdpcm,
            1,
            22_050,
            1,
            2,
            &data,
        );
        let sample = SwavSample::parse(&sample_bytes).unwrap();
        let pass = sample.decode().unwrap();
        let mut expected = pass.clone();
        expected.extend_from_slice(&pass[1..5]);

        let mut cursor = sample.playback_cursor().unwrap();
        let mut actual = [0_i16; 20];
        assert_eq!(cursor.render(&mut actual), actual.len());
        assert_eq!(actual.as_slice(), expected.as_slice());
    }

    #[test]
    fn playback_cursor_output_is_identical_for_whole_and_split_render_calls() {
        let pcm_data = [0, 3, 9, 15, 24, 32, 48, 63];
        let pcm_bytes = make_sample_info(SwavEncoding::Pcm8, 1, 22_050, 1, 2, &pcm_data);
        let adpcm_data = [0xE8, 0x03, 0x00, 0x00, 0x10, 0x32, 0x54, 0x76, 0x10, 0x32, 0x54, 0x76];
        let adpcm_bytes = make_sample_info(
            SwavEncoding::ImaAdpcm,
            1,
            22_050,
            1,
            2,
            &adpcm_data,
        );

        for bytes in [&pcm_bytes, &adpcm_bytes] {
            let sample = SwavSample::parse(bytes).unwrap();
            let mut whole_cursor = sample.playback_cursor().unwrap();
            let mut split_cursor = sample.playback_cursor().unwrap();
            let mut whole = [0_i16; 29];
            let mut split = [0_i16; 29];

            assert_eq!(whole_cursor.render(&mut whole), whole.len());
            let mut written = 0;
            for length in [1, 2, 5, 3, 7, 11] {
                written += split_cursor.render(&mut split[written..written + length]);
            }

            assert_eq!(written, split.len());
            assert_eq!(split, whole);
        }
    }

    #[test]
    fn one_shot_playback_cursor_stops_and_leaves_unwritten_output_untouched() {
        let data = [0x10, 0x20, 0x30, 0x40];
        let sample_bytes = make_sample_info(SwavEncoding::Pcm8, 0, 22_050, 0, 1, &data);
        let sample = SwavSample::parse(&sample_bytes).unwrap();
        let mut cursor = sample.playback_cursor().unwrap();
        let mut output = [0x1234_i16; 7];

        assert_eq!(cursor.render(&mut output), 4);
        assert!(cursor.is_finished());
        assert_eq!(&output[..4], &[4096, 8192, 12_288, 16_384]);
        assert_eq!(&output[4..], &[0x1234; 3]);
        assert_eq!(cursor.render(&mut output), 0);
    }


}
