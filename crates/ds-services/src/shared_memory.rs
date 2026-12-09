//! Shared, stable host backing for guest memory maps and Nitro OS arenas.
//!
//! Clones share one physical allocation. Cursor managers and guest address maps
//! can therefore refer to the same bytes without copying RAM or inventing
//! aliases based only on matching guest addresses.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::ptr::NonNull;
use std::sync::{Arc, Mutex};

use crate::aligned_storage::AlignedStorage;

/// Failure to access a shared backing whose lock was poisoned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharedMemoryBackingError {
    /// A previous operation panicked while holding the backing lock.
    Poisoned,
}

impl Display for SharedMemoryBackingError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str("shared memory backing lock is poisoned")
    }
}

impl Error for SharedMemoryBackingError {}

/// Cloneable handle to one aligned allocation or a checked subrange of it.
///
/// The allocation never moves while any clone exists. Safe byte access is
/// serialized by the internal mutex. Native guest code may use the stable
/// pointer only while the owning runtime keeps this handle alive and
/// serializes guest execution with all host-side memory access.
#[derive(Clone)]
pub struct SharedMemoryBacking {
    storage: Arc<Mutex<AlignedStorage>>,
    offset: usize,
    length: usize,
    alignment: usize,
}

impl fmt::Debug for SharedMemoryBacking {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SharedMemoryBacking")
            .field("offset", &self.offset)
            .field("length", &self.length)
            .field("alignment", &self.alignment)
            .finish_non_exhaustive()
    }
}

impl SharedMemoryBacking {
    /// Allocates zeroed shared storage with the requested base alignment.
    #[must_use]
    pub fn try_new(length: usize, alignment: usize) -> Option<Self> {
        if length == 0 || !alignment.is_power_of_two() {
            return None;
        }
        let storage = AlignedStorage::try_new(length, alignment)?;
        Some(Self {
            storage: Arc::new(Mutex::new(storage)),
            offset: 0,
            length,
            alignment,
        })
    }

    /// Allocates aligned shared storage and copies the supplied bytes once.
    #[must_use]
    pub fn from_bytes(bytes: &[u8], alignment: usize) -> Option<Self> {
        let backing = Self::try_new(bytes.len(), alignment)?;
        backing
            .with_bytes_mut(|destination| destination.copy_from_slice(bytes))
            .ok()?;
        Some(backing)
    }

    /// Creates a checked view over a subrange without allocating or copying.
    #[must_use]
    pub fn subrange(&self, offset: usize, length: usize) -> Option<Self> {
        let relative_end = offset.checked_add(length)?;
        if length == 0 || relative_end > self.length {
            return None;
        }
        let absolute_offset = self.offset.checked_add(offset)?;
        let alignment = if offset == 0 {
            self.alignment
        } else {
            self.alignment
                .min(1_usize.checked_shl(offset.trailing_zeros())?)
        };
        Some(Self {
            storage: Arc::clone(&self.storage),
            offset: absolute_offset,
            length,
            alignment,
        })
    }

    /// Number of bytes visible through this handle.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.length
    }

    /// Whether this handle names an empty range.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.length == 0
    }

    /// Guaranteed base alignment for this view.
    #[must_use]
    pub const fn alignment(&self) -> usize {
        self.alignment
    }

    /// Runs a read-only operation while the backing lock is held.
    pub fn with_bytes<R>(
        &self,
        operation: impl FnOnce(&[u8]) -> R,
    ) -> Result<R, SharedMemoryBackingError> {
        let storage = self
            .storage
            .lock()
            .map_err(|_| SharedMemoryBackingError::Poisoned)?;
        let end = self.offset + self.length;
        Ok(operation(&storage.as_slice()[self.offset..end]))
    }

    /// Runs an exclusive operation while the backing lock is held.
    pub fn with_bytes_mut<R>(
        &self,
        operation: impl FnOnce(&mut [u8]) -> R,
    ) -> Result<R, SharedMemoryBackingError> {
        let mut storage = self
            .storage
            .lock()
            .map_err(|_| SharedMemoryBackingError::Poisoned)?;
        let end = self.offset + self.length;
        Ok(operation(&mut storage.as_mut_slice()[self.offset..end]))
    }

    /// Returns the stable native pointer to this view.
    ///
    /// The pointer remains valid while at least one clone of the backing is
    /// alive. Its use is subject to the guest run-token contract: callers must
    /// not access the same bytes concurrently through another API.
    pub fn base_pointer(&self) -> Result<NonNull<u8>, SharedMemoryBackingError> {
        let mut storage = self
            .storage
            .lock()
            .map_err(|_| SharedMemoryBackingError::Poisoned)?;
        // SAFETY: offset is checked when this view is created and the allocation
        // is retained by the Arc. The pointer remains stable after the lock drops.
        let pointer = unsafe { storage.as_mut_slice().as_mut_ptr().add(self.offset) };
        NonNull::new(pointer).ok_or(SharedMemoryBackingError::Poisoned)
    }
}

#[cfg(test)]
mod tests {
    use super::SharedMemoryBacking;

    #[test]
    fn cloned_backings_alias_the_same_bytes() {
        let owner = SharedMemoryBacking::try_new(128, 64).expect("shared backing");
        let clone = owner.clone();
        clone
            .with_bytes_mut(|bytes| bytes[17] = 0xA9)
            .expect("write through clone");
        owner
            .with_bytes(|bytes| assert_eq!(bytes[17], 0xA9))
            .expect("read through owner");
    }

    #[test]
    fn subrange_shares_storage_and_preserves_alignment() {
        let owner = SharedMemoryBacking::try_new(256, 64).expect("shared backing");
        let arena = owner.subrange(32, 96).expect("checked subrange");
        assert_eq!(arena.len(), 96);
        assert_eq!(arena.alignment(), 32);
        arena
            .with_bytes_mut(|bytes| bytes[0] = 0x5A)
            .expect("write subrange");
        owner
            .with_bytes(|bytes| assert_eq!(bytes[32], 0x5A))
            .expect("parent observes shared write");
        assert!(owner.subrange(240, 32).is_none());
    }
}
