//! Demonstra e testa a fronteira ABI entre Rust e C do Arkeon.
//!
//! O módulo C compilado por este crate é uma fixture sintética original.
//! Ele não contém nem substitui código de Pokémon Platinum.

#[cfg(test)]
mod ds_address_abi_probe;
#[cfg(test)]
mod mi_init_abi_probe;
#[cfg(test)]
#[allow(unsafe_code)]
mod nitro_fs_abi_probe;
pub mod os_arena_abi_probe;
pub mod os_lock_abi_probe;
pub mod os_system_work_abi_probe;
pub mod os_tick_abi_probe;
pub mod platinum_heap_init_abi;
pub mod platinum_irq_stack_abi_probe;
pub mod pxi_abi_probe;
pub mod sys_task_abi_probe;
pub mod timer3_abi_probe;
#[cfg(test)]
mod vram_exclusive_abi_probe;

use std::error::Error;
use std::fmt::{self, Display, Formatter};

#[cfg(test)]
pub(crate) static HOST_IRQ_ABI_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Estrutura de inteiros fixos compartilhada entre Rust e a fixture C.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct AbiProbeState {
    /// Valor acumulado de 32 bits.
    pub accumulator: u32,
    /// Quantidade sintética de entradas.
    pub entry_count: u16,
    /// Campo de flags reservado para o teste de layout.
    pub flags: u16,
}

impl AbiProbeState {
    /// Cria um estado de teste com os valores informados.
    #[must_use]
    pub const fn new(accumulator: u32, entry_count: u16, flags: u16) -> Self {
        Self {
            accumulator,
            entry_count,
            flags,
        }
    }

    /// Solicita à fixture C que some um valor sem permitir overflow.
    ///
    /// O wrapper Rust mantém a chamada insegura encapsulada no módulo privado
    /// `ffi` e expõe um método seguro para os chamadores.
    pub fn try_add(&mut self, amount: u32) -> Result<(), AbiProbeError> {
        match ffi::add(self, amount) {
            0 => Ok(()),
            1 => Err(AbiProbeError::Overflow),
            -1 => Err(AbiProbeError::InvalidArgument),
            status => Err(AbiProbeError::UnexpectedStatus(status)),
        }
    }
}

/// Erro retornado pela fixture C de validação ABI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbiProbeError {
    /// A soma ultrapassaria o limite de `u32`.
    Overflow,
    /// A fixture C recebeu um argumento inválido.
    InvalidArgument,
    /// A fixture C retornou um código fora do contrato conhecido.
    UnexpectedStatus(i32),
}

impl Display for AbiProbeError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Overflow => formatter.write_str("a operação C causaria overflow"),
            Self::InvalidArgument => formatter.write_str("a fixture C recebeu argumento inválido"),
            Self::UnexpectedStatus(status) => {
                write!(formatter, "status C não reconhecido: {status}")
            }
        }
    }
}

impl Error for AbiProbeError {}

/// Layout da estrutura conforme medido pelo compilador C.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbiProbeLayout {
    /// Tamanho total da estrutura em bytes.
    pub size: usize,
    /// Alinhamento da estrutura em bytes.
    pub alignment: usize,
    /// Offset do campo `accumulator`.
    pub accumulator_offset: usize,
    /// Offset do campo `entry_count`.
    pub entry_count_offset: usize,
    /// Offset do campo `flags`.
    pub flags_offset: usize,
}

/// Consulta o tamanho, alinhamento e offsets medidos do lado C.
#[must_use]
pub fn c_layout() -> AbiProbeLayout {
    ffi::layout()
}

#[allow(unsafe_code)]
pub(crate) mod ffi {
    use super::{AbiProbeLayout, AbiProbeState};

    unsafe extern "C" {
        fn arkeon_abi_probe_add(state: *mut AbiProbeState, amount: u32) -> i32;
        fn arkeon_abi_probe_state_size() -> usize;
        fn arkeon_abi_probe_state_alignment() -> usize;
        fn arkeon_abi_probe_accumulator_offset() -> usize;
        fn arkeon_abi_probe_entry_count_offset() -> usize;
        fn arkeon_abi_probe_flags_offset() -> usize;
        fn arkeon_os_lock_word_size() -> usize;
        fn arkeon_os_lock_word_alignment() -> usize;
        fn arkeon_os_lock_flag_offset() -> usize;
        fn arkeon_os_lock_owner_id_offset() -> usize;
        fn arkeon_os_lock_extension_offset() -> usize;
        fn arkeon_os_system_work_size() -> usize;
        fn arkeon_os_system_work_alignment() -> usize;
        fn arkeon_os_system_work_pxi_signal_offset() -> usize;
        fn arkeon_os_system_work_pxi_checker_offset() -> usize;
        fn arkeon_os_system_work_lock_id_main_offset() -> usize;
        fn arkeon_os_system_work_lock_id_sub_offset() -> usize;
        fn arkeon_os_system_work_lock_vram_c_offset() -> usize;
        fn arkeon_os_system_work_lock_card_offset() -> usize;
        fn arkeon_os_system_work_lock_cartridge_offset() -> usize;
        fn arkeon_os_system_work_lock_init_offset() -> usize;
        fn arkeon_os_system_work_command_area_offset() -> usize;
        #[cfg(test)]
        fn arkeon_pxi_abi_probe_init();
        #[cfg(test)]
        fn arkeon_pxi_abi_probe_init_fifo();
        #[cfg(test)]
        fn arkeon_pxi_abi_probe_set_callback(
            tag: core::ffi::c_int,
            callback: Option<extern "C" fn(core::ffi::c_int, u32, core::ffi::c_int)>,
        );
        #[cfg(test)]
        fn arkeon_pxi_abi_probe_is_callback_ready(
            tag: core::ffi::c_int,
            processor: core::ffi::c_int,
        ) -> core::ffi::c_int;
        #[cfg(test)]
        fn arkeon_pxi_abi_probe_send_word(
            tag: core::ffi::c_int,
            data: u32,
            error: core::ffi::c_int,
        ) -> core::ffi::c_int;
    }

    pub(super) fn add(state: &mut AbiProbeState, amount: u32) -> i32 {
        // SAFETY: AbiProbeState usa repr(C), tem os mesmos campos inteiros
        // fixos do tipo C, e &mut garante ponteiro não nulo, alinhado e exclusivo
        // durante a chamada. A função C não armazena o ponteiro.
        unsafe { arkeon_abi_probe_add(std::ptr::from_mut(state), amount) }
    }

    pub(super) fn layout() -> AbiProbeLayout {
        // SAFETY: as cinco funções C consultam somente metadados estáticos
        // de sizeof, _Alignof e offsetof; não recebem nem desreferenciam ponteiros.
        unsafe {
            AbiProbeLayout {
                size: arkeon_abi_probe_state_size(),
                alignment: arkeon_abi_probe_state_alignment(),
                accumulator_offset: arkeon_abi_probe_accumulator_offset(),
                entry_count_offset: arkeon_abi_probe_entry_count_offset(),
                flags_offset: arkeon_abi_probe_flags_offset(),
            }
        }
    }

    pub(crate) fn os_lock_layout() -> [usize; 5] {
        // SAFETY: as funções C consultam somente sizeof, _Alignof e offsetof;
        // não recebem ponteiros nem acessam memória de sessão.
        unsafe {
            [
                arkeon_os_lock_word_size(),
                arkeon_os_lock_word_alignment(),
                arkeon_os_lock_flag_offset(),
                arkeon_os_lock_owner_id_offset(),
                arkeon_os_lock_extension_offset(),
            ]
        }
    }

    #[cfg(test)]
    pub(crate) fn pxi_abi_probe_init() {
        // SAFETY: a fixture C chama PXI_Init sem argumentos, conforme a ABI Nitro.
        unsafe { arkeon_pxi_abi_probe_init() }
    }

    #[cfg(test)]
    pub(crate) fn pxi_abi_probe_init_fifo() {
        // SAFETY: a fixture C chama PXI_InitFifo sem argumentos, conforme a ABI Nitro.
        unsafe { arkeon_pxi_abi_probe_init_fifo() }
    }

    #[cfg(test)]
    pub(crate) fn pxi_abi_probe_set_callback(
        tag: core::ffi::c_int,
        callback: Option<extern "C" fn(core::ffi::c_int, u32, core::ffi::c_int)>,
    ) {
        // SAFETY: a assinatura do callback é a PXIFifoCallback Nitro e o ponteiro
        // permanece válido pelo escopo do teste que o registra.
        unsafe { arkeon_pxi_abi_probe_set_callback(tag, callback) }
    }

    #[cfg(test)]
    pub(crate) fn pxi_abi_probe_is_callback_ready(
        tag: core::ffi::c_int,
        processor: core::ffi::c_int,
    ) -> core::ffi::c_int {
        // SAFETY: a fixture recebe somente inteiros C e devolve BOOL como int.
        unsafe { arkeon_pxi_abi_probe_is_callback_ready(tag, processor) }
    }

    #[cfg(test)]
    pub(crate) fn pxi_abi_probe_send_word(
        tag: core::ffi::c_int,
        data: u32,
        error: core::ffi::c_int,
    ) -> core::ffi::c_int {
        // SAFETY: a fixture encaminha os escalares à ABI Nitro e retorna o status.
        unsafe { arkeon_pxi_abi_probe_send_word(tag, data, error) }
    }

    pub(crate) fn os_system_work_layout() -> [usize; 11] {
        // SAFETY: as funções C consultam somente sizeof, _Alignof e offsetof;
        // não recebem ponteiros nem acessam memória de sessão.
        unsafe {
            [
                arkeon_os_system_work_size(),
                arkeon_os_system_work_alignment(),
                arkeon_os_system_work_pxi_signal_offset(),
                arkeon_os_system_work_pxi_checker_offset(),
                arkeon_os_system_work_lock_id_main_offset(),
                arkeon_os_system_work_lock_id_sub_offset(),
                arkeon_os_system_work_lock_vram_c_offset(),
                arkeon_os_system_work_lock_card_offset(),
                arkeon_os_system_work_lock_cartridge_offset(),
                arkeon_os_system_work_lock_init_offset(),
                arkeon_os_system_work_command_area_offset(),
            ]
        }
    }
}

#[cfg(test)]
mod tests {
    use std::mem::{align_of, offset_of, size_of};

    use super::{AbiProbeError, AbiProbeState, c_layout};

    #[test]
    fn rust_and_c_agree_on_structure_layout() {
        let c = c_layout();

        assert_eq!(c.size, size_of::<AbiProbeState>());
        assert_eq!(c.alignment, align_of::<AbiProbeState>());
        assert_eq!(c.accumulator_offset, offset_of!(AbiProbeState, accumulator));
        assert_eq!(c.entry_count_offset, offset_of!(AbiProbeState, entry_count));
        assert_eq!(c.flags_offset, offset_of!(AbiProbeState, flags));
    }

    #[test]
    fn calls_c_and_updates_only_the_accumulator() {
        let mut state = AbiProbeState::new(40, 7, 0xA55A);

        state.try_add(2).expect("adição C válida");

        assert_eq!(state.accumulator, 42);
        assert_eq!(state.entry_count, 7);
        assert_eq!(state.flags, 0xA55A);
    }

    #[test]
    fn c_reports_overflow_without_mutating_the_state() {
        let mut state = AbiProbeState::new(u32::MAX - 1, 3, 0x55AA);
        let original = state;

        assert_eq!(state.try_add(2), Err(AbiProbeError::Overflow));
        assert_eq!(state, original);
    }

    #[test]
    fn c_accepts_a_zero_delta() {
        let mut state = AbiProbeState::new(123, 1, 0);

        state.try_add(0).expect("delta zero válido");

        assert_eq!(state.accumulator, 123);
    }
}
#[cfg(test)]
mod os_exception_abi_probe;
#[cfg(test)]
mod os_thread_abi_probe;
#[cfg(test)]
mod v_alarm_abi_probe;
