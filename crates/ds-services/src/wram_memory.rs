//! WRAM compartilhada de 32 KiB e mapeamento por WRAMCNT do Nintendo DS.
//!
//! O backing físico é único para ARM9/ARM7. O registrador WRAMCNT seleciona
//! qual metade lógica (ou toda a região) cada processador enxerga no intervalo
//! 0x037F8000..0x03800000, conforme o mapa Nitro ARM9/ARM7.

use std::ptr::NonNull;

use crate::aligned_storage::AlignedStorage;
use crate::mi_exmemcnt::MiProcessor;

/// Endereço base guest da janela Shared WRAM no mapa Nitro.
pub const SHARED_WRAM_GUEST_BASE: u32 = 0x037F_8000;
/// Tamanho físico da WRAM compartilhada: 32 KiB.
pub const SHARED_WRAM_PHYSICAL_BYTES: usize = 0x8000;
/// Tamanho da janela guest em cada processador.
pub const SHARED_WRAM_WINDOW_BYTES: usize = 0x8000;

/// WRAMCNT: toda a WRAM compartilhada atribuída ao ARM9.
pub const WRAMCNT_ARM9_ALL: u8 = 0;
/// WRAMCNT: metade superior para ARM9 e metade inferior para ARM7.
pub const WRAMCNT_SPLIT_ARM9_UPPER: u8 = 1;
/// WRAMCNT: metade inferior para ARM9 e metade superior para ARM7.
pub const WRAMCNT_SPLIT_ARM9_LOWER: u8 = 2;
/// WRAMCNT: toda a WRAM compartilhada atribuída ao ARM7.
pub const WRAMCNT_ARM7_ALL: u8 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ProcessorWramMap {
    physical_base: usize,
    address_mask: usize,
}

/// Armazenamento físico compartilhado com janelas MMIO dependentes de WRAMCNT.
#[derive(Debug, Clone)]
pub struct DsSharedWram {
    physical: AlignedStorage,
}

impl Default for DsSharedWram {
    fn default() -> Self {
        Self::new()
    }
}

impl DsSharedWram {
    /// Cria a WRAM compartilhada zerada, alinhada e com endereço host estável.
    #[must_use]
    pub fn new() -> Self {
        Self {
            physical: AlignedStorage::try_new(SHARED_WRAM_PHYSICAL_BYTES, 64)
                .expect("alocar backing físico Shared WRAM alinhado"),
        }
    }

    fn processor_map(control: u8, processor: MiProcessor) -> Option<ProcessorWramMap> {
        match (control & 0x03, processor) {
            (WRAMCNT_ARM9_ALL, MiProcessor::Arm9) => Some(ProcessorWramMap {
                physical_base: 0,
                address_mask: 0x7FFF,
            }),
            (WRAMCNT_ARM9_ALL, MiProcessor::Arm7) => None,
            (WRAMCNT_SPLIT_ARM9_UPPER, MiProcessor::Arm9) => Some(ProcessorWramMap {
                physical_base: 0x4000,
                address_mask: 0x3FFF,
            }),
            (WRAMCNT_SPLIT_ARM9_UPPER, MiProcessor::Arm7) => Some(ProcessorWramMap {
                physical_base: 0,
                address_mask: 0x3FFF,
            }),
            (WRAMCNT_SPLIT_ARM9_LOWER, MiProcessor::Arm9) => Some(ProcessorWramMap {
                physical_base: 0,
                address_mask: 0x3FFF,
            }),
            (WRAMCNT_SPLIT_ARM9_LOWER, MiProcessor::Arm7) => Some(ProcessorWramMap {
                physical_base: 0x4000,
                address_mask: 0x3FFF,
            }),
            (WRAMCNT_ARM7_ALL, MiProcessor::Arm9) => None,
            (WRAMCNT_ARM7_ALL, MiProcessor::Arm7) => Some(ProcessorWramMap {
                physical_base: 0,
                address_mask: 0x7FFF,
            }),
            _ => unreachable!("WRAMCNT é limitado a dois bits"),
        }
    }

    fn guest_offset(address: u32, length: usize) -> Option<usize> {
        let offset = address.checked_sub(SHARED_WRAM_GUEST_BASE)? as usize;
        let end = offset.checked_add(length)?;
        (end <= SHARED_WRAM_WINDOW_BYTES).then_some(offset)
    }

    /// Lê a janela guest do processador selecionado.
    ///
    /// Uma metade física de 16 KiB aparece espelhada duas vezes na janela de
    /// 32 KiB. Se o processador não possui a WRAM no modo atual, a leitura
    /// retorna zero, como uma região sem backing mapeado no barramento host.
    pub fn read_guest(
        &self,
        control: u8,
        processor: MiProcessor,
        address: u32,
        output: &mut [u8],
    ) -> bool {
        let Some(offset) = Self::guest_offset(address, output.len()) else {
            return false;
        };
        let Some(map) = Self::processor_map(control, processor) else {
            output.fill(0);
            return true;
        };

        let physical = self.physical.as_slice();
        for (index, byte) in output.iter_mut().enumerate() {
            let physical_offset = map.physical_base + ((offset + index) & map.address_mask);
            *byte = physical[physical_offset];
        }
        true
    }

    /// Escreve na janela guest do processador selecionado.
    ///
    /// Se a WRAM não estiver atribuída ao processador, a escrita é descartada.
    pub fn write_guest(
        &mut self,
        control: u8,
        processor: MiProcessor,
        address: u32,
        input: &[u8],
    ) -> bool {
        let Some(offset) = Self::guest_offset(address, input.len()) else {
            return false;
        };
        let Some(map) = Self::processor_map(control, processor) else {
            return true;
        };

        let physical = self.physical.as_mut_slice();
        for (index, byte) in input.iter().enumerate() {
            let physical_offset = map.physical_base + ((offset + index) & map.address_mask);
            physical[physical_offset] = *byte;
        }
        true
    }

    /// Resolve um trecho contíguo da janela guest para um ponteiro host alinhado.
    ///
    /// Intervalos que atravessam o espelho de 16 KiB são rejeitados, pois não
    /// formam uma faixa contígua no armazenamento físico. O ponteiro só é
    /// válido enquanto o backing desta sessão permanecer vivo e exclusivo.
    pub fn resolve_guest_host_pointer(
        &mut self,
        control: u8,
        processor: MiProcessor,
        address: u32,
        access_size: usize,
        required_alignment: usize,
    ) -> Option<NonNull<u8>> {
        if access_size == 0 || !required_alignment.is_power_of_two() {
            return None;
        }
        let offset = Self::guest_offset(address, access_size)?;
        let map = Self::processor_map(control, processor)?;
        let physical_offset = offset & map.address_mask;
        let mapped_capacity = map.address_mask + 1;
        if physical_offset.checked_add(access_size)? > mapped_capacity {
            return None;
        }

        let pointer = self
            .physical
            .as_mut_ptr()
            .wrapping_add(map.physical_base + physical_offset);
        if !(address as usize).is_multiple_of(required_alignment)
            || !(pointer as usize).is_multiple_of(required_alignment)
        {
            return None;
        }
        NonNull::new(pointer)
    }

    /// Snapshot dos 32 KiB físicos, independente da atribuição corrente.
    #[must_use]
    pub fn physical_bytes(&self) -> &[u8] {
        self.physical.as_slice()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DsSharedWram, SHARED_WRAM_GUEST_BASE, SHARED_WRAM_PHYSICAL_BYTES,
        WRAMCNT_ARM7_ALL, WRAMCNT_ARM9_ALL, WRAMCNT_SPLIT_ARM9_LOWER,
        WRAMCNT_SPLIT_ARM9_UPPER,
    };
    use crate::mi_exmemcnt::MiProcessor;

    #[test]
    fn arm9_all_maps_the_full_shared_wram_and_hides_it_from_arm7() {
        let mut memory = DsSharedWram::new();
        let address = SHARED_WRAM_GUEST_BASE + 0x1234;

        assert!(memory.write_guest(WRAMCNT_ARM9_ALL, MiProcessor::Arm9, address, &[0x5A]));
        let mut arm9 = [0];
        let mut arm7 = [0xFF];
        assert!(memory.read_guest(WRAMCNT_ARM9_ALL, MiProcessor::Arm9, address, &mut arm9));
        assert!(memory.read_guest(WRAMCNT_ARM9_ALL, MiProcessor::Arm7, address, &mut arm7));
        assert_eq!(arm9, [0x5A]);
        assert_eq!(arm7, [0]);
    }

    #[test]
    fn split_mode_one_and_two_assign_opposite_physical_halves() {
        let mut memory = DsSharedWram::new();
        let base = SHARED_WRAM_GUEST_BASE;
        assert!(memory.write_guest(
            WRAMCNT_SPLIT_ARM9_UPPER,
            MiProcessor::Arm9,
            base,
            &[0xA1],
        ));
        assert!(memory.write_guest(
            WRAMCNT_SPLIT_ARM9_UPPER,
            MiProcessor::Arm7,
            base,
            &[0xB2],
        ));

        let mut arm9 = [0];
        let mut arm7 = [0];
        assert!(memory.read_guest(
            WRAMCNT_SPLIT_ARM9_LOWER,
            MiProcessor::Arm9,
            base,
            &mut arm9,
        ));
        assert!(memory.read_guest(
            WRAMCNT_SPLIT_ARM9_LOWER,
            MiProcessor::Arm7,
            base,
            &mut arm7,
        ));
        assert_eq!(arm9, [0xB2]);
        assert_eq!(arm7, [0xA1]);
    }

    #[test]
    fn arm7_all_exposes_all_32k_and_arm9_reads_zero() {
        let mut memory = DsSharedWram::new();
        let base = SHARED_WRAM_GUEST_BASE;
        assert!(memory.write_guest(
            WRAMCNT_SPLIT_ARM9_UPPER,
            MiProcessor::Arm9,
            base + 0x3210,
            &[0xC3],
        ));
        assert!(memory.write_guest(
            WRAMCNT_SPLIT_ARM9_UPPER,
            MiProcessor::Arm7,
            base + 0x12,
            &[0xD4],
        ));

        let mut arm7 = [0; 2];
        let mut arm9 = [0xFF];
        assert!(memory.read_guest(
            WRAMCNT_ARM7_ALL,
            MiProcessor::Arm7,
            base + 0x12,
            &mut arm7,
        ));
        assert!(memory.read_guest(
            WRAMCNT_ARM7_ALL,
            MiProcessor::Arm7,
            base + 0x7210,
            &mut arm7[1..],
        ));
        assert!(memory.read_guest(WRAMCNT_ARM7_ALL, MiProcessor::Arm9, base, &mut arm9));
        assert_eq!(arm7, [0xD4, 0xC3]);
        assert_eq!(arm9, [0]);
    }

    #[test]
    fn split_windows_mirror_each_16k_half_and_pointer_rejects_wrap() {
        let mut memory = DsSharedWram::new();
        let base = SHARED_WRAM_GUEST_BASE;
        assert!(memory.write_guest(
            WRAMCNT_SPLIT_ARM9_UPPER,
            MiProcessor::Arm9,
            base + 0x10,
            &[0x77],
        ));
        let mut mirrored = [0];
        assert!(memory.read_guest(
            WRAMCNT_SPLIT_ARM9_UPPER,
            MiProcessor::Arm9,
            base + 0x4010,
            &mut mirrored,
        ));
        assert_eq!(mirrored, [0x77]);

        assert!(
            memory
                .resolve_guest_host_pointer(
                    WRAMCNT_SPLIT_ARM9_UPPER,
                    MiProcessor::Arm9,
                    base + 0x3FFF,
                    2,
                    1,
                )
                .is_none()
        );
        assert_eq!(memory.physical_bytes().len(), SHARED_WRAM_PHYSICAL_BYTES);
    }
}
