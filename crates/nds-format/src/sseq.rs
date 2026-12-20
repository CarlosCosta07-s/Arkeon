//! Leitor zero-copy de arquivos SSEQ e decodificador de comandos.
//!
//! Este módulo valida o contêiner Nitro e expõe a sequência como bytes
//! emprestados. A decodificação é pontual: offsets de trilha e de controle
//! permanecem relativos ao início dos comandos, sem executar o sequenciador.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::{NitroResourceError, NitroResourceFile};

const SSEQ_SIGNATURE: [u8; 4] = *b"SSEQ";
const DATA_SIGNATURE: [u8; 4] = *b"DATA";
const SSEQ_VERSION: u16 = 0x0100;
const SSEQ_HEADER_SIZE: usize = 0x10;
const DATA_HEADER_SIZE: usize = 0x08;
const DATA_PREFIX_SIZE: usize = 0x04;

/// Número máximo de bytes aceitos em um valor variável VL do SSEQ.
pub const MAX_SSEQ_VARIABLE_LENGTH_BYTES: usize = 4;

/// Erros de validação do contêiner SSEQ ou de decodificação de comandos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SseqError {
    /// O contêiner Nitro não pôde ser interpretado.
    Nitro(NitroResourceError),
    /// A assinatura principal não corresponde a SSEQ.
    WrongFileSignature([u8; 4]),
    /// A versão do formato não é a versão 1.0 esperada.
    UnsupportedVersion(u16),
    /// O cabeçalho SSEQ não possui 16 bytes.
    InvalidHeaderSize(u16),
    /// SSEQ deve conter exatamente um bloco.
    InvalidBlockCount(u16),
    /// O único bloco não é DATA.
    WrongDataSignature([u8; 4]),
    /// O cabeçalho DATA não contém o campo de offset completo.
    TruncatedDataHeader {
        /// Bytes disponíveis no payload DATA.
        available: usize,
        /// Bytes necessários para o cabeçalho DATA.
        required: usize,
    },
    /// O offset absoluto da sequência aponta para o cabeçalho ou para fora de DATA.
    InvalidSequenceDataOffset {
        /// Offset absoluto declarado no arquivo.
        declared: u32,
        /// Primeiro offset absoluto que pode conter comandos.
        minimum: usize,
        /// Primeiro offset após o payload DATA.
        end: usize,
    },
    /// O arquivo não contém bytes de comandos depois do offset inicial.
    EmptySequenceData,
    /// O offset de um comando está fora da sequência.
    CommandOffsetOutOfRange {
        /// Offset relativo solicitado.
        offset: usize,
        /// Comprimento da área de comandos.
        data_length: usize,
    },
    /// O comando não contém todos os parâmetros exigidos.
    TruncatedCommand {
        /// Offset relativo do opcode.
        offset: usize,
        /// Opcode que iniciou o comando.
        opcode: u8,
        /// Número de bytes que ainda deveriam estar disponíveis.
        required: usize,
        /// Número de bytes restantes.
        available: usize,
    },
    /// O valor VL excedeu o limite de bytes sem terminar.
    VariableLengthTooLong {
        /// Offset relativo do opcode que contém o VL.
        offset: usize,
        /// Quantidade máxima de bytes permitida.
        maximum: usize,
    },
    /// O opcode não é conhecido ou sua expressão não tem largura confiável.
    UnsupportedOpcode {
        /// Offset relativo do opcode.
        offset: usize,
        /// Byte de comando encontrado.
        opcode: u8,
    },
    /// Um prefixo A0/A1/A2 antecede um comando que não pode recebê-lo.
    InvalidPrefixTarget {
        /// Offset relativo do primeiro prefixo.
        offset: usize,
        /// Byte do prefixo recusado.
        prefix: u8,
        /// Opcode encontrado depois do prefixo.
        opcode: u8,
    },
    /// Um comando de fluxo aponta para fora da área de comandos.
    InvalidControlFlowTarget {
        /// Offset relativo do comando que contém a referência.
        command_offset: usize,
        /// Offset relativo declarado pelo comando.
        target_offset: usize,
        /// Comprimento da área de comandos.
        data_length: usize,
    },
}

impl Display for SseqError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nitro(error) => write!(formatter, "contêiner Nitro inválido: {error}"),
            Self::WrongFileSignature(signature) => write!(
                formatter,
                "assinatura SSEQ inválida: {}",
                String::from_utf8_lossy(signature)
            ),
            Self::UnsupportedVersion(version) => {
                write!(formatter, "versão SSEQ não suportada: {version:#06x}")
            }
            Self::InvalidHeaderSize(size) => {
                write!(
                    formatter,
                    "cabeçalho SSEQ deve ter 0x10 bytes, recebeu {size:#x}"
                )
            }
            Self::InvalidBlockCount(count) => {
                write!(formatter, "SSEQ deve conter um bloco DATA, recebeu {count}")
            }
            Self::WrongDataSignature(signature) => write!(
                formatter,
                "bloco SSEQ inválido: esperado DATA, recebido {}",
                String::from_utf8_lossy(signature)
            ),
            Self::TruncatedDataHeader {
                available,
                required,
            } => write!(
                formatter,
                "cabeçalho DATA truncado: {available} bytes disponíveis, {required} necessários"
            ),
            Self::InvalidSequenceDataOffset {
                declared,
                minimum,
                end,
            } => write!(
                formatter,
                "offset de comandos SSEQ inválido: {declared:#x}; faixa permitida {minimum:#x}..{end:#x}"
            ),
            Self::EmptySequenceData => {
                formatter.write_str("SSEQ não contém bytes de comandos após o offset inicial")
            }
            Self::CommandOffsetOutOfRange {
                offset,
                data_length,
            } => write!(
                formatter,
                "offset de comando {offset:#x} fora da sequência de {data_length:#x} bytes"
            ),
            Self::TruncatedCommand {
                offset,
                opcode,
                required,
                available,
            } => write!(
                formatter,
                "comando {opcode:#04x} em {offset:#x} truncado: precisa de {required} bytes, restam {available}"
            ),
            Self::VariableLengthTooLong { offset, maximum } => write!(
                formatter,
                "VL no comando em {offset:#x} excede o limite de {maximum} bytes"
            ),
            Self::UnsupportedOpcode { offset, opcode } => write!(
                formatter,
                "opcode SSEQ {opcode:#04x} em {offset:#x} não pode ser decodificado com segurança"
            ),
            Self::InvalidPrefixTarget {
                offset,
                prefix,
                opcode,
            } => write!(
                formatter,
                "prefixo SSEQ {prefix:#04x} em {offset:#x} não se aplica ao opcode {opcode:#04x}"
            ),
            Self::InvalidControlFlowTarget {
                command_offset,
                target_offset,
                data_length,
            } => write!(
                formatter,
                "comando em {command_offset:#x} aponta para {target_offset:#x}, fora dos {data_length:#x} bytes da sequência"
            ),
        }
    }
}

impl Error for SseqError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Nitro(error) => Some(error),
            _ => None,
        }
    }
}

impl From<NitroResourceError> for SseqError {
    fn from(value: NitroResourceError) -> Self {
        Self::Nitro(value)
    }
}

/// Operação sobre uma variável local da trilha SSEQ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SseqVariableOperation {
    /// Substitui a variável pelo valor.
    Set,
    /// Soma o valor à variável.
    Add,
    /// Subtrai o valor da variável.
    Subtract,
    /// Multiplica a variável pelo valor.
    Multiply,
    /// Divide a variável pelo valor.
    Divide,
    /// Aplica o comando de deslocamento.
    Shift,
    /// Sorteia um valor limitado pelo operando.
    Random,
}

/// Relação usada para atualizar a flag condicional da trilha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SseqComparison {
    /// Igual.
    Equal,
    /// Maior ou igual.
    GreaterOrEqual,
    /// Maior.
    Greater,
    /// Menor ou igual.
    LessOrEqual,
    /// Menor.
    Less,
    /// Diferente.
    NotEqual,
}

/// Parâmetro de trilha ou do player alterado por um comando SSEQ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SseqParameter {
    /// Pan da trilha.
    Pan,
    /// Volume da trilha.
    Volume,
    /// Volume principal do player.
    MainVolume,
    /// Transposição em semitons.
    Transpose,
    /// Pitch bend.
    PitchBend,
    /// Alcance do pitch bend.
    BendRange,
    /// Prioridade da trilha.
    Priority,
    /// Espera pela conclusão de uma nota.
    NoteWait,
    /// Mantém a nota anterior ligada entre notas sucessivas.
    Tie,
    /// Valor de portamento.
    Portamento,
    /// Profundidade da modulação.
    ModDepth,
    /// Velocidade da modulação.
    ModSpeed,
    /// Tipo de modulação.
    ModType,
    /// Alcance da modulação.
    ModRange,
    /// Ativa ou desativa portamento.
    PortamentoSwitch,
    /// Tempo de portamento.
    PortamentoTime,
    /// Parâmetro de ataque do envelope.
    Attack,
    /// Parâmetro de decaimento do envelope.
    Decay,
    /// Parâmetro de sustentação do envelope.
    Sustain,
    /// Parâmetro de liberação do envelope.
    Release,
    /// Número de repetições do próximo loop.
    LoopStart,
    /// Segundo volume da trilha.
    Volume2,
    /// Imprime uma variável no depurador.
    PrintVariable,
    /// Atraso antes da modulação.
    ModDelay,
    /// Tempo da sequência.
    Tempo,
    /// Pitch sweep.
    SweepPitch,
}

/// Comando SSEQ decodificado, sem executar seus efeitos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SseqCommandKind {
    /// Toca uma tecla por uma duração em ticks.
    Note {
        /// Nota MIDI (0–127).
        key: u8,
        /// Velocidade da nota.
        velocity: u8,
        /// Duração em ticks codificada por VL.
        duration: u32,
    },
    /// Espera um número de ticks antes do próximo comando.
    Wait {
        /// Duração em ticks codificada por VL.
        duration: u32,
    },
    /// Seleciona um instrumento do banco SBNK.
    Program {
        /// Seleção de banco MIDI codificada no comando 0x81.
        bank_id: u32,
        /// Índice do instrumento no banco.
        instrument_id: u8,
    },
    /// Cria/abre outra trilha na posição indicada.
    OpenTrack {
        /// Identificador de trilha.
        track: u8,
        /// Offset relativo ao início dos comandos SSEQ.
        target: u32,
    },
    /// Salta para outro offset da trilha atual.
    Jump {
        /// Offset relativo ao início dos comandos SSEQ.
        target: u32,
    },
    /// Chama uma sub-rotina e aguarda Return.
    Call {
        /// Offset relativo ao início dos comandos SSEQ.
        target: u32,
    },
    /// Executa uma operação aritmética sobre variável da trilha.
    Variable {
        /// Operação solicitada.
        operation: SseqVariableOperation,
        /// Índice da variável.
        variable: u8,
        /// Operando assinado de 16 bits.
        value: i16,
    },
    /// Compara uma variável com um operando.
    Compare {
        /// Relação usada na comparação.
        comparison: SseqComparison,
        /// Índice da variável.
        variable: u8,
        /// Operando assinado de 16 bits.
        value: i16,
    },
    /// Altera um parâmetro do player ou da trilha.
    Parameter {
        /// Parâmetro alterado.
        parameter: SseqParameter,
        /// Valor bruto interpretado conforme o parâmetro.
        value: i16,
    },
    /// Fecha o bloco de repetição atual.
    LoopEnd,
    /// Retorna da chamada SSEQ atual.
    Return,
    /// Define a máscara de trilhas alocadas.
    AllocateTracks {
        /// Máscara de 16 bits, um bit por trilha.
        mask: u16,
    },
    /// Encerra a trilha ou sequência atual.
    End,
}

/// Origem do último argumento quando ele não está escrito no comando.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SseqOperandSource {
    /// Prefixo A0: sorteio entre dois limites.
    Random {
        /// Primeiro limite.
        minimum: i16,
        /// Segundo limite.
        maximum: i16,
    },
    /// Prefixo A1: valor atual de uma variável.
    Variable {
        /// Índice da variável.
        index: u8,
    },
}

impl SseqCommandKind {
    /// Substitui o último argumento por um valor obtido em tempo de execução.
    ///
    /// Argumentos de 8 bits usam o byte baixo; durações e programas negativos
    /// viram zero. Comandos sem argumento substituível não mudam.
    #[must_use]
    pub(crate) fn with_last_argument(mut self, argument: i16) -> Self {
        let unsigned = u32::try_from(argument).unwrap_or(0);
        match &mut self {
            Self::Note { duration, .. } | Self::Wait { duration } => *duration = unsigned,
            Self::Program {
                bank_id,
                instrument_id,
            } => {
                *bank_id = unsigned >> 7;
                *instrument_id = (unsigned & 0x7F) as u8;
            }
            Self::Variable { value, .. } | Self::Compare { value, .. } => *value = argument,
            Self::Parameter { parameter, value } => {
                *value = match parameter {
                    SseqParameter::Transpose | SseqParameter::PitchBend => {
                        i16::from(argument as i8)
                    }
                    SseqParameter::ModDelay | SseqParameter::Tempo | SseqParameter::SweepPitch => {
                        argument
                    }
                    _ => i16::from(argument as u8),
                };
            }
            _ => {}
        }
        self
    }
}

/// Um comando decodificado e seus limites dentro da área SSEQ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SseqCommand {
    offset: usize,
    next_offset: usize,
    kind: SseqCommandKind,
    conditional: bool,
    operand_source: Option<SseqOperandSource>,
}

impl SseqCommand {
    /// Offset relativo do opcode dentro da sequência.
    #[must_use]
    pub const fn offset(self) -> usize {
        self.offset
    }

    /// Offset relativo imediatamente após os parâmetros do comando.
    #[must_use]
    pub const fn next_offset(self) -> usize {
        self.next_offset
    }

    /// Indica o prefixo A2: executar somente se a condição da trilha valer.
    #[must_use]
    pub const fn conditional(self) -> bool {
        self.conditional
    }

    /// Origem do último argumento sob os prefixos A0/A1.
    ///
    /// Quando presente, o campo correspondente em `kind` vale zero até o
    /// sequenciador resolver o valor.
    #[must_use]
    pub const fn operand_source(self) -> Option<SseqOperandSource> {
        self.operand_source
    }

    /// Comando tipado, sem aplicá-lo ao estado da trilha.
    #[must_use]
    pub const fn kind(self) -> SseqCommandKind {
        self.kind
    }
}

/// Arquivo SSEQ validado, com bytes de comando emprestados da entrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SseqFile<'a> {
    data_offset: u32,
    command_data: &'a [u8],
}

impl<'a> SseqFile<'a> {
    /// Valida um SSEQ standalone e expõe sua área de comandos sem cópia.
    ///
    /// O arquivo deve conter um cabeçalho Nitro 1.0 de 16 bytes e um único
    /// bloco DATA. O offset do início da sequência é absoluto no arquivo;
    /// offsets OpenTrack/Jump/Call lidos posteriormente são relativos ao
    /// primeiro byte dessa área de comandos.
    ///
    /// # Errors
    ///
    /// Retorna SseqError se o contêiner, cabeçalho, bloco DATA ou offset
    /// inicial estiver ausente, truncado ou inconsistente.
    pub fn parse(input: &'a [u8]) -> Result<Self, SseqError> {
        let resource = NitroResourceFile::parse(input)?;
        let signature = resource.signature();
        if signature != SSEQ_SIGNATURE {
            return Err(SseqError::WrongFileSignature(signature));
        }
        if resource.version() != SSEQ_VERSION {
            return Err(SseqError::UnsupportedVersion(resource.version()));
        }
        if resource.header_size() != SSEQ_HEADER_SIZE {
            return Err(SseqError::InvalidHeaderSize(
                u16::try_from(resource.header_size()).unwrap_or(u16::MAX),
            ));
        }
        if resource.sections().len() != 1 {
            return Err(SseqError::InvalidBlockCount(
                u16::try_from(resource.sections().len()).unwrap_or(u16::MAX),
            ));
        }

        let data = &resource.sections()[0];
        if data.signature() != DATA_SIGNATURE {
            return Err(SseqError::WrongDataSignature(data.signature()));
        }
        let payload = data.payload();
        if payload.len() < DATA_PREFIX_SIZE {
            return Err(SseqError::TruncatedDataHeader {
                available: payload.len(),
                required: DATA_PREFIX_SIZE,
            });
        }

        let data_offset = read_u32_le(payload, 0);
        let payload_file_offset = data.offset().checked_add(DATA_HEADER_SIZE).ok_or(
            SseqError::InvalidSequenceDataOffset {
                declared: data_offset,
                minimum: usize::MAX,
                end: usize::MAX,
            },
        )?;
        let minimum_offset = payload_file_offset.checked_add(DATA_PREFIX_SIZE).ok_or(
            SseqError::InvalidSequenceDataOffset {
                declared: data_offset,
                minimum: usize::MAX,
                end: usize::MAX,
            },
        )?;
        let end_offset = payload_file_offset.checked_add(payload.len()).ok_or(
            SseqError::InvalidSequenceDataOffset {
                declared: data_offset,
                minimum: minimum_offset,
                end: usize::MAX,
            },
        )?;
        let absolute_offset =
            usize::try_from(data_offset).map_err(|_| SseqError::InvalidSequenceDataOffset {
                declared: data_offset,
                minimum: minimum_offset,
                end: end_offset,
            })?;
        if absolute_offset < minimum_offset || absolute_offset >= end_offset {
            return Err(SseqError::InvalidSequenceDataOffset {
                declared: data_offset,
                minimum: minimum_offset,
                end: end_offset,
            });
        }

        let relative_offset = absolute_offset - payload_file_offset;
        let command_data = &payload[relative_offset..];
        if command_data.is_empty() {
            return Err(SseqError::EmptySequenceData);
        }

        Ok(Self {
            data_offset,
            command_data,
        })
    }

    /// Offset absoluto do primeiro byte de comando dentro do arquivo SSEQ.
    #[must_use]
    pub const fn data_offset(self) -> u32 {
        self.data_offset
    }

    /// Bytes de comando, incluindo bytes de padding posteriores ao fim.
    ///
    /// Um leitor de trilha deve parar em End, não interpretar padding como
    /// novos comandos. A fatia permanece emprestada do arquivo de entrada.
    #[must_use]
    pub const fn command_data(self) -> &'a [u8] {
        self.command_data
    }

    /// Decodifica um único comando em um offset relativo à área de comandos.
    ///
    /// Não executa Jump, Call, OpenTrack, tempos ou parâmetros; devolve os
    /// offsets e a duração necessários para um sequenciador posterior.
    ///
    /// # Errors
    ///
    /// Retorna SseqError para offsets fora da área, comandos truncados,
    /// VL excessivo, destinos de fluxo inválidos ou opcodes não suportados.
    pub fn decode_command(self, offset: usize) -> Result<SseqCommand, SseqError> {
        if offset >= self.command_data.len() {
            return Err(SseqError::CommandOffsetOutOfRange {
                offset,
                data_length: self.command_data.len(),
            });
        }

        let mut reader = CommandReader {
            data: self.command_data,
            cursor: offset,
            command_offset: offset,
            opcode: 0,
        };
        let mut opcode = reader.read_u8()?;
        reader.opcode = opcode;

        // Ordem aceita: A2 (opcional), A0 ou A1 (opcional) e o comando.
        let conditional = opcode == 0xA2;
        if conditional {
            opcode = reader.read_u8()?;
            reader.opcode = opcode;
            if opcode == 0xA2 {
                return Err(SseqError::InvalidPrefixTarget {
                    offset,
                    prefix: 0xA2,
                    opcode,
                });
            }
        }
        let operand_prefix = match opcode {
            0xA0 | 0xA1 => {
                let prefix = opcode;
                opcode = reader.read_u8()?;
                reader.opcode = opcode;
                let replaceable = matches!(
                    opcode,
                    0x00..=0x81 | 0xB0..=0xB6 | 0xB8..=0xBD | 0xC0..=0xD6 | 0xE0 | 0xE1 | 0xE3
                );
                if !replaceable {
                    return Err(SseqError::InvalidPrefixTarget {
                        offset,
                        prefix,
                        opcode,
                    });
                }
                Some(prefix)
            }
            _ => None,
        };
        let immediate = operand_prefix.is_none();

        let kind = match opcode {
            0x00..=0x7F => SseqCommandKind::Note {
                key: opcode,
                velocity: reader.read_u8()?,
                duration: reader.variable_length_if(immediate)?,
            },
            0x80 => SseqCommandKind::Wait {
                duration: reader.variable_length_if(immediate)?,
            },
            0x81 => {
                let value = reader.variable_length_if(immediate)?;
                SseqCommandKind::Program {
                    bank_id: value >> 7,
                    instrument_id: (value & 0x7F) as u8,
                }
            }
            0x93 => {
                let track = reader.read_u8()?;
                let target = reader.read_u24()?;
                validate_target(self.command_data, offset, target)?;
                SseqCommandKind::OpenTrack { track, target }
            }
            0x94 => {
                let target = reader.read_u24()?;
                validate_target(self.command_data, offset, target)?;
                SseqCommandKind::Jump { target }
            }
            0x95 => {
                let target = reader.read_u24()?;
                validate_target(self.command_data, offset, target)?;
                SseqCommandKind::Call { target }
            }
            0xB0..=0xB6 => {
                let variable = reader.read_u8()?;
                let value = if immediate { reader.read_i16()? } else { 0 };
                let operation = match opcode {
                    0xB0 => SseqVariableOperation::Set,
                    0xB1 => SseqVariableOperation::Add,
                    0xB2 => SseqVariableOperation::Subtract,
                    0xB3 => SseqVariableOperation::Multiply,
                    0xB4 => SseqVariableOperation::Divide,
                    0xB5 => SseqVariableOperation::Shift,
                    _ => SseqVariableOperation::Random,
                };
                SseqCommandKind::Variable {
                    operation,
                    variable,
                    value,
                }
            }
            0xB8..=0xBD => {
                let variable = reader.read_u8()?;
                let value = if immediate { reader.read_i16()? } else { 0 };
                let comparison = match opcode {
                    0xB8 => SseqComparison::Equal,
                    0xB9 => SseqComparison::GreaterOrEqual,
                    0xBA => SseqComparison::Greater,
                    0xBB => SseqComparison::LessOrEqual,
                    0xBC => SseqComparison::Less,
                    _ => SseqComparison::NotEqual,
                };
                SseqCommandKind::Compare {
                    comparison,
                    variable,
                    value,
                }
            }
            0xC0..=0xCF => {
                let parameter = parameter_for_opcode(opcode);
                let value = match opcode {
                    _ if !immediate => 0,
                    0xC3 | 0xC4 => i16::from(reader.read_i8()?),
                    _ => i16::from(reader.read_u8()?),
                };
                SseqCommandKind::Parameter { parameter, value }
            }
            0xD0..=0xD6 => {
                let parameter = parameter_for_opcode(opcode);
                SseqCommandKind::Parameter {
                    parameter,
                    value: if immediate {
                        i16::from(reader.read_u8()?)
                    } else {
                        0
                    },
                }
            }
            0xE0 | 0xE1 | 0xE3 => {
                let parameter = parameter_for_opcode(opcode);
                SseqCommandKind::Parameter {
                    parameter,
                    value: if immediate { reader.read_i16()? } else { 0 },
                }
            }
            0xFC => SseqCommandKind::LoopEnd,
            0xFD => SseqCommandKind::Return,
            0xFE => SseqCommandKind::AllocateTracks {
                mask: reader.read_u16()?,
            },
            0xFF => SseqCommandKind::End,
            _ => {
                return Err(SseqError::UnsupportedOpcode { offset, opcode });
            }
        };

        // Os limites do A0 e o índice do A1 ocupam o lugar do último argumento.
        let operand_source = match operand_prefix {
            Some(0xA0) => Some(SseqOperandSource::Random {
                minimum: reader.read_i16()?,
                maximum: reader.read_i16()?,
            }),
            Some(_) => Some(SseqOperandSource::Variable {
                index: reader.read_u8()?,
            }),
            None => None,
        };

        Ok(SseqCommand {
            conditional,
            operand_source,
            offset,
            next_offset: reader.cursor,
            kind,
        })
    }
}

struct CommandReader<'a> {
    data: &'a [u8],
    cursor: usize,
    command_offset: usize,
    opcode: u8,
}

impl CommandReader<'_> {
    fn read_bytes(&mut self, count: usize) -> Result<&[u8], SseqError> {
        let available = self.data.len().saturating_sub(self.cursor);
        if available < count {
            return Err(SseqError::TruncatedCommand {
                offset: self.command_offset,
                opcode: self.opcode,
                required: count,
                available,
            });
        }
        let end = self.cursor + count;
        let bytes = &self.data[self.cursor..end];
        self.cursor = end;
        Ok(bytes)
    }

    fn read_u8(&mut self) -> Result<u8, SseqError> {
        Ok(self.read_bytes(1)?[0])
    }

    fn read_i8(&mut self) -> Result<i8, SseqError> {
        Ok(self.read_u8()? as i8)
    }

    fn read_u16(&mut self) -> Result<u16, SseqError> {
        let bytes = self.read_bytes(2)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn read_i16(&mut self) -> Result<i16, SseqError> {
        Ok(self.read_u16()? as i16)
    }

    fn read_u24(&mut self) -> Result<u32, SseqError> {
        let bytes = self.read_bytes(3)?;
        Ok(u32::from(bytes[0]) | (u32::from(bytes[1]) << 8) | (u32::from(bytes[2]) << 16))
    }

    fn variable_length_if(&mut self, present: bool) -> Result<u32, SseqError> {
        if present {
            self.read_variable_length()
        } else {
            Ok(0)
        }
    }

    fn read_variable_length(&mut self) -> Result<u32, SseqError> {
        let mut value = 0_u32;
        for _ in 0..MAX_SSEQ_VARIABLE_LENGTH_BYTES {
            let byte = self.read_u8()?;
            value = (value << 7) | u32::from(byte & 0x7F);
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(SseqError::VariableLengthTooLong {
            offset: self.command_offset,
            maximum: MAX_SSEQ_VARIABLE_LENGTH_BYTES,
        })
    }
}

fn parameter_for_opcode(opcode: u8) -> SseqParameter {
    match opcode {
        0xC0 => SseqParameter::Pan,
        0xC1 => SseqParameter::Volume,
        0xC2 => SseqParameter::MainVolume,
        0xC3 => SseqParameter::Transpose,
        0xC4 => SseqParameter::PitchBend,
        0xC5 => SseqParameter::BendRange,
        0xC6 => SseqParameter::Priority,
        0xC7 => SseqParameter::NoteWait,
        0xC8 => SseqParameter::Tie,
        0xC9 => SseqParameter::Portamento,
        0xCA => SseqParameter::ModDepth,
        0xCB => SseqParameter::ModSpeed,
        0xCC => SseqParameter::ModType,
        0xCD => SseqParameter::ModRange,
        0xCE => SseqParameter::PortamentoSwitch,
        0xCF => SseqParameter::PortamentoTime,
        0xD0 => SseqParameter::Attack,
        0xD1 => SseqParameter::Decay,
        0xD2 => SseqParameter::Sustain,
        0xD3 => SseqParameter::Release,
        0xD4 => SseqParameter::LoopStart,
        0xD5 => SseqParameter::Volume2,
        0xD6 => SseqParameter::PrintVariable,
        0xE0 => SseqParameter::ModDelay,
        0xE1 => SseqParameter::Tempo,
        _ => SseqParameter::SweepPitch,
    }
}

fn validate_target(data: &[u8], command_offset: usize, target: u32) -> Result<(), SseqError> {
    let target_offset = usize::try_from(target).unwrap_or(usize::MAX);
    if target_offset >= data.len() {
        return Err(SseqError::InvalidControlFlowTarget {
            command_offset,
            target_offset,
            data_length: data.len(),
        });
    }
    Ok(())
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
    use super::*;

    fn put_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn put_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn make_sseq(commands: &[u8]) -> Vec<u8> {
        make_sseq_at(commands, 0x1C)
    }

    fn make_sseq_at(commands: &[u8], data_offset: u32) -> Vec<u8> {
        let prefix_size = usize::try_from(data_offset).expect("offset cabível") - 0x18;
        assert!(prefix_size >= DATA_PREFIX_SIZE);
        let payload_size = prefix_size + commands.len();
        let file_size = 0x18 + payload_size;
        let mut bytes = vec![0; file_size];

        bytes[0..4].copy_from_slice(&SSEQ_SIGNATURE);
        bytes[4..6].copy_from_slice(&[0xFF, 0xFE]);
        put_u16(&mut bytes, 6, SSEQ_VERSION);
        put_u32(
            &mut bytes,
            8,
            u32::try_from(file_size).expect("arquivo pequeno"),
        );
        put_u16(&mut bytes, 0x0C, SSEQ_HEADER_SIZE as u16);
        put_u16(&mut bytes, 0x0E, 1);

        bytes[0x10..0x14].copy_from_slice(&DATA_SIGNATURE);
        put_u32(
            &mut bytes,
            0x14,
            u32::try_from(8 + payload_size).expect("bloco pequeno"),
        );
        put_u32(&mut bytes, 0x18, data_offset);
        let command_start = usize::try_from(data_offset).expect("offset cabível");
        bytes[command_start..].copy_from_slice(commands);
        bytes
    }

    #[test]
    fn parses_sseq_and_keeps_command_data_borrowed() {
        let bytes = make_sseq(&[0x3C, 0x64, 0x81, 0x10, 0xFF]);
        let sequence = SseqFile::parse(&bytes).expect("SSEQ sintético válido");

        assert_eq!(sequence.data_offset(), 0x1C);
        assert_eq!(sequence.command_data(), &[0x3C, 0x64, 0x81, 0x10, 0xFF]);
        assert_eq!(
            sequence.decode_command(0).expect("nota válida").kind(),
            SseqCommandKind::Note {
                key: 0x3C,
                velocity: 0x64,
                duration: 0x90,
            }
        );
        assert_eq!(sequence.decode_command(0).unwrap().next_offset(), 4);
    }

    #[test]
    fn accepts_non_default_absolute_data_offset() {
        let bytes = make_sseq_at(&[0xFF, 0x00], 0x20);
        let sequence = SseqFile::parse(&bytes).expect("offset de dados válido");
        assert_eq!(sequence.data_offset(), 0x20);
        assert_eq!(sequence.command_data(), &[0xFF, 0x00]);
    }

    #[test]
    fn decodes_wait_program_and_variable_length_values() {
        let bytes = make_sseq(&[0x80, 0x81, 0x00, 0x81, 0x82, 0x2A, 0xFF]);
        let sequence = SseqFile::parse(&bytes).expect("SSEQ válido");

        let wait = sequence.decode_command(0).expect("wait válido");
        assert_eq!(wait.kind(), SseqCommandKind::Wait { duration: 128 });
        assert_eq!(wait.next_offset(), 3);

        assert_eq!(
            sequence.decode_command(3).unwrap().kind(),
            SseqCommandKind::Program {
                bank_id: 2,
                instrument_id: 0x2A,
            }
        );
    }

    #[test]
    fn decodes_track_control_targets_relative_to_command_data() {
        let commands = [
            0x93, 0x02, 0x0A, 0x00, 0x00, // OpenTrack -> offset 10
            0x94, 0x0A, 0x00, 0x00, // Jump -> offset 10
            0x95, 0x00, 0x00, 0x00, // Call -> offset 0
            0xFF, 0x00,
        ];
        let bytes = make_sseq(&commands);
        let sequence = SseqFile::parse(&bytes).unwrap();

        assert_eq!(
            sequence.decode_command(0).unwrap().kind(),
            SseqCommandKind::OpenTrack {
                track: 2,
                target: 10,
            }
        );
        assert_eq!(
            sequence.decode_command(5).unwrap().kind(),
            SseqCommandKind::Jump { target: 10 }
        );
        assert_eq!(
            sequence.decode_command(9).unwrap().kind(),
            SseqCommandKind::Call { target: 0 }
        );
    }

    #[test]
    fn decodes_signed_variables_and_track_parameters() {
        let commands = [
            0xB0, 0x03, 0xFF, 0xFE, // Set variable 3 = -257
            0xC3, 0xFE, // transpose -2
            0xE1, 0x78, 0x00, // tempo 120
        ];
        let bytes = make_sseq(&commands);
        let sequence = SseqFile::parse(&bytes).unwrap();

        assert_eq!(
            sequence.decode_command(0).unwrap().kind(),
            SseqCommandKind::Variable {
                operation: SseqVariableOperation::Set,
                variable: 3,
                value: -257,
            }
        );
        assert_eq!(
            sequence.decode_command(4).unwrap().kind(),
            SseqCommandKind::Parameter {
                parameter: SseqParameter::Transpose,
                value: -2,
            }
        );
        assert_eq!(
            sequence.decode_command(6).unwrap().kind(),
            SseqCommandKind::Parameter {
                parameter: SseqParameter::Tempo,
                value: 120,
            }
        );
    }

    #[test]
    fn decodes_end_return_loop_and_track_mask_commands() {
        let commands = [0xD4, 0x03, 0xFC, 0xFD, 0xFE, 0x34, 0x12, 0xFF];
        let bytes = make_sseq(&commands);
        let sequence = SseqFile::parse(&bytes).unwrap();

        assert_eq!(
            sequence.decode_command(0).unwrap().kind(),
            SseqCommandKind::Parameter {
                parameter: SseqParameter::LoopStart,
                value: 3,
            }
        );
        assert_eq!(
            sequence.decode_command(2).unwrap().kind(),
            SseqCommandKind::LoopEnd
        );
        assert_eq!(
            sequence.decode_command(3).unwrap().kind(),
            SseqCommandKind::Return
        );
        assert_eq!(
            sequence.decode_command(4).unwrap().kind(),
            SseqCommandKind::AllocateTracks { mask: 0x1234 }
        );
        assert_eq!(
            sequence.decode_command(7).unwrap().kind(),
            SseqCommandKind::End
        );
    }

    #[test]
    fn rejects_unknown_and_unresolved_expression_opcodes() {
        let bytes = make_sseq(&[0xE2, 0x00, 0x00, 0xFF]);
        let sequence = SseqFile::parse(&bytes).unwrap();
        assert_eq!(
            sequence.decode_command(0),
            Err(SseqError::UnsupportedOpcode {
                offset: 0,
                opcode: 0xE2,
            })
        );

        let bytes = make_sseq(&[0x82, 0xFF]);
        let sequence = SseqFile::parse(&bytes).unwrap();
        assert_eq!(
            sequence.decode_command(0),
            Err(SseqError::UnsupportedOpcode {
                offset: 0,
                opcode: 0x82,
            })
        );
    }

    #[test]
    fn decodes_prefixes_that_replace_or_guard_a_command() {
        let bytes = make_sseq(&[
            0xA0, 0x3C, 0x64, 0x05, 0x00, 0x09, 0x00, // nota com duração aleatória
            0xA2, 0xA1, 0xE1, 0x03, // se: andamento lido da variável 3
            0xE3, 0xC0, 0xFF, // sweep -64
            0xFF,
        ]);
        let sequence = SseqFile::parse(&bytes).unwrap();

        let note = sequence.decode_command(0).unwrap();
        assert!(!note.conditional());
        assert_eq!(
            note.operand_source(),
            Some(SseqOperandSource::Random {
                minimum: 5,
                maximum: 9,
            })
        );
        assert_eq!(note.next_offset(), 7);

        let tempo = sequence.decode_command(7).unwrap();
        assert!(tempo.conditional());
        assert_eq!(
            tempo.operand_source(),
            Some(SseqOperandSource::Variable { index: 3 })
        );
        assert_eq!(tempo.next_offset(), 11);

        assert_eq!(
            sequence.decode_command(11).unwrap().kind(),
            SseqCommandKind::Parameter {
                parameter: SseqParameter::SweepPitch,
                value: -64,
            }
        );
    }

    #[test]
    fn rejects_prefixes_without_a_valid_target() {
        for (commands, prefix, opcode) in [
            (&[0xA0, 0x94, 0x00, 0x00, 0x00][..], 0xA0, 0x94),
            (&[0xA1, 0xA2, 0xFF][..], 0xA1, 0xA2),
            (&[0xA2, 0xA2, 0xFF][..], 0xA2, 0xA2),
        ] {
            let bytes = make_sseq(commands);
            let sequence = SseqFile::parse(&bytes).unwrap();
            assert_eq!(
                sequence.decode_command(0),
                Err(SseqError::InvalidPrefixTarget {
                    offset: 0,
                    prefix,
                    opcode,
                })
            );
        }
    }

    #[test]
    fn rejects_truncated_commands_and_invalid_variable_lengths() {
        let bytes = make_sseq(&[0x3C, 0x64]);
        let sequence = SseqFile::parse(&bytes).unwrap();
        assert!(matches!(
            sequence.decode_command(0),
            Err(SseqError::TruncatedCommand {
                opcode: 0x3C,
                required: 1,
                available: 0,
                ..
            })
        ));

        let bytes = make_sseq(&[0x80, 0x80, 0x80, 0x80, 0x80, 0x00]);
        let sequence = SseqFile::parse(&bytes).unwrap();
        assert_eq!(
            sequence.decode_command(0),
            Err(SseqError::VariableLengthTooLong {
                offset: 0,
                maximum: MAX_SSEQ_VARIABLE_LENGTH_BYTES,
            })
        );
    }

    #[test]
    fn rejects_invalid_flow_targets_and_command_offsets() {
        let bytes = make_sseq(&[0x94, 0xFF, 0x00, 0x00]);
        let sequence = SseqFile::parse(&bytes).unwrap();
        assert_eq!(
            sequence.decode_command(0),
            Err(SseqError::InvalidControlFlowTarget {
                command_offset: 0,
                target_offset: 255,
                data_length: 4,
            })
        );
        assert_eq!(
            sequence.decode_command(4),
            Err(SseqError::CommandOffsetOutOfRange {
                offset: 4,
                data_length: 4,
            })
        );
    }

    #[test]
    fn rejects_invalid_file_and_data_headers() {
        let mut bytes = make_sseq(&[0xFF]);
        bytes[6] = 0x02;
        assert_eq!(
            SseqFile::parse(&bytes),
            Err(SseqError::UnsupportedVersion(0x0102))
        );

        let mut bytes = make_sseq(&[0xFF]);
        bytes[0..4].copy_from_slice(b"NOPE");
        assert_eq!(
            SseqFile::parse(&bytes),
            Err(SseqError::WrongFileSignature(*b"NOPE"))
        );

        let mut bytes = make_sseq(&[0xFF]);
        bytes[0x10..0x14].copy_from_slice(b"NOPE");
        assert_eq!(
            SseqFile::parse(&bytes),
            Err(SseqError::WrongDataSignature(*b"NOPE"))
        );

        let mut bytes = make_sseq(&[0xFF]);
        put_u32(&mut bytes, 0x18, 0x1B);
        assert!(matches!(
            SseqFile::parse(&bytes),
            Err(SseqError::InvalidSequenceDataOffset { .. })
        ));
    }
}
