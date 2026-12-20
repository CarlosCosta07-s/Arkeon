//! Relógio monotônico do host convertido para ticks do Nintendo DS.
//!
//! O chamador fornece amostras de um relógio monotônico em nanossegundos.
//! A conversão usa a frequência racional do hardware DS (clock do sistema / 64)
//! e mantém o tempo independente da quantidade de chamadas feitas pelo jogo.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::time::Instant;

use crate::frame_clock::{SYSTEM_CLOCK_HZ, TICK_DIVISOR};

const NANOS_PER_SECOND: u128 = 1_000_000_000;

/// Converte nanossegundos decorridos em ticks DS, com divisão racional exata.
///
/// A função não arredonda a frequência para ticks inteiros por segundo. Isso
/// evita acumular o erro de usar 523655 em vez de 33513982 / 64.
#[must_use]
pub fn elapsed_nanos_to_ds_ticks(elapsed_nanos: u64) -> u64 {
    let numerator = u128::from(elapsed_nanos) * u128::from(SYSTEM_CLOCK_HZ);
    let denominator = u128::from(TICK_DIVISOR) * NANOS_PER_SECOND;
    u64::try_from(numerator / denominator).unwrap_or(u64::MAX)
}

/// Converte milissegundos para ticks com a mesma aritmética de OS_MilliSecondsToTicks.
#[must_use]
pub fn milliseconds_to_ds_ticks(milliseconds: u32) -> u64 {
    (SYSTEM_CLOCK_HZ / 1_000 * u64::from(milliseconds)) / TICK_DIVISOR
}

/// Converte uma quantidade de ticks DS em nanossegundos, arredondando para baixo.
#[must_use]
pub fn ds_ticks_to_elapsed_nanos(ticks: u64) -> u128 {
    u128::from(ticks) * u128::from(TICK_DIVISOR) * NANOS_PER_SECOND / u128::from(SYSTEM_CLOCK_HZ)
}

/// Erro retornado por uma amostra inválida do relógio monotônico.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsTickClockError {
    /// O relógio monotônico fornecido regrediu em relação à amostra anterior.
    MonotonicTimeWentBackwards {
        /// Amostra válida mais recente, em nanossegundos.
        previous_nanos: u64,
        /// Amostra regressiva recebida, em nanossegundos.
        current_nanos: u64,
    },
}

impl Display for OsTickClockError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::MonotonicTimeWentBackwards {
                previous_nanos,
                current_nanos,
            } => write!(
                formatter,
                "monotonic clock moved backwards from {previous_nanos} ns to {current_nanos} ns"
            ),
        }
    }
}

impl Error for OsTickClockError {}

/// Fonte monotônica da plataforma, com epoch próprio em `Instant`.
///
/// A camada hospedeira cria esta fonte uma vez e a compartilha com o runtime.
/// `Instant` não usa relógio civil e é suportado nos alvos desktop e Android.
#[derive(Debug, Clone)]
pub struct HostMonotonicClock {
    epoch: Instant,
}

impl Default for HostMonotonicClock {
    fn default() -> Self {
        Self::new()
    }
}

impl HostMonotonicClock {
    /// Captura o instante monotônico de origem.
    #[must_use]
    pub fn new() -> Self {
        Self {
            epoch: Instant::now(),
        }
    }

    /// Tempo decorrido desde a criação, em nanossegundos saturados a u64.
    #[must_use]
    pub fn elapsed_nanos(&self) -> u64 {
        u64::try_from(self.epoch.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }
}

/// Converte amostras monotônicas do host para o contador de ticks do DS.
///
/// A primeira amostra define o tick zero. Cada amostra seguinte calcula o tempo
/// decorrido desde essa origem pela razão exata 33.513.982 / 64 ticks por
/// segundo. Repetir a mesma amostra devolve o mesmo tick; não há avanço por
/// quantidade de chamadas.
///
/// O contador não consulta diretamente o relógio: recebe nanossegundos
/// injetados por quem chama. `HostMonotonicClock` fornece essa origem usando
/// `Instant`; testes podem continuar usando amostras sintéticas.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OsTickClock {
    epoch_nanos: Option<u64>,
    last_nanos: Option<u64>,
    last_tick: u64,
}

impl OsTickClock {
    /// Cria um relógio sem origem definida.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            epoch_nanos: None,
            last_nanos: None,
            last_tick: 0,
        }
    }

    /// Define a primeira amostra como origem e retorna o tick zero.
    ///
    /// Se o relógio já tiver sido iniciado, a chamada reinicia sua origem.
    pub fn start(&mut self, monotonic_nanos: u64) {
        self.epoch_nanos = Some(monotonic_nanos);
        self.last_nanos = Some(monotonic_nanos);
        self.last_tick = 0;
    }

    /// Descarta a origem atual. A próxima amostra inicia um novo epoch.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Atualiza o contador a partir de uma amostra monotônica do host.
    ///
    /// Em caso de regressão, retorna erro e preserva integralmente o último
    /// estado válido. Nunca decrementa nem faz wraparound do contador.
    pub fn sample(&mut self, monotonic_nanos: u64) -> Result<u64, OsTickClockError> {
        let Some(previous_nanos) = self.last_nanos else {
            self.start(monotonic_nanos);
            return Ok(0);
        };

        if monotonic_nanos < previous_nanos {
            return Err(OsTickClockError::MonotonicTimeWentBackwards {
                previous_nanos,
                current_nanos: monotonic_nanos,
            });
        }

        let epoch_nanos = self.epoch_nanos.unwrap_or(monotonic_nanos);
        let elapsed_nanos = monotonic_nanos - epoch_nanos;
        self.last_tick = elapsed_nanos_to_ds_ticks(elapsed_nanos);
        self.last_nanos = Some(monotonic_nanos);
        Ok(self.last_tick)
    }

    /// Retorna o tick calculado pela última amostra, se o relógio foi iniciado.
    #[must_use]
    pub const fn current_tick(&self) -> Option<u64> {
        if self.epoch_nanos.is_some() {
            Some(self.last_tick)
        } else {
            None
        }
    }

    /// Retorna a última amostra monotônica aceita.
    #[must_use]
    pub const fn last_sample_nanos(&self) -> Option<u64> {
        self.last_nanos
    }

    /// Retorna a origem monotônica do epoch atual.
    #[must_use]
    pub const fn epoch_nanos(&self) -> Option<u64> {
        self.epoch_nanos
    }
}

#[cfg(test)]
mod tests {
    use super::{
        OsTickClock, OsTickClockError, ds_ticks_to_elapsed_nanos, elapsed_nanos_to_ds_ticks,
        milliseconds_to_ds_ticks,
    };
    use crate::frame_clock::{SYSTEM_CLOCK_HZ, TICK_DIVISOR};

    #[test]
    fn millisecond_conversion_matches_the_nitrosdk_macro_integer_order() {
        assert_eq!(milliseconds_to_ds_ticks(0), 0);
        assert_eq!(milliseconds_to_ds_ticks(1), 523);
        assert_eq!(milliseconds_to_ds_ticks(10), 5_236);
        assert_eq!(milliseconds_to_ds_ticks(1_000), 523_640);
        assert_eq!(
            milliseconds_to_ds_ticks(u32::MAX),
            (SYSTEM_CLOCK_HZ / 1_000 * u64::from(u32::MAX)) / TICK_DIVISOR
        );
    }

    #[test]
    fn host_monotonic_source_never_regresses() {
        let source = super::HostMonotonicClock::new();
        let first = source.elapsed_nanos();
        let second = source.elapsed_nanos();
        assert!(second >= first);
    }

    #[test]
    fn first_sample_establishes_zero_without_using_absolute_host_time() {
        let mut clock = OsTickClock::new();
        assert_eq!(clock.current_tick(), None);
        assert_eq!(clock.sample(9_876_543_210).unwrap(), 0);
        assert_eq!(clock.current_tick(), Some(0));
        assert_eq!(clock.epoch_nanos(), Some(9_876_543_210));
    }

    #[test]
    fn repeated_samples_do_not_advance_time_by_call_count() {
        let mut clock = OsTickClock::new();
        clock.start(1_000);
        for _ in 0..10_000 {
            assert_eq!(clock.sample(1_000).unwrap(), 0);
        }
    }

    #[test]
    fn subframe_time_advances_at_ds_tick_frequency() {
        let mut clock = OsTickClock::new();
        clock.start(0);
        assert_eq!(clock.sample(60_000).unwrap(), 31);
        assert_eq!(clock.sample(120_000).unwrap(), 62);
    }

    #[test]
    fn one_ds_frame_matches_the_exact_clock_ratio() {
        let mut clock = OsTickClock::new();
        clock.start(100);
        let frame_nanos = 16_715_113_u64;
        let sampled = clock.sample(100 + frame_nanos).unwrap();
        let expected = u64::try_from(
            u128::from(frame_nanos) * u128::from(SYSTEM_CLOCK_HZ)
                / (u128::from(TICK_DIVISOR) * 1_000_000_000),
        )
        .unwrap();
        assert_eq!(sampled, expected);
        assert!(sampled >= 8_752);
    }

    #[test]
    fn one_second_uses_the_fractional_tick_frequency_without_drift() {
        let mut clock = OsTickClock::new();
        clock.start(0);
        assert_eq!(
            clock.sample(1_000_000_000).unwrap(),
            SYSTEM_CLOCK_HZ / TICK_DIVISOR
        );
        assert_eq!(
            clock.sample(2_000_000_000).unwrap(),
            2 * SYSTEM_CLOCK_HZ / TICK_DIVISOR
        );
    }

    #[test]
    fn sampling_in_small_steps_matches_one_large_sample() {
        let mut stepped = OsTickClock::new();
        stepped.start(0);
        for millis in 1..=1_000_u64 {
            stepped.sample(millis * 1_000_000).unwrap();
        }

        let mut direct = OsTickClock::new();
        direct.start(0);
        assert_eq!(
            stepped.current_tick(),
            Some(direct.sample(1_000_000_000).unwrap())
        );
    }

    #[test]
    fn backwards_sample_is_rejected_without_mutating_state() {
        let mut clock = OsTickClock::new();
        clock.start(100);
        assert_eq!(clock.sample(200).unwrap(), elapsed_nanos_to_ds_ticks(100));
        assert_eq!(
            clock.sample(199),
            Err(OsTickClockError::MonotonicTimeWentBackwards {
                previous_nanos: 200,
                current_nanos: 199,
            })
        );
        assert_eq!(clock.last_sample_nanos(), Some(200));
        assert_eq!(clock.current_tick(), Some(elapsed_nanos_to_ds_ticks(100)));
    }

    #[test]
    fn reset_requires_a_new_origin() {
        let mut clock = OsTickClock::new();
        clock.start(10);
        clock.sample(1_000_010).unwrap();
        clock.reset();
        assert_eq!(clock.current_tick(), None);
        assert_eq!(clock.sample(50_000_000).unwrap(), 0);
    }

    #[test]
    fn tick_and_nanosecond_conversions_are_consistent() {
        for ticks in [0, 1, 31, 8_752, 523_655, 1_000_000] {
            let nanos = ds_ticks_to_elapsed_nanos(ticks);
            assert!(nanos <= u128::from(u64::MAX));
            let recovered = elapsed_nanos_to_ds_ticks(u64::try_from(nanos).unwrap());
            assert!(recovered <= ticks);
            assert!(ticks - recovered <= 1);
        }
    }
}
