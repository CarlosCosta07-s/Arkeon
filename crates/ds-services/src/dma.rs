//! Backing de estado para os registradores DMA do Nintendo DS.
//!
//! A janela mantém os bytes de registradores por endpoint. Ela permite que
//! serviços como MI_StopDma leiam e atualizem o controle DMA pela mesma MMIO
//! guest usada pelo código C. O mecanismo de transferência DMA ainda não é
//! implementado por este módulo.

/// Endereço inicial dos registradores DMA0–DMA3.
pub const DMA_REGISTER_BASE: u32 = 0x0400_00B0;
/// Quatro canais com três palavras de 32 bits cada.
pub const DMA_REGISTER_BYTES: usize = 4 * 3 * 4;
/// Endereço do halfword superior de DMA0CNT, usado por MI_StopDma(0).
pub const DMA0_CONTROL_HIGH_ADDRESS: u32 = DMA_REGISTER_BASE + 10;
/// Bits de timing, repeat e enable que MI_StopDma limpa no halfword superior.
///
/// Derivado dos campos ARM9 MODE (0x38000000), CM (0x02000000) e E
/// (0x80000000) do NitroSDK.
pub const DMA_STOP_CLEAR_MASK_HIGH: u16 = 0xBA00;

/// Estado dos registradores DMA de um endpoint guest.
///
/// A estrutura é deliberadamente um backing de registradores: escrever o bit
/// Enable não executa uma transferência. Isso só será permitido quando o
/// mecanismo DMA e sua arbitragem de barramento estiverem implementados.
#[derive(Debug, Clone)]
pub struct DsDmaRegisterFile {
    bytes: [u8; DMA_REGISTER_BYTES],
}

impl Default for DsDmaRegisterFile {
    fn default() -> Self {
        Self::new()
    }
}

impl DsDmaRegisterFile {
    /// Cria os registradores zerados.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            bytes: [0; DMA_REGISTER_BYTES],
        }
    }

    /// Lê um intervalo completamente contido na janela DMA.
    pub fn read_guest(&self, address: u32, output: &mut [u8]) -> bool {
        let Some(offset) = address.checked_sub(DMA_REGISTER_BASE).map(|v| v as usize) else {
            return false;
        };
        let Some(end) = offset.checked_add(output.len()) else {
            return false;
        };
        if output.is_empty() || end > self.bytes.len() {
            return false;
        }
        output.copy_from_slice(&self.bytes[offset..end]);
        true
    }

    /// Escreve um intervalo completamente contido na janela DMA.
    pub fn write_guest(&mut self, address: u32, input: &[u8]) -> bool {
        let Some(offset) = address.checked_sub(DMA_REGISTER_BASE).map(|v| v as usize) else {
            return false;
        };
        let Some(end) = offset.checked_add(input.len()) else {
            return false;
        };
        if input.is_empty() || end > self.bytes.len() {
            return false;
        }
        self.bytes[offset..end].copy_from_slice(input);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{DMA_REGISTER_BASE, DsDmaRegisterFile};

    #[test]
    fn stores_and_reads_dma_register_bytes_little_endian() {
        let mut registers = DsDmaRegisterFile::new();
        assert!(registers.write_guest(DMA_REGISTER_BASE + 8, &0xFFFF_1234_u32.to_le_bytes()));
        let mut bytes = [0; 4];
        assert!(registers.read_guest(DMA_REGISTER_BASE + 8, &mut bytes));
        assert_eq!(u32::from_le_bytes(bytes), 0xFFFF_1234);
    }

    #[test]
    fn rejects_ranges_outside_the_dma_window() {
        let mut registers = DsDmaRegisterFile::new();
        let mut byte = [0];
        assert!(!registers.read_guest(DMA_REGISTER_BASE - 1, &mut byte));
        assert!(!registers.write_guest(DMA_REGISTER_BASE + 48, &[1]));
        assert!(!registers.write_guest(DMA_REGISTER_BASE + 47, &[1, 2]));
        assert!(!registers.read_guest(DMA_REGISTER_BASE, &mut []));
    }
}
