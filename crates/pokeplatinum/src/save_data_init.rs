//! Dono do objeto `SaveData` retornado pelo inicializador original de Platinum.
//!
//! Esta implementação cobre, deliberadamente, somente um backup que o
//! `SaveData_LoadCheck` original classifica como vazio. Uma pré-verificação
//! executa primeiro o mesmo `LoadCheck` em uma alocação temporária; saves
//! Ok/Corrupt/Error são recusados antes que o inicializador parcial possa
//! alcançar os caminhos de recuperação ainda não integrados.

use core::cell::Cell;
use core::ffi::c_void;
use core::marker::PhantomData;
use core::ptr::NonNull;
use std::fmt::{self, Display, Formatter};

use crate::savedata_session::SaveDataThreadBinding;

/// Quantidade de páginas de `gSaveTable` na revisão Platinum fixada.
pub const SAVE_DATA_INIT_PAGE_COUNT: u32 = 38;

unsafe extern "C" {
    fn Arkeon_SaveData_Init_EmptySaveProbe(
        result_storage: *mut *mut c_void,
        load_result: *mut i32,
    ) -> i32;
    fn Arkeon_SaveData_Init_EmptySaveProbe_Free(storage: *mut c_void);
    fn Arkeon_SaveData_Init_EmptySaveProbe_IsBackupExists(storage: *const c_void) -> i32;
    fn Arkeon_SaveData_Init_EmptySaveProbe_IsDataExists(storage: *const c_void) -> i32;
    fn Arkeon_SaveData_Init_EmptySaveProbe_LoadResultEmpty() -> i32;
    fn Arkeon_SaveData_ClearProbe_GetPage(storage: *mut c_void, data_id: u32) -> *mut c_void;
    fn Arkeon_SaveData_ClearProbe_GetPageSize(storage: *const c_void, data_id: u32) -> u32;
    fn Arkeon_SaveData_ClearProbe_IsNewGameData(storage: *const c_void) -> i32;
    fn Arkeon_SaveData_ClearProbe_IsFullSaveRequired(storage: *const c_void) -> i32;
}

/// Resultado recusado ou falha ao executar a inicialização original de save vazio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveDataInitError {
    /// O save existente não foi classificado como vazio pelo código original.
    UnsupportedLoadResult(i32),
    /// O inicializador não conseguiu produzir um objeto válido.
    InitializationFailed,
}

impl Display for SaveDataInitError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedLoadResult(result) => write!(
                formatter,
                "SaveData_Init recusado: LoadCheck retornou {result}, esperado LOAD_RESULT_EMPTY"
            ),
            Self::InitializationFailed => {
                formatter.write_str("SaveData_Init não produziu um objeto SaveData válido")
            }
        }
    }
}

impl std::error::Error for SaveDataInitError {}

/// Objeto SaveData nativo alocado no heap Platinum e inicializado pelo corpo C original.
///
/// O objeto não pode ser compartilhado simultaneamente. Pode ser transferido
/// exclusivamente entre threads quando nenhum binding TLS está ativo; o
/// GameRuntime serializa sua posse e operações por Mutex. O Drop chama Heap_Free,
/// portanto o runtime deve liberar esta sessão antes de resetar os heaps Platinum.
pub struct SaveDataInitEmptySession {
    storage: NonNull<c_void>,
    load_result: i32,
    _not_sync: PhantomData<Cell<()>>,
}

impl fmt::Debug for SaveDataInitEmptySession {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SaveDataInitEmptySession")
            .field("load_result", &self.load_result)
            .field("backup_exists", &self.backup_exists())
            .field("data_exists", &self.data_exists())
            .field("is_new_game_data", &self.is_new_game_data())
            .field("full_save_required", &self.full_save_required())
            .finish_non_exhaustive()
    }
}

// SaveData é um objeto exclusivo do runtime. Ele pode ser movido para a
// thread do jogo enquanto não há binding TLS ativo; compartilhamento simultâneo
// continua proibido pelo marcador Cell e os acessos no GameRuntime são
// serializados por Mutex. Toda chamada que publica sSaveDataPtr cria e descarta
// a guard na própria thread antes de liberar o mutex.
// SAFETY: a posse exclusiva acompanha o ponteiro e o heap host suporta liberar
// o bloco em qualquer thread; nenhum ponteiro cru é exposto fora de closures
// que mantêm um empréstimo mutável e um SaveDataThreadBinding local.
unsafe impl Send for SaveDataInitEmptySession {}

impl SaveDataInitEmptySession {
    /// Executa SaveData_Init original somente quando a pré-verificação original
    /// classifica o backup como vazio.
    ///
    /// # Safety
    ///
    /// O chamador precisa manter ativos o heap SAVE/APPLICATION de Platinum,
    /// OS lock pool/guest ARM9, CARD backup e os serviços exigidos pelas
    /// initFunc (RTC, RNG, NitroFS, identidade DWC local e callback PCBoxes).
    /// A sessão retornada deve ser descartada antes de resetar os heaps.
    pub unsafe fn initialize_empty() -> Result<Self, SaveDataInitError> {
        let mut storage = core::ptr::null_mut();
        let mut load_result = -1;
        // SAFETY: as pré-condições NitroSDK/Platinum são exigidas ao chamador.
        let initialized =
            unsafe { Arkeon_SaveData_Init_EmptySaveProbe(&mut storage, &mut load_result) };
        // SAFETY: consulta uma constante sem acessar estado da sessão.
        let expected = unsafe { Arkeon_SaveData_Init_EmptySaveProbe_LoadResultEmpty() };

        if initialized == 0 {
            if !storage.is_null() {
                // SAFETY: o wrapper transfere somente uma alocação SaveData válida.
                unsafe { Arkeon_SaveData_Init_EmptySaveProbe_Free(storage) };
            }
            return if load_result != expected && load_result >= 0 {
                Err(SaveDataInitError::UnsupportedLoadResult(load_result))
            } else {
                Err(SaveDataInitError::InitializationFailed)
            };
        }

        let storage = NonNull::new(storage).ok_or(SaveDataInitError::InitializationFailed)?;
        if load_result != expected {
            // SAFETY: o wrapper retornou a alocação e ela ainda pertence a esta chamada.
            unsafe { Arkeon_SaveData_Init_EmptySaveProbe_Free(storage.as_ptr()) };
            return Err(SaveDataInitError::UnsupportedLoadResult(load_result));
        }

        Ok(Self {
            storage,
            load_result,
            _not_sync: PhantomData,
        })
    }

    /// Resultado LOAD_RESULT_EMPTY observado pela rotina C original.
    #[must_use]
    pub const fn load_result(&self) -> i32 {
        self.load_result
    }

    /// Informa se o chip de backup físico foi detectado pelo original.
    #[must_use]
    pub fn backup_exists(&self) -> bool {
        // SAFETY: storage permanece vivo enquanto self existir.
        unsafe { Arkeon_SaveData_Init_EmptySaveProbe_IsBackupExists(self.storage.as_ptr()) != 0 }
    }

    /// Informa se o chip continha um save persistido.
    #[must_use]
    pub fn data_exists(&self) -> bool {
        // SAFETY: storage permanece vivo enquanto self existir.
        unsafe { Arkeon_SaveData_Init_EmptySaveProbe_IsDataExists(self.storage.as_ptr()) != 0 }
    }

    /// Informa a flag original que marca um novo jogo.
    #[must_use]
    pub fn is_new_game_data(&self) -> bool {
        // SAFETY: storage permanece vivo enquanto self existir.
        unsafe { Arkeon_SaveData_ClearProbe_IsNewGameData(self.storage.as_ptr()) != 0 }
    }

    /// Informa se Platinum exige a primeira gravação completa.
    #[must_use]
    pub fn full_save_required(&self) -> bool {
        // SAFETY: storage permanece vivo enquanto self existir.
        unsafe { Arkeon_SaveData_ClearProbe_IsFullSaveRequired(self.storage.as_ptr()) != 0 }
    }

    /// Tamanho da página original; IDs e offsets são validados no wrapper C.
    #[must_use]
    pub fn page_size(&self, data_id: u32) -> Option<usize> {
        if data_id >= SAVE_DATA_INIT_PAGE_COUNT {
            return None;
        }
        // SAFETY: storage permanece vivo enquanto self existir.
        let size = unsafe { Arkeon_SaveData_ClearProbe_GetPageSize(self.storage.as_ptr(), data_id) }
            as usize;
        (size > 0).then_some(size)
    }

    /// Acessa mutavelmente uma página do corpo SaveData com lifetime ligado ao dono.
    pub fn page_mut(&mut self, data_id: u32) -> Option<&mut [u8]> {
        if data_id >= SAVE_DATA_INIT_PAGE_COUNT {
            return None;
        }
        // SAFETY: o helper C confere location/size contra SaveDataBody.data;
        // a referência fica limitada ao empréstimo mutável de self.
        let page = unsafe {
            Arkeon_SaveData_ClearProbe_GetPage(self.storage.as_ptr(), data_id).cast::<u8>()
        };
        let size = self.page_size(data_id)?;
        let page = NonNull::new(page)?;
        // SAFETY: o helper confirmou que a faixa inteira cabe no corpo SaveData
        // pertencente a self e o empréstimo mutável exclui aliases Rust.
        Some(unsafe { core::slice::from_raw_parts_mut(page.as_ptr(), size) })
    }

    /// Vincula SaveData_Ptr/SaveData_SetFullSaveRequired à thread durante a closure.
    ///
    /// A guarda é sempre restaurada, inclusive em unwind, e o empréstimo mutável
    /// impede que o objeto seja descartado enquanto seu ponteiro TLS estiver ativo.
    pub fn with_binding<R>(&mut self, operation: impl FnOnce(&mut Self) -> R) -> R {
        // SAFETY: storage é um SaveData completamente inicializado e permanece
        // vivo durante a closure, pois self está emprestado mutavelmente.
        let _binding = unsafe { SaveDataThreadBinding::bind(self.storage) };
        operation(self)
    }
}

impl Drop for SaveDataInitEmptySession {
    fn drop(&mut self) {
        // SAFETY: o owner só é acessível exclusivamente, sob o mutex do runtime;
        // a guard de TLS não pode sobreviver ao empréstimo mutável de self. A
        // implementação do heap serializa Heap_Free com Heap_Alloc via mutex,
        // e o heap Platinum deve permanecer inicializado até este Drop.
        unsafe { Arkeon_SaveData_Init_EmptySaveProbe_Free(self.storage.as_ptr()) };
    }
}
