//! Pacing determinístico na cadência física do Nintendo DS.
//!
//! O módulo calcula prazos absolutos a partir de uma época monotônica. Ele não
//! dorme nem cria threads: a plataforma aguarda o prazo retornado e então pede
//! o próximo frame. Isso permite testar a temporização sem janela ou dispositivo.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::frame_clock::{CLOCKS_PER_FRAME, SYSTEM_CLOCK_HZ};

/// Quantidade de frames de atraso tolerada antes de reancorar a cadência.
pub const RESYNC_AFTER_LATE_FRAMES: u64 = 4;

const PERIOD_NUMERATOR: u128 = CLOCKS_PER_FRAME as u128 * 1_000_000_000;
const PERIOD_DENOMINATOR: u128 = SYSTEM_CLOCK_HZ as u128;
const RESYNC_THRESHOLD_NUMERATOR: u128 =
    RESYNC_AFTER_LATE_FRAMES as u128 * PERIOD_NUMERATOR;

/// Erros encontrados ao calcular prazos de apresentação.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FramePacerError {
    /// A amostra do relógio monotônico regrediu.
    MonotonicClockRegressed {
        /// Amostra aceita anteriormente.
        previous_nanos: u64,
        /// Amostra recebida agora.
        current_nanos: u64,
    },
    /// O contador de frames agendados esgotou sua faixa.
    FrameCounterExhausted,
    /// O contador de reancoragens esgotou sua faixa.
    ResynchronizationCounterExhausted,
    /// O prazo absoluto não cabe em nanossegundos de 64 bits.
    DeadlineOverflow,
}

impl Display for FramePacerError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::MonotonicClockRegressed {
                previous_nanos,
                current_nanos,
            } => write!(
                formatter,
                "relógio monotônico regrediu de {previous_nanos} para {current_nanos} ns"
            ),
            Self::FrameCounterExhausted => {
                formatter.write_str("contador de frames agendados esgotado")
            }
            Self::ResynchronizationCounterExhausted => {
                formatter.write_str("contador de reancoragens esgotado")
            }
            Self::DeadlineOverflow => {
                formatter.write_str("prazo de frame excede o contador monotônico de 64 bits")
            }
        }
    }
}

impl Error for FramePacerError {}

/// Prazo absoluto do próximo frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameDeadline {
    /// Número sequencial de frames solicitado ao pacer.
    pub frame_number: u64,
    /// Prazo monotônico absoluto, em nanossegundos.
    pub deadline_nanos: u64,
    /// Indica que a cadência foi reancorada devido a atraso superior ao limite.
    pub resynchronized: bool,
}

impl FrameDeadline {
    /// Nanossegundos que ainda faltam até o prazo; zero se ele já venceu.
    #[must_use]
    pub const fn remaining_nanos(self, now_nanos: u64) -> u64 {
        self.deadline_nanos.saturating_sub(now_nanos)
    }

    /// Informa se o prazo já venceu na amostra recebida.
    #[must_use]
    pub const fn is_due(self, now_nanos: u64) -> bool {
        now_nanos >= self.deadline_nanos
    }
}

/// Pacer que preserva a razão exata do clock/frame do DS e evita deriva cumulativa.
///
/// Um frame usa 560.190 ciclos do clock de 33.513.982 Hz. Cada prazo é calculado
/// a partir da época original usando a fração completa, não somando uma duração
/// arredondada de aproximadamente 16,7 ms a cada iteração.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FramePacer {
    epoch_nanos: u64,
    epoch_frame: u64,
    issued_frames: u64,
    resynchronizations: u64,
    last_observed_nanos: u64,
}

impl FramePacer {
    /// Inicia a cadência a partir de uma amostra monotônica em nanossegundos.
    #[must_use]
    pub const fn new(epoch_nanos: u64) -> Self {
        Self {
            epoch_nanos,
            epoch_frame: 0,
            issued_frames: 0,
            resynchronizations: 0,
            last_observed_nanos: epoch_nanos,
        }
    }

    /// Calcula o próximo prazo absoluto usando a amostra monotônica atual.
    ///
    /// Se o atraso sobre o próximo prazo exceder quatro períodos completos,
    /// reancora o relógio em now_nanos e agenda um único próximo frame. Não
    /// tenta executar em rajada os frames que venceram durante uma pausa longa.
    pub fn next_deadline(
        &mut self,
        now_nanos: u64,
    ) -> Result<FrameDeadline, FramePacerError> {
        if now_nanos < self.last_observed_nanos {
            return Err(FramePacerError::MonotonicClockRegressed {
                previous_nanos: self.last_observed_nanos,
                current_nanos: now_nanos,
            });
        }
        let next_issued_frame = self
            .issued_frames
            .checked_add(1)
            .ok_or(FramePacerError::FrameCounterExhausted)?;
        let mut next_epoch_frame = self
            .epoch_frame
            .checked_add(1)
            .ok_or(FramePacerError::FrameCounterExhausted)?;

        self.last_observed_nanos = now_nanos;
        let mut deadline = self.deadline_for_epoch_frame(next_epoch_frame)?;
        let mut resynchronized = false;

        if now_nanos > deadline {
            let lateness = u128::from(now_nanos - deadline);
            if lateness * PERIOD_DENOMINATOR > RESYNC_THRESHOLD_NUMERATOR {
                self.resynchronizations = self
                    .resynchronizations
                    .checked_add(1)
                    .ok_or(FramePacerError::ResynchronizationCounterExhausted)?;
                self.epoch_nanos = now_nanos;
                self.epoch_frame = 0;
                next_epoch_frame = 1;
                deadline = self.deadline_for_epoch_frame(next_epoch_frame)?;
                resynchronized = true;
            }
        }

        self.epoch_frame = next_epoch_frame;
        self.issued_frames = next_issued_frame;

        Ok(FrameDeadline {
            frame_number: self.issued_frames,
            deadline_nanos: deadline,
            resynchronized,
        })
    }

    /// Quantidade total de prazos entregues ao loop.
    #[must_use]
    pub const fn issued_frames(&self) -> u64 {
        self.issued_frames
    }

    /// Quantidade de reancoragens por atraso longo.
    #[must_use]
    pub const fn resynchronizations(&self) -> u64 {
        self.resynchronizations
    }

    /// Época monotônica usada para a cadência atual.
    #[must_use]
    pub const fn epoch_nanos(&self) -> u64 {
        self.epoch_nanos
    }

    fn deadline_for_epoch_frame(&self, frame: u64) -> Result<u64, FramePacerError> {
        let elapsed = rounded_frame_nanos(frame);
        let deadline = u128::from(self.epoch_nanos) + elapsed;
        u64::try_from(deadline).map_err(|_| FramePacerError::DeadlineOverflow)
    }
}

/// Duração de N frames, arredondada a partir da fração exata do hardware.
#[must_use]
pub fn rounded_frame_nanos(frame: u64) -> u128 {
    (u128::from(frame) * PERIOD_NUMERATOR + PERIOD_DENOMINATOR / 2) / PERIOD_DENOMINATOR
}

#[cfg(test)]
mod tests {
    use super::{
        FramePacer, FramePacerError, RESYNC_AFTER_LATE_FRAMES, rounded_frame_nanos,
    };
    use crate::frame_clock::{CLOCKS_PER_FRAME, SYSTEM_CLOCK_HZ};

    #[test]
    fn first_frame_deadline_matches_the_ds_period() {
        let mut pacer = FramePacer::new(10_000);
        let deadline = pacer.next_deadline(10_000).unwrap();

        assert_eq!(deadline.frame_number, 1);
        assert_eq!(deadline.deadline_nanos, 10_000 + 16_715_113);
        assert!(!deadline.resynchronized);
        assert_eq!(deadline.remaining_nanos(10_000), 16_715_113);
        assert!(!deadline.is_due(10_000));
        assert!(deadline.is_due(deadline.deadline_nanos));
    }

    #[test]
    fn absolute_deadlines_do_not_accumulate_rounded_period_drift() {
        let epoch = 1_000_000;
        let mut pacer = FramePacer::new(epoch);
        let mut last = None;

        for frame in 1..=100_000_u64 {
            let now = last.unwrap_or(epoch);
            let deadline = pacer.next_deadline(now).unwrap();
            let exact = u128::from(epoch) + rounded_frame_nanos(frame);
            assert_eq!(
                u128::from(deadline.deadline_nanos),
                exact,
                "frame {frame}"
            );
            last = Some(deadline.deadline_nanos);
        }

        assert_eq!(pacer.issued_frames(), 100_000);
        assert_eq!(pacer.resynchronizations(), 0);
    }

    #[test]
    fn frame_period_is_derived_from_exact_ds_clock_ratio() {
        let period = rounded_frame_nanos(1);
        assert_eq!(period, 16_715_113);
        let rational = u128::from(CLOCKS_PER_FRAME) * 1_000_000_000;
        assert_eq!(
            period,
            (rational + u128::from(SYSTEM_CLOCK_HZ) / 2)
                / u128::from(SYSTEM_CLOCK_HZ)
        );
    }

    #[test]
    fn long_pause_reanchors_instead_of_requesting_a_frame_backlog() {
        let epoch = 50_000;
        let mut pacer = FramePacer::new(epoch);
        let _first = pacer.next_deadline(epoch).unwrap();

        let second_deadline = epoch + u64::try_from(rounded_frame_nanos(2)).unwrap();
        let late_now = second_deadline
            + u64::try_from(rounded_frame_nanos(RESYNC_AFTER_LATE_FRAMES)).unwrap()
            + 1;
        let recovered = pacer.next_deadline(late_now).unwrap();

        assert!(recovered.resynchronized);
        assert_eq!(pacer.resynchronizations(), 1);
        assert_eq!(recovered.frame_number, 2);
        assert_eq!(
            recovered.deadline_nanos,
            late_now + u64::try_from(rounded_frame_nanos(1)).unwrap()
        );
    }

    #[test]
    fn four_frame_boundary_does_not_trigger_resynchronization() {
        let epoch = 100;
        let mut pacer = FramePacer::new(epoch);
        let _first = pacer.next_deadline(epoch).unwrap();

        let second_deadline = epoch + u64::try_from(rounded_frame_nanos(2)).unwrap();
        let four_frames_late = second_deadline
            + u64::try_from(rounded_frame_nanos(RESYNC_AFTER_LATE_FRAMES)).unwrap();
        let next = pacer.next_deadline(four_frames_late).unwrap();

        assert!(!next.resynchronized);
        assert_eq!(pacer.resynchronizations(), 0);
    }

    #[test]
    fn rejects_a_regressing_monotonic_sample_without_advancing() {
        let mut pacer = FramePacer::new(500);
        let first = pacer.next_deadline(500).unwrap();

        assert_eq!(
            pacer.next_deadline(499),
            Err(FramePacerError::MonotonicClockRegressed {
                previous_nanos: 500,
                current_nanos: 499,
            })
        );
        assert_eq!(pacer.issued_frames(), first.frame_number);
    }

    #[test]
    fn reports_deadline_overflow() {
        let mut pacer = FramePacer::new(u64::MAX - 1);
        assert_eq!(
            pacer.next_deadline(u64::MAX - 1),
            Err(FramePacerError::DeadlineOverflow)
        );
        assert_eq!(pacer.issued_frames(), 0);
    }
}
