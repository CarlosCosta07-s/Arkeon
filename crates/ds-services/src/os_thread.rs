//! Modelo e coordenador cooperativo de threads Nitro para o host.
//!
//! O módulo oferece política de estados/filas e um run token cooperativo que
//! bloqueia/desbloqueia threads Rust nos pontos explícitos de sleep, wakeup e yield.
//! O chamador ainda cria as threads e stacks hospedeiras; este módulo não implementa
//! a ABI C OSThread nem preempção assíncrona de código arbitrário.

use crate::pxi::PxiHandshakePeer;
use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};

/// NitroSDK v4 ARM9 thread-state values from nitro/os/common/thread.h.
pub const NITRO_OS_THREAD_STATE_WAITING: i32 = 0;
/// Thread state in which the scheduler may run the thread.
pub const NITRO_OS_THREAD_STATE_READY: i32 = 1;
/// Terminal state; a terminated thread cannot be woken again.
pub const NITRO_OS_THREAD_STATE_TERMINATED: i32 = 2;

/// NitroSDK ARM9 coprocessor-register context (CPContext).
///
/// O objeto do SDK ocupa exatamente 0x1C bytes e tem alinhamento de palavra
/// ARM9. Os registradores de 64 bits são armazenados em pares de u32 para não
/// deixar o alinhamento de u64 do host x64 deslocar o início do OSThread.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct OsCpContextWire {
    /// Low/high words of the saved divider numerator (little-endian).
    pub div_numer: [u32; 2],
    /// Low/high words of the saved divider denominator (little-endian).
    pub div_denom: [u32; 2],
    /// Low/high words of the saved square-root operand/result (little-endian).
    pub sqrt: [u32; 2],
    /// Saved divider mode.
    pub div_mode: u16,
    /// Saved square-root mode.
    pub sqrt_mode: u16,
}

/// NitroSDK ARM9 CPU context (OSContext), including CP unit state.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct OsContextWire {
    /// CPSR value.
    pub cpsr: u32,
    /// General-purpose registers r0 through r12.
    pub r: [u32; 13],
    /// Saved user/system stack pointer.
    pub sp: u32,
    /// Saved link register.
    pub lr: u32,
    /// Saved program counter plus four.
    pub pc_plus4: u32,
    /// Saved supervisor-mode stack pointer.
    pub sp_svc: u32,
    /// ARM9 divider/square-root coprocessor state.
    pub cp_context: OsCpContextWire,
}

/// NitroSDK intrusive thread-list link (OSThreadLink).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct OsThreadLinkWire {
    /// Guest address of the previous thread.
    pub prev: u32,
    /// Guest address of the next thread.
    pub next: u32,
}

/// NitroSDK thread wait/join queue (OSThreadQueue).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct OsThreadQueueWire {
    /// Guest address of the first waiting thread.
    pub head: u32,
    /// Guest address of the last waiting thread.
    pub tail: u32,
}

/// NitroSDK mutex queue embedded in OSThread (OSMutexQueue).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct OsMutexQueueWire {
    /// Guest address of the first mutex.
    pub head: u32,
    /// Guest address of the last mutex.
    pub tail: u32,
}

/// NitroSDK v4 ARM9 thread record (OSThread) using 32-bit guest addresses.
///
/// The pinned SDK defines SDK_THREAD_INFINITY because SDK_VERSION_MAJOR >= 3;
/// this is the corresponding linked-list layout. The structure is storage/ABI
/// metadata only. It does not save or restore ARM registers and does not make a
/// host worker use the guest stack.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct OsThreadWire {
    /// Guest CPU and coprocessor context.
    pub context: OsContextWire,
    /// Nitro state: WAITING, READY or TERMINATED.
    pub state: i32,
    /// Guest address of the next thread in the scheduler list.
    pub next: u32,
    /// Nitro thread identifier.
    pub id: u32,
    /// Nitro scheduling priority.
    pub priority: u32,
    /// Reserved profiler guest address.
    pub profiler: u32,
    /// Guest address of the wait queue containing this thread, or zero.
    pub queue: u32,
    /// Previous/next links for the intrusive wait queue.
    pub link: OsThreadLinkWire,
    /// Guest address of the mutex currently owned, or zero.
    pub mutex: u32,
    /// Embedded queue of mutexes blocked by this thread.
    pub mutex_queue: OsMutexQueueWire,
    /// Guest address at the top of the stack.
    pub stack_top: u32,
    /// Guest address at the bottom of the stack.
    pub stack_bottom: u32,
    /// Stack-warning offset.
    pub stack_warning_offset: u32,
    /// Embedded queue of threads joining this thread.
    pub join_queue: OsThreadQueueWire,
    /// Three Nitro thread-specific guest pointers.
    pub specific: [u32; 3],
    /// Guest address of the alarm used by OS_Sleep, or zero.
    pub alarm_for_sleep: u32,
    /// Guest address of the optional thread destructor.
    pub destructor: u32,
    /// Guest address of the user parameter.
    pub user_parameter: u32,
    /// Per-thread system errno.
    pub system_errno: i32,
}

/// NitroSDK v4 ARM9 scheduler globals (OSThreadInfo).
///
/// The v4 SDK_THREAD_INFINITY variant has no fixed entry[16] array.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct OsThreadInfoWire {
    /// Nonzero when the scheduler must reschedule after the current IRQ.
    pub is_need_rescheduling: u16,
    /// Nested IRQ depth.
    pub irq_depth: u16,
    /// Guest address of the current thread.
    pub current: u32,
    /// Guest address of the head of the priority-ordered thread list.
    pub list: u32,
    /// Guest address of the thread-switch callback.
    pub switch_callback: u32,
}

// The DS guest ABI must remain identical on LP64 hosts. In particular,
// CPContext is 0x1C bytes and OSThread.state begins at 0x64, not 0x68.
const _: () = {
    assert!(core::mem::size_of::<OsCpContextWire>() == 0x1C);
    assert!(core::mem::align_of::<OsCpContextWire>() == 4);
    assert!(core::mem::size_of::<OsContextWire>() == 0x64);
    assert!(core::mem::align_of::<OsContextWire>() == 4);
    assert!(core::mem::offset_of!(OsThreadWire, state) == 0x64);
    assert!(core::mem::offset_of!(OsThreadWire, next) == 0x68);
    assert!(core::mem::offset_of!(OsThreadWire, id) == 0x6C);
    assert!(core::mem::offset_of!(OsThreadWire, priority) == 0x70);
    assert!(core::mem::offset_of!(OsThreadWire, link) == 0x7C);
    assert!(core::mem::offset_of!(OsThreadWire, join_queue) == 0x9C);
    assert!(core::mem::offset_of!(OsThreadWire, system_errno) == 0xBC);
    assert!(core::mem::size_of::<OsThreadWire>() == 0xC0);
    assert!(core::mem::align_of::<OsThreadWire>() == 4);
    assert!(core::mem::size_of::<OsThreadInfoWire>() == 0x10);
    assert!(core::mem::align_of::<OsThreadInfoWire>() == 4);
};
/// Identidade monotônica de uma thread do jogo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OsThreadId(u64);

impl OsThreadId {
    /// Retorna o identificador numérico opaco.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Identidade monotônica de uma fila de espera OS_ThreadQueue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OsThreadQueueId(u64);

impl OsThreadQueueId {
    /// Retorna o identificador numérico opaco.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Contexto Nitro associado à thread hospedeira atual.
#[derive(Clone, Debug)]
struct OsThreadBinding {
    runtime: OsThreadHostRuntime,
    thread_id: OsThreadId,
    wait_queue: OsThreadQueueId,
}

thread_local! {
    static ACTIVE_OS_THREAD_BINDING: RefCell<Option<OsThreadBinding>> =
        const { RefCell::new(None) };
}

/// Restaura a associação anterior de thread ao sair do escopo.
pub struct OsThreadBindingGuard {
    previous: Option<OsThreadBinding>,
    _not_send: PhantomData<Rc<()>>,
}

impl Drop for OsThreadBindingGuard {
    fn drop(&mut self) {
        let previous = self.previous.take();
        ACTIVE_OS_THREAD_BINDING.with(|binding| {
            *binding.borrow_mut() = previous;
        });
    }
}

/// Prioridade de thread Nitro: zero é a mais alta; 31 é a menor prioridade de usuário.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OsThreadPriority(u8);

impl OsThreadPriority {
    /// Prioridade da thread launcher criada por OS_InitThread.
    pub const LAUNCHER: Self = Self(16);
    /// Prioridade reservada à thread ociosa criada por OS_InitThread.
    pub const IDLE: Self = Self(32);

    /// Cria uma prioridade de usuário entre 0 e 31.
    pub fn new(value: u8) -> Result<Self, OsThreadSchedulerError> {
        if value > 31 {
            return Err(OsThreadSchedulerError::InvalidPriority(value));
        }
        Ok(Self(value))
    }

    /// Retorna o valor numérico da prioridade.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

/// Papel atribuído pelo runtime à thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsThreadKind {
    /// Thread inicial que executa NitroMain.
    Launcher,
    /// Thread de menor prioridade, usada quando não há outra executável.
    Idle,
    /// Thread criada pelo código do jogo ou por uma biblioteca.
    User,
}

/// Estado de agendamento de uma thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsThreadState {
    /// Pode receber a execução, mas ainda não está selecionada.
    Ready,
    /// Thread selecionada pelo modelo de scheduler.
    Running,
    /// Aguarda uma operação de wakeup.
    Sleeping,
    /// Encerrou e não pode voltar à fila executável.
    Terminated,
}

/// Snapshot público e imutável de uma thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OsThreadSnapshot {
    /// Identidade da thread.
    pub id: OsThreadId,
    /// Papel da thread.
    pub kind: OsThreadKind,
    /// Prioridade atual.
    pub priority: OsThreadPriority,
    /// Estado atual.
    pub state: OsThreadState,
    /// Fila de espera em que a thread está dormindo, se houver.
    pub wait_queue: Option<OsThreadQueueId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ThreadRecord {
    kind: OsThreadKind,
    priority: OsThreadPriority,
    state: OsThreadState,
    queued: bool,
    wait_queue: Option<OsThreadQueueId>,
}

/// Erros do modelo de scheduler host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OsThreadSchedulerError {
    /// O núcleo já recebeu OS_InitThread.
    AlreadyInitialized,
    /// A inicialização de threads ainda não ocorreu.
    NotInitialized,
    /// Prioridade de usuário fora do intervalo 0..=31.
    InvalidPriority(u8),
    /// Não existe thread atualmente selecionada.
    NoCurrentThread,
    /// A identidade solicitada não pertence a esta sessão.
    UnknownThread(OsThreadId),
    /// Não há nenhuma thread executável (o que não deve ocorrer após inicializar o idle).
    NoRunnableThread,
    /// Não é permitido colocar a thread idle para dormir.
    IdleCannotSleep,
    /// Launcher e idle não podem ser encerradas por este caminho de thread de usuário.
    SystemThreadCannotTerminate,
    /// O scheduler está desabilitado e a operação exigiria troca de thread.
    SchedulerDisabled,
    /// O contador aninhado de DisableScheduler excederia u32.
    SchedulerDisableOverflow,
    /// EnableScheduler foi chamado sem DisableScheduler correspondente.
    SchedulerWasNotDisabled,
    /// O identificador monotônico de thread foi esgotado.
    ThreadIdExhausted,
    /// O identificador monotônico de fila de espera foi esgotado.
    QueueIdExhausted,
    /// A fila de espera não pertence a esta sessão.
    UnknownQueue(OsThreadQueueId),
    /// A operação foi chamada por uma thread que não possui o token de execução.
    NotCurrentThread(OsThreadId),
    /// A thread foi terminada e não pode mais adquirir o token.
    ThreadTerminated(OsThreadId),
    /// O host não conseguiu criar a thread dedicada ao ciclo idle.
    HostThreadSpawn,
    /// Um peer ARM7 já foi instalado no runtime.
    Arm7PeerAlreadyInstalled,
    /// O prazo monotônico da operação de sleep excede o intervalo representável.
    SleepDeadlineOverflow,
}

impl Display for OsThreadSchedulerError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyInitialized => formatter.write_str("scheduler de threads já inicializado"),
            Self::NotInitialized => {
                formatter.write_str("scheduler de threads ainda não inicializado")
            }
            Self::InvalidPriority(priority) => {
                write!(formatter, "prioridade Nitro inválida: {priority}")
            }
            Self::NoCurrentThread => formatter.write_str("não há thread corrente"),
            Self::UnknownThread(id) => write!(formatter, "thread desconhecida: {}", id.get()),
            Self::NoRunnableThread => formatter.write_str("não há thread executável"),
            Self::IdleCannotSleep => {
                formatter.write_str("a thread idle não pode ser colocada para dormir")
            }
            Self::SystemThreadCannotTerminate => {
                formatter.write_str("launcher/idle não pode ser encerrada como thread de usuário")
            }
            Self::SchedulerDisabled => {
                formatter.write_str("scheduler desabilitado para esta operação")
            }
            Self::SchedulerDisableOverflow => {
                formatter.write_str("contador de DisableScheduler esgotado")
            }
            Self::SchedulerWasNotDisabled => {
                formatter.write_str("EnableScheduler sem DisableScheduler correspondente")
            }
            Self::ThreadIdExhausted => formatter.write_str("identificadores de thread esgotados"),
            Self::QueueIdExhausted => formatter.write_str("identificadores de fila esgotados"),
            Self::UnknownQueue(id) => {
                write!(formatter, "fila de espera desconhecida: {}", id.get())
            }
            Self::NotCurrentThread(id) => {
                write!(
                    formatter,
                    "a thread {} não possui o token de execução",
                    id.get()
                )
            }
            Self::ThreadTerminated(id) => {
                write!(formatter, "a thread {} já foi encerrada", id.get())
            }
            Self::Arm7PeerAlreadyInstalled => {
                formatter.write_str("um peer ARM7 já está instalado no runtime")
            }
            Self::SleepDeadlineOverflow => {
                formatter.write_str("o prazo de sleep excede o intervalo monotônico representável")
            }
            Self::HostThreadSpawn => {
                formatter.write_str("não foi possível criar a thread host do ciclo idle")
            }
        }
    }
}

impl Error for OsThreadSchedulerError {}

/// Resultado inválido ao tentar recolher uma thread host Nitro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OsThreadHostTaskJoinError {
    /// A thread ainda não chegou ao estado Nitro Terminated.
    NotTerminated(OsThreadId),
    /// A função de entrada encerrou por panic; o scheduler recuperou o token.
    TaskPanicked(OsThreadId),
    /// O worker host falhou fora da função de entrada protegida.
    HostThreadPanicked(OsThreadId),
}

impl Display for OsThreadHostTaskJoinError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotTerminated(id) => {
                write!(formatter, "thread Nitro {} ainda não terminou", id.get())
            }
            Self::TaskPanicked(id) => {
                write!(
                    formatter,
                    "a função da thread Nitro {} entrou em panic",
                    id.get()
                )
            }
            Self::HostThreadPanicked(id) => {
                write!(
                    formatter,
                    "o worker host da thread Nitro {} falhou",
                    id.get()
                )
            }
        }
    }
}

impl Error for OsThreadHostTaskJoinError {}

/// Núcleo determinístico de estados, prioridades e fila executável Nitro.
///
/// O modelo representa uma thread corrente e filas por prioridade. Ainda não
/// executa código de threads nem faz handoff de contexto entre threads do host.
#[derive(Debug)]
pub struct OsThreadScheduler {
    next_thread_id: u64,
    next_queue_id: u64,
    threads: BTreeMap<OsThreadId, ThreadRecord>,
    ready: BTreeMap<u8, VecDeque<OsThreadId>>,
    sleep_queues: BTreeMap<OsThreadQueueId, VecDeque<OsThreadId>>,
    current: Option<OsThreadId>,
    launcher: Option<OsThreadId>,
    idle: Option<OsThreadId>,
    scheduler_disable_depth: u32,
}

impl OsThreadScheduler {
    /// Cria um scheduler sem threads inicializadas.
    #[must_use]
    pub fn new() -> Self {
        Self {
            // NitroSDK reserva ID 0 para a launcher; idle recebe 1.
            next_thread_id: 0,
            next_queue_id: 1,
            threads: BTreeMap::new(),
            ready: BTreeMap::new(),
            sleep_queues: BTreeMap::new(),
            current: None,
            launcher: None,
            idle: None,
            scheduler_disable_depth: 0,
        }
    }

    /// Inicializa o modelo Nitro: launcher em prioridade 16 e idle em prioridade 32.
    ///
    /// O launcher começa corrente. A thread idle começa pronta para ser escolhida
    /// quando todas as threads de usuário/launcher estiverem dormindo ou terminadas.
    pub fn initialize(&mut self) -> Result<(OsThreadId, OsThreadId), OsThreadSchedulerError> {
        if self.launcher.is_some() {
            return Err(OsThreadSchedulerError::AlreadyInitialized);
        }

        let launcher = self.allocate_thread(
            OsThreadKind::Launcher,
            OsThreadPriority::LAUNCHER,
            OsThreadState::Running,
        )?;
        let idle = self.allocate_thread(
            OsThreadKind::Idle,
            OsThreadPriority::IDLE,
            OsThreadState::Ready,
        )?;

        self.current = Some(launcher);
        self.launcher = Some(launcher);
        self.idle = Some(idle);
        self.enqueue_ready(idle)?;

        Ok((launcher, idle))
    }

    /// Cria uma thread de usuário no estado Sleeping, como exige o contrato de OS_CreateThread.
    ///
    /// A thread só entra na fila executável após um wakeup explícito.
    pub fn create_thread(
        &mut self,
        priority: OsThreadPriority,
    ) -> Result<OsThreadId, OsThreadSchedulerError> {
        self.ensure_initialized()?;
        if priority == OsThreadPriority::IDLE {
            return Err(OsThreadSchedulerError::InvalidPriority(priority.get()));
        }

        self.allocate_thread(OsThreadKind::User, priority, OsThreadState::Sleeping)
    }

    /// Remove uma thread recém-criada que ainda não recebeu o token de execução.
    ///
    /// Só é permitido descartar uma thread de usuário em Sleeping, sem fila
    /// associada e fora de qualquer fila pronta. Threads que já começaram nunca
    /// são removidas por este caminho.
    fn discard_unstarted_user_thread(&mut self, id: OsThreadId) -> bool {
        let Some(record) = self.threads.get(&id) else {
            return false;
        };
        if record.kind != OsThreadKind::User
            || record.state != OsThreadState::Sleeping
            || record.queued
            || record.wait_queue.is_some()
            || self.current == Some(id)
        {
            return false;
        }

        let _ = self.threads.remove(&id);
        true
    }

    /// Cria uma fila de espera vazia, equivalente ao estado inicial de OS_InitThreadQueue.
    pub fn create_wait_queue(&mut self) -> Result<OsThreadQueueId, OsThreadSchedulerError> {
        self.ensure_initialized()?;
        let id = OsThreadQueueId(self.next_queue_id);
        self.next_queue_id = self
            .next_queue_id
            .checked_add(1)
            .ok_or(OsThreadSchedulerError::QueueIdExhausted)?;
        self.sleep_queues.insert(id, VecDeque::new());
        Ok(id)
    }

    /// Retorna quantas threads estão atualmente dormindo na fila.
    pub fn wait_queue_waiter_count(
        &self,
        id: OsThreadQueueId,
    ) -> Result<usize, OsThreadSchedulerError> {
        self.sleep_queues
            .get(&id)
            .map(VecDeque::len)
            .ok_or(OsThreadSchedulerError::UnknownQueue(id))
    }

    /// Acorda diretamente uma thread em Sleeping e reavalia preempção por prioridade.
    ///
    /// Se a thread estiver em uma fila de espera, ela é removida dessa fila.
    /// Retorna false quando a thread já está Ready/Running ou foi terminada.
    pub fn wake_thread(&mut self, id: OsThreadId) -> Result<bool, OsThreadSchedulerError> {
        let (state, wait_queue) = self
            .threads
            .get(&id)
            .map(|record| (record.state, record.wait_queue))
            .ok_or(OsThreadSchedulerError::UnknownThread(id))?;

        if state != OsThreadState::Sleeping {
            return Ok(false);
        }

        if let Some(queue_id) = wait_queue {
            self.remove_sleep_waiter(queue_id, id)?;
        }

        let record = self
            .threads
            .get_mut(&id)
            .ok_or(OsThreadSchedulerError::UnknownThread(id))?;
        record.state = OsThreadState::Ready;
        record.wait_queue = None;
        self.enqueue_ready(id)?;
        self.reschedule()?;
        Ok(true)
    }

    /// Acorda todos os sleepers sem trocar imediatamente o dono do token.
    ///
    /// Reservado ao dispatcher executado no retorno de OS_Halt: os handlers
    /// podem marcar waiters como Ready, mas a thread Idle continua sendo a
    /// corrente até o dispatcher terminar e o host ceder o token explicitamente.
    pub fn wake_queue_deferred(
        &mut self,
        queue_id: OsThreadQueueId,
    ) -> Result<usize, OsThreadSchedulerError> {
        if !self.sleep_queues.contains_key(&queue_id) {
            return Err(OsThreadSchedulerError::UnknownQueue(queue_id));
        }

        let waiters = self
            .sleep_queues
            .get_mut(&queue_id)
            .ok_or(OsThreadSchedulerError::UnknownQueue(queue_id))?
            .drain(..)
            .collect::<Vec<_>>();
        let mut awakened = 0;

        for id in waiters {
            let should_wake = self
                .threads
                .get(&id)
                .map(|record| {
                    record.state == OsThreadState::Sleeping && record.wait_queue == Some(queue_id)
                })
                .unwrap_or(false);

            if should_wake {
                let record = self
                    .threads
                    .get_mut(&id)
                    .ok_or(OsThreadSchedulerError::UnknownThread(id))?;
                record.state = OsThreadState::Ready;
                record.wait_queue = None;
                self.enqueue_ready(id)?;
                awakened += 1;
            }
        }

        Ok(awakened)
    }

    /// Acorda todos os sleepers da fila, em ordem de espera, e reagenda uma vez.
    ///
    /// A seleção final respeita as prioridades das threads; o retorno é a quantidade
    /// de threads que realmente mudou de Sleeping para Ready.
    pub fn wake_queue(
        &mut self,
        queue_id: OsThreadQueueId,
    ) -> Result<usize, OsThreadSchedulerError> {
        if !self.sleep_queues.contains_key(&queue_id) {
            return Err(OsThreadSchedulerError::UnknownQueue(queue_id));
        }

        let waiters = self
            .sleep_queues
            .get_mut(&queue_id)
            .ok_or(OsThreadSchedulerError::UnknownQueue(queue_id))?
            .drain(..)
            .collect::<Vec<_>>();
        let mut awakened = 0;

        for id in waiters {
            let should_wake = self
                .threads
                .get(&id)
                .map(|record| {
                    record.state == OsThreadState::Sleeping && record.wait_queue == Some(queue_id)
                })
                .unwrap_or(false);

            if should_wake {
                let record = self
                    .threads
                    .get_mut(&id)
                    .ok_or(OsThreadSchedulerError::UnknownThread(id))?;
                record.state = OsThreadState::Ready;
                record.wait_queue = None;
                self.enqueue_ready(id)?;
                awakened += 1;
            }
        }

        self.reschedule()?;
        Ok(awakened)
    }

    /// Coloca a thread corrente em Sleeping sem associá-la a uma fila explícita.
    pub fn sleep_current(&mut self) -> Result<OsThreadId, OsThreadSchedulerError> {
        self.sleep_current_internal(None)
    }

    /// Coloca a thread corrente em Sleeping na fila informada.
    pub fn sleep_current_on_queue(
        &mut self,
        queue_id: OsThreadQueueId,
    ) -> Result<OsThreadId, OsThreadSchedulerError> {
        if !self.sleep_queues.contains_key(&queue_id) {
            return Err(OsThreadSchedulerError::UnknownQueue(queue_id));
        }
        self.sleep_current_internal(Some(queue_id))
    }

    fn sleep_current_internal(
        &mut self,
        queue_id: Option<OsThreadQueueId>,
    ) -> Result<OsThreadId, OsThreadSchedulerError> {
        if self.scheduler_disable_depth != 0 {
            return Err(OsThreadSchedulerError::SchedulerDisabled);
        }

        let current = self
            .current
            .ok_or(OsThreadSchedulerError::NoCurrentThread)?;
        let record = self
            .threads
            .get_mut(&current)
            .ok_or(OsThreadSchedulerError::UnknownThread(current))?;
        if record.kind == OsThreadKind::Idle {
            return Err(OsThreadSchedulerError::IdleCannotSleep);
        }

        record.state = OsThreadState::Sleeping;
        record.wait_queue = queue_id;
        self.current = None;
        if let Some(id) = queue_id {
            self.sleep_queues
                .get_mut(&id)
                .ok_or(OsThreadSchedulerError::UnknownQueue(id))?
                .push_back(current);
        }
        self.select_next()
    }

    /// Cede a execução, colocando a thread corrente atrás das demais Ready da mesma prioridade.
    ///
    /// Se o scheduler estiver desabilitado, mantém a thread corrente sem troca.
    pub fn yield_current(&mut self) -> Result<OsThreadId, OsThreadSchedulerError> {
        if self.scheduler_disable_depth != 0 {
            return self.current.ok_or(OsThreadSchedulerError::NoCurrentThread);
        }

        let current = self
            .current
            .ok_or(OsThreadSchedulerError::NoCurrentThread)?;
        let record = self
            .threads
            .get_mut(&current)
            .ok_or(OsThreadSchedulerError::UnknownThread(current))?;
        record.state = OsThreadState::Ready;
        self.current = None;
        self.enqueue_ready(current)?;
        self.select_next()
    }

    /// Marca a thread corrente como encerrada e seleciona a próxima.
    ///
    /// Launcher e idle são threads de sistema e não podem usar este caminho.
    pub fn terminate_current(&mut self) -> Result<OsThreadId, OsThreadSchedulerError> {
        if self.scheduler_disable_depth != 0 {
            return Err(OsThreadSchedulerError::SchedulerDisabled);
        }

        let current = self
            .current
            .ok_or(OsThreadSchedulerError::NoCurrentThread)?;
        let record = self
            .threads
            .get_mut(&current)
            .ok_or(OsThreadSchedulerError::UnknownThread(current))?;
        if record.kind != OsThreadKind::User {
            return Err(OsThreadSchedulerError::SystemThreadCannotTerminate);
        }

        record.state = OsThreadState::Terminated;
        self.current = None;
        self.select_next()
    }

    /// Altera a prioridade de uma thread de usuário e reavalia a seleção.
    ///
    /// Retorna false para a thread idle ou para uma thread encerrada.
    pub fn set_priority(
        &mut self,
        id: OsThreadId,
        priority: OsThreadPriority,
    ) -> Result<bool, OsThreadSchedulerError> {
        let (kind, state, previous) = self
            .threads
            .get(&id)
            .map(|record| (record.kind, record.state, record.priority))
            .ok_or(OsThreadSchedulerError::UnknownThread(id))?;

        if kind == OsThreadKind::Idle || state == OsThreadState::Terminated {
            return Ok(false);
        }
        if priority == OsThreadPriority::IDLE {
            return Err(OsThreadSchedulerError::InvalidPriority(priority.get()));
        }
        if previous == priority {
            return Ok(true);
        }

        if state == OsThreadState::Ready {
            self.remove_ready(id)?;
        }
        self.threads
            .get_mut(&id)
            .ok_or(OsThreadSchedulerError::UnknownThread(id))?
            .priority = priority;

        if state == OsThreadState::Ready {
            self.enqueue_ready(id)?;
        }
        self.reschedule()?;
        Ok(true)
    }

    /// Desabilita o reagendamento, permitindo chamadas aninhadas.
    pub fn disable_scheduler(&mut self) -> Result<u32, OsThreadSchedulerError> {
        self.scheduler_disable_depth = self
            .scheduler_disable_depth
            .checked_add(1)
            .ok_or(OsThreadSchedulerError::SchedulerDisableOverflow)?;
        Ok(self.scheduler_disable_depth)
    }

    /// Reabilita o scheduler e reagenda quando o contador aninhado chega a zero.
    pub fn enable_scheduler(&mut self) -> Result<u32, OsThreadSchedulerError> {
        if self.scheduler_disable_depth == 0 {
            return Err(OsThreadSchedulerError::SchedulerWasNotDisabled);
        }

        self.scheduler_disable_depth -= 1;
        if self.scheduler_disable_depth == 0 {
            self.reschedule()?;
        }
        Ok(self.scheduler_disable_depth)
    }

    /// Reavalia se uma thread Ready tem prioridade estritamente maior que a corrente.
    ///
    /// Threads de mesma prioridade só trocam por yield explícito ou quando a corrente
    /// deixa de executar. O valor numérico menor representa prioridade mais alta.
    pub fn reschedule(&mut self) -> Result<OsThreadId, OsThreadSchedulerError> {
        if self.scheduler_disable_depth != 0 {
            return self.current.ok_or(OsThreadSchedulerError::NoCurrentThread);
        }

        let Some(current) = self.current else {
            return self.select_next();
        };
        let current_priority = self
            .threads
            .get(&current)
            .ok_or(OsThreadSchedulerError::UnknownThread(current))?
            .priority
            .get();
        let Some(ready_priority) = self.highest_ready_priority() else {
            return Ok(current);
        };

        if ready_priority >= current_priority {
            return Ok(current);
        }

        self.threads
            .get_mut(&current)
            .ok_or(OsThreadSchedulerError::UnknownThread(current))?
            .state = OsThreadState::Ready;
        self.current = None;
        self.enqueue_ready(current)?;
        self.select_next()
    }

    /// Retorna a identidade da thread atualmente selecionada.
    #[must_use]
    pub const fn current_thread(&self) -> Option<OsThreadId> {
        self.current
    }

    /// Retorna as identidades criadas pelo bootstrap.
    #[must_use]
    pub const fn system_threads(&self) -> Option<(OsThreadId, OsThreadId)> {
        match (self.launcher, self.idle) {
            (Some(launcher), Some(idle)) => Some((launcher, idle)),
            _ => None,
        }
    }

    /// Retorna um snapshot, se a identidade existir.
    #[must_use]
    pub fn thread(&self, id: OsThreadId) -> Option<OsThreadSnapshot> {
        self.threads.get(&id).map(|record| OsThreadSnapshot {
            id,
            kind: record.kind,
            priority: record.priority,
            state: record.state,
            wait_queue: record.wait_queue,
        })
    }

    /// Retorna a quantidade total de threads registradas, incluindo terminadas.
    #[must_use]
    pub fn thread_count(&self) -> usize {
        self.threads.len()
    }

    /// Retorna a profundidade atual de DisableScheduler.
    #[must_use]
    pub const fn scheduler_disable_depth(&self) -> u32 {
        self.scheduler_disable_depth
    }

    fn ensure_initialized(&self) -> Result<(), OsThreadSchedulerError> {
        if self.launcher.is_some() {
            Ok(())
        } else {
            Err(OsThreadSchedulerError::NotInitialized)
        }
    }

    fn allocate_thread(
        &mut self,
        kind: OsThreadKind,
        priority: OsThreadPriority,
        state: OsThreadState,
    ) -> Result<OsThreadId, OsThreadSchedulerError> {
        let id = OsThreadId(self.next_thread_id);
        self.next_thread_id = self
            .next_thread_id
            .checked_add(1)
            .ok_or(OsThreadSchedulerError::ThreadIdExhausted)?;
        self.threads.insert(
            id,
            ThreadRecord {
                kind,
                priority,
                state,
                queued: false,
                wait_queue: None,
            },
        );
        Ok(id)
    }

    fn remove_sleep_waiter(
        &mut self,
        queue_id: OsThreadQueueId,
        thread_id: OsThreadId,
    ) -> Result<(), OsThreadSchedulerError> {
        let queue = self
            .sleep_queues
            .get_mut(&queue_id)
            .ok_or(OsThreadSchedulerError::UnknownQueue(queue_id))?;
        queue.retain(|id| *id != thread_id);
        Ok(())
    }

    fn enqueue_ready(&mut self, id: OsThreadId) -> Result<(), OsThreadSchedulerError> {
        let (priority, should_enqueue) = {
            let record = self
                .threads
                .get(&id)
                .ok_or(OsThreadSchedulerError::UnknownThread(id))?;
            (
                record.priority.get(),
                record.state == OsThreadState::Ready && !record.queued,
            )
        };

        if should_enqueue {
            self.ready.entry(priority).or_default().push_back(id);
            self.threads
                .get_mut(&id)
                .ok_or(OsThreadSchedulerError::UnknownThread(id))?
                .queued = true;
        }
        Ok(())
    }

    fn remove_ready(&mut self, id: OsThreadId) -> Result<(), OsThreadSchedulerError> {
        let (priority, queued) = {
            let record = self
                .threads
                .get(&id)
                .ok_or(OsThreadSchedulerError::UnknownThread(id))?;
            (record.priority.get(), record.queued)
        };

        if !queued {
            return Ok(());
        }

        let remove_bucket = if let Some(queue) = self.ready.get_mut(&priority) {
            queue.retain(|queued_id| *queued_id != id);
            queue.is_empty()
        } else {
            false
        };
        if remove_bucket {
            self.ready.remove(&priority);
        }
        self.threads
            .get_mut(&id)
            .ok_or(OsThreadSchedulerError::UnknownThread(id))?
            .queued = false;
        Ok(())
    }

    fn highest_ready_priority(&self) -> Option<u8> {
        self.ready
            .iter()
            .find(|(_, queue)| !queue.is_empty())
            .map(|(priority, _)| *priority)
    }

    fn select_next(&mut self) -> Result<OsThreadId, OsThreadSchedulerError> {
        loop {
            let priority = self
                .highest_ready_priority()
                .ok_or(OsThreadSchedulerError::NoRunnableThread)?;
            let (selected, remove_bucket) = {
                let queue = self
                    .ready
                    .get_mut(&priority)
                    .expect("prioridade encontrada deve ter fila");
                let mut selected = None;

                while let Some(id) = queue.pop_front() {
                    if let Some(record) = self.threads.get_mut(&id) {
                        record.queued = false;
                        if record.state == OsThreadState::Ready {
                            record.state = OsThreadState::Running;
                            selected = Some(id);
                            break;
                        }
                    }
                }
                (selected, queue.is_empty())
            };

            if remove_bucket {
                self.ready.remove(&priority);
            }
            if let Some(id) = selected {
                self.current = Some(id);
                return Ok(id);
            }
        }
    }
}

impl Default for OsThreadScheduler {
    fn default() -> Self {
        Self::new()
    }
}

/// Peer ARM7 cooperativo anexado ao runtime da sessão.
#[derive(Default)]
struct Arm7PeerService {
    peer: Mutex<Option<Box<dyn PxiHandshakePeer + Send>>>,
}

impl std::fmt::Debug for Arm7PeerService {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        let installed = self
            .peer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some();
        formatter
            .debug_struct("Arm7PeerService")
            .field("installed", &installed)
            .finish()
    }
}

/// Estado compartilhado do runtime de execução cooperativa das threads do jogo.
#[derive(Debug)]
struct OsThreadHostShared {
    scheduler: Mutex<OsThreadScheduler>,
    changed: Condvar,
    idle_host_started: AtomicBool,
    arm7_peer: Arm7PeerService,
}

/// Thread host que executa o halt hook sempre que Nitro seleciona a thread idle.
pub struct OsThreadIdlePump {
    runtime: OsThreadHostRuntime,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for OsThreadIdlePump {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OsThreadIdlePump")
            .field("stopped", &self.stop.load(Ordering::Acquire))
            .field(
                "worker_thread",
                &self.worker.as_ref().map(JoinHandle::thread),
            )
            .finish()
    }
}

impl Drop for OsThreadIdlePump {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.runtime.shared.changed.notify_all();
        if let Some(worker) = self.worker.take()
            && worker.thread().id() != thread::current().id()
        {
            let _ = worker.join();
        }
    }
}

/// Worker host que executa uma função de thread de usuário sob o run-token Nitro.
///
/// A stack nativa pertence à thread do sistema operacional. Isso não equivale
/// à stack guest nem cria a estrutura C `OSThread` do NitroSDK.
#[must_use = "mantenha o handle para observar e recolher a thread host"]
pub struct OsThreadHostTask {
    runtime: OsThreadHostRuntime,
    thread_id: OsThreadId,
    cancel_before_start: Arc<AtomicBool>,
    started: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
    task_panicked: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    joined: Option<Result<(), OsThreadHostTaskJoinError>>,
}

impl std::fmt::Debug for OsThreadHostTask {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OsThreadHostTask")
            .field("thread_id", &self.thread_id)
            .field("started", &self.is_started())
            .field("finished", &self.is_finished())
            .field("worker_attached", &self.worker.is_some())
            .finish()
    }
}

impl OsThreadHostTask {
    /// Identidade Nitro atribuída à função host.
    #[must_use]
    pub const fn id(&self) -> OsThreadId {
        self.thread_id
    }

    /// Indica se a função da thread já recebeu o run-token e começou.
    #[must_use]
    pub fn is_started(&self) -> bool {
        self.started.load(Ordering::Acquire)
    }

    /// Indica se o worker já encerrou sua função e entregou o run-token.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.finished.load(Ordering::Acquire)
    }

    /// Acorda a thread; a função ainda não executa até receber o run-token.
    pub fn wake(&self, caller: OsThreadId) -> Result<bool, OsThreadSchedulerError> {
        self.runtime.wake_thread(caller, self.thread_id)
    }

    /// Recolhe o worker somente depois do término Nitro.
    ///
    /// Uma chamada prematura retorna `NotTerminated` sem bloquear o chamador.
    pub fn join(&mut self) -> Result<(), OsThreadHostTaskJoinError> {
        if let Some(result) = &self.joined {
            return result.clone();
        }

        let terminated = self
            .runtime
            .thread(self.thread_id)
            .is_some_and(|thread| thread.state == OsThreadState::Terminated);
        if !terminated {
            return Err(OsThreadHostTaskJoinError::NotTerminated(self.thread_id));
        }

        let Some(worker) = self.worker.take() else {
            let error = OsThreadHostTaskJoinError::HostThreadPanicked(self.thread_id);
            self.joined = Some(Err(error.clone()));
            return Err(error);
        };

        let result = match worker.join() {
            Ok(()) if self.task_panicked.load(Ordering::Acquire) => {
                Err(OsThreadHostTaskJoinError::TaskPanicked(self.thread_id))
            }
            Ok(()) => Ok(()),
            Err(_) => Err(OsThreadHostTaskJoinError::HostThreadPanicked(
                self.thread_id,
            )),
        };
        self.joined = Some(result.clone());
        result
    }
}

impl Drop for OsThreadHostTask {
    fn drop(&mut self) {
        let Some(worker) = self.worker.take() else {
            return;
        };

        if self.runtime.cancel_unstarted_user_thread(
            self.thread_id,
            &self.cancel_before_start,
            &self.started,
        ) {
            let _ = worker.join();
        }
        // Uma thread já acordada ou iniciada não é abortada: soltar JoinHandle
        // apenas desanexa o worker, que seguirá as regras cooperativas do SDK.
    }
}

/// Coordenador host que entrega um único token de execução entre threads Rust.
///
/// Cada thread do jogo roda numa thread do sistema operacional criada pelo chamador.
/// Ela deve chamar \`wait_for_turn\` antes de executar código do jogo e usar os métodos
/// de handoff abaixo em sleep, wakeup e yield. Uma chamada que transfere o token bloqueia
/// a thread host chamadora até que ela volte a ser selecionada.
///
/// Este coordenador não cria threads, stacks ou layouts C Nitro e não preempta código
/// arbitrário em execução. A troca é cooperativa nos pontos explícitos do contrato.
#[derive(Clone, Debug)]
pub struct OsThreadHostRuntime {
    shared: Arc<OsThreadHostShared>,
}

impl OsThreadHostRuntime {
    /// Inicializa o núcleo de scheduler e cria as identidades launcher/idle.
    pub fn new() -> Result<Self, OsThreadSchedulerError> {
        let mut scheduler = OsThreadScheduler::new();
        scheduler.initialize()?;
        Ok(Self {
            shared: Arc::new(OsThreadHostShared {
                scheduler: Mutex::new(scheduler),
                changed: Condvar::new(),
                idle_host_started: AtomicBool::new(false),
                arm7_peer: Arm7PeerService::default(),
            }),
        })
    }

    /// Retorna as identidades launcher e idle.
    pub fn system_threads(&self) -> Option<(OsThreadId, OsThreadId)> {
        self.lock_scheduler().system_threads()
    }

    /// Inicia a thread host dedicada ao contexto Nitro idle.
    ///
    /// A callback `hook` executa o trabalho do período de halt. Quando ela
    /// retorna, `on_halt_return` toma as IRQs pendentes e executa seus handlers.
    /// Durante os handlers, os waiters podem ser marcados Ready, mas continuam
    /// sem executar até o dispatcher terminar e o Idle ceder o run token.
    ///
    /// O handle deve permanecer vivo durante a sessão. Ao ser descartado,
    /// solicita o encerramento da thread host e aguarda seu retorno.
    pub fn spawn_idle_halt_hook<F>(
        &self,
        wait_queue: OsThreadQueueId,
        hook: F,
    ) -> Result<OsThreadIdlePump, OsThreadSchedulerError>
    where
        F: Fn() + Send + 'static,
    {
        self.spawn_idle_halt_hook_with_return(wait_queue, hook, || {})
    }

    /// Variante que executa o dispatcher depois que o halt hook retorna.
    pub fn spawn_idle_halt_hook_with_return<F, R>(
        &self,
        wait_queue: OsThreadQueueId,
        hook: F,
        on_halt_return: R,
    ) -> Result<OsThreadIdlePump, OsThreadSchedulerError>
    where
        F: Fn() + Send + 'static,
        R: Fn() + Send + 'static,
    {
        let idle = {
            let scheduler = self.lock_scheduler();
            let (_, idle) = scheduler
                .system_threads()
                .ok_or(OsThreadSchedulerError::NotInitialized)?;
            scheduler.wait_queue_waiter_count(wait_queue)?;
            idle
        };

        self.shared
            .idle_host_started
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| OsThreadSchedulerError::AlreadyInitialized)?;

        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let runtime = self.clone();
        let worker_runtime = runtime.clone();
        let worker_return_runtime = runtime.clone();
        let worker = match thread::Builder::new()
            .name("arkeon-nitro-idle".to_owned())
            .spawn(move || {
                struct WorkerGuard(OsThreadHostRuntime);
                impl Drop for WorkerGuard {
                    fn drop(&mut self) {
                        self.0
                            .shared
                            .idle_host_started
                            .store(false, Ordering::Release);
                        self.0.shared.changed.notify_all();
                    }
                }

                let _worker_guard = WorkerGuard(worker_runtime.clone());
                while worker_runtime.wait_for_turn_or_stop(idle, &worker_stop) {
                    if worker_stop.load(Ordering::Acquire) {
                        break;
                    }
                    let Ok(_binding) = worker_runtime.bind_current_thread(idle, wait_queue) else {
                        break;
                    };
                    hook();
                    on_halt_return();
                    worker_return_runtime
                        .yield_current_nonblocking(idle)
                        .expect("a thread idle deve ceder o token após OS_Halt");
                }
            }) {
            Ok(worker) => worker,
            Err(_) => {
                self.shared
                    .idle_host_started
                    .store(false, Ordering::Release);
                return Err(OsThreadSchedulerError::HostThreadSpawn);
            }
        };

        Ok(OsThreadIdlePump {
            runtime,
            stop,
            worker: Some(worker),
        })
    }

    /// Associa a thread host atual à identidade Nitro e à fila de espera da sessão.
    pub fn bind_current_thread(
        &self,
        thread_id: OsThreadId,
        wait_queue: OsThreadQueueId,
    ) -> Result<OsThreadBindingGuard, OsThreadSchedulerError> {
        let scheduler = self.lock_scheduler();
        Self::require_current(&scheduler, thread_id)?;
        scheduler.wait_queue_waiter_count(wait_queue)?;
        drop(scheduler);

        let previous = ACTIVE_OS_THREAD_BINDING.with(|binding| {
            binding.borrow_mut().replace(OsThreadBinding {
                runtime: self.clone(),
                thread_id,
                wait_queue,
            })
        });
        Ok(OsThreadBindingGuard {
            previous,
            _not_send: PhantomData,
        })
    }

    /// Dorme na fila associada somente se o predicado indicar que ainda não há evento.
    ///
    /// O predicado roda sob o lock do scheduler. O produtor deve publicar o evento
    /// antes de acordar a fila, fechando a janela entre checagem e suspensão.
    pub fn sleep_bound_current_thread_if<F>(
        should_sleep: F,
    ) -> Result<Option<bool>, OsThreadSchedulerError>
    where
        F: FnOnce() -> bool,
    {
        let binding = ACTIVE_OS_THREAD_BINDING.with(|slot| slot.borrow().clone());
        let Some(binding) = binding else {
            return Ok(None);
        };
        let slept = binding.runtime.sleep_current_on_queue_if(
            binding.thread_id,
            binding.wait_queue,
            should_sleep,
        )?;
        Ok(Some(slept))
    }

    /// Suspende a thread Nitro vinculada pelo tempo solicitado.
    ///
    /// Retorna None fora de uma thread host vinculada. Um wakeup externo antes
    /// do prazo é tratado como espúrio: a thread volta a dormir até o deadline,
    /// como o laço de OS_Sleep que aguarda o callback do alarme.
    pub fn sleep_bound_current_thread_for(
        duration: std::time::Duration,
    ) -> Result<Option<OsThreadId>, OsThreadSchedulerError> {
        let binding = ACTIVE_OS_THREAD_BINDING.with(|slot| slot.borrow().clone());
        let Some(binding) = binding else {
            return Ok(None);
        };
        binding
            .runtime
            .sleep_current_for(binding.thread_id, duration)
            .map(Some)
    }

    /// Acorda a fila associada à thread host atual, se ela estiver vinculada e possuir o token.
    pub fn wake_bound_current_wait_queue() -> Result<Option<usize>, OsThreadSchedulerError> {
        let binding = ACTIVE_OS_THREAD_BINDING.with(|slot| slot.borrow().clone());
        let Some(binding) = binding else {
            return Ok(None);
        };
        let is_idle = binding
            .runtime
            .thread(binding.thread_id)
            .map(|snapshot| snapshot.kind == OsThreadKind::Idle)
            .unwrap_or(false);
        if is_idle {
            binding
                .runtime
                .wake_queue_deferred(binding.thread_id, binding.wait_queue)
                .map(Some)
        } else {
            binding
                .runtime
                .wake_queue(binding.thread_id, binding.wait_queue)
                .map(Some)
        }
    }

    /// Registra uma fila de espera a partir da thread que possui o token.
    pub fn create_wait_queue(
        &self,
        caller: OsThreadId,
    ) -> Result<OsThreadQueueId, OsThreadSchedulerError> {
        let mut scheduler = self.lock_scheduler();
        Self::require_current(&scheduler, caller)?;
        scheduler.create_wait_queue()
    }

    /// Registra uma nova thread de usuário em Sleeping.
    ///
    /// O chamador ainda precisa criar a thread host e fazê-la chamar \`wait_for_turn\`.
    pub fn create_thread(
        &self,
        caller: OsThreadId,
        priority: OsThreadPriority,
    ) -> Result<OsThreadId, OsThreadSchedulerError> {
        let mut scheduler = self.lock_scheduler();
        Self::require_current(&scheduler, caller)?;
        scheduler.create_thread(priority)
    }

    /// Incrementa o bloqueio aninhado do scheduler e retorna a profundidade anterior.
    ///
    /// A ABI Nitro retorna o valor antes do incremento. O chamador precisa
    /// possuir o run-token; a operação não troca de thread enquanto bloqueada.
    pub fn disable_scheduler(&self, caller: OsThreadId) -> Result<u32, OsThreadSchedulerError> {
        let mut scheduler = self.lock_scheduler();
        Self::require_current(&scheduler, caller)?;
        let previous = scheduler.scheduler_disable_depth;
        scheduler.disable_scheduler()?;
        Ok(previous)
    }

    /// Decrementa o bloqueio aninhado e devolve o token se a reativação preemptar.
    ///
    /// Retorna a profundidade anterior, como a ABI Nitro. Uma chamada sem
    /// bloqueio ativo retorna zero e não altera o scheduler.
    pub fn enable_scheduler(&self, caller: OsThreadId) -> Result<u32, OsThreadSchedulerError> {
        let scheduler = self.lock_scheduler();
        Self::require_current(&scheduler, caller)?;
        let previous = scheduler.scheduler_disable_depth;
        if previous == 0 {
            return Ok(0);
        }

        let mut scheduler = scheduler;
        scheduler.enable_scheduler()?;
        self.shared.changed.notify_all();
        drop(self.wait_until_current(scheduler, caller)?);
        Ok(previous)
    }

    /// Reavalia a prioridade das threads prontas a partir do token corrente.
    ///
    /// Corresponde a OS_RescheduleThread: só ocorre preempção quando existe
    /// uma thread Ready com prioridade numericamente menor que a corrente.
    pub fn reschedule_current(
        &self,
        caller: OsThreadId,
    ) -> Result<OsThreadId, OsThreadSchedulerError> {
        let mut scheduler = self.lock_scheduler();
        Self::require_current(&scheduler, caller)?;
        let selected = scheduler.reschedule()?;
        self.shared.changed.notify_all();
        drop(self.wait_until_current(scheduler, caller)?);
        Ok(selected)
    }

    /// Altera a prioridade de uma thread registrada a partir da thread que possui o token.
    ///
    /// Se a alteração fizer outra thread preemptar o chamador, a operação
    /// aguarda a devolução do token, como uma chamada Nitro síncrona. O alvo
    /// precisa existir no scheduler desta sessão; a thread idle continua
    /// protegida pelo estado interno do scheduler.
    pub fn set_thread_priority(
        &self,
        caller: OsThreadId,
        target: OsThreadId,
        priority: OsThreadPriority,
    ) -> Result<bool, OsThreadSchedulerError> {
        let mut scheduler = self.lock_scheduler();
        Self::require_current(&scheduler, caller)?;
        let changed = scheduler.set_priority(target, priority)?;
        self.shared.changed.notify_all();
        drop(self.wait_until_current(scheduler, caller)?);
        Ok(changed)
    }

    /// Cria e hospeda uma função de thread de usuário no scheduler Nitro.
    ///
    /// A thread nasce em Sleeping e só começa após `wake`. O parâmetro de fila
    /// é a fila de espera IRQ compartilhada pela sessão; o worker recebe um
    /// binding TLS antes de executar a função. A stack fornecida pelo SO host
    /// continua distinta da stack guest que OS_CreateThread ainda deverá modelar.
    pub fn spawn_user_task<F>(
        &self,
        caller: OsThreadId,
        wait_queue: OsThreadQueueId,
        priority: OsThreadPriority,
        task: F,
    ) -> Result<OsThreadHostTask, OsThreadSchedulerError>
    where
        F: FnOnce() + Send + 'static,
    {
        self.wait_queue_waiter_count(wait_queue)?;
        let thread_id = self.create_thread(caller, priority)?;
        let cancel_before_start = Arc::new(AtomicBool::new(false));
        let started = Arc::new(AtomicBool::new(false));
        let finished = Arc::new(AtomicBool::new(false));
        let task_panicked = Arc::new(AtomicBool::new(false));

        let worker_cancel = Arc::clone(&cancel_before_start);
        let worker_started = Arc::clone(&started);
        let worker_finished = Arc::clone(&finished);
        let worker_panicked = Arc::clone(&task_panicked);
        let worker_runtime = self.clone();

        let worker = thread::Builder::new()
            .name(format!("arkeon-nitro-user-{}", thread_id.get()))
            .spawn(move || {
                if !worker_runtime.wait_for_turn_or_stop(thread_id, &worker_cancel) {
                    worker_finished.store(true, Ordering::Release);
                    return;
                }

                let binding = match worker_runtime.bind_current_thread(thread_id, wait_queue) {
                    Ok(binding) => binding,
                    Err(_) => {
                        worker_panicked.store(true, Ordering::Release);
                        let _ = worker_runtime.terminate_current(thread_id);
                        worker_finished.store(true, Ordering::Release);
                        return;
                    }
                };

                worker_started.store(true, Ordering::Release);
                let task_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(task));
                if task_result.is_err() {
                    worker_panicked.store(true, Ordering::Release);
                }

                drop(binding);
                if worker_runtime.terminate_current(thread_id).is_err() {
                    worker_panicked.store(true, Ordering::Release);
                }
                worker_finished.store(true, Ordering::Release);
            });

        let worker = match worker {
            Ok(worker) => worker,
            Err(_) => {
                let removed =
                    self.discard_unstarted_user_thread(thread_id, &cancel_before_start, &started);
                debug_assert!(removed, "thread nova deve continuar em Sleeping");
                return Err(OsThreadSchedulerError::HostThreadSpawn);
            }
        };

        Ok(OsThreadHostTask {
            runtime: self.clone(),
            thread_id,
            cancel_before_start,
            started,
            finished,
            task_panicked,
            worker: Some(worker),
            joined: None,
        })
    }

    /// Bloqueia a thread host até que sua identidade receba o token de execução.
    pub fn wait_for_turn(&self, id: OsThreadId) -> Result<(), OsThreadSchedulerError> {
        let scheduler = self.lock_scheduler();
        drop(self.wait_until_current(scheduler, id)?);
        Ok(())
    }

    /// Acorda diretamente um waiter e suspende o chamador caso ocorra preempção.
    pub fn wake_thread(
        &self,
        caller: OsThreadId,
        target: OsThreadId,
    ) -> Result<bool, OsThreadSchedulerError> {
        let mut scheduler = self.lock_scheduler();
        Self::require_current(&scheduler, caller)?;
        let awakened = scheduler.wake_thread(target)?;
        self.shared.changed.notify_all();
        drop(self.wait_until_current(scheduler, caller)?);
        Ok(awakened)
    }

    /// Acorda todos os waiters da fila e suspende o chamador durante a preempção.
    pub fn wake_queue(
        &self,
        caller: OsThreadId,
        queue_id: OsThreadQueueId,
    ) -> Result<usize, OsThreadSchedulerError> {
        let mut scheduler = self.lock_scheduler();
        Self::require_current(&scheduler, caller)?;
        let awakened = scheduler.wake_queue(queue_id)?;
        self.shared.changed.notify_all();
        drop(self.wait_until_current(scheduler, caller)?);
        Ok(awakened)
    }

    /// Acorda a fila sem bloquear o produtor até recuperar o token.
    ///
    /// É reservado para o fim do tratamento de IRQ na thread idle: após a
    /// callback de frame retornar, a thread host volta a esperar sua vez e a
    /// thread de jogo acordada recebe o único token de execução.
    pub fn wake_queue_deferred(
        &self,
        caller: OsThreadId,
        queue_id: OsThreadQueueId,
    ) -> Result<usize, OsThreadSchedulerError> {
        let mut scheduler = self.lock_scheduler();
        Self::require_current(&scheduler, caller)?;
        let awakened = scheduler.wake_queue_deferred(queue_id)?;
        self.shared.changed.notify_all();
        Ok(awakened)
    }

    /// Coloca a thread corrente em espera numa fila e só retorna quando ela voltar a executar.
    pub fn sleep_current_on_queue(
        &self,
        caller: OsThreadId,
        queue_id: OsThreadQueueId,
    ) -> Result<OsThreadId, OsThreadSchedulerError> {
        let mut scheduler = self.lock_scheduler();
        Self::require_current(&scheduler, caller)?;
        scheduler.sleep_current_on_queue(queue_id)?;
        self.shared.changed.notify_all();
        let scheduler = self.wait_until_current(scheduler, caller)?;
        scheduler
            .current_thread()
            .ok_or(OsThreadSchedulerError::NoCurrentThread)
    }

    /// Checa um predicado sob o lock do scheduler e dorme somente quando ele retorna true.
    pub fn sleep_current_on_queue_if<F>(
        &self,
        caller: OsThreadId,
        queue_id: OsThreadQueueId,
        should_sleep: F,
    ) -> Result<bool, OsThreadSchedulerError>
    where
        F: FnOnce() -> bool,
    {
        let mut scheduler = self.lock_scheduler();
        Self::require_current(&scheduler, caller)?;
        scheduler.wait_queue_waiter_count(queue_id)?;
        if !should_sleep() {
            return Ok(false);
        }
        scheduler.sleep_current_on_queue(queue_id)?;
        self.shared.changed.notify_all();
        drop(self.wait_until_current(scheduler, caller)?);
        Ok(true)
    }

    /// Suspende a thread corrente até o prazo monotônico e devolve seu run-token.
    ///
    /// Enquanto aguarda, o scheduler pode executar threads de prioridade menor
    /// e a thread idle. Se um wakeup externo ocorrer antes do prazo, o chamador
    /// volta a dormir; somente o vencimento do deadline conclui OS_Sleep.
    pub fn sleep_current_for(
        &self,
        caller: OsThreadId,
        duration: std::time::Duration,
    ) -> Result<OsThreadId, OsThreadSchedulerError> {
        let deadline = std::time::Instant::now()
            .checked_add(duration)
            .ok_or(OsThreadSchedulerError::SleepDeadlineOverflow)?;
        let mut scheduler = self.lock_scheduler();

        loop {
            Self::require_current(&scheduler, caller)?;
            if std::time::Instant::now() >= deadline {
                return Ok(caller);
            }

            scheduler.sleep_current()?;
            self.shared.changed.notify_all();

            loop {
                let snapshot = scheduler
                    .thread(caller)
                    .ok_or(OsThreadSchedulerError::UnknownThread(caller))?;
                if snapshot.state == OsThreadState::Terminated {
                    return Err(OsThreadSchedulerError::ThreadTerminated(caller));
                }

                let now = std::time::Instant::now();
                if now >= deadline {
                    if snapshot.state == OsThreadState::Sleeping {
                        scheduler.wake_thread(caller)?;
                        self.shared.changed.notify_all();
                    }

                    if scheduler.current_thread() == Some(caller) {
                        return Ok(caller);
                    }

                    drop(self.wait_until_current(scheduler, caller)?);
                    return Ok(caller);
                }

                // Um wakeup que não veio do alarme não encerra OS_Sleep.
                if scheduler.current_thread() == Some(caller) {
                    break;
                }

                let remaining = deadline.saturating_duration_since(now);
                let (next_scheduler, _) = self
                    .shared
                    .changed
                    .wait_timeout(scheduler, remaining)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                scheduler = next_scheduler;
            }
        }
    }

    /// Coloca a thread corrente em sleep direto e aguarda seu próximo wakeup.
    pub fn sleep_current(&self, caller: OsThreadId) -> Result<OsThreadId, OsThreadSchedulerError> {
        let mut scheduler = self.lock_scheduler();
        Self::require_current(&scheduler, caller)?;
        scheduler.sleep_current()?;
        self.shared.changed.notify_all();
        let scheduler = self.wait_until_current(scheduler, caller)?;
        scheduler
            .current_thread()
            .ok_or(OsThreadSchedulerError::NoCurrentThread)
    }

    /// Cede o token sem bloquear a thread host até o chamador voltar a ser selecionado.
    ///
    /// Reservado ao host idle após o retorno do halt hook. A thread idle volta
    /// a esperar por sua próxima seleção em wait_for_turn_or_stop, o que também
    /// permite encerrar o worker sem aguardar que uma thread de jogo bloqueie.
    pub fn yield_current_nonblocking(
        &self,
        caller: OsThreadId,
    ) -> Result<OsThreadId, OsThreadSchedulerError> {
        let mut scheduler = self.lock_scheduler();
        Self::require_current(&scheduler, caller)?;
        let next = scheduler.yield_current()?;
        self.shared.changed.notify_all();
        Ok(next)
    }

    /// Executa um único passo limitado do serviço ARM7 enquanto o chamador possui o run-token.
    ///
    /// Este é o ponto de integração para o peer ARM7 cooperativo em fronteiras
    /// de serviço do Nitro (por exemplo, a restauração de interrupções). O lock
    /// do scheduler permanece adquirido durante step(), impedindo que outra
    /// thread host receba o run-token no meio do turno do peer. A implementação
    /// de PxiHandshakePeer precisa ser limitada e não pode reentrar no scheduler.
    ///
    /// Isto não inicia uma CPU ARM7 nem conecta automaticamente a ABI C de
    /// OS_RestoreInterrupts; apenas fornece a fronteira segura para esse hook.
    pub fn service_arm7_peer_step<P: crate::pxi::PxiHandshakePeer>(
        &self,
        caller: OsThreadId,
        peer: &mut P,
    ) -> Result<(), OsThreadSchedulerError> {
        let scheduler = self.lock_scheduler();
        Self::require_current(&scheduler, caller)?;
        peer.step();
        Ok(())
    }

    /// Instala o único peer ARM7 cooperativo desta sessão.
    ///
    /// O runtime o avança em pontos explícitos de serviço enquanto a thread
    /// guest que fez a chamada possui o run-token. O peer não ganha uma thread
    /// host independente e seu passo deve ser curto, limitado e não reentrante.
    pub fn install_arm7_peer<P>(&self, peer: P) -> Result<(), OsThreadSchedulerError>
    where
        P: PxiHandshakePeer + Send + 'static,
    {
        let mut slot = self
            .shared
            .arm7_peer
            .peer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if slot.is_some() {
            return Err(OsThreadSchedulerError::Arm7PeerAlreadyInstalled);
        }
        *slot = Some(Box::new(peer));
        Ok(())
    }

    /// Entrega um único passo ao peer ARM7 registrado pela thread vinculada.
    ///
    /// Resultado None significa que a thread host atual não possui vínculo
    /// Nitro; Some(false) indica que não há peer instalado; Some(true) confirma
    /// que um passo foi entregue. A posse do run-token é validada antes de tocar
    /// o peer.
    pub fn service_bound_arm7_peer_step() -> Result<Option<bool>, OsThreadSchedulerError> {
        let binding = ACTIVE_OS_THREAD_BINDING.with(|slot| slot.borrow().clone());
        let Some(binding) = binding else {
            return Ok(None);
        };
        binding
            .runtime
            .service_registered_arm7_peer_step(binding.thread_id)
            .map(Some)
    }

    fn service_registered_arm7_peer_step(
        &self,
        caller: OsThreadId,
    ) -> Result<bool, OsThreadSchedulerError> {
        let scheduler = self.lock_scheduler();
        Self::require_current(&scheduler, caller)?;
        let mut slot = self
            .shared
            .arm7_peer
            .peer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(peer) = slot.as_mut() else {
            return Ok(false);
        };
        peer.step();
        Ok(true)
    }

    /// Cede o token a outra thread pronta e aguarda a retomada da thread chamadora.
    pub fn yield_current(&self, caller: OsThreadId) -> Result<OsThreadId, OsThreadSchedulerError> {
        let mut scheduler = self.lock_scheduler();
        Self::require_current(&scheduler, caller)?;
        scheduler.yield_current()?;
        self.shared.changed.notify_all();
        let scheduler = self.wait_until_current(scheduler, caller)?;
        scheduler
            .current_thread()
            .ok_or(OsThreadSchedulerError::NoCurrentThread)
    }

    /// Identidade Nitro associada à thread de sistema operacional que executa esta chamada.
    ///
    /// O valor é thread-local: ele identifica o titular do run-token no contexto
    /// hospedeiro atual, sem consultar ou inferir o ponteiro C global do NitroSDK.
    #[must_use]
    pub fn bound_current_thread_id() -> Option<OsThreadId> {
        ACTIVE_OS_THREAD_BINDING
            .with(|binding| binding.borrow().as_ref().map(|active| active.thread_id))
    }

    /// Estado do registro Nitro indicado, consultado na sessão vinculada à thread host.
    ///
    /// É usado para espelhar no OSThread C host-native o estado que o scheduler
    /// publicou ao transferir o run-token. Retorna None fora de um binding ou
    /// quando o ID não pertence à sessão ativa.
    #[must_use]
    pub fn bound_thread_state(thread_id: u64) -> Option<OsThreadState> {
        ACTIVE_OS_THREAD_BINDING.with(|slot| {
            let binding = slot.borrow();
            let active = binding.as_ref()?;
            active
                .runtime
                .thread(OsThreadId(thread_id))
                .map(|snapshot| snapshot.state)
        })
    }

    /// Executa OS_YieldThread pela identidade vinculada à thread host atual.
    ///
    /// Fora de uma thread Nitro vinculada retorna None, permitindo que a ABI C
    /// recuse a chamada sem acessar estado global de outra sessão.
    pub fn yield_bound_current_thread() -> Result<Option<OsThreadId>, OsThreadSchedulerError> {
        let binding = ACTIVE_OS_THREAD_BINDING.with(|slot| slot.borrow().clone());
        let Some(binding) = binding else {
            return Ok(None);
        };
        binding.runtime.yield_current(binding.thread_id).map(Some)
    }

    /// Reavalia o scheduler a partir da thread Nitro vinculada à thread host atual.
    pub fn reschedule_bound_current_thread() -> Result<Option<OsThreadId>, OsThreadSchedulerError> {
        let binding = ACTIVE_OS_THREAD_BINDING.with(|slot| slot.borrow().clone());
        let Some(binding) = binding else {
            return Ok(None);
        };
        binding
            .runtime
            .reschedule_current(binding.thread_id)
            .map(Some)
    }

    /// Desabilita o scheduler na thread Nitro vinculada à thread host atual.
    pub fn disable_bound_current_scheduler() -> Result<Option<u32>, OsThreadSchedulerError> {
        let binding = ACTIVE_OS_THREAD_BINDING.with(|slot| slot.borrow().clone());
        let Some(binding) = binding else {
            return Ok(None);
        };
        binding
            .runtime
            .disable_scheduler(binding.thread_id)
            .map(Some)
    }

    /// Reabilita o scheduler na thread vinculada e aguarda se houver preempção.
    pub fn enable_bound_current_scheduler() -> Result<Option<u32>, OsThreadSchedulerError> {
        let binding = ACTIVE_OS_THREAD_BINDING.with(|slot| slot.borrow().clone());
        let Some(binding) = binding else {
            return Ok(None);
        };
        binding
            .runtime
            .enable_scheduler(binding.thread_id)
            .map(Some)
    }

    /// Encerra a thread corrente e entrega o token à próxima identidade pronta.
    ///
    /// O host deve encerrar a função da thread após esta chamada retornar.
    pub fn terminate_current(
        &self,
        caller: OsThreadId,
    ) -> Result<OsThreadId, OsThreadSchedulerError> {
        let mut scheduler = self.lock_scheduler();
        Self::require_current(&scheduler, caller)?;
        let next = scheduler.terminate_current()?;
        self.shared.changed.notify_all();
        Ok(next)
    }

    /// Retorna a thread atualmente selecionada pelo scheduler.
    pub fn current_thread(&self) -> Option<OsThreadId> {
        self.lock_scheduler().current_thread()
    }

    /// Retorna um snapshot da thread registrada.
    pub fn thread(&self, id: OsThreadId) -> Option<OsThreadSnapshot> {
        self.lock_scheduler().thread(id)
    }

    /// Retorna a quantidade de identidades registradas, incluindo as terminadas.
    pub fn thread_count(&self) -> usize {
        self.lock_scheduler().thread_count()
    }

    fn discard_unstarted_user_thread(
        &self,
        thread_id: OsThreadId,
        cancel: &AtomicBool,
        started: &AtomicBool,
    ) -> bool {
        let mut scheduler = self.lock_scheduler();
        if started.load(Ordering::Acquire) {
            return false;
        }
        if scheduler.discard_unstarted_user_thread(thread_id) {
            cancel.store(true, Ordering::Release);
            self.shared.changed.notify_all();
            true
        } else {
            false
        }
    }

    fn cancel_unstarted_user_thread(
        &self,
        thread_id: OsThreadId,
        cancel: &AtomicBool,
        started: &AtomicBool,
    ) -> bool {
        self.discard_unstarted_user_thread(thread_id, cancel, started)
    }

    /// Retorna quantas threads aguardam na fila indicada.
    pub fn wait_queue_waiter_count(
        &self,
        id: OsThreadQueueId,
    ) -> Result<usize, OsThreadSchedulerError> {
        self.lock_scheduler().wait_queue_waiter_count(id)
    }

    fn lock_scheduler(&self) -> MutexGuard<'_, OsThreadScheduler> {
        self.shared
            .scheduler
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn require_current(
        scheduler: &OsThreadScheduler,
        caller: OsThreadId,
    ) -> Result<(), OsThreadSchedulerError> {
        if scheduler.current_thread() == Some(caller) {
            Ok(())
        } else {
            Err(OsThreadSchedulerError::NotCurrentThread(caller))
        }
    }

    fn wait_for_turn_or_stop(&self, id: OsThreadId, stop: &AtomicBool) -> bool {
        let mut scheduler = self.lock_scheduler();
        loop {
            if stop.load(Ordering::Acquire) {
                if scheduler.current_thread() == Some(id) {
                    let _ = scheduler.yield_current();
                    self.shared.changed.notify_all();
                }
                return false;
            }
            let Some(snapshot) = scheduler.thread(id) else {
                return false;
            };
            if snapshot.state == OsThreadState::Terminated {
                return false;
            }
            if scheduler.current_thread() == Some(id) {
                return true;
            }
            scheduler = self
                .shared
                .changed
                .wait(scheduler)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }

    fn wait_until_current<'a>(
        &'a self,
        mut scheduler: MutexGuard<'a, OsThreadScheduler>,
        id: OsThreadId,
    ) -> Result<MutexGuard<'a, OsThreadScheduler>, OsThreadSchedulerError> {
        loop {
            let snapshot = scheduler
                .thread(id)
                .ok_or(OsThreadSchedulerError::UnknownThread(id))?;
            if snapshot.state == OsThreadState::Terminated {
                return Err(OsThreadSchedulerError::ThreadTerminated(id));
            }
            if scheduler.current_thread() == Some(id) {
                return Ok(scheduler);
            }
            scheduler = self
                .shared
                .changed
                .wait(scheduler)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn host_user_task_starts_sleeping_and_runs_only_after_direct_wakeup() {
        use super::{
            OsThreadHostRuntime, OsThreadHostTaskJoinError, OsThreadPriority, OsThreadState,
        };
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let runtime = OsThreadHostRuntime::new().unwrap();
        let (launcher, _) = runtime.system_threads().unwrap();
        let queue = runtime.create_wait_queue(launcher).unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let worker_calls = Arc::clone(&calls);
        let mut task = runtime
            .spawn_user_task(
                launcher,
                queue,
                OsThreadPriority::new(5).unwrap(),
                move || {
                    worker_calls.fetch_add(1, Ordering::AcqRel);
                },
            )
            .unwrap();

        let id = task.id();
        assert_eq!(runtime.thread(id).unwrap().state, OsThreadState::Sleeping);
        assert!(!task.is_started());
        assert_eq!(calls.load(Ordering::Acquire), 0);
        assert!(matches!(
            task.join(),
            Err(OsThreadHostTaskJoinError::NotTerminated(found)) if found == id
        ));

        let _launcher_binding = runtime.bind_current_thread(launcher, queue).unwrap();
        assert_eq!(task.wake(launcher), Ok(true));
        assert!(task.is_started());
        assert_eq!(calls.load(Ordering::Acquire), 1);
        assert_eq!(runtime.current_thread(), Some(launcher));
        assert_eq!(runtime.thread(id).unwrap().state, OsThreadState::Terminated);
        assert_eq!(task.join(), Ok(()));
        assert!(task.is_finished());
    }

    #[test]
    fn host_user_task_catches_entry_panic_and_releases_run_token() {
        use super::{OsThreadHostRuntime, OsThreadHostTaskJoinError, OsThreadPriority};
        let runtime = OsThreadHostRuntime::new().unwrap();
        let (launcher, _) = runtime.system_threads().unwrap();
        let queue = runtime.create_wait_queue(launcher).unwrap();
        let mut task = runtime
            .spawn_user_task(launcher, queue, OsThreadPriority::new(5).unwrap(), || {
                panic!("panic sintético da função de entrada");
            })
            .unwrap();
        let id = task.id();
        let _launcher_binding = runtime.bind_current_thread(launcher, queue).unwrap();

        assert_eq!(task.wake(launcher), Ok(true));
        assert_eq!(runtime.current_thread(), Some(launcher));
        assert_eq!(
            task.join(),
            Err(OsThreadHostTaskJoinError::TaskPanicked(id))
        );
        assert!(task.is_finished());
    }

    #[test]
    fn dropping_an_unstarted_host_user_task_removes_its_sleeping_record() {
        use super::{OsThreadHostRuntime, OsThreadPriority};
        let runtime = OsThreadHostRuntime::new().unwrap();
        let (launcher, _) = runtime.system_threads().unwrap();
        let queue = runtime.create_wait_queue(launcher).unwrap();
        let task = runtime
            .spawn_user_task(launcher, queue, OsThreadPriority::new(8).unwrap(), || {})
            .unwrap();
        let id = task.id();

        assert_eq!(runtime.thread_count(), 3);
        drop(task);
        assert_eq!(runtime.thread(id), None);
        assert_eq!(runtime.thread_count(), 2);
        assert_eq!(runtime.current_thread(), Some(launcher));
    }

    #[test]
    fn timed_sleep_releases_run_token_and_wakes_at_deadline() {
        use super::{OsThreadHostRuntime, OsThreadState};
        use std::time::{Duration, Instant};

        let runtime = OsThreadHostRuntime::new().unwrap();
        let (launcher, idle) = runtime.system_threads().unwrap();
        let queue = runtime.create_wait_queue(launcher).unwrap();
        let _binding = runtime.bind_current_thread(launcher, queue).unwrap();
        let delay = Duration::from_millis(8);
        let started = Instant::now();

        assert_eq!(runtime.sleep_current_for(launcher, delay), Ok(launcher));
        assert!(started.elapsed() >= delay);
        assert_eq!(runtime.current_thread(), Some(launcher));
        assert_eq!(
            runtime.thread(launcher).unwrap().state,
            OsThreadState::Running
        );
        assert_eq!(runtime.thread(idle).unwrap().state, OsThreadState::Ready);
    }

    #[test]
    fn timed_sleep_ignores_an_early_wakeup_until_its_deadline() {
        use super::{OsThreadHostRuntime, OsThreadPriority};
        use std::thread;
        use std::time::{Duration, Instant};

        let runtime = OsThreadHostRuntime::new().unwrap();
        let (launcher, _) = runtime.system_threads().unwrap();
        let queue = runtime.create_wait_queue(launcher).unwrap();
        let worker = runtime
            .create_thread(launcher, OsThreadPriority::new(20).unwrap())
            .unwrap();
        let worker_runtime = runtime.clone();
        let worker_host = thread::spawn(move || {
            worker_runtime.wait_for_turn(worker).unwrap();
            let _binding = worker_runtime.bind_current_thread(worker, queue).unwrap();
            // Desperta a launcher antes do prazo. O OS_Sleep deve voltar a
            // suspender a launcher em vez de retornar antecipadamente.
            worker_runtime.wake_thread(worker, launcher).unwrap();
            worker_runtime.terminate_current(worker).unwrap();
        });

        let _launcher_binding = runtime.bind_current_thread(launcher, queue).unwrap();
        assert_eq!(runtime.wake_thread(launcher, worker), Ok(true));
        // A primeira solicitação deixa o worker pronto, mas a prioridade 16
        // da launcher mantém o token até ela iniciar o sleep.
        let delay = Duration::from_millis(20);
        let started = Instant::now();
        runtime.sleep_current_for(launcher, delay).unwrap();

        worker_host.join().unwrap();
        assert!(started.elapsed() >= delay);
        assert_eq!(runtime.current_thread(), Some(launcher));
    }

    #[test]
    fn run_token_gates_each_bounded_arm7_peer_service_step() {
        use super::{OsThreadHostRuntime, OsThreadSchedulerError};
        use crate::pxi::{PxiArm7StartupPeer, PxiIpcSyncLink};

        let runtime = OsThreadHostRuntime::new().unwrap();
        let (launcher, idle) = runtime.system_threads().unwrap();
        let link = PxiIpcSyncLink::new();
        let mut peer = PxiArm7StartupPeer::new(link.clone());

        link.write_arm9_subpintf(0x0800);
        runtime
            .service_arm7_peer_step(launcher, &mut peer)
            .expect("a thread que possui o run-token pode ceder um turno ao peer");

        assert_eq!(peer.current_sync_nibble(), 7);

        link.write_arm9_subpintf(0x0700);
        assert_eq!(
            runtime.service_arm7_peer_step(idle, &mut peer),
            Err(OsThreadSchedulerError::NotCurrentThread(idle))
        );
        assert_eq!(
            peer.current_sync_nibble(),
            7,
            "peer não avança quando o chamador não possui o run-token"
        );

        runtime
            .service_arm7_peer_step(launcher, &mut peer)
            .expect("o launcher ainda possui o run-token");
        assert_eq!(peer.current_sync_nibble(), 6);
    }

    #[test]
    fn idle_halt_hook_runs_with_idle_token_and_wakes_waiting_game_threads() {
        use super::{OsThreadHostRuntime, OsThreadPriority, OsThreadState};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{Arc, mpsc};
        use std::thread;

        let runtime = OsThreadHostRuntime::new().unwrap();
        let (launcher, idle) = runtime.system_threads().unwrap();
        let queue = runtime.create_wait_queue(launcher).unwrap();
        let worker = runtime
            .create_thread(launcher, OsThreadPriority::new(5).unwrap())
            .unwrap();

        let idle_frames = Arc::new(AtomicUsize::new(0));
        let observed_frames = Arc::clone(&idle_frames);
        let idle_pump = runtime
            .spawn_idle_halt_hook(queue, move || {
                observed_frames.fetch_add(1, Ordering::AcqRel);
                OsThreadHostRuntime::wake_bound_current_wait_queue()
                    .expect("idle deve acordar a fila IRQ");
            })
            .unwrap();

        let worker_runtime = runtime.clone();
        let (worker_done, worker_result) = mpsc::channel();
        let worker_host = thread::spawn(move || {
            worker_runtime.wait_for_turn(worker).unwrap();
            let _binding = worker_runtime.bind_current_thread(worker, queue).unwrap();
            worker_runtime
                .sleep_current_on_queue(worker, queue)
                .unwrap();
            worker_done.send(true).unwrap();
            worker_runtime.terminate_current(worker).unwrap();
        });

        let _launcher_binding = runtime.bind_current_thread(launcher, queue).unwrap();
        assert_eq!(runtime.wake_thread(launcher, worker), Ok(true));
        assert_eq!(
            runtime.sleep_current_on_queue(launcher, queue),
            Ok(launcher)
        );
        assert!(worker_result.recv().unwrap());
        worker_host.join().unwrap();

        assert_eq!(idle_frames.load(Ordering::Acquire), 1);
        assert_eq!(runtime.current_thread(), Some(launcher));
        assert_eq!(runtime.thread(idle).unwrap().state, OsThreadState::Ready);
        drop(idle_pump);
    }

    #[test]
    fn registered_arm7_peer_is_serviced_only_by_the_bound_run_token_owner() {
        use super::{OsThreadHostRuntime, OsThreadSchedulerError};
        use crate::pxi::{PxiArm7StartupPeer, PxiIpcSyncLink};

        let runtime = OsThreadHostRuntime::new().unwrap();
        let (launcher, _) = runtime.system_threads().unwrap();
        let queue = runtime.create_wait_queue(launcher).unwrap();
        let link = PxiIpcSyncLink::new();
        runtime
            .install_arm7_peer(PxiArm7StartupPeer::new(link.clone()))
            .expect("instalar o peer ARM7 uma vez");
        assert_eq!(
            runtime.install_arm7_peer(PxiArm7StartupPeer::new(link.clone())),
            Err(OsThreadSchedulerError::Arm7PeerAlreadyInstalled)
        );

        let _binding = runtime.bind_current_thread(launcher, queue).unwrap();
        link.write_arm9_subpintf(0x0800);
        assert_eq!(
            OsThreadHostRuntime::service_bound_arm7_peer_step(),
            Ok(Some(true))
        );
        assert_eq!(link.arm7_sync_nibble(), 7);
    }

    #[test]
    fn deferred_wakeup_keeps_idle_as_token_owner_until_explicit_yield() {
        let mut scheduler = OsThreadScheduler::new();
        let (launcher, idle) = scheduler.initialize().unwrap();
        let queue = scheduler.create_wait_queue().unwrap();
        let worker = scheduler
            .create_thread(OsThreadPriority::new(5).unwrap())
            .unwrap();

        scheduler.wake_thread(worker).unwrap();
        assert_eq!(scheduler.current_thread(), Some(worker));
        scheduler.sleep_current_on_queue(queue).unwrap();
        assert_eq!(scheduler.current_thread(), Some(launcher));
        scheduler.sleep_current_on_queue(queue).unwrap();
        assert_eq!(scheduler.current_thread(), Some(idle));

        assert_eq!(scheduler.wake_queue_deferred(queue), Ok(2));
        assert_eq!(scheduler.current_thread(), Some(idle));
        assert_eq!(
            scheduler.thread(launcher).unwrap().state,
            OsThreadState::Ready
        );
        assert_eq!(
            scheduler.thread(worker).unwrap().state,
            OsThreadState::Ready
        );

        assert_eq!(scheduler.yield_current(), Ok(worker));
    }

    #[test]
    fn scheduler_rejects_a_second_idle_host_pump() {
        use super::{OsThreadHostRuntime, OsThreadSchedulerError};

        let runtime = OsThreadHostRuntime::new().unwrap();
        let (launcher, _) = runtime.system_threads().unwrap();
        let queue = runtime.create_wait_queue(launcher).unwrap();
        let pump = runtime.spawn_idle_halt_hook(queue, || {}).unwrap();

        assert!(matches!(
            runtime.spawn_idle_halt_hook(queue, || {}),
            Err(OsThreadSchedulerError::AlreadyInitialized)
        ));
        drop(pump);
    }

    use super::{
        OsThreadKind, OsThreadPriority, OsThreadQueueId, OsThreadScheduler, OsThreadSchedulerError,
        OsThreadState,
    };

    fn initialized() -> (OsThreadScheduler, super::OsThreadId, super::OsThreadId) {
        let mut scheduler = OsThreadScheduler::new();
        let (launcher, idle) = scheduler.initialize().unwrap();
        (scheduler, launcher, idle)
    }

    #[test]
    fn initialization_registers_launcher_and_idle_threads() {
        let (scheduler, launcher, idle) = initialized();

        assert_eq!(launcher.get(), 0, "Nitro reserva ID 0 para launcher");
        assert_eq!(idle.get(), 1, "Nitro cria idle como primeira thread do SDK");

        let launcher_state = scheduler.thread(launcher).unwrap();
        assert_eq!(launcher_state.kind, OsThreadKind::Launcher);
        assert_eq!(launcher_state.priority, OsThreadPriority::LAUNCHER);
        assert_eq!(launcher_state.state, OsThreadState::Running);
        assert_eq!(scheduler.current_thread(), Some(launcher));

        let idle_state = scheduler.thread(idle).unwrap();
        assert_eq!(idle_state.kind, OsThreadKind::Idle);
        assert_eq!(idle_state.priority, OsThreadPriority::IDLE);
        assert_eq!(idle_state.state, OsThreadState::Ready);
        assert_eq!(scheduler.thread_count(), 2);
    }

    #[test]
    fn user_thread_starts_sleeping_and_wakes_only_when_requested() {
        let (mut scheduler, launcher, _) = initialized();
        let thread = scheduler
            .create_thread(OsThreadPriority::new(8).unwrap())
            .unwrap();

        assert_eq!(
            scheduler.thread(thread).unwrap().state,
            OsThreadState::Sleeping
        );
        assert_eq!(scheduler.current_thread(), Some(launcher));
        assert!(scheduler.wake_thread(thread).unwrap());
        assert_eq!(scheduler.current_thread(), Some(thread));
        assert!(!scheduler.wake_thread(thread).unwrap());
    }

    #[test]
    fn higher_priority_wakeup_preempts_and_sleep_returns_to_launcher() {
        let (mut scheduler, launcher, _) = initialized();
        let worker = scheduler
            .create_thread(OsThreadPriority::new(4).unwrap())
            .unwrap();

        scheduler.wake_thread(worker).unwrap();
        assert_eq!(scheduler.current_thread(), Some(worker));
        assert_eq!(
            scheduler.thread(launcher).unwrap().state,
            OsThreadState::Ready
        );

        assert_eq!(scheduler.sleep_current().unwrap(), launcher);
        assert_eq!(
            scheduler.thread(worker).unwrap().state,
            OsThreadState::Sleeping
        );
        assert_eq!(
            scheduler.thread(launcher).unwrap().state,
            OsThreadState::Running
        );
    }

    #[test]
    fn yield_moves_current_behind_ready_peers_of_the_same_priority() {
        let (mut scheduler, launcher, _) = initialized();
        let first = scheduler.create_thread(OsThreadPriority::LAUNCHER).unwrap();
        let second = scheduler.create_thread(OsThreadPriority::LAUNCHER).unwrap();

        scheduler.wake_thread(first).unwrap();
        scheduler.wake_thread(second).unwrap();
        assert_eq!(scheduler.current_thread(), Some(launcher));

        assert_eq!(scheduler.yield_current().unwrap(), first);
        assert_eq!(scheduler.yield_current().unwrap(), second);
        assert_eq!(scheduler.yield_current().unwrap(), launcher);
    }

    #[test]
    fn idle_runs_only_when_all_higher_priority_threads_sleep() {
        let (mut scheduler, launcher, idle) = initialized();
        assert_eq!(scheduler.sleep_current().unwrap(), idle);
        assert_eq!(
            scheduler.thread(launcher).unwrap().state,
            OsThreadState::Sleeping
        );
        assert_eq!(
            scheduler.thread(idle).unwrap().state,
            OsThreadState::Running
        );
    }

    #[test]
    fn waking_a_higher_priority_thread_preempts_idle() {
        let (mut scheduler, launcher, idle) = initialized();
        let worker = scheduler
            .create_thread(OsThreadPriority::new(3).unwrap())
            .unwrap();

        scheduler.sleep_current().unwrap();
        assert_eq!(scheduler.current_thread(), Some(idle));
        scheduler.wake_thread(launcher).unwrap();
        assert_eq!(scheduler.current_thread(), Some(launcher));
        scheduler.sleep_current().unwrap();
        scheduler.wake_thread(worker).unwrap();
        assert_eq!(scheduler.current_thread(), Some(worker));
    }

    #[test]
    fn nested_scheduler_disable_defers_preemption_until_enable() {
        let (mut scheduler, launcher, _) = initialized();
        let worker = scheduler
            .create_thread(OsThreadPriority::new(2).unwrap())
            .unwrap();

        assert_eq!(scheduler.disable_scheduler().unwrap(), 1);
        assert_eq!(scheduler.disable_scheduler().unwrap(), 2);
        scheduler.wake_thread(worker).unwrap();
        assert_eq!(scheduler.current_thread(), Some(launcher));

        assert_eq!(scheduler.enable_scheduler().unwrap(), 1);
        assert_eq!(scheduler.current_thread(), Some(launcher));
        assert_eq!(scheduler.enable_scheduler().unwrap(), 0);
        assert_eq!(scheduler.current_thread(), Some(worker));
    }

    #[test]
    fn priority_change_can_preempt_the_current_thread() {
        let (mut scheduler, launcher, _) = initialized();
        let worker = scheduler
            .create_thread(OsThreadPriority::new(20).unwrap())
            .unwrap();
        scheduler.wake_thread(worker).unwrap();
        assert_eq!(scheduler.current_thread(), Some(launcher));
        assert!(
            scheduler
                .set_priority(worker, OsThreadPriority::new(5).unwrap())
                .unwrap()
        );
        assert_eq!(scheduler.current_thread(), Some(worker));
    }

    #[test]
    fn a_terminated_user_thread_cannot_be_woken_again() {
        let (mut scheduler, launcher, _) = initialized();
        let worker = scheduler
            .create_thread(OsThreadPriority::new(5).unwrap())
            .unwrap();
        scheduler.wake_thread(worker).unwrap();

        assert_eq!(scheduler.terminate_current().unwrap(), launcher);
        assert_eq!(
            scheduler.thread(worker).unwrap().state,
            OsThreadState::Terminated
        );
        assert!(!scheduler.wake_thread(worker).unwrap());
    }

    #[test]
    fn invalid_transitions_and_system_thread_protection_are_reported() {
        let mut scheduler = OsThreadScheduler::new();
        assert_eq!(
            scheduler.create_thread(OsThreadPriority::LAUNCHER),
            Err(OsThreadSchedulerError::NotInitialized)
        );
        let (launcher, idle) = scheduler.initialize().unwrap();
        assert_eq!(
            scheduler.initialize().unwrap_err(),
            OsThreadSchedulerError::AlreadyInitialized
        );
        assert_eq!(scheduler.current_thread(), Some(launcher));
        assert_eq!(
            scheduler.terminate_current(),
            Err(OsThreadSchedulerError::SystemThreadCannotTerminate)
        );
        assert_eq!(scheduler.sleep_current(), Ok(idle));
        assert_eq!(scheduler.current_thread(), Some(idle));
        assert_eq!(
            scheduler.sleep_current().unwrap_err(),
            OsThreadSchedulerError::IdleCannotSleep
        );
        assert_eq!(
            scheduler.set_priority(idle, OsThreadPriority::new(4).unwrap()),
            Ok(false)
        );
        assert_eq!(
            scheduler.set_priority(launcher, OsThreadPriority::IDLE),
            Err(OsThreadSchedulerError::InvalidPriority(32))
        );
        assert!(OsThreadPriority::new(32).is_err());
    }

    #[test]
    fn wait_queue_wakes_all_waiters_and_selects_by_thread_priority() {
        let (mut scheduler, launcher, _) = initialized();
        let queue = scheduler.create_wait_queue().unwrap();
        let lower_priority = scheduler
            .create_thread(OsThreadPriority::new(8).unwrap())
            .unwrap();
        let higher_priority = scheduler
            .create_thread(OsThreadPriority::new(4).unwrap())
            .unwrap();

        assert!(scheduler.wake_thread(lower_priority).unwrap());
        assert_eq!(scheduler.current_thread(), Some(lower_priority));
        assert_eq!(scheduler.sleep_current_on_queue(queue), Ok(launcher));

        assert!(scheduler.wake_thread(higher_priority).unwrap());
        assert_eq!(scheduler.current_thread(), Some(higher_priority));
        assert_eq!(scheduler.sleep_current_on_queue(queue), Ok(launcher));

        assert_eq!(scheduler.wait_queue_waiter_count(queue), Ok(2));
        assert_eq!(scheduler.wake_queue(queue), Ok(2));
        assert_eq!(scheduler.wait_queue_waiter_count(queue), Ok(0));
        assert_eq!(scheduler.current_thread(), Some(higher_priority));
        assert_eq!(
            scheduler.thread(higher_priority).unwrap().state,
            OsThreadState::Running
        );
        assert_eq!(
            scheduler.thread(lower_priority).unwrap().state,
            OsThreadState::Ready
        );
        assert_eq!(scheduler.thread(lower_priority).unwrap().wait_queue, None);
    }

    #[test]
    fn direct_wakeup_removes_thread_from_its_wait_queue() {
        let (mut scheduler, launcher, _) = initialized();
        let queue = scheduler.create_wait_queue().unwrap();
        let worker = scheduler
            .create_thread(OsThreadPriority::new(5).unwrap())
            .unwrap();

        scheduler.wake_thread(worker).unwrap();
        assert_eq!(scheduler.current_thread(), Some(worker));
        assert_eq!(scheduler.sleep_current_on_queue(queue), Ok(launcher));
        assert_eq!(scheduler.wait_queue_waiter_count(queue), Ok(1));

        assert!(scheduler.wake_thread(worker).unwrap());
        assert_eq!(scheduler.current_thread(), Some(worker));
        assert_eq!(scheduler.wait_queue_waiter_count(queue), Ok(0));
        assert_eq!(scheduler.thread(worker).unwrap().wait_queue, None);
        assert_eq!(scheduler.wake_queue(queue), Ok(0));
    }

    #[test]
    fn host_runtime_hands_off_one_token_through_queue_sleep_and_wakeup() {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };

        let runtime = super::OsThreadHostRuntime::new().unwrap();
        let (launcher, _) = runtime.system_threads().unwrap();
        let queue = runtime.create_wait_queue(launcher).unwrap();
        let worker = runtime
            .create_thread(launcher, OsThreadPriority::new(5).unwrap())
            .unwrap();
        let worker_runtime = runtime.clone();
        let started = Arc::new(AtomicBool::new(false));
        let resumed = Arc::new(AtomicBool::new(false));
        let worker_started = Arc::clone(&started);
        let worker_resumed = Arc::clone(&resumed);

        let handle = std::thread::spawn(move || {
            worker_runtime.wait_for_turn(worker).unwrap();
            worker_started.store(true, Ordering::SeqCst);
            worker_runtime
                .sleep_current_on_queue(worker, queue)
                .unwrap();
            worker_resumed.store(true, Ordering::SeqCst);
            worker_runtime.terminate_current(worker).unwrap();
        });

        assert_eq!(runtime.current_thread(), Some(launcher));
        assert_eq!(runtime.wake_thread(launcher, worker), Ok(true));
        assert!(started.load(Ordering::SeqCst));
        assert_eq!(
            runtime.thread(worker).unwrap().state,
            OsThreadState::Sleeping
        );
        assert_eq!(runtime.wait_queue_waiter_count(queue), Ok(1));

        assert_eq!(runtime.wake_queue(launcher, queue), Ok(1));
        assert!(resumed.load(Ordering::SeqCst));
        handle.join().unwrap();
        assert_eq!(runtime.current_thread(), Some(launcher));
        assert_eq!(
            runtime.thread(worker).unwrap().state,
            OsThreadState::Terminated
        );
    }

    #[test]
    fn host_runtime_changes_sleeping_thread_priority_without_changing_token_owner() {
        let runtime = super::OsThreadHostRuntime::new().unwrap();
        let (launcher, idle) = runtime.system_threads().unwrap();
        let worker = runtime
            .create_thread(launcher, OsThreadPriority::new(20).unwrap())
            .unwrap();

        assert_eq!(
            runtime.set_thread_priority(launcher, worker, OsThreadPriority::new(5).unwrap()),
            Ok(true)
        );
        let snapshot = runtime.thread(worker).unwrap();
        assert_eq!(snapshot.priority, OsThreadPriority::new(5).unwrap());
        assert_eq!(snapshot.state, OsThreadState::Sleeping);
        assert_eq!(runtime.current_thread(), Some(launcher));

        assert_eq!(
            runtime.set_thread_priority(launcher, idle, OsThreadPriority::new(8).unwrap()),
            Ok(false),
            "a prioridade Nitro da thread idle não pode ser alterada"
        );
        assert_eq!(runtime.current_thread(), Some(launcher));
    }

    #[test]
    fn host_runtime_rejects_operations_without_the_run_token() {
        let runtime = super::OsThreadHostRuntime::new().unwrap();
        let (launcher, _) = runtime.system_threads().unwrap();
        let worker = runtime
            .create_thread(launcher, OsThreadPriority::new(6).unwrap())
            .unwrap();

        assert_eq!(
            runtime.wake_thread(worker, launcher),
            Err(OsThreadSchedulerError::NotCurrentThread(worker))
        );
        assert_eq!(runtime.current_thread(), Some(launcher));
    }

    #[test]
    fn wait_queue_errors_are_explicit_and_queues_are_session_scoped() {
        let mut scheduler = OsThreadScheduler::new();
        assert_eq!(
            scheduler.create_wait_queue(),
            Err(OsThreadSchedulerError::NotInitialized)
        );
        let _ = scheduler.initialize().unwrap();
        let queue = scheduler.create_wait_queue().unwrap();
        let foreign = OsThreadQueueId(queue.get() + 100);

        assert_eq!(
            scheduler.wait_queue_waiter_count(foreign),
            Err(OsThreadSchedulerError::UnknownQueue(foreign))
        );
        assert_eq!(
            scheduler.sleep_current_on_queue(foreign),
            Err(OsThreadSchedulerError::UnknownQueue(foreign))
        );
        assert_eq!(
            scheduler.wake_queue(foreign),
            Err(OsThreadSchedulerError::UnknownQueue(foreign))
        );
    }
}
