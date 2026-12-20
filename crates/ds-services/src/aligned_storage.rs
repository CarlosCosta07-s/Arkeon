//! Stable, explicitly aligned storage for host memory arenas.
//!
//! Unsafe allocation and slice construction are confined to this private module.
//! The public memory service never exposes a raw pointer from this storage.

use std::alloc::{Layout, alloc_zeroed, dealloc};
use std::ptr::NonNull;

/// Owns a zero-initialized byte region with a stable address and exact alignment.
#[derive(Debug)]
pub(crate) struct AlignedStorage {
    pointer: NonNull<u8>,
    layout: Layout,
}

impl Clone for AlignedStorage {
    fn clone(&self) -> Self {
        let mut cloned = Self::try_new(self.capacity(), self.alignment())
            .expect("clonar backing alinhado requer uma alocação válida");
        cloned.as_mut_slice().copy_from_slice(self.as_slice());
        cloned
    }
}

// SAFETY: AlignedStorage uniquely owns its allocation. Moving the owner between
// threads does not move the allocation; shared access is serialized by the
// OsArenaManager's mutex when the backing is shared.
unsafe impl Send for AlignedStorage {}

impl AlignedStorage {
    /// Allocates a byte region or returns None if its layout/allocation is invalid.
    pub(crate) fn try_new(size: usize, alignment: usize) -> Option<Self> {
        let layout = Layout::from_size_align(size, alignment).ok()?;
        // SAFETY: layout is non-zero (callers reject zero capacity) and valid.
        // The returned allocation is owned exclusively by this value.
        let pointer = NonNull::new(unsafe { alloc_zeroed(layout) })?;
        Some(Self { pointer, layout })
    }

    /// Borrows the entire initialized region.
    pub(crate) fn as_slice(&self) -> &[u8] {
        // SAFETY: pointer was allocated for layout.size() bytes and zeroed.
        // The shared borrow prevents mutation through this owner.
        unsafe { std::slice::from_raw_parts(self.pointer.as_ptr(), self.layout.size()) }
    }

    /// Mutably borrows the entire initialized region.
    pub(crate) fn as_mut_slice(&mut self) -> &mut [u8] {
        // SAFETY: pointer was allocated for layout.size() bytes and zeroed.
        // The exclusive borrow guarantees unique mutable access through this owner.
        unsafe { std::slice::from_raw_parts_mut(self.pointer.as_ptr(), self.layout.size()) }
    }

    /// Returns the stable mutable base pointer while this storage is exclusively borrowed.
    pub(crate) const fn as_mut_ptr(&mut self) -> *mut u8 {
        self.pointer.as_ptr()
    }

    /// Returns the number of bytes in the region.
    pub(crate) const fn capacity(&self) -> usize {
        self.layout.size()
    }

    /// Returns the alignment guaranteed for the allocation's base address.
    pub(crate) const fn alignment(&self) -> usize {
        self.layout.align()
    }

    /// Returns the allocation's base address for internal invariant tests.
    #[cfg(test)]
    pub(crate) fn address(&self) -> usize {
        self.pointer.as_ptr() as usize
    }
}

impl Drop for AlignedStorage {
    fn drop(&mut self) {
        // SAFETY: pointer was produced by alloc_zeroed with this exact layout
        // and is deallocated exactly once when its owner is dropped.
        unsafe { dealloc(self.pointer.as_ptr(), self.layout) };
    }
}
