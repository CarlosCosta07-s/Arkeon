//! Fila determinística de alarmes baseada nos ticks do relógio do DS.
//!
//! O serviço não consulta o relógio do host nem executa callbacks. O runtime
//! fornece o tick atual e recebe eventos vencidos para despachá-los fora da
//! fila. Alarmes periódicos mantêm a fase original e coalescem períodos
//! perdidos em vez de gerar uma rajada de callbacks atrasados.

use std::collections::{BTreeMap, HashMap};
use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::num::NonZeroU64;

/// Identificador opaco e monotônico de um alarme agendado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AlarmId(u64);

impl AlarmId {
    /// Retorna o valor numérico do identificador para diagnóstico.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Evento de alarme que venceu durante uma chamada a AlarmQueue::poll_due.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlarmEvent {
    id: AlarmId,
    scheduled_tick: u64,
    fired_at_tick: u64,
    repeating: bool,
    missed_periods: u64,
    next_deadline: Option<u64>,
}

impl AlarmEvent {
    /// Identificador do alarme que venceu.
    #[must_use]
    pub const fn id(self) -> AlarmId {
        self.id
    }

    /// Prazo nominal do evento, antes de qualquer coalescência periódica.
    #[must_use]
    pub const fn scheduled_tick(self) -> u64 {
        self.scheduled_tick
    }

    /// Tick informado pelo runtime quando o evento foi retirado da fila.
    #[must_use]
    pub const fn fired_at_tick(self) -> u64 {
        self.fired_at_tick
    }

    /// Indica se o alarme foi originalmente agendado como periódico.
    #[must_use]
    pub const fn is_repeating(self) -> bool {
        self.repeating
    }

    /// Quantidade de períodos adicionais que já tinham vencido e foram
    /// coalescidos neste evento. Alarmes únicos sempre retornam zero.
    #[must_use]
    pub const fn missed_periods(self) -> u64 {
        self.missed_periods
    }

    /// Próximo prazo, quando um alarme periódico foi reagendado com sucesso.
    ///
    /// None significa que o alarme era único ou que o próximo prazo excederia
    /// u64::MAX; neste último caso, o evento atual ainda é entregue e o alarme
    /// periódico é desarmado para evitar overflow ou repetição infinita.
    #[must_use]
    pub const fn next_deadline(self) -> Option<u64> {
        self.next_deadline
    }
}

/// Erros de agendamento da fila de alarmes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlarmError {
    /// A soma do tick atual e do atraso excederia u64::MAX.
    DeadlineOverflow,
    /// Os identificadores monotônicos de alarme foram esgotados.
    IdentifierExhausted,
}

impl Display for AlarmError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::DeadlineOverflow => {
                formatter.write_str("alarm deadline exceeds the u64 tick range")
            }
            Self::IdentifierExhausted => formatter.write_str("alarm identifiers are exhausted"),
        }
    }
}

impl Error for AlarmError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ScheduledAlarm {
    id: AlarmId,
    deadline: u64,
    period: Option<NonZeroU64>,
}

/// Fila determinística de alarmes de uso único e periódicos.
///
/// Os prazos são expressos em ticks fornecidos pelo runtime, normalmente pelo
/// método tick do FrameClock. A estrutura não lê tempo real, não cria threads
/// e não executa callbacks; o chamador decide quando despachar os AlarmEvent
/// retornados por poll_due.
#[derive(Debug)]
pub struct AlarmQueue {
    by_deadline: BTreeMap<(u64, u64), ScheduledAlarm>,
    by_id: HashMap<AlarmId, u64>,
    next_id: u64,
}

impl Default for AlarmQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl AlarmQueue {
    /// Cria uma fila vazia.
    #[must_use]
    pub fn new() -> Self {
        Self {
            by_deadline: BTreeMap::new(),
            by_id: HashMap::new(),
            next_id: 1,
        }
    }

    /// Agenda um alarme único para um tick absoluto.
    ///
    /// Se deadline já tiver passado, o evento será retornado na próxima
    /// chamada a poll_due cujo tick atual seja pelo menos esse prazo.
    pub fn schedule_once_at(&mut self, deadline: u64) -> Result<AlarmId, AlarmError> {
        self.insert(deadline, None)
    }

    /// Agenda um alarme único após delay ticks a partir de now.
    ///
    /// Um atraso zero é permitido e vence na próxima consulta feita no mesmo
    /// tick ou em um tick posterior.
    pub fn schedule_once_after(&mut self, now: u64, delay: u64) -> Result<AlarmId, AlarmError> {
        let deadline = now.checked_add(delay).ok_or(AlarmError::DeadlineOverflow)?;
        self.schedule_once_at(deadline)
    }

    /// Agenda um alarme periódico com prazo inicial absoluto e período não nulo.
    ///
    /// O próximo prazo permanece alinhado ao prazo inicial, mesmo quando uma
    /// consulta chega atrasada. Períodos já vencidos são coalescidos em um único
    /// evento por chamada a poll_due.
    pub fn schedule_repeating_at(
        &mut self,
        first_deadline: u64,
        period: NonZeroU64,
    ) -> Result<AlarmId, AlarmError> {
        self.insert(first_deadline, Some(period))
    }

    /// Agenda um alarme periódico após o atraso inicial informado.
    pub fn schedule_repeating_after(
        &mut self,
        now: u64,
        first_delay: u64,
        period: NonZeroU64,
    ) -> Result<AlarmId, AlarmError> {
        let first_deadline = now
            .checked_add(first_delay)
            .ok_or(AlarmError::DeadlineOverflow)?;
        self.schedule_repeating_at(first_deadline, period)
    }

    fn insert(&mut self, deadline: u64, period: Option<NonZeroU64>) -> Result<AlarmId, AlarmError> {
        let id = AlarmId(self.next_id);
        let next_id = self
            .next_id
            .checked_add(1)
            .ok_or(AlarmError::IdentifierExhausted)?;

        self.by_deadline.insert(
            (deadline, id.0),
            ScheduledAlarm {
                id,
                deadline,
                period,
            },
        );
        self.by_id.insert(id, deadline);
        self.next_id = next_id;
        Ok(id)
    }

    /// Cancela um alarme pendente.
    ///
    /// Retorna true quando o identificador estava ativo e false quando ele já
    /// havia vencido, sido cancelado ou nunca foi emitido por esta fila.
    pub fn cancel(&mut self, id: AlarmId) -> bool {
        let Some(deadline) = self.by_id.remove(&id) else {
            return false;
        };
        self.by_deadline.remove(&(deadline, id.0)).is_some()
    }

    /// Retira e retorna todos os alarmes cujo prazo seja menor ou igual a now.
    ///
    /// A ordem é determinística: prazo nominal crescente e, em caso de empate,
    /// identificador crescente. Um alarme periódico vencido gera no máximo um
    /// evento nesta chamada; os períodos adicionais já vencidos são informados
    /// por AlarmEvent::missed_periods. Nenhum callback é executado aqui.
    pub fn poll_due(&mut self, now: u64) -> Vec<AlarmEvent> {
        let mut events = Vec::new();

        while let Some((&key, _)) = self.by_deadline.first_key_value() {
            let (deadline, _) = key;
            if deadline > now {
                break;
            }

            let alarm = self
                .by_deadline
                .remove(&key)
                .expect("the key was read from the same deadline map");

            let mut missed_periods = 0;
            let mut next_deadline = None;
            if let Some(period) = alarm.period {
                let period_ticks = period.get();
                missed_periods = (now - alarm.deadline) / period_ticks;
                let intervals = missed_periods.checked_add(1);
                next_deadline = intervals
                    .and_then(|count| period_ticks.checked_mul(count))
                    .and_then(|delta| alarm.deadline.checked_add(delta));

                if let Some(next) = next_deadline {
                    self.by_deadline.insert(
                        (next, alarm.id.0),
                        ScheduledAlarm {
                            deadline: next,
                            ..alarm
                        },
                    );
                    self.by_id.insert(alarm.id, next);
                } else {
                    self.by_id.remove(&alarm.id);
                }
            } else {
                self.by_id.remove(&alarm.id);
            }

            events.push(AlarmEvent {
                id: alarm.id,
                scheduled_tick: alarm.deadline,
                fired_at_tick: now,
                repeating: alarm.period.is_some(),
                missed_periods,
                next_deadline,
            });
        }

        events
    }

    /// Quantidade de alarmes atualmente pendentes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    /// Indica se não há alarmes pendentes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    /// Retorna o próximo prazo absoluto, se houver alarmes pendentes.
    #[must_use]
    pub fn next_deadline(&self) -> Option<u64> {
        self.by_deadline
            .first_key_value()
            .map(|((deadline, _), _)| *deadline)
    }
}

#[cfg(test)]
mod tests {
    use super::{AlarmError, AlarmQueue};
    use std::num::NonZeroU64;

    #[test]
    fn one_shot_alarm_does_not_fire_before_its_deadline() {
        let mut queue = AlarmQueue::new();
        let id = queue.schedule_once_at(100).unwrap();

        assert!(queue.poll_due(99).is_empty());
        let events = queue.poll_due(100);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].id(), id);
        assert_eq!(events[0].scheduled_tick(), 100);
        assert_eq!(events[0].fired_at_tick(), 100);
        assert!(!events[0].is_repeating());
        assert_eq!(events[0].missed_periods(), 0);
        assert_eq!(events[0].next_deadline(), None);
        assert!(queue.is_empty());
    }

    #[test]
    fn overdue_one_shot_fires_on_the_first_poll_after_deadline() {
        let mut queue = AlarmQueue::new();
        let id = queue.schedule_once_after(10, 5).unwrap();

        assert_eq!(queue.poll_due(20)[0].id(), id);
        assert_eq!(queue.len(), 0);
    }

    #[test]
    fn same_deadline_events_are_returned_in_identifier_order() {
        let mut queue = AlarmQueue::new();
        let first = queue.schedule_once_at(25).unwrap();
        let second = queue.schedule_once_at(25).unwrap();
        let third = queue.schedule_once_at(25).unwrap();

        let events = queue.poll_due(25);
        assert_eq!(
            events.iter().map(|event| event.id()).collect::<Vec<_>>(),
            vec![first, second, third]
        );
    }

    #[test]
    fn cancel_removes_only_the_selected_alarm() {
        let mut queue = AlarmQueue::new();
        let first = queue.schedule_once_at(10).unwrap();
        let second = queue.schedule_once_at(20).unwrap();

        assert!(queue.cancel(first));
        assert!(!queue.cancel(first));
        assert_eq!(queue.len(), 1);
        assert_eq!(queue.next_deadline(), Some(20));
        assert_eq!(queue.poll_due(20)[0].id(), second);
    }

    #[test]
    fn cancel_repeating_alarm_after_rearm_prevents_future_events() {
        let mut queue = AlarmQueue::new();
        let id = queue
            .schedule_repeating_at(10, NonZeroU64::new(5).unwrap())
            .unwrap();

        let events = queue.poll_due(10);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].next_deadline(), Some(15));
        assert_eq!(queue.next_deadline(), Some(15));

        assert!(queue.cancel(id));
        assert_eq!(queue.len(), 0);
        assert!(queue.poll_due(100).is_empty());
    }

    #[test]
    fn repeating_alarm_keeps_phase_and_coalesces_missed_periods() {
        let mut queue = AlarmQueue::new();
        let period = NonZeroU64::new(10).unwrap();
        let id = queue.schedule_repeating_at(10, period).unwrap();

        let first = queue.poll_due(35);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].id(), id);
        assert_eq!(first[0].scheduled_tick(), 10);
        assert_eq!(first[0].missed_periods(), 2);
        assert_eq!(first[0].next_deadline(), Some(40));
        assert_eq!(queue.next_deadline(), Some(40));
        assert!(queue.poll_due(39).is_empty());

        let second = queue.poll_due(40);
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].scheduled_tick(), 40);
        assert_eq!(second[0].missed_periods(), 0);
        assert_eq!(second[0].next_deadline(), Some(50));
    }

    #[test]
    fn zero_delay_is_due_immediately_and_zero_period_is_unrepresentable() {
        let mut queue = AlarmQueue::new();
        queue.schedule_once_after(7, 0).unwrap();
        assert_eq!(queue.poll_due(7).len(), 1);
        assert!(NonZeroU64::new(0).is_none());
    }

    #[test]
    fn deadline_overflow_is_reported_without_inserting_an_alarm() {
        let mut queue = AlarmQueue::new();
        assert_eq!(
            queue.schedule_once_after(u64::MAX, 1),
            Err(AlarmError::DeadlineOverflow)
        );
        assert_eq!(queue.len(), 0);
        assert_eq!(
            queue.schedule_repeating_after(u64::MAX - 1, 2, NonZeroU64::new(1).unwrap()),
            Err(AlarmError::DeadlineOverflow)
        );
        assert_eq!(queue.len(), 0);
    }

    #[test]
    fn repeating_alarm_is_disarmed_after_the_next_deadline_would_overflow() {
        let mut queue = AlarmQueue::new();
        let id = queue
            .schedule_repeating_at(u64::MAX - 2, NonZeroU64::new(2).unwrap())
            .unwrap();

        let events = queue.poll_due(u64::MAX);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].id(), id);
        assert!(events[0].is_repeating());
        assert_eq!(events[0].missed_periods(), 1);
        assert_eq!(events[0].next_deadline(), None);
        assert!(queue.is_empty());
    }

    #[test]
    fn identifier_exhaustion_does_not_mutate_the_queue() {
        let mut queue = AlarmQueue::new();
        queue.next_id = u64::MAX;

        assert_eq!(
            queue.schedule_once_at(1),
            Err(AlarmError::IdentifierExhausted)
        );
        assert!(queue.is_empty());
        assert_eq!(queue.next_id, u64::MAX);
    }
}
