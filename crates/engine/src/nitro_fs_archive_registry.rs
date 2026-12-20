//! Registro seguro de tokens guest para archives Nitro FS.
//!
//! FSFile.arc é um endereço guest de 32 bits no modelo wire do DS. Em um host
//! x64 esse valor nunca pode ser convertido e dereferenciado como ponteiro
//! nativo. Este registry resolve o token para a identidade de uma sessão
//! hospedeira. Ele não implementa FSArchive nem registra o archive "rom"
//! automaticamente; o bootstrap do runtime deverá fornecer a associação.

use std::collections::HashMap;
use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Endereço guest alinhado a palavra usado como token opaco de FSArchive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GuestArchiveToken(u32);

impl GuestArchiveToken {
    /// Valida um endereço guest não nulo e alinhado a quatro bytes.
    pub fn new(address: u32) -> Result<Self, FsArchiveRegistryError> {
        if address == 0 {
            return Err(FsArchiveRegistryError::NullGuestToken);
        }
        if !address.is_multiple_of(4) {
            return Err(FsArchiveRegistryError::MisalignedGuestToken(address));
        }
        Ok(Self(address))
    }

    /// Valor de 32 bits que deve ser armazenado no campo wire FSFile.arc.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Identidade não nula de uma sessão hospedeira NitroFS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NitroFsSessionKey(u64);

impl NitroFsSessionKey {
    /// Constrói uma identidade fornecida pelo proprietário do runtime.
    pub fn new(value: u64) -> Result<Self, FsArchiveRegistryError> {
        if value == 0 {
            return Err(FsArchiveRegistryError::InvalidSessionKey);
        }
        Ok(Self(value))
    }

    /// Número opaco usado para correlacionar o archive ao runtime hospedeiro.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Identidade monotônica de uma associação archive/token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ArchiveRegistrationId(u64);

impl ArchiveRegistrationId {
    /// Identificador único desta associação, diferente após unregister/re-register.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Tipo de archive suportado explicitamente por esta primeira fronteira.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostArchiveKind {
    /// Archive principal da imagem de cartucho atualmente aberta pelo Arkeon.
    MainRom,
}

/// Associação resolvida entre token guest e sessão hospedeira.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArchiveBinding {
    guest_token: GuestArchiveToken,
    session_key: NitroFsSessionKey,
    registration_id: ArchiveRegistrationId,
    kind: HostArchiveKind,
}

impl ArchiveBinding {
    /// Token guest que identifica o archive no wire FSFile.arc.
    #[must_use]
    pub const fn guest_token(self) -> GuestArchiveToken {
        self.guest_token
    }

    /// Sessão NitroFS que fornece os bytes desse archive.
    #[must_use]
    pub const fn session_key(self) -> NitroFsSessionKey {
        self.session_key
    }

    /// ID desta geração de registro.
    #[must_use]
    pub const fn registration_id(self) -> ArchiveRegistrationId {
        self.registration_id
    }

    /// Tipo de archive associado.
    #[must_use]
    pub const fn kind(self) -> HostArchiveKind {
        self.kind
    }
}

/// Erros ao validar, resolver ou remover tokens FSArchive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsArchiveRegistryError {
    /// O token guest nulo não identifica um archive.
    NullGuestToken,
    /// O endereço guest não está alinhado a quatro bytes.
    MisalignedGuestToken(u32),
    /// A chave da sessão não pode ser zero.
    InvalidSessionKey,
    /// O token guest já está registrado.
    ArchiveAlreadyRegistered,
    /// A sessão já possui um archive principal registrado.
    SessionAlreadyHasMainRom,
    /// O token guest não está registrado.
    ArchiveNotRegistered,
    /// A associação pertence a outra sessão.
    WrongSession,
    /// Ainda existem consumidores com lease ativo para esse archive.
    ArchiveInUse {
        /// Quantidade de leases além da referência mantida pelo registry.
        active_leases: usize,
    },
    /// O contador monotônico de associações esgotou seu espaço.
    RegistrationIdExhausted,
}

impl Display for FsArchiveRegistryError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::NullGuestToken => formatter.write_str("token guest FSArchive nulo"),
            Self::MisalignedGuestToken(address) => {
                write!(
                    formatter,
                    "token guest FSArchive desalinhado: {address:#010x}"
                )
            }
            Self::InvalidSessionKey => formatter.write_str("chave de sessão NitroFS inválida"),
            Self::ArchiveAlreadyRegistered => {
                formatter.write_str("token guest FSArchive já está registrado")
            }
            Self::SessionAlreadyHasMainRom => {
                formatter.write_str("a sessão NitroFS já possui um archive ROM principal")
            }
            Self::ArchiveNotRegistered => {
                formatter.write_str("token guest FSArchive não está registrado")
            }
            Self::WrongSession => formatter.write_str("archive FS pertence a outra sessão NitroFS"),
            Self::ArchiveInUse { active_leases } => write!(
                formatter,
                "archive ainda possui {active_leases} consumidor(es) ativo(s)"
            ),
            Self::RegistrationIdExhausted => {
                formatter.write_str("identificadores de registro FSArchive esgotados")
            }
        }
    }
}

impl Error for FsArchiveRegistryError {}

#[derive(Debug)]
struct ArchiveRecord {
    binding: ArchiveBinding,
}

#[derive(Default)]
struct RegistryState {
    by_guest_token: HashMap<GuestArchiveToken, Arc<ArchiveRecord>>,
    by_session: HashMap<NitroFsSessionKey, GuestArchiveToken>,
    next_registration_id: Option<u64>,
}

/// Registry de tokens guest para archives hospedeiros.
///
/// O registry não contém ponteiros crus e nunca converte um token guest em
/// endereço nativo. Um lease Arc mantém o binding vivo; unregister é recusado
/// enquanto qualquer consumidor ainda possuir um lease.
pub struct FsArchiveTokenRegistry {
    state: Mutex<RegistryState>,
}

impl Default for FsArchiveTokenRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl FsArchiveTokenRegistry {
    /// Cria um registry vazio.
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: Mutex::new(RegistryState {
                next_registration_id: Some(1),
                ..RegistryState::default()
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, RegistryState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Registra o archive ROM principal de uma sessão NitroFS.
    ///
    /// O endereço guest é fornecido pelo planejador de memória guest. Esta
    /// função não aloca FSArchive, não reserva Main Arena e não chama FS_Init.
    pub fn register_main_rom(
        &self,
        guest_token: GuestArchiveToken,
        session_key: NitroFsSessionKey,
    ) -> Result<ArchiveBinding, FsArchiveRegistryError> {
        let mut state = self.lock();

        if state.by_guest_token.contains_key(&guest_token) {
            return Err(FsArchiveRegistryError::ArchiveAlreadyRegistered);
        }
        if state.by_session.contains_key(&session_key) {
            return Err(FsArchiveRegistryError::SessionAlreadyHasMainRom);
        }

        let Some(registration_id) = state.next_registration_id else {
            return Err(FsArchiveRegistryError::RegistrationIdExhausted);
        };
        state.next_registration_id = registration_id.checked_add(1);

        let binding = ArchiveBinding {
            guest_token,
            session_key,
            registration_id: ArchiveRegistrationId(registration_id),
            kind: HostArchiveKind::MainRom,
        };

        state
            .by_guest_token
            .insert(guest_token, Arc::new(ArchiveRecord { binding }));
        state.by_session.insert(session_key, guest_token);

        Ok(binding)
    }

    /// Resolve um token sem reter a associação; usar só para inspeção pontual.
    ///
    /// Código que vai abrir/usar o archive deve preferir acquire(), para
    /// impedir que unregister remova a associação durante a operação.
    pub fn resolve(
        &self,
        guest_token: GuestArchiveToken,
    ) -> Result<ArchiveBinding, FsArchiveRegistryError> {
        let state = self.lock();
        state
            .by_guest_token
            .get(&guest_token)
            .map(|record| record.binding)
            .ok_or(FsArchiveRegistryError::ArchiveNotRegistered)
    }

    /// Adquire um lease que mantém a associação ativa até ser descartado.
    pub fn acquire(
        &self,
        guest_token: GuestArchiveToken,
    ) -> Result<FsArchiveLease, FsArchiveRegistryError> {
        let state = self.lock();
        let record = state
            .by_guest_token
            .get(&guest_token)
            .cloned()
            .ok_or(FsArchiveRegistryError::ArchiveNotRegistered)?;
        Ok(FsArchiveLease { record })
    }

    /// Quantidade de leases ativos além da referência mantida pelo registry.
    pub fn active_lease_count(
        &self,
        guest_token: GuestArchiveToken,
    ) -> Result<usize, FsArchiveRegistryError> {
        let state = self.lock();
        let record = state
            .by_guest_token
            .get(&guest_token)
            .ok_or(FsArchiveRegistryError::ArchiveNotRegistered)?;
        Ok(Arc::strong_count(record).saturating_sub(1))
    }

    /// Remove o archive ROM depois que todos os consumidores liberarem seus leases.
    pub fn unregister_main_rom(
        &self,
        guest_token: GuestArchiveToken,
        session_key: NitroFsSessionKey,
    ) -> Result<ArchiveBinding, FsArchiveRegistryError> {
        let mut state = self.lock();
        let record = state
            .by_guest_token
            .get(&guest_token)
            .ok_or(FsArchiveRegistryError::ArchiveNotRegistered)?;

        if record.binding.session_key != session_key {
            return Err(FsArchiveRegistryError::WrongSession);
        }

        let references = Arc::strong_count(record);
        if references > 1 {
            return Err(FsArchiveRegistryError::ArchiveInUse {
                active_leases: references - 1,
            });
        }

        let record = state
            .by_guest_token
            .remove(&guest_token)
            .expect("binding verificado sob o mesmo mutex");
        state.by_session.remove(&session_key);

        Ok(record.binding)
    }

    /// Número de archives atualmente registrados.
    #[must_use]
    pub fn registered_archive_count(&self) -> usize {
        self.lock().by_guest_token.len()
    }
}

/// Lease de archive que impede unregister enquanto o consumidor o mantiver.
#[derive(Debug)]
pub struct FsArchiveLease {
    record: Arc<ArchiveRecord>,
}

impl FsArchiveLease {
    /// Binding imutável resolvido para este consumidor.
    #[must_use]
    pub fn binding(&self) -> ArchiveBinding {
        self.record.binding
    }
}

#[cfg(test)]
mod tests {
    use super::{
        FsArchiveRegistryError, FsArchiveTokenRegistry, GuestArchiveToken, NitroFsSessionKey,
    };

    #[test]
    fn guest_tokens_must_be_nonzero_and_word_aligned() {
        assert!(matches!(
            GuestArchiveToken::new(0),
            Err(FsArchiveRegistryError::NullGuestToken)
        ));
        assert!(matches!(
            GuestArchiveToken::new(0x1002),
            Err(FsArchiveRegistryError::MisalignedGuestToken(0x1002))
        ));
        assert!(GuestArchiveToken::new(0x1000).is_ok());
    }

    #[test]
    fn session_keys_must_be_nonzero() {
        assert!(matches!(
            NitroFsSessionKey::new(0),
            Err(FsArchiveRegistryError::InvalidSessionKey)
        ));
        assert!(NitroFsSessionKey::new(7).is_ok());
    }

    #[test]
    fn registers_and_resolves_a_main_rom_token_without_host_pointers() {
        let registry = FsArchiveTokenRegistry::new();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();
        let session = NitroFsSessionKey::new(42).unwrap();

        let registered = registry.register_main_rom(token, session).unwrap();
        let resolved = registry.resolve(token).unwrap();

        assert_eq!(registered, resolved);
        assert_eq!(resolved.guest_token(), token);
        assert_eq!(resolved.session_key(), session);
        assert_eq!(registry.registered_archive_count(), 1);
    }

    #[test]
    fn rejects_duplicate_tokens_and_duplicate_main_roms_for_a_session() {
        let registry = FsArchiveTokenRegistry::new();
        let first_token = GuestArchiveToken::new(0x0200_1000).unwrap();
        let second_token = GuestArchiveToken::new(0x0200_2000).unwrap();
        let session = NitroFsSessionKey::new(42).unwrap();

        registry.register_main_rom(first_token, session).unwrap();
        assert!(matches!(
            registry.register_main_rom(first_token, session),
            Err(FsArchiveRegistryError::ArchiveAlreadyRegistered)
        ));
        assert!(matches!(
            registry.register_main_rom(second_token, session),
            Err(FsArchiveRegistryError::SessionAlreadyHasMainRom)
        ));
    }

    #[test]
    fn wrong_session_cannot_unregister_an_archive() {
        let registry = FsArchiveTokenRegistry::new();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();
        let owner = NitroFsSessionKey::new(42).unwrap();
        let other = NitroFsSessionKey::new(43).unwrap();

        registry.register_main_rom(token, owner).unwrap();
        assert!(matches!(
            registry.unregister_main_rom(token, other),
            Err(FsArchiveRegistryError::WrongSession)
        ));
        assert!(registry.resolve(token).is_ok());
    }

    #[test]
    fn active_leases_prevent_archive_unregistration() {
        let registry = FsArchiveTokenRegistry::new();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();
        let session = NitroFsSessionKey::new(42).unwrap();
        let binding = registry.register_main_rom(token, session).unwrap();

        let lease = registry.acquire(token).unwrap();
        assert_eq!(lease.binding(), binding);
        assert!(matches!(
            registry.unregister_main_rom(token, session),
            Err(FsArchiveRegistryError::ArchiveInUse { active_leases: 1 })
        ));

        drop(lease);
        assert_eq!(registry.unregister_main_rom(token, session), Ok(binding));
        assert!(matches!(
            registry.resolve(token),
            Err(FsArchiveRegistryError::ArchiveNotRegistered)
        ));
    }

    #[test]
    fn reusing_a_guest_address_creates_a_new_registration_identity() {
        let registry = FsArchiveTokenRegistry::new();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();
        let first_session = NitroFsSessionKey::new(42).unwrap();
        let second_session = NitroFsSessionKey::new(43).unwrap();

        let first = registry.register_main_rom(token, first_session).unwrap();
        registry.unregister_main_rom(token, first_session).unwrap();
        let second = registry.register_main_rom(token, second_session).unwrap();

        assert_eq!(first.guest_token(), second.guest_token());
        assert_ne!(first.registration_id(), second.registration_id());
    }

    #[test]
    fn unregister_cannot_run_while_any_lease_exists() {
        let registry = FsArchiveTokenRegistry::new();
        let token = GuestArchiveToken::new(0x0200_1000).unwrap();
        let session = NitroFsSessionKey::new(42).unwrap();
        registry.register_main_rom(token, session).unwrap();

        let first = registry.acquire(token).unwrap();
        let second = registry.acquire(token).unwrap();

        assert!(matches!(
            registry.unregister_main_rom(token, session),
            Err(FsArchiveRegistryError::ArchiveInUse { active_leases: 2 })
        ));

        drop(first);
        assert!(matches!(
            registry.unregister_main_rom(token, session),
            Err(FsArchiveRegistryError::ArchiveInUse { active_leases: 1 })
        ));

        drop(second);
        assert!(registry.unregister_main_rom(token, session).is_ok());
    }
}
