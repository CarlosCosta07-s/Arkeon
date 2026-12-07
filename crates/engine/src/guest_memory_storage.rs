//! Backing de bytes guest com endereço host estável e alinhamento explícito.
//!
//! A alocação e a construção das fatias são confinadas a este módulo. O mapa
//! mantém a propriedade exclusiva do armazenamento; ponteiros crus só são
//! expostos pelo resolvedor de baixo nível com contrato de sessão/run-token.

use std::alloc::{Layout, alloc_zeroed, dealloc};
use std::ptr::NonNull;

const GUEST_MEMORY_ALIGNMENT: usize = 64;

#[derive(Debug)]
pub(crate) struct GuestMemoryStorage {
    pointer: NonNull<u8>,
    layout: Layout,
}

// SAFETY: o tipo possui exclusivamente a alocação. Movê-lo entre threads não
// move os bytes; acesso compartilhado/mutável continua sujeito ao proprietário.
unsafe impl Send for GuestMemoryStorage {}

impl GuestMemoryStorage {
    /// Aloca bytes zerados com endereço base alinhado.
    pub(crate) fn try_new(size: usize) -> Option<Self> {
        if size == 0 {
            return None;
        }

        let layout = Layout::from_size_align(size, GUEST_MEMORY_ALIGNMENT).ok()?;
        // SAFETY: layout tem tamanho positivo e alinhamento potência de dois.
        // A alocação é possuída exclusivamente pelo valor retornado.
        let pointer = NonNull::new(unsafe { alloc_zeroed(layout) })?;
        Some(Self { pointer, layout })
    }

    /// Copia um vetor para um backing alinhado.
    pub(crate) fn from_vec(bytes: Vec<u8>) -> Option<Self> {
        if bytes.is_empty() {
            return None;
        }
        let mut storage = Self::try_new(bytes.len())?;
        storage.as_mut_slice().copy_from_slice(&bytes);
        Some(storage)
    }

    /// Fatia imutável de todos os bytes inicializados.
    pub(crate) fn as_slice(&self) -> &[u8] {
        // SAFETY: o ponteiro possui layout.size() bytes inicializados e vivos.
        // O empréstimo compartilhado não permite mutação pelo proprietário.
        unsafe { std::slice::from_raw_parts(self.pointer.as_ptr(), self.layout.size()) }
    }

    /// Fatia mutável exclusiva de todos os bytes.
    pub(crate) fn as_mut_slice(&mut self) -> &mut [u8] {
        // SAFETY: o ponteiro possui layout.size() bytes e &mut self garante
        // exclusividade deste acesso através do proprietário.
        unsafe { std::slice::from_raw_parts_mut(self.pointer.as_ptr(), self.layout.size()) }
    }

    /// Ponteiro base; sua utilização exige o contrato do GuestMemoryMap.
    pub(crate) fn as_mut_ptr(&mut self) -> *mut u8 {
        self.pointer.as_ptr()
    }

    /// Tamanho exato do backing.
    pub(crate) const fn len(&self) -> usize {
        self.layout.size()
    }

    /// Informa se o backing está vazio.
    pub(crate) const fn is_empty(&self) -> bool {
        self.layout.size() == 0
    }

    /// Copia os bytes para o formato de propriedade pública do mapa.
    pub(crate) fn to_vec(&self) -> Vec<u8> {
        self.as_slice().to_vec()
    }

    #[cfg(test)]
    pub(crate) fn address(&self) -> usize {
        self.pointer.as_ptr() as usize
    }

    #[cfg(test)]
    pub(crate) const fn alignment(&self) -> usize {
        self.layout.align()
    }
}

impl Drop for GuestMemoryStorage {
    fn drop(&mut self) {
        // SAFETY: pointer foi criado com alloc_zeroed usando este layout exato
        // e é liberado uma única vez pelo proprietário.
        unsafe { dealloc(self.pointer.as_ptr(), self.layout) };
    }
}

#[cfg(test)]
mod tests {
    use super::GuestMemoryStorage;

    #[test]
    fn storage_is_zeroed_aligned_and_exact_sized() {
        let storage = GuestMemoryStorage::try_new(37).expect("alocar backing");
        assert_eq!(storage.len(), 37);
        assert!(!storage.is_empty());
        assert_eq!(storage.address() % storage.alignment(), 0);
        assert_eq!(storage.as_slice(), &[0; 37]);
    }

    #[test]
    fn vector_conversion_preserves_bytes_in_aligned_storage() {
        let storage = GuestMemoryStorage::from_vec(vec![0x5A; 19]).expect("converter vetor");
        assert_eq!(storage.to_vec(), vec![0x5A; 19]);
        assert_eq!(storage.address() % storage.alignment(), 0);
    }
}
