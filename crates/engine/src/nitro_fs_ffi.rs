//! ABI NitroFS para o bootstrap original de Pokémon Platinum.
//!
//! O serviço é vinculado explicitamente a um NitroFsRuntime construído a partir
//! do cartucho aberto. Chamadas C sem runtime vinculado falham de forma
//! observável; nenhum tamanho/tabela fictício é retornado como sucesso.

use core::cell::{Cell, RefCell};
use core::marker::PhantomData;
use std::ffi::{CStr, c_char, c_void};
use std::io::{Read, Seek};
use std::rc::Rc;

use arkeon_pokeplatinum::FsFileWire;

use crate::nitro_fs_archive_registry::GuestArchiveToken;
use crate::nitro_fs_file_registry::FsFileAddress;
use crate::nitro_fs_file_runtime::NitroFsFileRuntime;
use crate::nitro_fs_runtime::NitroFsRuntime;

type InitFn = unsafe fn(*mut (), u32) -> bool;
type TableSizeFn = unsafe fn(*mut ()) -> Option<u32>;
type LoadTableFn = unsafe fn(*mut (), *mut u8, u32) -> bool;
type FileInitFn = unsafe fn(*mut (), *mut FsFileWire) -> bool;
type FileOpenFn = unsafe fn(*mut (), *mut FsFileWire, *const c_char) -> i32;
type FileCloseFn = unsafe fn(*mut (), *mut FsFileWire) -> bool;
type FileReadFn = unsafe fn(*mut (), *mut FsFileWire, *mut c_void, i32) -> i32;

// Tokens opacos wire para o archive ROM e para o buffer host de leitura.
// Nunca são convertidos em ponteiros nem desreferenciados.
const ROM_ARCHIVE_TOKEN: u32 = 0xFFFF_FFFC;
const HOST_BUFFER_TOKEN: u32 = 0xFFFF_FFF8;

#[derive(Clone, Copy)]
struct ActiveNitroFsBinding {
    context: *mut (),
    init: InitFn,
    table_size: TableSizeFn,
    load_table: LoadTableFn,
    file_init: FileInitFn,
    file_open: FileOpenFn,
    file_close: FileCloseFn,
    file_read: FileReadFn,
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

unsafe fn runtime_file_init<R: Read + Seek + Send + 'static>(
    context: *mut (),
    file: *mut FsFileWire,
) -> bool {
    if context.is_null() || file.is_null() {
        return false;
    }
    // SAFETY: o binding mantém o runtime vivo e exclusivamente emprestado.
    let runtime = unsafe { &mut *context.cast::<NitroFsRuntime<'static, R>>() };
    if !runtime.is_initialized() {
        return false;
    }
    let Ok(address) = FsFileAddress::new(file as usize) else {
        return false;
    };
    let Ok(archive_token) = GuestArchiveToken::new(ROM_ARCHIVE_TOKEN) else {
        return false;
    };
    let adapter = NitroFsFileRuntime::<(), _>::from_registry(runtime.files(), archive_token);
    // SAFETY: o chamador fornece um FSFile host válido de 0x48 bytes.
    let mut wire = unsafe { file.read_unaligned() };
    let result = adapter.init_file(address, &mut wire);
    // SAFETY: o mesmo objeto FSFile continua vivo e gravável até o retorno.
    unsafe { file.write_unaligned(wire) };
    result.is_ok()
}

unsafe fn runtime_file_open<R: Read + Seek + Send + 'static>(
    context: *mut (),
    file: *mut FsFileWire,
    path: *const c_char,
) -> i32 {
    if context.is_null() || file.is_null() || path.is_null() {
        return -1;
    }
    // SAFETY: o binding retém o runtime durante a chamada.
    let runtime = unsafe { &mut *context.cast::<NitroFsRuntime<'static, R>>() };
    if !runtime.is_initialized() {
        return -1;
    }
    let Ok(address) = FsFileAddress::new(file as usize) else {
        return -1;
    };
    // SAFETY: o contrato C exige caminho NUL-terminated legível durante a chamada.
    let Ok(path) = (unsafe { CStr::from_ptr(path) }).to_str() else {
        return -1;
    };
    let Ok(archive_token) = GuestArchiveToken::new(ROM_ARCHIVE_TOKEN) else {
        return -1;
    };
    let adapter = NitroFsFileRuntime::<(), _>::from_registry(runtime.files(), archive_token);
    // SAFETY: o chamador fornece um FSFile válido e gravável de 0x48 bytes.
    let mut wire = unsafe { file.read_unaligned() };
    let result = adapter.open_file(address, &mut wire, path);
    // SAFETY: o mesmo objeto FSFile continua vivo e gravável até o retorno.
    unsafe { file.write_unaligned(wire) };
    match result {
        Ok(true) => 1,
        Ok(false) => 0,
        Err(_) => -1,
    }
}

unsafe fn runtime_file_close<R: Read + Seek + Send + 'static>(
    context: *mut (),
    file: *mut FsFileWire,
) -> bool {
    if context.is_null() || file.is_null() {
        return false;
    }
    // SAFETY: o binding retém o runtime durante a chamada.
    let runtime = unsafe { &mut *context.cast::<NitroFsRuntime<'static, R>>() };
    if !runtime.is_initialized() {
        return false;
    }
    let Ok(address) = FsFileAddress::new(file as usize) else {
        return false;
    };
    let Ok(archive_token) = GuestArchiveToken::new(ROM_ARCHIVE_TOKEN) else {
        return false;
    };
    let adapter = NitroFsFileRuntime::<(), _>::from_registry(runtime.files(), archive_token);
    // SAFETY: o chamador fornece um FSFile válido e gravável de 0x48 bytes.
    let mut wire = unsafe { file.read_unaligned() };
    let result = adapter.close_file(address, &mut wire);
    // SAFETY: o mesmo objeto FSFile continua vivo e gravável até o retorno.
    unsafe { file.write_unaligned(wire) };
    result.is_ok()
}

unsafe fn runtime_file_read<R: Read + Seek + Send + 'static>(
    context: *mut (),
    file: *mut FsFileWire,
    destination: *mut c_void,
    length: i32,
) -> i32 {
    if context.is_null() || file.is_null() || length < 0 {
        return -1;
    }
    // SAFETY: o binding retém o runtime durante a chamada.
    let runtime = unsafe { &mut *context.cast::<NitroFsRuntime<'static, R>>() };
    if !runtime.is_initialized() {
        return -1;
    }
    let Ok(address) = FsFileAddress::new(file as usize) else {
        return -1;
    };
    let Ok(archive_token) = GuestArchiveToken::new(ROM_ARCHIVE_TOKEN) else {
        return -1;
    };
    // SAFETY: o chamador fornece um FSFile válido e gravável de 0x48 bytes.
    let mut wire = unsafe { file.read_unaligned() };
    let requested = usize::try_from(length).unwrap_or(usize::MAX);
    let remaining =
        usize::try_from(wire.prop.word2.saturating_sub(wire.prop.word3)).unwrap_or(usize::MAX);
    let bounded = requested.min(remaining);
    if bounded != 0 && destination.is_null() {
        return -1;
    }
    let output: &mut [u8] = if bounded == 0 {
        &mut []
    } else {
        // SAFETY: o chamador C garante que destination cobre os bytes que a
        // leitura pode transferir; bounded não excede o restante do arquivo.
        unsafe { core::slice::from_raw_parts_mut(destination.cast::<u8>(), bounded) }
    };
    let adapter = NitroFsFileRuntime::<(), _>::from_registry(runtime.files(), archive_token);
    let result = adapter.read_file(address, &mut wire, HOST_BUFFER_TOKEN, output, length);
    // SAFETY: o mesmo objeto FSFile continua vivo e gravável até o retorno.
    unsafe { file.write_unaligned(wire) };
    result.unwrap_or(-1)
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
        file_init: runtime_file_init::<R>,
        file_open: runtime_file_open::<R>,
        file_close: runtime_file_close::<R>,
        file_read: runtime_file_read::<R>,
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
///
/// # Safety
///
/// destination deve apontar para size bytes graváveis dentro da reserva ativa
/// da Main Arena, e a região deve permanecer válida durante a chamada.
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

/// NitroSDK FS_InitFile: inicializa um FSFile host com o layout wire Platinum.
///
/// # Safety
///
/// p_file deve apontar para um objeto FSFile alinhado e gravável com pelo
/// menos 0x48 bytes, válido durante esta chamada.
#[allow(non_snake_case)]
#[unsafe(export_name = "FS_InitFile")]
pub unsafe extern "C" fn fs_init_file(p_file: *mut FsFileWire) {
    if p_file.is_null() || !(p_file as usize).is_multiple_of(4) {
        record_failure();
        return;
    }
    let Some(binding) = active_binding() else {
        record_failure();
        return;
    };
    // SAFETY: o chamador fornece um FSFile válido conforme o contrato acima.
    if !unsafe { (binding.file_init)(binding.context, p_file) } {
        record_failure();
    }
}

/// NitroSDK FS_OpenFile: abre um caminho do ROM no objeto FSFile.
///
/// # Safety
///
/// p_file deve apontar para um FSFile alinhado e gravável de 0x48 bytes, e
/// path deve apontar para uma string NUL-terminated legível até o terminador.
#[allow(non_snake_case)]
#[unsafe(export_name = "FS_OpenFile")]
pub unsafe extern "C" fn fs_open_file(p_file: *mut FsFileWire, path: *const c_char) -> i32 {
    if p_file.is_null() || path.is_null() || !(p_file as usize).is_multiple_of(4) {
        record_failure();
        return 0;
    }
    let Some(binding) = active_binding() else {
        record_failure();
        return 0;
    };
    // SAFETY: ponteiros validados conforme o contrato C desta função.
    match unsafe { (binding.file_open)(binding.context, p_file, path) } {
        1 => 1,
        0 => 0,
        _ => {
            record_failure();
            0
        }
    }
}

/// NitroSDK FS_CloseFile: fecha o handle associado ao FSFile.
///
/// # Safety
///
/// p_file deve apontar para um FSFile alinhado e gravável de 0x48 bytes,
/// inicializado anteriormente por FS_InitFile e válido durante esta chamada.
#[allow(non_snake_case)]
#[unsafe(export_name = "FS_CloseFile")]
pub unsafe extern "C" fn fs_close_file(p_file: *mut FsFileWire) -> i32 {
    if p_file.is_null() || !(p_file as usize).is_multiple_of(4) {
        record_failure();
        return 0;
    }
    let Some(binding) = active_binding() else {
        record_failure();
        return 0;
    };
    // SAFETY: o chamador fornece o objeto FSFile válido descrito acima.
    if unsafe { (binding.file_close)(binding.context, p_file) } {
        1
    } else {
        record_failure();
        0
    }
}

/// NitroSDK FS_ReadFile: lê bytes do ROM para um buffer host.
///
/// # Safety
///
/// p_file deve apontar para um FSFile válido de 0x48 bytes. Quando length
/// permite uma transferência não vazia, destination deve ser gravável por
/// pelo menos o número de bytes restantes no arquivo ou length, o que for
/// menor. Ambos os objetos devem permanecer vivos durante a chamada.
#[allow(non_snake_case)]
#[unsafe(export_name = "FS_ReadFile")]
pub unsafe extern "C" fn fs_read_file(
    p_file: *mut FsFileWire,
    destination: *mut c_void,
    length: i32,
) -> i32 {
    if p_file.is_null() || !(p_file as usize).is_multiple_of(4) || length < 0 {
        record_failure();
        return -1;
    }
    let Some(binding) = active_binding() else {
        record_failure();
        return -1;
    };
    // SAFETY: o chamador fornece o FSFile e o buffer válidos descritos acima.
    let result = unsafe { (binding.file_read)(binding.context, p_file, destination, length) };
    if result < 0 {
        record_failure();
    }
    result
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use crate::nitro_fs_runtime::NitroFsRuntime;

    use super::{
        bind_nitro_fs_api, fs_close_file, fs_get_table_size, fs_init, fs_init_file,
        fs_is_available, fs_load_table, fs_open_file, fs_read_file, nitro_fs_api_failure_count,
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

    #[test]
    fn c_fs_file_abi_opens_reads_and_closes_through_the_session_registry() {
        use arkeon_pokeplatinum::FsFileWire;
        use std::ffi::CString;

        let mut reader = Cursor::new(synthetic_rom());
        let mut runtime = NitroFsRuntime::new(&mut reader).expect("runtime NitroFS válido");
        let _binding = bind_nitro_fs_api(&mut runtime);
        fs_init(1);

        let mut file = FsFileWire::default();
        // SAFETY: file é um objeto wire alinhado e válido por toda a sequência.
        unsafe { fs_init_file(&mut file) };
        let path = CString::new("ROM:/A.B").expect("path sem NUL interior");
        // SAFETY: path é NUL-terminated e file é um FSFile wire válido.
        assert_eq!(unsafe { fs_open_file(&mut file, path.as_ptr()) }, 1);

        let mut output = [0_u8; 8];
        // SAFETY: output fornece oito bytes graváveis e file permanece válido.
        assert_eq!(
            unsafe { fs_read_file(&mut file, output.as_mut_ptr().cast(), output.len() as i32) },
            4
        );
        assert_eq!(&output[..4], b"DATA");
        // SAFETY: file continua sendo o mesmo FSFile aberto nesta sessão.
        assert_eq!(unsafe { fs_close_file(&mut file) }, 1);
        assert_eq!(file.arc, 0);
        assert_eq!(file.stat & arkeon_pokeplatinum::FS_FILE_STATUS_IS_FILE, 0);
    }
}
