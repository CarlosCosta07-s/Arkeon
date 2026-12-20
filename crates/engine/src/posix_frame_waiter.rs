//! Waiter POSIX baseado em deadlines absolutos CLOCK_MONOTONIC.
//!
//! Diferente de thread::sleep em cada scanline, clock_nanosleep com
//! TIMER_ABSTIME não reinicia a contagem ao ser interrompido por sinal. O
//! deadline é calculado uma vez e reutilizado até ser atingido. Isso reduz
//! deriva de espera, mas não garante a resolução/jitter do hardware DS.

use std::thread;
use std::time::Duration;

use crate::idle_frame_pump::FrameWaiter;

fn deadline_after(now: libc::timespec, duration: Duration) -> Option<libc::timespec> {
    let mut seconds = i128::from(now.tv_sec) + i128::from(duration.as_secs());
    let mut nanoseconds = i128::from(now.tv_nsec) + i128::from(duration.subsec_nanos());

    if nanoseconds >= 1_000_000_000 {
        seconds = seconds.checked_add(1)?;
        nanoseconds -= 1_000_000_000;
    }

    Some(libc::timespec {
        tv_sec: libc::time_t::try_from(seconds).ok()?,
        tv_nsec: libc::c_long::try_from(nanoseconds).ok()?,
    })
}

/// Espera POSIX com prazo absoluto no clock monotônico do sistema.
#[derive(Debug, Default, Clone, Copy)]
pub struct PosixMonotonicFrameWaiter;

impl FrameWaiter for PosixMonotonicFrameWaiter {
    fn wait_for(&self, duration: Duration) {
        if duration.is_zero() {
            return;
        }

        let mut now = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: now aponta para um timespec válido e gravável.
        if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut now) } != 0 {
            thread::sleep(duration);
            return;
        }

        let Some(deadline) = deadline_after(now, duration) else {
            thread::sleep(duration);
            return;
        };

        loop {
            // SAFETY: deadline é um timespec inicializado e remaining pode
            // ser nulo quando TIMER_ABSTIME é usado.
            let result = unsafe {
                libc::clock_nanosleep(
                    libc::CLOCK_MONOTONIC,
                    libc::TIMER_ABSTIME,
                    &deadline,
                    std::ptr::null_mut(),
                )
            };
            if result == 0 {
                return;
            }
            if result == libc::EINTR {
                continue;
            }

            // Erros de plataforma não devem encerrar o pump nem causar spin.
            thread::sleep(duration);
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::deadline_after;
    use std::time::Duration;

    #[test]
    fn deadline_addition_normalizes_nanoseconds() {
        let now = libc::timespec {
            tv_sec: 17,
            tv_nsec: 900_000_000,
        };
        let deadline = deadline_after(now, Duration::from_millis(250)).unwrap();
        assert_eq!(deadline.tv_sec, 18);
        assert_eq!(deadline.tv_nsec, 150_000_000);
    }

    #[test]
    fn deadline_addition_preserves_subsecond_precision() {
        let now = libc::timespec {
            tv_sec: 3,
            tv_nsec: 123_456_789,
        };
        let deadline = deadline_after(now, Duration::from_nanos(987_654_321)).unwrap();
        assert_eq!(deadline.tv_sec, 4);
        assert_eq!(deadline.tv_nsec, 111_111_110);
    }

    #[test]
    fn deadline_addition_rejects_time_t_overflow() {
        let now = libc::timespec {
            tv_sec: libc::time_t::MAX,
            tv_nsec: 0,
        };
        assert!(deadline_after(now, Duration::from_secs(1)).is_none());
    }
}
