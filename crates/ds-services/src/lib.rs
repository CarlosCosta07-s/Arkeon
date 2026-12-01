//! Serviços hospedeiros fundamentais para o runtime nativo de Platinum.
//!
//! Este crate não emula uma CPU nem implementa registradores do DS. Ele
//! concentra primitivas determinísticas que podem ser cobertas por testes
//! antes de serem conectadas à ABI C do NitroSDK/NitroSystem.

pub mod memory;

pub use memory::{
    AllocationDirection, ArenaId, HeapAllocation, HeapId, MemoryError, MemoryManager,
};
