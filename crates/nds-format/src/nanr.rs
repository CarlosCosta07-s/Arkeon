//! Leitor seguro do banco de animações NANR (Nitro Animation Runtime).
//!
//! O parser interpreta o contêiner Nitro RNAN, a seção KNBA, as sequências,
//! seus frames e os três formatos de propriedades conhecidos. Os dados são
//! lidos por fatias zero-copy; nenhum ponteiro do arquivo é convertido em
//! endereço host persistente e nenhuma estrutura é transmutada diretamente.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::{NitroResourceError, NitroResourceFile, NitroResourceKind};

const ANIMATION_BANK_SECTION_MAGIC: [u8; 4] = *b"KNBA";
const ANIMATION_BANK_HEADER_SIZE: usize = 0x18;
const SEQUENCE_SIZE: usize = 0x10;
const FRAME_SIZE: usize = 0x08;
const CELL_INDEX_PROPERTY_SIZE: usize = 0x02;
const TRANSLATION_PROPERTY_SIZE: usize = 0x08;
const AFFINE_PROPERTY_SIZE: usize = 0x10;

/// Tipo de propriedade armazenada em cada frame de uma sequência NANR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NanrAnimationType {
    /// O frame seleciona apenas um índice de célula.
    CellIndex,
    /// O frame seleciona uma célula e adiciona uma translação 2D.
    Translation,
    /// O frame seleciona uma célula e adiciona rotação, escala e translação.
    Affine,
    /// Tipo ainda não interpretado pelo Arkeon, preservado sem conversão.
    Other(u16),
}

impl NanrAnimationType {
    /// Valor bruto da enumeração no arquivo.
    #[must_use]
    pub const fn raw_value(self) -> u16 {
        match self {
            Self::CellIndex => 0,
            Self::Affine => 1,
            Self::Translation => 2,
            Self::Other(value) => value,
        }
    }

    const fn property_size(self) -> Option<usize> {
        match self {
            Self::CellIndex => Some(CELL_INDEX_PROPERTY_SIZE),
            Self::Translation => Some(TRANSLATION_PROPERTY_SIZE),
            Self::Affine => Some(AFFINE_PROPERTY_SIZE),
            Self::Other(_) => None,
        }
    }

    const fn required_alignment(self) -> usize {
        match self {
            Self::CellIndex | Self::Other(_) => 2,
            Self::Translation | Self::Affine => 4,
        }
    }
}

/// Objeto animado usado pela sequência: célula individual ou multicélula.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NanrCellType {
    /// Índices referem-se a uma entrada do banco NCER.
    Cell,
    /// Índices referem-se a uma entrada do banco NMCR.
    MultiCell,
    /// Tipo ainda não interpretado pelo Arkeon.
    Other(u16),
}

impl NanrCellType {
    /// Valor bruto da enumeração no arquivo.
    #[must_use]
    pub const fn raw_value(self) -> u16 {
        match self {
            Self::Cell => 1,
            Self::MultiCell => 2,
            Self::Other(value) => value,
        }
    }
}

/// Política de reprodução declarada para uma sequência NANR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NanrLoopMode {
    /// Para ao chegar ao último frame.
    ForwardOnce,
    /// Volta ao início após o último frame.
    ForwardLoop,
    /// Reproduz para frente e depois para trás, parando no início.
    PingPongOnce,
    /// Alterna entre frente e trás continuamente.
    PingPongLoop,
    /// Valor bruto não interpretado, preservado para diagnóstico.
    Other(u32),
}

impl NanrLoopMode {
    /// Valor bruto da enumeração no arquivo.
    #[must_use]
    pub const fn raw_value(self) -> u32 {
        match self {
            Self::ForwardOnce => 1,
            Self::ForwardLoop => 2,
            Self::PingPongOnce => 3,
            Self::PingPongLoop => 4,
            Self::Other(value) => value,
        }
    }
}

/// Erros ao interpretar o banco de animações de um NANR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NanrError {
    /// O cabeçalho Nitro comum ou uma seção está malformada.
    Nitro(NitroResourceError),
    /// A assinatura do contêiner não é RNAN.
    WrongResourceSignature([u8; 4]),
    /// A seção KNBA não existe.
    MissingAnimationBankSection,
    /// A seção KNBA não contém o cabeçalho ABNK de 24 bytes.
    TruncatedAnimationBankHeader {
        /// Bytes disponíveis no payload KNBA.
        available: usize,
        /// Quantidade mínima exigida para o cabeçalho ABNK.
        required: usize,
    },
    /// Um offset de tabela aponta para dentro do cabeçalho ou além do payload.
    InvalidTableOffset {
        /// Nome da tabela que contém o offset.
        table: &'static str,
        /// Offset original relativo ao início do payload KNBA.
        offset: u32,
        /// Menor offset permitido após o cabeçalho ABNK.
        minimum: usize,
        /// Comprimento total do payload KNBA.
        available: usize,
    },
    /// Uma tabela de tamanho fixo excede o payload KNBA.
    TableOutOfBounds {
        /// Nome da tabela que ultrapassou o payload.
        table: &'static str,
        /// Offset original relativo ao início do payload KNBA.
        offset: u32,
        /// Quantidade de entradas declaradas.
        count: usize,
        /// Tamanho em bytes de cada entrada.
        entry_size: usize,
        /// Comprimento total do payload KNBA.
        available: usize,
    },
    /// O offset de frame de uma sequência não é múltiplo do tamanho da entrada.
    UnalignedSequenceFrameOffset {
        /// Índice da sequência que contém o offset inválido.
        sequence_index: usize,
        /// Offset original relativo à tabela global de frames.
        offset: u32,
    },
    /// A faixa de frames de uma sequência excede a tabela de frames.
    SequenceFrameRangeOutOfBounds {
        /// Índice da sequência inválida.
        sequence_index: usize,
        /// Primeiro frame solicitado na tabela global.
        first_frame: usize,
        /// Número de frames solicitados pela sequência.
        frame_count: usize,
        /// Número total de registros disponíveis na tabela.
        total_frames: usize,
    },
    /// Uma propriedade de frame está desalinhada para seu tipo.
    MisalignedFrameProperty {
        /// Índice da sequência que contém a propriedade.
        sequence_index: usize,
        /// Índice local do frame dentro da sequência.
        frame_index: usize,
        /// Offset original relativo à área de propriedades.
        offset: u32,
        /// Alinhamento exigido pelo tipo de animação.
        alignment: usize,
    },
    /// Uma propriedade de frame ultrapassa o payload de propriedades.
    FramePropertyOutOfBounds {
        /// Índice da sequência que contém a propriedade.
        sequence_index: usize,
        /// Índice local do frame dentro da sequência.
        frame_index: usize,
        /// Offset original relativo à área de propriedades.
        offset: u32,
        /// Tamanho em bytes da propriedade exigida pelo tipo.
        property_size: usize,
        /// Comprimento disponível da área de propriedades.
        available: usize,
    },
    /// Um índice solicitado está fora das sequências ou frames válidos.
    IndexOutOfRange {
        /// Índice da sequência solicitado.
        sequence_index: usize,
        /// Índice local do frame solicitado.
        frame_index: usize,
        /// Quantidade total de sequências disponíveis.
        sequence_count: usize,
        /// Quantidade de frames da sequência solicitada.
        frame_count: usize,
    },
    /// O tipo de propriedade da sequência não possui decodificador.
    UnsupportedAnimationType {
        /// Índice da sequência que usa a propriedade desconhecida.
        sequence_index: usize,
        /// Valor bruto do tipo de animação encontrado no arquivo.
        animation_type: u16,
    },
}

impl Display for NanrError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nitro(error) => write!(formatter, "contêiner Nitro inválido: {error}"),
            Self::WrongResourceSignature(signature) => write!(
                formatter,
                "assinatura NANR inválida: {}",
                String::from_utf8_lossy(signature)
            ),
            Self::MissingAnimationBankSection => {
                formatter.write_str("seção KNBA (Animation Bank) ausente")
            }
            Self::TruncatedAnimationBankHeader {
                available,
                required,
            } => write!(
                formatter,
                "cabeçalho KNBA truncado: {available} bytes disponíveis, {required} necessários"
            ),
            Self::InvalidTableOffset {
                table,
                offset,
                minimum,
                available,
            } => write!(
                formatter,
                "offset da tabela NANR {table} inválido: {offset:#x}, mínimo {minimum:#x}, payload {available:#x}"
            ),
            Self::TableOutOfBounds {
                table,
                offset,
                count,
                entry_size,
                available,
            } => write!(
                formatter,
                "tabela NANR {table} fora da seção: offset {offset:#x}, {count} entradas de {entry_size} bytes, payload {available:#x}"
            ),
            Self::UnalignedSequenceFrameOffset {
                sequence_index,
                offset,
            } => write!(
                formatter,
                "offset de frames {offset:#x} desalinhado na sequência NANR {sequence_index}"
            ),
            Self::SequenceFrameRangeOutOfBounds {
                sequence_index,
                first_frame,
                frame_count,
                total_frames,
            } => write!(
                formatter,
                "sequência NANR {sequence_index} usa frames {first_frame}..{} de uma tabela com {total_frames}",
                (*first_frame).saturating_add(*frame_count)
            ),
            Self::MisalignedFrameProperty {
                sequence_index,
                frame_index,
                offset,
                alignment,
            } => write!(
                formatter,
                "propriedade NANR {sequence_index}:{frame_index} em {offset:#x} exige alinhamento de {alignment} bytes"
            ),
            Self::FramePropertyOutOfBounds {
                sequence_index,
                frame_index,
                offset,
                property_size,
                available,
            } => write!(
                formatter,
                "propriedade NANR {sequence_index}:{frame_index} em {offset:#x} com {property_size} bytes excede {available} bytes"
            ),
            Self::IndexOutOfRange {
                sequence_index,
                frame_index,
                sequence_count,
                frame_count,
            } => write!(
                formatter,
                "índice NANR fora do limite: sequência {sequence_index}/{sequence_count}, frame {frame_index}/{frame_count}"
            ),
            Self::UnsupportedAnimationType {
                sequence_index,
                animation_type,
            } => write!(
                formatter,
                "tipo de animação NANR {animation_type} não suportado na sequência {sequence_index}"
            ),
        }
    }
}

impl Error for NanrError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Nitro(error) => Some(error),
            _ => None,
        }
    }
}

impl From<NitroResourceError> for NanrError {
    fn from(error: NitroResourceError) -> Self {
        Self::Nitro(error)
    }
}

/// Uma sequência de animação validada, sem cópia de seus frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NanrSequence {
    frame_count: usize,
    animation_type: NanrAnimationType,
    cell_type: NanrCellType,
    loop_mode: NanrLoopMode,
    first_frame: usize,
}

impl NanrSequence {
    /// Quantidade de frames da sequência.
    #[must_use]
    pub const fn frame_count(self) -> usize {
        self.frame_count
    }

    /// Tipo de propriedade aplicado a todos os frames da sequência.
    #[must_use]
    pub const fn animation_type(self) -> NanrAnimationType {
        self.animation_type
    }

    /// Tipo de objeto animado referenciado pelos índices.
    #[must_use]
    pub const fn cell_type(self) -> NanrCellType {
        self.cell_type
    }

    /// Política de reprodução declarada no arquivo.
    #[must_use]
    pub const fn loop_mode(self) -> NanrLoopMode {
        self.loop_mode
    }

    /// Primeiro índice na tabela global de frames.
    #[must_use]
    pub const fn first_frame(self) -> usize {
        self.first_frame
    }
}

/// Um registro de frame na tabela global do ABNK.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NanrFrame {
    property_offset: u32,
    duration_in_frames: u16,
    unknown: i16,
}

impl NanrFrame {
    /// Offset da propriedade relativo ao início da tabela de propriedades.
    #[must_use]
    pub const fn property_offset(self) -> u32 {
        self.property_offset
    }

    /// Duração do estado em frames do jogo.
    #[must_use]
    pub const fn duration_in_frames(self) -> u16 {
        self.duration_in_frames
    }

    /// Campo desconhecido original (frequentemente 0xBEEF), preservado sem uso.
    #[must_use]
    pub const fn unknown(self) -> i16 {
        self.unknown
    }
}

/// Propriedade tipada decodificada de um frame NANR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NanrFrameProperty {
    /// Seleção de célula sem transformação.
    CellIndex {
        /// Índice da célula selecionada no banco NCER.
        cell_index: u16,
    },
    /// Seleção de célula com deslocamento em pixels.
    Translation {
        /// Índice da célula selecionada no banco NCER.
        cell_index: u16,
        /// Deslocamento horizontal assinado em pixels.
        translate_x: i16,
        /// Deslocamento vertical assinado em pixels.
        translate_y: i16,
        /// Campo reservado preservado do arquivo.
        reserved: u16,
    },
    /// Seleção de célula com rotação, escala fixa e deslocamento.
    Affine {
        /// Índice da célula selecionada no banco NCER.
        cell_index: u16,
        /// Ângulo de rotação no intervalo de uma volta de 16 bits.
        rotation: u16,
        /// Escala horizontal em ponto fixo 1.19.12.
        scale_x: i32,
        /// Escala vertical em ponto fixo 1.19.12.
        scale_y: i32,
        /// Deslocamento horizontal assinado em pixels.
        translate_x: i16,
        /// Deslocamento vertical assinado em pixels.
        translate_y: i16,
    },
}

/// Banco NANR validado; as fatias de origem permanecem emprestadas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NanrFile<'a> {
    container: NitroResourceFile<'a>,
    sequences: Vec<NanrSequence>,
    frames: Vec<NanrFrame>,
    frame_properties: &'a [u8],
    unknown0: u32,
    unknown1: u32,
}

impl<'a> NanrFile<'a> {
    /// Valida um NANR e indexa suas sequências, frames e propriedades.
    pub fn parse(input: &'a [u8]) -> Result<Self, NanrError> {
        let container = NitroResourceFile::parse(input)?;
        if container.kind() != NitroResourceKind::Animation {
            return Err(NanrError::WrongResourceSignature(container.signature()));
        }

        let section = container
            .sections()
            .iter()
            .find(|section| section.signature() == ANIMATION_BANK_SECTION_MAGIC)
            .ok_or(NanrError::MissingAnimationBankSection)?;
        let payload = section.payload();
        if payload.len() < ANIMATION_BANK_HEADER_SIZE {
            return Err(NanrError::TruncatedAnimationBankHeader {
                available: payload.len(),
                required: ANIMATION_BANK_HEADER_SIZE,
            });
        }

        let sequence_count = usize::from(read_u16_le(payload, 0));
        let frame_count = usize::from(read_u16_le(payload, 2));
        let sequence_offset = read_u32_le(payload, 4);
        let frame_offset = read_u32_le(payload, 8);
        let properties_offset = read_u32_le(payload, 12);
        let unknown0 = read_u32_le(payload, 16);
        let unknown1 = read_u32_le(payload, 20);

        let sequence_range = checked_table_range(
            payload,
            "sequences",
            sequence_offset,
            sequence_count,
            SEQUENCE_SIZE,
        )?;
        let frame_range =
            checked_table_range(payload, "frames", frame_offset, frame_count, FRAME_SIZE)?;
        let property_start = checked_payload_offset(
            payload,
            "frame properties",
            properties_offset,
            ANIMATION_BANK_HEADER_SIZE,
        )?;
        let frame_properties = &payload[property_start..];

        let mut frames = Vec::new();
        frames
            .try_reserve_exact(frame_count)
            .map_err(|_| NanrError::TableOutOfBounds {
                table: "frames allocation",
                offset: frame_offset,
                count: frame_count,
                entry_size: FRAME_SIZE,
                available: payload.len(),
            })?;
        for entry in payload[frame_range].as_chunks::<FRAME_SIZE>().0 {
            frames.push(NanrFrame {
                property_offset: read_u32_le(entry, 0),
                duration_in_frames: read_u16_le(entry, 4),
                unknown: read_i16_le(entry, 6),
            });
        }

        let mut sequences = Vec::new();
        sequences
            .try_reserve_exact(sequence_count)
            .map_err(|_| NanrError::TableOutOfBounds {
                table: "sequences allocation",
                offset: sequence_offset,
                count: sequence_count,
                entry_size: SEQUENCE_SIZE,
                available: payload.len(),
            })?;

        for (sequence_index, entry) in payload[sequence_range]
            .as_chunks::<SEQUENCE_SIZE>()
            .0
            .iter()
            .enumerate()
        {
            let sequence_frame_count = usize::try_from(read_u32_le(entry, 0)).unwrap_or(usize::MAX);
            let animation_type_raw = read_u16_le(entry, 4);
            let cell_type_raw = read_u16_le(entry, 6);
            let loop_mode_raw = read_u32_le(entry, 8);
            let sequence_frames_offset = read_u32_le(entry, 12);

            if !(sequence_frames_offset as usize).is_multiple_of(FRAME_SIZE) {
                return Err(NanrError::UnalignedSequenceFrameOffset {
                    sequence_index,
                    offset: sequence_frames_offset,
                });
            }
            let first_frame = (sequence_frames_offset as usize) / FRAME_SIZE;
            let end_frame = first_frame.checked_add(sequence_frame_count).ok_or(
                NanrError::SequenceFrameRangeOutOfBounds {
                    sequence_index,
                    first_frame,
                    frame_count: sequence_frame_count,
                    total_frames: frames.len(),
                },
            )?;
            if end_frame > frames.len() {
                return Err(NanrError::SequenceFrameRangeOutOfBounds {
                    sequence_index,
                    first_frame,
                    frame_count: sequence_frame_count,
                    total_frames: frames.len(),
                });
            }

            let animation_type = match animation_type_raw {
                0 => NanrAnimationType::CellIndex,
                1 => NanrAnimationType::Affine,
                2 => NanrAnimationType::Translation,
                value => NanrAnimationType::Other(value),
            };
            let cell_type = match cell_type_raw {
                1 => NanrCellType::Cell,
                2 => NanrCellType::MultiCell,
                value => NanrCellType::Other(value),
            };
            let loop_mode = match loop_mode_raw {
                1 => NanrLoopMode::ForwardOnce,
                2 => NanrLoopMode::ForwardLoop,
                3 => NanrLoopMode::PingPongOnce,
                4 => NanrLoopMode::PingPongLoop,
                value => NanrLoopMode::Other(value),
            };

            if let Some(property_size) = animation_type.property_size() {
                let alignment = animation_type.required_alignment();
                for (local_frame_index, frame) in frames[first_frame..end_frame].iter().enumerate()
                {
                    let property_offset =
                        usize::try_from(frame.property_offset).unwrap_or(usize::MAX);
                    if !property_offset.is_multiple_of(alignment) {
                        return Err(NanrError::MisalignedFrameProperty {
                            sequence_index,
                            frame_index: local_frame_index,
                            offset: frame.property_offset,
                            alignment,
                        });
                    }
                    let property_end = property_offset.checked_add(property_size).ok_or(
                        NanrError::FramePropertyOutOfBounds {
                            sequence_index,
                            frame_index: local_frame_index,
                            offset: frame.property_offset,
                            property_size,
                            available: frame_properties.len(),
                        },
                    )?;
                    if property_end > frame_properties.len() {
                        return Err(NanrError::FramePropertyOutOfBounds {
                            sequence_index,
                            frame_index: local_frame_index,
                            offset: frame.property_offset,
                            property_size,
                            available: frame_properties.len(),
                        });
                    }
                }
            }

            sequences.push(NanrSequence {
                frame_count: sequence_frame_count,
                animation_type,
                cell_type,
                loop_mode,
                first_frame,
            });
        }

        Ok(Self {
            container,
            sequences,
            frames,
            frame_properties,
            unknown0,
            unknown1,
        })
    }

    /// Contêiner Nitro validado, incluindo as seções auxiliares opcionais.
    #[must_use]
    pub const fn container(&self) -> &NitroResourceFile<'a> {
        &self.container
    }

    /// Sequências de animação na ordem original do arquivo.
    #[must_use]
    pub fn sequences(&self) -> &[NanrSequence] {
        &self.sequences
    }

    /// Quantidade total de registros na tabela global de frames.
    #[must_use]
    pub const fn total_frame_records(&self) -> usize {
        self.frames.len()
    }

    /// Campos ainda não interpretados do cabeçalho ABNK.
    #[must_use]
    pub const fn unknown_header_fields(&self) -> [u32; 2] {
        [self.unknown0, self.unknown1]
    }

    /// Retorna um frame da sequência sem decodificar a propriedade.
    pub fn frame(
        &self,
        sequence_index: usize,
        frame_index: usize,
    ) -> Result<&NanrFrame, NanrError> {
        let Some(sequence) = self.sequences.get(sequence_index) else {
            return Err(NanrError::IndexOutOfRange {
                sequence_index,
                frame_index,
                sequence_count: self.sequences.len(),
                frame_count: 0,
            });
        };
        if frame_index >= sequence.frame_count {
            return Err(NanrError::IndexOutOfRange {
                sequence_index,
                frame_index,
                sequence_count: self.sequences.len(),
                frame_count: sequence.frame_count,
            });
        }
        let global_index = sequence.first_frame + frame_index;
        Ok(&self.frames[global_index])
    }

    /// Decodifica as propriedades tipadas de um frame.
    pub fn frame_property(
        &self,
        sequence_index: usize,
        frame_index: usize,
    ) -> Result<NanrFrameProperty, NanrError> {
        let frame = self.frame(sequence_index, frame_index)?;
        let sequence = self.sequences[sequence_index];
        let offset = usize::try_from(frame.property_offset).unwrap_or(usize::MAX);
        match sequence.animation_type {
            NanrAnimationType::CellIndex => Ok(NanrFrameProperty::CellIndex {
                cell_index: read_u16_le(self.frame_properties, offset),
            }),
            NanrAnimationType::Translation => Ok(NanrFrameProperty::Translation {
                cell_index: read_u16_le(self.frame_properties, offset),
                reserved: read_u16_le(self.frame_properties, offset + 2),
                translate_x: read_i16_le(self.frame_properties, offset + 4),
                translate_y: read_i16_le(self.frame_properties, offset + 6),
            }),
            NanrAnimationType::Affine => Ok(NanrFrameProperty::Affine {
                cell_index: read_u16_le(self.frame_properties, offset),
                rotation: read_u16_le(self.frame_properties, offset + 2),
                scale_x: read_i32_le(self.frame_properties, offset + 4),
                scale_y: read_i32_le(self.frame_properties, offset + 8),
                translate_x: read_i16_le(self.frame_properties, offset + 12),
                translate_y: read_i16_le(self.frame_properties, offset + 14),
            }),
            NanrAnimationType::Other(animation_type) => Err(NanrError::UnsupportedAnimationType {
                sequence_index,
                animation_type,
            }),
        }
    }
}

fn checked_payload_offset(
    payload: &[u8],
    table: &'static str,
    offset: u32,
    minimum: usize,
) -> Result<usize, NanrError> {
    let offset_usize = usize::try_from(offset).unwrap_or(usize::MAX);
    if offset_usize < minimum || offset_usize > payload.len() {
        return Err(NanrError::InvalidTableOffset {
            table,
            offset,
            minimum,
            available: payload.len(),
        });
    }
    Ok(offset_usize)
}

fn checked_table_range(
    payload: &[u8],
    table: &'static str,
    offset: u32,
    count: usize,
    entry_size: usize,
) -> Result<std::ops::Range<usize>, NanrError> {
    if count == 0 {
        return Ok(0..0);
    }
    let start = checked_payload_offset(payload, table, offset, ANIMATION_BANK_HEADER_SIZE)?;
    let size = count
        .checked_mul(entry_size)
        .ok_or(NanrError::TableOutOfBounds {
            table,
            offset,
            count,
            entry_size,
            available: payload.len(),
        })?;
    let end = start.checked_add(size).ok_or(NanrError::TableOutOfBounds {
        table,
        offset,
        count,
        entry_size,
        available: payload.len(),
    })?;
    if end > payload.len() {
        return Err(NanrError::TableOutOfBounds {
            table,
            offset,
            count,
            entry_size,
            available: payload.len(),
        });
    }
    Ok(start..end)
}

fn read_u16_le(input: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([input[offset], input[offset + 1]])
}
fn read_i16_le(input: &[u8], offset: usize) -> i16 {
    i16::from_le_bytes([input[offset], input[offset + 1]])
}
fn read_u32_le(input: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        input[offset],
        input[offset + 1],
        input[offset + 2],
        input[offset + 3],
    ])
}
fn read_i32_le(input: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes([
        input[offset],
        input[offset + 1],
        input[offset + 2],
        input[offset + 3],
    ])
}

#[cfg(test)]
mod tests {
    use super::{
        NanrAnimationType, NanrCellType, NanrError, NanrFile, NanrFrameProperty, NanrLoopMode,
    };

    const FILE_HEADER_SIZE: usize = 0x10;
    const SECTION_HEADER_SIZE: usize = 0x08;
    const BANK_HEADER_SIZE: usize = 0x18;
    const SEQUENCE_SIZE: usize = 0x10;
    const FRAME_SIZE: usize = 0x08;

    fn write_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }
    fn write_i16(bytes: &mut [u8], offset: usize, value: i16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }
    fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    fn write_i32(bytes: &mut [u8], offset: usize, value: i32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn synthetic_nanr() -> Vec<u8> {
        let sequence_count = 3_usize;
        let frame_count = 3_usize;
        let sequence_offset = BANK_HEADER_SIZE;
        let frame_offset = sequence_offset + sequence_count * SEQUENCE_SIZE;
        let properties_offset = frame_offset + frame_count * FRAME_SIZE;
        let properties_size = 28_usize;
        let bank_size = properties_offset + properties_size;
        let section_size = SECTION_HEADER_SIZE + bank_size;
        let file_size = FILE_HEADER_SIZE + section_size;
        let mut bytes = vec![0_u8; file_size];

        bytes[0..4].copy_from_slice(b"RNAN");
        bytes[4..6].copy_from_slice(&[0xFF, 0xFE]);
        write_u16(&mut bytes, 6, 0x0100);
        write_u32(&mut bytes, 8, file_size as u32);
        write_u16(&mut bytes, 0x0C, FILE_HEADER_SIZE as u16);
        write_u16(&mut bytes, 0x0E, 1);

        let section_start = FILE_HEADER_SIZE;
        bytes[section_start..section_start + 4].copy_from_slice(b"KNBA");
        write_u32(&mut bytes, section_start + 4, section_size as u32);

        let bank_start = section_start + SECTION_HEADER_SIZE;
        write_u16(&mut bytes, bank_start, sequence_count as u16);
        write_u16(&mut bytes, bank_start + 2, frame_count as u16);
        write_u32(&mut bytes, bank_start + 4, sequence_offset as u32);
        write_u32(&mut bytes, bank_start + 8, frame_offset as u32);
        write_u32(&mut bytes, bank_start + 12, properties_offset as u32);
        write_u32(&mut bytes, bank_start + 16, 0x1111_2222);
        write_u32(&mut bytes, bank_start + 20, 0x3333_4444);

        let sequence0 = bank_start + sequence_offset;
        write_u32(&mut bytes, sequence0, 1);
        write_u16(&mut bytes, sequence0 + 4, 0);
        write_u16(&mut bytes, sequence0 + 6, 1);
        write_u32(&mut bytes, sequence0 + 8, 1);
        write_u32(&mut bytes, sequence0 + 12, 0);

        let sequence1 = sequence0 + SEQUENCE_SIZE;
        write_u32(&mut bytes, sequence1, 1);
        write_u16(&mut bytes, sequence1 + 4, 2);
        write_u16(&mut bytes, sequence1 + 6, 1);
        write_u32(&mut bytes, sequence1 + 8, 2);
        write_u32(&mut bytes, sequence1 + 12, FRAME_SIZE as u32);

        let sequence2 = sequence1 + SEQUENCE_SIZE;
        write_u32(&mut bytes, sequence2, 1);
        write_u16(&mut bytes, sequence2 + 4, 1);
        write_u16(&mut bytes, sequence2 + 6, 2);
        write_u32(&mut bytes, sequence2 + 8, 4);
        write_u32(&mut bytes, sequence2 + 12, (FRAME_SIZE * 2) as u32);

        let frame0 = bank_start + frame_offset;
        write_u32(&mut bytes, frame0, 0);
        write_u16(&mut bytes, frame0 + 4, 8);
        write_u16(&mut bytes, frame0 + 6, 0xBEEF);
        let frame1 = frame0 + FRAME_SIZE;
        write_u32(&mut bytes, frame1, 4);
        write_u16(&mut bytes, frame1 + 4, 2);
        write_u16(&mut bytes, frame1 + 6, 0xBEEF);
        let frame2 = frame1 + FRAME_SIZE;
        write_u32(&mut bytes, frame2, 12);
        write_u16(&mut bytes, frame2 + 4, 6);
        write_u16(&mut bytes, frame2 + 6, 0xBEEF);

        let properties = bank_start + properties_offset;
        write_u16(&mut bytes, properties, 7);
        // Bytes 2..4 are alignment padding before the 8-byte translation.
        write_u16(&mut bytes, properties + 4, 11);
        write_u16(&mut bytes, properties + 6, 0);
        write_i16(&mut bytes, properties + 8, -3);
        write_i16(&mut bytes, properties + 10, 5);
        write_u16(&mut bytes, properties + 12, 13);
        write_u16(&mut bytes, properties + 14, 0x4000);
        write_i32(&mut bytes, properties + 16, 0x1000);
        write_i32(&mut bytes, properties + 20, 0x0800);
        write_i16(&mut bytes, properties + 24, 2);
        write_i16(&mut bytes, properties + 26, -2);
        bytes
    }

    #[test]
    fn parses_index_translation_and_affine_animation_properties() {
        let bytes = synthetic_nanr();
        let nanr = NanrFile::parse(&bytes).expect("NANR sintético válido");
        assert_eq!(nanr.sequences().len(), 3);
        assert_eq!(nanr.total_frame_records(), 3);
        assert_eq!(nanr.unknown_header_fields(), [0x1111_2222, 0x3333_4444]);

        let cell = nanr.sequences()[0];
        assert_eq!(cell.animation_type(), NanrAnimationType::CellIndex);
        assert_eq!(cell.cell_type(), NanrCellType::Cell);
        assert_eq!(cell.loop_mode(), NanrLoopMode::ForwardOnce);
        assert_eq!(cell.frame_count(), 1);
        assert_eq!(
            nanr.frame_property(0, 0),
            Ok(NanrFrameProperty::CellIndex { cell_index: 7 })
        );

        let translation = nanr.sequences()[1];
        assert_eq!(translation.animation_type(), NanrAnimationType::Translation);
        assert_eq!(translation.loop_mode(), NanrLoopMode::ForwardLoop);
        assert_eq!(
            nanr.frame_property(1, 0),
            Ok(NanrFrameProperty::Translation {
                cell_index: 11,
                reserved: 0,
                translate_x: -3,
                translate_y: 5,
            })
        );

        let affine = nanr.sequences()[2];
        assert_eq!(affine.animation_type(), NanrAnimationType::Affine);
        assert_eq!(affine.cell_type(), NanrCellType::MultiCell);
        assert_eq!(affine.loop_mode(), NanrLoopMode::PingPongLoop);
        assert_eq!(
            nanr.frame_property(2, 0),
            Ok(NanrFrameProperty::Affine {
                cell_index: 13,
                rotation: 0x4000,
                scale_x: 0x1000,
                scale_y: 0x0800,
                translate_x: 2,
                translate_y: -2,
            })
        );
        assert_eq!(nanr.frame(2, 0).unwrap().duration_in_frames(), 6);
        assert_eq!(nanr.frame(2, 0).unwrap().unknown(), 0xBEEF_u16 as i16);
    }

    #[test]
    fn rejects_frame_ranges_outside_the_global_frame_table() {
        let mut bytes = synthetic_nanr();
        let bank_start = FILE_HEADER_SIZE + SECTION_HEADER_SIZE;
        let sequence2 = bank_start + BANK_HEADER_SIZE + SEQUENCE_SIZE * 2;
        write_u32(&mut bytes, sequence2 + 12, (FRAME_SIZE * 3) as u32);
        assert!(matches!(
            NanrFile::parse(&bytes),
            Err(NanrError::SequenceFrameRangeOutOfBounds {
                sequence_index: 2,
                ..
            })
        ));
    }

    #[test]
    fn rejects_misaligned_or_out_of_bounds_frame_properties() {
        let mut misaligned = synthetic_nanr();
        let bank_start = FILE_HEADER_SIZE + SECTION_HEADER_SIZE;
        let frame2 = bank_start + BANK_HEADER_SIZE + SEQUENCE_SIZE * 3 + FRAME_SIZE * 2;
        write_u32(&mut misaligned, frame2, 13);
        assert!(matches!(
            NanrFile::parse(&misaligned),
            Err(NanrError::MisalignedFrameProperty {
                sequence_index: 2,
                ..
            })
        ));

        let mut out_of_bounds = synthetic_nanr();
        write_u32(&mut out_of_bounds, frame2, 0xFFFF_FFF0);
        assert!(matches!(
            NanrFile::parse(&out_of_bounds),
            Err(NanrError::FramePropertyOutOfBounds {
                sequence_index: 2,
                ..
            })
        ));
    }

    #[test]
    fn preserves_unknown_sequence_enums_and_fails_only_when_decoding_them() {
        let mut bytes = synthetic_nanr();
        let bank_start = FILE_HEADER_SIZE + SECTION_HEADER_SIZE;
        let sequence2 = bank_start + BANK_HEADER_SIZE + SEQUENCE_SIZE * 2;
        write_u16(&mut bytes, sequence2 + 4, 0x7777);
        let nanr = NanrFile::parse(&bytes).expect("tipos desconhecidos são preservados");
        assert_eq!(
            nanr.sequences()[2].animation_type(),
            NanrAnimationType::Other(0x7777)
        );
        assert!(matches!(
            nanr.frame_property(2, 0),
            Err(NanrError::UnsupportedAnimationType {
                sequence_index: 2,
                animation_type: 0x7777
            })
        ));
    }

    #[test]
    fn rejects_wrong_file_type_and_out_of_range_sequence_indices() {
        let mut bytes = synthetic_nanr();
        bytes[0..4].copy_from_slice(b"RGCN");
        assert!(matches!(
            NanrFile::parse(&bytes),
            Err(NanrError::WrongResourceSignature(signature)) if signature == *b"RGCN"
        ));
        let bytes = synthetic_nanr();
        let nanr = NanrFile::parse(&bytes).unwrap();
        assert!(matches!(
            nanr.frame_property(99, 0),
            Err(NanrError::IndexOutOfRange {
                sequence_index: 99,
                sequence_count: 3,
                ..
            })
        ));
    }
}
