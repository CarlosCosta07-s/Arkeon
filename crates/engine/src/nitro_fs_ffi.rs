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
type FileSeekFn = unsafe fn(*mut (), *mut FsFileWire, i32, u32) -> bool;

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
    file_seek: FileSeekFn,
}

thread_local! {
    static ACTIVE_BINDINGS: RefCell<Vec<(u64, ActiveNitroFsBinding)>> =
        const { RefCell::new(Vec::new()) };
    static NEXT_BINDING_ID: Cell<u64> = const { Cell::new(1) };
    static THREAD_API_FAILURES: Cell<u64> = const { Cell::new(0) };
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

unsafe fn runtime_file_seek<R: Read + Seek + Send + 'static>(
    context: *mut (),
    file: *mut FsFileWire,
    offset: i32,
    origin: u32,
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
    let result = adapter.seek_file(address, &mut wire, offset, origin);
    // SAFETY: o mesmo objeto FSFile continua vivo e gravável até o retorno.
    unsafe { file.write_unaligned(wire) };
    result.is_ok()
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
        file_seek: runtime_file_seek::<R>,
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

/// Falhas FS_* registradas pela thread atual (o contador global soma todas).
#[must_use]
pub fn nitro_fs_api_thread_failure_count() -> u64 {
    THREAD_API_FAILURES.with(Cell::get)
}

fn record_failure() {
    API_FAILURES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    THREAD_API_FAILURES.with(|count| count.set(count.get().saturating_add(1)));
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

/// NitroSDK FS_SeekFile: reposiciona o cursor de um arquivo aberto.
///
/// origin segue FSSeekFileMode (FS_SEEK_SET/CUR/END). O destino é limitado a
/// [0, comprimento do arquivo], como no NitroSDK; origens desconhecidas,
/// handles não abertos ou chamadas sem runtime retornam FALSE.
///
/// # Safety
///
/// p_file deve apontar para um FSFile alinhado e gravável de 0x48 bytes,
/// aberto por FS_OpenFile e válido durante esta chamada.
#[allow(non_snake_case)]
#[unsafe(export_name = "FS_SeekFile")]
pub unsafe extern "C" fn fs_seek_file(p_file: *mut FsFileWire, offset: i32, origin: u32) -> i32 {
    if p_file.is_null() || !(p_file as usize).is_multiple_of(4) {
        record_failure();
        return 0;
    }
    let Some(binding) = active_binding() else {
        record_failure();
        return 0;
    };
    // SAFETY: o chamador fornece o FSFile válido descrito acima.
    if unsafe { (binding.file_seek)(binding.context, p_file, offset, origin) } {
        1
    } else {
        record_failure();
        0
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Cursor;

    use crate::nitro_fs_runtime::NitroFsRuntime;

    use super::{
        bind_nitro_fs_api, fs_close_file, fs_get_table_size, fs_init, fs_init_file,
        fs_is_available, fs_load_table, fs_open_file, fs_read_file, fs_seek_file,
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

    #[test]
    fn c_fs_seek_file_clamps_like_the_nitro_sdk_and_rejects_unknown_origins() {
        use arkeon_pokeplatinum::FsFileWire;
        use std::ffi::CString;

        const FS_SEEK_SET: u32 = 0;
        const FS_SEEK_CUR: u32 = 1;
        const FS_SEEK_END: u32 = 2;

        let mut reader = Cursor::new(synthetic_rom());
        let mut runtime = NitroFsRuntime::new(&mut reader).expect("runtime NitroFS válido");
        let mut file = FsFileWire::default();
        {
            let _binding = bind_nitro_fs_api(&mut runtime);
            fs_init(1);
            // SAFETY: file é um objeto wire alinhado e válido por toda a sequência.
            unsafe { fs_init_file(&mut file) };
            // Seek em FSFile apenas inicializado é recusado.
            // SAFETY: file é um FSFile wire válido.
            assert_eq!(unsafe { fs_seek_file(&mut file, 0, FS_SEEK_SET) }, 0);

            let path = CString::new("a.b").expect("path sem NUL interior");
            // SAFETY: path é NUL-terminated e file é válido.
            assert_eq!(unsafe { fs_open_file(&mut file, path.as_ptr()) }, 1);
            let top = file.prop.word1;

            let mut byte = [0_u8; 1];
            // SAFETY: file aberto; byte fornece um byte gravável.
            unsafe {
                assert_eq!(fs_seek_file(&mut file, 2, FS_SEEK_SET), 1);
                assert_eq!(fs_read_file(&mut file, byte.as_mut_ptr().cast(), 1), 1);
            }
            assert_eq!(&byte, b"T");
            assert_eq!(file.prop.word3, top + 3);
            // SAFETY: idem.
            unsafe {
                assert_eq!(fs_seek_file(&mut file, -3, FS_SEEK_CUR), 1);
                assert_eq!(fs_read_file(&mut file, byte.as_mut_ptr().cast(), 1), 1);
            }
            assert_eq!(&byte, b"D");
            // SAFETY: idem.
            unsafe {
                assert_eq!(fs_seek_file(&mut file, -1, FS_SEEK_END), 1);
                assert_eq!(fs_read_file(&mut file, byte.as_mut_ptr().cast(), 1), 1);
            }
            assert_eq!(&byte, b"A");

            // O NitroSDK limita o destino a [0, comprimento].
            // SAFETY: file continua aberto.
            unsafe {
                assert_eq!(fs_seek_file(&mut file, 100, FS_SEEK_SET), 1);
                assert_eq!(file.prop.word3, top + 4);
                assert_eq!(fs_seek_file(&mut file, -100, FS_SEEK_CUR), 1);
                assert_eq!(file.prop.word3, top);
            }

            let failures = nitro_fs_api_failure_count();
            // SAFETY: file continua aberto; a origem desconhecida é recusada.
            assert_eq!(unsafe { fs_seek_file(&mut file, 1, 7) }, 0);
            assert_eq!(file.prop.word3, top, "origem inválida não move o cursor");
            assert!(nitro_fs_api_failure_count() > failures);
            // SAFETY: file continua aberto.
            assert_eq!(unsafe { fs_close_file(&mut file) }, 1);
        }
        // Sem runtime vinculado, FS_SeekFile falha de forma observável.
        // SAFETY: file é um objeto wire válido; nenhum runtime é acessado.
        assert_eq!(unsafe { fs_seek_file(&mut file, 0, FS_SEEK_SET) }, 0);
    }

    // ---- narc.c original de Platinum sobre o NitroFS do cartucho ----

    // Índices de enum NarcID (include/constants/narc.h, revisão fixada).
    // Se divergirem da tabela sNarcPaths de narc.c, a abertura falha e o teste também.
    const NARC_INDEX_GRAPHIC__POKETCH: u32 = 12;
    const NARC_INDEX_GRAPHIC__PL_FONT: u32 = 14;

    unsafe extern "C" {
        fn NARC_ReadWholeMemberByIndexPair(dest: *mut core::ffi::c_void, narc: u32, member: i32);
        fn NARC_ReadFromMemberByIndexPair(
            dest: *mut core::ffi::c_void,
            narc: u32,
            member: i32,
            offset: i32,
            bytes_to_read: i32,
        );
        fn NARC_GetMemberSizeByIndexPair(narc: u32, member: i32) -> u32;
        fn MessageBank_Get(bank: *const core::ffi::c_void, entry_id: u32, destination: *mut u16);
    }

    /// NARC mínimo (cabeçalho + BTAF + BTNF + GMIF) com membros sintéticos.
    pub(crate) fn synthetic_narc(members: &[&[u8]]) -> Vec<u8> {
        let btaf_size = 12 + 8 * members.len();
        let btnf_size = 16;
        let image_size: usize = members.iter().map(|member| member.len()).sum();
        let gmif_size = 8 + image_size;
        let total = 16 + btaf_size + btnf_size + gmif_size;

        let mut narc = Vec::with_capacity(total);
        narc.extend_from_slice(b"NARC");
        narc.extend_from_slice(&0xFFFE_u16.to_le_bytes());
        narc.extend_from_slice(&0x0100_u16.to_le_bytes());
        narc.extend_from_slice(&(total as u32).to_le_bytes());
        narc.extend_from_slice(&16_u16.to_le_bytes());
        narc.extend_from_slice(&3_u16.to_le_bytes());

        narc.extend_from_slice(b"BTAF");
        narc.extend_from_slice(&(btaf_size as u32).to_le_bytes());
        narc.extend_from_slice(&(members.len() as u16).to_le_bytes());
        narc.extend_from_slice(&0_u16.to_le_bytes());
        let mut start = 0_u32;
        for member in members {
            let end = start + member.len() as u32;
            narc.extend_from_slice(&start.to_le_bytes());
            narc.extend_from_slice(&end.to_le_bytes());
            start = end;
        }

        narc.extend_from_slice(b"BTNF");
        narc.extend_from_slice(&(btnf_size as u32).to_le_bytes());
        narc.extend_from_slice(&4_u32.to_le_bytes());
        narc.extend_from_slice(&0_u16.to_le_bytes());
        narc.extend_from_slice(&1_u16.to_le_bytes());

        narc.extend_from_slice(b"GMIF");
        narc.extend_from_slice(&(gmif_size as u32).to_le_bytes());
        for member in members {
            narc.extend_from_slice(member);
        }
        assert_eq!(narc.len(), total);
        narc
    }

    /// ROM sintética com graphic/pl_font.narc (ID 0) e graphic/poketch.narc (ID 1).
    pub(crate) fn synthetic_rom_with_graphic_narcs(font: &[u8], poketch: &[u8]) -> Vec<u8> {
        const FNT_OFFSET: usize = 0x180;
        const FAT_OFFSET: usize = 0x200;
        const FILE_OFFSET: usize = 0x240;

        let mut fnt = Vec::new();
        // Tabela principal: raiz (0xF000) e "graphic" (0xF001).
        let root_sub = 16_u32;
        let graphic_sub = root_sub + 11;
        fnt.extend_from_slice(&root_sub.to_le_bytes());
        fnt.extend_from_slice(&0_u16.to_le_bytes());
        fnt.extend_from_slice(&2_u16.to_le_bytes());
        fnt.extend_from_slice(&graphic_sub.to_le_bytes());
        fnt.extend_from_slice(&0_u16.to_le_bytes());
        fnt.extend_from_slice(&0xF000_u16.to_le_bytes());
        fnt.push(0x80 | 7);
        fnt.extend_from_slice(b"graphic");
        fnt.extend_from_slice(&0xF001_u16.to_le_bytes());
        fnt.push(0);
        for name in [&b"pl_font.narc"[..], &b"poketch.narc"[..]] {
            fnt.push(name.len() as u8);
            fnt.extend_from_slice(name);
        }
        fnt.push(0);
        assert!(FNT_OFFSET + fnt.len() <= FAT_OFFSET);

        let font_start = FILE_OFFSET;
        let font_end = font_start + font.len();
        let poketch_start = font_end.next_multiple_of(4);
        let poketch_end = poketch_start + poketch.len();

        let mut image = vec![0_u8; poketch_end];
        image[..10].copy_from_slice(b"POKEMON PL");
        image[0x0C..0x10].copy_from_slice(b"CPUE");
        image[0x10..0x12].copy_from_slice(b"01");
        image[0x40..0x44].copy_from_slice(&(FNT_OFFSET as u32).to_le_bytes());
        image[0x44..0x48].copy_from_slice(&(fnt.len() as u32).to_le_bytes());
        image[0x48..0x4C].copy_from_slice(&(FAT_OFFSET as u32).to_le_bytes());
        image[0x4C..0x50].copy_from_slice(&16_u32.to_le_bytes());
        image[0x80..0x84].copy_from_slice(&(poketch_end as u32).to_le_bytes());
        image[FNT_OFFSET..FNT_OFFSET + fnt.len()].copy_from_slice(&fnt);
        for (index, (start, end)) in [(font_start, font_end), (poketch_start, poketch_end)]
            .into_iter()
            .enumerate()
        {
            let entry = FAT_OFFSET + index * 8;
            image[entry..entry + 4].copy_from_slice(&(start as u32).to_le_bytes());
            image[entry + 4..entry + 8].copy_from_slice(&(end as u32).to_le_bytes());
        }
        image[font_start..font_end].copy_from_slice(font);
        image[poketch_start..poketch_end].copy_from_slice(poketch);
        let crc = arkeon_cartridge::crc16_nintendo_ds(&image[..0x15E]);
        image[0x15E..0x160].copy_from_slice(&crc.to_le_bytes());
        image
    }

    /// ROM sintética com msgdata/pl_msg.narc no ID usado por Platinum.
    pub(crate) fn synthetic_rom_with_message_narc(narc: &[u8]) -> Vec<u8> {
        const FNT_OFFSET: usize = 0x180;
        const FAT_OFFSET: usize = 0x200;
        const FILE_OFFSET: usize = 0x240;

        let root_subtable = 16_u32;
        let message_subtable = root_subtable + 11;
        let mut fnt = Vec::new();

        // Entradas de diretório: raiz e subdiretório msgdata. O contador
        // da raiz inclui a própria raiz e o diretório msgdata (0xF001).
        fnt.extend_from_slice(&root_subtable.to_le_bytes());
        fnt.extend_from_slice(&0_u16.to_le_bytes());
        fnt.extend_from_slice(&2_u16.to_le_bytes());
        fnt.extend_from_slice(&message_subtable.to_le_bytes());
        fnt.extend_from_slice(&0_u16.to_le_bytes());
        fnt.extend_from_slice(&0xF000_u16.to_le_bytes());

        // Tabela de nomes da raiz e do subdiretório.
        fnt.push(0x80 | 7);
        fnt.extend_from_slice(b"msgdata");
        fnt.extend_from_slice(&0xF001_u16.to_le_bytes());
        fnt.push(0);
        fnt.push(11);
        fnt.extend_from_slice(b"pl_msg.narc");
        fnt.push(0);
        assert!(FNT_OFFSET + fnt.len() <= FAT_OFFSET);

        let file_end = FILE_OFFSET + narc.len();
        let mut image = vec![0_u8; file_end];
        image[..10].copy_from_slice(b"POKEMON PL");
        image[0x0C..0x10].copy_from_slice(b"CPUE");
        image[0x10..0x12].copy_from_slice(b"01");
        image[0x40..0x44].copy_from_slice(&(FNT_OFFSET as u32).to_le_bytes());
        image[0x44..0x48].copy_from_slice(&(fnt.len() as u32).to_le_bytes());
        image[0x48..0x4C].copy_from_slice(&(FAT_OFFSET as u32).to_le_bytes());
        image[0x4C..0x50].copy_from_slice(&8_u32.to_le_bytes());
        image[0x80..0x84].copy_from_slice(&(file_end as u32).to_le_bytes());
        image[FNT_OFFSET..FNT_OFFSET + fnt.len()].copy_from_slice(&fnt);

        image[FAT_OFFSET..FAT_OFFSET + 4].copy_from_slice(&(FILE_OFFSET as u32).to_le_bytes());
        image[FAT_OFFSET + 4..FAT_OFFSET + 8].copy_from_slice(&(file_end as u32).to_le_bytes());
        image[FILE_OFFSET..file_end].copy_from_slice(narc);

        let crc = arkeon_cartridge::crc16_nintendo_ds(&image[..0x15E]);
        image[0x15E..0x160].copy_from_slice(&crc.to_le_bytes());
        image
    }

    /// MessageBank sintético com mensagens independentes por índice.
    pub(crate) fn synthetic_message_bank_with_entries(messages: &[Vec<u16>]) -> Vec<u8> {
        const SEED: u16 = 0xA35C;
        let header_size = 4_usize + 8 * messages.len();
        let mut bank = Vec::new();
        bank.extend_from_slice(
            &u16::try_from(messages.len())
                .expect("message count fits u16")
                .to_le_bytes(),
        );
        bank.extend_from_slice(&SEED.to_le_bytes());

        let mut offsets = Vec::with_capacity(messages.len());
        let mut next_offset = u32::try_from(header_size).expect("message header fits u32");
        for (entry_id, message) in messages.iter().enumerate() {
            let seed = (u32::from(SEED) * 765 * (u32::try_from(entry_id).unwrap() + 1)) & 0xFFFF;
            let mask = seed | (seed << 16);
            let length = u32::try_from(message.len()).expect("message length fits u32");
            offsets.push((next_offset ^ mask, length ^ mask));
            next_offset = next_offset
                .checked_add(length.checked_mul(2).expect("message size fits u32"))
                .expect("message bank size fits u32");
        }
        for (offset, length) in offsets {
            bank.extend_from_slice(&offset.to_le_bytes());
            bank.extend_from_slice(&length.to_le_bytes());
        }

        for (entry_id, message) in messages.iter().enumerate() {
            let mut key = (u32::try_from(entry_id).unwrap() + 1) * 596_947;
            for character in message {
                bank.extend_from_slice(&(*character ^ key as u16).to_le_bytes());
                key = key.wrapping_add(18_749);
            }
        }
        bank
    }

    /// MessageBank com uma mensagem "A" seguida do terminador CHAR_EOS.
    fn synthetic_message_bank() -> Vec<u8> {
        const SEED: u16 = 0xA35C;
        const MESSAGE: [u16; 2] = [0x0041, 0xFFFF];
        let offset = 12_u32;
        let entry_id = 0_u32;
        let mask_seed = (u32::from(SEED) * 765 * (entry_id + 1)) & 0xFFFF;
        let mask = mask_seed | (mask_seed << 16);
        let mut bank = Vec::with_capacity(16);

        bank.extend_from_slice(&1_u16.to_le_bytes());
        bank.extend_from_slice(&SEED.to_le_bytes());
        bank.extend_from_slice(&(offset ^ mask).to_le_bytes());
        bank.extend_from_slice(&((MESSAGE.len() as u32) ^ mask).to_le_bytes());

        let mut key = (entry_id + 1) * 596_947;
        for character in MESSAGE {
            bank.extend_from_slice(&(character ^ key as u16).to_le_bytes());
            key = key.wrapping_add(18_749);
        }
        bank
    }

    #[test]
    fn original_platinum_narc_and_message_bank_decode_from_the_bound_rom_path() {
        const NARC_INDEX_MSGDATA__PL_MSG: u32 = 26;

        let bank = synthetic_message_bank();
        let message_narc = synthetic_narc(&[&bank]);
        let mut reader = Cursor::new(synthetic_rom_with_message_narc(&message_narc));
        let mut runtime = NitroFsRuntime::new(&mut reader).expect("runtime NitroFS válido");
        let _binding = bind_nitro_fs_api(&mut runtime);
        fs_init(1);
        let failures = super::nitro_fs_api_thread_failure_count();

        let archive = arkeon_cartridge::NarcArchive::parse(&message_narc)
            .expect("NARC de mensagens sintético válido");
        assert_eq!(archive.member_count(), 1);
        let archive_member = archive.member(0).expect("membro zero presente");
        assert_eq!(archive_member, bank.as_slice());

        let member_size =
            unsafe { NARC_GetMemberSizeByIndexPair(NARC_INDEX_MSGDATA__PL_MSG, 0) } as usize;
        assert_eq!(member_size, bank.len());

        let mut member_image = vec![0_u8; member_size];
        // SAFETY: o destino tem exatamente o tamanho do membro reportado pelo
        // NARC original e o FS Nitro permanece vinculado durante a leitura.
        unsafe {
            NARC_ReadWholeMemberByIndexPair(
                member_image.as_mut_ptr().cast(),
                NARC_INDEX_MSGDATA__PL_MSG,
                0,
            );
        }
        assert_eq!(member_image, archive_member);

        let message = arkeon_cartridge::MessageBank::parse(&member_image)
            .expect("MessageBank sintético lido pelo NARC original");
        assert_eq!(message.entry_count(), 1);
        assert_eq!(
            message.decode_entry(0).expect("mensagem Rust decodificada"),
            [0x0041, 0xFFFF]
        );

        // Execute the original Platinum C MessageBank_Get against the same
        // member bytes read through NitroFS -> original NARC -> cartridge FAT.
        // The bank is 4-byte aligned, as required by its C u32/u16 fields.
        #[repr(C, align(4))]
        struct AlignedMessageBank([u8; 16]);
        let mut aligned_bank = AlignedMessageBank([0; 16]);
        aligned_bank.0.copy_from_slice(&member_image);
        let mut original_c_message = [0_u16; 2];
        // SAFETY: the byte array contains one complete validated MessageBank
        // (4-byte header, one 8-byte entry, two UTF-16 units), and destination
        // provides the two writable charcode_t values declared by that entry.
        unsafe {
            MessageBank_Get(
                aligned_bank.0.as_ptr().cast(),
                0,
                original_c_message.as_mut_ptr(),
            );
        }
        assert_eq!(original_c_message, [0x0041, 0xFFFF]);

        assert_eq!(
            super::nitro_fs_api_thread_failure_count(),
            failures,
            "a resolução do NARC e do banco de mensagens não pode falhar no FS"
        );
    }

    #[test]
    fn original_platinum_narc_reads_archive_members_from_the_bound_cartridge() {
        let font = synthetic_narc(&[b"glyphs-0", b"widths-one", b"x"]);
        let poketch = synthetic_narc(&[b"WATCH", b"APP-01"]);
        let mut reader = Cursor::new(synthetic_rom_with_graphic_narcs(&font, &poketch));
        let mut runtime = NitroFsRuntime::new(&mut reader).expect("runtime NitroFS válido");
        let binding = bind_nitro_fs_api(&mut runtime);
        fs_init(1);
        let failures = super::nitro_fs_api_thread_failure_count();

        // SAFETY: todas as chamadas a seguir recebem buffers do tamanho do
        // membro/fatia solicitado, e o runtime permanece vinculado.
        unsafe {
            assert_eq!(
                NARC_GetMemberSizeByIndexPair(NARC_INDEX_GRAPHIC__PL_FONT, 1),
                10
            );
            assert_eq!(
                NARC_GetMemberSizeByIndexPair(NARC_INDEX_GRAPHIC__PL_FONT, 2),
                1
            );

            // NARC_GetMemberSizeByIndexPair original nunca chama FS_CloseFile.
            // A próxima função reutiliza o FSFile de pilha; os bytes precisam
            // vir do arquivo novo, não do handle esquecido.
            let mut whole = [0_u8; 5];
            NARC_ReadWholeMemberByIndexPair(
                whole.as_mut_ptr().cast(),
                NARC_INDEX_GRAPHIC__POKETCH,
                0,
            );
            assert_eq!(&whole, b"WATCH");

            let mut whole = [0_u8; 10];
            NARC_ReadWholeMemberByIndexPair(
                whole.as_mut_ptr().cast(),
                NARC_INDEX_GRAPHIC__PL_FONT,
                1,
            );
            assert_eq!(&whole, b"widths-one");

            let mut slice = [0_u8; 3];
            NARC_ReadFromMemberByIndexPair(
                slice.as_mut_ptr().cast(),
                NARC_INDEX_GRAPHIC__POKETCH,
                1,
                2,
                3,
            );
            assert_eq!(&slice, b"P-0");

            assert_eq!(
                NARC_GetMemberSizeByIndexPair(NARC_INDEX_GRAPHIC__POKETCH, 1),
                6
            );
        }
        assert_eq!(
            super::nitro_fs_api_thread_failure_count(),
            failures,
            "o fluxo original não pode registrar falhas FS_*"
        );
        drop(binding);
        assert!(
            runtime.files().reclaimed_orphan_count() >= 2,
            "os FSFile não fechados pelo original foram liberados no próximo FS_InitFile"
        );
    }
}
