//! Verifica a proveniência de overlays e compila os probes host de Platinum.

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const PINNED_UPSTREAM_REVISION: &str = "79f40c44924565dc1e88a498db9728f633dabe01";
const PINNED_UPSTREAM_REPOSITORY: &str = "pret/pokeplatinum";

#[derive(Debug)]
struct LinkerSection {
    name: String,
    objects: Vec<String>,
}

fn parse_linker_sections(input: &str) -> Result<Vec<LinkerSection>, String> {
    let mut sections = Vec::new();
    let mut lines = input.lines().enumerate().peekable();

    while let Some((header_line_number, header_line)) = lines.next() {
        let header_code = header_line.split("//").next().unwrap_or("").trim();
        let Some(header) = header_code.strip_prefix("Overlay ") else {
            continue;
        };
        let name = header.split_whitespace().next().ok_or_else(|| {
            format!(
                "nome de Overlay ausente na linha {}",
                header_line_number + 1
            )
        })?;

        let mut depth =
            header_code.matches('{').count() as isize - header_code.matches('}').count() as isize;
        let mut started = depth > 0;
        let mut closed = false;
        let mut objects = Vec::new();

        for (body_line_number, body_line) in lines.by_ref() {
            let body_code = body_line.split("//").next().unwrap_or("").trim();
            let opening = body_code.matches('{').count() as isize;
            let closing = body_code.matches('}').count() as isize;
            if opening > 0 {
                started = true;
            }

            if started {
                if let Some(object) = body_code.strip_prefix("Object ") {
                    let path = object.split_whitespace().next().ok_or_else(|| {
                        format!("Object sem caminho na linha {}", body_line_number + 1)
                    })?;
                    objects.push(path.to_owned());
                }
                depth += opening - closing;
                if depth == 0 {
                    closed = true;
                    break;
                }
                if depth < 0 {
                    return Err(format!(
                        "bloco Overlay {name} fecha incorretamente na linha {}",
                        body_line_number + 1
                    ));
                }
            }
        }

        if !closed {
            return Err(format!(
                "bloco Overlay {name} iniciado na linha {} não foi fechado",
                header_line_number + 1
            ));
        }
        sections.push(LinkerSection {
            name: name.to_owned(),
            objects,
        });
    }

    if sections.is_empty() {
        return Err("main.lsf.in não contém seções Overlay".to_owned());
    }
    Ok(sections)
}

fn parse_catalog_sections(input: &str) -> Result<Vec<LinkerSection>, String> {
    const HEADER: &str = "ARKEON_OVERLAY_SOURCE_CATALOG\t1";
    if input.len() > 8 * 1024 * 1024 {
        return Err("overlay_sources.tsv excede o limite de tamanho".to_owned());
    }

    let lines: Vec<_> = input.lines().collect();
    if lines.first().copied() != Some(HEADER) {
        return Err("overlay_sources.tsv tem cabeçalho/schema incompatível".to_owned());
    }

    let parse_metadata = |index: usize, key: &str| -> Result<&str, String> {
        let line = lines
            .get(index)
            .ok_or_else(|| format!("metadado {key} ausente"))?;
        let mut fields = line.split('\t');
        if fields.next() != Some(key) {
            return Err(format!("metadado {key} fora da posição esperada"));
        }
        let value = fields
            .next()
            .ok_or_else(|| format!("valor do metadado {key} ausente"))?;
        if value.is_empty() || fields.next().is_some() {
            return Err(format!("metadado {key} malformado"));
        }
        Ok(value)
    };

    let upstream = parse_metadata(1, "upstream")?;
    let revision = parse_metadata(2, "revision")?;
    let processor = parse_metadata(3, "processor")?;
    if upstream != PINNED_UPSTREAM_REPOSITORY
        || revision != PINNED_UPSTREAM_REVISION
        || processor != "ARM9"
    {
        return Err("proveniência do TSV não corresponde ao upstream ARM9 fixado".to_owned());
    }

    let mut sections = Vec::new();
    let mut expected_counts = Vec::new();
    let mut seen_names = BTreeSet::new();
    let mut seen_paths = BTreeSet::new();
    let mut object_phase = false;

    for (line_index, line) in lines.iter().enumerate().skip(4) {
        let line_number = line_index + 1;
        let fields: Vec<_> = line.split('\t').collect();
        match fields.first().copied() {
            Some("section") => {
                if object_phase || fields.len() != 4 {
                    return Err(format!("registro section inválido na linha {line_number}"));
                }
                if sections.len() >= 512 {
                    return Err("overlay_sources.tsv excede 512 seções".to_owned());
                }
                let order = fields[1]
                    .parse::<usize>()
                    .map_err(|_| format!("ordem LSF inválida na linha {line_number}"))?;
                if order != sections.len() {
                    return Err(format!("ordem LSF não contígua na linha {line_number}"));
                }
                let name = fields[2];
                if name.is_empty()
                    || !name
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                    || !seen_names.insert(name.to_owned())
                {
                    return Err(format!(
                        "nome de seção inválido/duplicado na linha {line_number}"
                    ));
                }
                let count = fields[3]
                    .parse::<usize>()
                    .map_err(|_| format!("contagem Object inválida na linha {line_number}"))?;
                if count > 65_536 {
                    return Err(format!(
                        "contagem Object excede o limite na linha {line_number}"
                    ));
                }
                expected_counts.push(count);
                sections.push(LinkerSection {
                    name: name.to_owned(),
                    objects: Vec::new(),
                });
            }
            Some("object") => {
                object_phase = true;
                if fields.len() != 5 {
                    return Err(format!("registro object malformado na linha {line_number}"));
                }
                let order = fields[1]
                    .parse::<usize>()
                    .map_err(|_| format!("referência de seção inválida na linha {line_number}"))?;
                let object_index = fields[2]
                    .parse::<usize>()
                    .map_err(|_| format!("índice de objeto inválido na linha {line_number}"))?;
                let section = sections
                    .get_mut(order)
                    .ok_or_else(|| format!("seção inexistente na linha {line_number}"))?;
                if object_index != section.objects.len() {
                    return Err(format!(
                        "índice de objeto não contíguo na linha {line_number}"
                    ));
                }
                let path = fields[4];
                let extension_matches = match fields[3] {
                    "c" => path.ends_with(".c"),
                    "s" => path.ends_with(".s") || path.ends_with(".S"),
                    "o" => path.ends_with(".o"),
                    _ => false,
                };
                let path_is_safe = !path.is_empty()
                    && !path.starts_with('/')
                    && !path.contains('\\')
                    && !path.contains(':')
                    && !path.chars().any(char::is_control)
                    && !path
                        .split('/')
                        .any(|part| part.is_empty() || part == "." || part == "..");
                if !extension_matches || !path_is_safe || !seen_paths.insert(path.to_owned()) {
                    return Err(format!(
                        "tipo/caminho de Object inválido ou duplicado na linha {line_number}"
                    ));
                }
                section.objects.push(path.to_owned());
            }
            _ => {
                return Err(format!(
                    "tipo de registro desconhecido na linha {line_number}"
                ));
            }
        }
    }

    if sections.is_empty() {
        return Err("overlay_sources.tsv não contém seções".to_owned());
    }
    for (section, expected_count) in sections.iter().zip(expected_counts) {
        if section.objects.len() != expected_count {
            return Err(format!(
                "seção {} declara {expected_count} Object, mas registra {}",
                section.name,
                section.objects.len()
            ));
        }
    }
    Ok(sections)
}

fn parse_sbin_names(path: &Path) -> Result<BTreeSet<String>, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("não foi possível ler {}: {error}", path.display()))?;
    let mut names = BTreeSet::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (_, file_name) = line
            .split_once('*')
            .ok_or_else(|| format!("linha {} inválida em {}", index + 1, path.display()))?;
        let file_name = file_name.trim();
        let name = file_name.strip_suffix(".sbin").ok_or_else(|| {
            format!(
                "arquivo sem extensão .sbin na linha {} de {}",
                index + 1,
                path.display()
            )
        })?;
        if name.is_empty() || !names.insert(name.to_owned()) {
            return Err(format!("nome .sbin vazio/duplicado em {}", path.display()));
        }
    }
    Ok(names)
}

fn validate_overlay_source_catalog(
    catalog_path: &Path,
    lsf_path: &Path,
    shared_hashes_path: &Path,
    rev0_hashes_path: &Path,
    rev1_hashes_path: &Path,
    rom_ini_path: &Path,
) -> Result<(), String> {
    let catalog_text = fs::read_to_string(catalog_path)
        .map_err(|error| format!("não foi possível ler {}: {error}", catalog_path.display()))?;
    let lsf_text = fs::read_to_string(lsf_path)
        .map_err(|error| format!("não foi possível ler {}: {error}", lsf_path.display()))?;

    let expected = parse_linker_sections(&lsf_text)?;
    let actual = parse_catalog_sections(&catalog_text)?;
    if expected.len() != actual.len() {
        return Err(format!(
            "quantidade de seções diverge: LSF {}, catálogo {}",
            expected.len(),
            actual.len()
        ));
    }
    for (section_index, (source, catalog)) in expected.iter().zip(&actual).enumerate() {
        if source.name != catalog.name || source.objects != catalog.objects {
            return Err(format!(
                "seção LSF {} difere do catálogo: fonte {}, catálogo {}",
                section_index, source.name, catalog.name
            ));
        }
    }

    let mut linked_names = parse_sbin_names(shared_hashes_path)?;
    if !linked_names.remove("main") {
        return Err("sbins_shared.sha1 não declara main.sbin".to_owned());
    }
    linked_names.extend(parse_sbin_names(rev0_hashes_path)?);
    linked_names.extend(parse_sbin_names(rev1_hashes_path)?);

    let lsf_names: BTreeSet<_> = expected
        .iter()
        .map(|section| section.name.clone())
        .collect();
    if lsf_names != linked_names {
        return Err(format!(
            "nomes de seção LSF divergem dos outputs sbin (LSF {}, outputs {})",
            lsf_names.len(),
            linked_names.len()
        ));
    }

    let rom_ini = fs::read_to_string(rom_ini_path)
        .map_err(|error| format!("não foi possível ler {}: {error}", rom_ini_path.display()))?;
    if !rom_ini.contains("definitions   = main_defs.sbin")
        || !rom_ini.contains("overlay-table = main_table.sbin")
    {
        return Err("rom_rev1.ini não referencia main_defs.sbin/main_table.sbin".to_owned());
    }

    println!(
        "cargo:warning=catálogo ARM9 validado: {} seções, {} objetos; revisão {}",
        actual.len(),
        actual
            .iter()
            .map(|section| section.objects.len())
            .sum::<usize>(),
        PINNED_UPSTREAM_REVISION
    );
    Ok(())
}

fn main() {
    let manifest_dir = PathBuf::from(
        env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR deve estar definido"),
    );
    let workspace_root = manifest_dir.join("../..");
    let upstream_root = workspace_root.join("external/pokeplatinum");
    let upstream_source_dir = upstream_root.join("src");
    let upstream_include_dir = upstream_root.join("include");

    let upstream_paths = [
        upstream_source_dir.join("coins.c"),
        upstream_include_dir.join("coins.h"),
        upstream_include_dir.join("save_player.h"),
        upstream_include_dir.join("game_options.h"),
        upstream_include_dir.join("play_time.h"),
        upstream_include_dir.join("savedata.h"),
        upstream_include_dir.join("constants/heap.h"),
        upstream_include_dir.join("constants/game_options.h"),
        upstream_include_dir.join("constants/savedata/save_table.h"),
        upstream_include_dir.join("constants/savedata/savedata.h"),
        upstream_include_dir.join("trainer_info.h"),
        upstream_include_dir.join("constants/string.h"),
        upstream_include_dir.join("string_gf.h"),
        upstream_include_dir.join("charcode.h"),
    ];

    for path in &upstream_paths {
        if !path.is_file() {
            panic!(
                "fonte pret/pokeplatinum ausente: {}. Execute scripts/sync_pokeplatinum.sh antes do build.",
                path.display()
            );
        }
        println!("cargo:rerun-if-changed={}", path.display());
    }

    let overlay_metadata_paths = [
        upstream_root.join("platinum.us/main.lsf.in"),
        upstream_root.join("platinum.us/sbins_shared.sha1"),
        upstream_root.join("platinum.us/sbins_rev0.sha1"),
        upstream_root.join("platinum.us/sbins_rev1.sha1"),
        upstream_root.join("platinum.us/rom_rev1.ini"),
    ];
    for path in &overlay_metadata_paths {
        if !path.is_file() {
            panic!(
                "metadado de overlay ausente: {}. Execute scripts/sync_pokeplatinum.sh.",
                path.display()
            );
        }
        println!("cargo:rerun-if-changed={}", path.display());
    }

    let catalog_path = manifest_dir.join("overlay_sources.tsv");
    if !catalog_path.is_file() {
        panic!("catálogo de overlays ausente: {}", catalog_path.display());
    }
    println!("cargo:rerun-if-changed={}", catalog_path.display());

    validate_overlay_source_catalog(
        &catalog_path,
        &overlay_metadata_paths[0],
        &overlay_metadata_paths[1],
        &overlay_metadata_paths[2],
        &overlay_metadata_paths[3],
        &overlay_metadata_paths[4],
    )
    .unwrap_or_else(|error| panic!("auditoria de overlays Platinum falhou: {error}"));

    println!("cargo:rerun-if-changed=src/coins_upstream.c");
    println!("cargo:rerun-if-changed=src/player_save_layout.c");
    println!("cargo:rerun-if-changed=src/save_data_layout.c");
    println!("cargo:rerun-if-changed=src/nitro_fs_host_layout_probe.c");
    println!("cargo:rerun-if-changed=shims/nitro.h");
    println!("cargo:rerun-if-changed=shims/nitro/fs/file.h");
    println!("cargo:rerun-if-changed=shims/nitro/fs/archive.h");

    cc::Build::new()
        .file("src/coins_upstream.c")
        .file("src/player_save_layout.c")
        .file("src/save_data_layout.c")
        .file("src/nitro_fs_host_layout_probe.c")
        .include("shims")
        .include(upstream_include_dir)
        .include(upstream_source_dir)
        .std("c11")
        .warnings(true)
        .extra_warnings(true)
        .flag_if_supported("-Werror")
        .compile("arkeon_pokeplatinum");
}
