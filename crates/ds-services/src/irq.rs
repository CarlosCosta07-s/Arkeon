//! Flags de interrupção hospedeiras e espera bloqueante.
//!
//! Esta estrutura modela a parte de sinalização/espera usada por caminhos
//! como `OS_SetIrqCheckFlag` e `OS_WaitIrq`. Ela não registra handlers,
//! não habilita IRQs de hardware e não define valores numéricos de máscaras
//! Nintendo DS. A camada de compatibilidade deve passar máscaras auditadas.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::ops::{BitOr, BitOrAssign};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

/// Máscara opaca de flags de IRQ.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct IrqMask(u32);

impl IrqMask {
    /// Cria uma máscara a partir dos bits definidos pelo adaptador chamador.
    #[must_use]
    pub const fn new(bits: u32) -> Self {
        Self(bits)
    }

    /// Retorna os bits brutos para diagnósticos e fronteiras ABI.
    #[must_use]
    pub const fn bits(self) -> u32 {
        self.0
    }

    /// Indica se nenhum bit foi selecionado.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Retorna somente os bits compartilhados entre duas máscaras.
    #[must_use]
    pub const fn intersection(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    /// Indica se as máscaras compartilham ao menos um bit.
    #[must_use]
    pub const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
}

impl BitOr for IrqMask {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for IrqMask {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

/// Erros de uso da fila de flags de IRQ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IrqWaitError {
    /// Operações de sinalização/espera exigem ao menos um bit.
    EmptyMask,
    /// A espera vinculada à sessão não conseguiu entregar o token Nitro.
    SchedulerHandoff,
}

impl Display for IrqWaitError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyMask => formatter.write_str("IRQ mask must contain at least one bit"),
            Self::SchedulerHandoff => {
                formatter.write_str("não foi possível entregar o token do scheduler para IRQ")
            }
        }
    }
}

impl Error for IrqWaitError {}

#[derive(Debug, Default)]
struct IrqState {
    pending: IrqMask,
}

/// Latch thread-safe de flags de interrupção do runtime.
///
/// A sinalização é latched: se ocorrer antes da chamada de espera, a próxima
/// espera correspondente ainda observa a flag. `wait_for_any` usa semântica
/// de qualquer bit selecionado, suficiente para os caminhos VBlank auditados
/// de Platinum, que passam uma única máscara de interrupção por chamada.
///
/// Com `clear=true`, os bits observados são consumidos atomicamente pelo
/// primeiro waiter que os obtiver. Com `clear=false`, permanecem pendentes e
/// esperas subsequentes podem retornar imediatamente até serem limpos
/// explicitamente ou consumidos por outra espera com clear.
///
/// A implementação não executa callbacks sob o lock e não simula o estado de
/// habilitação de IRQs globais ou por máscara. O produtor sinaliza somente
/// eventos que o adaptador hospedeiro já decidiu entregar ao runtime.
#[derive(Debug, Default)]
pub struct IrqWaitQueue {
    state: Mutex<IrqState>,
    changed: Condvar,
}

impl IrqWaitQueue {
    /// Cria uma fila sem flags pendentes.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn lock_state(&self) -> MutexGuard<'_, IrqState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait_state<'a>(&self, state: MutexGuard<'a, IrqState>) -> MutexGuard<'a, IrqState> {
        self.changed
            .wait(state)
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Sinaliza todos os bits informados, preservando flags já pendentes.
    ///
    /// Desperta todos os waiters; cada waiter reavalia sua máscara sob o lock.
    pub fn signal(&self, mask: IrqMask) -> Result<(), IrqWaitError> {
        if mask.is_empty() {
            return Err(IrqWaitError::EmptyMask);
        }

        let mut state = self.lock_state();
        state.pending |= mask;
        drop(state);
        self.changed.notify_all();
        Ok(())
    }

    /// Retorna as flags pendentes sem consumi-las.
    #[must_use]
    pub fn pending(&self) -> IrqMask {
        self.lock_state().pending
    }

    /// Limpa explicitamente os bits da máscara e retorna quais estavam ativos.
    pub fn clear(&self, mask: IrqMask) -> Result<IrqMask, IrqWaitError> {
        if mask.is_empty() {
            return Err(IrqWaitError::EmptyMask);
        }

        let mut state = self.lock_state();
        let cleared = state.pending.intersection(mask);
        state.pending = IrqMask::new(state.pending.bits() & !mask.bits());
        Ok(cleared)
    }

    /// Consulta flags pendentes e opcionalmente as consome sem bloquear.
    pub fn try_wait_for_any(
        &self,
        mask: IrqMask,
        clear: bool,
    ) -> Result<Option<IrqMask>, IrqWaitError> {
        if mask.is_empty() {
            return Err(IrqWaitError::EmptyMask);
        }

        let mut state = self.lock_state();
        let observed = state.pending.intersection(mask);
        if observed.is_empty() {
            return Ok(None);
        }

        if clear {
            state.pending = IrqMask::new(state.pending.bits() & !observed.bits());
        }
        Ok(Some(observed))
    }

    /// Bloqueia até que qualquer bit selecionado esteja pendente.
    ///
    /// A verificação e o consumo são feitos sob o mesmo lock, evitando perder
    /// uma sinalização entre a checagem e a suspensão na Condvar. Sinalizações
    /// anteriores à espera também são observadas, pois as flags permanecem
    /// latched até serem consumidas/limpas.
    pub fn wait_for_any(&self, mask: IrqMask, clear: bool) -> Result<IrqMask, IrqWaitError> {
        if mask.is_empty() {
            return Err(IrqWaitError::EmptyMask);
        }

        let mut state = self.lock_state();
        loop {
            let observed = state.pending.intersection(mask);
            if !observed.is_empty() {
                if clear {
                    state.pending = IrqMask::new(state.pending.bits() & !observed.bits());
                }
                return Ok(observed);
            }
            state = self.wait_state(state);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{IrqMask, IrqWaitError, IrqWaitQueue};
    use std::sync::{Arc, Barrier, mpsc};
    use std::thread;
    use std::time::Duration;

    #[test]
    fn rejects_empty_masks() {
        let queue = IrqWaitQueue::new();
        assert_eq!(queue.signal(IrqMask::new(0)), Err(IrqWaitError::EmptyMask));
        assert_eq!(queue.clear(IrqMask::new(0)), Err(IrqWaitError::EmptyMask));
        assert_eq!(
            queue.try_wait_for_any(IrqMask::new(0), true),
            Err(IrqWaitError::EmptyMask)
        );
        assert_eq!(
            queue.wait_for_any(IrqMask::new(0), true),
            Err(IrqWaitError::EmptyMask)
        );
    }

    #[test]
    fn signal_before_wait_is_latched_and_consumed() {
        let queue = IrqWaitQueue::new();
        let vblank = IrqMask::new(0b0001);

        queue.signal(vblank).unwrap();

        assert_eq!(queue.pending(), vblank);
        assert_eq!(queue.wait_for_any(vblank, true), Ok(vblank));
        assert_eq!(queue.pending(), IrqMask::new(0));
    }

    #[test]
    fn clear_true_consumes_only_the_observed_matching_bits() {
        let queue = IrqWaitQueue::new();
        let vblank = IrqMask::new(0b0001);
        let timer = IrqMask::new(0b0010);

        queue.signal(vblank | timer).unwrap();

        assert_eq!(queue.wait_for_any(vblank, true), Ok(vblank));
        assert_eq!(queue.pending(), timer);
        assert_eq!(queue.wait_for_any(timer, true), Ok(timer));
        assert_eq!(queue.pending(), IrqMask::new(0));
    }

    #[test]
    fn clear_false_preserves_the_latched_flag() {
        let queue = IrqWaitQueue::new();
        let vblank = IrqMask::new(0b0001);
        queue.signal(vblank).unwrap();

        assert_eq!(queue.wait_for_any(vblank, false), Ok(vblank));
        assert_eq!(queue.try_wait_for_any(vblank, false), Ok(Some(vblank)));
        assert_eq!(queue.pending(), vblank);
        assert_eq!(queue.clear(vblank), Ok(vblank));
        assert_eq!(queue.pending(), IrqMask::new(0));
    }

    #[test]
    fn try_wait_returns_none_until_a_matching_flag_is_pending() {
        let queue = IrqWaitQueue::new();
        let vblank = IrqMask::new(0b0001);
        let timer = IrqMask::new(0b0010);

        assert_eq!(queue.try_wait_for_any(vblank, true), Ok(None));
        queue.signal(timer).unwrap();
        assert_eq!(queue.try_wait_for_any(vblank, true), Ok(None));
        assert_eq!(queue.try_wait_for_any(timer, true), Ok(Some(timer)));
    }

    #[test]
    fn blocked_waiter_wakes_after_matching_signal() {
        let queue = Arc::new(IrqWaitQueue::new());
        let barrier = Arc::new(Barrier::new(2));
        let (sender, receiver) = mpsc::channel();
        let vblank = IrqMask::new(0b0001);

        let worker_queue = Arc::clone(&queue);
        let worker_barrier = Arc::clone(&barrier);
        let worker = thread::spawn(move || {
            worker_barrier.wait();
            let result = worker_queue.wait_for_any(vblank, true);
            sender.send(result).unwrap();
        });

        barrier.wait();
        queue.signal(vblank).unwrap();

        assert_eq!(
            receiver.recv_timeout(Duration::from_secs(2)).unwrap(),
            Ok(vblank)
        );
        worker.join().unwrap();
        assert_eq!(queue.pending(), IrqMask::new(0));
    }

    #[test]
    fn unrelated_signal_does_not_release_waiter() {
        let queue = Arc::new(IrqWaitQueue::new());
        let barrier = Arc::new(Barrier::new(2));
        let (sender, receiver) = mpsc::channel();
        let vblank = IrqMask::new(0b0001);
        let timer = IrqMask::new(0b0010);

        let worker_queue = Arc::clone(&queue);
        let worker_barrier = Arc::clone(&barrier);
        let worker = thread::spawn(move || {
            worker_barrier.wait();
            let result = worker_queue.wait_for_any(vblank, true);
            sender.send(result).unwrap();
        });

        barrier.wait();
        queue.signal(timer).unwrap();
        assert!(receiver.recv_timeout(Duration::from_millis(30)).is_err());

        queue.signal(vblank).unwrap();
        assert_eq!(
            receiver.recv_timeout(Duration::from_secs(2)).unwrap(),
            Ok(vblank)
        );
        worker.join().unwrap();
        assert_eq!(queue.pending(), timer);
    }

    #[test]
    fn multiple_flags_can_be_signalled_without_losing_previous_bits() {
        let queue = IrqWaitQueue::new();
        let first = IrqMask::new(0b0001);
        let second = IrqMask::new(0b0100);

        queue.signal(first).unwrap();
        queue.signal(second).unwrap();

        assert_eq!(queue.pending(), first | second);
        assert_eq!(queue.clear(first | second), Ok(first | second));
        assert_eq!(queue.pending(), IrqMask::new(0));
    }
}
