//! Registradores de display 2D, palette RAM e OAM do Nintendo DS.
//!
//! Backing host independente do renderer. Mantém os bytes guest consumidos
//! pelos construtores BG/OBJ e publica o estado temporal de DISPSTAT/VCOUNT.

use core::ptr::NonNull;
use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Bits de status de DISPSTAT, atualizados pelo relógio de scanlines.
pub const DISPSTAT_VBLANK_STATUS: u16 = 1 << 0;
/// Indica que o mecanismo de vídeo está na região HBlank.
pub const DISPSTAT_HBLANK_STATUS: u16 = 1 << 1;
/// Indica que VCOUNT corresponde ao valor de comparação LYC.
pub const DISPSTAT_VCOUNT_MATCH_STATUS: u16 = 1 << 2;
/// Habilitação das interrupções DISPSTAT do engine principal.
pub const DISPSTAT_VBLANK_IRQ_ENABLE: u16 = 1 << 3;
/// Habilita a IRQ gerada na entrada da região HBlank.
pub const DISPSTAT_HBLANK_IRQ_ENABLE: u16 = 1 << 4;
/// Habilita a IRQ gerada quando VCOUNT passa a corresponder ao LYC.
pub const DISPSTAT_VCOUNT_IRQ_ENABLE: u16 = 1 << 5;
/// Endereços relativos dos registradores temporais no bloco principal.
const DISPSTAT_OFFSET: usize = 0x04;
const DISPSTAT_HIGH_OFFSET: usize = DISPSTAT_OFFSET + 1;
const VCOUNT_OFFSET: usize = 0x06;
const VCOUNT_HIGH_OFFSET: usize = VCOUNT_OFFSET + 1;
/// Ciclos do clock DS por scanline: 355 dots x 6 ciclos.
pub const DS_CYCLES_PER_SCANLINE: u16 = 2_130;
/// Início do status/IRQ HBlank observado no DISPSTAT do ARM9.
pub const DS_HBLANK_STATUS_START_CYCLE: u16 = 1_606;
/// Linhas totais por frame, incluindo VBlank.
pub const DS_SCANLINES_PER_FRAME: u16 = 263;
/// Máscara de nove bits usada por VCOUNT e pelo comparador LYC.
pub const DS_VCOUNT_MASK: u16 = 0x01FF;

/// Eventos de borda detectados ao atualizar o estado da tela.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DsDisplayTimingEvents {
    /// A tela entrou na região VBlank (linha 192).
    pub vblank_started: bool,
    /// O DISPSTAT entrou no período HBlank conforme o clock do registrador.
    pub hblank_started: bool,
    /// VCOUNT passou a corresponder ao valor LYC de DISPSTAT.
    pub vcount_match_started: bool,
    /// DISPSTAT habilitava IRQ VBlank nesta borda.
    pub vblank_irq_requested: bool,
    /// DISPSTAT habilitava IRQ HBlank nesta borda.
    pub hblank_irq_requested: bool,
    /// DISPSTAT habilitava IRQ VCount nesta borda.
    pub vcount_irq_requested: bool,
}

/// Coordenadas inválidas ao publicar o estado temporal do display.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DsDisplayTimingError {
    /// A linha deve estar no intervalo 0..263.
    ScanlineOutOfRange(u16),
    /// O dot deve estar no intervalo 0..355.
    DotOutOfRange(u16),
    /// O ciclo dentro da scanline deve estar no intervalo 0..2130.
    CycleOutOfRange(u16),
    /// A amostra temporal não pode regredir.
    ScanlinePositionRegressed,
}

impl Display for DsDisplayTimingError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::ScanlineOutOfRange(line) => {
                write!(formatter, "VCOUNT fora do intervalo DS: {line}")
            }
            Self::DotOutOfRange(dot) => {
                write!(formatter, "dot horizontal fora do intervalo DS: {dot}")
            }
            Self::CycleOutOfRange(cycle) => {
                write!(formatter, "ciclo horizontal fora do intervalo DS: {cycle}")
            }
            Self::ScanlinePositionRegressed => {
                formatter.write_str("posição temporal do display regrediu")
            }
        }
    }
}

impl Error for DsDisplayTimingError {}

/// Base dos registradores do engine principal.
pub const DISPLAY_MAIN_REGISTERS_BASE: u32 = 0x0400_0000;
/// Base dos registradores do engine secundário.
pub const DISPLAY_SUB_REGISTERS_BASE: u32 = 0x0400_1000;
/// Tamanho de cada janela de registradores 2D.
pub const DISPLAY_REGISTER_WINDOW_BYTES: usize = 0x70;
/// Endereço guest do registro POWCNT1, fora das duas janelas 2D.
pub const DISPLAY_POWER_CONTROL_ADDRESS: u32 = 0x0400_0304;
/// Base guest da palette RAM.
pub const DS_PALETTE_RAM_BASE: u32 = 0x0500_0000;
/// Tamanho físico combinado da palette RAM.
pub const DS_PALETTE_RAM_BYTES: usize = 0x800;
/// Janela guest de espelhamento da palette RAM.
pub const DS_PALETTE_MIRROR_WINDOW_BYTES: usize = 0x0100_0000;
/// Base guest da OAM.
pub const DS_OAM_BASE: u32 = 0x0700_0000;
/// Tamanho físico combinado das duas OAMs.
pub const DS_OAM_BYTES: usize = 0x800;
/// Janela guest de espelhamento da OAM.
pub const DS_OAM_MIRROR_WINDOW_BYTES: usize = 0x0100_0000;

/// Snapshot imutável do estado gráfico guest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DsDisplayMemorySnapshot {
    main_registers: [u8; DISPLAY_REGISTER_WINDOW_BYTES],
    sub_registers: [u8; DISPLAY_REGISTER_WINDOW_BYTES],
    palette_ram: [u8; DS_PALETTE_RAM_BYTES],
    oam: [u8; DS_OAM_BYTES],
    power_control: [u8; 2],
    generation: u64,
}

impl DsDisplayMemorySnapshot {
    /// Registradores do engine principal, começando em DISPCNT.
    #[must_use]
    pub const fn main_registers(&self) -> &[u8; DISPLAY_REGISTER_WINDOW_BYTES] {
        &self.main_registers
    }

    /// Registradores do engine secundário, começando em DISPCNT.
    #[must_use]
    pub const fn sub_registers(&self) -> &[u8; DISPLAY_REGISTER_WINDOW_BYTES] {
        &self.sub_registers
    }

    /// Palette RAM: main BG, main OBJ, sub BG, sub OBJ.
    #[must_use]
    pub const fn palette_ram(&self) -> &[u8; DS_PALETTE_RAM_BYTES] {
        &self.palette_ram
    }

    /// OAM: 1 KiB do engine principal e 1 KiB do secundário.
    #[must_use]
    pub const fn oam(&self) -> &[u8; DS_OAM_BYTES] {
        &self.oam
    }

    /// POWCNT1, incluindo a seleção do engine principal na tela superior.
    #[must_use]
    pub const fn power_control(&self) -> &[u8; 2] {
        &self.power_control
    }

    /// Geração incrementada quando qualquer backing muda.
    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.generation
    }
}

/// Backing compartilhado de registradores 2D, palette RAM e OAM.
///
/// O dispatcher MMIO é responsável por permissões por processador. Este tipo
/// valida limites, mantém espelhos e publica snapshots para o renderer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DsDisplayMemory {
    main_registers: [u8; DISPLAY_REGISTER_WINDOW_BYTES],
    sub_registers: [u8; DISPLAY_REGISTER_WINDOW_BYTES],
    palette_ram: [u8; DS_PALETTE_RAM_BYTES],
    oam: [u8; DS_OAM_BYTES],
    power_control: [u8; 2],
    generation: u64,
    pending_vcount_write: Option<u16>,
    last_scanline_index: Option<u128>,
    last_timing_cycle: Option<u128>,
}

/// Resultado agregado do avanço do contador de vídeo sobre scanlines não observadas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ScanlineCounterAdvance {
    vcount: u16,
    vblank: bool,
    vblank_started: bool,
    vcount_match_started: bool,
}

/// Próximo valor físico de VCOUNT após uma borda de scanline.
const fn next_scanline_vcount(vcount: u16) -> u16 {
    if vcount == 262 {
        0
    } else {
        vcount.wrapping_add(1) & DS_VCOUNT_MASK
    }
}

/// Distância positiva até a primeira transição que produz `target`.
///
/// O contador físico percorre 0..262. Valores guest sincronizados fora desse
/// intervalo avançam até 511 e então retornam a zero.
fn scanline_steps_to_vcount(start: u16, target: u16) -> Option<u128> {
    if start <= 262 {
        if target > 262 {
            return None;
        }
        let distance = (u32::from(target) + 263 - u32::from(start)) % 263;
        Some(u128::from(if distance == 0 { 263 } else { distance }))
    } else if target > 262 {
        if target > start {
            Some(u128::from(target - start))
        } else {
            None
        }
    } else {
        Some(u128::from(512 - start + target))
    }
}

/// Última posição (1-based) em que o contador alcança `target` nos próximos
/// `transitions` avanços, sem iterar sobre cada scanline.
fn last_scanline_vcount_hit(start: u16, target: u16, transitions: u128) -> Option<u128> {
    let first = scanline_steps_to_vcount(start, target)?;
    if first > transitions {
        return None;
    }
    if target > 262 {
        return Some(first);
    }
    Some(first + ((transitions - first) / 263) * 263)
}

/// Avança VCOUNT em tempo constante, preservando os dois trechos de contagem.
fn advance_scanline_vcount(start: u16, transitions: u128) -> u16 {
    if start <= 262 {
        return ((u128::from(start) + transitions % 263) % 263) as u16;
    }

    let steps_to_zero = u128::from(512 - start);
    if transitions < steps_to_zero {
        start + transitions as u16
    } else {
        ((transitions - steps_to_zero) % 263) as u16
    }
}

/// Resume as mesmas bordas que o avanço sequencial, em custo independente do
/// número de scanlines perdidas pelo host.
fn advance_scanline_counters(
    start_vcount: u16,
    pending_write: Option<u16>,
    transitions: u128,
    compare: u16,
    initial_vblank: bool,
) -> ScanlineCounterAdvance {
    if transitions == 0 {
        return ScanlineCounterAdvance {
            vcount: start_vcount,
            vblank: initial_vblank,
            vblank_started: false,
            vcount_match_started: false,
        };
    }

    // O hardware avalia a borda de VBlank no contador incrementado antes de
    // aplicar a escrita guest sincronizada para esta scanline.
    let first_incremented = next_scanline_vcount(start_vcount);
    let mut vblank = initial_vblank;
    let mut vblank_started = false;
    if first_incremented == 192 {
        vblank = true;
        vblank_started = true;
    } else if first_incremented == 262 {
        vblank = false;
    }

    let vcount = pending_write.unwrap_or(first_incremented);
    let mut vcount_match_started = vcount == compare;
    let remaining = transitions - 1;

    if remaining != 0 {
        let last_vblank_start = last_scanline_vcount_hit(vcount, 192, remaining);
        let last_vblank_end = last_scanline_vcount_hit(vcount, 262, remaining);
        vblank_started |= last_vblank_start.is_some();

        match (last_vblank_start, last_vblank_end) {
            (Some(start), Some(end)) if start > end => vblank = true,
            (Some(_), Some(_)) => vblank = false,
            (Some(_), None) => vblank = true,
            (None, Some(_)) => vblank = false,
            (None, None) => {}
        }

        vcount_match_started |= last_scanline_vcount_hit(vcount, compare, remaining).is_some();
    }

    ScanlineCounterAdvance {
        vcount: advance_scanline_vcount(vcount, remaining),
        vblank,
        vblank_started,
        vcount_match_started,
    }
}

impl Default for DsDisplayMemory {
    fn default() -> Self {
        Self::new()
    }
}

impl DsDisplayMemory {
    /// Cria todos os backings zerados.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            main_registers: [0; DISPLAY_REGISTER_WINDOW_BYTES],
            sub_registers: [0; DISPLAY_REGISTER_WINDOW_BYTES],
            palette_ram: [0; DS_PALETTE_RAM_BYTES],
            oam: [0; DS_OAM_BYTES],
            power_control: [0; 2],
            generation: 0,
            pending_vcount_write: None,
            last_scanline_index: None,
            last_timing_cycle: None,
        }
    }

    /// Captura uma cópia do estado mantido pelo serviço.
    #[must_use]
    pub const fn snapshot(&self) -> DsDisplayMemorySnapshot {
        DsDisplayMemorySnapshot {
            main_registers: self.main_registers,
            sub_registers: self.sub_registers,
            palette_ram: self.palette_ram,
            oam: self.oam,
            power_control: self.power_control,
            generation: self.generation,
        }
    }

    /// Geração atual dos dados gráficos.
    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    /// Indica se um acesso toca uma janela administrada por este serviço.
    ///
    /// Intervalos parcialmente sobrepostos também retornam true, permitindo
    /// que o dispatcher os rejeite em vez de encaminhá-los à RAM genérica.
    #[must_use]
    pub fn overlaps_guest_access(&self, address: u32, length: usize) -> bool {
        overlaps_window(
            address,
            length,
            DISPLAY_MAIN_REGISTERS_BASE,
            DISPLAY_REGISTER_WINDOW_BYTES,
        ) || overlaps_window(
            address,
            length,
            DISPLAY_SUB_REGISTERS_BASE,
            DISPLAY_REGISTER_WINDOW_BYTES,
        ) || overlaps_window(
            address,
            length,
            DS_PALETTE_RAM_BASE,
            DS_PALETTE_MIRROR_WINDOW_BYTES,
        ) || overlaps_window(address, length, DS_OAM_BASE, DS_OAM_MIRROR_WINDOW_BYTES)
            || overlaps_window(address, length, DISPLAY_POWER_CONTROL_ADDRESS, 2)
    }

    /// Lê registradores, palette RAM ou OAM; false significa intervalo inválido.
    pub fn read_guest(&self, address: u32, output: &mut [u8]) -> bool {
        if let Some(offset) = range_offset(
            address,
            output.len(),
            DISPLAY_MAIN_REGISTERS_BASE,
            DISPLAY_REGISTER_WINDOW_BYTES,
        ) {
            output.copy_from_slice(&self.main_registers[offset..offset + output.len()]);
            return true;
        }
        if let Some(offset) = range_offset(
            address,
            output.len(),
            DISPLAY_SUB_REGISTERS_BASE,
            DISPLAY_REGISTER_WINDOW_BYTES,
        ) {
            output.copy_from_slice(&self.sub_registers[offset..offset + output.len()]);
            return true;
        }
        if let Some(offset) = range_offset(
            address,
            output.len(),
            DS_PALETTE_RAM_BASE,
            DS_PALETTE_MIRROR_WINDOW_BYTES,
        ) {
            read_mirrored(&self.palette_ram, offset, output);
            return true;
        }
        if let Some(offset) = range_offset(
            address,
            output.len(),
            DS_OAM_BASE,
            DS_OAM_MIRROR_WINDOW_BYTES,
        ) {
            read_mirrored(&self.oam, offset, output);
            return true;
        }
        if let Some(offset) = range_offset(address, output.len(), DISPLAY_POWER_CONTROL_ADDRESS, 2)
        {
            output.copy_from_slice(&self.power_control[offset..offset + output.len()]);
            return true;
        }
        false
    }

    /// Escreve registradores, palette RAM ou OAM; false significa intervalo inválido.
    pub fn write_guest(&mut self, address: u32, input: &[u8]) -> bool {
        if let Some(offset) = range_offset(
            address,
            input.len(),
            DISPLAY_MAIN_REGISTERS_BASE,
            DISPLAY_REGISTER_WINDOW_BYTES,
        ) {
            if write_main_register_bytes(
                &mut self.main_registers,
                &mut self.pending_vcount_write,
                offset,
                input,
            ) {
                self.bump_generation();
            }
            return true;
        }
        if let Some(offset) = range_offset(
            address,
            input.len(),
            DISPLAY_SUB_REGISTERS_BASE,
            DISPLAY_REGISTER_WINDOW_BYTES,
        ) {
            let target = &mut self.sub_registers[offset..offset + input.len()];
            if target != input {
                target.copy_from_slice(input);
                self.bump_generation();
            }
            return true;
        }
        if let Some(offset) = range_offset(
            address,
            input.len(),
            DS_PALETTE_RAM_BASE,
            DS_PALETTE_MIRROR_WINDOW_BYTES,
        ) {
            if write_mirrored(&mut self.palette_ram, offset, input) {
                self.bump_generation();
            }
            return true;
        }
        if let Some(offset) = range_offset(
            address,
            input.len(),
            DS_OAM_BASE,
            DS_OAM_MIRROR_WINDOW_BYTES,
        ) {
            if write_mirrored(&mut self.oam, offset, input) {
                self.bump_generation();
            }
            return true;
        }
        if let Some(offset) = range_offset(address, input.len(), DISPLAY_POWER_CONTROL_ADDRESS, 2) {
            let target = &mut self.power_control[offset..offset + input.len()];
            if target != input {
                target.copy_from_slice(input);
                self.bump_generation();
            }
            return true;
        }
        false
    }

    /// Publica DISPSTAT/VCOUNT para uma amostra sub-scanline do clock DS.
    ///
    /// `frame` e `line` identificam a scanline física; `cycle_in_line`
    /// aceita 0..2129. O VCOUNT guest acompanha o contador físico, mas uma
    /// escrita MMIO pendente é aplicada no próximo início de scanline, como
    /// no mecanismo de sincronização de consoles DS.
    ///
    /// O status HBlank de DISPSTAT começa no ciclo 1606, após os 1536 ciclos
    /// correspondentes aos 256 dots visíveis. O VBlank de DISPSTAT é acionado
    /// ao alcançar VCOUNT 192 e limpo ao alcançar VCOUNT 262.
    pub fn update_scanline_timing_at_cycle(
        &mut self,
        frame: u64,
        line: u16,
        cycle_in_line: u16,
    ) -> Result<DsDisplayTimingEvents, DsDisplayTimingError> {
        if line >= DS_SCANLINES_PER_FRAME {
            return Err(DsDisplayTimingError::ScanlineOutOfRange(line));
        }
        if cycle_in_line >= DS_CYCLES_PER_SCANLINE {
            return Err(DsDisplayTimingError::CycleOutOfRange(cycle_in_line));
        }

        let scanline_index =
            u128::from(frame) * u128::from(DS_SCANLINES_PER_FRAME) + u128::from(line);
        let timing_cycle =
            scanline_index * u128::from(DS_CYCLES_PER_SCANLINE) + u128::from(cycle_in_line);
        if self
            .last_scanline_index
            .is_some_and(|previous| scanline_index < previous)
            || self
                .last_timing_cycle
                .is_some_and(|previous| timing_cycle < previous)
        {
            return Err(DsDisplayTimingError::ScanlinePositionRegressed);
        }

        let old_dispstat = u16::from_le_bytes([
            self.main_registers[DISPSTAT_OFFSET],
            self.main_registers[DISPSTAT_HIGH_OFFSET],
        ]);
        let old_vblank = old_dispstat & DISPSTAT_VBLANK_STATUS != 0;
        let old_hblank = old_dispstat & DISPSTAT_HBLANK_STATUS != 0;
        let old_vcount_match = old_dispstat & DISPSTAT_VCOUNT_MATCH_STATUS != 0;
        let compare = ((old_dispstat >> 8) & 0x00FF) | ((old_dispstat & 0x0080) << 1);
        let old_vcount = u16::from_le_bytes([
            self.main_registers[VCOUNT_OFFSET],
            self.main_registers[VCOUNT_HIGH_OFFSET],
        ]) & DS_VCOUNT_MASK;

        let (vcount, vblank, vblank_started, mut vcount_match_started) =
            match self.last_scanline_index {
                None => {
                    let vcount = line & DS_VCOUNT_MASK;
                    let vblank = (192..262).contains(&vcount);
                    let vblank_started = vcount == 192;
                    let vcount_match_started = vcount == compare && !old_vcount_match;
                    (vcount, vblank, vblank_started, vcount_match_started)
                }
                Some(previous_index) => {
                    let transitions = scanline_index - previous_index;
                    let pending_write = if transitions != 0 {
                        self.pending_vcount_write.take()
                    } else {
                        None
                    };
                    let advanced = advance_scanline_counters(
                        old_vcount,
                        pending_write,
                        transitions,
                        compare,
                        old_vblank,
                    );
                    (
                        advanced.vcount,
                        advanced.vblank,
                        advanced.vblank_started,
                        advanced.vcount_match_started,
                    )
                }
            };

        // DISPSTAT.VCOUNT_MATCH é um estado de nível, enquanto o pedido de IRQ
        // é uma borda. Reavaliar o nível também permite alterações de LYC.
        let vcount_match = vcount == compare;
        if vcount_match && !old_vcount_match {
            vcount_match_started = true;
        }

        let hblank = cycle_in_line >= DS_HBLANK_STATUS_START_CYCLE;
        let hblank_crossed = self.last_timing_cycle.is_some_and(|previous| {
            let previous_line = previous / u128::from(DS_CYCLES_PER_SCANLINE);
            let previous_cycle = previous % u128::from(DS_CYCLES_PER_SCANLINE);
            let next_edge = previous_line * u128::from(DS_CYCLES_PER_SCANLINE)
                + u128::from(DS_HBLANK_STATUS_START_CYCLE);
            let next_edge = if next_edge > previous {
                next_edge
            } else {
                next_edge + u128::from(DS_CYCLES_PER_SCANLINE)
            };
            next_edge <= timing_cycle
                && timing_cycle > previous
                && (previous_cycle < u128::from(DS_HBLANK_STATUS_START_CYCLE)
                    || previous_line < scanline_index)
        });
        let hblank_started = (!old_hblank && hblank) || hblank_crossed;

        let mut next_dispstat = old_dispstat & !0x0047;
        if vblank {
            next_dispstat |= DISPSTAT_VBLANK_STATUS;
        }
        if hblank {
            next_dispstat |= DISPSTAT_HBLANK_STATUS;
        }
        if vcount_match {
            next_dispstat |= DISPSTAT_VCOUNT_MATCH_STATUS;
        }

        let mut changed = false;
        if old_dispstat != next_dispstat {
            self.main_registers[DISPSTAT_OFFSET..DISPSTAT_OFFSET + 2]
                .copy_from_slice(&next_dispstat.to_le_bytes());
            changed = true;
        }
        if old_vcount != vcount {
            self.main_registers[VCOUNT_OFFSET..VCOUNT_OFFSET + 2]
                .copy_from_slice(&vcount.to_le_bytes());
            changed = true;
        }
        self.last_scanline_index = Some(scanline_index);
        self.last_timing_cycle = Some(timing_cycle);
        if changed {
            self.bump_generation();
        }

        Ok(DsDisplayTimingEvents {
            vblank_started,
            hblank_started,
            vcount_match_started,
            vblank_irq_requested: vblank_started && next_dispstat & DISPSTAT_VBLANK_IRQ_ENABLE != 0,
            hblank_irq_requested: hblank_started && next_dispstat & DISPSTAT_HBLANK_IRQ_ENABLE != 0,
            vcount_irq_requested: vcount_match_started
                && next_dispstat & DISPSTAT_VCOUNT_IRQ_ENABLE != 0,
        })
    }

    /// Compatibilidade para testes/chamadores que só conhecem dots inteiros.
    ///
    /// Use `update_scanline_timing_at_cycle` para temporização sub-dot exata.
    pub fn update_scanline_timing(
        &mut self,
        line: u16,
        dot: u16,
    ) -> Result<DsDisplayTimingEvents, DsDisplayTimingError> {
        if dot >= 355 {
            return Err(DsDisplayTimingError::DotOutOfRange(dot));
        }
        let previous_frame = self
            .last_scanline_index
            .map(|index| {
                u64::try_from(index / u128::from(DS_SCANLINES_PER_FRAME)).unwrap_or(u64::MAX)
            })
            .unwrap_or(0);
        let previous_line = self
            .last_scanline_index
            .map(|index| (index % u128::from(DS_SCANLINES_PER_FRAME)) as u16);
        let frame =
            previous_frame.saturating_add(u64::from(previous_line.is_some_and(|last| line < last)));
        self.update_scanline_timing_at_cycle(frame, line, dot * 6)
    }

    /// Resolve palette RAM ou OAM para seu backing físico contíguo.
    ///
    /// A janela de registradores 2D nunca é exposta por ponteiro, pois seus
    /// acessos precisam passar pelo dispatcher MMIO. Espelhos de palette/OAM
    /// são aceitos somente quando o intervalo físico solicitado não cruza o
    /// fim do backing que está sendo espelhado.
    pub fn resolve_data_host_pointer(
        &mut self,
        address: u32,
        access_size: usize,
        required_alignment: usize,
    ) -> Option<NonNull<u8>> {
        if let Some(pointer) = resolve_mirrored_host_pointer(
            &mut self.palette_ram,
            address,
            access_size,
            required_alignment,
            DS_PALETTE_RAM_BASE,
            DS_PALETTE_MIRROR_WINDOW_BYTES,
        ) {
            self.bump_generation();
            return Some(pointer);
        }

        if let Some(pointer) = resolve_mirrored_host_pointer(
            &mut self.oam,
            address,
            access_size,
            required_alignment,
            DS_OAM_BASE,
            DS_OAM_MIRROR_WINDOW_BYTES,
        ) {
            self.bump_generation();
            return Some(pointer);
        }

        None
    }

    fn bump_generation(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }
}

/// Aplica escritas guest à janela principal sem permitir alterações aos
/// bits de status de DISPSTAT. VCOUNT aceita somente seus nove bits físicos.
fn write_main_register_bytes(
    registers: &mut [u8],
    pending_vcount_write: &mut Option<u16>,
    offset: usize,
    input: &[u8],
) -> bool {
    let physical_vcount =
        u16::from_le_bytes([registers[VCOUNT_OFFSET], registers[VCOUNT_HIGH_OFFSET]])
            & DS_VCOUNT_MASK;
    let current_vcount = (*pending_vcount_write).unwrap_or(physical_vcount);
    let mut next_vcount = current_vcount;
    let mut vcount_touched = false;
    let mut changed = false;

    for (index, value) in input.iter().copied().enumerate() {
        let register_offset = offset + index;
        let old = registers[register_offset];
        let next = match register_offset {
            // Os três bits de status e o bit reservado não são graváveis.
            DISPSTAT_OFFSET => (old & !0xB8) | (value & 0xB8),
            DISPSTAT_HIGH_OFFSET => value,
            VCOUNT_OFFSET => {
                next_vcount = (next_vcount & 0xFF00) | u16::from(value);
                vcount_touched = true;
                old
            }
            VCOUNT_HIGH_OFFSET => {
                next_vcount = (next_vcount & 0x00FF) | (u16::from(value & 0x01) << 8);
                vcount_touched = true;
                old
            }
            _ => value,
        };
        if old != next {
            registers[register_offset] = next;
            changed = true;
        }
    }

    if vcount_touched {
        let next_vcount = next_vcount & DS_VCOUNT_MASK;
        // Hardware synchronization writes are accepted only while both the
        // current and requested counters are inside the documented 202..212
        // interval. Other writes leave the physical counter untouched.
        if (202..=212).contains(&physical_vcount)
            && (202..=212).contains(&next_vcount)
            && *pending_vcount_write != Some(next_vcount)
        {
            *pending_vcount_write = Some(next_vcount);
            changed = true;
        }
    }

    changed
}

fn resolve_mirrored_host_pointer(
    backing: &mut [u8],
    address: u32,
    access_size: usize,
    required_alignment: usize,
    base: u32,
    mirror_window: usize,
) -> Option<NonNull<u8>> {
    if access_size == 0 || !required_alignment.is_power_of_two() {
        return None;
    }

    let relative = usize::try_from(address.checked_sub(base)?).ok()?;
    if relative >= mirror_window {
        return None;
    }

    let offset = relative % backing.len();
    let end = offset.checked_add(access_size)?;
    if end > backing.len() || !(address as usize).is_multiple_of(required_alignment) {
        return None;
    }

    let pointer = backing.as_mut_ptr().wrapping_add(offset);
    if !(pointer as usize).is_multiple_of(required_alignment) {
        return None;
    }

    NonNull::new(pointer)
}

fn range_offset(address: u32, length: usize, base: u32, size: usize) -> Option<usize> {
    let offset = usize::try_from(address.checked_sub(base)?).ok()?;
    let end = offset.checked_add(length)?;
    (end <= size).then_some(offset)
}

fn overlaps_window(address: u32, length: usize, base: u32, size: usize) -> bool {
    if length == 0 {
        return false;
    }
    let Ok(length) = u64::try_from(length) else {
        return true;
    };
    let start = u64::from(address);
    let end = start.saturating_add(length);
    let window_start = u64::from(base);
    let window_end = window_start + size as u64;
    start < window_end && window_start < end
}

fn read_mirrored(source: &[u8], offset: usize, output: &mut [u8]) {
    let mut index = offset % source.len();
    for byte in output {
        *byte = source[index];
        index += 1;
        if index == source.len() {
            index = 0;
        }
    }
}

fn write_mirrored(destination: &mut [u8], offset: usize, input: &[u8]) -> bool {
    let mut index = offset % destination.len();
    let mut changed = false;
    for &byte in input {
        if destination[index] != byte {
            destination[index] = byte;
            changed = true;
        }
        index += 1;
        if index == destination.len() {
            index = 0;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::{
        DISPLAY_MAIN_REGISTERS_BASE, DISPLAY_POWER_CONTROL_ADDRESS, DISPLAY_REGISTER_WINDOW_BYTES,
        DISPLAY_SUB_REGISTERS_BASE, DS_OAM_BASE, DS_OAM_BYTES, DS_PALETTE_RAM_BASE,
        DS_PALETTE_RAM_BYTES, DsDisplayMemory,
    };

    #[test]
    fn main_and_sub_register_windows_are_independent() {
        let mut memory = DsDisplayMemory::new();
        assert!(memory.write_guest(DISPLAY_MAIN_REGISTERS_BASE, &[0x11, 0x22, 0x33, 0x44]));
        assert!(memory.write_guest(DISPLAY_SUB_REGISTERS_BASE, &[0xAA, 0xBB, 0xCC, 0xDD]));
        let snapshot = memory.snapshot();
        assert_eq!(&snapshot.main_registers()[..4], &[0x11, 0x22, 0x33, 0x44]);
        assert_eq!(&snapshot.sub_registers()[..4], &[0xAA, 0xBB, 0xCC, 0xDD]);
    }

    #[test]
    fn palette_ram_and_oam_wrap_at_two_kibibytes() {
        let mut memory = DsDisplayMemory::new();
        assert!(memory.write_guest(
            DS_PALETTE_RAM_BASE + DS_PALETTE_RAM_BYTES as u32 - 1,
            &[0x12, 0x34]
        ));
        assert!(memory.write_guest(DS_OAM_BASE + DS_OAM_BYTES as u32 - 1, &[0x56, 0x78]));
        let snapshot = memory.snapshot();
        assert_eq!(snapshot.palette_ram()[0], 0x34);
        assert_eq!(snapshot.palette_ram()[DS_PALETTE_RAM_BYTES - 1], 0x12);
        assert_eq!(snapshot.oam()[0], 0x78);
        assert_eq!(snapshot.oam()[DS_OAM_BYTES - 1], 0x56);
    }

    #[test]
    fn rejects_register_access_crossing_window_end() {
        let mut memory = DsDisplayMemory::new();
        let last = DISPLAY_MAIN_REGISTERS_BASE + DISPLAY_REGISTER_WINDOW_BYTES as u32 - 1;
        assert!(memory.overlaps_guest_access(last, 2));
        assert!(!memory.write_guest(last, &[1, 2]));
        assert_eq!(memory.generation(), 0);
    }

    #[test]
    fn scanline_counter_catch_up_matches_the_sequential_hardware_model() {
        use super::advance_scanline_counters;

        fn reference(
            start: u16,
            pending_write: Option<u16>,
            transitions: u128,
            compare: u16,
            initial_vblank: bool,
        ) -> (u16, bool, bool, bool) {
            let mut vcount = start;
            let mut vblank = initial_vblank;
            let mut vblank_started = false;
            let mut vcount_match_started = false;
            for step in 0..transitions {
                let incremented = if vcount == 262 {
                    0
                } else {
                    vcount.wrapping_add(1) & super::DS_VCOUNT_MASK
                };
                if incremented == 192 {
                    vblank = true;
                    vblank_started = true;
                } else if incremented == 262 {
                    vblank = false;
                }
                vcount = if step == 0 {
                    pending_write.unwrap_or(incremented)
                } else {
                    incremented
                };
                if vcount == compare {
                    vcount_match_started = true;
                }
            }
            (vcount, vblank, vblank_started, vcount_match_started)
        }

        let starts = [0, 1, 41, 191, 192, 193, 260, 261, 262, 263, 264, 510, 511];
        let compares = [0, 1, 42, 191, 192, 260, 262, 263, 511];
        let writes = [
            None,
            Some(0),
            Some(192),
            Some(210),
            Some(262),
            Some(263),
            Some(511),
        ];
        let steps = [0, 1, 2, 3, 191, 192, 261, 262, 263, 264, 511, 512, 1_024];

        for start in starts {
            for compare in compares {
                for pending_write in writes {
                    for transitions in steps {
                        for initial_vblank in [false, true] {
                            let expected = reference(
                                start,
                                pending_write,
                                transitions,
                                compare,
                                initial_vblank,
                            );
                            let actual = advance_scanline_counters(
                                start,
                                pending_write,
                                transitions,
                                compare,
                                initial_vblank,
                            );
                            assert_eq!(
                                (
                                    actual.vcount,
                                    actual.vblank,
                                    actual.vblank_started,
                                    actual.vcount_match_started,
                                ),
                                expected,
                                "start={start}, compare={compare}, pending={pending_write:?}, transitions={transitions}, vblank={initial_vblank}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn scanline_counter_catch_up_handles_extreme_elapsed_intervals_in_constant_time() {
        use super::{DS_VCOUNT_MASK, advance_scanline_counters};

        let transitions = 1_000_000_000_000_000_u128;
        let actual = advance_scanline_counters(510, Some(211), transitions, 260, false);
        let remaining = transitions - 1;
        let expected_vcount = ((211_u128 + remaining % 263) % 263) as u16;
        assert_eq!(actual.vcount, expected_vcount);
        assert!(actual.vblank_started);
        assert_eq!(actual.vcount, actual.vcount & DS_VCOUNT_MASK);
    }

    #[test]
    fn scanline_timing_updates_dispstat_vcount_and_edge_irqs() {
        use super::{
            DISPSTAT_HBLANK_IRQ_ENABLE, DISPSTAT_HBLANK_STATUS, DISPSTAT_VCOUNT_IRQ_ENABLE,
            DISPSTAT_VCOUNT_MATCH_STATUS, DsDisplayTimingEvents,
        };

        let mut memory = DsDisplayMemory::new();
        let compare = 42_u16;
        let configuration =
            (compare << 8) | DISPSTAT_HBLANK_IRQ_ENABLE | DISPSTAT_VCOUNT_IRQ_ENABLE;
        assert!(memory.write_guest(
            DISPLAY_MAIN_REGISTERS_BASE + 4,
            &configuration.to_le_bytes()
        ));

        assert_eq!(
            memory
                .update_scanline_timing_at_cycle(0, 41, 1_605)
                .unwrap(),
            DsDisplayTimingEvents::default()
        );

        let hblank = memory
            .update_scanline_timing_at_cycle(0, 41, 1_606)
            .unwrap();
        assert!(hblank.hblank_started);
        assert!(hblank.hblank_irq_requested);
        assert_eq!(
            u16::from_le_bytes([
                memory.snapshot().main_registers()[4],
                memory.snapshot().main_registers()[5]
            ]) & DISPSTAT_HBLANK_STATUS,
            DISPSTAT_HBLANK_STATUS
        );

        let vcount = memory.update_scanline_timing_at_cycle(0, 42, 0).unwrap();
        assert!(vcount.vcount_match_started);
        assert!(vcount.vcount_irq_requested);
        assert!(!vcount.hblank_started);
        assert_eq!(
            u16::from_le_bytes([
                memory.snapshot().main_registers()[6],
                memory.snapshot().main_registers()[7]
            ]),
            compare
        );

        assert!(
            !memory
                .update_scanline_timing_at_cycle(0, 42, 1_800)
                .unwrap()
                .vcount_irq_requested,
            "a flag held for the rest of the matching line must not retrigger"
        );
        memory.update_scanline_timing_at_cycle(0, 43, 0).unwrap();
        assert_eq!(
            u16::from_le_bytes([
                memory.snapshot().main_registers()[4],
                memory.snapshot().main_registers()[5]
            ]) & DISPSTAT_VCOUNT_MATCH_STATUS,
            0
        );
    }

    #[test]
    fn vblank_status_covers_lines_192_through_261_but_not_262() {
        use super::{DISPSTAT_VBLANK_IRQ_ENABLE, DISPSTAT_VBLANK_STATUS};

        let mut memory = DsDisplayMemory::new();
        assert!(memory.write_guest(
            DISPLAY_MAIN_REGISTERS_BASE + 4,
            &DISPSTAT_VBLANK_IRQ_ENABLE.to_le_bytes()
        ));

        assert!(
            !memory
                .update_scanline_timing_at_cycle(0, 191, 2_129)
                .unwrap()
                .vblank_started
        );
        let start = memory.update_scanline_timing_at_cycle(0, 192, 0).unwrap();
        assert!(start.vblank_started);
        assert!(start.vblank_irq_requested);

        memory
            .update_scanline_timing_at_cycle(0, 261, 2_129)
            .unwrap();
        let during = u16::from_le_bytes([
            memory.snapshot().main_registers()[4],
            memory.snapshot().main_registers()[5],
        ]);
        assert_ne!(during & DISPSTAT_VBLANK_STATUS, 0);

        memory.update_scanline_timing_at_cycle(0, 262, 0).unwrap();
        let final_line = u16::from_le_bytes([
            memory.snapshot().main_registers()[4],
            memory.snapshot().main_registers()[5],
        ]);
        assert_eq!(final_line & DISPSTAT_VBLANK_STATUS, 0);
    }

    #[test]
    fn guest_cannot_write_dispstat_status_bits_and_vcount_write_latches_to_next_line() {
        use super::{DISPSTAT_HBLANK_STATUS, DISPSTAT_VBLANK_STATUS, DISPSTAT_VCOUNT_MATCH_STATUS};

        let mut memory = DsDisplayMemory::new();
        memory
            .update_scanline_timing_at_cycle(0, 202, 1_800)
            .unwrap();
        let dispstat_with_lyc_210 = (210_u16 << 8) | 0x007F;
        assert!(memory.write_guest(
            DISPLAY_MAIN_REGISTERS_BASE + 4,
            &dispstat_with_lyc_210.to_le_bytes()
        ));

        let dispstat = u16::from_le_bytes([
            memory.snapshot().main_registers()[4],
            memory.snapshot().main_registers()[5],
        ]);
        assert_eq!(
            dispstat & 0x0007,
            DISPSTAT_VBLANK_STATUS | DISPSTAT_HBLANK_STATUS
        );
        assert_eq!(dispstat & 0x0040, 0, "bit 6 é reservado no modo DS");

        assert!(memory.write_guest(DISPLAY_MAIN_REGISTERS_BASE + 6, &210_u16.to_le_bytes()));
        let before_latch = u16::from_le_bytes([
            memory.snapshot().main_registers()[6],
            memory.snapshot().main_registers()[7],
        ]);
        assert_eq!(before_latch, 202, "a escrita só vale na próxima linha");

        memory.update_scanline_timing_at_cycle(0, 203, 0).unwrap();
        let after_latch = u16::from_le_bytes([
            memory.snapshot().main_registers()[6],
            memory.snapshot().main_registers()[7],
        ]);
        assert_eq!(after_latch, 210);
        let next_status = u16::from_le_bytes([
            memory.snapshot().main_registers()[4],
            memory.snapshot().main_registers()[5],
        ]);
        assert_eq!(
            next_status & DISPSTAT_VCOUNT_MATCH_STATUS,
            DISPSTAT_VCOUNT_MATCH_STATUS
        );

        let mut outside_window = DsDisplayMemory::new();
        outside_window
            .update_scanline_timing_at_cycle(0, 191, 0)
            .unwrap();
        assert!(
            outside_window.write_guest(DISPLAY_MAIN_REGISTERS_BASE + 6, &210_u16.to_le_bytes())
        );
        outside_window
            .update_scanline_timing_at_cycle(0, 192, 0)
            .unwrap();
        let unchanged = u16::from_le_bytes([
            outside_window.snapshot().main_registers()[6],
            outside_window.snapshot().main_registers()[7],
        ]);
        assert_eq!(
            unchanged, 192,
            "escrita fora da janela 202..212 deve ser ignorada"
        );

        let mut invalid_target = DsDisplayMemory::new();
        invalid_target
            .update_scanline_timing_at_cycle(0, 202, 0)
            .unwrap();
        assert!(
            invalid_target.write_guest(DISPLAY_MAIN_REGISTERS_BASE + 6, &250_u16.to_le_bytes())
        );
        invalid_target
            .update_scanline_timing_at_cycle(0, 203, 0)
            .unwrap();
        let unchanged_target = u16::from_le_bytes([
            invalid_target.snapshot().main_registers()[6],
            invalid_target.snapshot().main_registers()[7],
        ]);
        assert_eq!(
            unchanged_target, 203,
            "destino fora da janela 202..212 deve ser ignorado"
        );
    }

    #[test]
    fn vcount_compare_uses_the_ninth_lyc_bit() {
        use super::{DISPSTAT_VCOUNT_IRQ_ENABLE, DISPSTAT_VCOUNT_MATCH_STATUS, DsDisplayMemory};

        let mut memory = DsDisplayMemory::new();
        let compare = 260_u16;
        let dispstat =
            ((compare & 0x00FF) << 8) | (((compare >> 8) & 1) << 7) | DISPSTAT_VCOUNT_IRQ_ENABLE;
        assert!(memory.write_guest(DISPLAY_MAIN_REGISTERS_BASE + 4, &dispstat.to_le_bytes()));

        let events = memory.update_scanline_timing_at_cycle(0, 260, 0).unwrap();
        assert!(events.vcount_match_started);
        assert!(events.vcount_irq_requested);
        assert_ne!(
            u16::from_le_bytes([
                memory.snapshot().main_registers()[4],
                memory.snapshot().main_registers()[5]
            ]) & DISPSTAT_VCOUNT_MATCH_STATUS,
            0
        );
    }

    #[test]
    fn rejects_scanline_coordinates_outside_ds_timing() {
        use super::{DsDisplayMemory, DsDisplayTimingError};

        let mut memory = DsDisplayMemory::new();
        assert_eq!(
            memory.update_scanline_timing(263, 0),
            Err(DsDisplayTimingError::ScanlineOutOfRange(263))
        );
        assert_eq!(
            memory.update_scanline_timing(0, 355),
            Err(DsDisplayTimingError::DotOutOfRange(355))
        );
        assert_eq!(
            memory.update_scanline_timing_at_cycle(0, 0, 2_130),
            Err(DsDisplayTimingError::CycleOutOfRange(2_130))
        );
    }

    #[test]
    fn power_control_register_is_preserved_in_the_hardware_snapshot() {
        let mut memory = DsDisplayMemory::new();
        assert!(memory.write_guest(DISPLAY_POWER_CONTROL_ADDRESS, &0x8000_u16.to_le_bytes()));
        let snapshot = memory.snapshot();
        assert_eq!(u16::from_le_bytes(*snapshot.power_control()), 0x8000);
        let mut output = [0_u8; 2];
        assert!(memory.read_guest(DISPLAY_POWER_CONTROL_ADDRESS, &mut output));
        assert_eq!(u16::from_le_bytes(output), 0x8000);
    }

    #[test]
    fn generation_changes_only_when_bytes_change() {
        let mut memory = DsDisplayMemory::new();
        assert!(memory.write_guest(DISPLAY_MAIN_REGISTERS_BASE, &[0x55]));
        assert_eq!(memory.generation(), 1);
        assert!(memory.write_guest(DISPLAY_MAIN_REGISTERS_BASE, &[0x55]));
        assert_eq!(memory.generation(), 1);
        assert!(memory.write_guest(DISPLAY_MAIN_REGISTERS_BASE, &[0x56]));
        assert_eq!(memory.generation(), 2);
    }
}
