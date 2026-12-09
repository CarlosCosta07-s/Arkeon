//! FIFO e PIPE da Geometry Engine 3D do Nintendo DS.
//!
//! Modela o transporte MMIO, não a execução geométrica. Command words diretas
//! são expandidas em entradas de 40 bits; as portas indiretas recebem parâmetros
//! por opcode. O consumidor host retira entradas prontas do PIPE.

use core::fmt::{self, Display, Formatter};
use std::error::Error;

/// Primeiro endereço da janela GXFIFO.
pub const GX_GXFIFO_ADDRESS_BASE: u32 = 0x0400_0400;
/// Fim exclusivo dos aliases GXFIFO.
pub const GX_GXFIFO_ADDRESS_END: u32 = 0x0400_0440;
/// Primeira porta indireta.
pub const GX_COMMAND_PORTS_ADDRESS_BASE: u32 = 0x0400_0440;
/// Fim exclusivo das portas indiretas.
pub const GX_COMMAND_PORTS_ADDRESS_END: u32 = 0x0400_0600;
/// Endereço do GXSTAT.
pub const GX_STATUS_ADDRESS: u32 = 0x0400_0600;
/// Endereço do RAM_COUNT.
pub const GX_RAM_COUNT_ADDRESS: u32 = 0x0400_0604;
/// Endereço inicial do resultado XYZW de POS_TEST.
pub const GX_POSITION_TEST_RESULT_ADDRESS: u32 = 0x0400_0620;
/// Endereço inicial do resultado XYZ de VEC_TEST.
pub const GX_VECTOR_TEST_RESULT_ADDRESS: u32 = 0x0400_0630;
/// Base dos registradores de renderização 3D (EDGE_COLOR até TOON_TABLE).
pub const GX_3D_CONTROL_REGISTERS_BASE: u32 = 0x0400_0330;
/// Fim exclusivo dos registradores de renderização 3D.
pub const GX_3D_CONTROL_REGISTERS_END: u32 = 0x0400_0400;
/// Tamanho dos registradores de renderização 3D.
pub const GX_3D_CONTROL_REGISTERS_BYTES: usize =
    (GX_3D_CONTROL_REGISTERS_END - GX_3D_CONTROL_REGISTERS_BASE) as usize;
/// Endereço inicial do resultado CLIPMTX_RESULT.
pub const GX_CLIP_MATRIX_RESULT_ADDRESS: u32 = 0x0400_0640;
/// Endereço inicial do resultado VECMTX_RESULT.
pub const GX_VECTOR_MATRIX_RESULT_ADDRESS: u32 = 0x0400_0680;
/// Fim exclusivo dos resultados de matrizes 3D.
pub const GX_MATRIX_RESULTS_END: u32 = 0x0400_06A4;

/// Capacidade da Command FIFO, sem contar o PIPE.
pub const GX_COMMAND_FIFO_CAPACITY: usize = 256;
/// Capacidade do PIPE.
pub const GX_COMMAND_PIPE_CAPACITY: usize = 4;

const INDIRECT_OPCODE_BASE: u8 = 0x10;
const INDIRECT_OPCODE_COUNT: usize = 0x70;

/// Uma entrada da Geometry Engine: opcode e parâmetro de 32 bits.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DsGeometryFifoEntry {
    /// Opcode desta entrada de 40 bits.
    pub opcode: u8,
    /// Palavra de parâmetro; comandos sem parâmetros ignoram este campo.
    pub parameter: u32,
}

/// Erros de transporte da FIFO/PIPE GX.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DsGeometryFifoError {
    /// FIFO e PIPE estão cheios.
    FifoFull,
    /// Um opcode não zero apareceu depois de um slot vazio do command word.
    NonTrailingEmptySlot {
        /// Índice do slot vazio seguido por outro opcode, de zero a três.
        slot: u8,
    },
    /// Era exigida uma palavra dummy zero antes do próximo command word.
    MissingZeroDummyWord,
    /// Opcode sem porta indireta no intervalo de portas.
    InvalidCommandPort {
        /// Opcode solicitado para a porta indireta.
        opcode: u8,
    },
}

impl Display for DsGeometryFifoError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::FifoFull => formatter.write_str("Command FIFO e PIPE estão cheios"),
            Self::NonTrailingEmptySlot { slot } => write!(
                formatter,
                "command word GX possui slot vazio antes do slot {slot}"
            ),
            Self::MissingZeroDummyWord => {
                formatter.write_str("command word GX exige parâmetro dummy zero")
            }
            Self::InvalidCommandPort { opcode } => write!(
                formatter,
                "opcode GX 0x{opcode:02X} não possui porta indireta"
            ),
        }
    }
}

impl Error for DsGeometryFifoError {}

#[derive(Debug, Clone, Copy, Default)]
struct PendingDirectCommand {
    opcode: u8,
    parameter_count: u8,
    valid: bool,
}

#[derive(Debug, Clone, Copy)]
struct PendingIndirectCommand {
    parameters: [u32; 32],
    parameter_count: u8,
}

impl PendingIndirectCommand {
    const EMPTY: Self = Self {
        parameters: [0; 32],
        parameter_count: 0,
    };
}

/// Quantidade de parâmetros de um opcode GX conhecido; None significa reservado.
#[must_use]
pub const fn gx_opcode_parameter_count(opcode: u8) -> Option<u8> {
    match opcode {
        0x10 => Some(1),
        0x11 => Some(0),
        0x12..=0x14 => Some(1),
        0x15 => Some(0),
        0x16 | 0x18 => Some(16),
        0x17 | 0x19 => Some(12),
        0x1A => Some(9),
        0x1B | 0x1C => Some(3),
        0x20..=0x22 => Some(1),
        0x23 => Some(2),
        0x24..=0x2B => Some(1),
        0x30..=0x33 => Some(1),
        0x34 => Some(32),
        0x40 => Some(1),
        0x41 => Some(0),
        0x50 | 0x60 => Some(1),
        0x70 => Some(3),
        0x71 => Some(2),
        0x72 => Some(1),
        _ => None,
    }
}

/// Transporte MMIO com FIFO de 256 e PIPE de quatro entradas.
///
/// Não executa comandos. O host deve consumir o PIPE e encaminhar entradas ao
/// interpretador GX; GXSTAT reflete as entradas que continuam pendentes.
#[derive(Debug, Clone)]
pub struct DsGeometryFifo {
    pipe: [DsGeometryFifoEntry; GX_COMMAND_PIPE_CAPACITY],
    pipe_len: usize,
    fifo: [DsGeometryFifoEntry; GX_COMMAND_FIFO_CAPACITY],
    fifo_read: usize,
    fifo_write: usize,
    fifo_len: usize,
    direct_commands: [PendingDirectCommand; 4],
    direct_count: usize,
    direct_index: usize,
    direct_parameters_remaining: u8,
    direct_dummy_after_word: bool,
    direct_needs_dummy: bool,
    indirect_commands: [PendingIndirectCommand; INDIRECT_OPCODE_COUNT],
    hardware_registers: [u8; GX_3D_CONTROL_REGISTERS_BYTES],
    ram_count: u32,
    clip_matrix_result: [u32; 16],
    vector_matrix_result: [u32; 9],
    position_stack_pointer: u8,
    projection_stack_pointer: u8,
    matrix_stack_busy: bool,
    matrix_stack_error: bool,
    matrix_stack_reset_requested: bool,
    position_test_result: [u32; 4],
    vector_test_result: [u16; 3],
    box_test_result: bool,
    fifo_irq_mode: u8,
    engine_busy: bool,
}

impl Default for DsGeometryFifo {
    fn default() -> Self {
        Self::new()
    }
}

impl DsGeometryFifo {
    /// Cria o dispositivo vazio.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            pipe: [DsGeometryFifoEntry {
                opcode: 0,
                parameter: 0,
            }; GX_COMMAND_PIPE_CAPACITY],
            pipe_len: 0,
            fifo: [DsGeometryFifoEntry {
                opcode: 0,
                parameter: 0,
            }; GX_COMMAND_FIFO_CAPACITY],
            fifo_read: 0,
            fifo_write: 0,
            fifo_len: 0,
            direct_commands: [PendingDirectCommand {
                opcode: 0,
                parameter_count: 0,
                valid: false,
            }; 4],
            direct_count: 0,
            direct_index: 0,
            direct_parameters_remaining: 0,
            direct_dummy_after_word: false,
            direct_needs_dummy: false,
            indirect_commands: [PendingIndirectCommand::EMPTY; INDIRECT_OPCODE_COUNT],
            hardware_registers: [0; GX_3D_CONTROL_REGISTERS_BYTES],
            ram_count: 0,
            clip_matrix_result: [0; 16],
            vector_matrix_result: [0; 9],
            position_stack_pointer: 0,
            projection_stack_pointer: 0,
            matrix_stack_busy: false,
            matrix_stack_error: false,
            matrix_stack_reset_requested: false,
            position_test_result: [0; 4],
            vector_test_result: [0; 3],
            box_test_result: false,
            fifo_irq_mode: 0,
            engine_busy: false,
        }
    }

    /// Recebe uma palavra do GXFIFO ou de um alias.
    ///
    /// O command word é decodificado em até quatro opcodes. Os parâmetros
    /// seguintes são consumidos na ordem dos slots; o dummy zero terminal
    /// não ocupa uma entrada.
    pub fn write_direct_word(&mut self, value: u32) -> Result<(), DsGeometryFifoError> {
        if self.direct_needs_dummy {
            if value != 0 {
                return Err(DsGeometryFifoError::MissingZeroDummyWord);
            }
            self.direct_needs_dummy = false;
            return Ok(());
        }

        if self.direct_parameters_remaining != 0 {
            let command = self.direct_commands[self.direct_index];
            let trailing_zero_entries = if self.direct_parameters_remaining == 1 {
                self.pending_zero_parameter_entries(self.direct_index + 1)
            } else {
                0
            };
            if self.available_entries() < 1 + trailing_zero_entries {
                return Err(DsGeometryFifoError::FifoFull);
            }
            self.enqueue_entry(DsGeometryFifoEntry {
                opcode: command.opcode,
                parameter: value,
            })?;
            self.direct_parameters_remaining -= 1;
            if self.direct_parameters_remaining == 0 {
                self.direct_index += 1;
                self.advance_direct_commands()?;
            }
            return Ok(());
        }

        if self.direct_count != 0 {
            self.advance_direct_commands()?;
            if self.direct_parameters_remaining != 0 {
                return self.write_direct_word(value);
            }
        }

        let mut commands = [PendingDirectCommand::default(); 4];
        let mut count = 0;
        let mut saw_empty_slot = false;
        let mut terminal_has_no_parameters = false;
        for (slot, opcode) in value.to_le_bytes().into_iter().enumerate() {
            if opcode == 0 {
                saw_empty_slot = true;
                continue;
            }
            if saw_empty_slot {
                return Err(DsGeometryFifoError::NonTrailingEmptySlot { slot: slot as u8 });
            }
            let parameter_count = gx_opcode_parameter_count(opcode);
            commands[count] = PendingDirectCommand {
                opcode,
                parameter_count: parameter_count.unwrap_or(0),
                valid: parameter_count.is_some(),
            };
            count += 1;
            terminal_has_no_parameters = parameter_count.unwrap_or(0) == 0;
        }
        if count == 0 {
            return Ok(());
        }

        let leading_zero_entries = commands[..count]
            .iter()
            .take_while(|command| command.parameter_count == 0)
            .filter(|command| command.valid)
            .count();
        if self.available_entries() < leading_zero_entries {
            return Err(DsGeometryFifoError::FifoFull);
        }

        self.direct_commands = commands;
        self.direct_count = count;
        self.direct_index = 0;
        self.direct_parameters_remaining = 0;
        self.direct_dummy_after_word = terminal_has_no_parameters;
        self.advance_direct_commands()
    }

    /// Recebe uma escrita em uma porta indireta 0x04000440..0x040005FF.
    ///
    /// Parâmetros são acumulados por opcode. A sequência completa só é publicada
    /// na FIFO quando o último parâmetro chega; uma tentativa bloqueada por FIFO
    /// cheia preserva os parâmetros anteriores e não consome o último valor.
    pub fn write_command_port(
        &mut self,
        opcode: u8,
        value: u32,
    ) -> Result<(), DsGeometryFifoError> {
        if !(INDIRECT_OPCODE_BASE..0x80).contains(&opcode) {
            return Err(DsGeometryFifoError::InvalidCommandPort { opcode });
        }
        let Some(parameter_count) = gx_opcode_parameter_count(opcode) else {
            return Ok(());
        };

        if parameter_count == 0 {
            self.enqueue_entry(DsGeometryFifoEntry {
                opcode,
                parameter: value,
            })?;
            return Ok(());
        }

        let index = usize::from(opcode - INDIRECT_OPCODE_BASE);
        let expected = usize::from(parameter_count);
        let collected = usize::from(self.indirect_commands[index].parameter_count);

        if collected + 1 < expected {
            let pending = &mut self.indirect_commands[index];
            pending.parameters[collected] = value;
            pending.parameter_count += 1;
            return Ok(());
        }

        if self.available_entries() < expected {
            return Err(DsGeometryFifoError::FifoFull);
        }

        let mut completed_parameters = [0_u32; 32];
        completed_parameters[..collected]
            .copy_from_slice(&self.indirect_commands[index].parameters[..collected]);
        completed_parameters[collected] = value;

        for parameter in completed_parameters[..expected].iter().copied() {
            self.enqueue_entry(DsGeometryFifoEntry { opcode, parameter })?;
        }
        self.indirect_commands[index] = PendingIndirectCommand::EMPTY;
        Ok(())
    }

    /// Retira uma entrada do PIPE e repõe até duas da FIFO quando abaixo de três.
    pub fn take_pipe_entry(&mut self) -> Option<DsGeometryFifoEntry> {
        if self.pipe_len == 0 {
            return None;
        }
        let entry = self.pipe[0];
        for index in 1..self.pipe_len {
            self.pipe[index - 1] = self.pipe[index];
        }
        self.pipe_len -= 1;
        if self.pipe_len < 3 {
            let transfer_count = 2
                .min(self.fifo_len)
                .min(GX_COMMAND_PIPE_CAPACITY - self.pipe_len);
            for _ in 0..transfer_count {
                self.pipe[self.pipe_len] = self.fifo[self.fifo_read];
                self.pipe_len += 1;
                self.fifo_read = (self.fifo_read + 1) % GX_COMMAND_FIFO_CAPACITY;
                self.fifo_len -= 1;
            }
        }
        Some(entry)
    }

    /// Número de entradas da FIFO, sem contar o PIPE.
    #[must_use]
    pub const fn fifo_entry_count(&self) -> usize {
        self.fifo_len
    }

    /// Número de entradas do PIPE.
    #[must_use]
    pub const fn pipe_entry_count(&self) -> usize {
        self.pipe_len
    }

    /// Número total de entradas pendentes.
    #[must_use]
    pub const fn pending_entry_count(&self) -> usize {
        self.fifo_len + self.pipe_len
    }

    /// Snapshot do registrador GXSTAT.
    #[must_use]
    pub const fn gx_status(&self) -> u32 {
        let mut status = 0_u32;
        if self.box_test_result {
            status |= 1 << 1;
        }
        status |= (self.position_stack_pointer as u32 & 0x1F) << 8;
        status |= (self.projection_stack_pointer as u32 & 0x01) << 13;
        if self.matrix_stack_busy {
            status |= 1 << 14;
        }
        if self.matrix_stack_error {
            status |= 1 << 15;
        }
        status |= (self.fifo_len as u32 & 0x1FF) << 16;
        if self.fifo_len < GX_COMMAND_FIFO_CAPACITY / 2 {
            status |= 1 << 25;
        }
        if self.fifo_len == 0 {
            status |= 1 << 26;
        }
        if self.engine_busy || self.pipe_len != 0 || self.fifo_len != 0 {
            status |= 1 << 27;
        }
        status |= (self.fifo_irq_mode as u32 & 0x03) << 30;
        status
    }

    /// Publica os resultados mais recentes de BOX/POS/VEC_TEST.
    pub fn set_geometry_test_results(
        &mut self,
        position: [u32; 4],
        vector: [u16; 3],
        box_intersects: bool,
    ) {
        self.position_test_result = position;
        self.vector_test_result = vector;
        self.box_test_result = box_intersects;
    }

    /// Retorna os quatro words do resultado POS_TEST.
    #[must_use]
    pub const fn position_test_result(&self) -> [u32; 4] {
        self.position_test_result
    }

    /// Retorna as três halfwords do resultado VEC_TEST.
    #[must_use]
    pub const fn vector_test_result(&self) -> [u16; 3] {
        self.vector_test_result
    }

    /// Atualiza os campos de pilha recebidos do executor matricial host.
    pub fn set_matrix_status(
        &mut self,
        position_stack_pointer: u8,
        projection_stack_pointer: u8,
        stack_busy: bool,
        stack_error: bool,
    ) {
        self.position_stack_pointer = position_stack_pointer & 0x3F;
        self.projection_stack_pointer = projection_stack_pointer & 0x01;
        self.matrix_stack_busy = stack_busy;
        self.matrix_stack_error = stack_error;
    }

    /// Define se o interpretador host está executando uma entrada do PIPE.
    pub fn set_engine_busy(&mut self, busy: bool) {
        self.engine_busy = busy;
    }

    /// Indica se a condição de IRQ configurada pela CPU está verdadeira.
    #[must_use]
    pub const fn fifo_irq_asserted(&self) -> bool {
        match self.fifo_irq_mode {
            1 => self.fifo_len < GX_COMMAND_FIFO_CAPACITY / 2,
            2 => self.fifo_len == 0,
            _ => false,
        }
    }

    /// Consome o pedido de reset de projeção/textura gerado pelo acknowledge W1C.
    #[must_use]
    pub fn take_matrix_stack_reset_request(&mut self) -> bool {
        let requested = self.matrix_stack_reset_requested;
        self.matrix_stack_reset_requested = false;
        requested
    }

    /// Atualiza os campos graváveis do GXSTAT: IRQ FIFO e acknowledge bit 15.
    pub fn write_gx_status(&mut self, value: u32) {
        self.fifo_irq_mode = ((value >> 30) & 0x03) as u8;
        if value & (1 << 15) != 0 {
            self.matrix_stack_error = false;
            self.projection_stack_pointer = 0;
            self.matrix_stack_reset_requested = true;
        }
    }

    /// Snapshot dos registradores de controle 3D graváveis.
    #[must_use]
    pub const fn hardware_registers_snapshot(
        &self,
    ) -> &[u8; GX_3D_CONTROL_REGISTERS_BYTES] {
        &self.hardware_registers
    }

    /// Indica se um acesso toca registradores de renderização ou resultados 3D.
    #[must_use]
    pub fn overlaps_hardware_mmio(&self, address: u32, length: usize) -> bool {
        overlaps_mmio_range(
            address,
            length,
            GX_3D_CONTROL_REGISTERS_BASE,
            GX_3D_CONTROL_REGISTERS_BYTES,
        ) || overlaps_mmio_range(address, length, GX_RAM_COUNT_ADDRESS, 4)
            || overlaps_mmio_range(
                address,
                length,
                GX_CLIP_MATRIX_RESULT_ADDRESS,
                16 * 4,
            )
            || overlaps_mmio_range(
                address,
                length,
                GX_VECTOR_MATRIX_RESULT_ADDRESS,
                9 * 4,
            )
    }

    /// Lê registradores de controle, RAM_COUNT ou resultados matriciais.
    pub fn read_hardware_mmio(&self, address: u32, output: &mut [u8]) -> bool {
        if let Some(offset) = mmio_range_offset(
            address,
            output.len(),
            GX_3D_CONTROL_REGISTERS_BASE,
            GX_3D_CONTROL_REGISTERS_BYTES,
        ) {
            output.copy_from_slice(&self.hardware_registers[offset..offset + output.len()]);
            return true;
        }
        if let Some(offset) = mmio_range_offset(address, output.len(), GX_RAM_COUNT_ADDRESS, 4) {
            copy_u32_words(&[self.ram_count], offset, output);
            return true;
        }
        if let Some(offset) = mmio_range_offset(
            address,
            output.len(),
            GX_CLIP_MATRIX_RESULT_ADDRESS,
            16 * 4,
        ) {
            copy_u32_words(&self.clip_matrix_result, offset, output);
            return true;
        }
        if let Some(offset) = mmio_range_offset(
            address,
            output.len(),
            GX_VECTOR_MATRIX_RESULT_ADDRESS,
            9 * 4,
        ) {
            copy_u32_words(&self.vector_matrix_result, offset, output);
            return true;
        }
        false
    }

    /// Escreve registradores de controle; resultados de hardware são somente leitura.
    pub fn write_hardware_mmio(&mut self, address: u32, input: &[u8]) -> bool {
        let Some(offset) = mmio_range_offset(
            address,
            input.len(),
            GX_3D_CONTROL_REGISTERS_BASE,
            GX_3D_CONTROL_REGISTERS_BYTES,
        ) else {
            return false;
        };
        self.hardware_registers[offset..offset + input.len()].copy_from_slice(input);
        true
    }

    /// Publica RAM_COUNT e as matrizes de resultado produzidas pelo executor 3D.
    pub fn set_hardware_results(
        &mut self,
        ram_count: u32,
        clip_matrix: [u32; 16],
        vector_matrix: [u32; 9],
    ) {
        self.ram_count = ram_count;
        self.clip_matrix_result = clip_matrix;
        self.vector_matrix_result = vector_matrix;
    }

    fn available_entries(&self) -> usize {
        GX_COMMAND_FIFO_CAPACITY + GX_COMMAND_PIPE_CAPACITY - self.fifo_len - self.pipe_len
    }

    fn enqueue_entry(&mut self, entry: DsGeometryFifoEntry) -> Result<(), DsGeometryFifoError> {
        if self.available_entries() == 0 {
            return Err(DsGeometryFifoError::FifoFull);
        }
        if self.fifo_len == 0 && self.pipe_len < GX_COMMAND_PIPE_CAPACITY {
            self.pipe[self.pipe_len] = entry;
            self.pipe_len += 1;
        } else {
            if self.fifo_len == GX_COMMAND_FIFO_CAPACITY {
                return Err(DsGeometryFifoError::FifoFull);
            }
            self.fifo[self.fifo_write] = entry;
            self.fifo_write = (self.fifo_write + 1) % GX_COMMAND_FIFO_CAPACITY;
            self.fifo_len += 1;
        }
        Ok(())
    }

    fn pending_zero_parameter_entries(&self, start: usize) -> usize {
        let mut count = 0;
        for command in &self.direct_commands[start..self.direct_count] {
            if command.parameter_count != 0 {
                break;
            }
            if command.valid {
                count += 1;
            }
        }
        count
    }

    fn advance_direct_commands(&mut self) -> Result<(), DsGeometryFifoError> {
        while self.direct_index < self.direct_count {
            let command = self.direct_commands[self.direct_index];
            if command.parameter_count != 0 {
                self.direct_parameters_remaining = command.parameter_count;
                return Ok(());
            }
            if command.valid {
                self.enqueue_entry(DsGeometryFifoEntry {
                    opcode: command.opcode,
                    parameter: 0,
                })?;
            }
            self.direct_index += 1;
        }
        if self.direct_index == self.direct_count {
            if self.direct_dummy_after_word {
                self.direct_needs_dummy = true;
            }
            self.direct_commands = [PendingDirectCommand::default(); 4];
            self.direct_count = 0;
            self.direct_index = 0;
            self.direct_parameters_remaining = 0;
            self.direct_dummy_after_word = false;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DsGeometryFifo, DsGeometryFifoEntry, DsGeometryFifoError, gx_opcode_parameter_count,
    };

    #[test]
    fn hardware_registers_and_matrix_results_are_backed_by_the_gx_device() {
        let mut fifo = DsGeometryFifo::new();
        let controls = [0x12, 0x34, 0x56, 0x78];
        assert!(fifo.write_hardware_mmio(GX_3D_CONTROL_REGISTERS_BASE + 0x20, &controls));
        assert_eq!(&fifo.hardware_registers_snapshot()[0x20..0x24], &controls);

        let mut output = [0_u8; 4];
        assert!(fifo.read_hardware_mmio(
            GX_3D_CONTROL_REGISTERS_BASE + 0x20,
            &mut output
        ));
        assert_eq!(output, controls);

        let clip = std::array::from_fn(|index| 0x1000_0000_u32 + index as u32);
        let vector = std::array::from_fn(|index| 0x2000_0000_u32 + index as u32);
        fifo.set_hardware_results(0x1234_5678, clip, vector);
        let mut ram_count = [0_u8; 4];
        assert!(fifo.read_hardware_mmio(GX_RAM_COUNT_ADDRESS, &mut ram_count));
        assert_eq!(u32::from_le_bytes(ram_count), 0x1234_5678);
        let mut matrix_word = [0_u8; 4];
        assert!(fifo.read_hardware_mmio(
            GX_CLIP_MATRIX_RESULT_ADDRESS + 12,
            &mut matrix_word
        ));
        assert_eq!(u32::from_le_bytes(matrix_word), clip[3]);
    }

    #[test]
    fn direct_packed_word_expands_commands_and_parameters_in_order() {
        let mut fifo = DsGeometryFifo::new();
        fifo.write_direct_word(0x2323_2340).unwrap();
        for parameter in 1..=7 {
            fifo.write_direct_word(parameter).unwrap();
        }
        assert_eq!(fifo.pending_entry_count(), 7);
        assert_eq!(fifo.pipe_entry_count(), 4);
        assert_eq!(fifo.fifo_entry_count(), 3);
        let entries: Vec<_> = (0..7).map(|_| fifo.take_pipe_entry().unwrap()).collect();
        assert_eq!(
            entries,
            [
                DsGeometryFifoEntry {
                    opcode: 0x40,
                    parameter: 1
                },
                DsGeometryFifoEntry {
                    opcode: 0x23,
                    parameter: 2
                },
                DsGeometryFifoEntry {
                    opcode: 0x23,
                    parameter: 3
                },
                DsGeometryFifoEntry {
                    opcode: 0x23,
                    parameter: 4
                },
                DsGeometryFifoEntry {
                    opcode: 0x23,
                    parameter: 5
                },
                DsGeometryFifoEntry {
                    opcode: 0x23,
                    parameter: 6
                },
                DsGeometryFifoEntry {
                    opcode: 0x23,
                    parameter: 7
                },
            ]
        );
        assert_eq!(fifo.gx_status() & (1 << 27), 0);
    }

    #[test]
    fn direct_zero_parameter_command_requires_zero_dummy() {
        let mut fifo = DsGeometryFifo::new();
        fifo.write_direct_word(0x15).unwrap();
        assert_eq!(fifo.pending_entry_count(), 1);
        assert_eq!(
            fifo.write_direct_word(0x15),
            Err(DsGeometryFifoError::MissingZeroDummyWord)
        );
        fifo.write_direct_word(0).unwrap();
        fifo.write_direct_word(0x15).unwrap();
        assert_eq!(fifo.pending_entry_count(), 2);
    }

    #[test]
    fn indirect_command_is_enqueued_only_after_all_parameters_arrive() {
        let mut fifo = DsGeometryFifo::new();
        for parameter in 0..15 {
            fifo.write_command_port(0x16, parameter).unwrap();
        }
        assert_eq!(fifo.pending_entry_count(), 0);
        assert_eq!(fifo.fifo_entry_count(), 0);
        assert_eq!(fifo.pipe_entry_count(), 0);

        fifo.write_command_port(0x16, 15).unwrap();
        assert_eq!(fifo.pending_entry_count(), 16);
        assert_eq!(fifo.pipe_entry_count(), 4);
        assert_eq!(fifo.fifo_entry_count(), 12);

        let entries: Vec<_> = (0..16).map(|_| fifo.take_pipe_entry().unwrap()).collect();
        for (parameter, entry) in entries.iter().enumerate() {
            assert_eq!(entry.opcode, 0x16);
            assert_eq!(entry.parameter, parameter as u32);
        }
        assert_eq!(gx_opcode_parameter_count(0x16), Some(16));
    }

    #[test]
    fn indirect_command_ports_keep_partial_parameters_separate_when_interleaved() {
        let mut fifo = DsGeometryFifo::new();
        fifo.write_command_port(0x16, 0xA0).unwrap();
        assert_eq!(fifo.pending_entry_count(), 0);

        fifo.write_command_port(0x10, 2).unwrap();
        assert_eq!(fifo.pending_entry_count(), 1);

        for parameter in 1..16 {
            fifo.write_command_port(0x16, 0xA0 + parameter).unwrap();
        }
        assert_eq!(fifo.pending_entry_count(), 17);

        let matrix_mode = fifo.take_pipe_entry().unwrap();
        assert_eq!(matrix_mode.opcode, 0x10);
        assert_eq!(matrix_mode.parameter, 2);

        for expected in 0..16 {
            let entry = fifo.take_pipe_entry().unwrap();
            assert_eq!(entry.opcode, 0x16);
            assert_eq!(entry.parameter, 0xA0 + expected);
        }
    }

    #[test]
    fn indirect_port_range_includes_box_position_and_vector_tests() {
        let mut fifo = DsGeometryFifo::new();
        fifo.write_command_port(0x70, 0x10).unwrap();
        fifo.write_command_port(0x70, 0x20).unwrap();
        assert_eq!(fifo.pending_entry_count(), 0);
        fifo.write_command_port(0x70, 0x30).unwrap();

        assert_eq!(fifo.pending_entry_count(), 3);
        for expected in [0x10, 0x20, 0x30] {
            let entry = fifo.take_pipe_entry().unwrap();
            assert_eq!(entry.opcode, 0x70);
            assert_eq!(entry.parameter, expected);
        }

        for (opcode, parameters) in [(0x71, &[0xA0, 0xB0][..]), (0x72, &[0xC0][..])] {
            for parameter in parameters {
                fifo.write_command_port(opcode, *parameter).unwrap();
            }
        }
        assert_eq!(fifo.pending_entry_count(), 3);
        assert_eq!(fifo.take_pipe_entry().unwrap().opcode, 0x71);
        assert_eq!(fifo.take_pipe_entry().unwrap().opcode, 0x71);
        assert_eq!(fifo.take_pipe_entry().unwrap().opcode, 0x72);
    }

    #[test]
    fn fifo_status_distinguishes_fifo_empty_from_busy_pipe() {
        let mut fifo = DsGeometryFifo::new();
        for _ in 0..5 {
            fifo.write_command_port(0x11, 0).unwrap();
        }
        let status = fifo.gx_status();
        assert_eq!((status >> 16) & 0x1FF, 1);
        assert_eq!(status & (1 << 26), 0);
        assert_ne!(status & (1 << 27), 0);
        fifo.take_pipe_entry().unwrap();
        fifo.take_pipe_entry().unwrap();
        let status = fifo.gx_status();
        assert_eq!((status >> 16) & 0x1FF, 0);
        assert_ne!(status & (1 << 26), 0);
        assert_ne!(status & (1 << 27), 0);
        while fifo.take_pipe_entry().is_some() {}
        assert_eq!(fifo.gx_status() & (1 << 27), 0);
    }

    #[test]
    fn fifo_limit_is_256_entries_plus_four_pipe_entries() {
        let mut fifo = DsGeometryFifo::new();
        for _ in 0..260 {
            fifo.write_command_port(0x11, 0xABCD).unwrap();
        }
        assert_eq!(fifo.pipe_entry_count(), 4);
        assert_eq!(fifo.fifo_entry_count(), 256);
        assert_eq!((fifo.gx_status() >> 16) & 0x1FF, 256);
        assert_ne!(fifo.gx_status() & (1 << 24), 0);
        assert_eq!(
            fifo.write_command_port(0x11, 0),
            Err(DsGeometryFifoError::FifoFull)
        );
    }

    #[test]
    fn gxstat_write_acknowledges_stack_error_and_requests_reset() {
        let mut fifo = DsGeometryFifo::new();
        fifo.set_matrix_status(0x23, 1, true, true);
        fifo.write_gx_status((2 << 30) | (1 << 15));
        let status = fifo.gx_status();
        assert_eq!((status >> 30) & 3, 2);
        assert_eq!((status >> 8) & 0x1F, 3);
        assert_eq!((status >> 13) & 1, 0);
        assert_eq!(status & (1 << 14), 1 << 14);
        assert_eq!(status & (1 << 15), 0);
        assert!(fifo.take_matrix_stack_reset_request());
        assert!(!fifo.take_matrix_stack_reset_request());
        assert!(fifo.fifo_irq_asserted());
    }

    #[test]
    fn malformed_direct_word_with_internal_empty_slot_is_rejected() {
        let mut fifo = DsGeometryFifo::new();
        assert_eq!(
            fifo.write_direct_word(0x0015_0010),
            Err(DsGeometryFifoError::NonTrailingEmptySlot { slot: 2 })
        );
        assert_eq!(fifo.pending_entry_count(), 0);
    }
}

fn overlaps_mmio_range(address: u32, length: usize, base: u32, size: usize) -> bool {
    let start = u64::from(address);
    let end = start.saturating_add(length as u64);
    let range_start = u64::from(base);
    let range_end = range_start + size as u64;
    start < range_end && range_start < end
}

fn mmio_range_offset(address: u32, length: usize, base: u32, size: usize) -> Option<usize> {
    let offset = address.checked_sub(base)? as usize;
    let end = offset.checked_add(length)?;
    (end <= size).then_some(offset)
}

fn copy_u32_words(words: &[u32], byte_offset: usize, output: &mut [u8]) {
    for (index, byte) in output.iter_mut().enumerate() {
        let absolute = byte_offset + index;
        *byte = (words[absolute / 4] >> ((absolute % 4) * 8)) as u8;
    }
}
