//! Backing guest compartilhável, alinhado e com endereço host estável.
//!
//! O handle mantém uma única alocação Arc-backed que também pode ser entregue
//! ao OsArenaManager. Leituras e escritas seguras usam closures bloqueadas;
//! ponteiros crus seguem o contrato exclusivo do guest run-token.

use arkeon_ds_services::{SharedMemoryBacking, SharedMemoryBackingError};

#[derive(Debug, Clone)]
pub(crate) struct GuestMemoryStorage {
    backing: SharedMemoryBacking,
}

impl GuestMemoryStorage {
    /// Aloca bytes zerados com endereço base alinhado.
    pub(crate) fn try_new(size: usize) -> Option<Self> {
        Some(Self {
            backing: SharedMemoryBacking::try_new(size, 64)?,
        })
    }

    /// Copia um vetor para um backing compartilhável alinhado.
    pub(crate) fn from_vec(bytes: Vec<u8>) -> Option<Self> {
        Some(Self {
            backing: SharedMemoryBacking::from_bytes(&bytes, 64)?,
        })
    }

    /// Cria um wrapper guest sobre um backing compartilhado já existente.
    pub(crate) fn from_shared(backing: SharedMemoryBacking) -> Option<Self> {
        (!backing.is_empty()).then_some(Self { backing })
    }

    /// Fatia imutável acessada enquanto o lock do armazenamento está retido.
    pub(crate) fn with_bytes<R>(
        &self,
        operation: impl FnOnce(&[u8]) -> R,
    ) -> Result<R, SharedMemoryBackingError> {
        self.backing.with_bytes(operation)
    }

    /// Fatia mutável acessada enquanto o lock do armazenamento está retido.
    pub(crate) fn with_bytes_mut<R>(
        &self,
        operation: impl FnOnce(&mut [u8]) -> R,
    ) -> Result<R, SharedMemoryBackingError> {
        self.backing.with_bytes_mut(operation)
    }

    /// Ponteiro base estável; uso externo exige o guest run-token.
    pub(crate) fn as_mut_ptr(&self) -> Result<*mut u8, SharedMemoryBackingError> {
        self.backing.base_pointer().map(|pointer| pointer.as_ptr())
    }

    /// Tamanho exato do backing.
    pub(crate) const fn len(&self) -> usize {
        self.backing.len()
    }

    /// Handle clonável para compartilhar exatamente os mesmos bytes.
    pub(crate) fn shared_backing(&self) -> SharedMemoryBacking {
        self.backing.clone()
    }

    /// Copia os bytes para a API de retorno de propriedade do mapa.
    pub(crate) fn to_vec(&self) -> Option<Vec<u8>> {
        self.with_bytes(<[u8]>::to_vec).ok()
    }

    #[cfg(test)]
    pub(crate) fn address(&self) -> usize {
        self.as_mut_ptr()
            .expect("shared guest memory backing lock")
            as usize
    }

    #[cfg(test)]
    pub(crate) const fn alignment(&self) -> usize {
        self.backing.alignment()
    }
}

#[cfg(test)]
mod tests {
    use super::GuestMemoryStorage;

    #[test]
    fn storage_is_zeroed_aligned_and_exact_sized() {
        let storage = GuestMemoryStorage::try_new(37).expect("alocar backing");
        assert_eq!(storage.len(), 37);
        assert_eq!(storage.address() % storage.alignment(), 0);
        storage
            .with_bytes(|bytes| assert_eq!(bytes, &[0; 37]))
            .expect("read storage");
    }

    #[test]
    fn vector_conversion_preserves_bytes_in_aligned_storage() {
        let storage = GuestMemoryStorage::from_vec(vec![0x5A; 19]).expect("converter backing");
        assert_eq!(storage.to_vec(), Some(vec![0x5A; 19]));
        assert_eq!(storage.address() % storage.alignment(), 0);
    }

    #[test]
    fn cloned_storage_handles_share_the_same_allocation() {
        let storage = GuestMemoryStorage::try_new(64).expect("alocar backing");
        let shared = storage.shared_backing();
        shared
            .with_bytes_mut(|bytes| bytes[9] = 0xC3)
            .expect("write shared clone");
        storage
            .with_bytes(|bytes| assert_eq!(bytes[9], 0xC3))
            .expect("read original handle");
    }
}
