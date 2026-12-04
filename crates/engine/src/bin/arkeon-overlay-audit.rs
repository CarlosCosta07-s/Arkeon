//! Auditor estático do manifesto de funções nativas de overlays.
//!
//! A ferramenta valida proveniência, IDs, nomes host e tipos de símbolo. Ela
//! não invoca funções, não constrói trampolines e não executa código guest.

use std::env;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use arkeon_engine::overlay_dispatch::{OverlayFunctionManifest, OverlayHostSymbolTable};
use arkeon_pokeplatinum::overlay_catalog::{OverlayIdMap, OverlaySourceCatalog};

const MAX_ID_MAP_BYTES: usize = 1024 * 1024;
const MAX_FUNCTION_MANIFEST_BYTES: usize = 8 * 1024 * 1024;
const MAX_HOST_SYMBOL_INVENTORY_BYTES: usize = 16 * 1024 * 1024;

const USAGE: &str = concat!(
    "Uso:\n",
    "  cargo run -p arkeon-engine --bin arkeon-overlay-audit -- \\\n",
    "    <overlay-id-map.tsv> <overlay-function-manifest.tsv> <host-symbols.nm>\n\n",
    "Os três arquivos devem corresponder à mesma revisão do catálogo ARM9."
);

#[derive(Debug, PartialEq, Eq)]
struct AuditReport {
    upstream_repository: String,
    upstream_revision: String,
    processor: String,
    overlay_binding_count: usize,
    function_count: usize,
    host_symbol_count: usize,
}

fn main() -> ExitCode {
    let args: Vec<PathBuf> = env::args_os().skip(1).map(PathBuf::from).collect();

    if args.len() == 1 && args[0].as_os_str().to_str() == Some("--help") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }

    if args.len() != 3 {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }

    match audit_files(&args) {
        Ok(report) => {
            println!(
                "Manifesto validado: {} função(ões), {} símbolo(s) no inventário, \
                 {} associação(ões) de overlay; origem {}@{} ({})",
                report.function_count,
                report.host_symbol_count,
                report.overlay_binding_count,
                report.upstream_repository,
                report.upstream_revision,
                report.processor
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("Falha na auditoria de overlays: {error}");
            ExitCode::FAILURE
        }
    }
}

fn audit_files(paths: &[PathBuf]) -> Result<AuditReport, String> {
    let id_map_text = read_bounded_text(&paths[0], MAX_ID_MAP_BYTES, "mapa de IDs")?;
    let function_manifest_text = read_bounded_text(
        &paths[1],
        MAX_FUNCTION_MANIFEST_BYTES,
        "manifesto de funções",
    )?;
    let host_symbols_text = read_bounded_text(
        &paths[2],
        MAX_HOST_SYMBOL_INVENTORY_BYTES,
        "inventário de símbolos host",
    )?;

    audit_contents(&id_map_text, &function_manifest_text, &host_symbols_text)
}

fn read_bounded_text(path: &Path, max_bytes: usize, description: &str) -> Result<String, String> {
    if path.as_os_str().to_str() == Some("-") {
        return read_bounded_reader(io::stdin().lock(), max_bytes, "entrada padrão", description);
    }

    let file = File::open(path).map_err(|error| {
        format!(
            "não foi possível abrir {} ({description}): {error}",
            path.display()
        )
    })?;
    read_bounded_reader(file, max_bytes, &path.display().to_string(), description)
}

fn read_bounded_reader(
    reader: impl Read,
    max_bytes: usize,
    source: &str,
    description: &str,
) -> Result<String, String> {
    let limit = u64::try_from(max_bytes)
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    let mut bytes = Vec::new();
    reader
        .take(limit)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("não foi possível ler {source} ({description}): {error}"))?;

    if bytes.len() > max_bytes {
        return Err(format!(
            "{source} ({description}) excede o limite de {max_bytes} bytes"
        ));
    }

    String::from_utf8(bytes)
        .map_err(|error| format!("{source} ({description}) não é UTF-8 válido: {error}"))
}

fn audit_contents(
    id_map_text: &str,
    function_manifest_text: &str,
    host_symbols_text: &str,
) -> Result<AuditReport, String> {
    let catalog =
        OverlaySourceCatalog::bundled().map_err(|error| format!("catálogo ARM9: {error}"))?;
    let id_map = OverlayIdMap::parse(id_map_text, &catalog)
        .map_err(|error| format!("mapa de IDs: {error}"))?;
    let manifest = OverlayFunctionManifest::parse(function_manifest_text, &catalog, &id_map)
        .map_err(|error| format!("manifesto de funções: {error}"))?;
    let host_symbols = OverlayHostSymbolTable::parse_posix_nm(host_symbols_text)
        .map_err(|error| format!("inventário de símbolos: {error}"))?;
    let validation = manifest
        .verify_host_symbols(&host_symbols)
        .map_err(|error| format!("símbolos host: {error}"))?;

    Ok(AuditReport {
        upstream_repository: manifest.upstream_repository().to_owned(),
        upstream_revision: manifest.upstream_revision().to_owned(),
        processor: catalog.processor().to_owned(),
        overlay_binding_count: id_map.bindings().len(),
        function_count: validation.function_count(),
        host_symbol_count: host_symbols.len(),
    })
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use arkeon_pokeplatinum::overlay_catalog::OverlaySourceCatalog;

    use std::io::Cursor;

    use super::{audit_contents, read_bounded_reader};

    fn synthetic_inputs() -> (String, String, String) {
        let catalog = OverlaySourceCatalog::bundled().expect("catálogo versionado válido");
        let mut id_map = String::from(
            "ARKEON_OVERLAY_ID_MAP\t1\n\
             upstream\tpret/pokeplatinum\n\
             revision\t",
        );
        id_map.push_str(catalog.upstream_revision());
        id_map.push_str("\nprocessor\tARM9\n");

        let mut selected_id = None;
        let mut selected_name = None;
        for (index, section) in catalog.sections().iter().enumerate() {
            let id = 4096_u32 + u32::try_from(index).expect("índice do catálogo cabe em u32");
            writeln!(&mut id_map, "binding\t{id}\t{}", section.linker_name())
                .expect("escrever fixture em String");
            if index == 0 {
                selected_id = Some(id);
                selected_name = Some(section.linker_name().to_owned());
            }
        }

        let manifest = format!(
            "ARKEON_OVERLAY_FUNCTION_MANIFEST\t1\n\
             upstream\tpret/pokeplatinum\n\
             revision\t{}\n\
             processor\tARM9\n\
             function\t{}\t{}\t02001000\tarkeon_overlay_audit_fixture",
            catalog.upstream_revision(),
            selected_id.expect("o catálogo contém seções"),
            selected_name.expect("o catálogo contém seções")
        );
        let symbols = String::from("arkeon_overlay_audit_fixture T 1000 20\n");

        (id_map, manifest, symbols)
    }

    #[test]
    fn bounded_reader_accepts_input_at_the_exact_limit() {
        let text = read_bounded_reader(Cursor::new(b"abc"), 3, "fixture", "teste")
            .expect("entrada dentro do limite");

        assert_eq!(text, "abc");
    }

    #[test]
    fn bounded_reader_rejects_input_over_the_limit() {
        let error = read_bounded_reader(Cursor::new(b"abcd"), 3, "fixture", "teste")
            .expect_err("entrada maior que o limite deve ser recusada");

        assert!(error.contains("excede o limite de 3 bytes"));
    }

    #[test]
    fn bounded_reader_rejects_non_utf8_input() {
        let error = read_bounded_reader(Cursor::new([0xFF_u8, 0xFE]), 2, "fixture", "teste")
            .expect_err("entrada não UTF-8 deve ser recusada");

        assert!(error.contains("não é UTF-8 válido"));
    }

    #[test]
    fn audits_catalog_id_map_function_manifest_and_host_symbols_together() {
        let (id_map, manifest, symbols) = synthetic_inputs();

        let report = audit_contents(&id_map, &manifest, &symbols)
            .expect("pipeline sintético completo válido");

        assert_eq!(report.upstream_repository, "pret/pokeplatinum");
        assert_eq!(report.processor, "ARM9");
        assert_eq!(report.overlay_binding_count, 122);
        assert_eq!(report.function_count, 1);
        assert_eq!(report.host_symbol_count, 1);
    }

    #[test]
    fn rejects_a_manifest_symbol_that_is_present_only_as_data() {
        let (id_map, manifest, _) = synthetic_inputs();
        let data_symbol = "arkeon_overlay_audit_fixture D 1000 20";

        let error = audit_contents(&id_map, &manifest, data_symbol)
            .expect_err("símbolo de dados não pode validar função");

        assert!(error.contains("não é código/texto"));
    }

    #[test]
    fn rejects_a_manifest_symbol_missing_from_the_host_inventory() {
        let (id_map, manifest, _) = synthetic_inputs();

        let error =
            audit_contents(&id_map, &manifest, "").expect_err("símbolo ausente deve ser recusado");

        assert!(error.contains("não encontrado no artefato host"));
    }

    #[test]
    fn rejects_an_id_map_from_a_different_revision() {
        let (id_map, manifest, symbols) = synthetic_inputs();
        let altered_map = id_map.replacen(
            "79f40c44924565dc1e88a498db9728f633dabe01",
            "0000000000000000000000000000000000000000",
            1,
        );

        let error = audit_contents(&altered_map, &manifest, &symbols)
            .expect_err("mapa de revisão incompatível deve ser recusado");

        assert!(error.contains("revisão do mapa não corresponde ao catálogo"));
    }
}
