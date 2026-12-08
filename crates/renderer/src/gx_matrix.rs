//! Execução inicial das operações matriciais da Geometry Engine DS.
//!
//! Este módulo consome comandos GX já decodificados. Implementa modos e as
//! transformações 4x4/4x3/3x3, escala e translação com a ordem de produto
//! documentada pelo hardware. Operações de pilha são recusadas explicitamente
//! até existir um modelo separado e testado de ponteiros/overflow do GXSTAT.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::g3d::{FX32_ONE, G3dError, G3dMatrix4};
use crate::gx_fifo::{GxCommand, GxOpcode};

/// Modo selecionado pela operação GX MTX_MODE.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum GxMatrixMode {
    /// Matriz de projeção.
    Projection = 0,
    /// Matriz de posição; os comandos de pilha também sincronizam a direcional.
    Position = 1,
    /// Matriz de posição e matriz direcional simultaneamente.
    PositionVector = 2,
    /// Matriz de coordenadas de textura.
    Texture = 3,
}

impl GxMatrixMode {
    const fn from_parameter(value: u32) -> Self {
        match value & 0x3 {
            0 => Self::Projection,
            1 => Self::Position,
            2 => Self::PositionVector,
            _ => Self::Texture,
        }
    }
}

/// Estado matricial lógico da Geometry Engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GxMatrixEngine {
    mode: GxMatrixMode,
    projection: G3dMatrix4,
    position: G3dMatrix4,
    directional: G3dMatrix4,
    texture: G3dMatrix4,
}

/// Erro ao executar uma operação GX sobre o estado matricial.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GxMatrixError {
    /// O opcode não pertence ao subconjunto matricial implementado.
    NotMatrixOpcode(u8),
    /// A quantidade de parâmetros não corresponde ao comando.
    InvalidParameterCount {
        /// Opcode original.
        opcode: u8,
        /// Quantidade exigida pelo comando.
        expected: usize,
        /// Quantidade entregue.
        actual: usize,
    },
    /// A operação depende das pilhas GX ainda não implementadas.
    StackCommandDeferred(u8),
    /// Uma operação excedeu os limites de fx32.
    Matrix(G3dError),
}

impl Display for GxMatrixError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotMatrixOpcode(opcode) => {
                write!(
                    formatter,
                    "opcode GX 0x{opcode:02X} não é uma operação matricial"
                )
            }
            Self::InvalidParameterCount {
                opcode,
                expected,
                actual,
            } => write!(
                formatter,
                "opcode GX 0x{opcode:02X} exige {expected} parâmetros, recebeu {actual}"
            ),
            Self::StackCommandDeferred(opcode) => write!(
                formatter,
                "opcode GX 0x{opcode:02X} depende da implementação das pilhas matriciais"
            ),
            Self::Matrix(error) => write!(formatter, "operação fx32: {error}"),
        }
    }
}

impl Error for GxMatrixError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Matrix(error) => Some(error),
            Self::NotMatrixOpcode(_)
            | Self::InvalidParameterCount { .. }
            | Self::StackCommandDeferred(_) => None,
        }
    }
}

impl From<G3dError> for GxMatrixError {
    fn from(error: G3dError) -> Self {
        Self::Matrix(error)
    }
}

impl Default for GxMatrixEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl GxMatrixEngine {
    /// Cria o estado matricial com as quatro matrizes na identidade e modo 0.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            mode: GxMatrixMode::Projection,
            projection: G3dMatrix4::identity(),
            position: G3dMatrix4::identity(),
            directional: G3dMatrix4::identity(),
            texture: G3dMatrix4::identity(),
        }
    }

    /// Modo ativo da Geometry Engine.
    #[must_use]
    pub const fn mode(&self) -> GxMatrixMode {
        self.mode
    }

    /// Matriz de projeção atual.
    #[must_use]
    pub const fn projection(&self) -> &G3dMatrix4 {
        &self.projection
    }

    /// Matriz de posição atual.
    #[must_use]
    pub const fn position(&self) -> &G3dMatrix4 {
        &self.position
    }

    /// Matriz direcional atual, usada para vetores normais e de luz.
    #[must_use]
    pub const fn directional(&self) -> &G3dMatrix4 {
        &self.directional
    }

    /// Matriz de coordenadas de textura atual.
    #[must_use]
    pub const fn texture(&self) -> &G3dMatrix4 {
        &self.texture
    }

    /// Aplica uma operação matricial GX já enquadrada pelo decodificador.
    ///
    /// Os parâmetros do GX são lidos como linhas na convenção de vetores-linha;
    /// a entrada é transposta para o armazenamento por vetores-coluna de G3d.
    /// Como o hardware aplica C = M * C, a forma transposta é atualizada à
    /// direita: C_transposta = C_transposta * M_transposta. No modo 2, as
    /// operações atualizam posição e direcional, exceto SCALE, que altera
    /// somente posição. Os modos 0 e 3 alteram projeção e textura.
    ///
    /// PUSH/POP/STORE/RESTORE retornam StackCommandDeferred: não são
    /// silenciosamente ignorados nem simulados sem os ponteiros reais.
    ///
    /// # Errors
    ///
    /// Retorna erro se o opcode não for matricial, se a quantidade de
    /// parâmetros estiver incorreta, se a operação depender de pilhas ainda
    /// não implementadas ou se uma multiplicação exceder fx32.
    pub fn apply(&mut self, command: &GxCommand) -> Result<(), GxMatrixError> {
        let opcode = command.opcode;
        let expected = opcode.parameter_count();
        if command.parameters.len() != expected {
            return Err(GxMatrixError::InvalidParameterCount {
                opcode: command.raw_opcode,
                expected,
                actual: command.parameters.len(),
            });
        }

        match opcode {
            GxOpcode::NoOp => Ok(()),
            GxOpcode::MatrixMode => {
                self.mode = GxMatrixMode::from_parameter(command.parameters[0]);
                Ok(())
            }
            GxOpcode::PushMatrix
            | GxOpcode::PopMatrix
            | GxOpcode::StoreMatrix
            | GxOpcode::RestoreMatrix => {
                Err(GxMatrixError::StackCommandDeferred(command.raw_opcode))
            }
            GxOpcode::Identity => self.apply_to_selected(|_| Ok(G3dMatrix4::identity()), true),
            GxOpcode::LoadMatrix4x4 => {
                let matrix = matrix_4x4(&command.parameters);
                self.apply_to_selected(|_| Ok(matrix), true)
            }
            GxOpcode::LoadMatrix4x3 => {
                let matrix = matrix_4x3(&command.parameters);
                self.apply_to_selected(|_| Ok(matrix), true)
            }
            GxOpcode::MultiplyMatrix4x4 => {
                let operand = matrix_4x4(&command.parameters);
                self.apply_to_selected(|current| current.multiply(operand), true)
            }
            GxOpcode::MultiplyMatrix4x3 => {
                let operand = matrix_4x3(&command.parameters);
                self.apply_to_selected(|current| current.multiply(operand), true)
            }
            GxOpcode::MultiplyMatrix3x3 => {
                let operand = matrix_3x3(&command.parameters);
                self.apply_to_selected(|current| current.multiply(operand), true)
            }
            GxOpcode::Scale => {
                let operand = G3dMatrix4::scale(
                    fixed(command.parameters[0]),
                    fixed(command.parameters[1]),
                    fixed(command.parameters[2]),
                );
                self.apply_to_selected(|current| current.multiply(operand), false)
            }
            GxOpcode::Translate => {
                let operand = G3dMatrix4::translation(
                    fixed(command.parameters[0]),
                    fixed(command.parameters[1]),
                    fixed(command.parameters[2]),
                );
                self.apply_to_selected(|current| current.multiply(operand), true)
            }
            _ => Err(GxMatrixError::NotMatrixOpcode(command.raw_opcode)),
        }
    }

    fn apply_to_selected(
        &mut self,
        operation: impl Fn(&G3dMatrix4) -> Result<G3dMatrix4, G3dError>,
        update_directional: bool,
    ) -> Result<(), GxMatrixError> {
        match self.mode {
            GxMatrixMode::Projection => self.projection = operation(&self.projection)?,
            GxMatrixMode::Position => self.position = operation(&self.position)?,
            GxMatrixMode::PositionVector => {
                self.position = operation(&self.position)?;
                if update_directional {
                    self.directional = operation(&self.directional)?;
                }
            }
            GxMatrixMode::Texture => self.texture = operation(&self.texture)?,
        }
        Ok(())
    }
}

fn fixed(parameter: u32) -> i32 {
    parameter as i32
}

fn matrix_4x4(parameters: &[u32]) -> G3dMatrix4 {
    let mut ds_rows = [[0_i32; 4]; 4];
    for (index, parameter) in parameters.iter().copied().enumerate() {
        ds_rows[index / 4][index % 4] = fixed(parameter);
    }
    transpose_rows(ds_rows)
}

fn matrix_4x3(parameters: &[u32]) -> G3dMatrix4 {
    let mut ds_rows = [
        [0, 0, 0, 0],
        [0, 0, 0, 0],
        [0, 0, 0, 0],
        [0, 0, 0, FX32_ONE],
    ];
    for (index, parameter) in parameters.iter().copied().enumerate() {
        ds_rows[index / 3][index % 3] = fixed(parameter);
    }
    transpose_rows(ds_rows)
}

fn matrix_3x3(parameters: &[u32]) -> G3dMatrix4 {
    let mut ds_rows = *G3dMatrix4::identity().rows();
    for (index, parameter) in parameters.iter().copied().enumerate() {
        ds_rows[index / 3][index % 3] = fixed(parameter);
    }
    transpose_rows(ds_rows)
}

fn transpose_rows(ds_rows: [[i32; 4]; 4]) -> G3dMatrix4 {
    let mut rows = [[0_i32; 4]; 4];
    for (row_index, row) in rows.iter_mut().enumerate() {
        for (column_index, value) in row.iter_mut().enumerate() {
            *value = ds_rows[column_index][row_index];
        }
    }
    G3dMatrix4::from_rows(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(opcode: GxOpcode, parameters: &[u32]) -> GxCommand {
        GxCommand {
            raw_opcode: opcode as u8,
            opcode,
            parameters: parameters.to_vec(),
        }
    }

    fn set_mode(engine: &mut GxMatrixEngine, mode: u32) {
        engine
            .apply(&command(GxOpcode::MatrixMode, &[mode]))
            .unwrap();
    }

    #[test]
    fn mode_zero_and_three_keep_projection_and_texture_matrices_separate() {
        let mut engine = GxMatrixEngine::new();
        let translation = [FX32_ONE as u32, 0, 0];

        engine
            .apply(&command(GxOpcode::Translate, &translation))
            .unwrap();
        assert_eq!(
            engine.projection().transform_position([0, 0, 0]).unwrap()[0],
            FX32_ONE
        );

        set_mode(&mut engine, 3);
        engine
            .apply(&command(GxOpcode::Translate, &translation))
            .unwrap();
        assert_eq!(
            engine.texture().transform_position([0, 0, 0]).unwrap()[0],
            FX32_ONE
        );
        assert_eq!(
            engine.projection().transform_position([0, 0, 0]).unwrap()[0],
            FX32_ONE
        );
    }

    #[test]
    fn mode_one_changes_position_without_changing_directional_matrix() {
        let mut engine = GxMatrixEngine::new();
        set_mode(&mut engine, 1);

        let scale = [2 * FX32_ONE as u32, 3 * FX32_ONE as u32, FX32_ONE as u32];
        engine.apply(&command(GxOpcode::Scale, &scale)).unwrap();

        assert_eq!(
            engine
                .position()
                .transform_position([FX32_ONE, FX32_ONE, 0])
                .unwrap(),
            [2 * FX32_ONE, 3 * FX32_ONE, 0, FX32_ONE]
        );
        assert_eq!(
            engine
                .directional()
                .transform_position([FX32_ONE, FX32_ONE, 0])
                .unwrap(),
            [FX32_ONE, FX32_ONE, 0, FX32_ONE]
        );
    }

    #[test]
    fn mode_two_updates_position_and_directional_but_scale_only_position() {
        let mut engine = GxMatrixEngine::new();
        set_mode(&mut engine, 2);

        let translation = [FX32_ONE as u32, 0, 0];
        engine
            .apply(&command(GxOpcode::Translate, &translation))
            .unwrap();
        assert_eq!(
            engine.position().transform_position([0, 0, 0]).unwrap()[0],
            FX32_ONE
        );
        assert_eq!(
            engine.directional().transform_position([0, 0, 0]).unwrap()[0],
            FX32_ONE
        );

        let scale = [
            2 * FX32_ONE as u32,
            2 * FX32_ONE as u32,
            2 * FX32_ONE as u32,
        ];
        engine.apply(&command(GxOpcode::Scale, &scale)).unwrap();
        assert_eq!(engine.position().rows()[0][0], 2 * FX32_ONE);
        assert_eq!(engine.directional().rows()[0][0], FX32_ONE);
    }

    #[test]
    fn multiply_transposes_the_hardware_product_order_correctly() {
        let mut engine = GxMatrixEngine::new();
        let translation = [FX32_ONE as u32, 0, 0];
        engine
            .apply(&command(GxOpcode::Translate, &translation))
            .unwrap();

        let scale = [2 * FX32_ONE as u32, FX32_ONE as u32, FX32_ONE as u32];
        engine.apply(&command(GxOpcode::Scale, &scale)).unwrap();

        // Hardware C = S * T; the equivalent column-vector form is T' * S'.
        assert_eq!(
            engine
                .projection()
                .transform_position([FX32_ONE, 0, 0])
                .unwrap()[0],
            3 * FX32_ONE
        );
    }

    #[test]
    fn all_matrix_multiply_widths_keep_the_hardware_order() {
        let scale_4x4 = [
            2 * FX32_ONE as u32,
            0,
            0,
            0,
            0,
            FX32_ONE as u32,
            0,
            0,
            0,
            0,
            FX32_ONE as u32,
            0,
            0,
            0,
            0,
            FX32_ONE as u32,
        ];
        let scale_4x3 = [
            2 * FX32_ONE as u32,
            0,
            0,
            0,
            FX32_ONE as u32,
            0,
            0,
            0,
            FX32_ONE as u32,
            0,
            0,
            0,
        ];
        let scale_3x3 = [
            2 * FX32_ONE as u32,
            0,
            0,
            0,
            FX32_ONE as u32,
            0,
            0,
            0,
            FX32_ONE as u32,
        ];
        let operations: [(GxOpcode, &[u32]); 3] = [
            (GxOpcode::MultiplyMatrix4x4, &scale_4x4),
            (GxOpcode::MultiplyMatrix4x3, &scale_4x3),
            (GxOpcode::MultiplyMatrix3x3, &scale_3x3),
        ];

        for (opcode, parameters) in operations {
            let mut engine = GxMatrixEngine::new();
            engine
                .apply(&command(GxOpcode::Translate, &[FX32_ONE as u32, 0, 0]))
                .unwrap();
            engine.apply(&command(opcode, parameters)).unwrap();

            assert_eq!(
                engine
                    .projection()
                    .transform_position([FX32_ONE, 0, 0])
                    .unwrap()[0],
                3 * FX32_ONE,
                "opcode 0x{:02X}",
                opcode as u8
            );
        }
    }

    #[test]
    fn translation_after_scale_uses_transposed_hardware_order() {
        let mut engine = GxMatrixEngine::new();
        let scale = [2 * FX32_ONE as u32, FX32_ONE as u32, FX32_ONE as u32];
        engine.apply(&command(GxOpcode::Scale, &scale)).unwrap();
        let translation = [FX32_ONE as u32, 0, 0];
        engine
            .apply(&command(GxOpcode::Translate, &translation))
            .unwrap();

        assert_eq!(
            engine
                .projection()
                .transform_position([FX32_ONE, 0, 0])
                .unwrap()[0],
            4 * FX32_ONE
        );
    }

    #[test]
    fn four_by_three_load_pads_the_fourth_column_without_scaling_w() {
        let mut engine = GxMatrixEngine::new();
        let values = [
            FX32_ONE as u32,
            0,
            0,
            0,
            FX32_ONE as u32,
            0,
            0,
            0,
            FX32_ONE as u32,
            3 * FX32_ONE as u32,
            4 * FX32_ONE as u32,
            5 * FX32_ONE as u32,
        ];
        engine
            .apply(&command(GxOpcode::LoadMatrix4x3, &values))
            .unwrap();

        assert_eq!(engine.projection().rows()[0][3], 3 * FX32_ONE);
        assert_eq!(engine.projection().rows()[1][3], 4 * FX32_ONE);
        assert_eq!(engine.projection().rows()[2][3], 5 * FX32_ONE);
        assert_eq!(engine.projection().rows()[3], [0, 0, 0, FX32_ONE]);
    }

    #[test]
    fn four_by_four_load_transposes_row_vector_translation() {
        let mut engine = GxMatrixEngine::new();
        let values = [
            FX32_ONE as u32,
            0,
            0,
            0,
            0,
            FX32_ONE as u32,
            0,
            0,
            0,
            0,
            FX32_ONE as u32,
            0,
            2 * FX32_ONE as u32,
            3 * FX32_ONE as u32,
            4 * FX32_ONE as u32,
            FX32_ONE as u32,
        ];
        engine
            .apply(&command(GxOpcode::LoadMatrix4x4, &values))
            .unwrap();

        assert_eq!(engine.projection().rows()[0][3], 2 * FX32_ONE);
        assert_eq!(engine.projection().rows()[1][3], 3 * FX32_ONE);
        assert_eq!(engine.projection().rows()[2][3], 4 * FX32_ONE);
        assert_eq!(
            engine
                .projection()
                .transform_position([FX32_ONE, 0, 0])
                .unwrap(),
            [3 * FX32_ONE, 3 * FX32_ONE, 4 * FX32_ONE, FX32_ONE]
        );
    }

    #[test]
    fn three_by_three_multiply_preserves_homogeneous_w() {
        let mut engine = GxMatrixEngine::new();
        let values = [
            2 * FX32_ONE as u32,
            0,
            0,
            0,
            3 * FX32_ONE as u32,
            0,
            0,
            0,
            4 * FX32_ONE as u32,
        ];
        engine
            .apply(&command(GxOpcode::MultiplyMatrix3x3, &values))
            .unwrap();

        assert_eq!(engine.projection().rows()[0][0], 2 * FX32_ONE);
        assert_eq!(engine.projection().rows()[1][1], 3 * FX32_ONE);
        assert_eq!(engine.projection().rows()[2][2], 4 * FX32_ONE);
        assert_eq!(engine.projection().rows()[3][3], FX32_ONE);
    }

    #[test]
    fn stack_commands_fail_explicitly_instead_of_being_silently_ignored() {
        let mut engine = GxMatrixEngine::new();
        assert_eq!(
            engine.apply(&command(GxOpcode::PushMatrix, &[])),
            Err(GxMatrixError::StackCommandDeferred(0x11))
        );
    }

    #[test]
    fn rejects_invalid_parameter_count_and_non_matrix_opcodes() {
        let mut engine = GxMatrixEngine::new();
        assert!(matches!(
            engine.apply(&command(GxOpcode::Translate, &[1, 2])),
            Err(GxMatrixError::InvalidParameterCount { .. })
        ));
        assert_eq!(
            engine.apply(&command(GxOpcode::Color, &[0])),
            Err(GxMatrixError::NotMatrixOpcode(0x20))
        );
    }
}
