//! Modelo host do Timer 3 usado por `Timer_Start`/timestamp em Platinum.
//!
//! O contador do DS usa prescaler 64. O contador de hardware é de 16 bits e
//! cada overflow incrementa a parte alta do timestamp. No host, uma origem
//! monotônica independente reproduz o valor composto sem depender de uma IRQ
//! simulada nem da frequência com que o chamador consulta o relógio.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::frame_clock::{SYSTEM_CLOCK_HZ, TICK_DIVISOR};
use crate::os_tick::elapsed_nanos_to_ds_ticks;

/// Erros do relógio Timer 3 hospedeiro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Timer3ClockError {
    /// O Timer 3 ainda não recebeu uma chamada de início.
    NotStarted,
    /// A amostra monotônica recebida é anterior à última amostra aceita.
    MonotonicTimeWentBackwards {
        /// Última amostra aceita, em nanossegundos.
        previous_nanos: u64,
        /// Amostra regressiva recebida, em nanossegundos.
        current_nanos: u64,
    },
}

impl Display for Timer3ClockError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotStarted => formatter.write_str("Timer 3 ainda não foi iniciado"),
            Self::MonotonicTimeWentBackwards {
                previous_nanos,
                current_nanos,
            } => write!(
                formatter,
                "relógio monotônico regrediu de {previous_nanos} ns para {current_nanos} ns"
            ),
        }
    }
}

impl Error for Timer3ClockError {}

/// Timer 3 emulado por tempo monotônico do host.
///
/// O timestamp retornado representa o contador de 64 bits formado por
/// `(overflow_count << 16) | counter_low` no código de Platinum. Cada unidade
/// equivale a um incremento do Timer 3 com prescaler 64.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Timer3Clock {
    epoch_nanos: Option<u64>,
    last_nanos: Option<u64>,
    timestamp: u64,
}

impl Timer3Clock {
    /// Cria o Timer 3 parado.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            epoch_nanos: None,
            last_nanos: None,
            timestamp: 0,
        }
    }

    /// Inicia ou reinicia o Timer 3 na amostra monotônica recebida.
    ///
    /// Equivale ao efeito observável de zerar o contador baixo e a contagem de
    /// overflows em `Timer_Start`. O registro de IRQ físico continua sendo
    /// responsabilidade de uma futura ponte de plataforma.
    pub fn start(&mut self, monotonic_nanos: u64) {
        self.epoch_nanos = Some(monotonic_nanos);
        self.last_nanos = Some(monotonic_nanos);
        self.timestamp = 0;
    }

    /// Para o modelo e descarta a origem atual.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Atualiza o timestamp usando uma amostra monotônica.
    ///
    /// A contagem é calculada desde a origem, e não somada entre amostras; isso
    /// evita deriva e preserva os overflows mesmo quando uma amostra atravessa
    /// mais de uma volta do contador de 16 bits.
    pub fn sample(&mut self, monotonic_nanos: u64) -> Result<u64, Timer3ClockError> {
        let Some(previous_nanos) = self.last_nanos else {
            return Err(Timer3ClockError::NotStarted);
        };

        if monotonic_nanos < previous_nanos {
            return Err(Timer3ClockError::MonotonicTimeWentBackwards {
                previous_nanos,
                current_nanos: monotonic_nanos,
            });
        }

        let epoch_nanos = self.epoch_nanos.unwrap_or(monotonic_nanos);
        self.timestamp = elapsed_nanos_to_ds_ticks(monotonic_nanos - epoch_nanos);
        self.last_nanos = Some(monotonic_nanos);
        Ok(self.timestamp)
    }

    /// Retorna o último timestamp amostrado; zero após `start`.
    #[must_use]
    pub const fn timestamp(&self) -> Option<u64> {
        if self.epoch_nanos.is_some() {
            Some(self.timestamp)
        } else {
            None
        }
    }

    /// Retorna o contador baixo de 16 bits, como o registrador Timer 3.
    #[must_use]
    pub fn counter_low(&self) -> Option<u16> {
        self.timestamp()
            .map(|value| u16::try_from(value & u64::from(u16::MAX)).unwrap_or_default())
    }

    /// Retorna a quantidade de overflows acumulados na parte alta.
    #[must_use]
    pub const fn overflow_count(&self) -> Option<u64> {
        if self.epoch_nanos.is_some() {
            Some(self.timestamp >> 16)
        } else {
            None
        }
    }

    /// Converte ticks do Timer 3 em milissegundos pela razão de clock DS.
    ///
    /// Usa aritmética inteira de 128 bits e arredonda para baixo. A equivalência
    /// exata com as macros de conversão do SDK deverá ser confirmada pelo probe
    /// C antes da exportação da ABI.
    #[must_use]
    pub fn ticks_to_milliseconds(ticks: u64) -> u64 {
        let numerator = u128::from(ticks) * u128::from(TICK_DIVISOR) * 1_000_u128;
        let milliseconds = numerator / u128::from(SYSTEM_CLOCK_HZ);
        u64::try_from(milliseconds).unwrap_or(u64::MAX)
    }

    /// Converte ticks do Timer 3 em segundos pela razão de clock DS.
    ///
    /// Usa aritmética inteira e arredonda para baixo; a compatibilidade exata
    /// com `OS_TicksToSeconds` depende de validação por probe C.
    #[must_use]
    pub fn ticks_to_seconds(ticks: u64) -> u64 {
        let seconds = u128::from(ticks) * u128::from(TICK_DIVISOR) / u128::from(SYSTEM_CLOCK_HZ);
        u64::try_from(seconds).unwrap_or(u64::MAX)
    }
}

/// Tracks Timer 3 counter overflows until the host dispatcher accepts one IRQ.
///
/// The DS interrupt flag is a bit, not a queue: additional overflows while the
/// bit is pending coalesce into the same interrupt. The platform poller resets
/// this tracker whenever Timer_Start establishes a new timer epoch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Timer3OverflowTracker {
    observed_overflows: u64,
    pending: bool,
}

impl Timer3OverflowTracker {
    /// Creates a tracker at overflow count zero with no pending interrupt.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            observed_overflows: 0,
            pending: false,
        }
    }

    /// Resets the tracker for a newly started Timer 3 epoch.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Observes the cumulative overflow count and latches a new pending IRQ.
    ///
    /// Returns whether an interrupt is pending. If more than one overflow has
    /// occurred before delivery, they coalesce as one pending hardware flag.
    #[must_use]
    pub fn observe(&mut self, overflow_count: u64) -> bool {
        if overflow_count > self.observed_overflows {
            self.observed_overflows = overflow_count;
            self.pending = true;
        }
        self.pending
    }

    /// Returns whether the most recently observed overflow is still pending.
    #[must_use]
    pub const fn is_pending(&self) -> bool {
        self.pending
    }

    /// Clears the pending bit after the host dispatcher accepts the IRQ.
    pub fn mark_delivered(&mut self) {
        self.pending = false;
    }
}
#[cfg(test)]
mod tests {
    use super::{Timer3Clock, Timer3ClockError, Timer3OverflowTracker};

    #[test]
    fn timer_must_be_started_before_sampling() {
        let mut timer = Timer3Clock::new();
        assert_eq!(timer.timestamp(), None);
        assert_eq!(timer.sample(10), Err(Timer3ClockError::NotStarted));
    }

    #[test]
    fn start_establishes_zero_and_first_sample_is_stable() {
        let mut timer = Timer3Clock::new();
        timer.start(9_000_000);
        assert_eq!(timer.timestamp(), Some(0));
        assert_eq!(timer.counter_low(), Some(0));
        assert_eq!(timer.overflow_count(), Some(0));
        assert_eq!(timer.sample(9_000_000).unwrap(), 0);
    }

    #[test]
    fn elapsed_time_advances_without_read_count_drift() {
        let mut timer = Timer3Clock::new();
        timer.start(0);
        let expected = timer.sample(60_000).unwrap();
        for _ in 0..10_000 {
            assert_eq!(timer.sample(60_000).unwrap(), expected);
        }
    }

    #[test]
    fn timestamp_preserves_the_16_bit_overflow_boundary() {
        let mut timer = Timer3Clock::new();
        timer.start(0);
        let timestamp = timer.sample(125_200_000).unwrap();
        assert!(timestamp >= 65_536);
        assert_eq!(timer.overflow_count(), Some(timestamp >> 16));
        assert_eq!(
            timer.counter_low(),
            Some(u16::try_from(timestamp & 0xffff).unwrap())
        );
    }

    #[test]
    fn restart_resets_low_and_high_timestamp_parts() {
        let mut timer = Timer3Clock::new();
        timer.start(0);
        timer.sample(500_000_000).unwrap();
        assert!(timer.overflow_count().unwrap() > 0);

        timer.start(700_000_000);
        assert_eq!(timer.timestamp(), Some(0));
        assert_eq!(timer.overflow_count(), Some(0));
        assert_eq!(timer.sample(700_000_000).unwrap(), 0);
    }

    #[test]
    fn backwards_sample_is_rejected_without_mutating_timestamp() {
        let mut timer = Timer3Clock::new();
        timer.start(100);
        let accepted = timer.sample(1_000_000).unwrap();

        assert_eq!(
            timer.sample(999_999),
            Err(Timer3ClockError::MonotonicTimeWentBackwards {
                previous_nanos: 1_000_000,
                current_nanos: 999_999,
            })
        );
        assert_eq!(timer.timestamp(), Some(accepted));
    }

    #[test]
    fn reset_requires_a_new_start() {
        let mut timer = Timer3Clock::new();
        timer.start(0);
        timer.sample(1_000_000).unwrap();
        timer.reset();
        assert_eq!(timer.timestamp(), None);
        assert_eq!(timer.sample(2_000_000), Err(Timer3ClockError::NotStarted));
    }

    #[test]
    fn tick_conversions_use_fractional_ds_clock_without_early_rounding() {
        assert_eq!(Timer3Clock::ticks_to_milliseconds(523_655), 999);
        assert_eq!(Timer3Clock::ticks_to_milliseconds(523_656), 1_000);
        assert_eq!(Timer3Clock::ticks_to_seconds(523_655), 0);
        assert_eq!(Timer3Clock::ticks_to_seconds(523_656), 1);
    }
    #[test]
    fn overflow_tracker_coalesces_events_until_dispatch_accepts_one() {
        let mut tracker = Timer3OverflowTracker::new();

        assert!(!tracker.observe(0));
        assert!(tracker.observe(1));
        assert!(tracker.observe(3));
        assert!(tracker.is_pending());

        tracker.mark_delivered();
        assert!(!tracker.is_pending());
        assert!(!tracker.observe(3));
        assert!(tracker.observe(4));
    }

    #[test]
    fn overflow_tracker_resets_for_a_new_timer_epoch() {
        let mut tracker = Timer3OverflowTracker::new();
        assert!(tracker.observe(8));
        tracker.mark_delivered();

        tracker.reset();
        assert!(!tracker.observe(0));
        assert!(tracker.observe(1));
    }
}
