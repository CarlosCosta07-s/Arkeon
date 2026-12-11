//! Escopo thread-local do ponteiro SaveData usado pelas rotinas originais de Platinum.
//!
//! \`SaveData_SetFullSaveRequired\` lê o ponteiro \`sSaveDataPtr\` da unidade upstream.
//! No host, esse ponteiro é TLS e pode ser vinculado a uma sessão Rust durante uma
//! chamada C síncrona. A guarda restaura automaticamente o vínculo anterior.

use core::ffi::c_void;
use core::marker::PhantomData;
use core::ptr::NonNull;
use std::rc::Rc;

unsafe extern "C" {
    fn Arkeon_SaveData_BindThread(save_data: *mut c_void) -> *mut c_void;
    fn Arkeon_SaveData_RestoreThread(previous: *mut c_void);
    fn Arkeon_SaveData_ResetThread();
    fn Arkeon_SaveData_IsThreadBound() -> i32;
}

/// Guarda que vincula o SaveData upstream à thread chamadora.
///
/// A guarda não implementa SaveData nem possui sua memória; apenas controla o
/// ponteiro que as funções C originais consultam durante o escopo.
pub struct SaveDataThreadBinding {
    previous: *mut c_void,
    _thread_affinity: PhantomData<Rc<()>>,
}

impl SaveDataThreadBinding {
    /// Vincula um objeto \`SaveData\` original à thread atual.
    ///
    /// # Safety
    ///
    /// \`save_data\` precisa apontar para um \`SaveData\` completamente inicializado,
    /// alinhado e compatível com o layout host usado ao compilar a revisão fixada
    /// de Platinum. O objeto deve permanecer vivo até a guarda ser descartada.
    /// Bindings aninhados devem ser descartados em ordem LIFO; todo contexto
    /// anterior retornado pelo binding também precisa continuar vivo até ser
    /// restaurado. A guarda não pode ser transferida para outra thread.
    #[must_use]
    pub unsafe fn bind(save_data: NonNull<c_void>) -> Self {
        // SAFETY: as pré-condições de validade, alinhamento e lifetime são
        // garantidas pelo chamador deste método unsafe.
        let previous = unsafe { Arkeon_SaveData_BindThread(save_data.as_ptr()) };
        Self {
            previous,
            _thread_affinity: PhantomData,
        }
    }
}

impl Drop for SaveDataThreadBinding {
    fn drop(&mut self) {
        // SAFETY: Rc no marcador torna a guarda !Send/!Sync; o chamador não pode
        // mover o descarte para outra thread, e o contrato de bind mantém vivo
        // o contexto anterior até este escopo ser encerrado.
        unsafe { Arkeon_SaveData_RestoreThread(self.previous) };
    }
}

/// Informa se a thread atual possui um contexto SaveData vinculado.
#[must_use]
pub fn is_current_thread_bound() -> bool {
    // SAFETY: o getter apenas lê o ponteiro TLS da thread chamadora.
    unsafe { Arkeon_SaveData_IsThreadBound() != 0 }
}

/// Limpa o contexto SaveData da thread chamadora durante o reset de máquina.
///
/// # Safety
///
/// Todas as guards \`SaveDataThreadBinding\` desta thread precisam ter sido
/// descartadas e nenhuma chamada C pode estar usando o contexto. Todas as
/// demais threads que possam possuir bindings devem estar paradas antes do
/// reset; esta função só limpa a thread chamadora.
pub unsafe fn reset_current_thread() {
    // SAFETY: o contrato do reset garante que não existe sessão ativa nesta thread.
    unsafe { Arkeon_SaveData_ResetThread() };
}
