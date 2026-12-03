//! Modelo e validação local de metadados de catálogo de mods.
//!
//! Este módulo não faz rede, não desserializa documentos e não autentica editores.
//! Ele valida o contrato de domínio que um futuro leitor de catálogo deverá produzir.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::{self, Display, Formatter};

use arkeon_cartridge::{PlatinumIdentity, PlatinumRegion};

use crate::mod_archive::MAX_ARCHIVE_BYTES;

/// Versão do contrato de domínio do catálogo de mods.
pub const MOD_CATALOG_SCHEMA_VERSION: u16 = 1;

/// Quantidade máxima de entradas aceitas em um catálogo.
pub const MOD_CATALOG_MAX_ENTRIES: usize = 2_048;

/// Tamanho máximo de um documento JSON de catálogo, em bytes.
pub const MOD_CATALOG_MAX_JSON_BYTES: usize = 1024 * 1024;

const MAX_JSON_DEPTH: usize = 32;
const MAX_JSON_NODES: usize = 50_000;
const MAX_BUILDS_PER_ENTRY: usize = 512;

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
        self.builds
            .iter()
            .any(|build| build.region == identity.region && build.revision == identity.revision)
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
    /// O documento JSON ultrapassa o limite de tamanho.
    DocumentTooLarge {
        /// Tamanho recebido em bytes.
        actual: usize,
        /// Limite permitido em bytes.
        maximum: usize,
    },
    /// A sintaxe JSON não é válida.
    InvalidJson {
        /// Offset em bytes do primeiro ponto inválido.
        offset: usize,
        /// Motivo estável da recusa.
        reason: &'static str,
    },
    /// Um campo ou objeto não corresponde ao contrato JSON.
    InvalidDocumentField {
        /// Caminho do campo no documento.
        field: &'static str,
        /// Motivo da recusa.
        reason: &'static str,
    },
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
            Self::DocumentTooLarge { actual, maximum } => write!(
                formatter,
                "documento de catálogo tem {actual} bytes; o limite é {maximum}"
            ),
            Self::InvalidJson { offset, reason } => {
                write!(formatter, "JSON inválido no byte {offset}: {reason}")
            }
            Self::InvalidDocumentField { field, reason } => {
                write!(formatter, "campo JSON {field} inválido: {reason}")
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
    /// Lê um catálogo JSON no formato canônico Arkeon v1 e valida seus metadados.
    ///
    /// O parser rejeita chaves duplicadas/desconhecidas, números fora do tipo,
    /// UTF-8 inválido, escapes Unicode inválidos, profundidade excessiva e
    /// documentos maiores que MOD_CATALOG_MAX_JSON_BYTES.
    pub fn from_json(document: &[u8]) -> Result<Self, ModCatalogError> {
        if document.len() > MOD_CATALOG_MAX_JSON_BYTES {
            return Err(ModCatalogError::DocumentTooLarge {
                actual: document.len(),
                maximum: MOD_CATALOG_MAX_JSON_BYTES,
            });
        }

        let source = std::str::from_utf8(document).map_err(|_| ModCatalogError::InvalidJson {
            offset: 0,
            reason: "o documento não é UTF-8 válido",
        })?;
        let value = JsonParser::new(source).parse()?;
        let catalog = decode_catalog(value)?;
        catalog.validate()?;
        Ok(catalog)
    }

    /// Valida o contrato e retorna uma visão somente leitura do catálogo.
    pub fn validate(&self) -> Result<ValidatedModCatalog<'_>, ModCatalogError> {
        if self.schema_version != MOD_CATALOG_SCHEMA_VERSION {
            return Err(ModCatalogError::UnsupportedSchemaVersion(
                self.schema_version,
            ));
        }
        if !is_valid_portable_id(&self.catalog_id) {
            return Err(ModCatalogError::InvalidCatalogId(self.catalog_id.clone()));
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
            if let Some(description) = &entry.description
                && (description.is_empty()
                    || description.chars().count() > 512
                    || description.chars().any(|character| {
                        character.is_control() && character != '\n' && character != '\t'
                    }))
            {
                return Err(invalid_field(
                    &entry.id,
                    "description",
                    "a descrição deve ter de 1 a 512 caracteres sem controles",
                ));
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
            if entry.archive.size_bytes == 0 || entry.archive.size_bytes > MAX_ARCHIVE_BYTES {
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

fn invalid_field(id: &str, field: &'static str, reason: &'static str) -> ModCatalogError {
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

    if let Some(build) = build
        && !is_valid_identifier_list(build, false)
    {
        return false;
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
                || !port.parse::<u16>().is_ok_and(|parsed| parsed != 0)
            {
                return false;
            }
            host
        }
        None => authority,
    };

    if host.eq_ignore_ascii_case("localhost") || host.to_ascii_lowercase().ends_with(".localhost") {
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

#[derive(Debug)]
enum JsonValue {
    Object(BTreeMap<String, JsonValue>),
    Array(Vec<JsonValue>),
    String(String),
    Number(String),
    Boolean,
    Null,
}

struct JsonParser<'a> {
    source: &'a str,
    cursor: usize,
    nodes: usize,
}

impl<'a> JsonParser<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source,
            cursor: 0,
            nodes: 0,
        }
    }

    fn parse(mut self) -> Result<JsonValue, ModCatalogError> {
        self.skip_whitespace();
        let value = self.parse_value(0)?;
        self.skip_whitespace();
        if self.cursor != self.source.len() {
            return Err(self.error("há conteúdo após o valor JSON"));
        }
        Ok(value)
    }

    fn parse_value(&mut self, depth: usize) -> Result<JsonValue, ModCatalogError> {
        if depth > MAX_JSON_DEPTH {
            return Err(self.error("profundidade máxima do JSON excedida"));
        }
        self.nodes = self.nodes.saturating_add(1);
        if self.nodes > MAX_JSON_NODES {
            return Err(self.error("quantidade máxima de valores JSON excedida"));
        }

        self.skip_whitespace();
        match self.peek_byte() {
            Some(b'{') => self.parse_object(depth),
            Some(b'[') => self.parse_array(depth),
            Some(b'"') => self.parse_string().map(JsonValue::String),
            Some(b't') if self.consume_literal("true") => Ok(JsonValue::Boolean),
            Some(b'f') if self.consume_literal("false") => Ok(JsonValue::Boolean),
            Some(b'n') if self.consume_literal("null") => Ok(JsonValue::Null),
            Some(b'-' | b'0'..=b'9') => self.parse_number().map(JsonValue::Number),
            Some(_) => Err(self.error("valor JSON inesperado")),
            None => Err(self.error("valor JSON ausente")),
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<JsonValue, ModCatalogError> {
        self.expect_byte(b'{', "objeto JSON esperado")?;
        self.skip_whitespace();
        let mut object = BTreeMap::new();
        if self.consume_byte(b'}') {
            return Ok(JsonValue::Object(object));
        }

        loop {
            self.skip_whitespace();
            if self.peek_byte() != Some(b'"') {
                return Err(self.error("chave de objeto precisa ser uma string"));
            }
            let key = self.parse_string()?;
            self.skip_whitespace();
            self.expect_byte(b':', "faltou ':' após a chave")?;
            let value = self.parse_value(depth + 1)?;
            if object.insert(key, value).is_some() {
                return Err(self.error("chave duplicada no objeto"));
            }
            self.skip_whitespace();
            if self.consume_byte(b'}') {
                break;
            }
            self.expect_byte(b',', "faltou ',' entre campos do objeto")?;
        }
        Ok(JsonValue::Object(object))
    }

    fn parse_array(&mut self, depth: usize) -> Result<JsonValue, ModCatalogError> {
        self.expect_byte(b'[', "array JSON esperado")?;
        self.skip_whitespace();
        let mut values = Vec::new();
        if self.consume_byte(b']') {
            return Ok(JsonValue::Array(values));
        }

        loop {
            values.push(self.parse_value(depth + 1)?);
            self.skip_whitespace();
            if self.consume_byte(b']') {
                break;
            }
            self.expect_byte(b',', "faltou ',' entre itens do array")?;
        }
        Ok(JsonValue::Array(values))
    }

    fn parse_string(&mut self) -> Result<String, ModCatalogError> {
        self.expect_byte(b'"', "string JSON esperada")?;
        let mut output = String::new();

        loop {
            let Some(byte) = self.peek_byte() else {
                return Err(self.error("string JSON não foi encerrada"));
            };
            match byte {
                b'"' => {
                    self.cursor += 1;
                    return Ok(output);
                }
                b'\\' => {
                    self.cursor += 1;
                    let escape = self
                        .peek_byte()
                        .ok_or_else(|| self.error("escape incompleto"))?;
                    self.cursor += 1;
                    match escape {
                        b'"' => output.push('"'),
                        b'\\' => output.push('\\'),
                        b'/' => output.push('/'),
                        b'b' => output.push('\u{0008}'),
                        b'f' => output.push('\u{000C}'),
                        b'n' => output.push('\n'),
                        b'r' => output.push('\r'),
                        b't' => output.push('\t'),
                        b'u' => {
                            let first = self.parse_hex_quad()?;
                            let scalar = if (0xD800..=0xDBFF).contains(&first) {
                                if !self.source[self.cursor..].starts_with("\\u") {
                                    return Err(self.error("surrogate alto sem surrogate baixo"));
                                }
                                self.cursor += 2;
                                let second = self.parse_hex_quad()?;
                                if !(0xDC00..=0xDFFF).contains(&second) {
                                    return Err(self.error("par de surrogates Unicode inválido"));
                                }
                                0x1_0000
                                    + ((u32::from(first) - 0xD800) << 10)
                                    + (u32::from(second) - 0xDC00)
                            } else if (0xDC00..=0xDFFF).contains(&first) {
                                return Err(self.error("surrogate baixo sem par"));
                            } else {
                                u32::from(first)
                            };
                            let character = char::from_u32(scalar)
                                .ok_or_else(|| self.error("escape Unicode inválido"))?;
                            output.push(character);
                        }
                        _ => return Err(self.error("escape JSON desconhecido")),
                    }
                }
                0x00..=0x1F => {
                    return Err(self.error("caractere de controle literal dentro da string"));
                }
                0x20..=0x7F => {
                    output.push(char::from(byte));
                    self.cursor += 1;
                }
                _ => {
                    let character = self.source[self.cursor..]
                        .chars()
                        .next()
                        .ok_or_else(|| self.error("sequência UTF-8 incompleta"))?;
                    output.push(character);
                    self.cursor += character.len_utf8();
                }
            }
        }
    }

    fn parse_hex_quad(&mut self) -> Result<u16, ModCatalogError> {
        let bytes = self.source.as_bytes();
        let end = self.cursor.saturating_add(4);
        if end > bytes.len() {
            return Err(self.error("escape Unicode hexadecimal incompleto"));
        }
        let mut value = 0_u16;
        for byte in &bytes[self.cursor..end] {
            let digit = match byte {
                b'0'..=b'9' => u16::from(byte - b'0'),
                b'a'..=b'f' => u16::from(byte - b'a' + 10),
                b'A'..=b'F' => u16::from(byte - b'A' + 10),
                _ => return Err(self.error("dígito hexadecimal inválido em escape Unicode")),
            };
            value = (value << 4) | digit;
        }
        self.cursor = end;
        Ok(value)
    }

    fn parse_number(&mut self) -> Result<String, ModCatalogError> {
        let start = self.cursor;
        if self.consume_byte(b'-') && self.peek_byte().is_none() {
            return Err(self.error("número incompleto"));
        }
        match self.peek_byte() {
            Some(b'0') => {
                self.cursor += 1;
                if self.peek_byte().is_some_and(|byte| byte.is_ascii_digit()) {
                    return Err(self.error("zero inicial não permitido em número JSON"));
                }
            }
            Some(b'1'..=b'9') => {
                self.cursor += 1;
                while self.peek_byte().is_some_and(|byte| byte.is_ascii_digit()) {
                    self.cursor += 1;
                }
            }
            _ => return Err(self.error("parte inteira inválida em número JSON")),
        }

        if self.consume_byte(b'.') {
            if !self.peek_byte().is_some_and(|byte| byte.is_ascii_digit()) {
                return Err(self.error("parte fracionária sem dígitos"));
            }
            while self.peek_byte().is_some_and(|byte| byte.is_ascii_digit()) {
                self.cursor += 1;
            }
        }
        if self
            .peek_byte()
            .is_some_and(|byte| byte == b'e' || byte == b'E')
        {
            self.cursor += 1;
            if self
                .peek_byte()
                .is_some_and(|byte| byte == b'+' || byte == b'-')
            {
                self.cursor += 1;
            }
            if !self.peek_byte().is_some_and(|byte| byte.is_ascii_digit()) {
                return Err(self.error("expoente sem dígitos"));
            }
            while self.peek_byte().is_some_and(|byte| byte.is_ascii_digit()) {
                self.cursor += 1;
            }
        }
        Ok(self.source[start..self.cursor].to_owned())
    }

    fn consume_literal(&mut self, literal: &str) -> bool {
        if self.source[self.cursor..].starts_with(literal) {
            self.cursor += literal.len();
            true
        } else {
            false
        }
    }

    fn skip_whitespace(&mut self) {
        while self
            .peek_byte()
            .is_some_and(|byte| matches!(byte, b' ' | b'\n' | b'\r' | b'\t'))
        {
            self.cursor += 1;
        }
    }

    fn peek_byte(&self) -> Option<u8> {
        self.source.as_bytes().get(self.cursor).copied()
    }

    fn consume_byte(&mut self, expected: u8) -> bool {
        if self.peek_byte() == Some(expected) {
            self.cursor += 1;
            true
        } else {
            false
        }
    }

    fn expect_byte(&mut self, expected: u8, reason: &'static str) -> Result<(), ModCatalogError> {
        if self.consume_byte(expected) {
            Ok(())
        } else {
            Err(self.error(reason))
        }
    }

    fn error(&self, reason: &'static str) -> ModCatalogError {
        ModCatalogError::InvalidJson {
            offset: self.cursor,
            reason,
        }
    }
}

fn decode_catalog(value: JsonValue) -> Result<ModCatalog, ModCatalogError> {
    let mut root = expect_object(value, "$")?;
    reject_unknown_fields(&root, "$", &["schema_version", "catalog_id", "entries"])?;
    let schema_version = expect_u64(
        take_required(&mut root, "schema_version")?,
        "schema_version",
    )?;
    let schema_version = u16::try_from(schema_version)
        .map_err(|_| invalid_document_field("schema_version", "o valor precisa caber em u16"))?;
    let catalog_id = expect_string(take_required(&mut root, "catalog_id")?, "catalog_id")?;
    let entries = expect_array(take_required(&mut root, "entries")?, "entries")?;
    if entries.len() > MOD_CATALOG_MAX_ENTRIES {
        return Err(ModCatalogError::TooManyEntries {
            actual: entries.len(),
            maximum: MOD_CATALOG_MAX_ENTRIES,
        });
    }
    let mut decoded_entries = Vec::with_capacity(entries.len());
    for value in entries {
        decoded_entries.push(decode_catalog_entry(value)?);
    }
    Ok(ModCatalog {
        schema_version,
        catalog_id,
        entries: decoded_entries,
    })
}

fn decode_catalog_entry(value: JsonValue) -> Result<ModCatalogEntry, ModCatalogError> {
    let mut object = expect_object(value, "entries[]")?;
    reject_unknown_fields(
        &object,
        "entries[]",
        &[
            "id",
            "name",
            "version",
            "description",
            "compatibility",
            "archive",
        ],
    )?;
    let id = expect_string(take_required(&mut object, "id")?, "entries[].id")?;
    let name = expect_string(take_required(&mut object, "name")?, "entries[].name")?;
    let version = expect_string(take_required(&mut object, "version")?, "entries[].version")?;
    let description = match object.remove("description") {
        None | Some(JsonValue::Null) => None,
        Some(value) => Some(expect_string(value, "entries[].description")?),
    };
    let compatibility = decode_compatibility(take_required(&mut object, "compatibility")?)?;
    let archive = decode_archive(take_required(&mut object, "archive")?)?;
    Ok(ModCatalogEntry {
        id,
        name,
        version,
        description,
        compatibility,
        archive,
    })
}

fn decode_compatibility(value: JsonValue) -> Result<PlatinumModCompatibility, ModCatalogError> {
    let mut object = expect_object(value, "entries[].compatibility")?;
    reject_unknown_fields(&object, "entries[].compatibility", &["builds"])?;
    let builds = expect_array(
        take_required(&mut object, "builds")?,
        "entries[].compatibility.builds",
    )?;
    if builds.len() > MAX_BUILDS_PER_ENTRY {
        return Err(invalid_document_field(
            "entries[].compatibility.builds",
            "mais de 512 combinações de build",
        ));
    }
    let mut decoded_builds = Vec::with_capacity(builds.len());
    for value in builds {
        let mut build = expect_object(value, "entries[].compatibility.builds[]")?;
        reject_unknown_fields(
            &build,
            "entries[].compatibility.builds[]",
            &["region", "revision"],
        )?;
        let region = expect_string(
            take_required(&mut build, "region")?,
            "entries[].compatibility.builds[].region",
        )?;
        let region = match region.as_str() {
            "united_states" => PlatinumRegion::UnitedStates,
            "france" => PlatinumRegion::France,
            _ => {
                return Err(invalid_document_field(
                    "entries[].compatibility.builds[].region",
                    "região Platinum ainda não reconhecida pelo identificador do Arkeon",
                ));
            }
        };
        let revision = expect_u64(
            take_required(&mut build, "revision")?,
            "entries[].compatibility.builds[].revision",
        )?;
        let revision = u8::try_from(revision).map_err(|_| {
            invalid_document_field(
                "entries[].compatibility.builds[].revision",
                "a revisão precisa caber em u8",
            )
        })?;
        decoded_builds.push(PlatinumBuild { region, revision });
    }
    Ok(PlatinumModCompatibility {
        builds: decoded_builds,
    })
}

fn decode_archive(value: JsonValue) -> Result<ModArchiveDescriptor, ModCatalogError> {
    let mut object = expect_object(value, "entries[].archive")?;
    reject_unknown_fields(
        &object,
        "entries[].archive",
        &["url", "size_bytes", "sha256"],
    )?;
    let url = expect_string(take_required(&mut object, "url")?, "entries[].archive.url")?;
    let size_bytes = expect_u64(
        take_required(&mut object, "size_bytes")?,
        "entries[].archive.size_bytes",
    )?;
    let sha256 = expect_string(
        take_required(&mut object, "sha256")?,
        "entries[].archive.sha256",
    )?;
    Ok(ModArchiveDescriptor {
        url,
        size_bytes,
        sha256,
    })
}

fn take_required(
    object: &mut BTreeMap<String, JsonValue>,
    field: &'static str,
) -> Result<JsonValue, ModCatalogError> {
    object
        .remove(field)
        .ok_or_else(|| invalid_document_field(field, "campo obrigatório ausente"))
}

fn expect_object(
    value: JsonValue,
    field: &'static str,
) -> Result<BTreeMap<String, JsonValue>, ModCatalogError> {
    match value {
        JsonValue::Object(object) => Ok(object),
        _ => Err(invalid_document_field(field, "era esperado um objeto")),
    }
}

fn expect_array(value: JsonValue, field: &'static str) -> Result<Vec<JsonValue>, ModCatalogError> {
    match value {
        JsonValue::Array(values) => Ok(values),
        _ => Err(invalid_document_field(field, "era esperado um array")),
    }
}

fn expect_string(value: JsonValue, field: &'static str) -> Result<String, ModCatalogError> {
    match value {
        JsonValue::String(value) => Ok(value),
        _ => Err(invalid_document_field(field, "era esperada uma string")),
    }
}

fn expect_u64(value: JsonValue, field: &'static str) -> Result<u64, ModCatalogError> {
    match value {
        JsonValue::Number(number) => number.parse::<u64>().map_err(|_| {
            invalid_document_field(field, "era esperado um inteiro não negativo em u64")
        }),
        _ => Err(invalid_document_field(
            field,
            "era esperado um inteiro não negativo",
        )),
    }
}

fn reject_unknown_fields(
    object: &BTreeMap<String, JsonValue>,
    field: &'static str,
    allowed: &[&str],
) -> Result<(), ModCatalogError> {
    if object
        .keys()
        .any(|key| !allowed.iter().any(|allowed| key == allowed))
    {
        return Err(invalid_document_field(
            field,
            "o objeto contém um campo desconhecido",
        ));
    }
    Ok(())
}

fn invalid_document_field(field: &'static str, reason: &'static str) -> ModCatalogError {
    ModCatalogError::InvalidDocumentField { field, reason }
}

#[cfg(test)]
mod tests {
    use arkeon_cartridge::{PlatinumIdentity, PlatinumRegion};

    use super::{
        MOD_CATALOG_MAX_ENTRIES, MOD_CATALOG_SCHEMA_VERSION, ModArchiveDescriptor, ModCatalog,
        ModCatalogEntry, ModCatalogError, PlatinumBuild, PlatinumModCompatibility,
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

    fn json_catalog() -> String {
        format!(
            r#"{{
                "schema_version": 1,
                "catalog_id": "community",
                "entries": [{{
                    "id": "us-r1",
                    "name": "Mod us-r1",
                    "version": "1.2.3",
                    "description": null,
                    "compatibility": {{
                        "builds": [{{ "region": "united_states", "revision": 1 }}]
                    }},
                    "archive": {{
                        "url": "https://mods.example.org/arkeon/mod.zip",
                        "size_bytes": 4096,
                        "sha256": "{}"
                    }}
                }}]
            }}"#,
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
        )
    }

    #[test]
    fn parses_json_catalog_and_keeps_platinum_build_filter() {
        let document = json_catalog();
        let parsed = ModCatalog::from_json(document.as_bytes()).expect("JSON v1 válido");
        let validated = parsed.validate().expect("domínio validado");
        let identity = PlatinumIdentity {
            region: PlatinumRegion::UnitedStates,
            revision: 1,
        };
        assert_eq!(validated.catalog_id(), "community");
        assert_eq!(
            validated
                .compatible_entries(&identity)
                .map(|entry| entry.id.as_str())
                .collect::<Vec<_>>(),
            ["us-r1"]
        );
    }

    #[test]
    fn parses_unicode_escapes_and_nullable_description() {
        let document = json_catalog()
            .replace("Mod us-r1", r#"Pok\u00e9mon \ud83d\ude80"#)
            .replace(
                r#""description": null"#,
                r#""description": "Linha 1\nLinha 2\tOK""#,
            );
        let parsed = ModCatalog::from_json(document.as_bytes()).expect("escapes válidos");
        assert_eq!(parsed.entries[0].name, "Pokémon 🚀");
        assert_eq!(
            parsed.entries[0].description.as_deref(),
            Some("Linha 1\nLinha 2\tOK")
        );
    }

    #[test]
    fn rejects_duplicate_keys_and_unknown_fields() {
        let duplicate = json_catalog().replace(
            r#""schema_version": 1,"#,
            r#""schema_version": 1, "schema_version": 1,"#,
        );
        assert!(matches!(
            ModCatalog::from_json(duplicate.as_bytes()),
            Err(ModCatalogError::InvalidJson {
                reason: "chave duplicada no objeto",
                ..
            })
        ));
        let unknown = json_catalog().replace(
            r#""catalog_id": "community","#,
            r#""catalog_id": "community", "future_field": true,"#,
        );
        assert!(matches!(
            ModCatalog::from_json(unknown.as_bytes()),
            Err(ModCatalogError::InvalidDocumentField {
                field: "$",
                reason: "o objeto contém um campo desconhecido"
            })
        ));
    }

    #[test]
    fn rejects_missing_fields_wrong_types_and_unknown_regions() {
        let missing = json_catalog().replace(r#""schema_version": 1,"#, "");
        assert!(matches!(
            ModCatalog::from_json(missing.as_bytes()),
            Err(ModCatalogError::InvalidDocumentField {
                field: "schema_version",
                reason: "campo obrigatório ausente"
            })
        ));
        let fractional_size =
            json_catalog().replace(r#""size_bytes": 4096"#, r#""size_bytes": 4096.0"#);
        assert!(matches!(
            ModCatalog::from_json(fractional_size.as_bytes()),
            Err(ModCatalogError::InvalidDocumentField {
                field: "entries[].archive.size_bytes",
                ..
            })
        ));
        let unknown_region = json_catalog().replace("united_states", "japan");
        assert!(matches!(
            ModCatalog::from_json(unknown_region.as_bytes()),
            Err(ModCatalogError::InvalidDocumentField {
                field: "entries[].compatibility.builds[].region",
                ..
            })
        ));
    }

    #[test]
    fn rejects_malformed_json_and_trailing_content() {
        for document in [
            "{",
            r#"{"schema_version": 01}"#,
            r#"{"schema_version": 1,}"#,
            r#"{"schema_version": 1} trailing"#,
            r#"{"schema_version": 1, "catalog_id": "\uD800"}"#,
            r#"{"schema_version": 1, "catalog_id": "\uDC00"}"#,
        ] {
            assert!(
                ModCatalog::from_json(document.as_bytes()).is_err(),
                "documento deveria ser recusado: {document}"
            );
        }
        assert!(matches!(
            ModCatalog::from_json(&[0xFF, 0xFE]),
            Err(ModCatalogError::InvalidJson {
                reason: "o documento não é UTF-8 válido",
                ..
            })
        ));
    }

    #[test]
    fn enforces_document_size_and_parser_depth_limits() {
        let oversized = vec![b' '; super::MOD_CATALOG_MAX_JSON_BYTES + 1];
        assert!(matches!(
            ModCatalog::from_json(&oversized),
            Err(ModCatalogError::DocumentTooLarge {
                maximum: super::MOD_CATALOG_MAX_JSON_BYTES,
                ..
            })
        ));
        let deeply_nested = format!("{}0{}", "[".repeat(40), "]".repeat(40));
        assert!(matches!(
            ModCatalog::from_json(deeply_nested.as_bytes()),
            Err(ModCatalogError::InvalidJson {
                reason: "profundidade máxima do JSON excedida",
                ..
            })
        ));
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
        assert_eq!(
            validated.find("fr-r0").map(|item| item.version.as_str()),
            Some("1.2.3")
        );
    }

    #[test]
    fn compatibility_uses_exact_region_revision_pairs_not_a_cartesian_product() {
        let mut item = entry("regional", PlatinumRegion::UnitedStates, 1);
        item.compatibility.builds.push(PlatinumBuild {
            region: PlatinumRegion::France,
            revision: 0,
        });
        let source = catalog(vec![item]);
        let validated = source.validate().expect("contrato válido");

        let unsupported_pair = PlatinumIdentity {
            region: PlatinumRegion::UnitedStates,
            revision: 0,
        };
        assert_eq!(validated.compatible_entries(&unsupported_pair).count(), 0);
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
        let mut source = catalog(vec![entry("../escape", PlatinumRegion::UnitedStates, 0)]);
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
