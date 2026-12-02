//! Relógio determinístico de frames e limites de VBlank do Nintendo DS.
//!
//! Este relógio avança somente quando o runtime confirma a conclusão de um
//! frame. Ele é apropriado para contar frames e manter o tick nominal nos
//! limites de VBlank; não substitui o contador monotônico intra-frame de
//! `OS_GetTick`. Para timeouts, espera ocupada e leitura sub-frame, use
//! `arkeon_engine::os_tick::OsTickClock`, alimentado pela camada de plataforma.
//!
//! Esta implementação foi escrita pelo Arkeon a partir dos fatos de hardware
//! (clock de sistema e duração do frame).

/// Frequência do clock do sistema do DS, em Hz.
pub const SYSTEM_CLOCK_HZ: u64 = 33_513_982;

/// Ciclos de clock de sistema por frame: 355 pontos x 263 linhas x 6 ciclos.
pub const CLOCKS_PER_FRAME: u64 = 355 * 263 * 6;

/// Divisor do prescaler do timer que gera o tick do OS.
pub const TICK_DIVISOR: u64 = 64;

/// Ticks inteiros por frame (o resto fracionário é acumulado à parte).
pub const WHOLE_TICKS_PER_FRAME: u64 = CLOCKS_PER_FRAME / TICK_DIVISOR;

/// Resto, em ciclos, de um frame após remover os ticks inteiros.
const REMAINDER_CLOCKS_PER_FRAME: u64 = CLOCKS_PER_FRAME % TICK_DIVISOR;

/// Frequência do tick do OS, em ticks por segundo (parte inteira).
pub const TICKS_PER_SECOND: u64 = SYSTEM_CLOCK_HZ / TICK_DIVISOR;

/// Relógio de frames e ticks, avançado explicitamente a cada vblank.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FrameClock {
    frame: u64,
    tick: u64,
    remainder: u64,
}

impl FrameClock {
    /// Cria um relógio zerado.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            frame: 0,
            tick: 0,
            remainder: 0,
        }
    }

    /// Avança exatamente um frame, acumulando o resto fracionário de ticks.
    pub fn advance_frame(&mut self) {
        self.frame = self.frame.saturating_add(1);
        self.tick = self.tick.saturating_add(WHOLE_TICKS_PER_FRAME);
        self.remainder += REMAINDER_CLOCKS_PER_FRAME;
        if self.remainder >= TICK_DIVISOR {
            self.remainder -= TICK_DIVISOR;
            self.tick = self.tick.saturating_add(1);
        }
    }

    /// Frames concluídos desde a criação.
    #[must_use]
    pub const fn frame(&self) -> u64 {
        self.frame
    }

    /// Tick do OS no início do frame atual, sem efeitos colaterais.
    #[must_use]
    pub const fn tick(&self) -> u64 {
        self.tick
    }

    /// Retorna o snapshot do tick no limite de frame atual.
    ///
    /// # Nota
    ///
    /// Este valor só muda em `advance_frame`. Não o use em loops de espera ou
    /// timeouts intra-frame; esses caminhos precisam de `OsTickClock`.
    #[must_use]
    #[deprecated(note = "use OsTickClock for monotonic intra-frame OS tick samples")]
    pub const fn read_tick(&self) -> u64 {
        self.tick
    }
}

/// Converte ticks em milissegundos, truncando como as macros do SDK.
#[must_use]
pub fn ticks_to_ms(ticks: u64) -> u64 {
    let ms = u128::from(ticks) * 1000 / u128::from(TICKS_PER_SECOND);
    u64::try_from(ms).unwrap_or(u64::MAX)
}

/// Converte milissegundos em ticks; `None` se o resultado exceder `u64`.
#[must_use]
pub fn ms_to_ticks(ms: u64) -> Option<u64> {
    let ticks = u128::from(ms) * u128::from(TICKS_PER_SECOND) / 1000;
    u64::try_from(ticks).ok()
}

/// Duração exata, em nanossegundos, de `frames` frames do DS (truncada).
#[must_use]
pub fn frames_to_nanos(frames: u64) -> u128 {
    u128::from(frames) * u128::from(CLOCKS_PER_FRAME) * 1_000_000_000 / u128::from(SYSTEM_CLOCK_HZ)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_match_hardware_facts() {
        assert_eq!(CLOCKS_PER_FRAME, 560_190);
        assert_eq!(WHOLE_TICKS_PER_FRAME, 8_752);
        assert_eq!(REMAINDER_CLOCKS_PER_FRAME, 62);
        assert_eq!(TICKS_PER_SECOND, 523_655);
    }

    #[test]
    fn new_clock_is_zero() {
        let clock = FrameClock::new();
        assert_eq!((clock.frame(), clock.tick()), (0, 0));
    }

    #[test]
    fn tick_is_exact_floor_of_total_clocks_for_every_frame() {
        let mut clock = FrameClock::new();
        for frame in 1..=100_000u64 {
            clock.advance_frame();
            let exact = u128::from(frame) * u128::from(CLOCKS_PER_FRAME) / 64;
            assert_eq!(u128::from(clock.tick()), exact, "frame {frame}");
        }
    }

    #[test]
    fn remainder_adds_one_tick_every_32_frames() {
        let mut clock = FrameClock::new();
        for _ in 0..32 {
            clock.advance_frame();
        }
        assert_eq!(clock.tick(), 32 * 8_752 + 31);
        clock.advance_frame();
        assert_eq!(clock.tick(), 33 * 8_752 + 31);
    }

    #[test]
    fn one_hour_does_not_drift() {
        let mut clock = FrameClock::new();
        let frames: u64 = 3600 * 5983 / 100; // ~59,83 fps durante uma hora
        for _ in 0..frames {
            clock.advance_frame();
        }
        let expected = u64::try_from(u128::from(frames) * 560_190 / 64).unwrap();
        assert_eq!(clock.tick(), expected);
    }

    #[test]
    fn frame_tick_changes_only_when_a_new_frame_is_advanced() {
        let mut clock = FrameClock::new();
        assert_eq!(clock.tick(), 0);
        clock.advance_frame();
        let frame_tick = clock.tick();
        assert_eq!(clock.tick(), frame_tick);
        clock.advance_frame();
        assert!(clock.tick() > frame_tick);
    }

    #[test]
    fn ms_ticks_conversions() {
        assert_eq!(ticks_to_ms(0), 0);
        assert_eq!(ticks_to_ms(TICKS_PER_SECOND), 1000);
        assert_eq!(ms_to_ticks(1000), Some(TICKS_PER_SECOND));
        assert_eq!(ms_to_ticks(0), Some(0));
        let expected = u128::from(u64::MAX) * 1000 / u128::from(TICKS_PER_SECOND);
        assert_eq!(u128::from(ticks_to_ms(u64::MAX)), expected);
    }

    #[test]
    fn ms_to_ticks_overflow_is_reported() {
        assert_eq!(ms_to_ticks(u64::MAX), None);
    }

    #[test]
    fn frame_duration_is_about_16_7_ms() {
        let nanos = frames_to_nanos(1);
        assert_eq!(nanos, 16_715_113);
        assert_eq!(frames_to_nanos(0), 0);
        // 60 frames do DS ficam ligeiramente acima de 1 segundo.
        assert!(frames_to_nanos(60) > 1_002_000_000);
    }
}
