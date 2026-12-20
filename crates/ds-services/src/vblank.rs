//! Serviço de publicação e espera de eventos VBlank do runtime hospedeiro.
//!
//! A origem do evento é o loop/plataforma do host ou o halt hook do boot
//! nativo. Este módulo não cria uma frequência artificial nem emula hardware:
//! publica a borda de VBlank já observada, oferece um contador monotônico e
//! acorda consumidores sem polling.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

/// Snapshot imutável do último VBlank publicado.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct VBlankSnapshot {
    /// Número de frames concluídos desde o início da sessão.
    pub frame: u64,
    /// Tick nominal do OS no limite de frame correspondente.
    pub tick: u64,
}

/// Serviço thread-safe para observar VBlank e aguardar o próximo frame.
#[derive(Debug, Default)]
pub struct VBlankService {
    state: Mutex<VBlankSnapshot>,
    changed: Condvar,
}

impl VBlankService {
    /// Cria o serviço antes do início do primeiro frame.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn lock_state(&self) -> MutexGuard<'_, VBlankSnapshot> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Retorna o último frame publicado sem bloquear.
    #[must_use]
    pub fn snapshot(&self) -> VBlankSnapshot {
        *self.lock_state()
    }

    /// Publica o evento se ele for mais recente que o snapshot atual.
    ///
    /// Retorna `true` quando um novo frame foi publicado. Eventos duplicados
    /// ou atrasados não regridem o contador e não acordam os consumidores.
    pub fn publish(&self, frame: u64, tick: u64) -> bool {
        let published = {
            let mut state = self.lock_state();
            if frame <= state.frame {
                false
            } else {
                *state = VBlankSnapshot { frame, tick };
                true
            }
        };

        if published {
            self.changed.notify_all();
        }
        published
    }

    /// Aguarda até que exista um snapshot posterior a `after_frame`.
    pub fn wait_after(&self, after_frame: u64) -> VBlankSnapshot {
        let mut state = self.lock_state();
        while state.frame <= after_frame {
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        *state
    }

    /// Consulta sem bloquear um VBlank posterior a `after_frame`.
    #[must_use]
    pub fn try_wait_after(&self, after_frame: u64) -> Option<VBlankSnapshot> {
        let snapshot = self.snapshot();
        (snapshot.frame > after_frame).then_some(snapshot)
    }
}

#[cfg(test)]
mod tests {
    use super::{VBlankService, VBlankSnapshot};
    use std::sync::{Arc, mpsc};
    use std::thread;
    use std::time::Duration;

    #[test]
    fn publishes_only_monotonic_frames_and_keeps_tick() {
        let service = VBlankService::new();

        assert!(service.publish(1, 8_752));
        assert!(!service.publish(1, 99));
        assert!(!service.publish(0, 0));
        assert!(service.publish(2, 17_504));
        assert_eq!(
            service.snapshot(),
            VBlankSnapshot {
                frame: 2,
                tick: 17_504
            }
        );
    }

    #[test]
    fn wait_after_blocks_until_a_later_vblank_is_published() {
        let service = Arc::new(VBlankService::new());
        let waiter = Arc::clone(&service);
        let (started_tx, started_rx) = mpsc::channel();

        let thread = thread::spawn(move || {
            started_tx.send(()).expect("sinalizar início da espera");
            waiter.wait_after(0)
        });

        started_rx.recv().expect("thread iniciou");
        assert_eq!(service.try_wait_after(0), None);
        service.publish(1, 8_752);

        assert_eq!(
            thread.join().expect("espera concluída"),
            VBlankSnapshot {
                frame: 1,
                tick: 8_752
            }
        );
    }

    #[test]
    fn an_already_published_frame_returns_without_waiting() {
        let service = VBlankService::new();
        service.publish(3, 26_257);

        assert_eq!(service.try_wait_after(2).unwrap().frame, 3);
        assert_eq!(service.try_wait_after(3), None);
    }

    #[test]
    fn publication_wakes_all_waiters() {
        let service = Arc::new(VBlankService::new());
        let mut waiters = Vec::new();

        for _ in 0..3 {
            let service = Arc::clone(&service);
            waiters.push(thread::spawn(move || service.wait_after(0)));
        }

        // A pequena barreira temporal apenas permite que os consumidores
        // entrem na Condvar; o evento publicado é retido no estado.
        thread::sleep(Duration::from_millis(5));
        service.publish(1, 8_752);

        for waiter in waiters {
            assert_eq!(waiter.join().unwrap().frame, 1);
        }
    }
}
