//! Modelo Rust dos quatro gerenciadores SysTask de Pokémon Platinum.
//!
//! A política foi auditada contra pret/pokeplatinum na revisão fixada pelo
//! Arkeon. Este módulo modela a semântica de ordenação, capacidade, ativação
//! tardia e mutação da lista durante callbacks; não declara layout C nem ABI.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Limite original de tarefas do gerenciador principal de Platinum.
pub const PLATINUM_MAIN_TASK_CAPACITY: u16 = 160;
/// Limite original de tarefas executadas no handler de VBlank.
pub const PLATINUM_VBLANK_TASK_CAPACITY: u16 = 32;
/// Limite original de tarefas executadas depois de VBlank.
pub const PLATINUM_POST_VBLANK_TASK_CAPACITY: u16 = 32;
/// Limite original de tarefas da fila de impressão.
pub const PLATINUM_PRINT_TASK_CAPACITY: u16 = 4;

/// Identidade monotônica de uma tarefa de sistema.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SysTaskId(u64);

impl SysTaskId {
    /// Retorna o valor numérico opaco do identificador.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Estado de ativação observado em SysTaskManager.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SysTaskState {
    /// A tarefa pode executar seu callback quando o runner a alcançar.
    Active,
    /// A tarefa foi adicionada durante uma execução e só poderá rodar no frame seguinte.
    Inactive,
}

/// Erros de capacidade e identidade do modelo SysTaskManager.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SysTaskManagerError {
    /// O limite de tarefas precisa ser positivo.
    InvalidCapacity,
    /// Todos os slots de tarefa estão ocupados.
    CapacityExhausted,
    /// O identificador monotônico de tarefa esgotou sua faixa.
    TaskIdExhausted,
    /// A identidade informada não pertence a este gerenciador.
    UnknownTask(SysTaskId),
}

impl Display for SysTaskManagerError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCapacity => formatter.write_str("capacidade SysTask precisa ser positiva"),
            Self::CapacityExhausted => formatter.write_str("capacidade do SysTaskManager esgotada"),
            Self::TaskIdExhausted => formatter.write_str("identificadores SysTask esgotados"),
            Self::UnknownTask(id) => write!(formatter, "SysTask desconhecida: {}", id.get()),
        }
    }
}

impl Error for SysTaskManagerError {}

/// Callback Rust de uma tarefa de sistema.
///
/// O parâmetro é um valor opaco fornecido ao registrar a tarefa. O callback
/// recebe acesso mutável ao gerenciador para poder adicionar, alterar ou
/// remover tarefas durante a passagem atual, como o código original.
pub type SysTaskCallback = Box<dyn FnMut(&mut SysTaskManager, SysTaskId, usize) + Send + 'static>;

/// Snapshot de diagnóstico de uma tarefa registrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SysTaskSnapshot {
    /// Identidade monotônica da tarefa.
    pub id: SysTaskId,
    /// Prioridade numérica original.
    pub priority: u32,
    /// Parâmetro opaco entregue no registro.
    pub parameter: usize,
    /// Estado Active/Inactive no momento do snapshot.
    pub state: SysTaskState,
    /// Indica se existe callback registrado ou em execução.
    pub has_callback: bool,
}

struct SysTaskRecord {
    slot: usize,
    priority: u32,
    parameter: usize,
    state: SysTaskState,
    callback: Option<SysTaskCallback>,
    callback_running: bool,
    callback_revision: u64,
}

/// Resultado resumido de uma passagem por SysTaskManager_ExecuteTasks.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SysTaskExecutionReport {
    /// Quantidade de nós visitados, incluindo os inativos reativados.
    pub visited: usize,
    /// Quantidade de callbacks efetivamente chamados.
    pub callbacks_invoked: usize,
    /// Quantidade de tarefas Inactive reativadas para o próximo frame.
    pub tasks_reactivated: usize,
    /// Indica que o runner foi ignorado porque o gerenciador estava locked.
    pub skipped_while_locked: bool,
}

/// Gerenciador de tarefas com capacidade fixa, lista estável por prioridade
/// e slots reutilizáveis em política LIFO.
pub struct SysTaskManager {
    capacity: usize,
    free_slots: Vec<usize>,
    tasks: BTreeMap<SysTaskId, SysTaskRecord>,
    order: Vec<SysTaskId>,
    current_task: Option<SysTaskId>,
    next_task: Option<SysTaskId>,
    locked: bool,
    next_id: u64,
}

impl SysTaskManager {
    /// Cria um gerenciador com a capacidade informada.
    pub fn new(max_tasks: u16) -> Result<Self, SysTaskManagerError> {
        if max_tasks == 0 {
            return Err(SysTaskManagerError::InvalidCapacity);
        }

        let capacity = usize::from(max_tasks);
        let free_slots = (0..capacity).rev().collect();

        Ok(Self {
            capacity,
            free_slots,
            tasks: BTreeMap::new(),
            order: Vec::new(),
            current_task: None,
            next_task: None,
            locked: false,
            next_id: 1,
        })
    }

    /// Retorna a capacidade original configurada.
    #[must_use]
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// Retorna quantas tarefas estão atualmente alocadas.
    #[must_use]
    pub fn len(&self) -> usize {
        self.tasks.len()
    }

    /// Informa se não há tarefas registradas.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty()
    }

    /// Retorna quantos slots ainda podem ser alocados.
    #[must_use]
    pub fn available_slots(&self) -> usize {
        self.free_slots.len()
    }

    /// Retorna as tarefas em sua ordem de execução atual.
    #[must_use]
    pub fn ordered_tasks(&self) -> Vec<SysTaskSnapshot> {
        self.order
            .iter()
            .filter_map(|id| self.snapshot(*id))
            .collect()
    }

    /// Retorna um snapshot de uma identidade ainda ativa.
    #[must_use]
    pub fn snapshot(&self, id: SysTaskId) -> Option<SysTaskSnapshot> {
        self.tasks.get(&id).map(|task| SysTaskSnapshot {
            id,
            priority: task.priority,
            parameter: task.parameter,
            state: task.state,
            has_callback: task.callback.is_some() || task.callback_running,
        })
    }

    /// Adiciona uma tarefa ordenada por prioridade crescente e desempate FIFO.
    ///
    /// Assim como SysTaskManager_AddTask, uma tarefa registrada durante um
    /// callback não executa imediatamente na passagem que a criou. Conforme
    /// sua posição na lista, ela pode ser visitada como Inactive e reativada
    /// ou permanecer Active para a passagem seguinte.
    pub fn add_task<F>(
        &mut self,
        callback: F,
        parameter: usize,
        priority: u32,
    ) -> Result<SysTaskId, SysTaskManagerError>
    where
        F: FnMut(&mut SysTaskManager, SysTaskId, usize) + Send + 'static,
    {
        if self.free_slots.is_empty() {
            return Err(SysTaskManagerError::CapacityExhausted);
        }

        self.locked = true;
        let result = self.add_task_locked(Box::new(callback), parameter, priority);
        self.locked = false;
        result
    }

    fn add_task_locked(
        &mut self,
        callback: SysTaskCallback,
        parameter: usize,
        priority: u32,
    ) -> Result<SysTaskId, SysTaskManagerError> {
        let Some(slot) = self.free_slots.pop() else {
            return Err(SysTaskManagerError::CapacityExhausted);
        };
        let id = SysTaskId(self.next_id);
        let Some(next_id) = self.next_id.checked_add(1) else {
            self.free_slots.push(slot);
            return Err(SysTaskManagerError::TaskIdExhausted);
        };
        self.next_id = next_id;

        let current_callback_present = self
            .current_task
            .and_then(|current| self.tasks.get(&current))
            .map(|current| current.callback.is_some() || current.callback_running)
            .unwrap_or(false);
        let state = if current_callback_present {
            let current_priority = self
                .current_task
                .and_then(|current| self.tasks.get(&current))
                .map(|current| current.priority)
                .unwrap_or(priority);
            if current_priority <= priority {
                SysTaskState::Inactive
            } else {
                SysTaskState::Active
            }
        } else {
            SysTaskState::Active
        };

        self.tasks.insert(
            id,
            SysTaskRecord {
                slot,
                priority,
                parameter,
                state,
                callback: Some(callback),
                callback_running: false,
                callback_revision: 0,
            },
        );

        let insertion = self.order.iter().position(|existing| {
            self.tasks
                .get(existing)
                .map(|task| task.priority > priority)
                .unwrap_or(false)
        });

        if let Some(index) = insertion {
            if self.next_task == self.order.get(index).copied() {
                self.next_task = Some(id);
            }
            self.order.insert(index, id);
        } else {
            if self.next_task.is_none() {
                self.next_task = Some(id);
            }
            self.order.push(id);
        }

        Ok(id)
    }

    /// Remove uma tarefa e devolve seu slot para reutilização.
    pub fn delete_task(&mut self, id: SysTaskId) -> Result<(), SysTaskManagerError> {
        let Some(position) = self.order.iter().position(|existing| *existing == id) else {
            return Err(SysTaskManagerError::UnknownTask(id));
        };
        if self.next_task == Some(id) {
            self.next_task = self.order.get(position + 1).copied();
        }

        self.order.remove(position);
        let record = self
            .tasks
            .remove(&id)
            .ok_or(SysTaskManagerError::UnknownTask(id))?;
        self.free_slots.push(record.slot);
        Ok(())
    }

    /// Substitui o callback sem alterar prioridade, parâmetro ou posição.
    pub fn set_callback<F>(&mut self, id: SysTaskId, callback: F) -> Result<(), SysTaskManagerError>
    where
        F: FnMut(&mut SysTaskManager, SysTaskId, usize) + Send + 'static,
    {
        let task = self
            .tasks
            .get_mut(&id)
            .ok_or(SysTaskManagerError::UnknownTask(id))?;
        task.callback_revision = task.callback_revision.saturating_add(1);
        task.callback = Some(Box::new(callback));
        Ok(())
    }

    /// Executa uma passagem completa na lista ordenada.
    ///
    /// A próxima identidade é capturada antes de chamar cada callback, de modo
    /// que um callback possa apagar a si mesmo, apagar o próximo nó ou inserir
    /// novas tarefas sem invalidar a travessia.
    pub fn execute_tasks(&mut self) -> SysTaskExecutionReport {
        if self.locked {
            return SysTaskExecutionReport {
                skipped_while_locked: true,
                ..SysTaskExecutionReport::default()
            };
        }

        self.current_task = self.order.first().copied();
        let mut report = SysTaskExecutionReport::default();

        while let Some(current_id) = self.current_task {
            let Some(position) = self
                .order
                .iter()
                .position(|candidate| *candidate == current_id)
            else {
                self.current_task = self.next_task;
                continue;
            };

            self.next_task = self.order.get(position + 1).copied();
            report.visited = report.visited.saturating_add(1);

            let mut callback_to_run = None;
            if let Some(task) = self.tasks.get_mut(&current_id) {
                match task.state {
                    SysTaskState::Inactive => {
                        task.state = SysTaskState::Active;
                        report.tasks_reactivated = report.tasks_reactivated.saturating_add(1);
                    }
                    SysTaskState::Active => {
                        if let Some(callback) = task.callback.take() {
                            task.callback_running = true;
                            callback_to_run =
                                Some((callback, task.parameter, task.callback_revision));
                        }
                    }
                }
            }

            if let Some((mut callback, parameter, revision)) = callback_to_run {
                report.callbacks_invoked = report.callbacks_invoked.saturating_add(1);
                callback(self, current_id, parameter);

                if let Some(task) = self.tasks.get_mut(&current_id) {
                    task.callback_running = false;
                    if task.callback_revision == revision && task.callback.is_none() {
                        task.callback = Some(callback);
                    }
                }
            }

            self.current_task = self.next_task;
        }

        self.current_task = None;
        self.next_task = None;
        report
    }
}

/// Os quatro gerenciadores criados por InitSystem em Pokémon Platinum.
///
/// Os pontos de execução permanecem explícitos: o NitroMain executa main e
/// print; o handler de VBlank executa vblank; NitroMain executa post_vblank
/// depois de retornar de OS_WaitIrq. Esta estrutura não agenda callbacks por
/// conta própria nem substitui os callsites originais.
pub struct PlatinumTaskManagers {
    /// Gerenciador executado no loop principal antes de VBlank.
    pub main: SysTaskManager,
    /// Gerenciador executado pelo handler de interrupção VBlank.
    pub vblank: SysTaskManager,
    /// Gerenciador executado por NitroMain depois de VBlank.
    pub post_vblank: SysTaskManager,
    /// Gerenciador da fila de impressão executado por NitroMain.
    pub print: SysTaskManager,
}

impl PlatinumTaskManagers {
    /// Cria os quatro gerenciadores com as capacidades fixadas em system.c.
    pub fn new() -> Result<Self, SysTaskManagerError> {
        Ok(Self {
            main: SysTaskManager::new(PLATINUM_MAIN_TASK_CAPACITY)?,
            vblank: SysTaskManager::new(PLATINUM_VBLANK_TASK_CAPACITY)?,
            post_vblank: SysTaskManager::new(PLATINUM_POST_VBLANK_TASK_CAPACITY)?,
            print: SysTaskManager::new(PLATINUM_PRINT_TASK_CAPACITY)?,
        })
    }
}

impl Default for PlatinumTaskManagers {
    fn default() -> Self {
        Self::new().expect("as capacidades originais de Platinum são válidas")
    }
}

#[cfg(test)]
mod tests {
    use super::{
        PLATINUM_MAIN_TASK_CAPACITY, PLATINUM_POST_VBLANK_TASK_CAPACITY,
        PLATINUM_PRINT_TASK_CAPACITY, PLATINUM_VBLANK_TASK_CAPACITY, PlatinumTaskManagers,
        SysTaskManager, SysTaskManagerError, SysTaskState,
    };
    use std::sync::{Arc, Mutex};

    #[test]
    fn four_managers_use_the_exact_capacities_from_platinum_system_c() {
        let managers = PlatinumTaskManagers::new().unwrap();

        assert_eq!(
            managers.main.capacity(),
            usize::from(PLATINUM_MAIN_TASK_CAPACITY)
        );
        assert_eq!(
            managers.vblank.capacity(),
            usize::from(PLATINUM_VBLANK_TASK_CAPACITY)
        );
        assert_eq!(
            managers.post_vblank.capacity(),
            usize::from(PLATINUM_POST_VBLANK_TASK_CAPACITY)
        );
        assert_eq!(
            managers.print.capacity(),
            usize::from(PLATINUM_PRINT_TASK_CAPACITY)
        );
    }

    #[test]
    fn tasks_are_ordered_by_numeric_priority_and_equal_priorities_are_fifo() {
        let mut manager = SysTaskManager::new(4).unwrap();
        let events = Arc::new(Mutex::new(Vec::new()));

        for (priority, label) in [(20, "late"), (5, "first"), (5, "second"), (10, "middle")] {
            let events = Arc::clone(&events);
            manager
                .add_task(
                    move |_, _, _| events.lock().unwrap().push(label),
                    0,
                    priority,
                )
                .unwrap();
        }

        manager.execute_tasks();
        assert_eq!(
            *events.lock().unwrap(),
            vec!["first", "second", "middle", "late"]
        );
    }

    #[test]
    fn task_added_during_callback_is_not_run_in_the_same_pass() {
        let mut manager = SysTaskManager::new(4).unwrap();
        let events = Arc::new(Mutex::new(Vec::new()));
        let creator_events = Arc::clone(&events);
        let added_events = Arc::clone(&events);

        manager
            .add_task(
                move |manager, _, _| {
                    creator_events.lock().unwrap().push("creator");
                    let added_events = Arc::clone(&added_events);
                    manager
                        .add_task(
                            move |_, _, _| added_events.lock().unwrap().push("added"),
                            0,
                            20,
                        )
                        .unwrap();
                },
                0,
                10,
            )
            .unwrap();

        let first = manager.execute_tasks();
        assert_eq!(first.callbacks_invoked, 1);
        assert_eq!(*events.lock().unwrap(), vec!["creator"]);
        assert_eq!(manager.ordered_tasks()[1].state, SysTaskState::Active);

        let second = manager.execute_tasks();
        assert_eq!(second.callbacks_invoked, 2);
        assert_eq!(*events.lock().unwrap(), vec!["creator", "creator", "added"]);
    }

    #[test]
    fn callback_can_delete_itself_and_the_next_task_without_skipping_the_following_one() {
        let mut manager = SysTaskManager::new(4).unwrap();
        let events = Arc::new(Mutex::new(Vec::new()));
        let self_events = Arc::clone(&events);

        let self_id = manager
            .add_task(
                move |manager, id, _| {
                    self_events.lock().unwrap().push("self");
                    manager.delete_task(id).unwrap();
                },
                0,
                1,
            )
            .unwrap();
        let next_id_holder = Arc::new(Mutex::new(None));
        let next_holder = Arc::clone(&next_id_holder);
        let next_events = Arc::clone(&events);
        let next_id = manager
            .add_task(
                move |_, _, _| next_events.lock().unwrap().push("next"),
                0,
                2,
            )
            .unwrap();
        *next_id_holder.lock().unwrap() = Some(next_id);
        let last_events = Arc::clone(&events);
        manager
            .add_task(
                move |_, _, _| last_events.lock().unwrap().push("last"),
                0,
                3,
            )
            .unwrap();

        let deleting_id = manager
            .add_task(
                move |manager, _, _| {
                    if let Some(next_id) = *next_holder.lock().unwrap() {
                        manager.delete_task(next_id).unwrap();
                    }
                },
                0,
                0,
            )
            .unwrap();

        assert!(manager.snapshot(deleting_id).is_some());
        manager.execute_tasks();
        assert_eq!(*events.lock().unwrap(), vec!["self", "last"]);
        assert!(manager.snapshot(self_id).is_none());
        assert!(manager.snapshot(next_id).is_none());
    }

    #[test]
    fn freed_slots_are_reused_but_old_task_ids_stay_invalid() {
        let mut manager = SysTaskManager::new(1).unwrap();
        let first = manager.add_task(|_, _, _| {}, 0, 0).unwrap();

        assert_eq!(
            manager.add_task(|_, _, _| {}, 0, 0),
            Err(SysTaskManagerError::CapacityExhausted)
        );
        manager.delete_task(first).unwrap();

        let replacement = manager.add_task(|_, _, _| {}, 0, 0).unwrap();
        assert_ne!(replacement, first);
        assert_eq!(
            manager.delete_task(first),
            Err(SysTaskManagerError::UnknownTask(first))
        );
    }

    #[test]
    fn inactive_tasks_are_reactivated_without_running_until_the_next_pass() {
        let mut manager = SysTaskManager::new(4).unwrap();
        let events = Arc::new(Mutex::new(Vec::new()));
        let first_events = Arc::clone(&events);
        let nested_events = Arc::clone(&events);

        manager
            .add_task(
                move |manager, _, _| {
                    first_events.lock().unwrap().push("first");
                    let nested_events = Arc::clone(&nested_events);
                    manager
                        .add_task(
                            move |_, _, _| nested_events.lock().unwrap().push("new"),
                            0,
                            15,
                        )
                        .unwrap();
                },
                0,
                10,
            )
            .unwrap();

        let report = manager.execute_tasks();
        assert_eq!(report.tasks_reactivated, 1);
        assert_eq!(*events.lock().unwrap(), vec!["first"]);
        assert_eq!(manager.execute_tasks().callbacks_invoked, 2);
        assert_eq!(*events.lock().unwrap(), vec!["first", "first", "new"]);
    }

    #[test]
    fn rejects_zero_capacity() {
        assert_eq!(
            SysTaskManager::new(0).err(),
            Some(SysTaskManagerError::InvalidCapacity)
        );
    }
}
