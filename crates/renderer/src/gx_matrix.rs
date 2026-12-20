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
    projection_stack: [G3dMatrix4; 1],
    position_stack: [G3dMatrix4; 32],
    directional_stack: [G3dMatrix4; 32],
    texture_stack: [G3dMatrix4; 1],
    projection_stack_pointer: u8,
    position_stack_pointer: u8,
    texture_stack_pointer: u8,
    stack_error: bool,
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
            Self::Matrix(error) => write!(formatter, "operação fx32: {error}"),
        }
    }
}

impl Error for GxMatrixError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Matrix(error) => Some(error),
            Self::NotMatrixOpcode(_) | Self::InvalidParameterCount { .. } => None,
        }
    }
}

impl From<G3dError> for GxMatrixError {
    fn from(error: G3dError) -> Self {
        Self::Matrix(error)
    }
}

const ZERO_MATRIX: G3dMatrix4 = G3dMatrix4::from_rows([[0; 4]; 4]);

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
            projection_stack: [ZERO_MATRIX; 1],
            position_stack: [ZERO_MATRIX; 32],
            directional_stack: [ZERO_MATRIX; 32],
            texture_stack: [ZERO_MATRIX; 1],
            projection_stack_pointer: 0,
            position_stack_pointer: 0,
            texture_stack_pointer: 0,
            stack_error: false,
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

    /// Ponteiro interno da pilha de posição/direcional (seis bits).
    #[must_use]
    pub const fn position_stack_pointer(&self) -> u8 {
        self.position_stack_pointer
    }

    /// Ponteiro interno da pilha de projeção (um bit).
    #[must_use]
    pub const fn projection_stack_pointer(&self) -> u8 {
        self.projection_stack_pointer
    }

    /// Ponteiro interno da pilha de textura (um bit).
    #[must_use]
    pub const fn texture_stack_pointer(&self) -> u8 {
        self.texture_stack_pointer
    }

    /// Indica que uma operação excedeu os limites documentados da pilha GX.
    #[must_use]
    pub const fn stack_error(&self) -> bool {
        self.stack_error
    }

    /// Bits de ponteiro e erro implementados do registrador GXSTAT.
    ///
    /// Bit 8–12 contém os cinco bits inferiores do ponteiro posição/direcional;
    /// bit 13 contém o ponteiro de projeção; bit 15 é o erro sticky de pilha.
    /// Os bits de busy/FIFO não são gerenciados por este executor síncrono.
    #[must_use]
    pub const fn gx_status_bits(&self) -> u32 {
        (((self.position_stack_pointer as u32) & 0x1F) << 8)
            | (((self.projection_stack_pointer as u32) & 0x1) << 13)
            | ((self.stack_error as u32) << 15)
    }

    /// Limpa o sinalizador sticky de overflow/underflow da pilha.
    pub fn clear_stack_error(&mut self) {
        self.stack_error = false;
    }

    /// Aplica o acknowledge W1C de GXSTAT: limpa erro e reinicia ponteiros de projeção/textura.
    pub fn acknowledge_gxstat_write(&mut self) {
        self.stack_error = false;
        self.projection_stack_pointer = 0;
        self.texture_stack_pointer = 0;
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
    /// As pilhas de projeção/textura têm um slot; posição/direcional compartilham
    /// 32 slots e um ponteiro interno de seis bits. Overflow/underflow define o
    /// bit sticky 15 de GXSTAT e a operação continua usando o índice mascarado,
    /// reproduzindo a semântica observada no hardware.
    ///
    /// # Errors
    ///
    /// Retorna erro se o opcode não for matricial, se a quantidade de
    /// parâmetros estiver incorreta ou se uma multiplicação exceder fx32.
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
            GxOpcode::PushMatrix => {
                self.push_matrix();
                Ok(())
            }
            GxOpcode::PopMatrix => {
                self.pop_matrix(command.parameters[0]);
                Ok(())
            }
            GxOpcode::StoreMatrix => {
                self.store_matrix(command.parameters[0]);
                Ok(())
            }
            GxOpcode::RestoreMatrix => {
                self.restore_matrix(command.parameters[0]);
                Ok(())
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

    fn push_matrix(&mut self) {
        match self.mode {
            GxMatrixMode::Projection => {
                if self.projection_stack_pointer > 0 {
                    self.stack_error = true;
                }
                self.projection_stack[0] = self.projection;
                self.projection_stack_pointer = self.projection_stack_pointer.wrapping_add(1) & 0x1;
            }
            GxMatrixMode::Texture => {
                if self.texture_stack_pointer > 0 {
                    self.stack_error = true;
                }
                self.texture_stack[0] = self.texture;
                self.texture_stack_pointer = self.texture_stack_pointer.wrapping_add(1) & 0x1;
            }
            GxMatrixMode::Position | GxMatrixMode::PositionVector => {
                if self.position_stack_pointer > 30 {
                    self.stack_error = true;
                }
                let slot = usize::from(self.position_stack_pointer & 0x1F);
                self.position_stack[slot] = self.position;
                self.directional_stack[slot] = self.directional;
                self.position_stack_pointer = self.position_stack_pointer.wrapping_add(1) & 0x3F;
            }
        }
    }

    fn pop_matrix(&mut self, parameter: u32) {
        match self.mode {
            GxMatrixMode::Projection => {
                if self.projection_stack_pointer == 0 {
                    self.stack_error = true;
                }
                self.projection_stack_pointer = self.projection_stack_pointer.wrapping_sub(1) & 0x1;
                self.projection = self.projection_stack[0];
            }
            GxMatrixMode::Texture => {
                if self.texture_stack_pointer == 0 {
                    self.stack_error = true;
                }
                self.texture_stack_pointer = self.texture_stack_pointer.wrapping_sub(1) & 0x1;
                self.texture = self.texture_stack[0];
            }
            GxMatrixMode::Position | GxMatrixMode::PositionVector => {
                let raw = (parameter & 0x3F) as i32;
                let amount = if raw & 0x20 != 0 { raw - 64 } else { raw };
                let next = (i32::from(self.position_stack_pointer) - amount) & 0x3F;
                self.position_stack_pointer = next as u8;
                if self.position_stack_pointer > 30 {
                    self.stack_error = true;
                }
                let slot = usize::from(self.position_stack_pointer & 0x1F);
                self.position = self.position_stack[slot];
                self.directional = self.directional_stack[slot];
            }
        }
    }

    fn store_matrix(&mut self, parameter: u32) {
        match self.mode {
            GxMatrixMode::Projection => {
                self.projection_stack[0] = self.projection;
            }
            GxMatrixMode::Texture => {
                self.texture_stack[0] = self.texture;
            }
            GxMatrixMode::Position | GxMatrixMode::PositionVector => {
                let address = (parameter & 0x1F) as u8;
                if address > 30 {
                    self.stack_error = true;
                }
                let slot = usize::from(address);
                self.position_stack[slot] = self.position;
                self.directional_stack[slot] = self.directional;
            }
        }
    }

    fn restore_matrix(&mut self, parameter: u32) {
        match self.mode {
            GxMatrixMode::Projection => {
                self.projection = self.projection_stack[0];
            }
            GxMatrixMode::Texture => {
                self.texture = self.texture_stack[0];
            }
            GxMatrixMode::Position | GxMatrixMode::PositionVector => {
                let address = (parameter & 0x1F) as u8;
                if address > 30 {
                    self.stack_error = true;
                }
                let slot = usize::from(address);
                self.position = self.position_stack[slot];
                self.directional = self.directional_stack[slot];
            }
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
    fn gxstat_acknowledge_resets_projection_texture_stack_pointers_only() {
        let mut engine = GxMatrixEngine::new();
        engine.apply(&command(GxOpcode::PushMatrix, &[])).unwrap();
        set_mode(&mut engine, 3);
        engine.apply(&command(GxOpcode::PushMatrix, &[])).unwrap();

        set_mode(&mut engine, 1);
        for _ in 0..32 {
            engine.apply(&command(GxOpcode::PushMatrix, &[])).unwrap();
        }
        assert_eq!(engine.projection_stack_pointer(), 1);
        assert_eq!(engine.texture_stack_pointer(), 1);
        assert_eq!(engine.position_stack_pointer(), 32);
        assert!(engine.stack_error());

        engine.acknowledge_gxstat_write();
        assert_eq!(engine.projection_stack_pointer(), 0);
        assert_eq!(engine.texture_stack_pointer(), 0);
        assert_eq!(engine.position_stack_pointer(), 32);
        assert!(!engine.stack_error());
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
    fn coordinate_stack_push_and_pop_restore_position_and_directional_matrices() {
        let mut engine = GxMatrixEngine::new();
        set_mode(&mut engine, 2);
        engine
            .apply(&command(GxOpcode::Translate, &[FX32_ONE as u32, 0, 0]))
            .unwrap();
        engine.apply(&command(GxOpcode::PushMatrix, &[])).unwrap();
        engine
            .apply(&command(GxOpcode::Translate, &[2 * FX32_ONE as u32, 0, 0]))
            .unwrap();

        assert_eq!(engine.position_stack_pointer(), 1);
        engine.apply(&command(GxOpcode::PopMatrix, &[1])).unwrap();

        assert_eq!(engine.position_stack_pointer(), 0);
        assert_eq!(
            engine.position().transform_position([0, 0, 0]).unwrap()[0],
            FX32_ONE
        );
        assert_eq!(
            engine.directional().transform_position([0, 0, 0]).unwrap()[0],
            FX32_ONE
        );
        assert!(!engine.stack_error());
    }

    #[test]
    fn position_and_directional_stack_are_saved_together_in_mode_one() {
        let mut engine = GxMatrixEngine::new();
        set_mode(&mut engine, 2);
        engine
            .apply(&command(GxOpcode::Translate, &[FX32_ONE as u32, 0, 0]))
            .unwrap();
        set_mode(&mut engine, 1);
        engine.apply(&command(GxOpcode::PushMatrix, &[])).unwrap();

        set_mode(&mut engine, 2);
        engine
            .apply(&command(GxOpcode::Translate, &[2 * FX32_ONE as u32, 0, 0]))
            .unwrap();
        set_mode(&mut engine, 1);
        engine.apply(&command(GxOpcode::PopMatrix, &[1])).unwrap();

        assert_eq!(
            engine.position().transform_position([0, 0, 0]).unwrap()[0],
            FX32_ONE
        );
        assert_eq!(
            engine.directional().transform_position([0, 0, 0]).unwrap()[0],
            FX32_ONE
        );
    }

    #[test]
    fn negative_six_bit_pop_offset_advances_the_coordinate_stack_pointer() {
        let mut engine = GxMatrixEngine::new();
        set_mode(&mut engine, 1);
        engine
            .apply(&command(GxOpcode::PopMatrix, &[0x3F]))
            .unwrap();

        assert_eq!(engine.position_stack_pointer(), 1);
        assert!(!engine.stack_error());
        assert_eq!((engine.gx_status_bits() >> 8) & 0x1F, 1);
    }

    #[test]
    fn coordinate_stack_overflow_sets_sticky_gxstat_flag_and_keeps_wrapping() {
        let mut engine = GxMatrixEngine::new();
        set_mode(&mut engine, 1);
        for _ in 0..32 {
            engine.apply(&command(GxOpcode::PushMatrix, &[])).unwrap();
        }

        assert_eq!(engine.position_stack_pointer(), 32);
        assert!(engine.stack_error());
        assert_ne!(engine.gx_status_bits() & (1 << 15), 0);
        assert_eq!((engine.gx_status_bits() >> 8) & 0x1F, 0);

        engine.clear_stack_error();
        assert!(!engine.stack_error());
        assert_eq!(engine.gx_status_bits() & (1 << 15), 0);
    }

    #[test]
    fn indexed_store_restore_does_not_change_the_stack_pointer() {
        let mut engine = GxMatrixEngine::new();
        set_mode(&mut engine, 2);
        engine
            .apply(&command(GxOpcode::Translate, &[3 * FX32_ONE as u32, 0, 0]))
            .unwrap();
        engine
            .apply(&command(GxOpcode::StoreMatrix, &[31]))
            .unwrap();
        assert!(engine.stack_error());
        let pointer = engine.position_stack_pointer();

        engine
            .apply(&command(GxOpcode::Translate, &[2 * FX32_ONE as u32, 0, 0]))
            .unwrap();
        engine
            .apply(&command(GxOpcode::RestoreMatrix, &[31]))
            .unwrap();

        assert_eq!(engine.position_stack_pointer(), pointer);
        assert_eq!(
            engine.position().transform_position([0, 0, 0]).unwrap()[0],
            3 * FX32_ONE
        );
        assert_eq!(
            engine.directional().transform_position([0, 0, 0]).unwrap()[0],
            3 * FX32_ONE
        );
    }

    #[test]
    fn projection_and_texture_single_slot_stacks_ignore_pop_parameter() {
        let mut engine = GxMatrixEngine::new();
        engine
            .apply(&command(GxOpcode::Translate, &[FX32_ONE as u32, 0, 0]))
            .unwrap();
        engine.apply(&command(GxOpcode::PushMatrix, &[])).unwrap();
        engine
            .apply(&command(GxOpcode::Translate, &[2 * FX32_ONE as u32, 0, 0]))
            .unwrap();
        engine.apply(&command(GxOpcode::PopMatrix, &[31])).unwrap();

        assert_eq!(engine.projection_stack_pointer(), 0);
        assert_eq!(
            engine.projection().transform_position([0, 0, 0]).unwrap()[0],
            FX32_ONE
        );

        set_mode(&mut engine, 3);
        engine
            .apply(&command(GxOpcode::Translate, &[2 * FX32_ONE as u32, 0, 0]))
            .unwrap();
        engine.apply(&command(GxOpcode::PushMatrix, &[])).unwrap();
        engine
            .apply(&command(GxOpcode::Translate, &[FX32_ONE as u32, 0, 0]))
            .unwrap();
        engine.apply(&command(GxOpcode::PopMatrix, &[0])).unwrap();

        assert_eq!(engine.texture_stack_pointer(), 0);
        assert_eq!(
            engine.texture().transform_position([0, 0, 0]).unwrap()[0],
            2 * FX32_ONE
        );
    }

    #[test]
    fn single_slot_stack_overflow_sets_the_same_sticky_error_flag() {
        let mut engine = GxMatrixEngine::new();
        engine.apply(&command(GxOpcode::PushMatrix, &[])).unwrap();
        engine.apply(&command(GxOpcode::PushMatrix, &[])).unwrap();

        assert_eq!(engine.projection_stack_pointer(), 0);
        assert!(engine.stack_error());
        assert_ne!(engine.gx_status_bits() & (1 << 15), 0);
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
