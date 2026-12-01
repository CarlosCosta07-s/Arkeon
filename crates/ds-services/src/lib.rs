//! Serviços hospedeiros fundamentais para o runtime nativo de Platinum.
//!
//! Este crate não emula uma CPU nem implementa registradores do DS. Ele
//! concentra primitivas determinísticas que podem ser cobertas por testes
//! antes de serem conectadas à ABI C do NitroSDK/NitroSystem.

pub mod memory;
pub mod platinum_heap;

pub use memory::{
    AllocationDirection, ArenaId, HeapAllocation, HeapId, MemoryError, MemoryManager,
};

pub use platinum_heap::{
    PLATINUM_HEAP_BLOCK_HEADER_SIZE, PlatinumHeapAllocation, PlatinumHeapError,
    PlatinumHeapSystem,
};
