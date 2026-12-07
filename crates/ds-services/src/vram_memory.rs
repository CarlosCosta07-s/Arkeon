//! Memória física e janelas CPU da VRAM Nintendo DS.
//!
//! Este dispositivo fica no lado dos serviços DS, não no renderer. O game
//! acessa 0x06000000..0x07000000 e os registradores VRAMCNT selecionam quais
//! bancos físicos aparecem em cada janela. As páginas não mapeadas leem zero
//! e descartam escritas, como o comportamento observado no Eidos.

use core::ptr::NonNull;

use crate::aligned_storage::AlignedStorage;
use crate::vram_control::VramControlRegisters;

/// Primeiro endereço da janela VRAM acessível por CPU.
pub const VRAM_CPU_ADDRESS_BASE: u32 = 0x0600_0000;
/// Tamanho do espaço de endereços VRAM da CPU (16 MiB).
pub const VRAM_CPU_WINDOW_BYTES: usize = 0x0100_0000;
/// Fim exclusivo do espaço de endereços VRAM da CPU.
pub const VRAM_CPU_ADDRESS_END: u32 = VRAM_CPU_ADDRESS_BASE + VRAM_CPU_WINDOW_BYTES as u32;
/// Tamanho de cada página do mapa de endereços CPU (16 KiB).
pub const VRAM_CPU_PAGE_SIZE: usize = 0x4000;
/// Total de armazenamento físico dos bancos A–I.
pub const VRAM_PHYSICAL_BYTES: usize = 0xA4000;

const MAIN_BG_BASE: u32 = 0x0600_0000;
const SUB_BG_BASE: u32 = 0x0620_0000;
const MAIN_OBJ_BASE: u32 = 0x0640_0000;
const SUB_OBJ_BASE: u32 = 0x0660_0000;
/// Base guest da janela LCDC contígua dos bancos VRAM A–I.
pub const VRAM_LCDC_ADDRESS_BASE: u32 = 0x0680_0000;

const BANK_OFFSETS: [usize; 9] = [
    0x00000, 0x20000, 0x40000, 0x60000, 0x80000, 0x90000, 0x94000, 0x98000, 0xA0000,
];
const BANK_SIZES: [usize; 9] = [
    0x20000, 0x20000, 0x20000, 0x20000, 0x10000, 0x04000, 0x04000, 0x08000, 0x04000,
];

/// Snapshot imutável dos bancos físicos e dos registradores VRAMCNT.
///
/// O snapshot é explícito para que o frame pipeline possa copiar/atualizar a
/// visão do renderer sem criar dependência entre ds-services e renderer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DsVramMemorySnapshot {
    bank_controls: [u8; 9],
    physical_bytes: Vec<u8>,
    generation: u64,
}

impl DsVramMemorySnapshot {
    /// Valores VRAMCNT na ordem A, B, C, D, E, F, G, H, I.
    #[must_use]
    pub const fn bank_controls(&self) -> [u8; 9] {
        self.bank_controls
    }

    /// Bytes físicos de todos os bancos, na ordem A–I sem lacunas adicionais.
    #[must_use]
    pub fn physical_bytes(&self) -> &[u8] {
        &self.physical_bytes
    }

    /// Geração incrementada após gravação de VRAM ou remapeamento.
    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.generation
    }
}

/// Memória VRAM DS com tradução de endereços guest e armazenamento físico A–I.
#[derive(Debug, Clone)]
pub struct DsVramMemory {
    controls: VramControlRegisters,
    physical: AlignedStorage,
    pages: Vec<Option<usize>>,
    generation: u64,
}

impl Default for DsVramMemory {
    fn default() -> Self {
        Self::new()
    }
}

impl DsVramMemory {
    /// Cria os bancos zerados e VRAMCNT/WRAMCNT desabilitados.
    #[must_use]
    pub fn new() -> Self {
        Self {
            controls: VramControlRegisters::new(),
            physical: AlignedStorage::try_new(VRAM_PHYSICAL_BYTES, 64)
                .expect("alocar backing físico VRAM alinhado"),
            pages: vec![None; VRAM_CPU_WINDOW_BYTES / VRAM_CPU_PAGE_SIZE],
            generation: 0,
        }
    }

    /// Snapshot dos registradores VRAMCNT/WRAMCNT.
    #[must_use]
    pub const fn control_registers(&self) -> VramControlRegisters {
        self.controls
    }

    /// Snapshot dos nove bancos físicos e seus registradores de controle.
    ///
    /// A cópia é feita uma vez por pedido do frame pipeline, não por acesso
    /// individual do jogo.
    pub fn snapshot(&self) -> DsVramMemorySnapshot {
        DsVramMemorySnapshot {
            bank_controls: self.controls.bank_controls(),
            physical_bytes: self.physical.as_slice().to_vec(),
            generation: self.generation,
        }
    }

    /// Geração do armazenamento físico/mapa.
    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    /// Lê bytes de um banco físico sem depender da janela CPU atual.
    #[must_use]
    pub fn bank_bytes(&self, bank_index: usize) -> Option<&[u8]> {
        let start = *BANK_OFFSETS.get(bank_index)?;
        let size = *BANK_SIZES.get(bank_index)?;
        Some(&self.physical.as_slice()[start..start + size])
    }

    /// Lê e grava os bytes dos registradores VRAMCNT/WRAMCNT.
    ///
    /// Qualquer alteração em VRAMCNT reconstrói o mapa de CPU. WRAMCNT não
    /// altera este mapa, mas continua armazenado no registro correto (0x247).
    pub fn write_control_bytes(&mut self, offset: usize, input: &[u8]) -> bool {
        let previous = self.controls;
        if !self.controls.write_bytes(offset, input) {
            return false;
        }
        if self.controls.bank_controls() != previous.bank_controls() {
            self.rebuild_map();
        }
        true
    }

    /// Move os bancos selecionados para o espaço LCDC (MST=0).
    ///
    /// A máscara possui nove bits na ordem A-I. Bancos não selecionados
    /// conservam a atribuição atual, como na API Nitro GX.
    pub fn set_lcdc_bank_mask(&mut self, bank_mask: u16) -> bool {
        if bank_mask & !0x01FF != 0 {
            return false;
        }

        for bank in 0..9 {
            if bank_mask & (1 << bank) != 0 {
                let register_offset = if bank < 7 { bank } else { bank + 1 };
                if !self.write_control_bytes(register_offset, &[0x80]) {
                    return false;
                }
            }
        }
        true
    }

    /// Desabilita e retorna a máscara dos bancos atualmente mapeados em LCDC.
    ///
    /// A máscara é derivada dos bytes VRAMCNT: enable ligado e MST igual a
    /// zero. WRAMCNT não participa da operação.
    pub fn disable_lcdc_bank_mask(&mut self) -> u16 {
        let controls = self.controls.bank_controls();
        let mut bank_mask = 0_u16;

        for (bank, control) in controls.into_iter().enumerate() {
            if control & 0x87 == 0x80 {
                bank_mask |= 1 << bank;
            }
        }

        for bank in 0..9 {
            if bank_mask & (1 << bank) != 0 {
                let register_offset = if bank < 7 { bank } else { bank + 1 };
                let _ = self.write_control_bytes(register_offset, &[0]);
            }
        }

        bank_mask
    }

    /// Lê os registradores VRAMCNT/WRAMCNT sem modificar o dispositivo.
    pub fn read_control_bytes(&self, offset: usize, output: &mut [u8]) -> bool {
        self.controls.read_bytes(offset, output)
    }

    /// Lê um intervalo da janela CPU. Retorna false se o endereço sair do espaço.
    ///
    /// Páginas sem banco mapeado retornam zero. O intervalo pode atravessar
    /// páginas mapeadas e não mapeadas.
    pub fn read_guest(&self, address: u32, output: &mut [u8]) -> bool {
        let Some(offset) = cpu_window_offset(address, output.len()) else {
            return false;
        };
        read_pages(&self.pages, self.physical.as_slice(), offset, output);
        true
    }

    /// Escreve um intervalo da janela CPU. Retorna false se sair do espaço.
    ///
    /// Páginas sem banco mapeado ignoram a escrita. Um acesso não mapeado não
    /// modifica nenhum banco físico.
    pub fn write_guest(&mut self, address: u32, input: &[u8]) -> bool {
        let Some(offset) = cpu_window_offset(address, input.len()) else {
            return false;
        };
        let changed = write_pages(&self.pages, self.physical.as_mut_slice(), offset, input);
        if changed {
            self.bump_generation();
        }
        true
    }

    /// Resolve um intervalo da janela CPU VRAM pelo mapa atual de páginas.
    ///
    /// O acesso só recebe ponteiro quando todas as páginas solicitadas estão
    /// mapeadas e seus offsets físicos formam um intervalo contíguo. Isso cobre
    /// Main/Sub BG, Main/Sub OBJ e LCDC sem permitir que aritmética C atravesse
    /// uma página física descontínua ou uma página VRAM desabilitada.
    pub fn resolve_guest_host_pointer(
        &mut self,
        address: u32,
        access_size: usize,
        required_alignment: usize,
    ) -> Option<NonNull<u8>> {
        if access_size == 0 || !required_alignment.is_power_of_two() {
            return None;
        }

        let cpu_offset = cpu_window_offset(address, access_size)?;
        if !(address as usize).is_multiple_of(required_alignment) {
            return None;
        }

        let end = cpu_offset.checked_add(access_size)?;
        let first_cpu_page = cpu_offset / VRAM_CPU_PAGE_SIZE;
        let first_page_offset = cpu_offset % VRAM_CPU_PAGE_SIZE;
        let last_cpu_page = (end - 1) / VRAM_CPU_PAGE_SIZE;
        let first_physical_page = self.pages.get(first_cpu_page).copied().flatten()?;
        let first_physical_offset = first_physical_page.checked_add(first_page_offset)?;
        let physical_end = first_physical_offset.checked_add(access_size)?;
        if physical_end > self.physical.capacity() {
            return None;
        }

        for cpu_page in first_cpu_page..=last_cpu_page {
            let page_delta = cpu_page.checked_sub(first_cpu_page)?;
            let expected_physical_page =
                first_physical_page.checked_add(page_delta.checked_mul(VRAM_CPU_PAGE_SIZE)?)?;
            if self.pages.get(cpu_page).copied().flatten() != Some(expected_physical_page) {
                return None;
            }
        }

        let pointer = self
            .physical
            .as_mut_ptr()
            .wrapping_add(first_physical_offset);
        if !(pointer as usize).is_multiple_of(required_alignment) {
            return None;
        }

        let pointer = NonNull::new(pointer)?;
        self.bump_generation();
        Some(pointer)
    }

    fn rebuild_map(&mut self) {
        self.pages.fill(None);

        for bank in 0..9 {
            self.map_bank(bank);
        }

        self.mirror_window(MAIN_BG_BASE, 0x80000);
        self.mirror_window(SUB_BG_BASE, 0x20000);
        self.mirror_window(MAIN_OBJ_BASE, 0x40000);
        self.mirror_window(SUB_OBJ_BASE, 0x20000);
        self.bump_generation();
    }

    fn map_bank(&mut self, bank: usize) {
        let control = self.controls.bank_controls()[bank];
        if control & 0x80 == 0 {
            return;
        }

        let offset = usize::from((control >> 3) & 3);
        let mut mode = control & 7;
        if bank <= 1 {
            mode &= 3;
        }

        let size = BANK_SIZES[bank];
        let physical = BANK_OFFSETS[bank];
        if mode == 0 {
            self.map_cpu(VRAM_LCDC_ADDRESS_BASE + physical as u32, physical, size);
            return;
        }

        let fg_offset = 0x4000 * (offset & 1) + 0x10000 * (offset >> 1);
        match bank {
            0 | 1 => match mode {
                1 => self.map_cpu(MAIN_BG_BASE + (0x20000 * offset) as u32, physical, size),
                2 => self.map_cpu(
                    MAIN_OBJ_BASE + (0x20000 * (offset & 1)) as u32,
                    physical,
                    size,
                ),
                _ => {}
            },
            2 | 3 => match mode {
                1 => self.map_cpu(MAIN_BG_BASE + (0x20000 * offset) as u32, physical, size),
                4 if bank == 2 => self.map_cpu(SUB_BG_BASE, physical, size),
                4 if bank == 3 => self.map_cpu(SUB_OBJ_BASE, physical, size),
                _ => {}
            },
            4 => match mode {
                1 => self.map_cpu(MAIN_BG_BASE, physical, size),
                2 => self.map_cpu(MAIN_OBJ_BASE, physical, size),
                _ => {}
            },
            5 | 6 => match mode {
                1 => self.map_cpu(MAIN_BG_BASE + fg_offset as u32, physical, size),
                2 => self.map_cpu(MAIN_OBJ_BASE + fg_offset as u32, physical, size),
                _ => {}
            },
            7 => {
                if mode == 1 {
                    self.map_cpu(SUB_BG_BASE, physical, size);
                }
            }
            8 => match mode {
                1 => self.map_cpu(SUB_BG_BASE + 0x8000, physical, size),
                2 => self.map_cpu(SUB_OBJ_BASE, physical, size),
                _ => {}
            },
            _ => {}
        }
    }

    fn map_cpu(&mut self, address: u32, physical_offset: usize, size: usize) {
        let Some(base_offset) = address.checked_sub(VRAM_CPU_ADDRESS_BASE) else {
            return;
        };
        let Ok(base_offset) = usize::try_from(base_offset) else {
            return;
        };
        if !base_offset.is_multiple_of(VRAM_CPU_PAGE_SIZE)
            || !size.is_multiple_of(VRAM_CPU_PAGE_SIZE)
        {
            return;
        }
        for offset in (0..size).step_by(VRAM_CPU_PAGE_SIZE) {
            let page = (base_offset + offset) / VRAM_CPU_PAGE_SIZE;
            if let Some(entry) = self.pages.get_mut(page)
                && entry.is_none()
            {
                *entry = Some(physical_offset + offset);
            }
        }
    }

    fn mirror_window(&mut self, address: u32, period: usize) {
        let Some(first_offset) = address.checked_sub(VRAM_CPU_ADDRESS_BASE) else {
            return;
        };
        let first_page = first_offset as usize / VRAM_CPU_PAGE_SIZE;
        let period_pages = period / VRAM_CPU_PAGE_SIZE;
        let window_pages = 0x200000 / VRAM_CPU_PAGE_SIZE;
        for page in period_pages..window_pages {
            let destination = first_page + page;
            let source = first_page + page % period_pages;
            if self.pages[destination].is_none() {
                self.pages[destination] = self.pages[source];
            }
        }
    }

    fn bump_generation(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }
}

fn cpu_window_offset(address: u32, length: usize) -> Option<usize> {
    let relative = address.checked_sub(VRAM_CPU_ADDRESS_BASE)?;
    let end = u64::from(relative).checked_add(u64::try_from(length).ok()?)?;
    if end > VRAM_CPU_WINDOW_BYTES as u64 {
        return None;
    }
    Some(relative as usize)
}

fn read_pages(pages: &[Option<usize>], physical: &[u8], mut offset: usize, mut output: &mut [u8]) {
    while !output.is_empty() {
        let page = offset / VRAM_CPU_PAGE_SIZE;
        let in_page = offset % VRAM_CPU_PAGE_SIZE;
        let count = output.len().min(VRAM_CPU_PAGE_SIZE - in_page);
        if let Some(Some(physical_page)) = pages.get(page) {
            let start = physical_page + in_page;
            output[..count].copy_from_slice(&physical[start..start + count]);
        } else {
            output[..count].fill(0);
        }
        offset += count;
        output = &mut output[count..];
    }
}

fn write_pages(
    pages: &[Option<usize>],
    physical: &mut [u8],
    mut offset: usize,
    mut input: &[u8],
) -> bool {
    let mut changed = false;
    while !input.is_empty() {
        let page = offset / VRAM_CPU_PAGE_SIZE;
        let in_page = offset % VRAM_CPU_PAGE_SIZE;
        let count = input.len().min(VRAM_CPU_PAGE_SIZE - in_page);
        if let Some(Some(physical_page)) = pages.get(page) {
            let start = physical_page + in_page;
            physical[start..start + count].copy_from_slice(&input[..count]);
            changed = true;
        }
        offset += count;
        input = &input[count..];
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::{
        DsVramMemory, MAIN_BG_BASE, MAIN_OBJ_BASE, SUB_BG_BASE, SUB_OBJ_BASE,
        VRAM_CPU_ADDRESS_BASE, VRAM_LCDC_ADDRESS_BASE, VRAM_PHYSICAL_BYTES,
    };

    #[test]
    fn writes_and_reads_the_enabled_bank_through_main_bg_window() {
        let mut memory = DsVramMemory::new();
        assert!(memory.write_control_bytes(0, &[0x81]));
        assert!(memory.write_guest(MAIN_BG_BASE, &[1, 2, 3, 4]));
        let mut bytes = [0; 4];
        assert!(memory.read_guest(MAIN_BG_BASE, &mut bytes));
        assert_eq!(bytes, [1, 2, 3, 4]);
        assert_eq!(memory.bank_bytes(0).unwrap()[..4], [1, 2, 3, 4]);
    }

    #[test]
    fn remapping_a_bank_preserves_its_physical_contents() {
        let mut memory = DsVramMemory::new();
        assert!(memory.write_control_bytes(0, &[0x81]));
        assert!(memory.write_guest(MAIN_BG_BASE, &[0xA5]));
        assert!(memory.write_control_bytes(0, &[0x82]));
        let mut main_bg = [0xFF];
        let mut main_obj = [0];
        assert!(memory.read_guest(MAIN_BG_BASE, &mut main_bg));
        assert!(memory.read_guest(MAIN_OBJ_BASE, &mut main_obj));
        assert_eq!(main_bg, [0]);
        assert_eq!(main_obj, [0xA5]);
    }

    #[test]
    fn mirrors_engine_windows_and_keeps_the_lcdc_bank_addressable() {
        let mut memory = DsVramMemory::new();
        assert!(memory.write_control_bytes(0, &[0x81]));
        assert!(memory.write_guest(MAIN_BG_BASE, &[0x4C]));
        let mut mirrored = [0];
        assert!(memory.read_guest(MAIN_BG_BASE + 0x80000, &mut mirrored));
        assert_eq!(mirrored, [0x4C]);

        assert!(memory.write_control_bytes(0, &[0x80]));
        assert!(memory.read_guest(0x0680_0000, &mut mirrored));
        assert_eq!(mirrored, [0x4C]);
    }

    #[test]
    fn unassigned_windows_read_zero_and_drop_writes() {
        let mut memory = DsVramMemory::new();
        assert!(memory.write_guest(SUB_BG_BASE, &[0xFF]));
        let mut bytes = [0xAA];
        assert!(memory.read_guest(SUB_BG_BASE, &mut bytes));
        assert_eq!(bytes, [0]);
        assert_eq!(memory.bank_bytes(0).unwrap()[0], 0);
    }

    #[test]
    fn guest_vram_pointer_uses_the_current_map_and_rejects_fragmented_ranges() {
        let mut memory = DsVramMemory::new();
        assert!(
            memory
                .resolve_guest_host_pointer(MAIN_BG_BASE, 4, 4)
                .is_none()
        );

        assert!(memory.write_control_bytes(0, &[0x81]));
        let main_bg = memory
            .resolve_guest_host_pointer(MAIN_BG_BASE + 8, 4, 4)
            .expect("banco A está mapeado em Main BG");
        assert_eq!(
            main_bg.as_ptr(),
            memory.physical.as_mut_ptr().wrapping_add(8)
        );
        assert!(
            memory
                .resolve_guest_host_pointer(MAIN_BG_BASE + 0x1FFF0, 32, 4)
                .is_none()
        );

        // Banco C entra no próximo segmento Main BG, mas seu offset físico é
        // 0x40000 e não 0x20000: um único ponteiro não pode cobrir o intervalo.
        assert!(memory.write_control_bytes(2, &[0x89]));
        assert!(
            memory
                .resolve_guest_host_pointer(MAIN_BG_BASE, 0x40000, 4)
                .is_none()
        );
        let bank_c = memory
            .resolve_guest_host_pointer(MAIN_BG_BASE + 0x20000, 0x20000, 4)
            .expect("as páginas internas do banco C são contíguas");
        assert_eq!(
            bank_c.as_ptr(),
            memory.physical.as_mut_ptr().wrapping_add(0x40000)
        );

        assert!(memory.write_control_bytes(0, &[0x82]));
        assert!(
            memory
                .resolve_guest_host_pointer(MAIN_BG_BASE, 4, 4)
                .is_none()
        );
        assert!(
            memory
                .resolve_guest_host_pointer(MAIN_OBJ_BASE, 4, 4)
                .is_some()
        );
    }

    #[test]
    fn lcdc_pointer_requires_all_nine_banks_in_physical_order() {
        let mut memory = DsVramMemory::new();
        assert!(
            memory
                .resolve_guest_host_pointer(VRAM_LCDC_ADDRESS_BASE, 4, 4)
                .is_none()
        );

        assert!(memory.write_control_bytes(0, &[0x80; 7]));
        assert!(memory.write_control_bytes(8, &[0x80; 2]));

        let pointer = memory
            .resolve_guest_host_pointer(VRAM_LCDC_ADDRESS_BASE, VRAM_PHYSICAL_BYTES, 4)
            .expect("todos os bancos A-I estão contíguos em LCDC");
        assert_eq!(pointer.as_ptr(), memory.physical.as_mut_ptr());
        assert!(
            memory
                .resolve_guest_host_pointer(VRAM_LCDC_ADDRESS_BASE + 4, VRAM_PHYSICAL_BYTES, 4)
                .is_none()
        );
        assert!(
            memory
                .resolve_guest_host_pointer(VRAM_LCDC_ADDRESS_BASE, VRAM_PHYSICAL_BYTES + 1, 4)
                .is_none()
        );

        assert!(memory.write_control_bytes(0, &[0x81]));
        assert!(
            memory
                .resolve_guest_host_pointer(VRAM_LCDC_ADDRESS_BASE, 4, 4)
                .is_none()
        );
    }

    #[test]
    fn c_and_d_sub_engine_mappings_use_distinct_windows() {
        let mut memory = DsVramMemory::new();
        assert!(memory.write_control_bytes(2, &[0xA4, 0xA4]));
        assert!(memory.write_guest(SUB_BG_BASE, &[0xC3]));
        assert!(memory.write_guest(SUB_OBJ_BASE, &[0xD4]));
        let mut bg = [0];
        let mut obj = [0];
        assert!(memory.read_guest(SUB_BG_BASE, &mut bg));
        assert!(memory.read_guest(SUB_OBJ_BASE, &mut obj));
        assert_eq!(bg, [0xC3]);
        assert_eq!(obj, [0xD4]);
    }

    #[test]
    fn rejects_accesses_outside_the_sixteen_mib_address_window() {
        let memory = DsVramMemory::new();
        let mut bytes = [0];
        assert!(!memory.read_guest(VRAM_CPU_ADDRESS_BASE - 1, &mut bytes));
        assert!(!memory.read_guest(0x0700_0000, &mut bytes));
    }

    #[test]
    fn snapshot_contains_controls_and_physical_banks() {
        let mut memory = DsVramMemory::new();
        memory.write_control_bytes(0, &[0x81]);
        memory.write_guest(MAIN_BG_BASE, &[0x71]);
        let snapshot = memory.snapshot();
        assert_eq!(snapshot.bank_controls()[0], 0x81);
        assert_eq!(snapshot.physical_bytes()[0], 0x71);
        assert_eq!(snapshot.generation(), memory.generation());
    }

    #[test]
    fn lcdc_bank_mask_enables_selected_banks_and_disable_returns_only_lcdc_banks() {
        let mut memory = DsVramMemory::new();
        assert!(memory.set_lcdc_bank_mask(0x01FF));
        assert_eq!(memory.control_registers().bank_controls(), [0x80; 9]);

        // Banco B sai de LCDC; a desativação deve preservar seu novo mapeamento.
        assert!(memory.write_control_bytes(1, &[0x81]));
        assert_eq!(memory.disable_lcdc_bank_mask(), 0x01FD);
        assert_eq!(
            memory.control_registers().bank_controls(),
            [0, 0x81, 0, 0, 0, 0, 0, 0, 0]
        );
        assert!(!memory.set_lcdc_bank_mask(0x0200));
    }

    #[test]
    fn wramcnt_does_not_rebuild_the_vram_map() {
        let mut memory = DsVramMemory::new();
        memory.write_control_bytes(7, &[0xA5]);
        assert_eq!(memory.control_registers().wram_control(), 0xA5);
        assert_eq!(memory.generation(), 0);
    }
}
