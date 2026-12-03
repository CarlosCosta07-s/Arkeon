//! Modelo e validação local de metadados de catálogo de mods.
//!
//! Este módulo não faz rede, não desserializa documentos e não autentica editores.
//! Ele valida o contrato de domínio que um futuro leitor de catálogo deverá produzir.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use arkeon_cartridge::{PlatinumIdentity, PlatinumRegion};

use crate::mod_archive::MAX_ARCHIVE_BYTES;

/// Versão do contrato de domínio do catálogo de mods.
pub const MOD_CATALOG_SCHEMA_VERSION: u16 = 1;

/// Quantidade máxima de entradas aceitas em um catálogo.
pub const MOD_CATALOG_MAX_ENTRIES: usize = 2_048;

/// Metadados de um catálogo de mods de dados para Pokémon Platinum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModCatalog {
    /// Versão do contrato de domínio.
    pub schema_version: u16,
    /// Identificador estável do catálogo, em formato portátil.
    pub catalog_id: String,
    /// Entradas publicadas pelo catálogo.
    pub entries: Vec<ModCatalogEntry>,
}

/// Metadados públicos de um pacote publicado no catálogo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModCatalogEntry {
    /// Identificador usado também pelo armazenamento local de mods.
    pub id: String,
    /// Nome de apresentação fornecido pelo catálogo.
    pub name: String,
    /// Versão SemVer do pacote.
    pub version: String,
    /// Descrição simples, opcional e sem marcação executável.
    pub description: Option<String>,
    /// Combinações de região/revisão em que o pacote foi declarado compatível.
    pub compatibility: PlatinumModCompatibility,
    /// Dados necessários para identificar o ZIP antes de importá-lo.
    pub archive: ModArchiveDescriptor,
}

/// Uma identidade Platinum específica aceita por um pacote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumBuild {
    /// Região detectada no cabeçalho do cartucho.
    pub region: PlatinumRegion,
    /// Revisão detectada no cabeçalho do cartucho.
    pub revision: u8,
}

/// Compatibilidade explícita com combinações de região e revisão de Platinum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatinumModCompatibility {
    /// Builds suportadas. A lista não representa produto cartesiano.
    pub builds: Vec<PlatinumBuild>,
}

impl PlatinumModCompatibility {
    /// Informa se o pacote declara suporte à identidade exata do cartucho.
    #[must_use]
    pub fn supports(&self, identity: &PlatinumIdentity) -> bool {
        self.builds.iter().any(|build| {
            build.region == identity.region && build.revision == identity.revision
        })
    }
}

/// Referência e integridade declarada de um arquivo ZIP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModArchiveDescriptor {
    /// Endereço HTTPS do arquivo ZIP.
    pub url: String,
    /// Tamanho do arquivo compactado em bytes.
    pub size_bytes: u64,
    /// SHA-256 em hexadecimal minúsculo.
    pub sha256: String,
}

/// Falha de validação dos metadados de catálogo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModCatalogError {
    /// A versão do contrato não é reconhecida.
    UnsupportedSchemaVersion(u16),
    /// O identificador do catálogo não é portátil.
    InvalidCatalogId(String),
    /// O catálogo excede o limite de entradas.
    TooManyEntries {
        /// Quantidade recebida.
        actual: usize,
        /// Limite aplicado.
        maximum: usize,
    },
    /// Duas entradas anunciam o mesmo ID de mod.
    DuplicateModId(String),
    /// Um campo de uma entrada não passou na validação.
    InvalidEntryField {
        /// ID recebido para o pacote.
        id: String,
        /// Nome estável do campo inválido.
        field: &'static str,
        /// Motivo simples da rejeição.
        reason: &'static str,
    },
}

impl Display for ModCatalogError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedSchemaVersion(version) => {
                write!(formatter, "versão de catálogo não suportada: {version}")
            }
            Self::InvalidCatalogId(id) => {
                write!(formatter, "identificador de catálogo inválido: {id}")
            }
            Self::TooManyEntries { actual, maximum } => write!(
                formatter,
                "catálogo contém {actual} entradas; o limite é {maximum}"
            ),
            Self::DuplicateModId(id) => {
                write!(formatter, "ID de mod duplicado no catálogo: {id}")
            }
            Self::InvalidEntryField { id, field, reason } => {
                write!(formatter, "campo {field} inválido no mod {id:?}: {reason}")
            }
        }
    }
}

impl Error for ModCatalogError {}

/// Visão validada e somente leitura de um catálogo.
///
/// A validação confirma apenas a estrutura e os limites dos metadados. Ela não
/// comprova a origem do catálogo, a assinatura do editor nem os bytes do ZIP.
#[derive(Debug, Clone, Copy)]
pub struct ValidatedModCatalog<'a> {
    catalog: &'a ModCatalog,
}

impl ModCatalog {
    /// Valida o contrato e retorna uma visão somente leitura do catálogo.
    pub fn validate(&self) -> Result<ValidatedModCatalog<'_>, ModCatalogError> {
        if self.schema_version != MOD_CATALOG_SCHEMA_VERSION {
            return Err(ModCatalogError::UnsupportedSchemaVersion(
                self.schema_version,
            ));
        }
        if !is_valid_portable_id(&self.catalog_id) {
            return Err(ModCatalogError::InvalidCatalogId(
                self.catalog_id.clone(),
            ));
        }
        if self.entries.len() > MOD_CATALOG_MAX_ENTRIES {
            return Err(ModCatalogError::TooManyEntries {
                actual: self.entries.len(),
                maximum: MOD_CATALOG_MAX_ENTRIES,
            });
        }

        for (index, entry) in self.entries.iter().enumerate() {
            if !is_valid_mod_id(&entry.id) {
                return Err(invalid_field(
                    &entry.id,
                    "id",
                    "use de 1 a 64 bytes ASCII minúsculos, iniciando com letra ou dígito",
                ));
            }
            if self.entries[..index]
                .iter()
                .any(|previous| previous.id == entry.id)
            {
                return Err(ModCatalogError::DuplicateModId(entry.id.clone()));
            }
            if !is_valid_display_text(&entry.name, 96) {
                return Err(invalid_field(
                    &entry.id,
                    "name",
                    "o nome deve ter de 1 a 96 caracteres, sem espaços externos ou controles",
                ));
            }
            if !is_valid_semver(&entry.version) {
                return Err(invalid_field(
                    &entry.id,
                    "version",
                    "use uma versão SemVer válida no formato major.minor.patch",
                ));
            }
            if let Some(description) = &entry.description {
                if description.is_empty()
                    || description.chars().count() > 512
                    || description.chars().any(|character| {
                        character.is_control() && character != '\n' && character != '\t'
                    })
                {
                    return Err(invalid_field(
                        &entry.id,
                        "description",
                        "a descrição deve ter de 1 a 512 caracteres sem controles",
                    ));
                }
            }
            if entry.compatibility.builds.is_empty() {
                return Err(invalid_field(
                    &entry.id,
                    "compatibility.builds",
                    "declare ao menos uma combinação Platinum de região e revisão",
                ));
            }
            for (build_index, build) in entry.compatibility.builds.iter().enumerate() {
                if entry.compatibility.builds[..build_index]
                    .iter()
                    .any(|previous| previous == build)
                {
                    return Err(invalid_field(
                        &entry.id,
                        "compatibility.builds",
                        "a mesma combinação de região/revisão não pode aparecer duas vezes",
                    ));
                }
            }

            if !is_valid_https_archive_url(&entry.archive.url) {
                return Err(invalid_field(
                    &entry.id,
                    "archive.url",
                    "use um endereço HTTPS público, com host DNS e caminho de arquivo",
                ));
            }
            if entry.archive.size_bytes == 0
                || entry.archive.size_bytes > MAX_ARCHIVE_BYTES
            {
                return Err(invalid_field(
                    &entry.id,
                    "archive.size_bytes",
                    "o tamanho deve ser maior que zero e não exceder o limite ZIP de 128 MiB",
                ));
            }
            if !is_lowercase_sha256(&entry.archive.sha256) {
                return Err(invalid_field(
                    &entry.id,
                    "archive.sha256",
                    "informe exatamente 64 dígitos hexadecimais minúsculos",
                ));
            }
        }

        Ok(ValidatedModCatalog { catalog: self })
    }
}

impl<'a> ValidatedModCatalog<'a> {
    /// ID estável do catálogo validado.
    #[must_use]
    pub fn catalog_id(&self) -> &'a str {
        &self.catalog.catalog_id
    }

    /// Todas as entradas, em ordem de publicação.
    #[must_use]
    pub fn entries(&self) -> &'a [ModCatalogEntry] {
        &self.catalog.entries
    }

    /// Entradas que declaram suporte à identidade exata do cartucho atual.
    pub fn compatible_entries(
        &self,
        identity: &PlatinumIdentity,
    ) -> impl Iterator<Item = &'a ModCatalogEntry> + '_ {
        let region = identity.region;
        let revision = identity.revision;
        self.catalog.entries.iter().filter(move |entry| {
            entry
                .compatibility
                .builds
                .iter()
                .any(|build| build.region == region && build.revision == revision)
        })
    }

    /// Procura uma entrada pelo ID portátil do mod.
    #[must_use]
    pub fn find(&self, id: &str) -> Option<&'a ModCatalogEntry> {
        self.catalog.entries.iter().find(|entry| entry.id == id)
    }
}

fn invalid_field(
    id: &str,
    field: &'static str,
    reason: &'static str,
) -> ModCatalogError {
    ModCatalogError::InvalidEntryField {
        id: id.to_owned(),
        field,
        reason,
    }
}

fn is_valid_portable_id(value: &str) -> bool {
    let bytes = value.as_bytes();
    let valid_first = bytes
        .first()
        .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
    let valid_rest = bytes.iter().all(|byte| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-' || *byte == b'_'
    });
    !bytes.is_empty() && bytes.len() <= 64 && valid_first && valid_rest
}

pub(crate) fn is_valid_mod_id(value: &str) -> bool {
    is_valid_portable_id(value)
}

fn is_valid_display_text(value: &str, maximum_characters: usize) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.chars().count() <= maximum_characters
        && !value.chars().any(char::is_control)
}

fn is_valid_semver(value: &str) -> bool {
    let (version, build) = match value.split_once('+') {
        Some((version, build)) if !build.is_empty() && !build.contains('+') => {
            (version, Some(build))
        }
        Some(_) => return false,
        None => (value, None),
    };

    if let Some(build) = build {
        if !is_valid_identifier_list(build, false) {
            return false;
        }
    }

    let (core, prerelease) = match version.split_once('-') {
        Some((core, prerelease)) if !prerelease.is_empty() => (core, Some(prerelease)),
        Some(_) => return false,
        None => (version, None),
    };

    let mut components = core.split('.');
    for _ in 0..3 {
        let Some(component) = components.next() else {
            return false;
        };
        if !is_valid_numeric_identifier(component) {
            return false;
        }
    }
    if components.next().is_some() {
        return false;
    }

    prerelease.is_none_or(|identifiers| is_valid_identifier_list(identifiers, true))
}

fn is_valid_numeric_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.bytes().all(|byte| byte.is_ascii_digit())
        && (value.len() == 1 || !value.starts_with('0'))
}

fn is_valid_identifier_list(value: &str, reject_numeric_leading_zero: bool) -> bool {
    !value.is_empty()
        && value.split('.').all(|identifier| {
            !identifier.is_empty()
                && identifier
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                && (!reject_numeric_leading_zero
                    || !identifier.bytes().all(|byte| byte.is_ascii_digit())
                    || identifier.len() == 1
                    || !identifier.starts_with('0'))
        })
}

fn is_valid_https_archive_url(value: &str) -> bool {
    if value.len() > 2_048
        || !value.starts_with("https://")
        || value.chars().any(char::is_whitespace)
        || value
            .chars()
            .any(|character| character.is_control() || character == '\\' || character == '#')
    {
        return false;
    }

    let remainder = &value["https://".len()..];
    let Some(path_start) = remainder.find('/') else {
        return false;
    };
    let authority = &remainder[..path_start];
    let path_and_query = &remainder[path_start + 1..];
    let path = path_and_query.split('?').next().unwrap_or_default();

    if authority.is_empty() || authority.contains('@') || path.is_empty() {
        return false;
    }

    let host = match authority.rsplit_once(':') {
        Some((host, port)) => {
            if host.contains(':')
                || port.is_empty()
                || !port.bytes().all(|byte| byte.is_ascii_digit())
                || !port
                    .parse::<u16>()
                    .is_ok_and(|parsed| parsed != 0)
            {
                return false;
            }
            host
        }
        None => authority,
    };

    if host.eq_ignore_ascii_case("localhost")
        || host.to_ascii_lowercase().ends_with(".localhost")
    {
        return false;
    }

    let labels = host.split('.').collect::<Vec<_>>();
    labels.len() >= 2
        && labels.last().is_some_and(|label| label.len() >= 2)
        && labels.iter().all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label.as_bytes()[0].is_ascii_alphanumeric()
                && label.as_bytes()[label.len() - 1].is_ascii_alphanumeric()
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

fn is_lowercase_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[cfg(test)]
mod tests {
    use arkeon_cartridge::{PlatinumIdentity, PlatinumRegion};

    use super::{
        MOD_CATALOG_MAX_ENTRIES, MOD_CATALOG_SCHEMA_VERSION, ModArchiveDescriptor,
        ModCatalog, ModCatalogEntry, ModCatalogError, PlatinumBuild,
        PlatinumModCompatibility,
    };

    fn entry(id: &str, region: PlatinumRegion, revision: u8) -> ModCatalogEntry {
        ModCatalogEntry {
            id: id.to_owned(),
            name: format!("Mod {id}"),
            version: "1.2.3".to_owned(),
            description: Some("Pacote de dados sintético".to_owned()),
            compatibility: PlatinumModCompatibility {
                builds: vec![PlatinumBuild { region, revision }],
            },
            archive: ModArchiveDescriptor {
                url: "https://mods.example.org/arkeon/mod.zip?channel=stable".to_owned(),
                size_bytes: 4_096,
                sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                    .to_owned(),
            },
        }
    }

    fn catalog(entries: Vec<ModCatalogEntry>) -> ModCatalog {
        ModCatalog {
            schema_version: MOD_CATALOG_SCHEMA_VERSION,
            catalog_id: "community".to_owned(),
            entries,
        }
    }

    #[test]
    fn validates_catalog_and_filters_exact_platinum_builds() {
        let source = catalog(vec![
            entry("us-r1", PlatinumRegion::UnitedStates, 1),
            entry("fr-r0", PlatinumRegion::France, 0),
        ]);
        let validated = source.validate().expect("contrato válido");

        let us_identity = PlatinumIdentity {
            region: PlatinumRegion::UnitedStates,
            revision: 1,
        };
        let compatible = validated
            .compatible_entries(&us_identity)
            .map(|item| item.id.as_str())
            .collect::<Vec<_>>();

        assert_eq!(validated.catalog_id(), "community");
        assert_eq!(compatible, ["us-r1"]);
        assert_eq!(validated.find("fr-r0").map(|item| item.version.as_str()), Some("1.2.3"));
    }

    #[test]
    fn compatibility_uses_exact_region_revision_pairs_not_a_cartesian_product() {
        let mut item = entry("regional", PlatinumRegion::UnitedStates, 1);
        item.compatibility.builds.push(PlatinumBuild {
            region: PlatinumRegion::France,
            revision: 0,
        });
        let validated = catalog(vec![item]).validate().expect("contrato válido");

        let unsupported_pair = PlatinumIdentity {
            region: PlatinumRegion::UnitedStates,
            revision: 0,
        };
        assert_eq!(
            validated.compatible_entries(&unsupported_pair).count(),
            0
        );
    }

    #[test]
    fn rejects_unknown_schema_versions() {
        let mut source = catalog(Vec::new());
        source.schema_version = MOD_CATALOG_SCHEMA_VERSION + 1;

        assert_eq!(
            source.validate().err(),
            Some(ModCatalogError::UnsupportedSchemaVersion(
                MOD_CATALOG_SCHEMA_VERSION + 1
            ))
        );
    }

    #[test]
    fn rejects_nonportable_catalog_and_mod_ids() {
        let mut source = catalog(vec![entry(
            "../escape",
            PlatinumRegion::UnitedStates,
            0,
        )]);
        assert!(matches!(
            source.validate(),
            Err(ModCatalogError::InvalidEntryField { field: "id", .. })
        ));

        source.entries.clear();
        source.catalog_id = "Community Catalog".to_owned();
        assert_eq!(
            source.validate().err(),
            Some(ModCatalogError::InvalidCatalogId(
                "Community Catalog".to_owned()
            ))
        );
    }

    #[test]
    fn rejects_duplicate_mod_ids_and_duplicate_builds() {
        let duplicate_ids = catalog(vec![
            entry("same", PlatinumRegion::UnitedStates, 0),
            entry("same", PlatinumRegion::France, 0),
        ]);
        assert_eq!(
            duplicate_ids.validate().err(),
            Some(ModCatalogError::DuplicateModId("same".to_owned()))
        );

        let mut duplicate_builds = entry("same", PlatinumRegion::UnitedStates, 0);
        duplicate_builds
            .compatibility
            .builds
            .push(duplicate_builds.compatibility.builds[0]);
        assert!(matches!(
            catalog(vec![duplicate_builds]).validate(),
            Err(ModCatalogError::InvalidEntryField {
                field: "compatibility.builds",
                ..
            })
        ));
    }

    #[test]
    fn rejects_invalid_semver_and_control_characters() {
        let mut item = entry("invalid-version", PlatinumRegion::UnitedStates, 0);
        item.version = "01.2.3".to_owned();
        assert!(matches!(
            catalog(vec![item]).validate(),
            Err(ModCatalogError::InvalidEntryField {
                field: "version",
                ..
            })
        ));

        let mut item = entry("invalid-description", PlatinumRegion::UnitedStates, 0);
        item.description = Some("linha\u{0007}inválida".to_owned());
        assert!(matches!(
            catalog(vec![item]).validate(),
            Err(ModCatalogError::InvalidEntryField {
                field: "description",
                ..
            })
        ));
    }

    #[test]
    fn accepts_semver_prerelease_and_build_metadata() {
        let mut item = entry("preview", PlatinumRegion::UnitedStates, 0);
        item.version = "2.0.0-rc.1+build.7".to_owned();
        assert!(catalog(vec![item]).validate().is_ok());
    }

    #[test]
    fn rejects_insecure_or_ambiguous_archive_urls() {
        for url in [
            "http://mods.example.org/mod.zip",
            "https://user@mods.example.org/mod.zip",
            "https://localhost/mod.zip",
            "https://mods.example.org",
            "https://mods.example.org/",
            "https://mods.example.org:0/mod.zip",
            "https://mods.example.org:99999/mod.zip",
            "https://mods.example.org/mod.zip#fragment",
            "https://mods.example.org/mod file.zip",
        ] {
            let mut item = entry("bad-url", PlatinumRegion::UnitedStates, 0);
            item.archive.url = url.to_owned();
            assert!(
                catalog(vec![item]).validate().is_err(),
                "URL deveria ser recusada: {url}"
            );
        }
    }

    #[test]
    fn rejects_archive_size_outside_the_zip_importer_limit() {
        let mut item = entry("too-large", PlatinumRegion::UnitedStates, 0);
        item.archive.size_bytes = 0;
        assert!(matches!(
            catalog(vec![item]).validate(),
            Err(ModCatalogError::InvalidEntryField {
                field: "archive.size_bytes",
                ..
            })
        ));

        let mut item = entry("too-large", PlatinumRegion::UnitedStates, 0);
        item.archive.size_bytes = 128 * 1024 * 1024 + 1;
        assert!(matches!(
            catalog(vec![item]).validate(),
            Err(ModCatalogError::InvalidEntryField {
                field: "archive.size_bytes",
                ..
            })
        ));
    }

    #[test]
    fn requires_canonical_sha256_and_nonempty_build_compatibility() {
        let mut item = entry("bad-hash", PlatinumRegion::UnitedStates, 0);
        item.archive.sha256 = "A".repeat(64);
        assert!(matches!(
            catalog(vec![item]).validate(),
            Err(ModCatalogError::InvalidEntryField {
                field: "archive.sha256",
                ..
            })
        ));

        let mut item = entry("no-build", PlatinumRegion::UnitedStates, 0);
        item.compatibility.builds.clear();
        assert!(matches!(
            catalog(vec![item]).validate(),
            Err(ModCatalogError::InvalidEntryField {
                field: "compatibility.builds",
                ..
            })
        ));
    }

    #[test]
    fn enforces_catalog_entry_count_limit() {
        let item = entry("sample", PlatinumRegion::UnitedStates, 0);
        let source = catalog(vec![item; MOD_CATALOG_MAX_ENTRIES + 1]);
        assert!(matches!(
            source.validate(),
            Err(ModCatalogError::TooManyEntries {
                actual,
                maximum: MOD_CATALOG_MAX_ENTRIES
            }) if actual == MOD_CATALOG_MAX_ENTRIES + 1
        ));
    }
}
