//! Nitro OSLockWord storage and atomic spin-lock primitive.
//!
//! The layout matches NitroSDK's ARM9/ARM7 OSLockWord (u32 lockFlag,
//! u16 ownerID, u16 extension). This module does not implement OS_InitLock:
//! the two processors must still initialize the shared lock word in order.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::sync::atomic::{AtomicU16, AtomicU32, Ordering};

/// First lock ID belonging to the ARM9/main processor.
pub const OS_MAINP_LOCK_ID_START: u16 = 0x40;
/// Last dynamically allocatable ARM9/main lock ID.
pub const OS_MAINP_LOCK_ID_END: u16 = 0x6F;
/// Reserved ARM9/main debug lock ID.
pub const OS_MAINP_DBG_LOCK_ID: u16 = 0x70;
/// System lock ID belonging to the ARM9/main processor.
pub const OS_MAINP_SYSTEM_LOCK_ID: u16 = 0x7F;
/// First lock ID belonging to the ARM7/sub processor.
pub const OS_SUBP_LOCK_ID_START: u16 = 0x80;
/// Last dynamically allocatable ARM7/sub lock ID.
pub const OS_SUBP_LOCK_ID_END: u16 = 0xAF;
/// Reserved ARM7/sub debug lock ID.
pub const OS_SUBP_DBG_LOCK_ID: u16 = 0xB0;
/// System lock ID belonging to the ARM7/sub processor.
pub const OS_SUBP_SYSTEM_LOCK_ID: u16 = 0xBF;

/// Nitro result returned when a lock word is successfully acquired.
pub const OS_LOCK_SUCCESS: i32 = 0;
/// Nitro result returned when an unlock is attempted by a non-owner.
pub const OS_UNLOCK_ERROR: i32 = -2;
/// Nitro result used for an invalid lock ID.
pub const OS_LOCK_ID_ERROR: i32 = -3;

/// Errors from the host-safe OSLockWord primitive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsLockError {
    /// The lock ID is not part of the owning processor's lock-ID range.
    InvalidLockId(u16),
    /// A lock did not become available within the caller's bounded retry policy.
    WaitLimitExceeded {
        /// ID that the caller was trying to acquire.
        lock_id: u16,
        /// Last non-zero value returned by the atomic swap.
        observed_lock_flag: u32,
        /// Number of attempts made.
        attempts: u32,
    },
    /// The word is held by a different lock ID.
    NotOwner {
        /// Lock ID attempting to release the word.
        requested: u16,
        /// Current owner ID stored in the word.
        owner: u16,
    },
    /// All dynamically allocatable lock IDs are currently reserved.
    NoFreeLockId,
    /// A release targeted a reserved or out-of-range dynamic lock ID.
    InvalidReleaseId(u16),
}

impl Display for OsLockError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLockId(id) => write!(formatter, "Nitro lock ID {id:#06x} is invalid"),
            Self::WaitLimitExceeded {
                lock_id,
                observed_lock_flag,
                attempts,
            } => write!(
                formatter,
                "lock {lock_id:#06x} remained busy after {attempts} attempts (flag {observed_lock_flag:#010x})"
            ),
            Self::NotOwner { requested, owner } => write!(
                formatter,
                "lock {requested:#06x} cannot release OSLockWord owned by {owner:#06x}"
            ),
            Self::NoFreeLockId => formatter.write_str("não há IDs Nitro de lock livres"),
            Self::InvalidReleaseId(id) => {
                write!(
                    formatter,
                    "ID {id:#06x} não pode ser devolvido ao pool dinâmico"
                )
            }
        }
    }
}

impl Error for OsLockError {}

/// C ABI measurements for the Nitro OSLockWord wire structure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OsLockWordLayout {
    /// Total structure size in bytes.
    pub size: usize,
    /// Structure alignment in bytes.
    pub alignment: usize,
    /// Byte offset of lockFlag.
    pub lock_flag_offset: usize,
    /// Byte offset of ownerID.
    pub owner_id_offset: usize,
    /// Byte offset of extension.
    pub extension_offset: usize,
}

/// Snapshot of the wire fields in one Nitro OSLockWord.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OsLockWordSnapshot {
    /// Previous lock ID stored by MI_SwapWord; zero means free.
    pub lock_flag: u32,
    /// Lock ID that most recently acquired the word.
    pub owner_id: u16,
    /// Processor-to-processor initialization extension field.
    pub extension: u16,
}

/// Nitro-compatible shared lock word with atomic host access.
///
/// The fields intentionally retain the SDK's C ABI layout. Atomic storage
/// prevents Rust data races when ARM9/ARM7 host services access the same
/// backing from different host threads.
#[repr(C)]
pub struct OsLockWord {
    lock_flag: AtomicU32,
    owner_id: AtomicU16,
    extension: AtomicU16,
}

impl Default for OsLockWord {
    fn default() -> Self {
        Self::new()
    }
}

impl OsLockWord {
    /// Returns the exact C wire layout, including all field offsets.
    #[must_use]
    pub const fn layout() -> OsLockWordLayout {
        OsLockWordLayout {
            size: std::mem::size_of::<Self>(),
            alignment: std::mem::align_of::<Self>(),
            lock_flag_offset: std::mem::offset_of!(Self, lock_flag),
            owner_id_offset: std::mem::offset_of!(Self, owner_id),
            extension_offset: std::mem::offset_of!(Self, extension),
        }
    }

    /// Creates a free, unowned word with an empty extension.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            lock_flag: AtomicU32::new(0),
            owner_id: AtomicU16::new(0),
            extension: AtomicU16::new(0),
        }
    }

    /// Reads all fields with acquire ordering for peer inspection.
    #[must_use]
    pub fn snapshot(&self) -> OsLockWordSnapshot {
        OsLockWordSnapshot {
            lock_flag: self.lock_flag.load(Ordering::Acquire),
            owner_id: self.owner_id.load(Ordering::Acquire),
            extension: self.extension.load(Ordering::Acquire),
        }
    }

    /// Reads one aligned little-endian guest access from this 8-byte lock word.
    ///
    /// Supported widths are 1, 2, and 4 bytes. This exposes the same atomic
    /// fields used by the host lock service to the guest memory bus.
    pub fn read_guest_bytes(&self, offset: usize, destination: &mut [u8]) -> bool {
        if !guest_access_is_valid(offset, destination.len()) {
            return false;
        }
        let snapshot = self.snapshot();
        let mut bytes = [0_u8; 8];
        bytes[0..4].copy_from_slice(&snapshot.lock_flag.to_le_bytes());
        bytes[4..6].copy_from_slice(&snapshot.owner_id.to_le_bytes());
        bytes[6..8].copy_from_slice(&snapshot.extension.to_le_bytes());
        destination.copy_from_slice(&bytes[offset..offset + destination.len()]);
        true
    }

    /// Applies one aligned little-endian guest write to this lock word.
    ///
    /// The game and host peer share the single DS run token while accessing
    /// SystemWork, so the three field stores cannot race an executing guest.
    pub fn write_guest_bytes(&self, offset: usize, source: &[u8]) -> bool {
        if !guest_access_is_valid(offset, source.len()) {
            return false;
        }
        let snapshot = self.snapshot();
        let mut bytes = [0_u8; 8];
        bytes[0..4].copy_from_slice(&snapshot.lock_flag.to_le_bytes());
        bytes[4..6].copy_from_slice(&snapshot.owner_id.to_le_bytes());
        bytes[6..8].copy_from_slice(&snapshot.extension.to_le_bytes());
        bytes[offset..offset + source.len()].copy_from_slice(source);
        self.lock_flag.store(
            u32::from_le_bytes(bytes[0..4].try_into().unwrap()),
            Ordering::Release,
        );
        self.owner_id.store(
            u16::from_le_bytes(bytes[4..6].try_into().unwrap()),
            Ordering::Release,
        );
        self.extension.store(
            u16::from_le_bytes(bytes[6..8].try_into().unwrap()),
            Ordering::Release,
        );
        true
    }

    /// Performs the Nitro MI_SwapWord-based try-lock operation.
    ///
    /// Returns zero on success, otherwise the previous non-zero lock flag.
    /// The control callback runs after the atomic swap succeeds and before
    /// ownerID is published, matching OSi_DoTryLockByWord.
    pub fn try_lock_by_word(
        &self,
        lock_id: u16,
        control: impl FnOnce(),
    ) -> Result<i32, OsLockError> {
        validate_lock_id(lock_id)?;
        let previous = self.lock_flag.swap(u32::from(lock_id), Ordering::AcqRel);
        if previous == 0 {
            control();
            self.owner_id.store(lock_id, Ordering::Release);
            Ok(OS_LOCK_SUCCESS)
        } else {
            Ok(previous as i32)
        }
    }

    /// Waits cooperatively for a Nitro lock word without an unbounded host spin.
    ///
    /// The service callback is the explicit yield point where the runtime may
    /// advance the peer processor, wake waiters or run another scheduled task.
    /// `attempt_limit` is a host watchdog, not an extra Nitro lock state.
    pub fn lock_by_word_with_service(
        &self,
        lock_id: u16,
        attempt_limit: u32,
        mut service: impl FnMut(),
    ) -> Result<(), OsLockError> {
        validate_lock_id(lock_id)?;
        let mut observed_lock_flag = 0;
        for attempt in 0..attempt_limit {
            let previous = self.try_lock_by_word(lock_id, || {})?;
            if previous == OS_LOCK_SUCCESS {
                return Ok(());
            }
            observed_lock_flag = previous as u32;
            service();
            if attempt + 1 == attempt_limit {
                return Err(OsLockError::WaitLimitExceeded {
                    lock_id,
                    observed_lock_flag,
                    attempts: attempt_limit,
                });
            }
        }
        Err(OsLockError::WaitLimitExceeded {
            lock_id,
            observed_lock_flag,
            attempts: 0,
        })
    }

    /// Releases a word only when ownerID matches the requesting lock ID.
    ///
    /// The order follows OSi_DoUnlockByWord: clear ownerID, invoke the control
    /// callback, then publish lockFlag=0. Interrupt masking remains a runtime
    /// responsibility and is not silently simulated by this storage primitive.
    pub fn unlock_by_word(&self, lock_id: u16, control: impl FnOnce()) -> Result<(), OsLockError> {
        validate_lock_id(lock_id)?;
        let owner = self.owner_id.load(Ordering::Acquire);
        if owner != lock_id {
            return Err(OsLockError::NotOwner {
                requested: lock_id,
                owner,
            });
        }

        self.owner_id.store(0, Ordering::Release);
        control();
        self.lock_flag.store(0, Ordering::Release);
        Ok(())
    }

    /// Resets only lockFlag before the ARM9 half of OS_InitLock.
    ///
    /// NitroSDK writes lockFlag=0 before acquiring the temporary system lock;
    /// ownerID and extension are left for the ARM7/ARM9 handshake.
    pub fn prepare_arm9_init_lock(&self) {
        self.lock_flag.store(0, Ordering::Release);
    }

    /// Clears all three fields like MI_CpuClear32 over a shared lock word.
    ///
    /// Only use this before guest code can acquire the lock.
    pub fn clear_for_os_init(&self) {
        self.lock_flag.store(0, Ordering::Release);
        self.owner_id.store(0, Ordering::Release);
        self.extension.store(0, Ordering::Release);
    }

    /// Reads ownerID, matching OS_ReadOwnerOfLockWord.
    #[must_use]
    pub fn read_owner(&self) -> u16 {
        self.owner_id.load(Ordering::Acquire)
    }

    /// Reads the processor initialization extension field.
    #[must_use]
    pub fn extension(&self) -> u16 {
        self.extension.load(Ordering::Acquire)
    }

    /// Publishes the extension field from the peer processor service.
    ///
    /// This is deliberately explicit: OS_InitLock's ARM7 half owns this field.
    pub fn set_extension_from_peer(&self, extension: u16) {
        self.extension.store(extension, Ordering::Release);
    }

    /// Whether the ARM9 side can pass the first extension handshake check.
    #[must_use]
    pub fn arm9_init_extension_ready(&self) -> bool {
        self.extension.load(Ordering::Acquire) == 0
    }

    /// Whether the ARM7 side can observe the ARM9 system lock acquisition.
    #[must_use]
    pub fn arm7_can_finish_init(&self) -> bool {
        self.owner_id.load(Ordering::Acquire) == OS_MAINP_SYSTEM_LOCK_ID
    }
}

fn guest_access_is_valid(offset: usize, length: usize) -> bool {
    matches!(length, 1 | 2 | 4)
        && offset % length == 0
        && offset.checked_add(length).is_some_and(|end| end <= 8)
}

fn validate_lock_id(lock_id: u16) -> Result<(), OsLockError> {
    if !(OS_MAINP_LOCK_ID_START..=OS_MAINP_SYSTEM_LOCK_ID).contains(&lock_id)
        && !(OS_SUBP_LOCK_ID_START..=OS_SUBP_SYSTEM_LOCK_ID).contains(&lock_id)
    {
        return Err(OsLockError::InvalidLockId(lock_id));
    }
    Ok(())
}

/// Processor namespace used by the dynamic Nitro lock-ID allocator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsLockProcessor {
    /// ARM9/main lock-ID range (0x40..0x6F).
    Arm9,
    /// ARM7/sub lock-ID range (0x80..0xAF).
    Arm7,
}

impl OsLockProcessor {
    const fn first_id(self) -> u16 {
        match self {
            Self::Arm9 => OS_MAINP_LOCK_ID_START,
            Self::Arm7 => OS_SUBP_LOCK_ID_START,
        }
    }
}

/// Atomic host representation of the two lock-ID bitmap words in OSSystemWork.
///
/// Nitro initializes these masks to 0xFFFFFFFF and 0xFFFF0000. The leading
/// set bit is the next free dynamic ID. Debug and system IDs remain reserved.
pub struct OsLockIdPool {
    processor: OsLockProcessor,
    masks: [AtomicU32; 2],
}

impl OsLockIdPool {
    /// Creates a pool with the two initial Nitro masks.
    #[must_use]
    pub const fn new(processor: OsLockProcessor) -> Self {
        Self {
            processor,
            masks: [AtomicU32::new(0xFFFF_FFFF), AtomicU32::new(0xFFFF_0000)],
        }
    }

    /// Atomically reserves the first free ID in the pool's backing words.
    pub fn get_lock_id(&self) -> Result<u16, OsLockError> {
        Self::get_lock_id_from_masks(self.processor, &self.masks)
    }

    /// Releases one dynamic ID in the pool's backing words.
    pub fn release_lock_id(&self, lock_id: u16) -> Result<(), OsLockError> {
        Self::release_lock_id_in_masks(self.processor, &self.masks, lock_id)
    }

    /// Returns the two masks in the same word order stored in OSSystemWork.
    #[must_use]
    pub fn masks(&self) -> [u32; 2] {
        Self::read_masks(&self.masks)
    }

    /// Returns whether the specified dynamic ID is currently available.
    pub fn is_available(&self, lock_id: u16) -> Result<bool, OsLockError> {
        Self::is_available_in_masks(self.processor, &self.masks, lock_id)
    }

    /// Resets one pair of shared OSSystemWork mask words to Nitro's initial values.
    pub fn initialize_mask_words(masks: &[AtomicU32; 2]) {
        masks[0].store(0xFFFF_FFFF, Ordering::Release);
        masks[1].store(0xFFFF_0000, Ordering::Release);
    }

    /// Atomically reserves the first free lock ID in externally owned shared words.
    ///
    /// The caller must supply the exact two ARM9 or ARM7 words in shared
    /// OSSystemWork memory; this function never copies them into a private pool.
    pub fn get_lock_id_from_masks(
        processor: OsLockProcessor,
        masks: &[AtomicU32; 2],
    ) -> Result<u16, OsLockError> {
        for (word_index, mask) in masks.iter().enumerate() {
            loop {
                let current = mask.load(Ordering::Acquire);
                let bit_index = current.leading_zeros();
                if bit_index == 32 {
                    break;
                }
                let bit = 1_u32 << (31 - bit_index);
                match mask.compare_exchange_weak(
                    current,
                    current & !bit,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                ) {
                    Ok(_) => {
                        let offset = u16::try_from(word_index * 32 + bit_index as usize)
                            .expect("bitmap offset is at most 63");
                        return Ok(processor.first_id() + offset);
                    }
                    Err(_) => continue,
                }
            }
        }
        Err(OsLockError::NoFreeLockId)
    }

    /// Returns one dynamic lock ID to externally owned shared OSSystemWork words.
    pub fn release_lock_id_in_masks(
        processor: OsLockProcessor,
        masks: &[AtomicU32; 2],
        lock_id: u16,
    ) -> Result<(), OsLockError> {
        let first = processor.first_id();
        let dynamic_end = first + 0x2F;
        if !(first..=dynamic_end).contains(&lock_id) {
            return Err(OsLockError::InvalidReleaseId(lock_id));
        }

        let offset = usize::from(lock_id - first);
        let word_index = offset / 32;
        let bit_index = offset % 32;
        let bit = 1_u32 << (31 - bit_index);
        masks[word_index].fetch_or(bit, Ordering::Release);
        Ok(())
    }

    /// Reads both externally owned shared OSSystemWork mask words.
    #[must_use]
    pub fn read_masks(masks: &[AtomicU32; 2]) -> [u32; 2] {
        [
            masks[0].load(Ordering::Acquire),
            masks[1].load(Ordering::Acquire),
        ]
    }

    /// Checks availability in externally owned shared OSSystemWork words.
    pub fn is_available_in_masks(
        processor: OsLockProcessor,
        masks: &[AtomicU32; 2],
        lock_id: u16,
    ) -> Result<bool, OsLockError> {
        let first = processor.first_id();
        let dynamic_end = first + 0x2F;
        if !(first..=dynamic_end).contains(&lock_id) {
            return Err(OsLockError::InvalidLockId(lock_id));
        }

        let offset = usize::from(lock_id - first);
        let word_index = offset / 32;
        let bit_index = offset % 32;
        let bit = 1_u32 << (31 - bit_index);
        Ok((masks[word_index].load(Ordering::Acquire) & bit) != 0)
    }
}

#[cfg(test)]
mod tests {
    use std::mem::{align_of, offset_of, size_of};

    use super::{
        OS_LOCK_SUCCESS, OS_MAINP_LOCK_ID_START, OS_MAINP_SYSTEM_LOCK_ID, OS_SUBP_LOCK_ID_START,
        OS_SUBP_SYSTEM_LOCK_ID, OsLockError, OsLockIdPool, OsLockProcessor, OsLockWord,
    };

    #[test]
    fn os_lock_word_keeps_the_exact_nitro_wire_layout() {
        assert_eq!(size_of::<OsLockWord>(), 8);
        assert_eq!(align_of::<OsLockWord>(), 4);
        assert_eq!(offset_of!(OsLockWord, lock_flag), 0);
        assert_eq!(offset_of!(OsLockWord, owner_id), 4);
        assert_eq!(offset_of!(OsLockWord, extension), 6);
        assert_eq!(
            OsLockWord::new().snapshot(),
            super::OsLockWordSnapshot {
                lock_flag: 0,
                owner_id: 0,
                extension: 0,
            }
        );
    }

    #[test]
    fn try_lock_uses_atomic_swap_and_publishes_owner_only_on_success() {
        let word = OsLockWord::new();
        let mut control_called = false;

        assert_eq!(
            word.try_lock_by_word(OS_MAINP_LOCK_ID_START, || control_called = true),
            Ok(OS_LOCK_SUCCESS)
        );
        assert!(control_called);
        assert_eq!(word.read_owner(), OS_MAINP_LOCK_ID_START);
        assert_eq!(word.snapshot().lock_flag, u32::from(OS_MAINP_LOCK_ID_START));

        let mut second_control_called = false;
        assert_eq!(
            word.try_lock_by_word(OS_MAINP_LOCK_ID_START + 1, || second_control_called = true),
            Ok(i32::from(OS_MAINP_LOCK_ID_START))
        );
        assert!(!second_control_called);
        assert_eq!(word.read_owner(), OS_MAINP_LOCK_ID_START);
    }

    #[test]
    fn unlock_rejects_a_non_owner_and_preserves_the_word() {
        let word = OsLockWord::new();
        word.try_lock_by_word(OS_MAINP_LOCK_ID_START, || {})
            .unwrap();

        assert_eq!(
            word.unlock_by_word(OS_MAINP_LOCK_ID_START + 1, || {}),
            Err(OsLockError::NotOwner {
                requested: OS_MAINP_LOCK_ID_START + 1,
                owner: OS_MAINP_LOCK_ID_START,
            })
        );
        assert_eq!(word.read_owner(), OS_MAINP_LOCK_ID_START);
        assert_eq!(word.snapshot().lock_flag, u32::from(OS_MAINP_LOCK_ID_START));
    }

    #[test]
    fn unlock_publishes_owner_clear_before_control_then_releases_flag() {
        let word = OsLockWord::new();
        word.try_lock_by_word(OS_MAINP_LOCK_ID_START, || {})
            .unwrap();

        word.unlock_by_word(OS_MAINP_LOCK_ID_START, || {
            assert_eq!(word.read_owner(), 0);
            assert_eq!(word.snapshot().lock_flag, u32::from(OS_MAINP_LOCK_ID_START));
        })
        .unwrap();

        assert_eq!(word.read_owner(), 0);
        assert_eq!(word.snapshot().lock_flag, 0);
    }

    #[test]
    fn bounded_lock_service_can_run_a_peer_that_releases_the_word() {
        let word = OsLockWord::new();
        word.try_lock_by_word(OS_MAINP_LOCK_ID_START, || {})
            .unwrap();

        let mut service_calls = 0;
        word.lock_by_word_with_service(OS_MAINP_SYSTEM_LOCK_ID, 3, || {
            service_calls += 1;
            if service_calls == 2 {
                word.unlock_by_word(OS_MAINP_LOCK_ID_START, || {}).unwrap();
            }
        })
        .unwrap();

        assert_eq!(service_calls, 2);
        assert_eq!(word.read_owner(), OS_MAINP_SYSTEM_LOCK_ID);
    }

    #[test]
    fn bounded_lock_service_times_out_instead_of_hanging_the_host() {
        let word = OsLockWord::new();
        word.try_lock_by_word(OS_MAINP_LOCK_ID_START, || {})
            .unwrap();

        assert_eq!(
            word.lock_by_word_with_service(OS_MAINP_SYSTEM_LOCK_ID, 2, || {}),
            Err(OsLockError::WaitLimitExceeded {
                lock_id: OS_MAINP_SYSTEM_LOCK_ID,
                observed_lock_flag: u32::from(OS_MAINP_SYSTEM_LOCK_ID),
                attempts: 2,
            })
        );
    }

    #[test]
    fn validates_arm9_lock_id_range() {
        let word = OsLockWord::new();
        assert_eq!(
            word.try_lock_by_word(0, || {}),
            Err(OsLockError::InvalidLockId(0))
        );
        assert_eq!(
            word.try_lock_by_word(OS_SUBP_SYSTEM_LOCK_ID + 1, || {}),
            Err(OsLockError::InvalidLockId(OS_SUBP_SYSTEM_LOCK_ID + 1))
        );
    }

    #[test]
    fn lock_id_pool_uses_the_exact_nitro_masks_and_clz_allocation_order() {
        let pool = OsLockIdPool::new(OsLockProcessor::Arm9);
        assert_eq!(pool.masks(), [0xFFFF_FFFF, 0xFFFF_0000]);

        let first = pool.get_lock_id().unwrap();
        let second = pool.get_lock_id().unwrap();
        assert_eq!(first, OS_MAINP_LOCK_ID_START);
        assert_eq!(second, OS_MAINP_LOCK_ID_START + 1);
        assert!(!pool.is_available(first).unwrap());

        let mut allocated = vec![first, second];
        while let Ok(id) = pool.get_lock_id() {
            allocated.push(id);
        }
        assert_eq!(allocated.len(), 48);
        assert_eq!(allocated[31], 0x5F);
        assert_eq!(allocated[32], 0x60);
        assert_eq!(allocated[47], 0x6F);
        assert_eq!(pool.masks(), [0, 0]);

        pool.release_lock_id(first).unwrap();
        assert!(pool.is_available(first).unwrap());
        assert_eq!(pool.get_lock_id().unwrap(), first);
        assert_eq!(
            pool.release_lock_id(OS_MAINP_SYSTEM_LOCK_ID),
            Err(OsLockError::InvalidReleaseId(OS_MAINP_SYSTEM_LOCK_ID))
        );
    }

    #[test]
    fn arm7_lock_id_pool_uses_its_own_range_and_reserves_debug_and_system_ids() {
        let pool = OsLockIdPool::new(OsLockProcessor::Arm7);
        assert_eq!(pool.get_lock_id().unwrap(), OS_SUBP_LOCK_ID_START);
        for _ in 1..48 {
            pool.get_lock_id().unwrap();
        }
        assert_eq!(
            pool.release_lock_id(OS_SUBP_SYSTEM_LOCK_ID),
            Err(OsLockError::InvalidReleaseId(OS_SUBP_SYSTEM_LOCK_ID))
        );
        assert_eq!(pool.get_lock_id(), Err(OsLockError::NoFreeLockId));
    }

    #[test]
    fn lock_word_accepts_valid_arm7_owner_ids_for_shared_word_operations() {
        let word = OsLockWord::new();
        assert_eq!(word.try_lock_by_word(OS_SUBP_LOCK_ID_START, || {}), Ok(0));
        assert_eq!(word.read_owner(), OS_SUBP_LOCK_ID_START);
        word.unlock_by_word(OS_SUBP_LOCK_ID_START, || {}).unwrap();
        assert_eq!(word.read_owner(), 0);
    }

    #[test]
    fn extension_and_owner_predicates_expose_the_cross_processor_lock_handshake() {
        let word = OsLockWord::new();
        assert!(word.arm9_init_extension_ready());
        assert!(!word.arm7_can_finish_init());

        word.set_extension_from_peer(0x00BF);
        assert!(!word.arm9_init_extension_ready());
        word.set_extension_from_peer(0);
        assert!(word.arm9_init_extension_ready());

        word.try_lock_by_word(OS_MAINP_SYSTEM_LOCK_ID, || {})
            .unwrap();
        assert!(word.arm7_can_finish_init());
    }
}
