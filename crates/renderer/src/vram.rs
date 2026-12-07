//! Memória VRAM do Nintendo DS e mapeamento dos bancos A–I.
//!
//! O armazenamento físico mantém cada banco em sua posição canônica. VRAMCNT
//! apenas altera os mapas de leitura/escrita da CPU e os slots usados pelos
//! motores gráficos. Trocar a função de um banco não move nem apaga seus bytes.
//!
//! Endereços não mapeados leem como zero e ignoram escritas. Bancos sobrepostos
//! usam a primeira atribuição na ordem A–I, política determinística para o
//! renderer. A combinação elétrica de bancos sobrepostos (OR nas leituras e
//! escrita em todos) ainda não é modelada.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Tamanho de uma página de mapeamento da CPU (16 KiB).
pub const VRAM_CPU_PAGE_SIZE: usize = 0x4000;
/// Tamanho de uma página dos slots gráficos (8 KiB).
pub const VRAM_SLOT_PAGE_SIZE: usize = 0x2000;
/// Tamanho total dos nove bancos físicos.
pub const VRAM_TOTAL_SIZE: usize = 0xA4000;
/// Janela virtual de cada engine, antes do espelhamento.
pub const VRAM_ENGINE_WINDOW_SIZE: usize = 0x200000;

const BANK_OFFSETS: [usize; 9] = [
    0x00000, 0x20000, 0x40000, 0x60000, 0x80000, 0x90000, 0x94000, 0x98000, 0xA0000,
];
const BANK_SIZES: [usize; 9] = [
    0x20000, 0x20000, 0x20000, 0x20000, 0x10000, 0x04000, 0x04000, 0x08000, 0x04000,
];
const BANK_REGISTER_OFFSETS: [u16; 9] = [
    0x240, 0x241, 0x242, 0x243, 0x244, 0x245, 0x246, 0x248, 0x249,
];
const SLOT_SIZES: [usize; 7] = [
    0x80000, // Texture image
    0x18000, // Texture palette
    0x08000, // Main BG extended palette
    0x02000, // Main OBJ extended palette
    0x08000, // Sub BG extended palette
    0x02000, // Sub OBJ extended palette
    0x40000, // ARM7 VRAM
];

/// Banco físico de VRAM.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum VramBank {
    /// 128 KiB.
    A = 0,
    /// 128 KiB.
    B = 1,
    /// 128 KiB.
    C = 2,
    /// 128 KiB.
    D = 3,
    /// 64 KiB.
    E = 4,
    /// 16 KiB.
    F = 5,
    /// 16 KiB.
    G = 6,
    /// 32 KiB.
    H = 7,
    /// 16 KiB.
    I = 8,
}

impl VramBank {
    /// Todos os bancos na ordem dos registradores VRAMCNT.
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

    const fn index(self) -> usize {
        self as usize
    }

    /// Tamanho físico do banco.
    pub const fn size(self) -> usize {
        BANK_SIZES[self.index()]
    }

    /// Offset do banco no armazenamento físico unificado.
    pub const fn physical_offset(self) -> usize {
        BANK_OFFSETS[self.index()]
    }

    /// Offset do registrador VRAMCNT relativo a 0x04000000.
    ///
    /// WRAMCNT ocupa 0x247; por isso H e I ficam em 0x248/0x249.
    pub const fn register_offset(self) -> u16 {
        BANK_REGISTER_OFFSETS[self.index()]
    }
}

/// Janela de endereçamento da CPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VramWindow {
    /// Main engine BG: 0x06000000, espelhado a cada 512 KiB.
    MainBg,
    /// Sub engine BG: 0x06200000, espelhado a cada 128 KiB.
    SubBg,
    /// Main engine OBJ: 0x06400000, espelhado a cada 256 KiB.
    MainObj,
    /// Sub engine OBJ: 0x06600000, espelhado a cada 128 KiB.
    SubObj,
    /// LCDC: bancos apresentados em sua ordem física.
    Lcdc,
}

impl VramWindow {
    const fn index(self) -> usize {
        match self {
            Self::MainBg => 0,
            Self::SubBg => 1,
            Self::MainObj => 2,
            Self::SubObj => 3,
            Self::Lcdc => 4,
        }
    }

    /// Capacidade endereçável da janela.
    pub const fn size(self) -> usize {
        match self {
            Self::Lcdc => VRAM_TOTAL_SIZE,
            _ => VRAM_ENGINE_WINDOW_SIZE,
        }
    }

    const fn mirror_period(self) -> usize {
        match self {
            Self::MainBg => 0x80000,
            Self::SubBg | Self::SubObj => 0x20000,
            Self::MainObj => 0x40000,
            Self::Lcdc => VRAM_TOTAL_SIZE,
        }
    }
}

/// Slot de hardware que recebe bancos sem janela de CPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VramSlot {
    /// Imagens de textura (512 KiB).
    Texture,
    /// Paletas de textura (96 KiB).
    TexturePalette,
    /// Paletas estendidas BG do engine principal (32 KiB).
    MainBgExtendedPalette,
    /// Paleta estendida OBJ do engine principal (8 KiB).
    MainObjExtendedPalette,
    /// Paletas estendidas BG do sub engine (32 KiB).
    SubBgExtendedPalette,
    /// Paleta estendida OBJ do sub engine (8 KiB).
    SubObjExtendedPalette,
    /// VRAM compartilhada com ARM7 (256 KiB).
    Arm7,
}

impl VramSlot {
    /// Todos os slots na ordem interna do mapa.
    pub const ALL: [Self; 7] = [
        Self::Texture,
        Self::TexturePalette,
        Self::MainBgExtendedPalette,
        Self::MainObjExtendedPalette,
        Self::SubBgExtendedPalette,
        Self::SubObjExtendedPalette,
        Self::Arm7,
    ];

    const fn index(self) -> usize {
        match self {
            Self::Texture => 0,
            Self::TexturePalette => 1,
            Self::MainBgExtendedPalette => 2,
            Self::MainObjExtendedPalette => 3,
            Self::SubBgExtendedPalette => 4,
            Self::SubObjExtendedPalette => 5,
            Self::Arm7 => 6,
        }
    }

    /// Tamanho total do slot.
    pub const fn size(self) -> usize {
        SLOT_SIZES[self.index()]
    }
}

/// Erros de acesso fora dos limites de uma janela ou slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VramError {
    /// O intervalo solicitado ultrapassa a capacidade do espaço.
    OutOfRange {
        /// Tamanho total do espaço.
        capacity: usize,
        /// Offset inicial solicitado.
        offset: usize,
        /// Número de bytes solicitado.
        length: usize,
    },
    /// O snapshot físico não contém exatamente os nove bancos A–I.
    PhysicalSnapshotSizeMismatch {
        /// Tamanho físico esperado.
        expected: usize,
        /// Tamanho recebido.
        actual: usize,
    },
}

impl Display for VramError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfRange {
                capacity,
                offset,
                length,
            } => write!(
                formatter,
                "acesso VRAM fora dos limites: offset {offset}, tamanho {length}, capacidade {capacity}"
            ),
            Self::PhysicalSnapshotSizeMismatch { expected, actual } => write!(
                formatter,
                "snapshot físico VRAM tem {actual} bytes; eram esperados {expected}"
            ),
        }
    }
}

impl Error for VramError {}

#[derive(Debug, Clone)]
struct WindowMap {
    pages: Vec<Option<usize>>,
    period_pages: usize,
}

impl WindowMap {
    fn new(capacity: usize, mirror_period: usize) -> Self {
        Self {
            pages: vec![None; capacity / VRAM_CPU_PAGE_SIZE],
            period_pages: mirror_period / VRAM_CPU_PAGE_SIZE,
        }
    }
}

#[derive(Debug, Clone)]
struct SlotMap {
    pages: Vec<Option<usize>>,
}

impl SlotMap {
    fn new(capacity: usize) -> Self {
        Self {
            pages: vec![None; capacity / VRAM_SLOT_PAGE_SIZE],
        }
    }
}

/// VRAM física e mapas atualizados a partir dos nove registradores VRAMCNT.
///
/// Os bytes dos bancos são persistentes entre remapeamentos. O chamador deve
/// atualizar VRAMCNT pela API set_bank_control; a reconstrução do mapa não
/// move bytes entre bancos.
#[derive(Debug, Clone)]
pub struct Vram {
    memory: Vec<u8>,
    controls: [u8; 9],
    windows: [WindowMap; 5],
    slots: [SlotMap; 7],
    generation: u64,
}

impl Default for Vram {
    fn default() -> Self {
        Self::new()
    }
}

impl Vram {
    /// Cria VRAM zerada, com todos os bancos desabilitados.
    pub fn new() -> Self {
        Self {
            memory: vec![0; VRAM_TOTAL_SIZE],
            controls: [0; 9],
            windows: [
                WindowMap::new(
                    VramWindow::MainBg.size(),
                    VramWindow::MainBg.mirror_period(),
                ),
                WindowMap::new(VramWindow::SubBg.size(), VramWindow::SubBg.mirror_period()),
                WindowMap::new(
                    VramWindow::MainObj.size(),
                    VramWindow::MainObj.mirror_period(),
                ),
                WindowMap::new(
                    VramWindow::SubObj.size(),
                    VramWindow::SubObj.mirror_period(),
                ),
                WindowMap::new(VramWindow::Lcdc.size(), VramWindow::Lcdc.mirror_period()),
            ],
            slots: std::array::from_fn(|index| SlotMap::new(SLOT_SIZES[index])),
            generation: 0,
        }
    }

    /// Geração incrementada após escrita de bytes ou alteração de VRAMCNT.
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    /// Valor atual de VRAMCNT do banco.
    pub const fn bank_control(&self, bank: VramBank) -> u8 {
        self.controls[bank.index()]
    }

    /// Define VRAMCNT de um banco e reconstrói todas as janelas/slots.
    pub fn set_bank_control(&mut self, bank: VramBank, value: u8) {
        let index = bank.index();
        if self.controls[index] != value {
            self.controls[index] = value;
            self.rebuild_maps();
        }
    }

    /// Define os nove VRAMCNT na ordem A, B, C, D, E, F, G, H e I.
    pub fn set_bank_controls(&mut self, values: [u8; 9]) {
        if self.controls != values {
            self.controls = values;
            self.rebuild_maps();
        }
    }

    /// Sincroniza a memória física e VRAMCNT a partir do snapshot da sessão DS.
    ///
    /// O snapshot deve conter exatamente 0xA4000 bytes na ordem física dos
    /// bancos A–I. Alterações nos registradores reconstroem os mapas CPU/slots;
    /// alterações somente nos bytes preservam os mapas e invalidam a geração.
    ///
    /// # Errors
    ///
    /// Retorna PhysicalSnapshotSizeMismatch quando o buffer não contém o
    /// armazenamento físico completo dos nove bancos.
    pub fn sync_physical_snapshot(
        &mut self,
        physical_bytes: &[u8],
        bank_controls: [u8; 9],
    ) -> Result<(), VramError> {
        if physical_bytes.len() != VRAM_TOTAL_SIZE {
            return Err(VramError::PhysicalSnapshotSizeMismatch {
                expected: VRAM_TOTAL_SIZE,
                actual: physical_bytes.len(),
            });
        }

        let controls_changed = self.controls != bank_controls;
        let bytes_changed = self.memory != physical_bytes;
        if !controls_changed && !bytes_changed {
            return Ok(());
        }

        self.memory.copy_from_slice(physical_bytes);
        self.controls = bank_controls;
        if controls_changed {
            self.rebuild_maps();
        } else {
            self.bump_generation();
        }
        Ok(())
    }

    /// Lê os bytes físicos de um banco, sem depender do mapeamento atual.
    pub fn bank_bytes(&self, bank: VramBank) -> &[u8] {
        let start = bank.physical_offset();
        &self.memory[start..start + bank.size()]
    }

    /// Acessa os bytes físicos mutáveis de um banco.
    ///
    /// A geração é incrementada antes de entregar a fatia, invalidando caches
    /// que possam depender de dados VRAM anteriores.
    pub fn bank_bytes_mut(&mut self, bank: VramBank) -> &mut [u8] {
        self.bump_generation();
        let start = bank.physical_offset();
        &mut self.memory[start..start + bank.size()]
    }

    /// Lê de uma janela de CPU; páginas não mapeadas retornam zero.
    pub fn read_window(
        &self,
        window: VramWindow,
        offset: usize,
        output: &mut [u8],
    ) -> Result<(), VramError> {
        validate_range(window.size(), offset, output.len())?;
        read_mapped(
            &self.windows[window.index()].pages,
            VRAM_CPU_PAGE_SIZE,
            &self.memory,
            offset,
            output,
        );
        Ok(())
    }

    /// Escreve em uma janela de CPU; páginas não mapeadas ignoram a escrita.
    pub fn write_window(
        &mut self,
        window: VramWindow,
        offset: usize,
        input: &[u8],
    ) -> Result<(), VramError> {
        validate_range(window.size(), offset, input.len())?;
        write_mapped(
            &self.windows[window.index()].pages,
            VRAM_CPU_PAGE_SIZE,
            &mut self.memory,
            offset,
            input,
        );
        if !input.is_empty() {
            self.bump_generation();
        }
        Ok(())
    }

    /// Lê de um slot gráfico (textura/paleta/ARM7); lacunas retornam zero.
    pub fn read_slot(
        &self,
        slot: VramSlot,
        offset: usize,
        output: &mut [u8],
    ) -> Result<(), VramError> {
        validate_range(slot.size(), offset, output.len())?;
        read_mapped(
            &self.slots[slot.index()].pages,
            VRAM_SLOT_PAGE_SIZE,
            &self.memory,
            offset,
            output,
        );
        Ok(())
    }

    fn rebuild_maps(&mut self) {
        for window in &mut self.windows {
            window.pages.fill(None);
        }
        for slot in &mut self.slots {
            slot.pages.fill(None);
        }

        for bank in VramBank::ALL {
            self.map_bank(bank, self.controls[bank.index()]);
        }

        for window in [
            VramWindow::MainBg,
            VramWindow::SubBg,
            VramWindow::MainObj,
            VramWindow::SubObj,
        ] {
            mirror_window(&mut self.windows[window.index()]);
        }

        self.bump_generation();
    }

    fn map_bank(&mut self, bank: VramBank, control: u8) {
        if control & 0x80 == 0 {
            return;
        }

        let offset = usize::from((control >> 3) & 3);
        let mut mode = control & 7;
        if matches!(bank, VramBank::A | VramBank::B) {
            mode &= 3;
        }

        let bank_size = bank.size();
        if mode == 0 {
            self.map_window(VramWindow::Lcdc, bank.physical_offset(), bank, bank_size);
            return;
        }

        let fg_offset = 0x4000 * (offset & 1) + 0x10000 * (offset >> 1);
        match bank {
            VramBank::A | VramBank::B => match mode {
                1 => self.map_window(VramWindow::MainBg, 0x20000 * offset, bank, bank_size),
                2 => self.map_window(VramWindow::MainObj, 0x20000 * (offset & 1), bank, bank_size),
                _ => self.map_slot(VramSlot::Texture, 0x20000 * offset, bank, bank_size),
            },
            VramBank::C | VramBank::D => match mode {
                1 => self.map_window(VramWindow::MainBg, 0x20000 * offset, bank, bank_size),
                2 => self.map_slot(VramSlot::Arm7, 0x20000 * (offset & 1), bank, bank_size),
                3 => self.map_slot(VramSlot::Texture, 0x20000 * offset, bank, bank_size),
                4 => self.map_window(
                    if bank == VramBank::C {
                        VramWindow::SubBg
                    } else {
                        VramWindow::SubObj
                    },
                    0,
                    bank,
                    bank_size,
                ),
                _ => {}
            },
            VramBank::E => match mode {
                1 => self.map_window(VramWindow::MainBg, 0, bank, bank_size),
                2 => self.map_window(VramWindow::MainObj, 0, bank, bank_size),
                3 => self.map_slot(VramSlot::TexturePalette, 0, bank, bank_size),
                4 => self.map_slot(VramSlot::MainBgExtendedPalette, 0, bank, 0x8000),
                _ => {}
            },
            VramBank::F | VramBank::G => match mode {
                1 => self.map_window(VramWindow::MainBg, fg_offset, bank, bank_size),
                2 => self.map_window(VramWindow::MainObj, fg_offset, bank, bank_size),
                3 => {
                    let slot_offset = 0x4000 * ((offset & 1) + (offset >> 1) * 4);
                    self.map_slot(VramSlot::TexturePalette, slot_offset, bank, bank_size);
                }
                4 => {
                    self.map_slot(
                        VramSlot::MainBgExtendedPalette,
                        0x4000 * (offset & 1),
                        bank,
                        bank_size,
                    );
                }
                5 => self.map_slot(VramSlot::MainObjExtendedPalette, 0, bank, 0x2000),
                _ => {}
            },
            VramBank::H => match mode {
                1 => self.map_window(VramWindow::SubBg, 0, bank, bank_size),
                2 => self.map_slot(VramSlot::SubBgExtendedPalette, 0, bank, bank_size),
                _ => {}
            },
            VramBank::I => match mode {
                1 => self.map_window(VramWindow::SubBg, 0x8000, bank, bank_size),
                2 => self.map_window(VramWindow::SubObj, 0, bank, bank_size),
                3 => self.map_slot(VramSlot::SubObjExtendedPalette, 0, bank, 0x2000),
                _ => {}
            },
        }
    }

    fn map_window(
        &mut self,
        window: VramWindow,
        destination_offset: usize,
        bank: VramBank,
        mapped_size: usize,
    ) {
        map_pages(
            &mut self.windows[window.index()].pages,
            VRAM_CPU_PAGE_SIZE,
            destination_offset,
            bank.physical_offset(),
            mapped_size.min(bank.size()),
        );
    }

    fn map_slot(
        &mut self,
        slot: VramSlot,
        destination_offset: usize,
        bank: VramBank,
        mapped_size: usize,
    ) {
        map_pages(
            &mut self.slots[slot.index()].pages,
            VRAM_SLOT_PAGE_SIZE,
            destination_offset,
            bank.physical_offset(),
            mapped_size.min(bank.size()),
        );
    }

    fn bump_generation(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }
}

fn validate_range(capacity: usize, offset: usize, length: usize) -> Result<(), VramError> {
    let end = offset.checked_add(length).ok_or(VramError::OutOfRange {
        capacity,
        offset,
        length,
    })?;
    if end > capacity {
        return Err(VramError::OutOfRange {
            capacity,
            offset,
            length,
        });
    }
    Ok(())
}

fn map_pages(
    pages: &mut [Option<usize>],
    page_size: usize,
    destination_offset: usize,
    physical_base: usize,
    mapped_size: usize,
) {
    if !destination_offset.is_multiple_of(page_size) || !mapped_size.is_multiple_of(page_size) {
        return;
    }
    for offset in (0..mapped_size).step_by(page_size) {
        let page = (destination_offset + offset) / page_size;
        if let Some(entry) = pages.get_mut(page)
            && entry.is_none()
        {
            *entry = Some(physical_base + offset);
        }
    }
}

fn mirror_window(window: &mut WindowMap) {
    if window.period_pages == 0 {
        return;
    }
    for page in window.period_pages..window.pages.len() {
        if window.pages[page].is_none() {
            let mirrored = window.pages[page % window.period_pages];
            window.pages[page] = mirrored;
        }
    }
}

fn read_mapped(
    pages: &[Option<usize>],
    page_size: usize,
    memory: &[u8],
    mut offset: usize,
    mut output: &mut [u8],
) {
    while !output.is_empty() {
        let page = offset / page_size;
        let in_page = offset % page_size;
        let count = output.len().min(page_size - in_page);
        if let Some(Some(physical)) = pages.get(page) {
            let start = physical + in_page;
            output[..count].copy_from_slice(&memory[start..start + count]);
        } else {
            output[..count].fill(0);
        }
        offset += count;
        output = &mut output[count..];
    }
}

fn write_mapped(
    pages: &[Option<usize>],
    page_size: usize,
    memory: &mut [u8],
    mut offset: usize,
    mut input: &[u8],
) {
    while !input.is_empty() {
        let page = offset / page_size;
        let in_page = offset % page_size;
        let count = input.len().min(page_size - in_page);
        if let Some(Some(physical)) = pages.get(page) {
            let start = physical + in_page;
            memory[start..start + count].copy_from_slice(&input[..count]);
        }
        offset += count;
        input = &input[count..];
    }
}

#[cfg(test)]
mod tests {
    use super::{Vram, VramBank, VramError, VramSlot, VramWindow};

    #[test]
    fn synchronizes_physical_bytes_and_controls_from_guest_snapshot() {
        let mut vram = Vram::new();
        let mut physical = vec![0; super::VRAM_TOTAL_SIZE];
        physical[0] = 0xA5;
        let mut controls = [0; 9];
        controls[0] = 0x81;

        vram.sync_physical_snapshot(&physical, controls)
            .expect("sincronizar snapshot DS");
        let mut bytes = [0];
        vram.read_window(VramWindow::MainBg, 0, &mut bytes).unwrap();
        assert_eq!(bytes, [0xA5]);
        assert_eq!(vram.generation(), 1);

        physical[0] = 0xB6;
        vram.sync_physical_snapshot(&physical, controls)
            .expect("sincronizar bytes alterados");
        vram.read_window(VramWindow::MainBg, 0, &mut bytes).unwrap();
        assert_eq!(bytes, [0xB6]);
        assert_eq!(vram.generation(), 2);
    }

    #[test]
    fn rejects_incomplete_physical_snapshots_without_mutating_vram() {
        let mut vram = Vram::new();
        let before = vram.generation();
        let error = vram.sync_physical_snapshot(&[0; 16], [0; 9]).unwrap_err();
        assert_eq!(
            error,
            VramError::PhysicalSnapshotSizeMismatch {
                expected: super::VRAM_TOTAL_SIZE,
                actual: 16,
            }
        );
        assert_eq!(vram.generation(), before);
    }

    #[test]
    fn exposes_physical_bank_sizes_and_register_offsets() {
        assert_eq!(
            VramBank::ALL.map(VramBank::size),
            [
                0x20000, 0x20000, 0x20000, 0x20000, 0x10000, 0x4000, 0x4000, 0x8000, 0x4000
            ]
        );
        assert_eq!(
            VramBank::ALL.map(VramBank::register_offset),
            [
                0x240, 0x241, 0x242, 0x243, 0x244, 0x245, 0x246, 0x248, 0x249
            ]
        );
    }

    #[test]
    fn maps_main_bg_and_repeats_its_512_kib_mirror_period() {
        let mut vram = Vram::new();
        vram.bank_bytes_mut(VramBank::A).fill(0xA5);
        vram.set_bank_control(VramBank::A, 0x81);

        let mut bytes = [0; 4];
        vram.read_window(VramWindow::MainBg, 0, &mut bytes).unwrap();
        assert_eq!(bytes, [0xA5; 4]);
        vram.read_window(VramWindow::MainBg, 0x80000, &mut bytes)
            .unwrap();
        assert_eq!(bytes, [0xA5; 4]);
    }

    #[test]
    fn maps_the_main_bg_offset_from_vramcnt() {
        let mut vram = Vram::new();
        vram.bank_bytes_mut(VramBank::B).fill(0xB6);
        vram.set_bank_control(VramBank::B, 0x91);

        let mut bytes = [0; 4];
        vram.read_window(VramWindow::MainBg, 0x40000, &mut bytes)
            .unwrap();
        assert_eq!(bytes, [0xB6; 4]);
        vram.read_window(VramWindow::MainBg, 0, &mut bytes).unwrap();
        assert_eq!(bytes, [0; 4]);
    }

    #[test]
    fn maps_texture_and_extended_palette_slots() {
        let mut vram = Vram::new();
        vram.bank_bytes_mut(VramBank::A).fill(0x3A);
        vram.bank_bytes_mut(VramBank::F).fill(0x6F);
        vram.set_bank_control(VramBank::A, 0x8B);
        vram.set_bank_control(VramBank::F, 0x8B);

        let mut bytes = [0; 8];
        vram.read_slot(VramSlot::Texture, 0x20000, &mut bytes)
            .unwrap();
        assert_eq!(bytes, [0x3A; 8]);
        vram.read_slot(VramSlot::TexturePalette, 0x4000, &mut bytes)
            .unwrap();
        assert_eq!(bytes, [0x6F; 8]);
    }

    #[test]
    fn maps_sub_engine_bg_and_sub_obj() {
        let mut vram = Vram::new();
        vram.bank_bytes_mut(VramBank::H).fill(0x48);
        vram.bank_bytes_mut(VramBank::I).fill(0x49);
        vram.set_bank_control(VramBank::H, 0x81);
        vram.set_bank_control(VramBank::I, 0x82);

        let mut bytes = [0; 8];
        vram.read_window(VramWindow::SubBg, 0, &mut bytes).unwrap();
        assert_eq!(bytes, [0x48; 8]);
        vram.read_window(VramWindow::SubObj, 0, &mut bytes).unwrap();
        assert_eq!(bytes, [0x49; 8]);
    }

    #[test]
    fn first_bank_wins_when_multiple_banks_map_to_the_same_window() {
        let mut vram = Vram::new();
        vram.bank_bytes_mut(VramBank::A).fill(0xA1);
        vram.bank_bytes_mut(VramBank::B).fill(0xB2);
        vram.set_bank_controls([0x81, 0x81, 0, 0, 0, 0, 0, 0, 0]);

        let mut bytes = [0; 8];
        vram.read_window(VramWindow::MainBg, 0, &mut bytes).unwrap();
        assert_eq!(bytes, [0xA1; 8]);
    }

    #[test]
    fn disabled_banks_read_zero_and_unmapped_writes_are_ignored() {
        let mut vram = Vram::new();
        vram.bank_bytes_mut(VramBank::A).fill(0xAA);
        vram.write_window(VramWindow::MainBg, 0, &[0x55; 8])
            .unwrap();
        let mut bytes = [0xFF; 8];
        vram.read_window(VramWindow::MainBg, 0, &mut bytes).unwrap();
        assert_eq!(bytes, [0; 8]);
    }

    #[test]
    fn writes_through_cpu_windows_change_the_physical_bank() {
        let mut vram = Vram::new();
        vram.set_bank_control(VramBank::C, 0x81);
        vram.write_window(VramWindow::MainBg, 0, &[1, 2, 3, 4])
            .unwrap();
        assert_eq!(&vram.bank_bytes(VramBank::C)[..4], &[1, 2, 3, 4]);
    }

    #[test]
    fn lcdc_window_uses_the_physical_bank_order() {
        let mut vram = Vram::new();
        vram.bank_bytes_mut(VramBank::E).fill(0xEE);
        vram.set_bank_control(VramBank::E, 0x80);
        let mut bytes = [0; 4];
        vram.read_window(VramWindow::Lcdc, VramBank::E.physical_offset(), &mut bytes)
            .unwrap();
        assert_eq!(bytes, [0xEE; 4]);
    }

    #[test]
    fn rejects_reads_and_writes_outside_the_selected_space() {
        let mut vram = Vram::new();
        let error = vram
            .read_slot(VramSlot::Texture, VramSlot::Texture.size(), &mut [0; 1])
            .unwrap_err();
        assert_eq!(
            error,
            VramError::OutOfRange {
                capacity: 0x80000,
                offset: 0x80000,
                length: 1,
            }
        );
        assert!(
            vram.write_window(VramWindow::MainBg, usize::MAX, &[1])
                .is_err()
        );
    }
}
