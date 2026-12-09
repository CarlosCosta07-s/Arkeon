//! ABI C host-native para os SysTaskManager originais de Platinum.
//!
//! Os ponteiros deste wire layout são ponteiros C nativos do mesmo processo,
//! não endereços guest DS nem tokens de 32 bits. O bloco contíguo continua sendo
//! propriedade do chamador, como em SysTaskManager_Init do upstream fixado.

use std::ffi::c_void;
use std::mem::{align_of, offset_of, size_of};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

static MAIN_TASK_MANAGER: AtomicPtr<SysTaskManagerWire> = AtomicPtr::new(ptr::null_mut());
static VBLANK_TASK_MANAGER: AtomicPtr<SysTaskManagerWire> = AtomicPtr::new(ptr::null_mut());
static POST_VBLANK_TASK_MANAGER: AtomicPtr<SysTaskManagerWire> = AtomicPtr::new(ptr::null_mut());
static PRINT_TASK_MANAGER: AtomicPtr<SysTaskManagerWire> = AtomicPtr::new(ptr::null_mut());
static TASK_MANAGERS_BOUND: AtomicBool = AtomicBool::new(false);
static SYSTEM_TASK_MANAGER_SLOTS: AtomicPtr<PlatinumSystemTaskManagerPrefixWire> =
    AtomicPtr::new(ptr::null_mut());

/// Host ABI prefix ending at the four task-manager pointers in Platinum's System.
///
/// The six leading callback/data fields follow the pinned upstream
/// `include/system.h`; the complete game-owned structure may append the
/// remaining System fields after this prefix.
#[derive(Debug)]
#[repr(C)]
pub struct PlatinumSystemTaskManagerPrefixWire {
    vblank_callback: Option<extern "C" fn(*mut c_void)>,
    vblank_callback_data: *mut c_void,
    hblank_callback: Option<extern "C" fn(*mut c_void)>,
    hblank_callback_data: *mut c_void,
    dummy_callback_10: Option<extern "C" fn()>,
    dummy_callback_14: Option<extern "C" fn()>,
    main_task_mgr: *mut SysTaskManagerWire,
    vblank_task_mgr: *mut SysTaskManagerWire,
    post_vblank_task_mgr: *mut SysTaskManagerWire,
    print_task_mgr: *mut SysTaskManagerWire,
}

// SAFETY: the prefix is boxed by the persistent Platinum ARM9 session,
// so moving its owner never relocates the object addressed by the C binding.
// The raw manager pointers refer into the same retained Main-arena backing.
// All reads/writes of these fields and managers must remain serialized by the
// single game run-token; the type is Send but deliberately not Sync.
unsafe impl Send for PlatinumSystemTaskManagerPrefixWire {}

impl PlatinumSystemTaskManagerPrefixWire {
    /// Creates an empty prefix with all callbacks and task-manager slots cleared.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            vblank_callback: None,
            vblank_callback_data: ptr::null_mut(),
            hblank_callback: None,
            hblank_callback_data: ptr::null_mut(),
            dummy_callback_10: None,
            dummy_callback_14: None,
            main_task_mgr: ptr::null_mut(),
            vblank_task_mgr: ptr::null_mut(),
            post_vblank_task_mgr: ptr::null_mut(),
            print_task_mgr: ptr::null_mut(),
        }
    }

    /// Returns manager pointers in Main/VBlank/PostVBlank/Print order.
    ///
    /// The pointers remain valid only while the configured OS Main arena and
    /// this System prefix are retained and before host-arena teardown.
    #[must_use]
    pub const fn manager_pointers(&self) -> [*mut SysTaskManagerWire; 4] {
        [
            self.main_task_mgr,
            self.vblank_task_mgr,
            self.post_vblank_task_mgr,
            self.print_task_mgr,
        ]
    }

    /// Returns the host ABI size, alignment and ten System-prefix field offsets.
    ///
    /// The result is compared against the original upstream `System` declaration
    /// when the pinned Platinum unit is linked into the host.
    #[must_use]
    pub fn abi_layout() -> [usize; 12] {
        [
            size_of::<Self>(),
            align_of::<Self>(),
            offset_of!(Self, vblank_callback),
            offset_of!(Self, vblank_callback_data),
            offset_of!(Self, hblank_callback),
            offset_of!(Self, hblank_callback_data),
            offset_of!(Self, dummy_callback_10),
            offset_of!(Self, dummy_callback_14),
            offset_of!(Self, main_task_mgr),
            offset_of!(Self, vblank_task_mgr),
            offset_of!(Self, post_vblank_task_mgr),
            offset_of!(Self, print_task_mgr),
        ]
    }
}

impl Default for PlatinumSystemTaskManagerPrefixWire {
    fn default() -> Self {
        Self::new()
    }
}

/// Assinatura C original de SysTaskFunc.
pub type SysTaskFunc = extern "C" fn(*mut SysTaskWire, *mut c_void);

/// Estado Active do enum TaskState original.
pub const SYS_TASK_STATE_ACTIVE: i32 = 0;
/// Estado Inactive do enum TaskState original.
pub const SYS_TASK_STATE_INACTIVE: i32 = 1;

/// Layout C host-native de um nó SysTask.
///
/// Os três links e o parâmetro/callback usam a largura de ponteiro do alvo
/// atual. O probe C do Arkeon compara tamanho, alinhamento e offsets em cada
/// toolchain; este tipo não é um wire layout ARM32 independente da plataforma.
#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct SysTaskWire {
    /// Gerenciador que possui este nó.
    pub manager: *mut SysTaskManagerWire,
    /// Nó anterior na lista circular.
    pub prev_task: *mut SysTaskWire,
    /// Próximo nó na lista circular.
    pub next_task: *mut SysTaskWire,
    /// Prioridade numérica original.
    pub priority: u32,
    /// Parâmetro opaco recebido pelo callback.
    pub param: *mut c_void,
    /// Callback C opcional.
    pub callback: Option<SysTaskFunc>,
    /// Valor do enum C TaskState (Active=0, Inactive=1).
    pub state: i32,
}

/// Layout C host-native de SysTaskManager.
///
/// sentinel_task está embutido no cabeçalho; o array de ponteiros livres e o
/// array de nós ficam imediatamente depois do cabeçalho no bloco do chamador.
#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct SysTaskManagerWire {
    /// Capacidade total, como u16 no header upstream.
    pub max_tasks: u16,
    /// Quantidade de slots atualmente alocados.
    pub stack_pointer: u16,
    /// Nó sentinela da lista duplamente encadeada.
    pub sentinel_task: SysTaskWire,
    /// Array de ponteiros livres dentro do bloco contíguo.
    pub task_stack: *mut *mut SysTaskWire,
    /// Array contíguo de nós SysTask dentro do bloco.
    pub tasks: *mut SysTaskWire,
    /// BOOL C: diferente de zero enquanto uma tarefa é adicionada.
    pub locked: i32,
    /// Nó cujo callback está sendo executado.
    pub current_task: *mut SysTaskWire,
    /// Próximo nó que o runner deve visitar.
    pub next_task: *mut SysTaskWire,
}

/// Calcula o tamanho exigido pelo layout C host-native para maxTasks.
///
/// Retorna zero se a multiplicação ou o resultado não couberem em u32,
/// evitando o wrap silencioso do tamanho a ser reservado pelo chamador.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn SysTaskManager_GetRequiredSize(max_tasks: u32) -> u32 {
    let pointer_bytes = size_of::<*mut SysTaskWire>();
    let per_task = pointer_bytes
        .checked_add(size_of::<SysTaskWire>())
        .and_then(|size| size.checked_mul(max_tasks as usize));
    let total = per_task.and_then(|size| size.checked_add(size_of::<SysTaskManagerWire>()));
    total.and_then(|size| u32::try_from(size).ok()).unwrap_or(0)
}

/// Inicializa o gerenciador no bloco contíguo previamente reservado pelo C.
///
/// # Safety
///
/// memory precisa apontar para uma região gravável, exclusiva e alinhada a
/// align_of::<SysTaskManagerWire>(), com pelo menos o tamanho retornado por
/// SysTaskManager_GetRequiredSize(max_tasks). A região deve continuar viva
/// enquanto o gerenciador ou qualquer SysTask retornada estiver em uso.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SysTaskManager_Init(
    max_tasks: u32,
    memory: *mut c_void,
) -> *mut SysTaskManagerWire {
    if memory.is_null()
        || max_tasks > u32::from(u16::MAX)
        || SysTaskManager_GetRequiredSize(max_tasks) == 0
        || !(memory as usize).is_multiple_of(align_of::<SysTaskManagerWire>())
    {
        return ptr::null_mut();
    }

    let manager = memory.cast::<SysTaskManagerWire>();
    let byte_base = memory.cast::<u8>();
    let stack =
        unsafe { byte_base.add(size_of::<SysTaskManagerWire>()) }.cast::<*mut SysTaskWire>();
    let tasks_offset = size_of::<SysTaskManagerWire>()
        .checked_add(size_of::<*mut SysTaskWire>() * max_tasks as usize);
    let Some(tasks_offset) = tasks_offset else {
        return ptr::null_mut();
    };
    let tasks = unsafe { byte_base.add(tasks_offset) }.cast::<SysTaskWire>();

    unsafe {
        ptr::addr_of_mut!((*manager).max_tasks).write(max_tasks as u16);
        ptr::addr_of_mut!((*manager).stack_pointer).write(0);
        ptr::addr_of_mut!((*manager).task_stack).write(stack);
        ptr::addr_of_mut!((*manager).tasks).write(tasks);
        ptr::addr_of_mut!((*manager).locked).write(0);
    }

    unsafe { SysTaskManager_InternalInit(manager) };
    manager
}

/// Inicializa sentinela, nós e pilha de slots de um gerenciador já configurado.
///
/// # Safety
///
/// manager precisa apontar para um SysTaskManagerWire gravável cujo max_tasks,
/// task_stack e tasks descrevam arrays válidos do tamanho declarado.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SysTaskManager_InternalInit(manager: *mut SysTaskManagerWire) {
    if manager.is_null() {
        return;
    }

    let max_tasks = unsafe { ptr::addr_of!((*manager).max_tasks).read() } as usize;
    let stack = unsafe { ptr::addr_of!((*manager).task_stack).read() };
    let tasks = unsafe { ptr::addr_of!((*manager).tasks).read() };
    if max_tasks > 0 && (stack.is_null() || tasks.is_null()) {
        return;
    }

    let sentinel = unsafe { ptr::addr_of_mut!((*manager).sentinel_task) };
    unsafe {
        initialize_task(manager, sentinel, sentinel);
        ptr::addr_of_mut!((*sentinel).prev_task).write(sentinel);
        ptr::addr_of_mut!((*sentinel).next_task).write(sentinel);
        ptr::addr_of_mut!((*manager).stack_pointer).write(0);
        ptr::addr_of_mut!((*manager).current_task).write(sentinel);
        ptr::addr_of_mut!((*manager).next_task).write(sentinel);
    }

    for index in 0..max_tasks {
        let task = unsafe { tasks.add(index) };
        unsafe {
            initialize_task(manager, task, sentinel);
            stack.add(index).write(task);
        }
    }
}

/// Executa uma passagem da lista circular segundo o runner C original.
///
/// # Safety
///
/// manager deve apontar para um gerenciador válido e exclusivo durante a
/// passagem. Todos os nós ativos e callbacks nele registrados precisam
/// permanecer válidos conforme as regras de SysTaskManager.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SysTaskManager_ExecuteTasks(manager: *mut SysTaskManagerWire) {
    if manager.is_null() {
        return;
    }

    let locked = unsafe { ptr::addr_of!((*manager).locked).read() };
    if locked != 0 {
        return;
    }

    let sentinel = unsafe { ptr::addr_of_mut!((*manager).sentinel_task) };
    let first = unsafe { ptr::addr_of!((*sentinel).next_task).read() };
    unsafe { ptr::addr_of_mut!((*manager).current_task).write(first) };

    loop {
        let current = unsafe { ptr::addr_of!((*manager).current_task).read() };
        if current.is_null() || current == sentinel {
            break;
        }

        let next = unsafe { ptr::addr_of!((*current).next_task).read() };
        unsafe { ptr::addr_of_mut!((*manager).next_task).write(next) };

        let state = unsafe { ptr::addr_of!((*current).state).read() };
        if state == SYS_TASK_STATE_ACTIVE {
            let callback = unsafe { ptr::addr_of!((*current).callback).read() };
            if let Some(callback) = callback {
                let parameter = unsafe { ptr::addr_of!((*current).param).read() };
                callback(current, parameter);
            }
        } else {
            unsafe {
                ptr::addr_of_mut!((*current).state).write(SYS_TASK_STATE_ACTIVE);
            }
        }

        // SysTask_Delete pode ajustar manager.next_task durante o callback.
        let next = unsafe { ptr::addr_of!((*manager).next_task).read() };
        unsafe { ptr::addr_of_mut!((*manager).current_task).write(next) };
    }

    unsafe {
        ptr::addr_of_mut!((*manager).current_task).write(sentinel);
        ptr::addr_of_mut!((*sentinel).callback).write(None);
    }
}

/// Adiciona um nó ao pool e à lista ordenada por prioridade.
///
/// # Safety
///
/// manager deve ser um gerenciador válido e exclusivo, e parameter deve
/// permanecer válido pelo tempo em que o callback puder utilizá-lo.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SysTaskManager_AddTask(
    manager: *mut SysTaskManagerWire,
    callback: Option<SysTaskFunc>,
    parameter: *mut c_void,
    priority: u32,
) -> *mut SysTaskWire {
    if manager.is_null() {
        return ptr::null_mut();
    }

    unsafe { ptr::addr_of_mut!((*manager).locked).write(1) };
    let max_tasks = unsafe { ptr::addr_of!((*manager).max_tasks).read() };
    let stack_pointer = unsafe { ptr::addr_of!((*manager).stack_pointer).read() };
    if stack_pointer >= max_tasks {
        unsafe { ptr::addr_of_mut!((*manager).locked).write(0) };
        return ptr::null_mut();
    }

    let stack = unsafe { ptr::addr_of!((*manager).task_stack).read() };
    if stack.is_null() {
        unsafe { ptr::addr_of_mut!((*manager).locked).write(0) };
        return ptr::null_mut();
    }
    let task = unsafe { stack.add(usize::from(stack_pointer)).read() };
    if task.is_null() {
        unsafe { ptr::addr_of_mut!((*manager).locked).write(0) };
        return ptr::null_mut();
    }
    unsafe {
        ptr::addr_of_mut!((*manager).stack_pointer).write(stack_pointer + 1);
        ptr::addr_of_mut!((*task).priority).write(priority);
        ptr::addr_of_mut!((*task).param).write(parameter);
        ptr::addr_of_mut!((*task).callback).write(callback);
    }

    let current = unsafe { ptr::addr_of!((*manager).current_task).read() };
    let current_callback = if current.is_null() {
        None
    } else {
        unsafe { ptr::addr_of!((*current).callback).read() }
    };
    let state = if current_callback.is_some() {
        let current_priority = unsafe { ptr::addr_of!((*current).priority).read() };
        if current_priority <= priority {
            SYS_TASK_STATE_INACTIVE
        } else {
            SYS_TASK_STATE_ACTIVE
        }
    } else {
        SYS_TASK_STATE_ACTIVE
    };
    unsafe { ptr::addr_of_mut!((*task).state).write(state) };

    let sentinel = unsafe { ptr::addr_of_mut!((*manager).sentinel_task) };
    let mut iterator = unsafe { ptr::addr_of!((*sentinel).next_task).read() };
    while !iterator.is_null() && iterator != sentinel {
        let iterator_priority = unsafe { ptr::addr_of!((*iterator).priority).read() };
        if iterator_priority > priority {
            break;
        }
        iterator = unsafe { ptr::addr_of!((*iterator).next_task).read() };
    }

    if !iterator.is_null() && iterator != sentinel {
        let previous = unsafe { ptr::addr_of!((*iterator).prev_task).read() };
        unsafe {
            ptr::addr_of_mut!((*task).prev_task).write(previous);
            ptr::addr_of_mut!((*task).next_task).write(iterator);
            ptr::addr_of_mut!((*previous).next_task).write(task);
            ptr::addr_of_mut!((*iterator).prev_task).write(task);
        }
        let next_task = unsafe { ptr::addr_of!((*manager).next_task).read() };
        if iterator == next_task {
            unsafe { ptr::addr_of_mut!((*manager).next_task).write(task) };
        }
    } else {
        let next_task = unsafe { ptr::addr_of!((*manager).next_task).read() };
        if next_task == sentinel {
            unsafe { ptr::addr_of_mut!((*manager).next_task).write(task) };
        }
        let tail = unsafe { ptr::addr_of!((*sentinel).prev_task).read() };
        unsafe {
            ptr::addr_of_mut!((*task).prev_task).write(tail);
            ptr::addr_of_mut!((*task).next_task).write(sentinel);
            ptr::addr_of_mut!((*tail).next_task).write(task);
            ptr::addr_of_mut!((*sentinel).prev_task).write(task);
        }
    }

    unsafe { ptr::addr_of_mut!((*manager).locked).write(0) };
    task
}

/// Remove o nó atual e devolve seu slot ao topo da pilha livre.
///
/// # Safety
///
/// task deve ser nulo ou apontar para um nó pertencente a um SysTaskManager
/// válido e atualmente alocado. Não chame com um ponteiro já devolvido ao pool.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SysTask_Delete(task: *mut SysTaskWire) {
    if task.is_null() {
        return;
    }
    let manager = unsafe { ptr::addr_of!((*task).manager).read() };
    if manager.is_null() {
        return;
    }

    let next_task = unsafe { ptr::addr_of!((*manager).next_task).read() };
    let task_next = unsafe { ptr::addr_of!((*task).next_task).read() };
    if next_task == task {
        unsafe { ptr::addr_of_mut!((*manager).next_task).write(task_next) };
    }

    let previous = unsafe { ptr::addr_of!((*task).prev_task).read() };
    if previous.is_null() || task_next.is_null() {
        return;
    }
    unsafe {
        ptr::addr_of_mut!((*previous).next_task).write(task_next);
        ptr::addr_of_mut!((*task_next).prev_task).write(previous);
    }

    let stack_pointer = unsafe { ptr::addr_of!((*manager).stack_pointer).read() };
    if stack_pointer == 0 {
        return;
    }
    let new_stack_pointer = stack_pointer - 1;
    let stack = unsafe { ptr::addr_of!((*manager).task_stack).read() };
    if stack.is_null() {
        return;
    }

    let sentinel = unsafe { ptr::addr_of_mut!((*manager).sentinel_task) };
    unsafe {
        initialize_task(manager, task, sentinel);
        stack.add(usize::from(new_stack_pointer)).write(task);
        ptr::addr_of_mut!((*manager).stack_pointer).write(new_stack_pointer);
    }
}

/// Substitui o callback associado ao nó sem alterar prioridade ou parâmetro.
///
/// # Safety
///
/// task deve apontar para um nó atualmente alocado de um gerenciador válido.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SysTask_SetCallback(
    task: *mut SysTaskWire,
    callback: Option<SysTaskFunc>,
) {
    if !task.is_null() {
        unsafe { ptr::addr_of_mut!((*task).callback).write(callback) };
    }
}

/// Retorna o parâmetro opaco do nó.
///
/// # Safety
///
/// task deve ser nulo ou apontar para um nó atualmente alocado.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SysTask_GetParam(task: *mut SysTaskWire) -> *mut c_void {
    if task.is_null() {
        ptr::null_mut()
    } else {
        unsafe { ptr::addr_of!((*task).param).read() }
    }
}

/// Retorna a prioridade numérica do nó.
///
/// # Safety
///
/// task deve ser nulo ou apontar para um nó atualmente alocado.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SysTask_GetPriority(task: *mut SysTaskWire) -> u32 {
    if task.is_null() {
        0
    } else {
        unsafe { ptr::addr_of!((*task).priority).read() }
    }
}

/// Alias de conveniência usado diretamente pelos módulos de Platinum.
///
/// # Safety
///
/// task deve ser nulo ou apontar para um nó atualmente alocado de um
/// SysTaskManager válido; não reutilize um ponteiro já devolvido ao pool.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SysTask_Done(task: *mut SysTaskWire) {
    unsafe { SysTask_Delete(task) };
}

/// Liga os quatro managers globais usados pelos wrappers SysTask_* de Platinum.
///
/// Esta ponte é chamada pela futura inicialização de System/gSystem depois que
/// os quatro blocos contíguos foram alocados e inicializados.
///
/// # Safety
///
/// Cada ponteiro deve identificar um SysTaskManagerWire válido, inicializado,
/// exclusivo para o fluxo de execução do jogo e mantido vivo até
/// Arkeon_UnbindSysTaskManagers. Não desaloque nem reinicialize os managers
/// enquanto qualquer wrapper SysTask_* puder ser chamado.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Arkeon_BindSysTaskManagers(
    main: *mut SysTaskManagerWire,
    vblank: *mut SysTaskManagerWire,
    post_vblank: *mut SysTaskManagerWire,
    print: *mut SysTaskManagerWire,
) -> i32 {
    if main.is_null() || vblank.is_null() || post_vblank.is_null() || print.is_null() {
        return 0;
    }
    if TASK_MANAGERS_BOUND
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return 0;
    }
    MAIN_TASK_MANAGER.store(main, Ordering::Release);
    VBLANK_TASK_MANAGER.store(vblank, Ordering::Release);
    POST_VBLANK_TASK_MANAGER.store(post_vblank, Ordering::Release);
    PRINT_TASK_MANAGER.store(print, Ordering::Release);
    1
}

/// Instala quatro gerenciadores já inicializados nos campos de `System`
/// e publica os wrappers globais numa única operação.
///
/// Esta é a ponte para um proprietário host que alocou os gerenciadores fora
/// do `InitSystem` original. Para o caminho original de Platinum, que já
/// escreve os quatro campos, use `Arkeon_BindPlatinumSystemTaskManagers`.
///
/// A função só aceita os quatro campos vazios. Se a validação ou o binding
/// falhar, não deixa ponteiros parcialmente instalados em `System`.
///
/// # Safety
///
/// `system` deve apontar para um objeto `System` host-native válido,
/// gravável, alinhado e mantido vivo até o unbind. Os quatro gerenciadores
/// precisam ser objetos válidos e exclusivos desta sessão, com memória
/// interna alocada e mantida viva até o desligamento. Nenhuma outra thread
/// pode acessar ou alterar esses objetos durante a instalação.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Arkeon_InstallPlatinumSystemTaskManagers(
    system: *mut c_void,
    main: *mut SysTaskManagerWire,
    vblank: *mut SysTaskManagerWire,
    post_vblank: *mut SysTaskManagerWire,
    print: *mut SysTaskManagerWire,
) -> i32 {
    if system.is_null()
        || !(system as usize).is_multiple_of(align_of::<PlatinumSystemTaskManagerPrefixWire>())
    {
        return 0;
    }

    let system = system.cast::<PlatinumSystemTaskManagerPrefixWire>();
    let previous = unsafe {
        [
            ptr::addr_of!((*system).main_task_mgr).read(),
            ptr::addr_of!((*system).vblank_task_mgr).read(),
            ptr::addr_of!((*system).post_vblank_task_mgr).read(),
            ptr::addr_of!((*system).print_task_mgr).read(),
        ]
    };
    if previous.iter().any(|manager| !manager.is_null()) {
        return 0;
    }

    let managers = [main, vblank, post_vblank, print];
    let capacities = [160_u16, 32, 32, 4];
    for (index, manager) in managers.iter().copied().enumerate() {
        if !manager_matches_capacity(manager, capacities[index])
            || managers[..index].contains(&manager)
        {
            return 0;
        }
    }

    unsafe {
        ptr::addr_of_mut!((*system).main_task_mgr).write(main);
        ptr::addr_of_mut!((*system).vblank_task_mgr).write(vblank);
        ptr::addr_of_mut!((*system).post_vblank_task_mgr).write(post_vblank);
        ptr::addr_of_mut!((*system).print_task_mgr).write(print);
    }

    // SAFETY: the prefix and managers were validated above and the caller
    // guarantees their lifetime and exclusive access through this call.
    if unsafe { Arkeon_BindPlatinumSystemTaskManagers(system.cast()) } == 0 {
        unsafe {
            ptr::addr_of_mut!((*system).main_task_mgr).write(ptr::null_mut());
            ptr::addr_of_mut!((*system).vblank_task_mgr).write(ptr::null_mut());
            ptr::addr_of_mut!((*system).post_vblank_task_mgr).write(ptr::null_mut());
            ptr::addr_of_mut!((*system).print_task_mgr).write(ptr::null_mut());
        }
        return 0;
    }

    1
}

/// Initializes Platinum's four task managers directly from the shared Nitro Main arena.
///
/// This is the host-side equivalent of the four allocation/initialization
/// statements in `pret/pokeplatinum/src/system.c::InitSystem`. The supplied
/// pointer must identify the matching `System` prefix; the arena must already
/// be initialized and `Heap_InitSystem` must have completed.
///
/// On any allocation or binding failure, the low cursor is rewound to its
/// original value and no task-manager pointer remains installed in System.
///
/// # Safety
///
/// `system` must point to a writable, correctly aligned Platinum System
/// object whose first six fields match the pinned `include/system.h` layout.
/// It must remain alive until `Arkeon_UnbindSysTaskManagers` completes. The
/// caller must serialize this operation with the game run-token.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Arkeon_InitializePlatinumSystemTaskManagers(system: *mut c_void) -> i32 {
    use crate::os_arena_ffi::{
        Arkeon_HostArenaIsInitialized, OS_AllocFromMainArenaLo, OS_GetArenaLo, OS_SetArenaLo,
    };

    if system.is_null()
        || !(system as usize).is_multiple_of(align_of::<PlatinumSystemTaskManagerPrefixWire>())
        || TASK_MANAGERS_BOUND.load(Ordering::Acquire)
        || !SYSTEM_TASK_MANAGER_SLOTS.load(Ordering::Acquire).is_null()
        || Arkeon_HostArenaIsInitialized() != 1
        || crate::platinum_heap_ffi::Arkeon_PlatinumHeapIsInitialized() != 1
    {
        return 0;
    }

    let arena_low_before = OS_GetArenaLo(0);
    if arena_low_before.is_null() {
        return 0;
    }

    let capacities = [160_u32, 32, 32, 4];
    let alignment = u32::try_from(align_of::<SysTaskManagerWire>().max(4)).unwrap_or(0);
    if alignment == 0 {
        return 0;
    }

    let mut managers = [ptr::null_mut(); 4];
    for (index, capacity) in capacities.into_iter().enumerate() {
        let required_size = SysTaskManager_GetRequiredSize(capacity);
        if required_size == 0 {
            OS_SetArenaLo(0, arena_low_before);
            return 0;
        }
        let memory = OS_AllocFromMainArenaLo(required_size, alignment);
        if memory.is_null() {
            OS_SetArenaLo(0, arena_low_before);
            return 0;
        }
        let manager = unsafe { SysTaskManager_Init(capacity, memory) };
        if manager.is_null() {
            OS_SetArenaLo(0, arena_low_before);
            return 0;
        }
        managers[index] = manager;
    }

    // SAFETY: all four managers were initialized in contiguous arena blocks;
    // the caller supplies the live System prefix and holds the run-token.
    let installed = unsafe {
        Arkeon_InstallPlatinumSystemTaskManagers(
            system,
            managers[0],
            managers[1],
            managers[2],
            managers[3],
        )
    };
    if installed != 1 {
        OS_SetArenaLo(0, arena_low_before);
        return 0;
    }

    1
}

/// Liga os wrappers globais aos quatro ponteiros já instalados em `gSystem`.
///
/// O ponteiro recebido deve apontar para a estrutura `System` host-native de
/// `pret/pokeplatinum/include/system.h`, compilada para a mesma ABI host.
/// A função confere as capacidades originais 160/32/32/4 e os arrays internos
/// antes de publicar o binding. Deve ser chamada durante InitSystem, depois
/// de os quatro gerenciadores terem sido inicializados.
///
/// # Safety
///
/// `system` deve apontar para um objeto `System` host-native válido, legível,
/// alinhado e mantido vivo até `Arkeon_UnbindSysTaskManagers`. Os quatro
/// ponteiros de gerenciador contidos nele devem apontar para objetos
/// `SysTaskManagerWire` inicializados e legíveis, com seus arrays e nós
/// internos válidos para as capacidades declaradas. Nenhuma outra thread pode
/// alterar o objeto `System` ou esses gerenciadores durante a ligação. Depois
/// da ligação, o chamador deve manter todos esses objetos vivos e não os
/// modificar fora do fluxo serializado do jogo até o desligamento.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Arkeon_BindPlatinumSystemTaskManagers(system: *mut c_void) -> i32 {
    if system.is_null()
        || !(system as usize).is_multiple_of(align_of::<PlatinumSystemTaskManagerPrefixWire>())
    {
        return 0;
    }

    let system = system.cast::<PlatinumSystemTaskManagerPrefixWire>();
    let managers = unsafe {
        [
            ptr::addr_of!((*system).main_task_mgr).read(),
            ptr::addr_of!((*system).vblank_task_mgr).read(),
            ptr::addr_of!((*system).post_vblank_task_mgr).read(),
            ptr::addr_of!((*system).print_task_mgr).read(),
        ]
    };
    let capacities = [160_u16, 32, 32, 4];

    for (index, manager) in managers.iter().copied().enumerate() {
        if !manager_matches_capacity(manager, capacities[index]) {
            return 0;
        }
        if managers[..index].contains(&manager) {
            return 0;
        }
    }

    if SYSTEM_TASK_MANAGER_SLOTS
        .compare_exchange(ptr::null_mut(), system, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return 0;
    }

    // SAFETY: the four manager pointers were read from the caller's valid
    // System object and passed the Platinum capacity/initialization checks.
    let bound =
        unsafe { Arkeon_BindSysTaskManagers(managers[0], managers[1], managers[2], managers[3]) };
    if bound == 0 {
        SYSTEM_TASK_MANAGER_SLOTS.store(ptr::null_mut(), Ordering::Release);
        return 0;
    }

    1
}

fn manager_matches_capacity(manager: *mut SysTaskManagerWire, expected: u16) -> bool {
    if manager.is_null() || !(manager as usize).is_multiple_of(align_of::<SysTaskManagerWire>()) {
        return false;
    }

    // SAFETY: the public binding function requires each pointer to identify a
    // readable, initialized SysTaskManagerWire for this host process.
    unsafe {
        ptr::addr_of!((*manager).max_tasks).read() == expected
            && !ptr::addr_of!((*manager).task_stack).read().is_null()
            && !ptr::addr_of!((*manager).tasks).read().is_null()
            && !ptr::addr_of!((*manager).current_task).read().is_null()
            && !ptr::addr_of!((*manager).next_task).read().is_null()
    }
}

/// Desliga os wrappers globais antes de destruir os quatro managers.
///
/// Se o binding veio de `Arkeon_BindPlatinumSystemTaskManagers`, os quatro
/// campos de `gSystem` também são zerados. O chamador precisa parar NitroMain,
/// callbacks e interrupções antes de invocar esta função.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn Arkeon_UnbindSysTaskManagers() {
    TASK_MANAGERS_BOUND.store(false, Ordering::Release);
    MAIN_TASK_MANAGER.store(ptr::null_mut(), Ordering::Release);
    VBLANK_TASK_MANAGER.store(ptr::null_mut(), Ordering::Release);
    POST_VBLANK_TASK_MANAGER.store(ptr::null_mut(), Ordering::Release);
    PRINT_TASK_MANAGER.store(ptr::null_mut(), Ordering::Release);

    let system = SYSTEM_TASK_MANAGER_SLOTS.swap(ptr::null_mut(), Ordering::AcqRel);
    if !system.is_null() {
        // SAFETY: only the original System object registered by the matching
        // bind call is stored here; shutdown requires the game to be quiescent.
        unsafe {
            ptr::addr_of_mut!((*system).main_task_mgr).write(ptr::null_mut());
            ptr::addr_of_mut!((*system).vblank_task_mgr).write(ptr::null_mut());
            ptr::addr_of_mut!((*system).post_vblank_task_mgr).write(ptr::null_mut());
            ptr::addr_of_mut!((*system).print_task_mgr).write(ptr::null_mut());
        }
    }
}

/// Adiciona uma tarefa ao manager principal (SysTask_Start).
///
/// Retorna NULL quando os managers ainda não foram vinculados ou quando não
/// há slots livres.
/// # Safety
///
/// `parameter` deve permanecer válido enquanto o callback puder usá-lo; se o callback desreferenciar esse valor, ele deve apontar para memória válida e sincronizada. O manager principal deve continuar válido e vinculado durante o uso da tarefa.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SysTask_Start(
    callback: Option<SysTaskFunc>,
    parameter: *mut c_void,
    priority: u32,
) -> *mut SysTaskWire {
    if !TASK_MANAGERS_BOUND.load(Ordering::Acquire) {
        return ptr::null_mut();
    }
    let manager = MAIN_TASK_MANAGER.load(Ordering::Acquire);
    if manager.is_null() {
        return ptr::null_mut();
    }
    unsafe { SysTaskManager_AddTask(manager, callback, parameter, priority) }
}

/// Adiciona uma tarefa ao manager executado no handler VBlank.
/// # Safety
///
/// `parameter` deve permanecer válido enquanto o callback VBlank puder usá-lo. O callback deve respeitar as restrições do contexto de interrupção e não pode desenrolar pânico através da ABI C.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SysTask_ExecuteOnVBlank(
    callback: Option<SysTaskFunc>,
    parameter: *mut c_void,
    priority: u32,
) -> *mut SysTaskWire {
    if !TASK_MANAGERS_BOUND.load(Ordering::Acquire) {
        return ptr::null_mut();
    }
    let manager = VBLANK_TASK_MANAGER.load(Ordering::Acquire);
    if manager.is_null() {
        return ptr::null_mut();
    }
    unsafe { SysTaskManager_AddTask(manager, callback, parameter, priority) }
}

/// Adiciona uma tarefa à fila de impressão de Platinum.
/// # Safety
///
/// `parameter` deve permanecer válido enquanto o callback de impressão puder usá-lo; o manager print deve continuar válido e vinculado até a remoção da tarefa.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SysTask_CreateOnPrintQueue(
    callback: Option<SysTaskFunc>,
    parameter: *mut c_void,
    priority: u32,
) -> *mut SysTaskWire {
    if !TASK_MANAGERS_BOUND.load(Ordering::Acquire) {
        return ptr::null_mut();
    }
    let manager = PRINT_TASK_MANAGER.load(Ordering::Acquire);
    if manager.is_null() {
        return ptr::null_mut();
    }
    unsafe { SysTaskManager_AddTask(manager, callback, parameter, priority) }
}

/// Adiciona uma tarefa executada depois que NitroMain retorna de VBlank.
/// # Safety
///
/// `parameter` deve permanecer válido enquanto o callback post-VBlank puder usá-lo; o manager post-VBlank deve continuar válido e vinculado até a remoção da tarefa.
#[allow(non_snake_case, unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SysTask_ExecuteAfterVBlank(
    callback: Option<SysTaskFunc>,
    parameter: *mut c_void,
    priority: u32,
) -> *mut SysTaskWire {
    if !TASK_MANAGERS_BOUND.load(Ordering::Acquire) {
        return ptr::null_mut();
    }
    let manager = POST_VBLANK_TASK_MANAGER.load(Ordering::Acquire);
    if manager.is_null() {
        return ptr::null_mut();
    }
    unsafe { SysTaskManager_AddTask(manager, callback, parameter, priority) }
}

unsafe fn initialize_task(
    manager: *mut SysTaskManagerWire,
    task: *mut SysTaskWire,
    sentinel: *mut SysTaskWire,
) {
    unsafe {
        ptr::addr_of_mut!((*task).manager).write(manager);
        ptr::addr_of_mut!((*task).prev_task).write(sentinel);
        ptr::addr_of_mut!((*task).next_task).write(sentinel);
        ptr::addr_of_mut!((*task).priority).write(0);
        ptr::addr_of_mut!((*task).param).write(ptr::null_mut());
        ptr::addr_of_mut!((*task).callback).write(None);
        ptr::addr_of_mut!((*task).state).write(SYS_TASK_STATE_ACTIVE);
    }
}

#[cfg(test)]
mod system_prefix_abi_tests {
    use super::PlatinumSystemTaskManagerPrefixWire;
    use std::mem::{align_of, offset_of, size_of};

    #[allow(unsafe_code)]
    mod c_probe {
        unsafe extern "C" {
            fn arkeon_system_prefix_probe_size() -> usize;
            fn arkeon_system_prefix_probe_alignment() -> usize;
            fn arkeon_system_prefix_probe_offset_vblank_callback() -> usize;
            fn arkeon_system_prefix_probe_offset_vblank_callback_data() -> usize;
            fn arkeon_system_prefix_probe_offset_hblank_callback() -> usize;
            fn arkeon_system_prefix_probe_offset_hblank_callback_data() -> usize;
            fn arkeon_system_prefix_probe_offset_dummy_callback_10() -> usize;
            fn arkeon_system_prefix_probe_offset_dummy_callback_14() -> usize;
            fn arkeon_system_prefix_probe_offset_main_task_mgr() -> usize;
            fn arkeon_system_prefix_probe_offset_vblank_task_mgr() -> usize;
            fn arkeon_system_prefix_probe_offset_post_vblank_task_mgr() -> usize;
            fn arkeon_system_prefix_probe_offset_print_task_mgr() -> usize;
        }

        pub fn layout() -> [usize; 12] {
            // SAFETY: all probe functions take no arguments and return C size_t.
            unsafe {
                [
                    arkeon_system_prefix_probe_size(),
                    arkeon_system_prefix_probe_alignment(),
                    arkeon_system_prefix_probe_offset_vblank_callback(),
                    arkeon_system_prefix_probe_offset_vblank_callback_data(),
                    arkeon_system_prefix_probe_offset_hblank_callback(),
                    arkeon_system_prefix_probe_offset_hblank_callback_data(),
                    arkeon_system_prefix_probe_offset_dummy_callback_10(),
                    arkeon_system_prefix_probe_offset_dummy_callback_14(),
                    arkeon_system_prefix_probe_offset_main_task_mgr(),
                    arkeon_system_prefix_probe_offset_vblank_task_mgr(),
                    arkeon_system_prefix_probe_offset_post_vblank_task_mgr(),
                    arkeon_system_prefix_probe_offset_print_task_mgr(),
                ]
            }
        }
    }

    #[test]
    fn platinum_system_task_manager_prefix_matches_c_host_abi() {
        let rust_layout = [
            size_of::<PlatinumSystemTaskManagerPrefixWire>(),
            align_of::<PlatinumSystemTaskManagerPrefixWire>(),
            offset_of!(PlatinumSystemTaskManagerPrefixWire, vblank_callback),
            offset_of!(PlatinumSystemTaskManagerPrefixWire, vblank_callback_data),
            offset_of!(PlatinumSystemTaskManagerPrefixWire, hblank_callback),
            offset_of!(PlatinumSystemTaskManagerPrefixWire, hblank_callback_data),
            offset_of!(PlatinumSystemTaskManagerPrefixWire, dummy_callback_10),
            offset_of!(PlatinumSystemTaskManagerPrefixWire, dummy_callback_14),
            offset_of!(PlatinumSystemTaskManagerPrefixWire, main_task_mgr),
            offset_of!(PlatinumSystemTaskManagerPrefixWire, vblank_task_mgr),
            offset_of!(PlatinumSystemTaskManagerPrefixWire, post_vblank_task_mgr),
            offset_of!(PlatinumSystemTaskManagerPrefixWire, print_task_mgr),
        ];

        assert_eq!(rust_layout, c_probe::layout());
    }
}
