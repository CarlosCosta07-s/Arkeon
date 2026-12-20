//! Registradores de mapeamento VRAMCNT/WRAMCNT do Nintendo DS.
//!
//! O dispositivo guarda os bytes MMIO do intervalo 0x04000240..0x0400024A.
//! A-G ocupam 0x240..0x246, WRAMCNT ocupa 0x247 e H/I ocupam 0x248..0x249.
//! O estado é independente do renderer: motores gráficos podem obter os nove
//! VRAMCNT por bank_controls() e reconstruir seus próprios mapas.

/// Endereço guest do primeiro registrador VRAMCNT (banco A).
pub const VRAMCNT_REGISTER_BASE: u32 = 0x0400_0240;
/// Comprimento do bloco VRAMCNT_A–G, WRAMCNT, VRAMCNT_H–I.
pub const VRAM_CONTROL_REGISTER_BYTES: usize = 10;

/// Identidade de um banco VRAM físico.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum DsVramBank {
    /// Banco A, 128 KiB.
    A = 0,
    /// Banco B, 128 KiB.
    B = 1,
    /// Banco C, 128 KiB.
    C = 2,
    /// Banco D, 128 KiB.
    D = 3,
    /// Banco E, 64 KiB.
    E = 4,
    /// Banco F, 16 KiB.
    F = 5,
    /// Banco G, 16 KiB.
    G = 6,
    /// Banco H, 32 KiB.
    H = 7,
    /// Banco I, 16 KiB.
    I = 8,
}

impl DsVramBank {
    /// Bancos na ordem física/VRAMCNT.
    pub const ALL: [Self; 9] = [
        Self::A,
        Self::B,
        Self::C,
        Self::D,
        Self::E,
        Self::F,
        Self::G,
        Self::H,
        Self::I,
    ];

    const fn register_index(self) -> usize {
        match self {
            Self::A => 0,
            Self::B => 1,
            Self::C => 2,
            Self::D => 3,
            Self::E => 4,
            Self::F => 5,
            Self::G => 6,
            Self::H => 8,
            Self::I => 9,
        }
    }
}

/// Estado dos registradores de controle de VRAM/WRAM.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VramControlRegisters {
    bytes: [u8; VRAM_CONTROL_REGISTER_BYTES],
}

impl VramControlRegisters {
    /// Cria os registradores zerados (todos os bancos desabilitados).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            bytes: [0; VRAM_CONTROL_REGISTER_BYTES],
        }
    }

    /// Retorna o valor VRAMCNT bruto de um banco.
    #[must_use]
    pub const fn bank_control(self, bank: DsVramBank) -> u8 {
        self.bytes[bank.register_index()]
    }

    /// Retorna os nove VRAMCNT na ordem A, B, C, D, E, F, G, H, I.
    #[must_use]
    pub const fn bank_controls(self) -> [u8; 9] {
        [
            self.bytes[0],
            self.bytes[1],
            self.bytes[2],
            self.bytes[3],
            self.bytes[4],
            self.bytes[5],
            self.bytes[6],
            self.bytes[8],
            self.bytes[9],
        ]
    }

    /// Retorna o WRAMCNT independente dos bancos VRAM.
    #[must_use]
    pub const fn wram_control(self) -> u8 {
        self.bytes[7]
    }

    /// Lê um intervalo contido no bloco MMIO.
    ///
    /// A largura pode ser de um ou mais bytes; o chamador valida que o
    /// intervalo pertence integralmente ao bloco de registradores.
    pub fn read_bytes(&self, offset: usize, output: &mut [u8]) -> bool {
        let Some(end) = offset.checked_add(output.len()) else {
            return false;
        };
        let Some(source) = self.bytes.get(offset..end) else {
            return false;
        };
        output.copy_from_slice(source);
        true
    }

    /// Escreve um intervalo contido no bloco MMIO.
    pub fn write_bytes(&mut self, offset: usize, input: &[u8]) -> bool {
        let Some(end) = offset.checked_add(input.len()) else {
            return false;
        };
        let Some(destination) = self.bytes.get_mut(offset..end) else {
            return false;
        };
        destination.copy_from_slice(input);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{DsVramBank, VramControlRegisters};

    #[test]
    fn maps_vramcnt_registers_around_wramcnt_gap() {
        let mut registers = VramControlRegisters::new();
        assert!(registers.write_bytes(0, &[1, 2, 3, 4, 5, 6, 7, 0xA5, 8, 9]));
        assert_eq!(registers.bank_control(DsVramBank::A), 1);
        assert_eq!(registers.bank_control(DsVramBank::G), 7);
        assert_eq!(registers.wram_control(), 0xA5);
        assert_eq!(registers.bank_control(DsVramBank::H), 8);
        assert_eq!(registers.bank_control(DsVramBank::I), 9);
        assert_eq!(registers.bank_controls(), [1, 2, 3, 4, 5, 6, 7, 8, 9]);
    }

    #[test]
    fn rejects_ranges_outside_the_register_block() {
        let mut registers = VramControlRegisters::new();
        assert!(!registers.write_bytes(9, &[1, 2]));
        let mut bytes = [0; 2];
        assert!(!registers.read_bytes(10, &mut bytes));
    }

    #[test]
    fn default_register_file_is_disabled() {
        let registers = VramControlRegisters::default();
        assert_eq!(registers.bank_controls(), [0; 9]);
        assert_eq!(registers.wram_control(), 0);
    }
}
