//! Binding por thread do callback original de PCBoxes_Init usado pelo dispatcher SaveTable.
//!
//! O corpo C original de Platinum depende dos serviços de heap/NitroFS e do
//! SaveData vinculado à thread chamadora. O crate de jogo não liga diretamente
//! esse objeto do engine: o engine instala a função original como callback
//! somente enquanto os serviços da sessão estão ativos.

use core::ffi::c_void;
use core::marker::PhantomData;
use std::rc::Rc;

type PcBoxesInitCallback = unsafe extern "C" fn(*mut c_void);

unsafe extern "C" {
    fn Arkeon_SaveTable_BindPCBoxesInitializer(
        callback: Option<PcBoxesInitCallback>,
    ) -> Option<PcBoxesInitCallback>;
    fn Arkeon_SaveTable_RestorePCBoxesInitializer(previous: Option<PcBoxesInitCallback>);
}

/// Guarda o callback de PCBoxes_Init original na thread atual.
///
/// O vínculo é separado por thread para que duas sessões não compartilhem
/// acidentalmente o callback de inicialização. A guarda restaura o vínculo
/// anterior ao sair do escopo, inclusive em bindings aninhados.
pub struct PcBoxesInitThreadBinding {
    previous: Option<PcBoxesInitCallback>,
    _thread_affinity: PhantomData<Rc<()>>,
}

impl PcBoxesInitThreadBinding {
    /// Instala o wrapper C original de Platinum no dispatcher da thread atual.
    ///
    /// # Safety
    ///
    /// `callback` deve apontar para o wrapper da revisão Platinum fixada e
    /// permanecer carregado enquanto a guarda existir. Antes de invocar o
    /// dispatcher, o chamador precisa garantir que a thread tenha NitroFS,
    /// heap Platinum e SaveData vinculados válidos. O callback não pode
    /// deixar uma exceção/panic atravessar a ABI C.
    #[must_use]
    pub unsafe fn bind(callback: unsafe extern "C" fn(*mut c_void)) -> Self {
        // SAFETY: a validade/lifetime do callback e os serviços da sessão são
        // pré-condições documentadas e assumidas pelo chamador.
        let previous = unsafe { Arkeon_SaveTable_BindPCBoxesInitializer(Some(callback)) };
        Self {
            previous,
            _thread_affinity: PhantomData,
        }
    }
}

impl Drop for PcBoxesInitThreadBinding {
    fn drop(&mut self) {
        // SAFETY: PhantomData<Rc<()>> impede mover a guarda para outra thread;
        // o vínculo anterior é devolvido em ordem LIFO.
        unsafe { Arkeon_SaveTable_RestorePCBoxesInitializer(self.previous) };
    }
}

/// Limpa o callback da thread chamadora durante reset de máquina.
///
/// # Safety
///
/// Todas as guards PcBoxesInitThreadBinding desta thread devem ter sido
/// descartadas e nenhuma rotina Platinum pode estar usando o callback.
#[allow(unsafe_code)]
pub unsafe fn reset_current_thread() {
    // SAFETY: o chamador garante que nenhuma chamada C ou guard ainda use o callback.
    unsafe { Arkeon_SaveTable_RestorePCBoxesInitializer(None) };
}
