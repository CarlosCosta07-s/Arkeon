//! Identidade pseudo local e CRC do registro persistido Nitro-DWC.
//!
//! O módulo fornece somente os campos de conta offline necessários para
//! inicializar `WiFiList`. Não realiza autenticação de console nem serviços WFC.

use core::marker::PhantomData;
use std::rc::Rc;
use std::sync::OnceLock;

const USER_ID_MASK: u64 = (1_u64 << 43) - 1;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct DwcHostIdentity {
    user_id: u64,
    player_id: u32,
    active: u32,
}

unsafe extern "C" {
    fn Arkeon_Dwc_BindHostIdentity(
        identity: *const DwcHostIdentity,
        previous: *mut DwcHostIdentity,
    );
    fn Arkeon_Dwc_RestoreHostIdentity(previous: *const DwcHostIdentity);
    fn Arkeon_Dwc_ResetHostIdentity();
    fn DWC_CheckUserData(user_data: *const core::ffi::c_void) -> core::ffi::c_int;
    fn Arkeon_DwcUserData_IsDirty(user_data: *const core::ffi::c_void) -> core::ffi::c_int;
}

static PROCESS_IDENTITY: OnceLock<(u64, u32)> = OnceLock::new();

fn crc32_iso_hdlc(data: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// Falha ao preparar uma identidade pseudo local para o registro offline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DwcUserDataError {
    /// A identidade solicitada não cabe no formato Nitro-DWC de 43 bits.
    InvalidIdentity,
    /// O sistema operacional não forneceu entropia para a identidade local.
    EntropyUnavailable,
}

/// Guarda o vínculo da identidade pseudo na thread que executa `WiFiList_Init`.
///
/// A guarda restaura o contexto anterior ao sair do escopo e não pode ser
/// transferida para outra thread.
pub struct DwcUserDataThreadBinding {
    previous: DwcHostIdentity,
    _thread_affinity: PhantomData<Rc<()>>,
}

impl DwcUserDataThreadBinding {
    /// Vincula uma identidade pseudo determinística, destinada a testes ou
    /// a um provedor local de identidade fornecido pelo chamador.
    pub fn bind(user_id: u64, player_id: u32) -> Result<Self, DwcUserDataError> {
        if user_id == 0 || user_id > USER_ID_MASK {
            return Err(DwcUserDataError::InvalidIdentity);
        }
        Ok(Self::install(DwcHostIdentity {
            user_id,
            player_id,
            active: 1,
        }))
    }

    /// Vincula uma identidade pseudo não autenticada gerada uma vez por
    /// processo usando a fonte de entropia do sistema operacional.
    ///
    /// Esta identidade é somente local e não equivale a um Nintendo Wi-Fi ID.
    pub fn bind_for_host_process() -> Result<Self, DwcUserDataError> {
        let identity = if let Some(identity) = PROCESS_IDENTITY.get() {
            *identity
        } else {
            let mut bytes = [0_u8; 12];
            getrandom::fill(&mut bytes).map_err(|_| DwcUserDataError::EntropyUnavailable)?;
            let mut user_id =
                u64::from_le_bytes(bytes[..8].try_into().expect("8 bytes")) & USER_ID_MASK;
            if user_id == 0 {
                user_id = 1;
            }
            let player_id = u32::from_le_bytes(bytes[8..12].try_into().expect("4 bytes"));
            let _ = PROCESS_IDENTITY.set((user_id, player_id));
            *PROCESS_IDENTITY
                .get()
                .expect("identidade local inicializada")
        };
        Self::bind(identity.0, identity.1)
    }

    fn install(identity: DwcHostIdentity) -> Self {
        let mut previous = DwcHostIdentity::default();
        // SAFETY: pointers reference live C-compatible values for the duration
        // of the call; C stores the new identity in thread-local storage.
        unsafe { Arkeon_Dwc_BindHostIdentity(&identity, &mut previous) };
        Self {
            previous,
            _thread_affinity: PhantomData,
        }
    }
}

impl Drop for DwcUserDataThreadBinding {
    fn drop(&mut self) {
        // SAFETY: Rc phantom data keeps the guard on its creating thread.
        unsafe { Arkeon_Dwc_RestoreHostIdentity(&self.previous) };
    }
}

/// Valida o CRC32 de um bloco `DWCUserData` de 64 bytes.
pub fn validate_user_data(storage: &[u8]) -> bool {
    if storage.len() < 64 {
        return false;
    }
    let stored_crc = u32::from_le_bytes(storage[60..64].try_into().expect("CRC32 presente"));
    let rust_crc_matches = crc32_iso_hdlc(&storage[..60]) == stored_crc;
    // SAFETY: the length check guarantees a complete 64-byte record.
    rust_crc_matches && unsafe { DWC_CheckUserData(storage.as_ptr().cast()) != 0 }
}

/// Confere os campos pseudo-ID do registro offline sem tratá-lo como identidade autenticada.
pub fn user_data_matches_identity(storage: &[u8], user_id: u64, player_id: u32) -> bool {
    if storage.len() < 64 || user_id == 0 || user_id > USER_ID_MASK {
        return false;
    }
    let encoded_id = u32::from_le_bytes(storage[4..8].try_into().expect("pseudo id"));
    let encoded_low = u32::from_le_bytes(storage[8..12].try_into().expect("pseudo user id"));
    let encoded_player = u32::from_le_bytes(storage[12..16].try_into().expect("pseudo player id"));
    let expected_high = ((user_id >> 32) as u32) & 0x7ff;
    (encoded_id & 0x7ff) == expected_high
        && ((encoded_id >> 11) & 3) == 1
        && encoded_low == user_id as u32
        && encoded_player == player_id
}

/// Informa se a flag persistida de alteração Nitro-DWC está ativa.
pub fn user_data_is_dirty(storage: &[u8]) -> bool {
    if storage.len() < 64 {
        return false;
    }
    // SAFETY: the length check guarantees a complete 64-byte record.
    unsafe { Arkeon_DwcUserData_IsDirty(storage.as_ptr().cast()) != 0 }
}

/// Limpa a identidade Nitro-DWC vinculada à thread atual durante reset de máquina.
///
/// # Safety
///
/// Todas as guards desta thread precisam ter sido descartadas e nenhuma rotina
/// C pode estar usando a identidade no momento do reset.
#[allow(unsafe_code)]
pub unsafe fn reset_current_thread() {
    // SAFETY: caller guarantees that no live binding or DWC operation uses it.
    unsafe { Arkeon_Dwc_ResetHostIdentity() };
}

#[cfg(test)]
mod tests {
    use super::{DwcUserDataThreadBinding, user_data_is_dirty, validate_user_data};

    #[test]
    fn identity_binding_restores_nested_thread_context() {
        let outer = DwcUserDataThreadBinding::bind(0x12345_6789ab, 0x1020_3040)
            .expect("identidade local válida");
        let inner = DwcUserDataThreadBinding::bind(0x22345_6789ab, 0x5060_7080)
            .expect("identidade local válida");
        drop(inner);
        drop(outer);
    }

    #[test]
    fn crc32_matches_nitro_sdk_iso_hdlc_check_vector() {
        assert_eq!(super::crc32_iso_hdlc(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn validates_only_complete_nitro_dwc_user_data_records() {
        assert!(!validate_user_data(&[0; 63]));
        assert!(!user_data_is_dirty(&[0; 63]));
    }
}
