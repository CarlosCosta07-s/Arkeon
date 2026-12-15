//! Host implementation of the Nitro CARD backup-flash C ABI.
//!
//! The host binds one selected .sav session for the duration of guest execution.
//! CARD operations complete inline and report completion before invoking the
//! optional DMA callback; this is a synchronous host service, not a CARD worker.

use std::cell::Cell;
use std::ffi::c_void;
use std::marker::PhantomData;
use std::ptr::{self, NonNull};
use std::rc::Rc;
use std::slice;
use std::sync::atomic::{AtomicU64, Ordering};

use arkeon_ds_services::{
    BackupFlashError, BackupFlashType, OS_MAINP_LOCK_ID_END, OS_MAINP_LOCK_ID_START,
};

use crate::backup_flash_session::{BackupFlashFileSession, BackupFlashFileSessionError};

/// Nitro CARD_RESULT_SUCCESS.
pub const CARD_RESULT_SUCCESS: i32 = 0;
/// Nitro CARD_RESULT_FAILURE.
pub const CARD_RESULT_FAILURE: i32 = 1;
/// Nitro CARD_RESULT_INVALID_PARAM.
pub const CARD_RESULT_INVALID_PARAM: i32 = 2;
/// Nitro CARD_RESULT_UNSUPPORTED.
pub const CARD_RESULT_UNSUPPORTED: i32 = 3;
/// Nitro CARD_RESULT_TIMEOUT.
pub const CARD_RESULT_TIMEOUT: i32 = 4;
/// Nitro CARD_RESULT_ERROR.
pub const CARD_RESULT_ERROR: i32 = 5;
/// Nitro CARD_RESULT_NO_RESPONSE.
pub const CARD_RESULT_NO_RESPONSE: i32 = 6;
/// Nitro CARD_RESULT_CANCELED.
pub const CARD_RESULT_CANCELED: i32 = 7;

/// Nitro CARD_BACKUP_TYPE_FLASH_2MBITS (device 2, size bit 18).
pub const CARD_BACKUP_TYPE_FLASH_2MBITS: u32 = 0x0000_1202;
/// Nitro CARD_BACKUP_TYPE_FLASH_4MBITS (device 2, size bit 19).
pub const CARD_BACKUP_TYPE_FLASH_4MBITS: u32 = 0x0000_1302;
/// Nitro CARD_BACKUP_TYPE_NOT_USE.
pub const CARD_BACKUP_TYPE_NOT_USE: u32 = 0;

/// Nitro 2/4 Mbit flash sector size.
pub const CARD_BACKUP_FLASH_SECTOR_BYTES: u32 = 0x1_0000;
/// Nitro 2/4 Mbit flash page size.
pub const CARD_BACKUP_FLASH_PAGE_BYTES: u32 = 0x0100;

static CARD_BACKUP_API_FAILURES: AtomicU64 = AtomicU64::new(0);

type NitroDmaCallback = Option<unsafe extern "C" fn(*mut c_void)>;

struct CardBackupContext {
    session: NonNull<BackupFlashFileSession>,
    owner_id: Option<u16>,
    lock_ref_count: u32,
    identified: bool,
    last_result: i32,
}

impl CardBackupContext {
    fn session_mut(&mut self) -> &mut BackupFlashFileSession {
        // SAFETY: the binding guard owns the context and carries an exclusive
        // borrow of the same BackupFlashFileSession for the entire binding.
        unsafe { self.session.as_mut() }
    }

    fn set_result(&mut self, result: i32) -> i32 {
        self.last_result = result;
        result
    }

    fn current_owner(&mut self) -> Result<u16, i32> {
        match (self.owner_id, self.lock_ref_count) {
            (Some(owner), count) if count != 0 => Ok(owner),
            _ => Err(self.set_result(CARD_RESULT_FAILURE)),
        }
    }

    fn validate_access(&mut self, address: u32, length: u32) -> Result<u16, i32> {
        let owner = self.current_owner()?;
        if !self.identified {
            return Err(self.set_result(CARD_RESULT_UNSUPPORTED));
        }
        let capacity = self.session_mut().capacity_bytes() as u64;
        let end = u64::from(address) + u64::from(length);
        if end > capacity {
            return Err(self.set_result(CARD_RESULT_INVALID_PARAM));
        }
        Ok(owner)
    }

    /// Acquires CARD backup ownership without changing CARD_GetResultCode.
    ///
    /// Locking controls mutual exclusion; it is not a flash transfer. Save code
    /// reads the transfer result after releasing this lock.
    fn lock_backup(&mut self, lock_id: u16) -> bool {
        if !(OS_MAINP_LOCK_ID_START..=OS_MAINP_LOCK_ID_END).contains(&lock_id) {
            return false;
        }

        match self.owner_id {
            Some(current) if current == lock_id => {
                let Some(next_ref_count) = self.lock_ref_count.checked_add(1) else {
                    return false;
                };
                self.lock_ref_count = next_ref_count;
                true
            }
            Some(_) => false,
            None => match self.session_mut().lock(u32::from(lock_id)) {
                Ok(()) => {
                    self.owner_id = Some(lock_id);
                    self.lock_ref_count = 1;
                    true
                }
                Err(_) => false,
            },
        }
    }

    /// Releases CARD backup ownership without overwriting the last flash result.
    fn unlock_backup(&mut self, lock_id: u16) -> bool {
        if self.owner_id != Some(lock_id) || self.lock_ref_count == 0 {
            return false;
        }
        if self.lock_ref_count > 1 {
            self.lock_ref_count -= 1;
            return true;
        }

        match self.session_mut().unlock(u32::from(lock_id)) {
            Ok(()) => {
                self.owner_id = None;
                self.lock_ref_count = 0;
                true
            }
            Err(_) => false,
        }
    }

    fn identify_backup(&mut self, requested_type: u32) -> bool {
        let requested = match requested_type {
            CARD_BACKUP_TYPE_FLASH_2MBITS => BackupFlashType::Flash2Mbit,
            CARD_BACKUP_TYPE_FLASH_4MBITS => BackupFlashType::Flash4Mbit,
            _ => {
                self.identified = false;
                self.set_result(CARD_RESULT_UNSUPPORTED);
                return false;
            }
        };
        let owner = match self.current_owner() {
            Ok(owner) => owner,
            Err(_) => return false,
        };

        match self.session_mut().identify(u32::from(owner), requested) {
            Ok(true) => {
                self.identified = true;
                self.set_result(CARD_RESULT_SUCCESS);
                true
            }
            Ok(false) => {
                self.identified = false;
                self.set_result(CARD_RESULT_UNSUPPORTED);
                false
            }
            Err(error) => {
                self.identified = false;
                self.set_result(card_error_code(&error));
                false
            }
        }
    }

    fn current_backup_type(&mut self) -> u32 {
        if !self.identified {
            return CARD_BACKUP_TYPE_NOT_USE;
        }
        match self.session_mut().flash_type() {
            BackupFlashType::Flash2Mbit => CARD_BACKUP_TYPE_FLASH_2MBITS,
            BackupFlashType::Flash4Mbit => CARD_BACKUP_TYPE_FLASH_4MBITS,
        }
    }

    fn read_from_pointer(&mut self, address: u32, destination: *mut u8, length: u32) -> i32 {
        let owner = match self.validate_access(address, length) {
            Ok(owner) => owner,
            Err(result) => return result,
        };
        if length == 0 {
            return self.set_result(CARD_RESULT_SUCCESS);
        }
        if destination.is_null() {
            return self.set_result(CARD_RESULT_INVALID_PARAM);
        }

        // SAFETY: the C caller promises a writable destination of length bytes.
        // The physical flash range and u32 length are checked above; both
        // supported capacities are at most 512 KiB.
        let output = unsafe { slice::from_raw_parts_mut(destination, length as usize) };
        match self
            .session_mut()
            .read_into(u32::from(owner), address, output)
        {
            Ok(()) => self.set_result(CARD_RESULT_SUCCESS),
            Err(error) => self.set_result(card_error_code(&error)),
        }
    }

    fn write_from_pointer(&mut self, address: u32, source: *const u8, length: u32) -> i32 {
        let owner = match self.validate_access(address, length) {
            Ok(owner) => owner,
            Err(result) => return result,
        };
        if length == 0 {
            return self.set_result(CARD_RESULT_SUCCESS);
        }
        if source.is_null() {
            return self.set_result(CARD_RESULT_INVALID_PARAM);
        }

        // SAFETY: the C caller promises a readable source of length bytes.
        // The physical flash range and u32 length are checked above; a valid
        // range cannot exceed the 512 KiB maximum flash capacity.
        let input = unsafe { slice::from_raw_parts(source, length as usize) };
        if let Err(error) = self
            .session_mut()
            .write_and_verify(u32::from(owner), address, input)
        {
            return self.set_result(card_error_code(&error));
        }
        match self.session_mut().persist(u32::from(owner)) {
            Ok(()) => self.set_result(CARD_RESULT_SUCCESS),
            Err(error) => self.set_result(card_error_code(&error)),
        }
    }
}

thread_local! {
    static ACTIVE_CARD_BACKUP_CONTEXT: Cell<*mut CardBackupContext> =
        const { Cell::new(ptr::null_mut()) };
}

/// Scoped binding of one selected .sav backup-flash session to Nitro CARD exports.
///
/// The guard is thread-bound and must remain alive during all C calls that use
/// the backup device. Nested bindings restore the previous binding on drop.
pub struct PlatinumCardBackupApiBinding<'session> {
    previous: *mut CardBackupContext,
    context: Box<CardBackupContext>,
    _session: PhantomData<&'session mut BackupFlashFileSession>,
    _thread_bound: PhantomData<Rc<()>>,
}

/// Binds the selected .sav file to the C ABI used by original savedata code.
pub fn bind_platinum_card_backup_api(
    session: &mut BackupFlashFileSession,
) -> PlatinumCardBackupApiBinding<'_> {
    let mut context = Box::new(CardBackupContext {
        session: NonNull::from(session),
        owner_id: None,
        lock_ref_count: 0,
        identified: false,
        last_result: CARD_RESULT_SUCCESS,
    });
    let context_pointer = (&mut *context) as *mut CardBackupContext;
    let previous = ACTIVE_CARD_BACKUP_CONTEXT.with(|active| active.replace(context_pointer));

    PlatinumCardBackupApiBinding {
        previous,
        context,
        _session: PhantomData,
        _thread_bound: PhantomData,
    }
}

impl Drop for PlatinumCardBackupApiBinding<'_> {
    fn drop(&mut self) {
        let context_pointer = (&mut *self.context) as *mut CardBackupContext;
        ACTIVE_CARD_BACKUP_CONTEXT.with(|active| {
            debug_assert_eq!(active.get(), context_pointer);
            active.set(self.previous);
        });
    }
}

fn with_active_context<R>(operation: impl FnOnce(&mut CardBackupContext) -> R) -> Option<R> {
    ACTIVE_CARD_BACKUP_CONTEXT.with(|active| {
        let context = active.get();
        if context.is_null() {
            return None;
        }
        // SAFETY: the active pointer is installed by the non-Send binding
        // guard; its Box and exclusive session borrow outlive every C call.
        Some(unsafe { operation(&mut *context) })
    })
}

fn record_failure() {
    CARD_BACKUP_API_FAILURES.fetch_add(1, Ordering::Relaxed);
}

fn card_error_code(error: &BackupFlashFileSessionError) -> i32 {
    match error {
        BackupFlashFileSessionError::Device(BackupFlashError::OutOfBounds { .. }) => {
            CARD_RESULT_INVALID_PARAM
        }
        BackupFlashFileSessionError::Device(BackupFlashError::ImageLengthMismatch { .. }) => {
            CARD_RESULT_UNSUPPORTED
        }
        BackupFlashFileSessionError::Storage(_) | BackupFlashFileSessionError::Device(_) => {
            CARD_RESULT_FAILURE
        }
    }
}

fn call_completion_callback(callback: NitroDmaCallback, argument: *mut c_void) {
    if let Some(callback) = callback {
        // SAFETY: this is the callback pointer supplied by the Nitro C caller.
        // The operation has completed and the mutable binding borrow is released.
        unsafe { callback(argument) };
    }
}

/// C ABI: acquires the backup resource for an ARM9 dynamic Nitro lock ID.
#[allow(non_snake_case)]
#[unsafe(export_name = "CARD_LockBackup")]
pub extern "C" fn card_lock_backup(lock_id: u16) {
    let result = with_active_context(|context| context.lock_backup(lock_id));
    if result != Some(true) {
        record_failure();
    }
}

/// C ABI: releases one reference to the backup resource for its current owner.
#[allow(non_snake_case)]
#[unsafe(export_name = "CARD_UnlockBackup")]
pub extern "C" fn card_unlock_backup(lock_id: u16) {
    let result = with_active_context(|context| context.unlock_backup(lock_id));
    if result != Some(true) {
        record_failure();
    }
}

/// C ABI: tests whether a locked chip matches the requested Nitro backup type.
#[allow(non_snake_case)]
#[unsafe(export_name = "CARD_IdentifyBackup")]
pub extern "C" fn card_identify_backup(requested_type: u32) -> i32 {
    match with_active_context(|context| context.identify_backup(requested_type)) {
        Some(true) => 1,
        Some(false) => 0,
        None => {
            record_failure();
            0
        }
    }
}

/// C ABI: returns the currently selected backup type or NOT_USE without a binding.
#[allow(non_snake_case)]
#[unsafe(export_name = "CARD_GetCurrentBackupType")]
pub extern "C" fn card_get_current_backup_type() -> u32 {
    match with_active_context(CardBackupContext::current_backup_type) {
        Some(value) => value,
        None => {
            record_failure();
            CARD_BACKUP_TYPE_NOT_USE
        }
    }
}

/// C ABI: returns the physical capacity of the selected backup chip in bytes.
#[allow(non_snake_case)]
#[unsafe(export_name = "CARD_GetBackupTotalSize")]
pub extern "C" fn card_get_backup_total_size() -> u32 {
    match with_active_context(|context| {
        if context.identified {
            context.session_mut().capacity_bytes() as u32
        } else {
            0
        }
    }) {
        Some(value) => value,
        None => {
            record_failure();
            0
        }
    }
}

/// C ABI: returns the Nitro sector size for 2/4 Mbit flash.
#[allow(non_snake_case)]
#[unsafe(export_name = "CARD_GetBackupSectorSize")]
pub extern "C" fn card_get_backup_sector_size() -> u32 {
    if with_active_context(|context| context.identified).unwrap_or(false) {
        CARD_BACKUP_FLASH_SECTOR_BYTES
    } else {
        record_failure();
        0
    }
}

/// C ABI: returns the Nitro page size for 2/4 Mbit flash.
#[allow(non_snake_case)]
#[unsafe(export_name = "CARD_GetBackupPageSize")]
pub extern "C" fn card_get_backup_page_size() -> u32 {
    if with_active_context(|context| context.identified).unwrap_or(false) {
        CARD_BACKUP_FLASH_PAGE_BYTES
    } else {
        record_failure();
        0
    }
}

/// C ABI: returns the result of the last synchronous or completed backup operation.
#[allow(non_snake_case)]
#[unsafe(export_name = "CARD_GetResultCode")]
pub extern "C" fn card_get_result_code() -> i32 {
    match with_active_context(|context| context.last_result) {
        Some(value) => value,
        None => {
            record_failure();
            CARD_RESULT_NO_RESPONSE
        }
    }
}

/// C ABI: waits for the host-completed backup operation.
///
/// This backend completes each operation inline; by the time an Async wrapper
/// returns there is no pending worker task to wait for.
#[allow(non_snake_case)]
#[unsafe(export_name = "CARD_WaitBackupAsync")]
pub extern "C" fn card_wait_backup_async() -> i32 {
    match with_active_context(|context| context.last_result == CARD_RESULT_SUCCESS) {
        Some(success) => i32::from(success),
        None => {
            record_failure();
            0
        }
    }
}

/// C ABI: non-blocking query for the host-completed backup operation.
#[allow(non_snake_case)]
#[unsafe(export_name = "CARD_TryWaitBackupAsync")]
pub extern "C" fn card_try_wait_backup_async() -> i32 {
    if with_active_context(|_| ()).is_some() {
        1
    } else {
        record_failure();
        0
    }
}

/// C ABI: cancels a pending asynchronous backup operation.
////
//// This backend completes CARD async reads/writes inline, before returning.
//// A successful binding therefore has no worker or transfer left to cancel;
//// the export is a no-op in that completed state and preserves the last result.
#[allow(non_snake_case)]
#[unsafe(export_name = "CARD_CancelBackupAsync")]
pub extern "C" fn card_cancel_backup_async() {
    if with_active_context(|_| ()).is_none() {
        record_failure();
    }
}

/// C ABI: synchronously reads bytes from the selected backup flash.
///
/// # Safety
///
/// For nonzero length, destination must reference writable memory for length
/// bytes. The pointer must remain valid for the duration of this call.
#[allow(non_snake_case)]
#[unsafe(export_name = "CARD_ReadFlash")]
pub unsafe extern "C" fn card_read_flash(
    address: u32,
    destination: *mut c_void,
    length: u32,
) -> i32 {
    let result = with_active_context(|context| {
        context.read_from_pointer(address, destination.cast::<u8>(), length)
    });
    match result {
        Some(CARD_RESULT_SUCCESS) => 1,
        Some(_) => 0,
        None => {
            record_failure();
            0
        }
    }
}

/// C ABI: reads backup flash and invokes the optional callback after completion.
///
/// This host adapter completes inline. Callbacks can safely re-enter CARD exports
/// because the context borrow is released before the callback is invoked.
///
/// # Safety
///
/// For nonzero length, destination must reference writable memory for length
/// bytes. A non-null callback must be a valid C function for the duration of the call.
#[allow(non_snake_case)]
#[unsafe(export_name = "CARD_ReadFlashAsync")]
pub unsafe extern "C" fn card_read_flash_async(
    address: u32,
    destination: *mut c_void,
    length: u32,
    callback: NitroDmaCallback,
    argument: *mut c_void,
) {
    let result = with_active_context(|context| {
        context.read_from_pointer(address, destination.cast::<u8>(), length)
    });
    if result.is_none() {
        record_failure();
    }
    call_completion_callback(callback, argument);
}

/// C ABI: synchronously writes, verifies and atomically persists a flash range.
///
/// # Safety
///
/// For nonzero length, source must reference readable memory for length bytes.
/// The pointer must remain valid for the duration of this call.
#[allow(non_snake_case)]
#[unsafe(export_name = "CARD_WriteAndVerifyFlash")]
pub unsafe extern "C" fn card_write_and_verify_flash(
    address: u32,
    source: *const c_void,
    length: u32,
) -> i32 {
    let result = with_active_context(|context| {
        context.write_from_pointer(address, source.cast::<u8>(), length)
    });
    match result {
        Some(CARD_RESULT_SUCCESS) => 1,
        Some(_) => 0,
        None => {
            record_failure();
            0
        }
    }
}

/// C ABI: writes, verifies, persists and invokes the optional completion callback.
///
/// Persistence is committed before the callback, so a savedata completion flag
/// cannot become visible while the host file still contains the old image.
///
/// # Safety
///
/// For nonzero length, source must reference readable memory for length bytes.
/// A non-null callback must be a valid C function for the duration of the call.
#[allow(non_snake_case)]
#[unsafe(export_name = "CARD_WriteAndVerifyFlashAsync")]
pub unsafe extern "C" fn card_write_and_verify_flash_async(
    address: u32,
    source: *const c_void,
    length: u32,
    callback: NitroDmaCallback,
    argument: *mut c_void,
) {
    let result = with_active_context(|context| {
        context.write_from_pointer(address, source.cast::<u8>(), length)
    });
    if result.is_none() {
        record_failure();
    }
    call_completion_callback(callback, argument);
}

/// Number of rejected CARD backup API calls in the current process.
#[must_use]
pub fn platinum_card_backup_api_failure_count() -> u64 {
    CARD_BACKUP_API_FAILURES.load(Ordering::Acquire)
}

#[cfg(test)]
mod tests {
    use super::{
        CARD_BACKUP_TYPE_FLASH_2MBITS, CARD_BACKUP_TYPE_FLASH_4MBITS, CARD_RESULT_SUCCESS,
        bind_platinum_card_backup_api, card_get_backup_page_size, card_get_backup_sector_size,
        card_get_backup_total_size, card_get_current_backup_type, card_get_result_code,
        card_cancel_backup_async, card_identify_backup, card_lock_backup, card_read_flash,
        card_read_flash_async, card_try_wait_backup_async, card_unlock_backup,
        card_wait_backup_async,
        card_write_and_verify_flash_async, platinum_card_backup_api_failure_count,
    };
    use crate::backup_flash_session::BackupFlashFileSession;
    use crate::guest_memory::{GuestMemoryDomain, GuestMemorySession};
    use crate::platinum_boot_ffi::{bind_platinum_boot_api, os_get_lock_id, os_release_lock_id};
    use arkeon_ds_services::BackupFlashType;
    use std::ffi::c_void;
    use std::fs;
    use std::path::PathBuf;
    use std::ptr;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

    static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "arkeon-card-backup-ffi-{}-{sequence}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("criar diretório temporário");
            Self(path)
        }

        fn save_path(&self) -> PathBuf {
            self.0.join("pokemon-platinum.sav")
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    unsafe extern "C" fn count_callback(argument: *mut c_void) {
        assert!(!argument.is_null());
        // SAFETY: the test passes a live AtomicUsize for the duration of the call.
        let count = unsafe { &*argument.cast::<AtomicUsize>() };
        count.fetch_add(1, Ordering::Relaxed);
    }

    #[test]
    fn card_backup_abi_locks_identifies_reads_writes_persists_and_calls_back() {
        let directory = TestDirectory::new();
        let mut session =
            BackupFlashFileSession::open(directory.save_path(), BackupFlashType::Flash2Mbit)
                .expect("abrir backup flash");
        let _binding = bind_platinum_card_backup_api(&mut session);
        let callback_count = AtomicUsize::new(0);
        let callback_argument = (&callback_count as *const AtomicUsize).cast_mut().cast();

        card_lock_backup(0x40);
        assert_eq!(
            card_get_current_backup_type(),
            super::CARD_BACKUP_TYPE_NOT_USE
        );
        assert_eq!(card_get_backup_total_size(), 0);
        assert!(card_identify_backup(CARD_BACKUP_TYPE_FLASH_2MBITS) != 0);
        assert_eq!(
            card_get_current_backup_type(),
            CARD_BACKUP_TYPE_FLASH_2MBITS
        );
        assert_eq!(card_get_backup_total_size(), 256 * 1024);
        assert_eq!(card_get_backup_sector_size(), 0x1_0000);
        assert_eq!(card_get_backup_page_size(), 0x0100);
        assert_eq!(card_identify_backup(CARD_BACKUP_TYPE_FLASH_4MBITS), 0);
        assert_eq!(
            card_get_current_backup_type(),
            super::CARD_BACKUP_TYPE_NOT_USE
        );
        assert!(card_identify_backup(CARD_BACKUP_TYPE_FLASH_2MBITS) != 0);

        let payload = *b"PLATINUM";
        // SAFETY: payload is readable and the bound chip range is valid.
        unsafe {
            card_write_and_verify_flash_async(
                0x100,
                payload.as_ptr().cast(),
                payload.len() as u32,
                Some(count_callback),
                callback_argument,
            );
        }
        assert_eq!(card_get_result_code(), CARD_RESULT_SUCCESS);
        assert!(card_wait_backup_async() != 0);
        assert!(card_try_wait_backup_async() != 0);
        assert_eq!(callback_count.load(Ordering::Relaxed), 1);

        let mut readback = [0_u8; 8];
        // SAFETY: readback provides eight writable bytes inside the bound chip range.
        assert_ne!(
            unsafe { card_read_flash(0x100, readback.as_mut_ptr().cast(), 8) },
            0
        );
        assert_eq!(&readback, b"PLATINUM");

        let mut async_readback = [0_u8; 8];
        // SAFETY: async_readback provides eight writable bytes; callback counter lives.
        unsafe {
            card_read_flash_async(
                0x100,
                async_readback.as_mut_ptr().cast(),
                8,
                Some(count_callback),
                callback_argument,
            );
        }
        assert_eq!(&async_readback, b"PLATINUM");
        assert_eq!(callback_count.load(Ordering::Relaxed), 2);

        card_unlock_backup(0x40);
        assert_eq!(card_get_result_code(), CARD_RESULT_SUCCESS);
    }

    #[test]
    fn cancel_backup_async_is_a_noop_after_inline_completion() {
        let failures_before = platinum_card_backup_api_failure_count();
        let directory = TestDirectory::new();
        let mut session =
            BackupFlashFileSession::open(directory.save_path(), BackupFlashType::Flash4Mbit)
                .expect("abrir backup flash");
        let _binding = bind_platinum_card_backup_api(&mut session);

        card_lock_backup(0x40);
        assert_eq!(card_identify_backup(CARD_BACKUP_TYPE_FLASH_4MBITS), 1);
        assert_eq!(card_try_wait_backup_async(), 1);
        let completed_result = card_get_result_code();

        card_cancel_backup_async();

        assert_eq!(
            card_get_result_code(),
            completed_result,
            "cancelar sem transferência pendente não altera o resultado concluído"
        );
        assert_eq!(
            platinum_card_backup_api_failure_count(),
            failures_before,
            "cancelar uma operação inline já concluída não é erro"
        );
        card_unlock_backup(0x40);
    }

    #[test]
    fn card_backup_uses_lock_ids_allocated_by_the_real_os_system_work_pool() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut arm9 = GuestMemorySession::new(4096, 4096);
        arm9.with_pxi_c_api(GuestMemoryDomain::Arm9, || crate::pxi_ffi::pxi_init());
        arm9.initialize_os_lock_pair_with_host_peer(32)
            .expect("concluir handshake OS_InitLock antes de reservar IDs");
        let _boot_binding = bind_platinum_boot_api(&mut arm9);

        let lock_id = os_get_lock_id();
        assert_eq!(lock_id, 0x40);

        let directory = TestDirectory::new();
        let mut save =
            BackupFlashFileSession::open(directory.save_path(), BackupFlashType::Flash2Mbit)
                .expect("abrir arquivo de backup");
        let _card_binding = bind_platinum_card_backup_api(&mut save);

        card_lock_backup(lock_id as u16);
        assert_eq!(
            card_get_current_backup_type(),
            super::CARD_BACKUP_TYPE_NOT_USE
        );
        assert!(card_identify_backup(CARD_BACKUP_TYPE_FLASH_2MBITS) != 0);
        assert_eq!(
            card_get_current_backup_type(),
            CARD_BACKUP_TYPE_FLASH_2MBITS
        );
        card_unlock_backup(lock_id as u16);

        os_release_lock_id(lock_id as u16);
        assert_eq!(os_get_lock_id(), lock_id);
        os_release_lock_id(lock_id as u16);
    }

    #[test]
    fn card_backup_lock_is_reentrant_and_rejects_a_different_owner() {
        let failures_before = platinum_card_backup_api_failure_count();
        let directory = TestDirectory::new();
        let mut session =
            BackupFlashFileSession::open(directory.save_path(), BackupFlashType::Flash4Mbit)
                .expect("abrir backup flash");
        let _binding = bind_platinum_card_backup_api(&mut session);

        card_lock_backup(0x40);
        assert_eq!(
            card_get_current_backup_type(),
            super::CARD_BACKUP_TYPE_NOT_USE
        );
        assert_eq!(card_identify_backup(CARD_BACKUP_TYPE_FLASH_4MBITS), 1);
        card_lock_backup(0x40);
        card_lock_backup(0x41);
        assert_eq!(card_get_result_code(), CARD_RESULT_SUCCESS);
        assert_eq!(
            card_get_current_backup_type(),
            CARD_BACKUP_TYPE_FLASH_4MBITS
        );
        assert!(
            platinum_card_backup_api_failure_count() > failures_before,
            "a falha do segundo owner deve ser contabilizada mesmo com outros testes concorrentes"
        );

        card_unlock_backup(0x40);
        assert_eq!(card_get_result_code(), CARD_RESULT_SUCCESS);
        assert!(card_identify_backup(CARD_BACKUP_TYPE_FLASH_4MBITS) != 0);
        card_unlock_backup(0x40);
        assert_eq!(card_get_result_code(), CARD_RESULT_SUCCESS);
        card_unlock_backup(0x40);
        assert_eq!(card_get_result_code(), CARD_RESULT_SUCCESS);
        assert!(
            platinum_card_backup_api_failure_count().saturating_sub(failures_before) >= 2,
            "a tentativa de unlock sem ownership deve ser contabilizada"
        );
    }

    #[test]
    fn card_backup_exports_fail_closed_without_a_bound_save_session() {
        let failures_before = platinum_card_backup_api_failure_count();
        card_lock_backup(0x40);
        assert_eq!(
            card_get_current_backup_type(),
            super::CARD_BACKUP_TYPE_NOT_USE
        );
        assert_eq!(card_get_result_code(), super::CARD_RESULT_NO_RESPONSE);
        assert_eq!(card_wait_backup_async(), 0);
        card_unlock_backup(0x40);
        assert!(platinum_card_backup_api_failure_count() >= failures_before + 4);
        assert_eq!(card_identify_backup(CARD_BACKUP_TYPE_FLASH_2MBITS), 0);
        assert_eq!(card_get_backup_total_size(), 0);
    }

    #[test]
    fn rejects_invalid_flash_ranges_before_dereferencing_or_persisting_buffers() {
        let directory = TestDirectory::new();
        let path = directory.save_path();
        let mut session = BackupFlashFileSession::open(&path, BackupFlashType::Flash2Mbit)
            .expect("abrir backup flash");
        let _binding = bind_platinum_card_backup_api(&mut session);
        card_lock_backup(0x40);
        assert_eq!(card_identify_backup(CARD_BACKUP_TYPE_FLASH_2MBITS), 1);

        // SAFETY: no pointer is dereferenced because the address range is invalid.
        unsafe {
            card_write_and_verify_flash_async(
                (256 * 1024 - 2) as u32,
                ptr::null(),
                4,
                None,
                ptr::null_mut(),
            );
        }
        assert_eq!(card_get_result_code(), super::CARD_RESULT_INVALID_PARAM);
        assert!(!path.exists());
        card_unlock_backup(0x40);
        assert_eq!(
            card_get_result_code(),
            super::CARD_RESULT_INVALID_PARAM,
            "CARD_UnlockBackup não pode apagar o resultado da operação anterior"
        );
    }
}
