//! ABI NitroFS para o bootstrap original de Pokémon Platinum.
//!
//! O serviço é vinculado explicitamente a um NitroFsRuntime construído a partir
//! do cartucho aberto. Chamadas C sem runtime vinculado falham de forma
//! observável; nenhum tamanho/tabela fictício é retornado como sucesso.

use core::cell::{Cell, RefCell};
use core::marker::PhantomData;
use std::io::{Read, Seek};
use std::rc::Rc;

use crate::nitro_fs_runtime::NitroFsRuntime;

type InitFn = unsafe fn(*mut (), u32) -> bool;
type TableSizeFn = unsafe fn(*mut ()) -> Option<u32>;
type LoadTableFn = unsafe fn(*mut (), *mut u8, u32) -> bool;

#[derive(Clone, Copy)]
struct ActiveNitroFsBinding {
    context: *mut (),
    init: InitFn,
    table_size: TableSizeFn,
    load_table: LoadTableFn,
}

thread_local! {
    static ACTIVE_BINDINGS: RefCell<Vec<(u64, ActiveNitroFsBinding)>> =
        const { RefCell::new(Vec::new()) };
    static NEXT_BINDING_ID: Cell<u64> = const { Cell::new(1) };
}

static API_FAILURES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Guarda o runtime NitroFS ligado aos símbolos C do NitroSDK.
///
/// O borrow exclusivo e o marcador !Send/!Sync impedem que o ponteiro para o
/// runtime sobreviva ao escopo de vinculação ou seja usado por outra thread.
#[must_use = "mantenha o binding vivo durante as chamadas C FS_*"]
pub struct NitroFsApiBindingGuard<'binding> {
    id: u64,
    _runtime: PhantomData<&'binding mut ()>,
    _not_send_or_sync: PhantomData<Rc<()>>,
}

unsafe fn runtime_init<R: Read + Seek + Send + 'static>(
    context: *mut (),
    default_dma_no: u32,
) -> bool {
    if context.is_null() {
        return false;
    }
    // SAFETY: bind_nitro_fs_api mantém o runtime vivo e exclusivamente emprestado
    // durante o guarda. O lifetime interno é apagado apenas para estas chamadas
    // síncronas; nenhuma referência interna é retornada ou armazenada.
    let runtime = unsafe { &mut *context.cast::<NitroFsRuntime<'static, R>>() };
    runtime.init(default_dma_no).is_ok()
}

unsafe fn runtime_table_size<R: Read + Seek + Send + 'static>(context: *mut ()) -> Option<u32> {
    if context.is_null() {
        return None;
    }
    // SAFETY: o guarda retém o runtime e a chamada retorna somente u32.
    let runtime = unsafe { &mut *context.cast::<NitroFsRuntime<'static, R>>() };
    runtime.get_table_size().ok()
}

unsafe fn runtime_load_table<R: Read + Seek + Send + 'static>(
    context: *mut (),
    destination: *mut u8,
    size: u32,
) -> bool {
    if context.is_null() || destination.is_null() || size == 0 {
        return false;
    }
    let Ok(length) = usize::try_from(size) else {
        return false;
    };
    if length > 16 * 1024 * 1024 {
        return false;
    }

    // SAFETY: o chamador Nitro aloca size bytes no Main Arena e os mantém
    // válidos durante FS_LoadTable. O runtime escreve somente dentro desse
    // intervalo, e a chamada termina antes de o ponteiro ser descartado.
    let buffer = unsafe { core::slice::from_raw_parts_mut(destination, length) };
    // SAFETY: o guarda retém o runtime; load_tables_into não retorna referências.
    let runtime = unsafe { &mut *context.cast::<NitroFsRuntime<'static, R>>() };
    runtime.load_tables_into(buffer).is_ok()
}

/// Vincula um runtime NitroFS derivado do cartucho aos símbolos C FS_*.
pub fn bind_nitro_fs_api<'binding, 'runtime, R>(
    runtime: &'binding mut NitroFsRuntime<'runtime, R>,
) -> NitroFsApiBindingGuard<'binding>
where
    R: Read + Seek + Send + 'static,
{
    let id = NEXT_BINDING_ID.with(|next| {
        let current = next.get();
        next.set(current.checked_add(1).unwrap_or(1));
        current
    });

    let binding = ActiveNitroFsBinding {
        context: core::ptr::from_mut(runtime).cast::<()>(),
        init: runtime_init::<R>,
        table_size: runtime_table_size::<R>,
        load_table: runtime_load_table::<R>,
    };
    ACTIVE_BINDINGS.with(|bindings| bindings.borrow_mut().push((id, binding)));

    NitroFsApiBindingGuard {
        id,
        _runtime: PhantomData,
        _not_send_or_sync: PhantomData,
    }
}

impl Drop for NitroFsApiBindingGuard<'_> {
    fn drop(&mut self) {
        ACTIVE_BINDINGS.with(|bindings| {
            let mut bindings = bindings.borrow_mut();
            if let Some(index) = bindings.iter().rposition(|(id, _)| *id == self.id) {
                bindings.remove(index);
            }
        });
    }
}

fn active_binding() -> Option<ActiveNitroFsBinding> {
    ACTIVE_BINDINGS.with(|bindings| bindings.borrow().last().map(|(_, binding)| *binding))
}

/// Informa se um NitroFsRuntime derivado do cartucho está vinculado nesta thread.
///
/// Este teste é usado por CARD_Init, que ocorre antes de FS_Init no boot original.
#[must_use]
pub fn nitro_fs_api_is_bound() -> bool {
    active_binding().is_some()
}

/// Número de chamadas FS_* que ocorreram sem runtime ou falharam.
#[must_use]
pub fn nitro_fs_api_failure_count() -> u64 {
    API_FAILURES.load(std::sync::atomic::Ordering::Acquire)
}

fn record_failure() {
    API_FAILURES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// NitroSDK FS_Init(default_dma_no): inicializa o runtime do cartucho.
#[allow(non_snake_case)]
#[unsafe(export_name = "FS_Init")]
pub extern "C" fn fs_init(default_dma_no: u32) {
    let Some(binding) = active_binding() else {
        record_failure();
        return;
    };
    // SAFETY: a função e o contexto foram registrados pelo binding ativo.
    if !unsafe { (binding.init)(binding.context, default_dma_no) } {
        record_failure();
    }
}

/// NitroSDK FS_IsAvailable: consulta se FS_Init concluiu nesta sessão.
#[allow(non_snake_case)]
#[unsafe(export_name = "FS_IsAvailable")]
pub extern "C" fn fs_is_available() -> i32 {
    let Some(binding) = active_binding() else {
        record_failure();
        return 0;
    };
    // SAFETY: a função e o contexto foram registrados pelo binding ativo.
    i32::from(unsafe { (binding.table_size)(binding.context) }.is_some())
}

/// NitroSDK FS_GetTableSize: tamanho exato de FAT/FNT com alinhamento Nitro.
#[allow(non_snake_case)]
#[unsafe(export_name = "FS_GetTableSize")]
pub extern "C" fn fs_get_table_size() -> u32 {
    let Some(binding) = active_binding() else {
        record_failure();
        return 0;
    };
    // SAFETY: a função e o contexto foram registrados pelo binding ativo.
    match unsafe { (binding.table_size)(binding.context) } {
        Some(size) => size,
        None => {
            record_failure();
            0
        }
    }
}

/// NitroSDK FS_LoadTable: copia FAT/FNT reais para a memória fornecida pelo jogo.
#[allow(non_snake_case)]
#[unsafe(export_name = "FS_LoadTable")]
pub unsafe extern "C" fn fs_load_table(destination: *mut u8, size: u32) -> i32 {
    let Some(binding) = active_binding() else {
        record_failure();
        return 0;
    };
    // SAFETY: validade e tamanho são verificados pelo adaptador do runtime;
    // o ponteiro deve ser a reserva ativa de Main Arena do chamador.
    if unsafe { (binding.load_table)(binding.context, destination, size) } {
        1
    } else {
        record_failure();
        0
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use crate::nitro_fs_runtime::NitroFsRuntime;

    use super::{
        bind_nitro_fs_api, fs_get_table_size, fs_init, fs_is_available, fs_load_table,
        nitro_fs_api_failure_count,
    };

    fn synthetic_rom() -> Vec<u8> {
        const FNT_OFFSET: usize = 0x180;
        const FAT_OFFSET: usize = 0x194;
        const FILE_OFFSET: usize = 0x200;
        const FILE_END: usize = 0x204;

        let mut image = vec![0_u8; FILE_END];
        image[..10].copy_from_slice(b"POKEMON PL");
        image[0x0C..0x10].copy_from_slice(b"CPUE");
        image[0x10..0x12].copy_from_slice(b"01");
        image[0x40..0x44].copy_from_slice(&(FNT_OFFSET as u32).to_le_bytes());
        image[0x44..0x48].copy_from_slice(&13_u32.to_le_bytes());
        image[0x48..0x4C].copy_from_slice(&(FAT_OFFSET as u32).to_le_bytes());
        image[0x4C..0x50].copy_from_slice(&8_u32.to_le_bytes());
        image[0x80..0x84].copy_from_slice(&(FILE_END as u32).to_le_bytes());
        image[FNT_OFFSET..FNT_OFFSET + 4].copy_from_slice(&8_u32.to_le_bytes());
        image[FNT_OFFSET + 4..FNT_OFFSET + 6].copy_from_slice(&0_u16.to_le_bytes());
        image[FNT_OFFSET + 6..FNT_OFFSET + 8].copy_from_slice(&1_u16.to_le_bytes());
        image[FNT_OFFSET + 8..FNT_OFFSET + 13].copy_from_slice(&[3, b'a', b'.', b'b', 0]);
        image[FAT_OFFSET..FAT_OFFSET + 4].copy_from_slice(&(FILE_OFFSET as u32).to_le_bytes());
        image[FAT_OFFSET + 4..FAT_OFFSET + 8].copy_from_slice(&(FILE_END as u32).to_le_bytes());
        image[FILE_OFFSET..FILE_END].copy_from_slice(b"DATA");
        let crc = arkeon_cartridge::crc16_nintendo_ds(&image[..0x15E]);
        image[0x15E..0x160].copy_from_slice(&crc.to_le_bytes());
        image
    }

    #[test]
    fn c_fs_api_uses_real_runtime_tables_and_rejects_unbound_calls() {
        let failures_before = nitro_fs_api_failure_count();
        assert_eq!(fs_get_table_size(), 0);
        assert_eq!(fs_is_available(), 0);
        let mut reader = Cursor::new(synthetic_rom());
        let mut runtime = NitroFsRuntime::new(&mut reader).expect("runtime NitroFS válido");
        {
            let _binding = bind_nitro_fs_api(&mut runtime);
            assert_eq!(fs_is_available(), 0);
            fs_init(u32::MAX);
            assert_eq!(fs_is_available(), 1);
            let required = fs_get_table_size();
            assert!(required >= 21);
            let mut table_memory = vec![0_u8; required as usize];
            // SAFETY: table_memory is writable for exactly required bytes.
            assert_eq!(
                unsafe { fs_load_table(table_memory.as_mut_ptr(), required) },
                1
            );
            assert!(table_memory.contains(&b'a'));
            assert!(
                table_memory
                    .windows(4)
                    .any(|bytes| bytes == 0x200_u32.to_le_bytes())
            );
            // SAFETY: the buffer remains writable; the undersized request is rejected before writing.
            assert_eq!(
                unsafe { fs_load_table(table_memory.as_mut_ptr(), required - 1) },
                0
            );
        }
        assert!(nitro_fs_api_failure_count() >= failures_before + 3);
    }
}
