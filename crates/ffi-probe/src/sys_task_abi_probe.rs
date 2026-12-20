//! C/Rust ABI probe for the host-native SysTask structures and functions.
//!
//! The C fixture defines only the public structure shapes and synthetic
//! callbacks. All task-manager behavior is provided by the Rust exports.

use std::mem::{align_of, offset_of, size_of};

use arkeon_ds_services::sys_task_ffi::{SysTaskManagerWire, SysTaskWire};

/// C-measured layout for SysTask and SysTaskManager, in the documented field order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SysTaskAbiLayout {
    /// sizeof(SysTask).
    pub task_size: usize,
    /// _Alignof(SysTask).
    pub task_alignment: usize,
    /// sizeof(SysTaskManager).
    pub manager_size: usize,
    /// _Alignof(SysTaskManager).
    pub manager_alignment: usize,
    /// Offset of SysTask.manager.
    pub task_manager_offset: usize,
    /// Offset of SysTask.prevTask.
    pub task_prev_offset: usize,
    /// Offset of SysTask.nextTask.
    pub task_next_offset: usize,
    /// Offset of SysTask.priority.
    pub task_priority_offset: usize,
    /// Offset of SysTask.param.
    pub task_param_offset: usize,
    /// Offset of SysTask.callback.
    pub task_callback_offset: usize,
    /// Offset of SysTask.state.
    pub task_state_offset: usize,
    /// Offset of SysTaskManager.maxTasks.
    pub manager_max_tasks_offset: usize,
    /// Offset of SysTaskManager.stackPointer.
    pub manager_stack_pointer_offset: usize,
    /// Offset of SysTaskManager.sentinelTask.
    pub manager_sentinel_offset: usize,
    /// Offset of SysTaskManager.taskStack.
    pub manager_task_stack_offset: usize,
    /// Offset of SysTaskManager.tasks.
    pub manager_tasks_offset: usize,
    /// Offset of SysTaskManager.locked.
    pub manager_locked_offset: usize,
    /// Offset of SysTaskManager.currentTask.
    pub manager_current_task_offset: usize,
    /// Offset of SysTaskManager.nextTask.
    pub manager_next_task_offset: usize,
}

impl SysTaskAbiLayout {
    fn from_values(values: [usize; 19]) -> Self {
        Self {
            task_size: values[0],
            task_alignment: values[1],
            manager_size: values[2],
            manager_alignment: values[3],
            task_manager_offset: values[4],
            task_prev_offset: values[5],
            task_next_offset: values[6],
            task_priority_offset: values[7],
            task_param_offset: values[8],
            task_callback_offset: values[9],
            task_state_offset: values[10],
            manager_max_tasks_offset: values[11],
            manager_stack_pointer_offset: values[12],
            manager_sentinel_offset: values[13],
            manager_task_stack_offset: values[14],
            manager_tasks_offset: values[15],
            manager_locked_offset: values[16],
            manager_current_task_offset: values[17],
            manager_next_task_offset: values[18],
        }
    }
}

/// Retorna o layout medido pelo compilador C da mesma plataforma/alvo.
pub fn c_sys_task_abi_layout() -> Result<SysTaskAbiLayout, i32> {
    let mut values = [0_usize; 19];
    let status = ffi::layout(&mut values);
    if status == 0 {
        Ok(SysTaskAbiLayout::from_values(values))
    } else {
        Err(status)
    }
}

/// Executa as operações SysTaskManager pela fronteira C chamando os símbolos Rust.
pub fn run_sys_task_c_abi_probe() -> Result<(), i32> {
    let status = ffi::behavior();
    if status == 0 { Ok(()) } else { Err(status) }
}

/// Compara o resultado C com os offsets/alinhamentos calculados por Rust.
pub fn rust_sys_task_abi_layout() -> SysTaskAbiLayout {
    SysTaskAbiLayout {
        task_size: size_of::<SysTaskWire>(),
        task_alignment: align_of::<SysTaskWire>(),
        manager_size: size_of::<SysTaskManagerWire>(),
        manager_alignment: align_of::<SysTaskManagerWire>(),
        task_manager_offset: offset_of!(SysTaskWire, manager),
        task_prev_offset: offset_of!(SysTaskWire, prev_task),
        task_next_offset: offset_of!(SysTaskWire, next_task),
        task_priority_offset: offset_of!(SysTaskWire, priority),
        task_param_offset: offset_of!(SysTaskWire, param),
        task_callback_offset: offset_of!(SysTaskWire, callback),
        task_state_offset: offset_of!(SysTaskWire, state),
        manager_max_tasks_offset: offset_of!(SysTaskManagerWire, max_tasks),
        manager_stack_pointer_offset: offset_of!(SysTaskManagerWire, stack_pointer),
        manager_sentinel_offset: offset_of!(SysTaskManagerWire, sentinel_task),
        manager_task_stack_offset: offset_of!(SysTaskManagerWire, task_stack),
        manager_tasks_offset: offset_of!(SysTaskManagerWire, tasks),
        manager_locked_offset: offset_of!(SysTaskManagerWire, locked),
        manager_current_task_offset: offset_of!(SysTaskManagerWire, current_task),
        manager_next_task_offset: offset_of!(SysTaskManagerWire, next_task),
    }
}

#[allow(unsafe_code)]
mod ffi {
    unsafe extern "C" {
        fn arkeon_sys_task_abi_probe_layout(values: *mut usize, capacity: usize) -> i32;
        fn arkeon_sys_task_abi_probe_behavior() -> i32;
    }

    pub(super) fn layout(values: &mut [usize; 19]) -> i32 {
        // SAFETY: the C fixture writes exactly 19 size_t values when capacity
        // is 19 and does not retain the output pointer.
        unsafe {
            arkeon_sys_task_abi_probe_layout(std::ptr::from_mut(&mut values[0]), values.len())
        }
    }

    pub(super) fn behavior() -> i32 {
        // SAFETY: the C fixture allocates its own manager memory, calls the
        // exported SysTask C ABI with those valid pointers, then frees it.
        unsafe { arkeon_sys_task_abi_probe_behavior() }
    }
}

#[cfg(test)]
mod tests {
    use super::{c_sys_task_abi_layout, run_sys_task_c_abi_probe, rust_sys_task_abi_layout};

    #[test]
    fn c_and_rust_agree_on_sys_task_and_manager_layouts() {
        assert_eq!(
            c_sys_task_abi_layout().expect("layout C"),
            rust_sys_task_abi_layout()
        );
    }

    #[test]
    fn c_calls_the_rust_sys_task_manager_exports() {
        run_sys_task_c_abi_probe().expect("fixture C SysTaskManager");
    }
}
