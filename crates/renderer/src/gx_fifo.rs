//! Decodificador estrutural do fluxo de comandos FIFO da Geometry Engine DS.
//!
//! A entrada é uma sequência de command words compactadas e seus parâmetros,
//! sem o cabeçalho de tamanho opcional usado por display lists. Este módulo
//! valida o enquadramento e preserva os parâmetros; ainda não executa comandos
//! nem produz vértices ou um framebuffer.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Opcode conhecido da Geometry Engine do Nintendo DS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum GxOpcode {
    /// NOP ou opcode não implementado/indefinido pelo hardware.
    NoOp = 0x00,
    /// Seleciona qual matriz GX recebe as próximas operações matriciais.
    MatrixMode = 0x10,
    /// Empilha a matriz ativa, conforme as regras de pilha do modo atual.
    PushMatrix = 0x11,
    /// Restaura a matriz previamente empilhada.
    PopMatrix = 0x12,
    /// Armazena a matriz ativa no slot indicado pelo parâmetro.
    StoreMatrix = 0x13,
    /// Restaura a matriz salva no slot indicado pelo parâmetro.
    RestoreMatrix = 0x14,
    /// Substitui a matriz ativa pela identidade.
    Identity = 0x15,
    /// Carrega uma matriz completa de dezesseis valores fx32.
    LoadMatrix4x4 = 0x16,
    /// Carrega uma matriz afim com doze valores fx32.
    LoadMatrix4x3 = 0x17,
    /// Multiplica a matriz ativa por uma matriz 4×4 fornecida.
    MultiplyMatrix4x4 = 0x18,
    /// Multiplica a matriz ativa por uma matriz 4×3 fornecida.
    MultiplyMatrix4x3 = 0x19,
    /// Multiplica a parte direcional 3×3 da matriz ativa.
    MultiplyMatrix3x3 = 0x1A,
    /// Aplica fatores fx32 de escala nos eixos X, Y e Z.
    Scale = 0x1B,
    /// Aplica deslocamento fx32 nos eixos X, Y e Z.
    Translate = 0x1C,
    /// Define a cor RGB555 usada pelos vértices seguintes.
    Color = 0x20,
    /// Define o vetor normal assinado em três componentes de dez bits.
    Normal = 0x21,
    /// Define as coordenadas de textura S e T em formato signed 12.4.
    TexCoord = 0x22,
    /// Define a posição XYZ com componentes signed 4.12 em duas palavras.
    Vertex16 = 0x23,
    /// Define a posição XYZ com três componentes signed 10-bit.
    Vertex10 = 0x24,
    /// Atualiza as componentes X e Y da posição corrente.
    VertexXY = 0x25,
    /// Atualiza as componentes X e Z da posição corrente.
    VertexXZ = 0x26,
    /// Atualiza as componentes Y e Z da posição corrente.
    VertexYZ = 0x27,
    /// Adiciona pequenos deltas signed 1.9 à posição corrente.
    VertexRelative = 0x28,
    /// Define atributos de polígono, incluindo modo de luz e culling.
    PolygonAttributes = 0x29,
    /// Define os parâmetros da imagem de textura ativa.
    TextureImageParameters = 0x2A,
    /// Define a base da paleta de textura.
    TexturePaletteBase = 0x2B,
    /// Define os componentes diffuse e ambient do material.
    MaterialDiffuseAmbient = 0x30,
    /// Define os componentes specular e emission do material.
    MaterialSpecularEmission = 0x31,
    /// Define a direção da fonte de luz selecionada.
    LightVector = 0x32,
    /// Define a cor RGB da fonte de luz selecionada.
    LightColor = 0x33,
    /// Carrega a tabela de shininess usada pelo material.
    Shininess = 0x34,
    /// Inicia uma lista e seleciona o tipo de primitiva.
    BeginVertices = 0x40,
    /// Encerra a lista corrente de vértices.
    EndVertices = 0x41,
    /// Solicita a troca dos buffers de geometria e imagem.
    SwapBuffers = 0x50,
    /// Define o retângulo de viewport usado na conversão para tela.
    Viewport = 0x60,
    /// Executa o teste de caixa delimitadora da Geometry Engine.
    BoxTest = 0x70,
    /// Executa o teste de transformação de uma posição.
    PositionTest = 0x71,
    /// Executa o teste de transformação de um vetor.
    VectorTest = 0x72,
}

impl GxOpcode {
    /// Converte um byte de command word. OpCodes não documentados são NOPs.
    #[must_use]
    pub const fn from_raw(raw: u8) -> Self {
        match raw {
            0x10 => Self::MatrixMode,
            0x11 => Self::PushMatrix,
            0x12 => Self::PopMatrix,
            0x13 => Self::StoreMatrix,
            0x14 => Self::RestoreMatrix,
            0x15 => Self::Identity,
            0x16 => Self::LoadMatrix4x4,
            0x17 => Self::LoadMatrix4x3,
            0x18 => Self::MultiplyMatrix4x4,
            0x19 => Self::MultiplyMatrix4x3,
            0x1A => Self::MultiplyMatrix3x3,
            0x1B => Self::Scale,
            0x1C => Self::Translate,
            0x20 => Self::Color,
            0x21 => Self::Normal,
            0x22 => Self::TexCoord,
            0x23 => Self::Vertex16,
            0x24 => Self::Vertex10,
            0x25 => Self::VertexXY,
            0x26 => Self::VertexXZ,
            0x27 => Self::VertexYZ,
            0x28 => Self::VertexRelative,
            0x29 => Self::PolygonAttributes,
            0x2A => Self::TextureImageParameters,
            0x2B => Self::TexturePaletteBase,
            0x30 => Self::MaterialDiffuseAmbient,
            0x31 => Self::MaterialSpecularEmission,
            0x32 => Self::LightVector,
            0x33 => Self::LightColor,
            0x34 => Self::Shininess,
            0x40 => Self::BeginVertices,
            0x41 => Self::EndVertices,
            0x50 => Self::SwapBuffers,
            0x60 => Self::Viewport,
            0x70 => Self::BoxTest,
            0x71 => Self::PositionTest,
            0x72 => Self::VectorTest,
            _ => Self::NoOp,
        }
    }

    /// Quantidade de palavras de parâmetro consumidas pelo opcode.
    #[must_use]
    pub const fn parameter_count(self) -> usize {
        match self {
            Self::NoOp | Self::PushMatrix | Self::Identity | Self::EndVertices => 0,
            Self::MatrixMode
            | Self::PopMatrix
            | Self::StoreMatrix
            | Self::RestoreMatrix
            | Self::Color
            | Self::Normal
            | Self::TexCoord
            | Self::Vertex10
            | Self::VertexXY
            | Self::VertexXZ
            | Self::VertexYZ
            | Self::VertexRelative
            | Self::PolygonAttributes
            | Self::TextureImageParameters
            | Self::TexturePaletteBase
            | Self::MaterialDiffuseAmbient
            | Self::MaterialSpecularEmission
            | Self::LightVector
            | Self::LightColor
            | Self::BeginVertices
            | Self::SwapBuffers
            | Self::Viewport
            | Self::VectorTest => 1,
            Self::Vertex16 | Self::PositionTest => 2,
            Self::BoxTest => 3,
            Self::LoadMatrix4x3 | Self::MultiplyMatrix4x3 => 12,
            Self::MultiplyMatrix3x3 => 9,
            Self::LoadMatrix4x4 | Self::MultiplyMatrix4x4 => 16,
            Self::Scale | Self::Translate => 3,
            Self::Shininess => 32,
        }
    }
}

/// Comando decodificado, mantendo o byte original e suas palavras de parâmetro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GxCommand {
    /// Byte de opcode exatamente como veio no command word.
    pub raw_opcode: u8,
    /// Interpretação do opcode; valores desconhecidos são representados por NOP.
    pub opcode: GxOpcode,
    /// Palavras de parâmetros na ordem original do FIFO.
    pub parameters: Vec<u32>,
}

/// Erro estrutural ao ler uma sequência de command words e parâmetros GX.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GxCommandStreamError {
    /// Um byte zero apareceu antes de outro opcode no mesmo command word.
    NonTrailingEmptySlot {
        /// Índice da command word na fatia total (inclui parâmetros anteriores).
        word_index: usize,
        /// Slot vazio (0..=3) que interrompeu a sequência.
        slot: u8,
    },
    /// O fluxo terminou antes de fornecer todos os parâmetros de um comando.
    MissingParameters {
        /// Índice da command word na fatia total (inclui parâmetros anteriores).
        word_index: usize,
        /// Opcode original.
        opcode: u8,
        /// Número de palavras exigido pelo comando.
        expected: usize,
        /// Número de palavras ainda disponíveis.
        available: usize,
    },
    /// Um comando final sem parâmetros não foi seguido pelo zero dummy exigido.
    MissingZeroDummyWord {
        /// Índice da command word na fatia total (inclui parâmetros anteriores).
        word_index: usize,
    },
    /// Não foi possível reservar memória para a saída decodificada.
    AllocationFailed {
        /// Índice da palavra de comandos em processamento.
        word_index: usize,
    },
}

impl Display for GxCommandStreamError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonTrailingEmptySlot { word_index, slot } => write!(
                formatter,
                "command word {word_index} contém um slot vazio antes do slot {slot}"
            ),
            Self::MissingParameters {
                word_index,
                opcode,
                expected,
                available,
            } => write!(
                formatter,
                "opcode GX 0x{opcode:02X} em command word {word_index} exige {expected} parâmetros, mas só há {available}"
            ),
            Self::MissingZeroDummyWord { word_index } => write!(
                formatter,
                "command word {word_index} termina em comando sem parâmetros e exige palavra dummy zero"
            ),
            Self::AllocationFailed { word_index } => write!(
                formatter,
                "não foi possível reservar memória ao decodificar command word {word_index}"
            ),
        }
    }
}

impl Error for GxCommandStreamError {}

/// Decodifica command words compactadas e seus parâmetros.
///
/// Cada palavra de comando contém até quatro opcodes nos bytes, do menos
/// significativo para o mais significativo. Os parâmetros dos comandos dessa
/// palavra vêm imediatamente depois, em ordem de opcode, antes da próxima
/// command word. Bytes zero só podem aparecer como preenchimento à direita.
/// OpCodes desconhecidos consomem zero parâmetros, como NOPs no FIFO DS.
///
/// Esta função não recebe o contador de palavras opcional do cabeçalho de uma
/// display list: o chamador deve passar somente o trecho já limitado aos dados.
/// Ela também não executa as operações nem tenta corrigir comandos truncados.
///
/// # Errors
///
/// Retorna erro para slots vazios internos, parâmetros insuficientes,
/// ausência da palavra dummy zero exigida pelo FIFO direto ou falha de alocação.
/// Nenhum comando parcial é devolvido em caso de erro.
pub fn decode_gx_command_stream(words: &[u32]) -> Result<Vec<GxCommand>, GxCommandStreamError> {
    let mut commands = Vec::new();
    let mut cursor = 0;

    while cursor < words.len() {
        let word_index = cursor;
        let command_word = words[cursor];
        cursor += 1;

        let opcodes = [
            command_word as u8,
            (command_word >> 8) as u8,
            (command_word >> 16) as u8,
            (command_word >> 24) as u8,
        ];
        let last_slot = opcodes.iter().rposition(|opcode| *opcode != 0);
        let Some(last_slot) = last_slot else {
            continue;
        };

        for (slot, raw_opcode) in opcodes.iter().copied().enumerate().take(last_slot + 1) {
            if raw_opcode == 0 {
                return Err(GxCommandStreamError::NonTrailingEmptySlot {
                    word_index,
                    slot: slot as u8,
                });
            }

            let opcode = GxOpcode::from_raw(raw_opcode);
            let parameter_count = opcode.parameter_count();
            let available = words.len() - cursor;
            if available < parameter_count {
                return Err(GxCommandStreamError::MissingParameters {
                    word_index,
                    opcode: raw_opcode,
                    expected: parameter_count,
                    available,
                });
            }

            commands
                .try_reserve(1)
                .map_err(|_| GxCommandStreamError::AllocationFailed { word_index })?;
            let mut parameters = Vec::new();
            parameters
                .try_reserve_exact(parameter_count)
                .map_err(|_| GxCommandStreamError::AllocationFailed { word_index })?;
            parameters.extend_from_slice(&words[cursor..cursor + parameter_count]);
            cursor += parameter_count;

            commands.push(GxCommand {
                raw_opcode,
                opcode,
                parameters,
            });
        }

        let last_opcode = GxOpcode::from_raw(opcodes[last_slot]);
        if last_opcode.parameter_count() == 0 && cursor < words.len() {
            if words[cursor] != 0 {
                return Err(GxCommandStreamError::MissingZeroDummyWord { word_index });
            }
            cursor += 1;
        }
    }

    Ok(commands)
}

/// Erro ao montar incrementalmente comandos recebidos como entradas FIFO.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GxFifoAssemblerError {
    /// Um opcode diferente chegou antes de o comando pendente receber todos os parâmetros.
    UnexpectedOpcode {
        /// Opcode do comando que ainda aguarda parâmetros.
        expected_opcode: u8,
        /// Opcode da entrada recebida.
        actual_opcode: u8,
    },
    /// Não foi possível reservar o buffer completo de parâmetros do comando.
    AllocationFailed {
        /// Opcode cujo buffer não pôde ser reservado.
        opcode: u8,
    },
}

impl Display for GxFifoAssemblerError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedOpcode {
                expected_opcode,
                actual_opcode,
            } => write!(
                formatter,
                "opcode GX 0x{actual_opcode:02X} chegou antes de completar 0x{expected_opcode:02X}"
            ),
            Self::AllocationFailed { opcode } => write!(
                formatter,
                "não foi possível reservar parâmetros para o opcode GX 0x{opcode:02X}"
            ),
        }
    }
}

impl Error for GxFifoAssemblerError {}

#[derive(Debug, Clone)]
struct PendingGxFifoCommand {
    raw_opcode: u8,
    opcode: GxOpcode,
    expected_parameters: usize,
    parameters: Vec<u32>,
}

/// Monta um GxCommand a partir das entradas opcode+parâmetro do FIFO.
///
/// Cada palavra de parâmetro recebida pela FIFO carrega novamente o opcode.
/// O assembler preserva um comando parcial entre chamadas, permitindo que o
/// consumidor drene somente um orçamento limitado do PIPE sem perder o restante.
/// Comandos sem parâmetros são emitidos imediatamente e ignoram o valor da entrada.
#[derive(Debug, Clone, Default)]
pub struct GxFifoCommandAssembler {
    pending: Option<PendingGxFifoCommand>,
}

impl GxFifoCommandAssembler {
    /// Cria um assembler sem comandos pendentes.
    #[must_use]
    pub const fn new() -> Self {
        Self { pending: None }
    }

    /// Indica se um comando já começou, mas ainda aguarda parâmetros.
    #[must_use]
    pub const fn is_waiting_for_parameters(&self) -> bool {
        self.pending.is_some()
    }

    /// Opcode que está aguardando parâmetros, se existir.
    #[must_use]
    pub const fn pending_opcode(&self) -> Option<u8> {
        match self.pending.as_ref() {
            Some(pending) => Some(pending.raw_opcode),
            None => None,
        }
    }

    /// Número de parâmetros já recebidos para o comando pendente.
    #[must_use]
    pub fn pending_parameter_count(&self) -> usize {
        self.pending
            .as_ref()
            .map_or(0, |pending| pending.parameters.len())
    }

    /// Recebe uma entrada do PIPE e devolve Some(command) quando completa.
    ///
    /// # Errors
    ///
    /// Retorna erro se outra instrução aparecer antes de o comando pendente
    /// completar ou se não for possível reservar sua área de parâmetros.
    pub fn push_entry(
        &mut self,
        raw_opcode: u8,
        parameter: u32,
    ) -> Result<Option<GxCommand>, GxFifoAssemblerError> {
        if let Some(pending) = self.pending.as_mut() {
            if pending.raw_opcode != raw_opcode {
                return Err(GxFifoAssemblerError::UnexpectedOpcode {
                    expected_opcode: pending.raw_opcode,
                    actual_opcode: raw_opcode,
                });
            }

            pending.parameters.push(parameter);
            if pending.parameters.len() < pending.expected_parameters {
                return Ok(None);
            }

            let completed = self.pending.take().expect("pending command was checked");
            return Ok(Some(GxCommand {
                raw_opcode: completed.raw_opcode,
                opcode: completed.opcode,
                parameters: completed.parameters,
            }));
        }

        let opcode = GxOpcode::from_raw(raw_opcode);
        let expected_parameters = opcode.parameter_count();
        if expected_parameters == 0 {
            return Ok(Some(GxCommand {
                raw_opcode,
                opcode,
                parameters: Vec::new(),
            }));
        }

        let mut parameters = Vec::new();
        parameters
            .try_reserve_exact(expected_parameters)
            .map_err(|_| GxFifoAssemblerError::AllocationFailed {
                opcode: raw_opcode,
            })?;
        parameters.push(parameter);

        if expected_parameters == 1 {
            return Ok(Some(GxCommand {
                raw_opcode,
                opcode,
                parameters,
            }));
        }

        self.pending = Some(PendingGxFifoCommand {
            raw_opcode,
            opcode,
            expected_parameters,
            parameters,
        });
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fifo_assembler_emits_parameterless_command_immediately() {
        let mut assembler = GxFifoCommandAssembler::new();
        let command = assembler.push_entry(0x15, 0xDEAD_BEEF).unwrap().unwrap();
        assert_eq!(command.raw_opcode, 0x15);
        assert_eq!(command.opcode, GxOpcode::Identity);
        assert!(command.parameters.is_empty());
        assert!(!assembler.is_waiting_for_parameters());
    }

    #[test]
    fn fifo_assembler_collects_all_matrix_parameters_before_emitting() {
        let mut assembler = GxFifoCommandAssembler::new();
        for parameter in 0..15 {
            assert!(assembler.push_entry(0x16, parameter).unwrap().is_none());
            assert_eq!(assembler.pending_parameter_count(), parameter as usize + 1);
        }

        let command = assembler.push_entry(0x16, 15).unwrap().unwrap();
        assert_eq!(command.opcode, GxOpcode::LoadMatrix4x4);
        assert_eq!(command.parameters, (0..16).collect::<Vec<_>>());
        assert!(!assembler.is_waiting_for_parameters());
    }

    #[test]
    fn fifo_assembler_preserves_partial_command_between_drain_budgets() {
        let mut assembler = GxFifoCommandAssembler::new();
        assert!(assembler.push_entry(0x23, 0x1111_2222).unwrap().is_none());

        // O chamador pode encerrar seu orçamento aqui e retomar depois.
        assert_eq!(assembler.pending_opcode(), Some(0x23));
        assert_eq!(assembler.pending_parameter_count(), 1);

        let command = assembler.push_entry(0x23, 0x3333_4444).unwrap().unwrap();
        assert_eq!(command.opcode, GxOpcode::Vertex16);
        assert_eq!(command.parameters, [0x1111_2222, 0x3333_4444]);
    }

    #[test]
    fn fifo_assembler_rejects_interleaved_opcode_without_discarding_pending_data() {
        let mut assembler = GxFifoCommandAssembler::new();
        assert!(assembler.push_entry(0x23, 0x1111_2222).unwrap().is_none());
        assert_eq!(
            assembler.push_entry(0x10, 2),
            Err(GxFifoAssemblerError::UnexpectedOpcode {
                expected_opcode: 0x23,
                actual_opcode: 0x10,
            })
        );
        assert_eq!(assembler.pending_parameter_count(), 1);

        let command = assembler.push_entry(0x23, 0x3333_4444).unwrap().unwrap();
        assert_eq!(command.parameters, [0x1111_2222, 0x3333_4444]);
    }

    #[test]
    fn fifo_assembler_treats_unknown_opcodes_as_parameterless_nops() {
        let mut assembler = GxFifoCommandAssembler::new();
        let command = assembler.push_entry(0xFE, 1).unwrap().unwrap();
        assert_eq!(command.raw_opcode, 0xFE);
        assert_eq!(command.opcode, GxOpcode::NoOp);
        assert!(command.parameters.is_empty());
    }


    const fn command_word(opcodes: [u8; 4]) -> u32 {
        u32::from_le_bytes(opcodes)
    }

    #[test]
    fn decodes_packed_vertex_commands_and_their_ordered_parameters() {
        let words = [
            command_word([0x40, 0x23, 0x23, 0x23]),
            1,
            0x0002_0001,
            3,
            0x0005_0004,
            6,
            0x0008_0007,
            9,
        ];

        let commands = decode_gx_command_stream(&words).unwrap();
        assert_eq!(commands.len(), 4);
        assert_eq!(commands[0].opcode, GxOpcode::BeginVertices);
        assert_eq!(commands[0].parameters, [1]);
        assert_eq!(commands[1].opcode, GxOpcode::Vertex16);
        assert_eq!(commands[1].parameters, [0x0002_0001, 3]);
        assert_eq!(commands[2].parameters, [0x0005_0004, 6]);
        assert_eq!(commands[3].parameters, [0x0008_0007, 9]);
    }

    #[test]
    fn consumes_matrix_parameter_counts_before_reading_next_command_word() {
        let mut words = vec![command_word([0x10, 0x16, 0x17, 0x1A])];
        words.push(2);
        words.extend(0..16);
        words.extend(16..28);
        words.extend(28..37);
        words.push(command_word([0x15, 0, 0, 0]));

        let commands = decode_gx_command_stream(&words).unwrap();
        assert_eq!(commands.len(), 5);
        assert_eq!(commands[0].parameters, [2]);
        assert_eq!(commands[1].parameters.len(), 16);
        assert_eq!(commands[2].parameters.len(), 12);
        assert_eq!(commands[3].parameters.len(), 9);
        assert_eq!(commands[4].opcode, GxOpcode::Identity);
        assert!(commands[4].parameters.is_empty());
    }

    #[test]
    fn rejects_a_command_after_an_empty_slot() {
        let words = [command_word([0x10, 0, 0x15, 0]), 0];
        assert_eq!(
            decode_gx_command_stream(&words),
            Err(GxCommandStreamError::NonTrailingEmptySlot {
                word_index: 0,
                slot: 1,
            })
        );
    }

    #[test]
    fn reports_truncated_multiword_command_parameters() {
        let words = [command_word([0x23, 0, 0, 0]), 0x1234_5678];
        assert_eq!(
            decode_gx_command_stream(&words),
            Err(GxCommandStreamError::MissingParameters {
                word_index: 0,
                opcode: 0x23,
                expected: 2,
                available: 1,
            })
        );
    }

    #[test]
    fn unknown_opcode_is_a_zero_parameter_no_op_and_raw_value_is_preserved() {
        let words = [
            command_word([0xFE, 0, 0, 0]),
            0,
            command_word([0x15, 0, 0, 0]),
        ];
        let commands = decode_gx_command_stream(&words).unwrap();
        assert_eq!(commands.len(), 2);
        assert_eq!(commands[0].raw_opcode, 0xFE);
        assert_eq!(commands[0].opcode, GxOpcode::NoOp);
        assert!(commands[0].parameters.is_empty());
        assert_eq!(commands[1].opcode, GxOpcode::Identity);
    }

    #[test]
    fn command_metadata_uses_the_documented_ds_parameter_widths() {
        let cases = [
            (0x10, 1),
            (0x11, 0),
            (0x12, 1),
            (0x13, 1),
            (0x14, 1),
            (0x15, 0),
            (0x16, 16),
            (0x17, 12),
            (0x18, 16),
            (0x19, 12),
            (0x1A, 9),
            (0x1B, 3),
            (0x1C, 3),
            (0x20, 1),
            (0x21, 1),
            (0x22, 1),
            (0x23, 2),
            (0x24, 1),
            (0x25, 1),
            (0x26, 1),
            (0x27, 1),
            (0x28, 1),
            (0x29, 1),
            (0x2A, 1),
            (0x2B, 1),
            (0x30, 1),
            (0x31, 1),
            (0x32, 1),
            (0x33, 1),
            (0x34, 32),
            (0x40, 1),
            (0x41, 0),
            (0x50, 1),
            (0x60, 1),
            (0x70, 3),
            (0x71, 2),
            (0x72, 1),
        ];

        for (raw, expected) in cases {
            assert_eq!(
                GxOpcode::from_raw(raw).parameter_count(),
                expected,
                "opcode 0x{raw:02X}"
            );
        }
    }

    #[test]
    fn consumes_zero_dummy_word_after_a_trailing_zero_parameter_command() {
        let words = [
            command_word([0x41, 0, 0, 0]),
            0,
            command_word([0x15, 0, 0, 0]),
        ];
        let commands = decode_gx_command_stream(&words).unwrap();
        assert_eq!(commands.len(), 2);
        assert_eq!(commands[0].opcode, GxOpcode::EndVertices);
        assert_eq!(commands[1].opcode, GxOpcode::Identity);
    }

    #[test]
    fn requires_zero_dummy_word_before_the_next_command_word() {
        let words = [command_word([0x41, 0, 0, 0]), command_word([0x15, 0, 0, 0])];
        assert_eq!(
            decode_gx_command_stream(&words),
            Err(GxCommandStreamError::MissingZeroDummyWord { word_index: 0 })
        );
    }

    #[test]
    fn empty_command_words_are_ignored() {
        assert!(decode_gx_command_stream(&[0, 0]).unwrap().is_empty());
    }
}
