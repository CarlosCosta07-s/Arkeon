//! Verificação de confiança para catálogos de mods do Arkeon.
//!
//! O catálogo nunca fornece a chave que o autentica. As chaves públicas precisam
//! ser provisionadas pelo aplicativo por um canal de distribuição confiável.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::{self, Display, Formatter};

use ed25519_compact::{PublicKey, Signature};

use crate::mod_catalog::{ModCatalog, ModCatalogError, MOD_CATALOG_MAX_JSON_BYTES};

/// Contexto de domínio assinado antes dos bytes exatos do documento JSON.
pub const CATALOG_SIGNATURE_CONTEXT: &[u8] = b"ARKEON\0MOD-CATALOG\0V1\0";

const KEY_ID_MAX_BYTES: usize = 64;

/// Erros ao validar ou verificar a confiança de um catálogo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogTrustError {
    /// O identificador da chave não segue a forma portátil do Arkeon.
    InvalidKeyId(String),
    /// A chave pública não é uma chave Ed25519 canônica e válida.
    InvalidPublicKey,
    /// O conjunto de confiança não contém nenhuma chave.
    EmptyTrustStore,
    /// Duas chaves do conjunto usam o mesmo identificador.
    DuplicateKeyId(String),
    /// O tamanho da assinatura destacada é diferente de 64 bytes.
    InvalidSignatureLength {
        /// Tamanho recebido.
        actual: usize,
        /// Tamanho esperado.
        expected: usize,
    },
    /// O identificador do signatário não existe no conjunto confiável.
    UnknownSigningKey(String),
    /// A assinatura não valida os bytes exatos do catálogo.
    InvalidSignature,
    /// A assinatura é válida, mas o conteúdo não é um catálogo Arkeon válido.
    InvalidCatalog(ModCatalogError),
}

impl Display for CatalogTrustError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidKeyId(id) => write!(formatter, "ID de chave inválido: {id:?}"),
            Self::InvalidPublicKey => formatter.write_str("chave pública Ed25519 inválida ou fraca"),
            Self::EmptyTrustStore => formatter.write_str("o conjunto de chaves confiáveis está vazio"),
            Self::DuplicateKeyId(id) => write!(formatter, "ID de chave confiável duplicado: {id}"),
            Self::InvalidSignatureLength { actual, expected } => write!(
                formatter,
                "assinatura tem {actual} bytes; eram esperados {expected}"
            ),
            Self::UnknownSigningKey(id) => {
                write!(formatter, "signatário não confiável ou desconhecido: {id}")
            }
            Self::InvalidSignature => {
                formatter.write_str("assinatura Ed25519 não corresponde ao documento")
            }
            Self::InvalidCatalog(error) => write!(formatter, "catálogo assinado inválido: {error}"),
        }
    }
}

impl Error for CatalogTrustError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::InvalidCatalog(error) => Some(error),
            _ => None,
        }
    }
}

/// Chave pública de catálogo provisionada pelo aplicativo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedCatalogKey {
    key_id: String,
    public_key: PublicKey,
}

impl TrustedCatalogKey {
    /// Valida e registra uma chave pública Ed25519.
    ///
    /// public_key_bytes deve conter exatamente 32 bytes. Além do tamanho,
    /// a chave passa por PublicKey::validate, que recusa codificações
    /// não canônicas e pontos de ordem fraca.
    pub fn new(
        key_id: impl Into<String>,
        public_key_bytes: &[u8],
    ) -> Result<Self, CatalogTrustError> {
        let key_id = key_id.into();
        validate_key_id(&key_id)?;

        let public_key =
            PublicKey::from_slice(public_key_bytes).map_err(|_| CatalogTrustError::InvalidPublicKey)?;
        public_key
            .validate()
            .map_err(|_| CatalogTrustError::InvalidPublicKey)?;

        Ok(Self { key_id, public_key })
    }

    /// Identificador estável desta chave.
    #[must_use]
    pub fn key_id(&self) -> &str {
        &self.key_id
    }

    /// Bytes públicos Ed25519 em formato bruto.
    #[must_use]
    pub fn public_key_bytes(&self) -> &[u8] {
        &self.public_key[..]
    }
}

/// Conjunto imutável de chaves públicas confiáveis.
///
/// Deve ser construído a partir de configuração pertencente ao aplicativo.
/// Não carregue chaves de dentro do catálogo remoto ou de uma resposta de rede
/// sem autenticação independente.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogTrustStore {
    keys: BTreeMap<String, PublicKey>,
}

impl CatalogTrustStore {
    /// Constrói um conjunto de confiança e rejeita IDs vazios ou duplicados.
    pub fn new(
        keys: impl IntoIterator<Item = TrustedCatalogKey>,
    ) -> Result<Self, CatalogTrustError> {
        let mut trusted = BTreeMap::new();
        for key in keys {
            let id = key.key_id;
            if trusted.insert(id.clone(), key.public_key).is_some() {
                return Err(CatalogTrustError::DuplicateKeyId(id));
            }
        }
        if trusted.is_empty() {
            return Err(CatalogTrustError::EmptyTrustStore);
        }
        Ok(Self { keys: trusted })
    }

    /// Quantidade de chaves confiáveis provisionadas.
    #[must_use]
    pub fn key_count(&self) -> usize {
        self.keys.len()
    }

    fn get(&self, key_id: &str) -> Option<&PublicKey> {
        self.keys.get(key_id)
    }
}

/// Assinatura Ed25519 destacada, identificada pela chave que a produziu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogSignature {
    key_id: String,
    bytes: [u8; Signature::BYTES],
}

impl CatalogSignature {
    /// Cria uma assinatura destacada a partir do ID de chave e de 64 bytes.
    pub fn from_bytes(
        key_id: impl Into<String>,
        signature_bytes: &[u8],
    ) -> Result<Self, CatalogTrustError> {
        let key_id = key_id.into();
        validate_key_id(&key_id)?;
        if signature_bytes.len() != Signature::BYTES {
            return Err(CatalogTrustError::InvalidSignatureLength {
                actual: signature_bytes.len(),
                expected: Signature::BYTES,
            });
        }

        let mut bytes = [0_u8; Signature::BYTES];
        bytes.copy_from_slice(signature_bytes);
        Ok(Self { key_id, bytes })
    }

    /// ID declarado do signatário. A confiança é verificada separadamente.
    #[must_use]
    pub fn key_id(&self) -> &str {
        &self.key_id
    }

    /// Bytes crus da assinatura destacada.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// Catálogo cuja assinatura foi validada por uma chave do conjunto confiável.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedModCatalog {
    catalog: ModCatalog,
    signer_key_id: String,
}

impl VerifiedModCatalog {
    /// Modelo de catálogo já autenticado e validado.
    #[must_use]
    pub fn catalog(&self) -> &ModCatalog {
        &self.catalog
    }

    /// ID da chave confiável que verificou a assinatura.
    #[must_use]
    pub fn signer_key_id(&self) -> &str {
        &self.signer_key_id
    }
}

/// Verifica a assinatura destacada e então valida o JSON assinado.
///
/// A assinatura cobre o contexto CATALOG_SIGNATURE_CONTEXT seguido pelos
/// bytes exatos de document. Reformatar ou reserializar o JSON invalida a
/// mensagem assinada.
pub fn verify_catalog_json(
    document: &[u8],
    signature: &CatalogSignature,
    trust_store: &CatalogTrustStore,
) -> Result<VerifiedModCatalog, CatalogTrustError> {
    if document.len() > MOD_CATALOG_MAX_JSON_BYTES {
        return Err(CatalogTrustError::InvalidCatalog(
            ModCatalogError::DocumentTooLarge {
                actual: document.len(),
                maximum: MOD_CATALOG_MAX_JSON_BYTES,
            },
        ));
    }

    let public_key = trust_store
        .get(&signature.key_id)
        .ok_or_else(|| CatalogTrustError::UnknownSigningKey(signature.key_id.clone()))?;
    let parsed_signature = Signature::from_slice(&signature.bytes)
        .map_err(|_| CatalogTrustError::InvalidSignature)?;

    let mut verifier = public_key
        .verify_incremental(&parsed_signature)
        .map_err(|_| CatalogTrustError::InvalidSignature)?;
    verifier.absorb(CATALOG_SIGNATURE_CONTEXT);
    verifier.absorb(document);
    verifier
        .verify()
        .map_err(|_| CatalogTrustError::InvalidSignature)?;

    let catalog =
        ModCatalog::from_json(document).map_err(CatalogTrustError::InvalidCatalog)?;

    Ok(VerifiedModCatalog {
        catalog,
        signer_key_id: signature.key_id.clone(),
    })
}

fn validate_key_id(key_id: &str) -> Result<(), CatalogTrustError> {
    let bytes = key_id.as_bytes();
    let valid_first = bytes
        .first()
        .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
    let valid_rest = bytes.iter().all(|byte| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-' || *byte == b'_'
    });
    if bytes.is_empty() || bytes.len() > KEY_ID_MAX_BYTES || !valid_first || !valid_rest {
        return Err(CatalogTrustError::InvalidKeyId(key_id.to_owned()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use ed25519_compact::{KeyPair, Seed};

    use super::{
        CatalogSignature, CatalogTrustError, CatalogTrustStore, CATALOG_SIGNATURE_CONTEXT,
        TrustedCatalogKey, verify_catalog_json,
    };
    use crate::mod_catalog::ModCatalogError;

    const KEY_ID: &str = "test-root";
    const VALID_DOCUMENT: &[u8] =
        br#"{"schema_version":1,"catalog_id":"community","entries":[]}"#;

    fn key_pair(seed_byte: u8) -> KeyPair {
        KeyPair::try_from_seed(Seed::new([seed_byte; Seed::BYTES]))
            .expect("seed sintética não nula")
    }

    fn sign_document(
        key_pair: &KeyPair,
        key_id: &str,
        context: &[u8],
        document: &[u8],
    ) -> CatalogSignature {
        let mut message = Vec::with_capacity(context.len() + document.len());
        message.extend_from_slice(context);
        message.extend_from_slice(document);

        // A assinatura sem Noise é determinística e usada somente nesta fixture.
        let raw_signature = key_pair.sk.sign(&message, None);
        let signature_bytes: &[u8] = raw_signature.as_ref();
        CatalogSignature::from_bytes(key_id, signature_bytes).expect("assinatura de 64 bytes")
    }

    fn trust_store(key_pair: &KeyPair, key_id: &str) -> CatalogTrustStore {
        let key = TrustedCatalogKey::new(key_id, &key_pair.pk[..])
            .expect("chave pública sintética válida");
        CatalogTrustStore::new([key]).expect("uma chave confiável")
    }

    #[test]
    fn verifies_signed_json_and_returns_authenticated_catalog() {
        let key_pair = key_pair(0x42);
        let trust_store = trust_store(&key_pair, KEY_ID);
        let signature = sign_document(
            &key_pair,
            KEY_ID,
            CATALOG_SIGNATURE_CONTEXT,
            VALID_DOCUMENT,
        );

        let verified =
            verify_catalog_json(VALID_DOCUMENT, &signature, &trust_store).expect("assinatura válida");

        assert_eq!(verified.signer_key_id(), KEY_ID);
        assert_eq!(verified.catalog().catalog_id, "community");
        assert!(verified.catalog().entries.is_empty());
    }

    #[test]
    fn rejects_changed_json_bytes_even_when_json_semantics_are_unchanged() {
        let key_pair = key_pair(0x42);
        let trust_store = trust_store(&key_pair, KEY_ID);
        let signature = sign_document(
            &key_pair,
            KEY_ID,
            CATALOG_SIGNATURE_CONTEXT,
            VALID_DOCUMENT,
        );
        let reformatted = br#"{ "schema_version": 1, "catalog_id": "community", "entries": [] }"#;

        assert_eq!(
            verify_catalog_json(reformatted, &signature, &trust_store),
            Err(CatalogTrustError::InvalidSignature)
        );
    }

    #[test]
    fn rejects_a_signature_without_the_required_domain_context() {
        let key_pair = key_pair(0x42);
        let trust_store = trust_store(&key_pair, KEY_ID);
        let signature = sign_document(&key_pair, KEY_ID, b"OTHER-CONTEXT", VALID_DOCUMENT);

        assert_eq!(
            verify_catalog_json(VALID_DOCUMENT, &signature, &trust_store),
            Err(CatalogTrustError::InvalidSignature)
        );
    }

    #[test]
    fn rejects_unknown_signer_ids() {
        let key_pair = key_pair(0x42);
        let trust_store = trust_store(&key_pair, KEY_ID);
        let signature = sign_document(
            &key_pair,
            "untrusted-root",
            CATALOG_SIGNATURE_CONTEXT,
            VALID_DOCUMENT,
        );

        assert_eq!(
            verify_catalog_json(VALID_DOCUMENT, &signature, &trust_store),
            Err(CatalogTrustError::UnknownSigningKey(
                "untrusted-root".to_owned()
            ))
        );
    }

    #[test]
    fn rejects_a_different_trusted_public_key() {
        let signer = key_pair(0x42);
        let other = key_pair(0x24);
        let trust_store = trust_store(&other, KEY_ID);
        let signature = sign_document(
            &signer,
            KEY_ID,
            CATALOG_SIGNATURE_CONTEXT,
            VALID_DOCUMENT,
        );

        assert_eq!(
            verify_catalog_json(VALID_DOCUMENT, &signature, &trust_store),
            Err(CatalogTrustError::InvalidSignature)
        );
    }

    #[test]
    fn rejects_invalid_signature_lengths() {
        assert_eq!(
            CatalogSignature::from_bytes(KEY_ID, &[0_u8; 63]),
            Err(CatalogTrustError::InvalidSignatureLength {
                actual: 63,
                expected: 64,
            })
        );
    }

    #[test]
    fn rejects_empty_and_duplicate_trust_stores() {
        assert_eq!(
            CatalogTrustStore::new(std::iter::empty::<TrustedCatalogKey>()),
            Err(CatalogTrustError::EmptyTrustStore)
        );

        let key_pair = key_pair(0x42);
        let first = TrustedCatalogKey::new(KEY_ID, &key_pair.pk[..]).unwrap();
        let duplicate = TrustedCatalogKey::new(KEY_ID, &key_pair.pk[..]).unwrap();
        assert_eq!(
            CatalogTrustStore::new([first, duplicate]).map(|_| ()),
            Err(CatalogTrustError::DuplicateKeyId(KEY_ID.to_owned()))
        );
    }

    #[test]
    fn rejects_invalid_or_weak_public_keys_before_trusting_them() {
        assert_eq!(
            TrustedCatalogKey::new(KEY_ID, &[0_u8; 32]),
            Err(CatalogTrustError::InvalidPublicKey)
        );
        assert!(matches!(
            TrustedCatalogKey::new("Invalid_ID", &[1_u8; 32]),
            Err(CatalogTrustError::InvalidKeyId(_))
        ));
    }

    #[test]
    fn rejects_a_validly_signed_but_malformed_catalog_document() {
        let key_pair = key_pair(0x42);
        let trust_store = trust_store(&key_pair, KEY_ID);
        let malformed = b"{";
        let signature = sign_document(
            &key_pair,
            KEY_ID,
            CATALOG_SIGNATURE_CONTEXT,
            malformed,
        );

        assert!(matches!(
            verify_catalog_json(malformed, &signature, &trust_store),
            Err(CatalogTrustError::InvalidCatalog(_))
        ));
    }

    #[test]
    fn rejects_documents_above_the_catalog_size_limit_before_verification() {
        let key_pair = key_pair(0x42);
        let trust_store = trust_store(&key_pair, KEY_ID);
        let signature = sign_document(
            &key_pair,
            KEY_ID,
            CATALOG_SIGNATURE_CONTEXT,
            VALID_DOCUMENT,
        );
        let oversized = vec![b' '; crate::mod_catalog::MOD_CATALOG_MAX_JSON_BYTES + 1];

        assert!(matches!(
            verify_catalog_json(&oversized, &signature, &trust_store),
            Err(CatalogTrustError::InvalidCatalog(
                ModCatalogError::DocumentTooLarge { .. }
            ))
        ));
    }
}
