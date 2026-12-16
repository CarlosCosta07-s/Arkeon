//! Modelo determinístico de fase horizontal/vertical do display Nintendo DS.
//!
//! Este módulo converte uma amostra monotônica em estado de frame, scanline,
//! dot e HBlank usando a razão exata do clock DS. Ele é deliberadamente puro:
//! não escreve MMIO, não dorme, não despacha IRQ e não substitui o produtor de
//! eventos do runtime. O pump poderá consumi-lo para programar transições reais.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::frame_clock::{CLOCKS_PER_FRAME, SYSTEM_CLOCK_HZ};

/// Dots horizontais por scanline no modo de vídeo DS.
pub const DOTS_PER_SCANLINE: u64 = 355;

/// Dots visíveis antes do início do HBlank.
pub const VISIBLE_DOTS_PER_SCANLINE: u64 = 256;

/// Scanlines totais por frame, incluindo VBlank.
pub const SCANLINES_PER_FRAME: u64 = 263;

/// Scanlines visíveis antes do início do VBlank.
pub const VISIBLE_SCANLINES_PER_FRAME: u64 = 192;

/// Ciclos do clock do sistema por dot.
pub const SYSTEM_CYCLES_PER_DOT: u64 = 6;

/// Ciclos do clock por scanline.
pub const CYCLES_PER_SCANLINE: u64 = DOTS_PER_SCANLINE * SYSTEM_CYCLES_PER_DOT;

/// Ciclo em que DISPSTAT.HBLANK/IRQ HBlank muda no engine ARM9.
/// O desenho dos 256 dots termina em 1536 ciclos; o status muda em 1606.
pub const HBLANK_START_CYCLE: u64 = 1_606;

/// Erros ao consultar a fase de scanline a partir do relógio monotônico.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanlineClockError {
    /// A amostra monotônica regrediu em relação à consulta anterior.
    MonotonicClockRegressed {
        /// Última amostra aceita, em nanossegundos.
        previous_nanos: u64,
        /// Amostra recebida agora, em nanossegundos.
        current_nanos: u64,
    },
    /// O número de frames ultrapassou a representação pública.
    FrameCounterExhausted,
    /// O prazo absoluto da próxima transição não cabe em u64 nanossegundos.
    DeadlineOverflow,
}

impl Display for ScanlineClockError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::MonotonicClockRegressed {
                previous_nanos,
                current_nanos,
            } => write!(
                formatter,
                "relógio de scanline regrediu de {previous_nanos} para {current_nanos} ns"
            ),
            Self::FrameCounterExhausted => {
                formatter.write_str("contador de frames do relógio de scanline esgotado")
            }
            Self::DeadlineOverflow => {
                formatter.write_str("prazo de scanline excede o relógio monotônico de 64 bits")
            }
        }
    }
}

impl Error for ScanlineClockError {}

/// Estado calculado do display numa amostra monotônica.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanlinePosition {
    /// Índice do frame desde a época do relógio, começando em zero.
    pub frame: u64,
    /// VCOUNT: scanline atual, de 0 a 262.
    pub line: u16,
    /// Dot horizontal atual, de 0 a 354.
    pub dot: u16,
    /// Ciclo do clock dentro do dot, de 0 a 5.
    pub cycle_in_dot: u8,
    /// Verdadeiro quando o ciclo dentro da linha alcança o início do status HBlank.
    pub hblank: bool,
    /// Verdadeiro nas scanlines 192 a 261; a linha 262 já limpa VBlank.
    pub vblank: bool,
}

/// Próxima borda temporal do display.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanlineEdge {
    /// Início do status HBlank no ciclo 1606 da linha-alvo.
    HBlankStart,
    /// Início da próxima scanline, quando VCOUNT muda.
    ScanlineStart,
}

/// Prazo absoluto da próxima transição horizontal/vertical.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanlineDeadline {
    /// Tipo de borda a ser processada pelo produtor de eventos.
    pub edge: ScanlineEdge,
    /// Frame que contém a borda.
    pub frame: u64,
    /// Linha-alvo da borda.
    pub line: u16,
    /// Ciclo exato dentro da scanline em que a borda ocorre.
    pub cycle_in_line: u16,
    /// Prazo monotônico absoluto em nanossegundos.
    pub deadline_nanos: u64,
}

/// Relógio de fase sub-frame ancorado numa época monotônica.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanlineClock {
    epoch_nanos: u64,
    last_observed_nanos: u64,
}

impl ScanlineClock {
    /// Cria o relógio na época monotônica informada.
    #[must_use]
    pub const fn new(epoch_nanos: u64) -> Self {
        Self {
            epoch_nanos,
            last_observed_nanos: epoch_nanos,
        }
    }

    /// Amostra frame, VCOUNT, dot, HBlank e VBlank sem acumular deriva.
    ///
    /// O estado deriva da distância absoluta à época, não da quantidade de
    /// chamadas; perder uma amostra não altera a fase das próximas.
    pub fn position(&mut self, now_nanos: u64) -> Result<ScanlinePosition, ScanlineClockError> {
        let total_cycles = self.cycles_at(now_nanos)?;
        let frame_cycles = total_cycles % u128::from(CLOCKS_PER_FRAME);
        let frame = total_cycles / u128::from(CLOCKS_PER_FRAME);
        let line_cycles = frame_cycles % u128::from(CYCLES_PER_SCANLINE);
        let line = frame_cycles / u128::from(CYCLES_PER_SCANLINE);
        let dot = line_cycles / u128::from(SYSTEM_CYCLES_PER_DOT);
        let cycle_in_dot = line_cycles % u128::from(SYSTEM_CYCLES_PER_DOT);

        Ok(ScanlinePosition {
            frame: u64::try_from(frame).map_err(|_| ScanlineClockError::FrameCounterExhausted)?,
            line: u16::try_from(line).expect("263 scanlines cabem em u16"),
            dot: u16::try_from(dot).expect("355 dots cabem em u16"),
            cycle_in_dot: u8::try_from(cycle_in_dot).expect("seis ciclos cabem em u8"),
            hblank: line_cycles >= u128::from(HBLANK_START_CYCLE),
            vblank: line >= u128::from(VISIBLE_SCANLINES_PER_FRAME)
                && line < u128::from(SCANLINES_PER_FRAME - 1),
        })
    }

    /// Calcula o próximo início de HBlank ou início de scanline.
    ///
    /// A conversão usa arredondamento para cima para que o prazo nunca seja
    /// entregue antes do ciclo DS correspondente. Se a amostra já estiver em
    /// HBlank, a próxima borda é o início da linha seguinte.
    pub fn next_deadline(
        &mut self,
        now_nanos: u64,
    ) -> Result<ScanlineDeadline, ScanlineClockError> {
        let total_cycles = self.cycles_at(now_nanos)?;
        let frame_cycles = total_cycles % u128::from(CLOCKS_PER_FRAME);
        let line_cycles = frame_cycles % u128::from(CYCLES_PER_SCANLINE);
        let current_frame = total_cycles / u128::from(CLOCKS_PER_FRAME);
        let (edge, target_cycles) = if line_cycles < u128::from(HBLANK_START_CYCLE) {
            (
                ScanlineEdge::HBlankStart,
                total_cycles - line_cycles + u128::from(HBLANK_START_CYCLE),
            )
        } else {
            (
                ScanlineEdge::ScanlineStart,
                total_cycles - line_cycles + u128::from(CYCLES_PER_SCANLINE),
            )
        };

        let target_frame = target_cycles / u128::from(CLOCKS_PER_FRAME);
        let target_frame_cycles = target_cycles % u128::from(CLOCKS_PER_FRAME);
        let target_line = target_frame_cycles / u128::from(CYCLES_PER_SCANLINE);
        let target_cycle_in_line = target_frame_cycles % u128::from(CYCLES_PER_SCANLINE);
        let target_frame =
            u64::try_from(target_frame).map_err(|_| ScanlineClockError::FrameCounterExhausted)?;
        let target_line = u16::try_from(target_line).expect("263 scanlines cabem em u16");
        let target_cycle_in_line =
            u16::try_from(target_cycle_in_line).expect("ciclo horizontal cabe em u16");

        let _ =
            u64::try_from(current_frame).map_err(|_| ScanlineClockError::FrameCounterExhausted)?;

        let elapsed_deadline_nanos =
            div_ceil(target_cycles * 1_000_000_000, u128::from(SYSTEM_CLOCK_HZ));
        let deadline = u128::from(self.epoch_nanos) + elapsed_deadline_nanos;
        let deadline_nanos =
            u64::try_from(deadline).map_err(|_| ScanlineClockError::DeadlineOverflow)?;

        Ok(ScanlineDeadline {
            edge,
            frame: target_frame,
            line: target_line,
            cycle_in_line: target_cycle_in_line,
            deadline_nanos,
        })
    }

    /// Calcula a próxima borda a partir de uma borda já agendada.
    ///
    /// Ao contrário de recalcular a partir de uma amostra tardia do relógio,
    /// este método preserva a sequência física HBlank -> início da linha ->
    /// HBlank seguinte. Isso permite que o pump entregue cada IRQ pendente ao
    /// dispatcher entre bordas mesmo quando o waiter acorda com atraso.
    pub fn next_deadline_after(
        &self,
        previous: ScanlineDeadline,
    ) -> Result<ScanlineDeadline, ScanlineClockError> {
        let previous_line = u128::from(previous.frame) * u128::from(SCANLINES_PER_FRAME)
            + u128::from(previous.line);
        let line_start_cycles = previous_line * u128::from(CYCLES_PER_SCANLINE);
        let target_cycles = match previous.edge {
            ScanlineEdge::HBlankStart => {
                line_start_cycles + u128::from(CYCLES_PER_SCANLINE)
            }
            ScanlineEdge::ScanlineStart => {
                line_start_cycles + u128::from(HBLANK_START_CYCLE)
            }
        };

        let target_frame = target_cycles / u128::from(CLOCKS_PER_FRAME);
        let target_frame_cycles = target_cycles % u128::from(CLOCKS_PER_FRAME);
        let target_line = target_frame_cycles / u128::from(CYCLES_PER_SCANLINE);
        let target_cycle_in_line = target_frame_cycles % u128::from(CYCLES_PER_SCANLINE);
        let frame =
            u64::try_from(target_frame).map_err(|_| ScanlineClockError::FrameCounterExhausted)?;
        let line = u16::try_from(target_line).expect("263 scanlines cabem em u16");
        let cycle_in_line =
            u16::try_from(target_cycle_in_line).expect("ciclo horizontal cabe em u16");
        let elapsed_deadline_nanos =
            div_ceil(target_cycles * 1_000_000_000, u128::from(SYSTEM_CLOCK_HZ));
        let deadline = u128::from(self.epoch_nanos) + elapsed_deadline_nanos;
        let deadline_nanos =
            u64::try_from(deadline).map_err(|_| ScanlineClockError::DeadlineOverflow)?;

        let edge = match previous.edge {
            ScanlineEdge::HBlankStart => ScanlineEdge::ScanlineStart,
            ScanlineEdge::ScanlineStart => ScanlineEdge::HBlankStart,
        };

        Ok(ScanlineDeadline {
            edge,
            frame,
            line,
            cycle_in_line,
            deadline_nanos,
        })
    }

    /// Época monotônica usada para derivar as transições.
    #[must_use]
    pub const fn epoch_nanos(&self) -> u64 {
        self.epoch_nanos
    }

    fn cycles_at(&mut self, now_nanos: u64) -> Result<u128, ScanlineClockError> {
        if now_nanos < self.last_observed_nanos {
            return Err(ScanlineClockError::MonotonicClockRegressed {
                previous_nanos: self.last_observed_nanos,
                current_nanos: now_nanos,
            });
        }
        self.last_observed_nanos = now_nanos;
        let elapsed_nanos = u128::from(now_nanos - self.epoch_nanos);
        Ok(elapsed_nanos * u128::from(SYSTEM_CLOCK_HZ) / 1_000_000_000)
    }
}

fn div_ceil(numerator: u128, denominator: u128) -> u128 {
    numerator.div_ceil(denominator)
}

#[cfg(test)]
mod tests {
    use super::{
        CYCLES_PER_SCANLINE, HBLANK_START_CYCLE, SCANLINES_PER_FRAME, SYSTEM_CYCLES_PER_DOT,
        ScanlineClock, ScanlineClockError, ScanlineEdge, VISIBLE_DOTS_PER_SCANLINE,
        VISIBLE_SCANLINES_PER_FRAME,
    };
    use crate::frame_clock::{CLOCKS_PER_FRAME, SYSTEM_CLOCK_HZ};

    fn nanos_at_cycle(cycles: u64) -> u64 {
        let numerator = u128::from(cycles) * 1_000_000_000;
        let denominator = u128::from(SYSTEM_CLOCK_HZ);
        u64::try_from(numerator.div_ceil(denominator)).unwrap()
    }

    #[test]
    fn hardware_timing_constants_match_frame_clock() {
        assert_eq!(CYCLES_PER_SCANLINE, 355 * SYSTEM_CYCLES_PER_DOT);
        assert_eq!(CYCLES_PER_SCANLINE * SCANLINES_PER_FRAME, CLOCKS_PER_FRAME);
        assert_eq!(HBLANK_START_CYCLE, 1_606);
        assert_eq!(VISIBLE_DOTS_PER_SCANLINE * SYSTEM_CYCLES_PER_DOT, 1_536);
        assert_eq!(VISIBLE_DOTS_PER_SCANLINE, 256);
        assert_eq!(VISIBLE_SCANLINES_PER_FRAME, 192);
    }

    #[test]
    fn epoch_starts_at_first_visible_dot() {
        let mut clock = ScanlineClock::new(10_000);
        assert_eq!(
            clock.position(10_000).unwrap(),
            super::ScanlinePosition {
                frame: 0,
                line: 0,
                dot: 0,
                cycle_in_dot: 0,
                hblank: false,
                vblank: false,
            }
        );
    }

    #[test]
    fn hblank_status_begins_at_cycle_1606_after_visible_drawing() {
        let mut clock = ScanlineClock::new(0);
        let before = clock
            .position(nanos_at_cycle(HBLANK_START_CYCLE - 1))
            .unwrap();
        assert!(!before.hblank);
        let position = clock.position(nanos_at_cycle(HBLANK_START_CYCLE)).unwrap();
        assert_eq!(position.line, 0);
        assert_eq!(position.dot, 267);
        assert_eq!(position.cycle_in_dot, 4);
        assert!(position.hblank);
        assert!(!position.vblank);
    }

    #[test]
    fn vblank_begins_on_scanline_192() {
        let mut clock = ScanlineClock::new(0);
        let cycle = VISIBLE_SCANLINES_PER_FRAME * CYCLES_PER_SCANLINE;
        let position = clock.position(nanos_at_cycle(cycle)).unwrap();
        assert_eq!(position.line, 192);
        assert!(position.vblank);
        assert!(!position.hblank);
    }

    #[test]
    fn vblank_status_clears_on_final_scanline_262() {
        let mut clock = ScanlineClock::new(0);
        let line_261 = nanos_at_cycle(261 * CYCLES_PER_SCANLINE);
        let line_262 = nanos_at_cycle(262 * CYCLES_PER_SCANLINE);

        assert!(clock.position(line_261).unwrap().vblank);
        let final_line = clock.position(line_262).unwrap();
        assert_eq!((final_line.line, final_line.dot), (262, 0));
        assert!(!final_line.vblank);
    }

    #[test]
    fn frame_rollover_occurs_after_263_scanlines() {
        let mut clock = ScanlineClock::new(0);
        let position = clock.position(nanos_at_cycle(CLOCKS_PER_FRAME)).unwrap();
        assert_eq!((position.frame, position.line, position.dot), (1, 0, 0));
        assert!(!position.vblank);
        assert!(!position.hblank);
    }

    #[test]
    fn next_deadline_alternates_between_hblank_and_line_start() {
        let mut clock = ScanlineClock::new(0);
        let hblank = clock.next_deadline(0).unwrap();
        assert_eq!(hblank.edge, ScanlineEdge::HBlankStart);
        assert_eq!((hblank.frame, hblank.line), (0, 0));
        assert_eq!(hblank.deadline_nanos, nanos_at_cycle(HBLANK_START_CYCLE));
        assert_eq!(hblank.cycle_in_line, HBLANK_START_CYCLE as u16);

        let line_start = clock.next_deadline(hblank.deadline_nanos).unwrap();
        assert_eq!(line_start.edge, ScanlineEdge::ScanlineStart);
        assert_eq!((line_start.frame, line_start.line), (0, 1));
        assert_eq!(
            line_start.deadline_nanos,
            nanos_at_cycle(CYCLES_PER_SCANLINE)
        );
    }

    #[test]
    fn next_deadline_after_preserves_every_edge_without_sampling_late_time() {
        let clock = ScanlineClock::new(10_000);
        let first_hblank = clock.next_deadline(10_000).unwrap();
        let first_line_start = clock.next_deadline_after(first_hblank).unwrap();
        let second_hblank = clock.next_deadline_after(first_line_start).unwrap();

        assert_eq!(first_hblank.edge, ScanlineEdge::HBlankStart);
        assert_eq!((first_hblank.frame, first_hblank.line), (0, 0));
        assert_eq!(first_line_start.edge, ScanlineEdge::ScanlineStart);
        assert_eq!((first_line_start.frame, first_line_start.line), (0, 1));
        assert_eq!(
            first_line_start.deadline_nanos,
            10_000 + nanos_at_cycle(CYCLES_PER_SCANLINE)
        );
        assert_eq!(second_hblank.edge, ScanlineEdge::HBlankStart);
        assert_eq!((second_hblank.frame, second_hblank.line), (0, 1));
        assert_eq!(
            second_hblank.deadline_nanos,
            10_000 + nanos_at_cycle(CYCLES_PER_SCANLINE + HBLANK_START_CYCLE)
        );
    }

    #[test]
    fn next_deadline_after_rolls_from_final_line_into_next_frame() {
        let clock = ScanlineClock::new(0);
        let last_hblank_cycle =
            (SCANLINES_PER_FRAME - 1) * CYCLES_PER_SCANLINE + HBLANK_START_CYCLE;
        let mut deadline = clock
            .next_deadline(nanos_at_cycle(last_hblank_cycle - 1))
            .unwrap();
        assert_eq!(deadline.edge, ScanlineEdge::HBlankStart);
        assert_eq!((deadline.frame, deadline.line), (0, 262));

        deadline = clock.next_deadline_after(deadline).unwrap();
        assert_eq!(deadline.edge, ScanlineEdge::ScanlineStart);
        assert_eq!((deadline.frame, deadline.line), (1, 0));
        assert_eq!(deadline.deadline_nanos, nanos_at_cycle(CLOCKS_PER_FRAME));
    }

    #[test]
    fn line_start_rolls_frame_and_vcount_together() {
        let mut clock = ScanlineClock::new(0);
        let frame_end = nanos_at_cycle(CLOCKS_PER_FRAME - 1);
        let deadline = clock.next_deadline(frame_end).unwrap();
        assert_eq!(deadline.edge, ScanlineEdge::ScanlineStart);
        assert_eq!((deadline.frame, deadline.line), (1, 0));
        assert_eq!(deadline.deadline_nanos, nanos_at_cycle(CLOCKS_PER_FRAME));
    }

    #[test]
    fn rejects_regressing_monotonic_samples_without_losing_last_good_sample() {
        let mut clock = ScanlineClock::new(100);
        clock.position(200).unwrap();
        assert_eq!(
            clock.position(199),
            Err(ScanlineClockError::MonotonicClockRegressed {
                previous_nanos: 200,
                current_nanos: 199,
            })
        );
        assert_eq!(clock.position(201).unwrap().line, 0);
    }
}
