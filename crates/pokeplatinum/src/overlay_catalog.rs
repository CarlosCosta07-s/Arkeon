//! Catálogo simbólico dos overlays ARM9 definidos pela revisão fixada de pret/pokeplatinum.
//!
//! Este catálogo registra nomes de seção do linker e as unidades de objeto
//! atribuídas a cada seção. A ordem LSF é apenas metadado de proveniência;
//! ela não é tratada como Overlay ID numérico. O ID efetivo é gerado no link
//! por makerom e deve ser associado usando os artefatos OverlayDefs/OverlayTable
//! ou uma imagem de cartucho auditada da mesma revisão.

use std::collections::BTreeSet;
use std::error::Error;
use std::fmt::{self, Display, Formatter};

const BUNDLED_CATALOG: &str = include_str!("../overlay_sources.tsv");
const CATALOG_HEADER: &str = "ARKEON_OVERLAY_SOURCE_CATALOG\t1";
const MAX_CATALOG_BYTES: usize = 8 * 1024 * 1024;
const MAX_CATALOG_SECTIONS: usize = 512;
const MAX_CATALOG_OBJECTS: usize = 65_536;

/// Tipo de entrada indicada por um comando Object do linker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlaySourceObjectKind {
    /// Unidade C compilada para o grupo de overlay.
    CSource,
    /// Unidade Assembly declarada diretamente no linker.
    Assembly,
    /// Objeto pré-compilado ou gerado por uma etapa auxiliar.
    PrebuiltObject,
}

/// Unidade de objeto associada a uma seção de overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlaySourceObject {
    index: u16,
    kind: OverlaySourceObjectKind,
    path: String,
}

impl OverlaySourceObject {
    /// Índice local do objeto dentro da seção LSF.
    #[must_use]
    pub const fn index(&self) -> u16 {
        self.index
    }

    /// Tipo de entrada do linker.
    #[must_use]
    pub const fn kind(&self) -> OverlaySourceObjectKind {
        self.kind
    }

    /// Caminho relativo da unidade no checkout upstream fixado.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }
}

/// Seção simbólica de overlay declarada em platinum.us/main.lsf.in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlaySourceSection {
    lsf_order: u16,
    linker_name: String,
    objects: Vec<OverlaySourceObject>,
}

impl OverlaySourceSection {
    /// Posição zero-based da declaração Overlay no arquivo LSF.
    ///
    /// Este valor preserva a ordem da fonte; não é um ID numérico do cartucho.
    #[must_use]
    pub const fn lsf_order(&self) -> u16 {
        self.lsf_order
    }

    /// Nome simbólico da seção usado para gerar FSOverlayID no link.
    #[must_use]
    pub fn linker_name(&self) -> &str {
        &self.linker_name
    }

    /// Objetos pertencentes à seção, na ordem original do LSF.
    #[must_use]
    pub fn objects(&self) -> &[OverlaySourceObject] {
        &self.objects
    }

    /// Quantidade de entradas Object declaradas na seção.
    #[must_use]
    pub fn object_count(&self) -> usize {
        self.objects.len()
    }
}

/// Catálogo de proveniência dos overlays ARM9 da revisão upstream fixada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlaySourceCatalog {
    upstream_repository: String,
    upstream_revision: String,
    processor: String,
    sections: Vec<OverlaySourceSection>,
}

/// Erro de sintaxe, integridade ou proveniência do catálogo de overlays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlaySourceCatalogError {
    line: Option<usize>,
    message: String,
}

impl OverlaySourceCatalogError {
    fn at_line(line: usize, message: impl Into<String>) -> Self {
        Self {
            line: Some(line),
            message: message.into(),
        }
    }

    fn header(message: impl Into<String>) -> Self {
        Self {
            line: None,
            message: message.into(),
        }
    }

    /// Linha do arquivo TSV que causou o erro, quando aplicável.
    #[must_use]
    pub const fn line(&self) -> Option<usize> {
        self.line
    }

    /// Descrição do erro encontrado.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl Display for OverlaySourceCatalogError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        if let Some(line) = self.line {
            write!(
                formatter,
                "catálogo de overlays na linha {line}: {}",
                self.message
            )
        } else {
            write!(formatter, "catálogo de overlays: {}", self.message)
        }
    }
}

impl Error for OverlaySourceCatalogError {}

impl OverlaySourceCatalog {
    /// Carrega o catálogo versionado com o Arkeon.
    pub fn bundled() -> Result<Self, OverlaySourceCatalogError> {
        Self::parse(BUNDLED_CATALOG)
    }

    /// Interpreta e valida um catálogo TSV independente.
    ///
    /// A análise verifica ordem LSF contígua, unicidade dos nomes simbólicos,
    /// índices locais, caminhos relativos e extensão coerente com o tipo.
    pub fn parse(input: &str) -> Result<Self, OverlaySourceCatalogError> {
        if input.len() > MAX_CATALOG_BYTES {
            return Err(OverlaySourceCatalogError::header(
                "catálogo excede o limite de tamanho permitido",
            ));
        }
        let lines: Vec<_> = input.lines().collect();
        if lines.first().copied() != Some(CATALOG_HEADER) {
            return Err(OverlaySourceCatalogError::header(
                "cabeçalho ou versão de schema não suportada",
            ));
        }

        let upstream_repository = parse_metadata(&lines, 1, "upstream")?.to_owned();
        let upstream_revision = parse_metadata(&lines, 2, "revision")?.to_owned();
        let processor = parse_metadata(&lines, 3, "processor")?.to_owned();

        if upstream_revision.len() != 40
            || !upstream_revision
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(OverlaySourceCatalogError::at_line(
                3,
                "revisão upstream não é um SHA hexadecimal de 40 caracteres",
            ));
        }
        if processor != "ARM9" {
            return Err(OverlaySourceCatalogError::at_line(
                4,
                "este catálogo contém somente as seções ARM9 do main.lsf.in",
            ));
        }

        let mut sections = Vec::new();
        let mut declared_counts = Vec::new();
        let mut seen_names = BTreeSet::new();
        let mut seen_paths = BTreeSet::new();
        let mut reading_objects = false;
        let mut object_count = 0_usize;

        for (line_index, line) in lines.iter().enumerate().skip(4) {
            let line_number = line_index + 1;
            if line.is_empty() {
                return Err(OverlaySourceCatalogError::at_line(
                    line_number,
                    "linha vazia não permitida",
                ));
            }
            let fields: Vec<_> = line.split('\t').collect();
            match fields.first().copied() {
                Some("section") => {
                    if reading_objects {
                        return Err(OverlaySourceCatalogError::at_line(
                            line_number,
                            "declaração de seção encontrada após a lista de objetos",
                        ));
                    }
                    if fields.len() != 4 {
                        return Err(OverlaySourceCatalogError::at_line(
                            line_number,
                            "registro section precisa de quatro campos",
                        ));
                    }
                    if sections.len() >= MAX_CATALOG_SECTIONS {
                        return Err(OverlaySourceCatalogError::at_line(
                            line_number,
                            "quantidade de seções excede o limite de segurança",
                        ));
                    }
                    let order = parse_u16(fields[1], line_number, "lsf_order")?;
                    if usize::from(order) != sections.len() {
                        return Err(OverlaySourceCatalogError::at_line(
                            line_number,
                            "ordem LSF deve iniciar em zero e ser contígua",
                        ));
                    }
                    let linker_name = fields[2];
                    if linker_name.is_empty()
                        || !linker_name
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                    {
                        return Err(OverlaySourceCatalogError::at_line(
                            line_number,
                            "nome simbólico de linker inválido",
                        ));
                    }
                    if !seen_names.insert(linker_name.to_owned()) {
                        return Err(OverlaySourceCatalogError::at_line(
                            line_number,
                            "nome simbólico de linker duplicado",
                        ));
                    }
                    let declared = parse_usize(fields[3], line_number, "object_count")?;
                    if declared > MAX_CATALOG_OBJECTS {
                        return Err(OverlaySourceCatalogError::at_line(
                            line_number,
                            "quantidade de objetos por seção excede o limite de segurança",
                        ));
                    }
                    declared_counts.push(declared);
                    sections.push(OverlaySourceSection {
                        lsf_order: order,
                        linker_name: linker_name.to_owned(),
                        objects: Vec::new(),
                    });
                }
                Some("object") => {
                    reading_objects = true;
                    if fields.len() != 5 {
                        return Err(OverlaySourceCatalogError::at_line(
                            line_number,
                            "registro object precisa de cinco campos",
                        ));
                    }
                    if object_count >= MAX_CATALOG_OBJECTS {
                        return Err(OverlaySourceCatalogError::at_line(
                            line_number,
                            "quantidade total de objetos excede o limite de segurança",
                        ));
                    }
                    let order = parse_u16(fields[1], line_number, "lsf_order")?;
                    let section = sections.get_mut(usize::from(order)).ok_or_else(|| {
                        OverlaySourceCatalogError::at_line(
                            line_number,
                            "objeto referencia uma seção inexistente",
                        )
                    })?;
                    let index = parse_u16(fields[2], line_number, "object_index")?;
                    if usize::from(index) != section.objects.len() {
                        return Err(OverlaySourceCatalogError::at_line(
                            line_number,
                            "índice local dos objetos deve ser contíguo",
                        ));
                    }
                    let kind = match fields[3] {
                        "c" => OverlaySourceObjectKind::CSource,
                        "s" => OverlaySourceObjectKind::Assembly,
                        "o" => OverlaySourceObjectKind::PrebuiltObject,
                        _ => {
                            return Err(OverlaySourceCatalogError::at_line(
                                line_number,
                                "tipo de objeto deve ser c, s ou o",
                            ));
                        }
                    };
                    let path = fields[4];
                    validate_source_path(path, kind, line_number)?;
                    if !seen_paths.insert(path.to_owned()) {
                        return Err(OverlaySourceCatalogError::at_line(
                            line_number,
                            "caminho de objeto aparece mais de uma vez",
                        ));
                    }
                    section.objects.push(OverlaySourceObject {
                        index,
                        kind,
                        path: path.to_owned(),
                    });
                    object_count += 1;
                }
                _ => {
                    return Err(OverlaySourceCatalogError::at_line(
                        line_number,
                        "tipo de registro desconhecido",
                    ));
                }
            }
        }

        if sections.is_empty() {
            return Err(OverlaySourceCatalogError::header(
                "nenhuma seção de overlay foi declarada",
            ));
        }
        for (section, declared) in sections.iter().zip(declared_counts) {
            if section.objects.len() != declared {
                return Err(OverlaySourceCatalogError::header(format!(
                    "seção {} declara {declared} objetos, mas lista {}",
                    section.linker_name,
                    section.objects.len()
                )));
            }
        }

        Ok(Self {
            upstream_repository,
            upstream_revision,
            processor,
            sections,
        })
    }

    /// Repositório que forneceu as declarações LSF.
    #[must_use]
    pub fn upstream_repository(&self) -> &str {
        &self.upstream_repository
    }

    /// Revisão upstream fixada no catálogo.
    #[must_use]
    pub fn upstream_revision(&self) -> &str {
        &self.upstream_revision
    }

    /// Processador descrito pelo LSF.
    #[must_use]
    pub fn processor(&self) -> &str {
        &self.processor
    }

    /// Todas as seções na ordem original de declaração LSF.
    #[must_use]
    pub fn sections(&self) -> &[OverlaySourceSection] {
        &self.sections
    }

    /// Busca uma seção pela posição da declaração LSF, sem inferir Overlay ID.
    #[must_use]
    pub fn section_by_lsf_order(&self, order: u16) -> Option<&OverlaySourceSection> {
        self.sections
            .get(usize::from(order))
            .filter(|section| section.lsf_order == order)
    }

    /// Busca uma seção pelo nome simbólico usado no LSF e em FS_OVERLAY_ID.
    #[must_use]
    pub fn section_by_linker_name(&self, name: &str) -> Option<&OverlaySourceSection> {
        self.sections
            .iter()
            .find(|section| section.linker_name == name)
    }

    /// Soma de todas as entradas Object das seções.
    #[must_use]
    pub fn object_count(&self) -> usize {
        self.sections
            .iter()
            .map(OverlaySourceSection::object_count)
            .sum()
    }

    /// Conta objetos de um tipo específico.
    #[must_use]
    pub fn object_count_by_kind(&self, kind: OverlaySourceObjectKind) -> usize {
        self.sections
            .iter()
            .flat_map(OverlaySourceSection::objects)
            .filter(|object| object.kind == kind)
            .count()
    }
}

fn parse_metadata<'a>(
    lines: &'a [&str],
    index: usize,
    expected_key: &str,
) -> Result<&'a str, OverlaySourceCatalogError> {
    let line = lines.get(index).ok_or_else(|| {
        OverlaySourceCatalogError::header(format!("metadado ausente: {expected_key}"))
    })?;
    let fields: Vec<_> = line.split('\t').collect();
    if fields.len() != 2 || fields[0] != expected_key || fields[1].is_empty() {
        return Err(OverlaySourceCatalogError::at_line(
            index + 1,
            format!("metadado esperado: {expected_key}"),
        ));
    }
    Ok(fields[1])
}

fn parse_u16(value: &str, line: usize, field: &str) -> Result<u16, OverlaySourceCatalogError> {
    value.parse::<u16>().map_err(|_| {
        OverlaySourceCatalogError::at_line(line, format!("valor inválido para {field}"))
    })
}

fn parse_usize(value: &str, line: usize, field: &str) -> Result<usize, OverlaySourceCatalogError> {
    value.parse::<usize>().map_err(|_| {
        OverlaySourceCatalogError::at_line(line, format!("valor inválido para {field}"))
    })
}

fn validate_source_path(
    path: &str,
    kind: OverlaySourceObjectKind,
    line: usize,
) -> Result<(), OverlaySourceCatalogError> {
    let invalid = path.is_empty()
        || path.starts_with('/')
        || path.contains('\\')
        || path.contains(':')
        || path.chars().any(char::is_control)
        || path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..");
    let extension_matches = match kind {
        OverlaySourceObjectKind::CSource => path.ends_with(".c"),
        OverlaySourceObjectKind::Assembly => path.ends_with(".s") || path.ends_with(".S"),
        OverlaySourceObjectKind::PrebuiltObject => path.ends_with(".o"),
    };
    if invalid || !extension_matches {
        return Err(OverlaySourceCatalogError::at_line(
            line,
            "caminho relativo inválido ou extensão incompatível com o tipo de objeto",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{OverlaySourceCatalog, OverlaySourceObjectKind};

    #[test]
    fn bundled_catalog_matches_the_pinned_arm9_linker_inventory() {
        let catalog = OverlaySourceCatalog::bundled().expect("catálogo versionado válido");

        assert_eq!(catalog.upstream_repository(), "pret/pokeplatinum");
        assert_eq!(
            catalog.upstream_revision(),
            "79f40c44924565dc1e88a498db9728f633dabe01"
        );
        assert_eq!(catalog.processor(), "ARM9");
        assert_eq!(catalog.sections().len(), 122);
        assert_eq!(catalog.object_count(), 662);
        assert_eq!(
            catalog.object_count_by_kind(OverlaySourceObjectKind::CSource),
            661
        );
        assert_eq!(
            catalog.object_count_by_kind(OverlaySourceObjectKind::PrebuiltObject),
            1
        );
        assert_eq!(
            catalog.object_count_by_kind(OverlaySourceObjectKind::Assembly),
            0
        );
    }

    #[test]
    fn maps_the_numeric_source_directory_to_its_actual_linker_symbol() {
        let catalog = OverlaySourceCatalog::bundled().expect("catálogo válido");
        let gym_features = catalog
            .section_by_linker_name("gym_features")
            .expect("seção simbólica gym_features");

        assert_eq!(gym_features.lsf_order(), 8);
        assert_eq!(gym_features.object_count(), 1);
        assert_eq!(
            gym_features.objects()[0].path(),
            "src/overlay008/gym_features.c"
        );
        assert!(catalog.section_by_linker_name("overlay8").is_none());
    }

    #[test]
    fn preserves_empty_placeholder_sections_in_the_catalog() {
        let catalog = OverlaySourceCatalog::bundled().expect("catálogo válido");
        let dummy = catalog
            .section_by_linker_name("dummy1")
            .expect("seção placeholder");

        assert_eq!(dummy.lsf_order(), 0);
        assert!(dummy.objects().is_empty());
        assert_eq!(
            catalog
                .section_by_linker_name("dummy7")
                .expect("último placeholder")
                .lsf_order(),
            103
        );
    }

    #[test]
    fn rejects_source_paths_that_escape_the_upstream_tree() {
        let original = include_str!("../overlay_sources.tsv");
        let altered = original.replace("src/dummy/dummy.c", "../dummy.c");
        assert_ne!(original, altered);
        assert!(OverlaySourceCatalog::parse(&altered).is_err());
    }

    #[test]
    fn rejects_a_catalog_with_a_non_contiguous_lsf_order() {
        let original = include_str!("../overlay_sources.tsv");
        let altered = original.replacen("section\t1\tdummy2", "section\t2\tdummy2", 1);
        assert_ne!(original, altered);
        assert!(OverlaySourceCatalog::parse(&altered).is_err());
    }
}
