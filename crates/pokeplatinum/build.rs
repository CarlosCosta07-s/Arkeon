//! Verifica a proveniência de overlays e compila os probes host de Platinum.

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const PINNED_UPSTREAM_REVISION: &str = "79f40c44924565dc1e88a498db9728f633dabe01";
const PINNED_UPSTREAM_REPOSITORY: &str = "pret/pokeplatinum";

const SAVE_TABLE_SIZE_SOURCES: [(&str, &str); 38] = [
    ("SystemData_SaveSize", "system_data.c"),
    ("Player_SaveSize", "save_player.c"),
    ("Party_SaveSize", "party.c"),
    ("Bag_SaveSize", "bag.c"),
    ("VarsFlags_SaveSize", "vars_flags.c"),
    ("Poketch_SaveSize", "poketch.c"),
    ("FieldOverworldState_Size", "field_overworld_state.c"),
    ("Pokedex_SaveSize", "pokedex.c"),
    ("Daycare_SaveSize", "daycare_save.c"),
    ("PalPad_SaveSize", "pal_pad.c"),
    ("MiscSaveBlock_SaveSize", "savedata_misc.c"),
    ("FieldOverworldSave_Size", "field_overworld_state.c"),
    ("Underground_SaveSize", "underground.c"),
    ("BattleRegulation_SaveSize", "battle_regulation.c"),
    ("ImageClips_SaveSize", "unk_020298BC.c"),
    ("Mailbox_SaveSize", "mail.c"),
    ("PoffinCase_SaveSize", "poffin.c"),
    ("RecordMixedRNG_SaveSize", "record_mixed_rng.c"),
    ("Journal_SaveSize", "journal.c"),
    ("TrainerCaseSaveData_Size", "trainer_case_save_data.c"),
    ("GameRecords_SaveSize", "game_records.c"),
    ("SealCase_SaveSize", "ball_seal_info.c"),
    ("ChatotCry_SaveSize", "chatot_cry.c"),
    ("BattleFrontierSave_Size", "battle_frontier_save.c"),
    ("Ribbons_SaveSize", "ribbon_save_data.c"),
    ("SpecialEncounter_SaveSize", "special_encounter.c"),
    ("GlobalTrade_SaveSize", "global_trade.c"),
    ("TVBroadcast_SaveSize", "unk_0202E2CC.c"),
    ("Rankings_SaveSize", "rankings.c"),
    ("WiFiList_SaveSize", "wifi_list.c"),
    ("WiFiHistory_SaveSize", "wifi_history_save_data.c"),
    ("MysteryGift_SaveSize", "mystery_gift.c"),
    ("MigratedPokemon_SaveSize", "pal_park_transfers.c"),
    ("LinkContestRecords_SaveSize", "link_contest_records.c"),
    ("UnlockedEasyChatWords_SaveSize", "easy_chat_words.c"),
    ("Email_SaveSize", "unk_02030CE8.c"),
    ("WiFiPlazaQuestion_SaveSize", "wifi_plaza_question_data.c"),
    ("PCBoxes_SaveSize", "pc_boxes.c"),
];

/// Inicializadores originais de gSaveTable, na mesma ordem dos 38 IDs.
const SAVE_TABLE_INIT_FUNCTIONS: [&str; 38] = [
    "SystemData_Clear",
    "Player_Init",
    "Party_Init",
    "Bag_Init",
    "VarsFlags_Init",
    "Poketch_Init",
    "FieldOverworldState_Init",
    "Pokedex_Init",
    "Daycare_Init",
    "PalPad_Init",
    "MiscSaveBlock_Init",
    "FieldOverworldSave_Init",
    "Underground_Init",
    "RegulationBattles_Init",
    "ImageClips_Init",
    "Mailbox_Init",
    "PoffinCase_Init",
    "RecordMixedRNG_Init",
    "Journal_Init10",
    "TrainerCaseSaveData_Init",
    "GameRecords_Init",
    "SealCase_Init",
    "ChatotCry_Init",
    "BattleFrontier_Init",
    "Ribbons_Init",
    "SpecialEncounter_Init",
    "GlobalTrade_Init",
    "TVBroadcast_Init",
    "Rankings_Init",
    "WiFiList_Init",
    "WiFiHistory_Init",
    "MysteryGift_Init",
    "PalParkTransfer_Init",
    "LinkContestRecords_Init",
    "UnlockedEasyChatWords_Init",
    "Email_Init",
    "WiFiPlazaQuestion_Init",
    "PCBoxes_Init",
];

/// InitFuncs Platinum cujos corpos e dependências foram isolados e testados no host.
const HOST_SAFE_SAVE_TABLE_INIT_FUNCTIONS: [&str; 38] = [
    "SystemData_Clear",
    "FieldOverworldSave_Init",
    "Underground_Init",
    "FieldOverworldState_Init",
    "ImageClips_Init",
    "Player_Init",
    "Mailbox_Init",
    "Party_Init",
    "Bag_Init",
    "VarsFlags_Init",
    "Poketch_Init",
    "PalPad_Init",
    "RegulationBattles_Init",
    "Journal_Init10",
    "ChatotCry_Init",
    "Ribbons_Init",
    "GlobalTrade_Init",
    "SpecialEncounter_Init",
    "PalParkTransfer_Init",
    "PoffinCase_Init",
    "TrainerCaseSaveData_Init",
    "SealCase_Init",
    "WiFiPlazaQuestion_Init",
    "Pokedex_Init",
    "Daycare_Init",
    "RecordMixedRNG_Init",
    "GameRecords_Init",
    "TVBroadcast_Init",
    "Rankings_Init",
    "WiFiList_Init",
    "WiFiHistory_Init",
    "MysteryGift_Init",
    "LinkContestRecords_Init",
    "UnlockedEasyChatWords_Init",
    "Email_Init",
    "MiscSaveBlock_Init",
    "BattleFrontier_Init",
    "PCBoxes_Init",
];

/// Funções únicas de tamanho das seis entradas de gExtraSaveTable.
const EXTRA_SAVE_TABLE_SIZE_SOURCES: [(&str, &str); 3] = [
    ("HallOfFame_SaveSize", "hall_of_fame_entries.c"),
    ("BattleHallWinRecords_SaveSize", "battle_hall_win_records.c"),
    ("BattleRecording_SaveSize", "unk_0202F1D4.c"),
];

/// Inicializadores originais de cada linha de gExtraSaveTable.
const EXTRA_SAVE_TABLE_INIT_FUNCTIONS: [&str; 6] = [
    "HallOfFame_Init",
    "BattleHallWinRecords_Init",
    "BattleRecording_Init",
    "BattleRecording_Init",
    "BattleRecording_Init",
    "BattleRecording_Init",
];

#[derive(Debug)]
struct LinkerSection {
    name: String,
    objects: Vec<String>,
}

fn upstream_text_message_index(
    source_dir: &Path,
    bank_name: &str,
    message_symbol: &str,
) -> Result<usize, String> {
    if bank_name.is_empty()
        || !bank_name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
        || message_symbol.is_empty()
        || !message_symbol
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    {
        return Err("nome de banco/símbolo de mensagem inválido".to_owned());
    }

    let repository_root = source_dir
        .parent()
        .ok_or_else(|| "diretório source do upstream não tem raiz pai".to_owned())?;

    // Os bancos de espécies e movimentos são gerados pelos respectivos
    // processadores a partir dos registries versionados, não de JSONs estáticos.
    let generated_registry = match bank_name {
        "species_name" => Some(repository_root.join("generated/species.txt")),
        "move_names_uppercase" => Some(repository_root.join("generated/moves.txt")),
        _ => None,
    };

    if let Some(path) = generated_registry {
        let source = fs::read_to_string(&path)
            .map_err(|error| format!("não foi possível ler {}: {error}", path.display()))?;
        if source.len() > 2 * 1024 * 1024 {
            return Err(format!(
                "registry de mensagens {} excede o limite de 2 MiB",
                path.display()
            ));
        }

        let entries: Vec<&str> = source
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect();
        let count = match bank_name {
            "species_name" => entries.len(),
            "move_names_uppercase" => {
                if entries.last() != Some(&"MAX_MOVES") {
                    return Err(format!(
                        "{} não termina no sentinel MAX_MOVES esperado",
                        path.display()
                    ));
                }
                entries.len() - 1
            }
            _ => unreachable!("registry gerado limitado pelo match acima"),
        };
        if count == 0 || count > u16::MAX as usize {
            return Err(format!(
                "quantidade de mensagens inválida ({count}) no registry {}",
                path.display()
            ));
        }
        println!("cargo:rerun-if-changed={}", path.display());
        return Ok(count);
    }

    let path = repository_root
        .join("res")
        .join("text")
        .join(format!("{bank_name}.json"));
    let source = fs::read_to_string(&path)
        .map_err(|error| format!("não foi possível ler {}: {error}", path.display()))?;
    if source.len() > 8 * 1024 * 1024 {
        return Err(format!(
            "JSON de mensagens {} excede o limite de 8 MiB",
            path.display()
        ));
    }

    let messages_marker = source
        .find("\"messages\"")
        .ok_or_else(|| format!("{} não contém a lista messages", path.display()))?;
    let messages_start = source[messages_marker..]
        .find('[')
        .map(|offset| messages_marker + offset + 1)
        .ok_or_else(|| format!("{} contém messages sem array", path.display()))?;

    let messages = &source[messages_start..];
    let symbol_marker = format!("\"id\": \"{message_symbol}\"");
    let symbol_position = messages
        .find(&symbol_marker)
        .ok_or_else(|| format!("símbolo {message_symbol} não existe em {}", path.display()))?;
    if messages[symbol_position + symbol_marker.len()..].contains(&symbol_marker) {
        return Err(format!(
            "símbolo {message_symbol} aparece mais de uma vez em {}",
            path.display()
        ));
    }

    let index = messages[..symbol_position].matches("\"id\":").count();
    if index > u16::MAX as usize {
        return Err(format!(
            "índice de mensagem {message_symbol} excede u16 em {}",
            path.display()
        ));
    }

    println!("cargo:rerun-if-changed={}", path.display());
    Ok(index)
}

fn append_text_message_define(
    generated_unit: &mut String,
    source_dir: &Path,
    bank_name: &str,
    message_symbol: &str,
) -> Result<(), String> {
    let index = upstream_text_message_index(source_dir, bank_name, message_symbol)?;
    generated_unit.push_str(&format!("#define {message_symbol} {index}\n"));
    Ok(())
}

fn upstream_text_message_count(source_dir: &Path, bank_name: &str) -> Result<usize, String> {
    if bank_name.is_empty()
        || !bank_name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
    {
        return Err("nome de banco de mensagens inválido".to_owned());
    }

    let repository_root = source_dir
        .parent()
        .ok_or_else(|| "diretório source do upstream não tem raiz pai".to_owned())?;

    // Estes dois bancos são gerados de registries, não possuem JSON próprio.
    let generated_registry = match bank_name {
        "species_name" => Some(repository_root.join("generated/species.txt")),
        "move_names_uppercase" => Some(repository_root.join("generated/moves.txt")),
        _ => None,
    };

    if let Some(path) = generated_registry {
        let source = fs::read_to_string(&path)
            .map_err(|error| format!("não foi possível ler {}: {error}", path.display()))?;
        if source.len() > 2 * 1024 * 1024 {
            return Err(format!(
                "registry de mensagens {} excede o limite de 2 MiB",
                path.display()
            ));
        }
        let entries: Vec<&str> = source
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect();
        let count = match bank_name {
            "species_name" => entries.len(),
            "move_names_uppercase" => {
                if entries.last() != Some(&"MAX_MOVES") {
                    return Err(format!(
                        "{} não termina no sentinel MAX_MOVES esperado",
                        path.display()
                    ));
                }
                entries.len() - 1
            }
            _ => unreachable!("registry gerado limitado pelo match acima"),
        };
        if count == 0 || count > u16::MAX as usize {
            return Err(format!(
                "quantidade de mensagens inválida ({count}) no registry {}",
                path.display()
            ));
        }
        println!("cargo:rerun-if-changed={}", path.display());
        return Ok(count);
    }
    let path = repository_root
        .join("res")
        .join("text")
        .join(format!("{bank_name}.json"));
    let source = fs::read_to_string(&path)
        .map_err(|error| format!("não foi possível ler {}: {error}", path.display()))?;
    if source.len() > 8 * 1024 * 1024 {
        return Err(format!(
            "JSON de mensagens {} excede o limite de 8 MiB",
            path.display()
        ));
    }

    let messages_marker = source
        .find("\"messages\"")
        .ok_or_else(|| format!("{} não contém a lista messages", path.display()))?;
    let messages_start = source[messages_marker..]
        .find('[')
        .map(|offset| messages_marker + offset)
        .ok_or_else(|| format!("{} contém messages sem array", path.display()))?;

    let bytes = source.as_bytes();
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut messages_end = None;

    for (offset, byte) in bytes.iter().enumerate().skip(messages_start) {
        if in_string {
            if escaped {
                escaped = false;
            } else if *byte == b'\\' {
                escaped = true;
            } else if *byte == b'"' {
                in_string = false;
            }
            continue;
        }

        match *byte {
            b'"' => in_string = true,
            b'[' => depth += 1,
            b']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    messages_end = Some(offset);
                    break;
                }
            }
            _ => {}
        }
    }

    let messages_end = messages_end
        .ok_or_else(|| format!("array messages não foi fechado em {}", path.display()))?;
    let message_array = &source[messages_start..=messages_end];
    let count = message_array.matches("\"id\":").count();
    if count == 0 || count > u16::MAX as usize {
        return Err(format!(
            "quantidade de mensagens inválida ({count}) no banco {}",
            path.display()
        ));
    }

    println!("cargo:rerun-if-changed={}", path.display());
    Ok(count)
}

fn append_easy_chat_text_bank_counts(
    generated_unit: &mut String,
    source_dir: &Path,
) -> Result<(), String> {
    for (bank_name, macro_name) in [
        ("species_name", "TEXT_BANK_SPECIES_NAME_ENTRY_COUNT"),
        (
            "move_names_uppercase",
            "TEXT_BANK_MOVE_NAMES_UPPERCASE_ENTRY_COUNT",
        ),
        (
            "pokemon_type_names",
            "TEXT_BANK_POKEMON_TYPE_NAMES_ENTRY_COUNT",
        ),
        (
            "ability_names_uppercase",
            "TEXT_BANK_ABILITY_NAMES_UPPERCASE_ENTRY_COUNT",
        ),
        ("trainer_words", "TEXT_BANK_TRAINER_WORDS_ENTRY_COUNT"),
        ("people_words", "TEXT_BANK_PEOPLE_WORDS_ENTRY_COUNT"),
        ("greetings", "TEXT_BANK_GREETINGS_ENTRY_COUNT"),
        ("lifestyle_words", "TEXT_BANK_LIFESTYLE_WORDS_ENTRY_COUNT"),
        ("feelings", "TEXT_BANK_FEELINGS_ENTRY_COUNT"),
        ("tough_words", "TEXT_BANK_TOUGH_WORDS_ENTRY_COUNT"),
        ("union_words", "TEXT_BANK_UNION_WORDS_ENTRY_COUNT"),
    ] {
        let count = upstream_text_message_count(source_dir, bank_name)?;
        generated_unit.push_str(&format!("#define {macro_name} {count}\n"));
    }

    Ok(())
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

#[derive(Debug, Clone, Copy)]
struct VarsFlagsSaveLayout {
    vars_start: u16,
    vars_end: u16,
    size_contest_record: u16,
    num_flags: usize,
}

fn parse_enum_integer(input: &str) -> Option<u32> {
    let value = input.trim();
    if let Some(hex) = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
    {
        u32::from_str_radix(hex, 16).ok()
    } else {
        value.parse::<u32>().ok()
    }
}

fn parse_vars_flags_save_layout(
    generated_vars: &str,
    vars_flags_header: &str,
) -> Result<VarsFlagsSaveLayout, String> {
    let compact_header: String = vars_flags_header
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect();
    const EXPECTED_STRUCT: &str =
        "typedefstructVarsFlags{u16vars[NUM_VARS];u8flags[NUM_FLAGS/8];}VarsFlags;";
    if !compact_header.contains(EXPECTED_STRUCT) {
        return Err(
            "layout VarsFlags mudou em relação ao contrato vars[NUM_VARS]/flags[NUM_FLAGS / 8]"
                .to_owned(),
        );
    }

    let num_flags = vars_flags_header
        .lines()
        .find_map(|line| {
            let mut fields = line.split_whitespace();
            if fields.next() == Some("#define") && fields.next() == Some("NUM_FLAGS") {
                fields.next().and_then(parse_enum_integer)
            } else {
                None
            }
        })
        .ok_or_else(|| "NUM_FLAGS não foi encontrado em include/vars_flags.h".to_owned())?
        as usize;
    if num_flags == 0 || !num_flags.is_multiple_of(8) {
        return Err(format!("NUM_FLAGS inválido: {num_flags}"));
    }

    let mut values = BTreeMap::<String, u32>::new();
    let mut current: Option<u32> = None;
    let mut vars_start: Option<u32> = None;
    let mut size_contest_record: Option<u32> = None;
    let mut vars_end: Option<u32> = None;

    for (line_index, raw_line) in generated_vars.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let (name, assigned_value) = match line.split_once('=') {
            Some((name, value)) => (name.trim(), Some(value.trim())),
            None => (line, None),
        };

        if name == "VARS_START" {
            let value = assigned_value
                .and_then(parse_enum_integer)
                .ok_or_else(|| format!("VARS_START inválido na linha {}", line_index + 1))?;
            vars_start = Some(value);
            current = Some(value);
            values.insert(name.to_owned(), value);
            continue;
        }
        if vars_start.is_none() {
            continue;
        }
        if name == "VARS_END" {
            vars_end = Some(
                current
                    .and_then(|value| value.checked_add(1))
                    .ok_or_else(|| "VARS_END excede o limite numérico".to_owned())?,
            );
            break;
        }

        let value = if let Some(expression) = assigned_value {
            if let Some(number) = parse_enum_integer(expression) {
                number
            } else {
                *values.get(expression).ok_or_else(|| {
                    format!(
                        "alias {expression} não resolvido para {name} na linha {}",
                        line_index + 1
                    )
                })?
            }
        } else {
            current
                .and_then(|previous| previous.checked_add(1))
                .ok_or_else(|| format!("enumeração excedida na linha {}", line_index + 1))?
        };

        if value > u32::from(u16::MAX) {
            return Err(format!(
                "valor de {name} excede u16 na linha {}",
                line_index + 1
            ));
        }
        if values.insert(name.to_owned(), value).is_some() {
            return Err(format!(
                "identificador duplicado {name} na linha {}",
                line_index + 1
            ));
        }
        current = Some(value);
        if name == "VAR_SIZE_CONTEST_RECORD" {
            size_contest_record = Some(value);
        }
    }

    let vars_start =
        vars_start.ok_or_else(|| "VARS_START ausente em generated/vars_flags.txt".to_owned())?;
    let vars_end =
        vars_end.ok_or_else(|| "VARS_END ausente em generated/vars_flags.txt".to_owned())?;
    let size_contest_record = size_contest_record
        .ok_or_else(|| "VAR_SIZE_CONTEST_RECORD ausente em generated/vars_flags.txt".to_owned())?;

    if vars_end <= vars_start || size_contest_record < vars_start || size_contest_record >= vars_end
    {
        return Err("intervalo de variáveis ou VAR_SIZE_CONTEST_RECORD inválido".to_owned());
    }

    Ok(VarsFlagsSaveLayout {
        vars_start: vars_start as u16,
        vars_end: vars_end as u16,
        size_contest_record: size_contest_record as u16,
        num_flags,
    })
}

fn write_size_contest_save_layout(
    generated_vars_path: &Path,
    vars_flags_header_path: &Path,
    out_dir: &Path,
) -> Result<(), String> {
    let generated_vars = fs::read_to_string(generated_vars_path).map_err(|error| {
        format!(
            "não foi possível ler {}: {error}",
            generated_vars_path.display()
        )
    })?;
    let vars_flags_header = fs::read_to_string(vars_flags_header_path).map_err(|error| {
        format!(
            "não foi possível ler {}: {error}",
            vars_flags_header_path.display()
        )
    })?;
    let layout = parse_vars_flags_save_layout(&generated_vars, &vars_flags_header)?;

    let variable_count = usize::from(layout.vars_end - layout.vars_start);
    let record_index = usize::from(layout.size_contest_record - layout.vars_start);
    let variables_bytes = variable_count * std::mem::size_of::<u16>();
    let flags_bytes = layout.num_flags / 8;
    let page_bytes = variables_bytes + flags_bytes;
    let record_offset = record_index * std::mem::size_of::<u16>();
    if record_offset + std::mem::size_of::<u16>() > variables_bytes {
        return Err("VAR_SIZE_CONTEST_RECORD excede o array VarsFlags.vars".to_owned());
    }

    let generated = format!(
        "// Gerado por crates/pokeplatinum/build.rs a partir da revisão upstream fixada.\n\
         pub(super) const VARS_START: u16 = {};\n\
         pub(super) const VARS_END: u16 = {};\n\
         pub(super) const SIZE_CONTEST_RECORD_ID: u16 = {};\n\
         pub(super) const VARIABLE_COUNT: usize = {};\n\
         pub(super) const FLAGS_COUNT: usize = {};\n\
         pub(super) const VARIABLES_BYTES: usize = {};\n\
         pub(super) const FLAGS_BYTES: usize = {};\n\
         pub(super) const PAGE_BYTES: usize = {};\n\
         pub(super) const RECORD_INDEX: usize = {};\n\
         pub(super) const RECORD_OFFSET: usize = {};\n",
        layout.vars_start,
        layout.vars_end,
        layout.size_contest_record,
        variable_count,
        layout.num_flags,
        variables_bytes,
        flags_bytes,
        page_bytes,
        record_index,
        record_offset,
    );

    fs::create_dir_all(out_dir)
        .map_err(|error| format!("não foi possível criar {}: {error}", out_dir.display()))?;
    fs::write(out_dir.join("size_contest_save_layout.rs"), generated)
        .map_err(|error| format!("não foi possível gerar layout VarsFlags: {error}"))?;
    Ok(())
}

fn write_size_contest_pokemon_data_params(
    params_path: &Path,
    out_dir: &Path,
) -> Result<(), String> {
    let source = fs::read_to_string(params_path)
        .map_err(|error| format!("não foi possível ler {}: {error}", params_path.display()))?;
    if source.len() > 1024 * 1024 {
        return Err("pokemon_data_params.txt excede o limite de tamanho".to_owned());
    }

    let mut values = BTreeMap::<String, u32>::new();
    let mut next_value = 0_u32;
    for (line_index, raw_line) in source.lines().enumerate() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }

        let (name, assigned_value) = match line.split_once('=') {
            Some((name, value)) => (name.trim(), Some(value.trim())),
            None => (line, None),
        };
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
        {
            return Err(format!(
                "identificador inválido em pokemon_data_params.txt na linha {}",
                line_index + 1
            ));
        }

        let value = match assigned_value {
            Some(value) => parse_enum_integer(value).ok_or_else(|| {
                format!(
                    "valor explícito inválido para {name} na linha {}",
                    line_index + 1
                )
            })?,
            None => next_value,
        };
        if values.insert(name.to_owned(), value).is_some() {
            return Err(format!(
                "identificador duplicado {name} em pokemon_data_params.txt"
            ));
        }
        next_value = value
            .checked_add(1)
            .ok_or_else(|| "enum PokemonDataParam excede u32".to_owned())?;
    }

    const REQUIRED: [&str; 8] = [
        "MON_DATA_SPECIES",
        "MON_DATA_PERSONALITY",
        "MON_DATA_HP_IV",
        "MON_DATA_ATK_IV",
        "MON_DATA_DEF_IV",
        "MON_DATA_SPEED_IV",
        "MON_DATA_SPATK_IV",
        "MON_DATA_SPDEF_IV",
    ];

    let mut generated = String::from(
        "// Gerado a partir de generated/pokemon_data_params.txt do upstream fixado.\n",
    );
    for name in REQUIRED {
        let value = values
            .get(name)
            .ok_or_else(|| format!("{name} ausente em pokemon_data_params.txt"))?;
        generated.push_str(&format!("pub(super) const {name}: i32 = {value};\n"));
    }

    fs::create_dir_all(out_dir)
        .map_err(|error| format!("não foi possível criar {}: {error}", out_dir.display()))?;
    fs::write(
        out_dir.join("size_contest_pokemon_data_params.rs"),
        generated,
    )
    .map_err(|error| format!("não foi possível gerar parâmetros PokemonDataParam: {error}"))?;

    let mut c_header = String::from(
        "/* Gerado do upstream fixado; não editar manualmente. */\n#ifndef ARKEON_GENERATED_POKEMON_DATA_PARAMS_H\n#define ARKEON_GENERATED_POKEMON_DATA_PARAMS_H\nenum PokemonDataParam {\n",
    );
    for (name, value) in &values {
        if *value > i32::MAX as u32 {
            return Err(format!("{name} não cabe em enum C int"));
        }
        c_header.push_str(&format!("    {name} = {value},\n"));
    }
    c_header.push_str("};\n#endif\n");
    let generated_dir = out_dir.join("generated");
    fs::create_dir_all(&generated_dir).map_err(|error| {
        format!(
            "não foi possível criar {}: {error}",
            generated_dir.display()
        )
    })?;
    fs::write(generated_dir.join("pokemon_data_params.h"), c_header)
        .map_err(|error| format!("não foi possível gerar enum C PokemonDataParam: {error}"))?;
    Ok(())
}

fn write_c_enum_header(
    source_path: &Path,
    out_dir: &Path,
    header_file: &str,
    enum_name: &str,
    header_guard: &str,
) -> Result<(), String> {
    let source = fs::read_to_string(source_path)
        .map_err(|error| format!("não foi possível ler {}: {error}", source_path.display()))?;
    if source.len() > 1024 * 1024 {
        return Err(format!(
            "{} excede o limite de tamanho",
            source_path.display()
        ));
    }

    let mut values = Vec::<(String, u32)>::new();
    let mut seen = BTreeSet::new();
    let mut values_by_name = BTreeMap::<String, u32>::new();
    let mut next_value = 0_u32;
    for (line_index, raw_line) in source.lines().enumerate() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let (name, assigned_value) = match line.split_once('=') {
            Some((name, value)) => (name.trim(), Some(value.trim())),
            None => (line, None),
        };
        let mut identifier_bytes = name.bytes();
        let valid_identifier = identifier_bytes
            .next()
            .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
            && identifier_bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
        if !valid_identifier {
            return Err(format!(
                "identificador inválido em {} na linha {}",
                source_path.display(),
                line_index + 1
            ));
        }
        if !seen.insert(name.to_owned()) {
            return Err(format!(
                "identificador duplicado {name} em {}",
                source_path.display()
            ));
        }
        let value = match assigned_value {
            Some(value) => match parse_enum_integer(value) {
                Some(value) => value,
                None => *values_by_name.get(value).ok_or_else(|| {
                    format!(
                        "alias {value} não resolvido para {name} em {} na linha {}",
                        source_path.display(),
                        line_index + 1
                    )
                })?,
            },
            None => next_value,
        };
        if value > i32::MAX as u32 {
            return Err(format!("{name} não cabe em enum C int"));
        }
        values_by_name.insert(name.to_owned(), value);
        values.push((name.to_owned(), value));
        next_value = value
            .checked_add(1)
            .ok_or_else(|| format!("enum {enum_name} excede u32"))?;
    }
    if values.is_empty() {
        return Err(format!(
            "{} não contém identificadores",
            source_path.display()
        ));
    }

    let mut generated = format!(
        "/* Gerado do upstream fixado; não editar manualmente. */\n#ifndef {header_guard}\n#define {header_guard}\nenum {enum_name} {{\n"
    );
    for (name, value) in values {
        generated.push_str(&format!("    {name} = {value},\n"));
    }
    generated.push_str("};\n#endif\n");

    let generated_dir = out_dir.join("generated");
    fs::create_dir_all(&generated_dir).map_err(|error| {
        format!(
            "não foi possível criar {}: {error}",
            generated_dir.display()
        )
    })?;
    fs::write(generated_dir.join(header_file), generated)
        .map_err(|error| format!("não foi possível gerar {}: {error}", header_file))?;
    Ok(())
}

fn write_poketch_apps_header(source_path: &Path, out_dir: &Path) -> Result<(), String> {
    let source = fs::read_to_string(source_path)
        .map_err(|error| format!("não foi possível ler {}: {error}", source_path.display()))?;
    if source.len() > 32 * 1024 {
        return Err("poketch_apps.txt excede o limite de tamanho".to_owned());
    }

    let mut values = Vec::<(String, i32)>::new();
    let mut seen = BTreeSet::new();
    let mut next_value = 0_i32;
    for (line_index, raw_line) in source.lines().enumerate() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let (name, assigned) = match line.split_once('=') {
            Some((name, value)) => (name.trim(), Some(value.trim())),
            None => (line, None),
        };
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
            || !seen.insert(name.to_owned())
        {
            return Err(format!(
                "identificador Poketch inválido/duplicado na linha {}",
                line_index + 1
            ));
        }

        let value = match assigned {
            Some("-1") => -1,
            Some(value) => i32::try_from(parse_enum_integer(value).ok_or_else(|| {
                format!("valor inválido para {name} na linha {}", line_index + 1)
            })?)
            .map_err(|_| format!("valor fora de i32 para {name}"))?,
            None => next_value,
        };
        values.push((name.to_owned(), value));
        next_value = value
            .checked_add(1)
            .ok_or_else(|| "enum PoketchAppID excede i32".to_owned())?;
    }
    if values.is_empty() {
        return Err("poketch_apps.txt não contém identificadores".to_owned());
    }

    let mut generated = String::from(
        "/* Gerado do upstream fixado; não editar manualmente. */\n\
         #ifndef ARKEON_GENERATED_POKETCH_APPS_H\n\
         #define ARKEON_GENERATED_POKETCH_APPS_H\n\
         enum PoketchAppID {\n",
    );
    for (name, value) in values {
        generated.push_str(&format!("    {name} = {value},\n"));
    }
    generated.push_str("};\n#endif\n");

    let generated_dir = out_dir.join("generated");
    fs::create_dir_all(&generated_dir).map_err(|error| {
        format!(
            "não foi possível criar {}: {error}",
            generated_dir.display()
        )
    })?;
    fs::write(generated_dir.join("poketch_apps.h"), generated)
        .map_err(|error| format!("não foi possível gerar poketch_apps.h: {error}"))?;
    Ok(())
}

fn write_seal_id_header(seals_path: &Path, out_dir: &Path) -> Result<(), String> {
    let source = fs::read_to_string(seals_path)
        .map_err(|error| format!("não foi possível ler {}: {error}", seals_path.display()))?;
    if source.len() > 1024 * 1024 {
        return Err("seals.txt excede o limite de tamanho".to_owned());
    }

    let mut next_value = 0_u32;
    let mut seal_id_max = None;
    let mut names = BTreeSet::new();
    let identifiers: Vec<_> = source
        .lines()
        .enumerate()
        .filter_map(|(line_index, raw_line)| {
            let name = raw_line.split('#').next().unwrap_or("").trim();
            (!name.is_empty()).then_some((line_index + 1, name))
        })
        .collect();

    for (position, (line_number, name)) in identifiers.iter().enumerate() {
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
        {
            return Err(format!(
                "identificador inválido em seals.txt na linha {line_number}"
            ));
        }
        if !names.insert((*name).to_owned()) {
            return Err(format!("identificador duplicado {name} em seals.txt"));
        }
        if *name == "SEAL_ID_MAX" {
            if position + 1 != identifiers.len() {
                return Err("SEAL_ID_MAX deve ser o último identificador em seals.txt".to_owned());
            }
            seal_id_max = Some(next_value);
            break;
        }
        next_value = next_value
            .checked_add(1)
            .ok_or_else(|| "enum SealID excede u32".to_owned())?;
    }

    let seal_id_max = seal_id_max.ok_or_else(|| "SEAL_ID_MAX ausente em seals.txt".to_owned())?;
    let generated = format!(
        "/* Gerado do upstream fixado; não editar manualmente. */\n#ifndef ARKEON_GENERATED_SEALS_H\n#define ARKEON_GENERATED_SEALS_H\nenum {{ SEAL_ID_MAX = {seal_id_max} }};\n#endif\n"
    );
    let generated_dir = out_dir.join("generated");
    fs::create_dir_all(&generated_dir).map_err(|error| {
        format!(
            "não foi possível criar {}: {error}",
            generated_dir.display()
        )
    })?;
    fs::write(generated_dir.join("seals.h"), generated)
        .map_err(|error| format!("não foi possível gerar enum C de seals: {error}"))?;
    Ok(())
}

fn extract_c_macro(source: &str, name: &str) -> Result<String, String> {
    let mut positions = Vec::new();
    let mut source_offset = 0;

    for line in source.split_inclusive('\n') {
        let trimmed = line.trim_start();
        let mut fields = trimmed.split_whitespace();
        if fields.next() == Some("#define")
            && let Some(identifier) = fields.next()
        {
            let identifier = identifier.split('(').next().unwrap_or(identifier);
            if identifier == name {
                positions.push(source_offset + line.len() - trimmed.len());
            }
        }
        source_offset += line.len();
    }

    if positions.len() != 1 {
        return Err(format!(
            "macro {name} deveria aparecer uma vez na fonte C upstream; encontradas {}",
            positions.len()
        ));
    }

    let start = positions[0];
    let mut cursor = start;
    loop {
        let end = source[cursor..]
            .find('\n')
            .map_or(source.len(), |index| cursor + index);
        let line = source[cursor..end].trim_end();
        if !line.ends_with('\\') {
            return Ok(source[start..end].to_owned());
        }
        if end == source.len() {
            return Err(format!("macro {name} termina com continuação incompleta"));
        }
        cursor = end + 1;
    }
}

fn extract_c_function(source: &str, signature: &str) -> Result<String, String> {
    let positions: Vec<_> = source
        .match_indices(signature)
        .filter_map(|(index, _)| {
            source[index + signature.len()..]
                .trim_start()
                .starts_with('{')
                .then_some(index)
        })
        .collect();
    if positions.len() != 1 {
        return Err(format!(
            "definição {signature} deveria aparecer uma vez no upstream; encontrados {}",
            positions.len()
        ));
    }

    let start = positions[0];
    let brace_start = start
        + source[start + signature.len()..]
            .find('{')
            .ok_or_else(|| format!("corpo de {signature} não encontrado"))?
        + signature.len();
    let bytes = source.as_bytes();
    let mut cursor = brace_start;
    let mut depth = 0_i32;
    let mut state = 0_u8;
    let mut escaped = false;

    while cursor < bytes.len() {
        let byte = bytes[cursor];
        let next = bytes.get(cursor + 1).copied();

        match state {
            0 => match (byte, next) {
                (b'/', Some(b'/')) => {
                    state = 1;
                    cursor += 1;
                }
                (b'/', Some(b'*')) => {
                    state = 2;
                    cursor += 1;
                }
                (b'"', _) => {
                    state = 3;
                    escaped = false;
                }
                (b'\'', _) => {
                    state = 4;
                    escaped = false;
                }
                (b'{', _) => depth += 1,
                (b'}', _) => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(source[start..=cursor].trim().to_owned());
                    }
                    if depth < 0 {
                        return Err(format!("chaves desbalanceadas em {signature}"));
                    }
                }
                _ => {}
            },
            1 => {
                if byte == b'\n' {
                    state = 0;
                }
            }
            2 => {
                if byte == b'*' && next == Some(b'/') {
                    state = 0;
                    cursor += 1;
                }
            }
            3 | 4 => {
                if escaped {
                    escaped = false;
                } else if byte == b'\\' {
                    escaped = true;
                } else if (state == 3 && byte == b'"') || (state == 4 && byte == b'\'') {
                    state = 0;
                }
            }
            _ => return Err("estado inválido no extrator de C".to_owned()),
        }
        cursor += 1;
    }

    Err(format!("fim de arquivo antes do fechamento de {signature}"))
}

fn extract_c_global_declaration(source: &str, declaration: &str) -> Result<String, String> {
    let matches: Vec<_> = source
        .lines()
        .filter(|line| line.trim() == declaration)
        .collect();
    if matches.len() != 1 {
        return Err(format!(
            "declaração global {declaration} deveria aparecer uma vez no upstream; encontradas {}",
            matches.len()
        ));
    }
    Ok(matches[0].trim().to_owned())
}

/// Extrai, sem alterações, o trecho entre duas linhas exatas (inclusive).
fn extract_c_line_range(source: &str, first: &str, last: &str) -> Result<String, String> {
    let lines: Vec<&str> = source.lines().collect();
    let starts: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| (line.trim_end() == first).then_some(index))
        .collect();
    if starts.len() != 1 {
        return Err(format!(
            "linha inicial {first:?} deveria aparecer uma vez no upstream; encontradas {}",
            starts.len()
        ));
    }
    let end = lines[starts[0]..]
        .iter()
        .position(|line| line.trim_end() == last)
        .ok_or_else(|| format!("linha final {last:?} não encontrada após {first:?}"))?;
    Ok(lines[starts[0]..=starts[0] + end].join("\n"))
}

/// Gera `res/fonts/pl_font.naix` a partir de `res/fonts/pl_font.order`.
///
/// O build upstream cria o índice com `nitroarc --index`: um enumerador por
/// membro, na ordem do arquivo, com `.` trocado por `_`. Apenas nomes de
/// arquivos são lidos; nenhum asset de fonte é usado.
fn write_pl_font_naix(order_path: &Path, out_dir: &Path) -> Result<(), String> {
    let order = fs::read_to_string(order_path)
        .map_err(|error| format!("não foi possível ler {}: {error}", order_path.display()))?;
    println!("cargo:rerun-if-changed={}", order_path.display());
    let mut generated = String::from(
        "/* Gerado de res/fonts/pl_font.order (pret/pokeplatinum 79f40c44924565dc1e88a498db9728f633dabe01). */\n#ifndef ARKEON_GENERATED_PL_FONT_NAIX\n#define ARKEON_GENERATED_PL_FONT_NAIX\nenum {\n",
    );
    let mut count = 0_usize;
    for name in order.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'.')
        {
            return Err(format!(
                "nome de membro inesperado em pl_font.order: {name:?}"
            ));
        }
        generated.push_str(&format!("    {} = {count},\n", name.replace('.', "_")));
        count += 1;
    }
    if count < 4 {
        return Err(format!(
            "pl_font.order deveria listar as 4 fontes; encontrados {count} membros"
        ));
    }
    generated.push_str("};\n#endif\n");
    let directory = out_dir.join("res").join("fonts");
    fs::create_dir_all(&directory)
        .map_err(|error| format!("não foi possível criar {}: {error}", directory.display()))?;
    fs::write(directory.join("pl_font.naix"), generated)
        .map_err(|error| format!("não foi possível gerar pl_font.naix: {error}"))
}

/// Converte um nome de membro no identificador produzido por `nitroarc --index`.
///
/// Nitroarc troca cada caractere que não seja alfanumérico ASCII por underscore.
/// A função não recebe caminhos arbitrários: os nomes vêm do .order versionado.
fn nitroarc_index_identifier(name: &str) -> Result<String, String> {
    if name.is_empty()
        || !name.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'.' || byte == b'-'
        })
    {
        return Err(format!("nome inválido no arquivo .order: {name:?}"));
    }

    let identifier: String = name
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() {
                byte as char
            } else {
                '_'
            }
        })
        .collect();

    if identifier
        .as_bytes()
        .first()
        .is_some_and(|byte| byte.is_ascii_digit())
    {
        return Err(format!(
            "identificador NAIX começa com dígito: {identifier}"
        ));
    }
    Ok(identifier)
}

/// Gera o NAIX de title_screen com a mesma regra de nomes/duplicatas do nitroarc.
///
/// O arquivo .order é metadado textual. Os assets NDS continuam exclusivamente
/// dentro da ROM escolhida pelo usuário; nenhum conteúdo gráfico é copiado.
fn write_title_screen_naix(order_path: &Path, out_dir: &Path) -> Result<(), String> {
    let order = fs::read_to_string(order_path)
        .map_err(|error| format!("não foi possível ler {}: {error}", order_path.display()))?;
    println!("cargo:rerun-if-changed={}", order_path.display());

    let mut generated = String::from(
        "/* Gerado de res/graphics/title_screen/titledemo.order; regra compatível com nitroarc --index. */\n#ifndef ARKEON_GENERATED_TITLE_SCREEN_NAIX\n#define ARKEON_GENERATED_TITLE_SCREEN_NAIX\n",
    );
    let mut occurrences = BTreeMap::<String, usize>::new();
    let mut count = 0_usize;

    for name in order.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let base = nitroarc_index_identifier(name)?;
        let occurrence = occurrences.entry(base.clone()).or_insert(0);
        let identifier = if *occurrence == 0 {
            base
        } else {
            format!("{base}_{}", *occurrence)
        };
        *occurrence += 1;
        generated.push_str(&format!("#define {identifier} {count}\n"));
        count += 1;
    }

    if count == 0 {
        return Err("titledemo.order não contém membros".to_owned());
    }

    generated.push_str("#endif\n");
    let directory = out_dir.join("res").join("graphics").join("title_screen");
    fs::create_dir_all(&directory)
        .map_err(|error| format!("não foi possível criar {}: {error}", directory.display()))?;
    fs::write(directory.join("titledemo.naix"), generated)
        .map_err(|error| format!("não foi possível gerar titledemo.naix: {error}"))
}

/// Lê valores de propriedades JSON string simples, sem interpretar texto/bytes de assets.
///
/// O banco de título é pequeno e os IDs são identificadores ASCII. A função
/// valida o formato da propriedade e rejeita escapes em IDs em vez de alterar
/// silenciosamente seus nomes.
fn json_string_properties(source: &str, property: &str) -> Result<Vec<String>, String> {
    let needle = format!("\"{property}\"");
    let mut offset = 0_usize;
    let mut values = Vec::new();

    while let Some(relative) = source
        .get(offset..)
        .and_then(|remaining| remaining.find(&needle))
    {
        let key_end = offset + relative + needle.len();
        let remaining = source
            .get(key_end..)
            .ok_or_else(|| "offset inválido ao ler banco JSON".to_owned())?;
        let colon_offset = remaining
            .find(':')
            .ok_or_else(|| format!("propriedade JSON {property} sem ':'"))?;
        if !remaining[..colon_offset].trim().is_empty() {
            return Err(format!(
                "conteúdo inesperado após propriedade JSON {property}"
            ));
        }

        let value_start = key_end + colon_offset + 1;
        let after_colon = source
            .get(value_start..)
            .ok_or_else(|| "valor JSON ausente".to_owned())?;
        let leading_ws = after_colon.len() - after_colon.trim_start().len();
        let string_start = value_start + leading_ws;
        if source.as_bytes().get(string_start) != Some(&b'"') {
            return Err(format!("propriedade JSON {property} não contém string"));
        }

        let bytes = source.as_bytes();
        let mut cursor = string_start + 1;
        let content_start = cursor;
        let mut closed = false;
        while cursor < bytes.len() {
            match bytes[cursor] {
                b'\\' => {
                    return Err(format!(
                        "escape JSON não suportado no identificador {property}"
                    ));
                }
                b'"' => {
                    let value = source
                        .get(content_start..cursor)
                        .ok_or_else(|| "string JSON inválida".to_owned())?;
                    values.push(value.to_owned());
                    cursor += 1;
                    offset = cursor;
                    closed = true;
                    break;
                }
                byte if byte < 0x20 => {
                    return Err(format!("caractere de controle em string JSON {property}"));
                }
                _ => cursor += 1,
            }
        }
        if !closed {
            return Err(format!("string JSON {property} não foi fechada"));
        }
    }

    Ok(values)
}

/// Gera o header msgenc de title_screen a partir do JSON versionado.
fn write_title_screen_text_header(json_path: &Path, out_dir: &Path) -> Result<(), String> {
    let source = fs::read_to_string(json_path)
        .map_err(|error| format!("não foi possível ler {}: {error}", json_path.display()))?;
    if source.len() > 2 * 1024 * 1024 || !source.contains("\"messages\"") {
        return Err("res/text/title_screen.json excede o limite ou não contém messages".to_owned());
    }
    println!("cargo:rerun-if-changed={}", json_path.display());

    let ids = json_string_properties(&source, "id")?;
    if ids.is_empty() {
        return Err("title_screen.json não contém IDs de mensagem".to_owned());
    }

    let mut seen = BTreeSet::new();
    for id in &ids {
        let mut bytes = id.bytes();
        let first = bytes.next();
        if !first.is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
            || !bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            return Err(format!("ID de mensagem não é identificador C: {id:?}"));
        }
        if !seen.insert(id) {
            return Err(format!(
                "ID de mensagem duplicado em title_screen.json: {id}"
            ));
        }
    }

    let mut guard = String::from("res/text/bank/title_screen.h");
    guard = guard
        .bytes()
        .map(|byte| match byte {
            b'/' | b'.' | b'-' => '_',
            other => (other as char).to_ascii_uppercase(),
        })
        .collect();
    let count_macro = guard
        .strip_prefix("RES_")
        .and_then(|value| value.strip_suffix("_H"))
        .ok_or_else(|| "não foi possível derivar a guarda de title_screen.h".to_owned())?;

    let mut generated = String::from(
        "/***************************************************\n * WARNING: This file was autogenerated by msgenc. *\n *               DO NOT MODIFY                     *\n ***************************************************/\n\n",
    );
    generated.push_str(&format!(
        "#ifndef MSGENC_{guard}\n#define MSGENC_{guard}\n\n"
    ));
    for (index, id) in ids.iter().enumerate() {
        generated.push_str(&format!("#define {id} {index}\n"));
    }
    generated.push_str(&format!(
        "#define {count_macro}_ENTRY_COUNT {}\n\n#endif // MSGENC_{guard}\n",
        ids.len()
    ));

    let directory = out_dir.join("res").join("text").join("bank");
    fs::create_dir_all(&directory)
        .map_err(|error| format!("não foi possível criar {}: {error}", directory.display()))?;
    fs::write(directory.join("title_screen.h"), generated)
        .map_err(|error| format!("não foi possível gerar title_screen.h: {error}"))
}

/// Gera a unidade C das fontes originais de Platinum.
///
/// font.c e text.c inteiros puxariam TextPrinter, janelas de BG, paletas e
/// String, fora da fronteira atual. Esta unidade contém somente, sem
/// alterações, o estado das fontes (FontWork, sFontArchiveData,
/// sFontAttributes) e as rotinas que dependem apenas de FontManager e do heap,
/// além do estado/rotinas de glifo de text.c usados por font_manager.c.
fn write_upstream_font_unit(
    font_source_path: &Path,
    text_source_path: &Path,
    out_dir: &Path,
) -> Result<(), String> {
    let font = fs::read_to_string(font_source_path).map_err(|error| {
        format!(
            "não foi possível ler {}: {error}",
            font_source_path.display()
        )
    })?;
    let text = fs::read_to_string(text_source_path).map_err(|error| {
        format!(
            "não foi possível ler {}: {error}",
            text_source_path.display()
        )
    })?;
    if font.len() > 256 * 1024 || text.len() > 256 * 1024 {
        return Err("font.c/text.c excede o limite de extração".to_owned());
    }
    println!("cargo:rerun-if-changed={}", font_source_path.display());
    println!("cargo:rerun-if-changed={}", text_source_path.display());

    let mut generated = String::from(
        r#"/* Generated from pret/pokeplatinum src/font.c and src/text.c.
 * Upstream revision: 79f40c44924565dc1e88a498db9728f633dabe01.
 * Only the original font state, font manager lifecycle and glyph routines
 * are included; text printers, windows and palettes are outside this unit.
 */
#include <nitro.h>
#include <string.h>

#include "constants/heap.h"
#include "constants/narc.h"

#include "charcode.h"
#include "font.h"
#include "font_manager.h"
#include "heap.h"
#include "text.h"

#include "res/fonts/pl_font.naix"

/* Comparações int/enum/size_t do código original. */
#if defined(__clang__)
#pragma clang diagnostic ignored "-Wsign-compare"
#elif defined(__GNUC__)
#pragma GCC diagnostic ignored "-Wsign-compare"
#endif

"#,
    );

    for declaration in [
        "static const FontAttributes *sFontAttributesPtr = NULL;",
        "static u16 sFontHalfRowLookupTable[4 * 4 * 4 * 4];",
        "static u16 sBgColor, sFgColor, sShadowColor;",
    ] {
        generated.push_str(&extract_c_global_declaration(&text, declaration)?);
        generated.push('\n');
    }
    generated.push('\n');
    for name in [
        "Text_SetFontAttributesPtr",
        "Text_GenerateFontHalfRowLookupTable",
        "Text_DecompressGlyph",
    ] {
        generated.push_str(&extract_c_function_named(&text, name)?);
        generated.push_str("\n\n");
    }

    generated.push_str(&extract_c_line_range(
        &font,
        "typedef struct {",
        "static FontWork *sFontWork = NULL;",
    )?);
    generated.push_str("\n\n");
    for name in [
        "Fonts_Init",
        "Font_InitManager",
        "Font_UseImmediateGlyphAccess",
        "Font_UseLazyGlyphAccess",
        "Font_Free",
        "Font_TryLoadGlyph",
        "Font_CalcCharArrayWidth",
        "Font_GetAttribute",
    ] {
        generated.push_str(&extract_c_function_named(&font, name)?);
        generated.push_str("\n\n");
    }

    // Estado de power-on (BSS zerada pelo crt0 Nitro) para o reset de máquina.
    generated.push_str(
        "void Arkeon_Pokeplatinum_ResetFontUnitGlobals(void)\n{\n    memset(&work, 0, sizeof(work));\n    sFontWork = NULL;\n    sFontAttributesPtr = NULL;\n    memset(sFontHalfRowLookupTable, 0, sizeof(sFontHalfRowLookupTable));\n    sBgColor = 0;\n    sFgColor = 0;\n    sShadowColor = 0;\n}\n",
    );

    fs::write(out_dir.join("platinum_font_upstream.c"), generated)
        .map_err(|error| format!("não foi possível gerar unidade de fontes Platinum: {error}"))
}

/// Gera uma unidade C estreita com os fluxos RNG originais de math_util.c.
///
/// Somente as rotinas RNG são extraídas: compilar math_util.c inteiro também
/// puxaria funções de geometria/fixed-point e heap que não fazem parte desta
/// fronteira. Corpos, globais e constantes vêm da revisão upstream fixada.
fn write_upstream_rng_unit(
    math_source_path: &Path,
    math_header_path: &Path,
    out_dir: &Path,
) -> Result<(), String> {
    let source = fs::read_to_string(math_source_path).map_err(|error| {
        format!(
            "não foi possível ler {}: {error}",
            math_source_path.display()
        )
    })?;
    let header = fs::read_to_string(math_header_path).map_err(|error| {
        format!(
            "não foi possível ler {}: {error}",
            math_header_path.display()
        )
    })?;
    if source.len() > 1024 * 1024 || header.len() > 256 * 1024 {
        return Err("math_util.c/math_util.h excede o limite de extração RNG".to_owned());
    }
    println!("cargo:rerun-if-changed={}", math_source_path.display());
    println!("cargo:rerun-if-changed={}", math_header_path.display());

    let mut generated = String::from(
        r#"/* Generated from pret/pokeplatinum math_util.c/math_util.h.
 * Upstream revision: 79f40c44924565dc1e88a498db9728f633dabe01.
 * Only the original Platinum RNG routines are included in this unit.
 */
#include <nitro/types.h>
#include <string.h>

"#,
    );

    for name in ["LCRNG_MULTIPLIER", "LCRNG_INCREMENT"] {
        generated.push_str(&extract_c_macro(&header, name)?);
        generated.push('\n');
    }
    generated.push('\n');

    for name in [
        "MT19937_N",
        "MT19937_M",
        "MT19937_W",
        "MT19937_R",
        "MT19937_F",
        "MT19937_A",
        "MT19937_B",
        "MT19937_C",
        "MT19937_S",
        "MT19937_T",
        "MT19937_U",
        "MT19937_L",
        "MT19937_UMASK",
        "MT19937_LMASK",
        "MT19937_DEFAULT_SEED",
    ] {
        generated.push_str(&extract_c_macro(&source, name)?);
        generated.push('\n');
    }
    generated.push('\n');

    for declaration in [
        "static u32 sLCRNGState;",
        "static u32 sMTRNGState[MT19937_N];",
        "static int sMTRNGIndex = MT19937_N + 1;",
        "static u32 sMTRNGXor[2] = { 0, MT19937_A };",
    ] {
        generated.push_str(&extract_c_global_declaration(&source, declaration)?);
        generated.push('\n');
    }
    generated.push('\n');

    for signature in [
        "u32 LCRNG_GetSeed()",
        "void LCRNG_SetSeed(u32 seed)",
        "u16 LCRNG_Next()",
        "u32 ARNG_Next(u32 seed)",
        "void MTRNG_SetSeed(u32 seed)",
        "u32 MTRNG_Next()",
    ] {
        generated.push_str(&extract_c_function(&source, signature)?);
        generated.push_str("\n\n");
    }

    // Preserve the original power-on values for Platinum's process-global RNGs.
    generated.push_str(
        "void Arkeon_Pokeplatinum_ResetRngUnitGlobals(void)\n{\n    sLCRNGState = 0;\n    memset(sMTRNGState, 0, sizeof(sMTRNGState));\n    sMTRNGIndex = MT19937_N + 1;\n}\n",
    );

    fs::write(out_dir.join("platinum_rng_upstream.c"), generated)
        .map_err(|error| format!("não foi possível gerar unidade RNG Platinum: {error}"))?;
    Ok(())
}

fn extract_c_function_named(source: &str, name: &str) -> Result<String, String> {
    let marker = format!("{name}(");
    let mut definitions = Vec::new();

    for (index, _) in source.match_indices(&marker) {
        let open = index + name.len();
        let mut depth = 0_i32;
        let mut close = None;
        for (offset, byte) in source.as_bytes()[open..].iter().copied().enumerate() {
            match byte {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(open + offset);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(close) = close else {
            continue;
        };
        let mut after = close + 1;
        while source
            .as_bytes()
            .get(after)
            .is_some_and(u8::is_ascii_whitespace)
        {
            after += 1;
        }
        if source.as_bytes().get(after) != Some(&b'{') {
            continue;
        }

        let start = source[..index]
            .rfind('\n')
            .map_or(0, |line_start| line_start + 1);
        let signature = source[start..=close].trim();
        definitions.push(extract_c_function(source, signature)?);
    }

    if definitions.len() != 1 {
        return Err(format!(
            "definição de {name} deveria aparecer uma vez no upstream; encontradas {}",
            definitions.len()
        ));
    }
    Ok(definitions.remove(0))
}

fn extract_c_static_initializer_named(source: &str, name: &str) -> Result<String, String> {
    let mut declarations = Vec::new();

    for (index, _) in source.match_indices(name) {
        let suffix = &source[index + name.len()..];
        let Some(array_close) = suffix.find(']') else {
            continue;
        };
        if !suffix[array_close + 1..].trim_start().starts_with("= {") {
            continue;
        }
        declarations.push((index, array_close));
    }

    if declarations.len() != 1 {
        return Err(format!(
            "declaração de inicializador estático {name} deveria aparecer uma vez no upstream; encontradas {}",
            declarations.len()
        ));
    }

    let (name_start, array_close) = declarations[0];
    let declaration_start = source[..name_start]
        .rfind("static const struct {")
        .ok_or_else(|| format!("tipo da declaração estática {name} não encontrado"))?;
    let after_array = name_start + name.len() + array_close + 1;
    let assignment = source[after_array..]
        .find("= {")
        .ok_or_else(|| format!("inicializador de {name} não encontrado"))?;
    let brace_start = after_array + assignment + 2;

    let mut depth = 0_i32;
    let mut closing_brace = None;
    for (offset, byte) in source.as_bytes()[brace_start..].iter().copied().enumerate() {
        match byte {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    closing_brace = Some(brace_start + offset);
                    break;
                }
            }
            _ => {}
        }
    }

    let closing_brace =
        closing_brace.ok_or_else(|| format!("inicializador de {name} não foi fechado"))?;
    let mut declaration_end = closing_brace + 1;
    while source
        .as_bytes()
        .get(declaration_end)
        .is_some_and(u8::is_ascii_whitespace)
    {
        declaration_end += 1;
    }
    if source.as_bytes().get(declaration_end) != Some(&b';') {
        return Err(format!(
            "declaração de {name} não termina em ponto e vírgula"
        ));
    }

    Ok(source[declaration_start..=declaration_end].to_owned())
}

fn parse_c_enum_values(source: &str, enum_name: &str) -> Result<BTreeMap<String, u32>, String> {
    let marker = format!("enum {enum_name}");
    let enum_start = source
        .find(&marker)
        .ok_or_else(|| format!("enum {enum_name} não encontrado"))?;
    let open = enum_start
        + source[enum_start..]
            .find('{')
            .ok_or_else(|| format!("enum {enum_name} sem abertura"))?;
    let close = open
        + source[open..]
            .find('}')
            .ok_or_else(|| format!("enum {enum_name} sem fechamento"))?;
    let mut values = BTreeMap::new();
    let mut next = 0_u32;

    for raw in source[open + 1..close].split(',') {
        let line = raw.split("//").next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let (name, value) = match line.split_once('=') {
            Some((name, value)) => (
                name.trim(),
                parse_enum_integer(value)
                    .ok_or_else(|| format!("valor inválido para {name} no enum {enum_name}"))?,
            ),
            None => (line, next),
        };
        if name.is_empty() || values.insert(name.to_owned(), value).is_some() {
            return Err(format!("membro vazio/duplicado no enum {enum_name}"));
        }
        next = value
            .checked_add(1)
            .ok_or_else(|| format!("enum {enum_name} excede u32"))?;
    }
    Ok(values)
}

fn parse_save_table_rows(source: &str) -> Result<Vec<(String, String, String, String)>, String> {
    const MARKER: &str = "const SaveTableEntry gSaveTable[] =";
    let declaration = source
        .find(MARKER)
        .ok_or_else(|| "gSaveTable não encontrado em savedata/save_table.c".to_owned())?;
    let open = declaration
        + source[declaration..]
            .find('{')
            .ok_or_else(|| "gSaveTable sem abertura".to_owned())?;
    let close = open
        + source[open..]
            .find("};")
            .ok_or_else(|| "gSaveTable sem fechamento".to_owned())?;
    let mut rows = Vec::new();

    for raw_line in source[open + 1..close].lines() {
        let line = raw_line.trim();
        if !line.starts_with('{') {
            continue;
        }
        let body = line
            .strip_prefix('{')
            .and_then(|value| value.strip_suffix("},"))
            .ok_or_else(|| format!("linha gSaveTable inválida: {line}"))?;
        let fields: Vec<_> = body.split(',').map(str::trim).collect();
        if fields.len() != 4 {
            return Err(format!(
                "entrada gSaveTable deveria ter quatro campos: {line}"
            ));
        }
        let size_function = fields[2].rsplit(')').next().unwrap_or("").trim();
        if size_function.is_empty() {
            return Err(format!("sizeFunc ausente em gSaveTable: {line}"));
        }
        let init_function = fields[3].rsplit(')').next().unwrap_or("").trim();
        if init_function.is_empty() {
            return Err(format!("initFunc ausente em gSaveTable: {line}"));
        }
        rows.push((
            fields[0].to_owned(),
            fields[1].to_owned(),
            size_function.to_owned(),
            init_function.to_owned(),
        ));
    }
    Ok(rows)
}

fn parse_c_define_integer(source: &str, define_name: &str) -> Result<u32, String> {
    for line in source.lines() {
        let mut fields = line.split_whitespace();
        if fields.next() == Some("#define") && fields.next() == Some(define_name) {
            return fields
                .next()
                .and_then(parse_enum_integer)
                .ok_or_else(|| format!("#define {define_name} não contém inteiro válido"));
        }
    }
    Err(format!("#define {define_name} ausente"))
}

fn parse_extra_save_table_rows(
    source: &str,
) -> Result<Vec<(String, String, String, String)>, String> {
    const MARKER: &str = "const SaveTableEntry gExtraSaveTable[] =";
    let declaration = source
        .find(MARKER)
        .ok_or_else(|| "gExtraSaveTable não encontrado em savedata/save_table.c".to_owned())?;
    let open = declaration
        + source[declaration..]
            .find('{')
            .ok_or_else(|| "gExtraSaveTable sem abertura".to_owned())?;
    let close = open
        + source[open..]
            .find("};")
            .ok_or_else(|| "gExtraSaveTable sem fechamento".to_owned())?;
    let mut rows = Vec::new();

    for raw_line in source[open + 1..close].lines() {
        let line = raw_line.trim();
        if !line.starts_with('{') {
            continue;
        }
        let body = line
            .strip_prefix('{')
            .and_then(|value| value.strip_suffix("},"))
            .ok_or_else(|| format!("linha gExtraSaveTable inválida: {line}"))?;
        let fields: Vec<_> = body.split(',').map(str::trim).collect();
        if fields.len() != 4 {
            return Err(format!(
                "entrada gExtraSaveTable deveria ter quatro campos: {line}"
            ));
        }
        let size_function = fields[2].rsplit(')').next().unwrap_or("").trim();
        if size_function.is_empty() {
            return Err(format!("sizeFunc ausente em gExtraSaveTable: {line}"));
        }
        let init_function = fields[3].rsplit(')').next().unwrap_or("").trim();
        if init_function.is_empty() {
            return Err(format!("initFunc ausente em gExtraSaveTable: {line}"));
        }
        rows.push((
            fields[0].to_owned(),
            fields[1].to_owned(),
            size_function.to_owned(),
            init_function.to_owned(),
        ));
    }
    Ok(rows)
}

fn parse_extra_save_sector(expression: &str, save_page_max: u32) -> Result<u32, String> {
    let mut pieces = expression.split('+').map(str::trim);
    let base = pieces
        .next()
        .ok_or_else(|| "expressão de setor extra vazia".to_owned())?;
    let mut value = if base == "SAVE_PAGE_MAX" {
        save_page_max
    } else {
        parse_enum_integer(base)
            .ok_or_else(|| format!("base de setor extra não suportada: {base}"))?
    };

    for piece in pieces {
        let increment = parse_enum_integer(piece)
            .ok_or_else(|| format!("incremento de setor extra inválido: {piece}"))?;
        value = value
            .checked_add(increment)
            .ok_or_else(|| format!("setor extra excede u32: {expression}"))?;
    }
    Ok(value)
}

fn write_upstream_extra_save_table_size_probe(
    save_table_source_path: &Path,
    save_table_header_path: &Path,
    source_dir: &Path,
    out_dir: &Path,
) -> Result<(), String> {
    let save_table_source = fs::read_to_string(save_table_source_path).map_err(|error| {
        format!(
            "não foi possível ler {}: {error}",
            save_table_source_path.display()
        )
    })?;
    let save_table_header = fs::read_to_string(save_table_header_path).map_err(|error| {
        format!(
            "não foi possível ler {}: {error}",
            save_table_header_path.display()
        )
    })?;
    if save_table_source.len() > 128 * 1024 || save_table_header.len() > 32 * 1024 {
        return Err("fontes da tabela extra excedem o limite de auditoria".to_owned());
    }

    let entry_ids = parse_c_enum_values(&save_table_header, "ExtraSaveTableEntryID")?;
    let expected_count = *entry_ids
        .get("EXTRA_SAVE_TABLE_ENTRY_MAX")
        .ok_or_else(|| "EXTRA_SAVE_TABLE_ENTRY_MAX ausente".to_owned())?
        as usize;
    if expected_count != 6 {
        return Err(format!(
            "EXTRA_SAVE_TABLE_ENTRY_MAX mudou: esperado 6, recebido {expected_count}"
        ));
    }
    let save_page_max = parse_c_define_integer(&save_table_header, "SAVE_PAGE_MAX")?;
    let rows = parse_extra_save_table_rows(&save_table_source)?;
    if rows.len() != expected_count {
        return Err(format!(
            "gExtraSaveTable tem {} entradas, mas EXTRA_SAVE_TABLE_ENTRY_MAX declara {expected_count}",
            rows.len()
        ));
    }

    let mut metadata = Vec::with_capacity(rows.len());
    for (index, (data_id_name, sector_expression, size_function, init_function)) in
        rows.iter().enumerate()
    {
        let data_id = *entry_ids
            .get(data_id_name)
            .ok_or_else(|| format!("ID {data_id_name} ausente no enum ExtraSaveTableEntryID"))?;
        if data_id as usize != index {
            return Err(format!(
                "gExtraSaveTable[{index}] usa {data_id_name}={data_id}, fora da ordem sequencial"
            ));
        }
        let size_index = EXTRA_SAVE_TABLE_SIZE_SOURCES
            .iter()
            .position(|(expected_function, _)| expected_function == size_function)
            .ok_or_else(|| format!("sizeFunc extra não auditada: {size_function}"))?;
        if init_function != EXTRA_SAVE_TABLE_INIT_FUNCTIONS[index] {
            return Err(format!(
                "gExtraSaveTable[{index}] usa initFunc {init_function}, esperado {}",
                EXTRA_SAVE_TABLE_INIT_FUNCTIONS[index]
            ));
        }
        let sector = parse_extra_save_sector(sector_expression, save_page_max)?;
        let data_id = u16::try_from(data_id)
            .map_err(|_| format!("ID extra {data_id} não cabe no footer u16"))?;
        metadata.push((
            data_id,
            sector,
            size_index,
            size_function.clone(),
            init_function.clone(),
        ));
    }

    let mut generated_c = String::from(
        "/* Tamanhos das sizeFunc originais de gExtraSaveTable. */\n#include <stddef.h>\n",
    );
    for index in 0..EXTRA_SAVE_TABLE_SIZE_SOURCES.len() {
        generated_c.push_str(&format!(
            "size_t Arkeon_ExtraSaveTable_RawSize_{index:02}(void);\n"
        ));
    }
    generated_c.push_str(
        "\nvoid Arkeon_ExtraSaveTable_RawSizes(size_t *values)\n{\n    if (values == NULL) return;\n",
    );
    for index in 0..EXTRA_SAVE_TABLE_SIZE_SOURCES.len() {
        generated_c.push_str(&format!(
            "    values[{index}] = Arkeon_ExtraSaveTable_RawSize_{index:02}();\n"
        ));
    }
    generated_c.push_str("}\n");

    for (index, (function_name, source_name)) in EXTRA_SAVE_TABLE_SIZE_SOURCES.iter().enumerate() {
        let path = source_dir.join(source_name);
        let source = fs::read_to_string(&path)
            .map_err(|error| format!("não foi possível ler {}: {error}", path.display()))?;
        if source.len() > 512 * 1024 {
            return Err(format!(
                "fonte {} excede o limite de auditoria",
                path.display()
            ));
        }
        println!("cargo:rerun-if-changed={}", path.display());

        let primary_header = source
            .lines()
            .find_map(|line| {
                let line = line.trim();
                line.strip_prefix("#include \"")
                    .and_then(|include| include.strip_suffix('"'))
            })
            .ok_or_else(|| {
                format!(
                    "fonte {} não declara um header principal para {function_name}",
                    path.display()
                )
            })?;

        let mut generated_unit = String::from(
            "/* sizeFunc extra original isolada. */\n#include <nitro.h>\n#include <stddef.h>\n",
        );
        generated_unit.push_str(&format!("#include \"{primary_header}\"\n\n"));
        generated_unit.push_str(&extract_c_function_named(&source, function_name)?);
        generated_unit.push_str(&format!(
            "\nsize_t Arkeon_ExtraSaveTable_RawSize_{index:02}(void)\n{{\n    return (size_t){function_name}();\n}}\n"
        ));

        let unit_path = out_dir.join(format!("extra_save_table_size_{index:02}.c"));
        fs::write(&unit_path, generated_unit)
            .map_err(|error| format!("não foi possível gerar {}: {error}", unit_path.display()))?;
        println!("cargo:rerun-if-changed={}", unit_path.display());
    }

    let mut generated_rust = format!(
        "pub(crate) const UPSTREAM_EXTRA_SAVE_TABLE_ENTRY_COUNT: usize = {expected_count};\n\
         pub(crate) const UPSTREAM_EXTRA_SAVE_TABLE_SIZE_FUNCTION_COUNT: usize = {};\n\
         pub(crate) const UPSTREAM_EXTRA_SAVE_TABLE_METADATA: [(u16, u32, usize, &str, &str); {expected_count}] = [\n",
        EXTRA_SAVE_TABLE_SIZE_SOURCES.len()
    );
    for (data_id, sector, size_index, size_function, init_function) in &metadata {
        generated_rust.push_str(&format!(
            "    ({data_id}, {sector}, {size_index}, {size_function:?}, {init_function:?}),\n"
        ));
    }
    generated_rust.push_str("];\n");

    fs::create_dir_all(out_dir)
        .map_err(|error| format!("não foi possível criar {}: {error}", out_dir.display()))?;
    fs::write(out_dir.join("extra_save_table_sizes.c"), generated_c)
        .map_err(|error| format!("não foi possível gerar probe SaveTable extra: {error}"))?;
    fs::write(out_dir.join("extra_save_table_manifest.rs"), generated_rust)
        .map_err(|error| format!("não foi possível gerar manifesto SaveTable extra: {error}"))?;

    println!(
        "cargo:warning=gExtraSaveTable Platinum validada: {} entradas, {} sizeFunc originais compiladas",
        metadata.len(),
        EXTRA_SAVE_TABLE_SIZE_SOURCES.len()
    );
    Ok(())
}

fn write_upstream_save_table_size_probe(
    save_table_source_path: &Path,
    save_table_header_path: &Path,
    save_table_types_header_path: &Path,
    source_dir: &Path,
    out_dir: &Path,
) -> Result<(), String> {
    let save_table_source = fs::read_to_string(save_table_source_path).map_err(|error| {
        format!(
            "não foi possível ler {}: {error}",
            save_table_source_path.display()
        )
    })?;
    let save_table_header = fs::read_to_string(save_table_header_path).map_err(|error| {
        format!(
            "não foi possível ler {}: {error}",
            save_table_header_path.display()
        )
    })?;
    let save_table_types_header =
        fs::read_to_string(save_table_types_header_path).map_err(|error| {
            format!(
                "não foi possível ler {}: {error}",
                save_table_types_header_path.display()
            )
        })?;

    if save_table_source.len() > 128 * 1024
        || save_table_header.len() > 32 * 1024
        || save_table_types_header.len() > 32 * 1024
    {
        return Err("fontes SaveTable excedem o limite de auditoria".to_owned());
    }

    let entry_ids = parse_c_enum_values(&save_table_header, "SaveTableEntryID")?;
    let block_ids = parse_c_enum_values(&save_table_header, "SaveBlockID")?;

    let expected_count = *entry_ids
        .get("SAVE_TABLE_ENTRY_MAX")
        .ok_or_else(|| "SAVE_TABLE_ENTRY_MAX ausente".to_owned())?
        as usize;
    let block_count = *block_ids
        .get("SAVE_BLOCK_ID_MAX")
        .ok_or_else(|| "SAVE_BLOCK_ID_MAX ausente".to_owned())?;
    if expected_count != SAVE_TABLE_SIZE_SOURCES.len() {
        return Err(format!(
            "SAVE_TABLE_ENTRY_MAX mudou: upstream {expected_count}, probe {}",
            SAVE_TABLE_SIZE_SOURCES.len()
        ));
    }
    if block_count != 2
        || block_ids.get("SAVE_BLOCK_ID_NORMAL") != Some(&0)
        || block_ids.get("SAVE_BLOCK_ID_BOXES") != Some(&1)
    {
        return Err("enum SaveBlockID mudou em relação aos dois blocos esperados".to_owned());
    }

    let rows = parse_save_table_rows(&save_table_source)?;
    if rows.len() != expected_count {
        return Err(format!(
            "gSaveTable tem {} entradas, mas SAVE_TABLE_ENTRY_MAX declara {expected_count}",
            rows.len()
        ));
    }

    let mut metadata = Vec::with_capacity(rows.len());
    for (
        index,
        ((data_id_name, block_name, size_function, init_function), (expected_function, _)),
    ) in rows.iter().zip(SAVE_TABLE_SIZE_SOURCES).enumerate()
    {
        let data_id = *entry_ids
            .get(data_id_name)
            .ok_or_else(|| format!("ID {data_id_name} ausente no enum SaveTableEntryID"))?;
        if data_id as usize != index {
            return Err(format!(
                "gSaveTable[{index}] usa {data_id_name}={data_id}, fora da ordem sequencial"
            ));
        }
        let block_id = *block_ids
            .get(block_name)
            .ok_or_else(|| format!("bloco {block_name} ausente no enum SaveBlockID"))?;
        if size_function != expected_function {
            return Err(format!(
                "gSaveTable[{index}] usa {size_function}, esperado {expected_function}"
            ));
        }
        if init_function != SAVE_TABLE_INIT_FUNCTIONS[index] {
            return Err(format!(
                "gSaveTable[{index}] usa initFunc {init_function}, esperado {}",
                SAVE_TABLE_INIT_FUNCTIONS[index]
            ));
        }
        metadata.push((
            data_id,
            block_id as u8,
            size_function.clone(),
            init_function.clone(),
        ));
    }

    fs::create_dir_all(out_dir)
        .map_err(|error| format!("não foi possível criar {}: {error}", out_dir.display()))?;

    let mut supported_init_cases = Vec::new();
    for (index, (data_id, _, _, init_function)) in metadata.iter().enumerate() {
        if !HOST_SAFE_SAVE_TABLE_INIT_FUNCTIONS.contains(&init_function.as_str()) {
            continue;
        }

        let (_, source_name) = SAVE_TABLE_SIZE_SOURCES[index];
        let source_path = source_dir.join(source_name);
        let source = fs::read_to_string(&source_path)
            .map_err(|error| format!("não foi possível ler {}: {error}", source_path.display()))?;
        if source.len() > 512 * 1024 {
            return Err(format!(
                "fonte {} excede o limite de auditoria",
                source_path.display()
            ));
        }
        println!("cargo:rerun-if-changed={}", source_path.display());

        let primary_header = source
            .lines()
            .find_map(|line| {
                let line = line.trim();
                line.strip_prefix("#include \"")
                    .and_then(|include| include.strip_suffix('"'))
            })
            .ok_or_else(|| format!("header principal ausente para {init_function}"))?;

        let mut generated_unit = String::from(
            "/* initFunc original isolada da revisão Platinum fixada. */\n\\
             #include <nitro.h>\n\\
             #include <stddef.h>\n\\
             #include <string.h>\n",
        );
        if init_function == "SpecialEncounter_Init" {
            // The persisted struct needs NUM_HONEY_TREES from field_system.h, not
            // the transient FieldSystem and its overlay-only declarations.
            let field_header_path = source_dir
                .parent()
                .unwrap_or(source_dir)
                .join("include/field/field_system.h");
            let field_header = fs::read_to_string(&field_header_path).map_err(|error| {
                format!(
                    "não foi possível ler {}: {error}",
                    field_header_path.display()
                )
            })?;
            println!("cargo:rerun-if-changed={}", field_header_path.display());
            generated_unit.push_str(
                "#ifndef POKEPLATINUM_FIELD_SYSTEM_STRUCT_H\n\
                 #define POKEPLATINUM_FIELD_SYSTEM_STRUCT_H\n\
                 #endif\n",
            );
            generated_unit.push_str(&extract_c_macro(&field_header, "NUM_HONEY_TREES")?);
            generated_unit.push('\n');
        }

        if init_function == "SpecialEncounter_Init" {
            // special_encounter.h contains an upstream const-qualified scalar
            // return type. Keep the diagnostic exception local to that header.
            generated_unit.push_str(
                "#if defined(__clang__)\n\
                 #pragma clang diagnostic push\n\
                 #pragma clang diagnostic ignored \"-Wignored-qualifiers\"\n\
                 #elif defined(__GNUC__)\n\
                 #pragma GCC diagnostic push\n\
                 #pragma GCC diagnostic ignored \"-Wignored-qualifiers\"\n\
                 #endif\n",
            );
        }
        generated_unit.push_str(&format!("#include \"{primary_header}\"\n"));
        if init_function == "SpecialEncounter_Init" {
            generated_unit.push_str(
                "#if defined(__clang__)\n\
                 #pragma clang diagnostic pop\n\
                 #elif defined(__GNUC__)\n\
                 #pragma GCC diagnostic pop\n\
                 #endif\n",
            );
        }
        if init_function == "Player_Init" {
            generated_unit.push_str(
                "#include \"coins.h\"\n\\
                 #include \"constants/versions.h\"\n\\
                 /* Meson: -DGAME_VERSION=VERSION_PLATINUM -DGAME_LANGUAGE=LANGUAGE_ENGLISH. */\n\\
                 #define GAME_VERSION VERSION_PLATINUM\n\\
                 #define GAME_LANGUAGE LANGUAGE_ENGLISH\n",
            );

            // Player_Init delegates to four small original initializers and
            // TrainerInfo_Init's one-field game-code helper. Extract each
            // body from its pinned source instead of recreating defaults.
            for (source_name, helper_name, original_signature, local_signature, context) in [
                (
                    "game_options.c",
                    "Options_Init",
                    "void Options_Init(",
                    "static void Arkeon_PlayerInit_OptionsInit(",
                    "Player_Init / Options_Init",
                ),
                (
                    "trainer_info.c",
                    "TrainerInfo_SetGameCode",
                    "void TrainerInfo_SetGameCode(",
                    "static void Arkeon_PlayerInit_TrainerInfoSetGameCode(",
                    "Player_Init / TrainerInfo_SetGameCode",
                ),
                (
                    "trainer_info.c",
                    "TrainerInfo_Init",
                    "void TrainerInfo_Init(",
                    "static void Arkeon_PlayerInit_TrainerInfoInit(",
                    "Player_Init / TrainerInfo_Init",
                ),
                (
                    "coins.c",
                    "Coins_Init",
                    "void Coins_Init(",
                    "static void Arkeon_PlayerInit_CoinsInit(",
                    "Player_Init / Coins_Init",
                ),
                (
                    "play_time.c",
                    "PlayTime_Init",
                    "void PlayTime_Init(",
                    "static void Arkeon_PlayerInit_PlayTimeInit(",
                    "Player_Init / PlayTime_Init",
                ),
            ] {
                let helper_path = source_dir.join(source_name);
                let helper_source = fs::read_to_string(&helper_path).map_err(|error| {
                    format!("não foi possível ler {}: {error}", helper_path.display())
                })?;
                if helper_source.len() > 512 * 1024 {
                    return Err(format!(
                        "fonte {} excede o limite de auditoria",
                        helper_path.display()
                    ));
                }
                println!("cargo:rerun-if-changed={}", helper_path.display());
                let mut helper = extract_c_function_named(&helper_source, helper_name)?;
                replace_upstream_once(&mut helper, original_signature, local_signature, context)?;
                if helper_name == "TrainerInfo_Init" {
                    replace_upstream_once(
                        &mut helper,
                        "TrainerInfo_SetGameCode(info, GAME_VERSION);",
                        "Arkeon_PlayerInit_TrainerInfoSetGameCode(info, GAME_VERSION);",
                        "dependência TrainerInfo_SetGameCode de TrainerInfo_Init",
                    )?;
                }
                generated_unit.push_str(&helper);
                generated_unit.push_str("\n\n");
            }
        }

        if init_function == "SystemData_Clear" {
            // Extract the original GameTime_Clear helper from this pinned source.
            // Its RTC calls resolve to the engine's session-backed Nitro ABI.
            generated_unit.push_str("#include \"rtc.h\"\n");
            let game_time_clear = extract_c_function_named(&source, "GameTime_Clear")?;
            generated_unit.push_str(&game_time_clear);
            generated_unit.push_str("\n\n");
        }

        if init_function == "SpecialEncounter_Init" {
            // SpecialEncounter_Init consumes the actual Platinum MT19937 stream.
            generated_unit.push_str("#include \"math_util.h\"\n");
        }

        if init_function == "Underground_Init" {
            // The original initializer reads both Nitro RTC and gSystem VBlank.
            generated_unit.push_str("#include \"rtc.h\"\n#include \"system.h\"\n");
        }

        if init_function == "Mailbox_Init" {
            generated_unit.push_str(
                "#include \"charcode_util.h\"\n\
                 #include \"constants/charcode.h\"\n\
                 #include \"constants/versions.h\"\n\
                 #include \"easy_chat_words.h\"\n\
                 #include \"generated/genders.h\"\n\
                 /* Meson: -DGAME_VERSION=VERSION_PLATINUM -DGAME_LANGUAGE=LANGUAGE_ENGLISH. */\n\
                 #define GAME_VERSION VERSION_PLATINUM\n\
                 #define GAME_LANGUAGE LANGUAGE_ENGLISH\n\
                 static const u8 Arkeon_MailboxInit_GameVersion = GAME_VERSION;\n\
                 static const u8 Arkeon_MailboxInit_GameLanguage = GAME_LANGUAGE;\n",
            );

            // Mail_Reset reads the original game-version globals. Validate
            // their upstream definitions, then bind the same build constants
            // locally so this isolated unit has no fake global service.
            let game_version_path = source_dir.join("game_version.c");
            let game_version_source = fs::read_to_string(&game_version_path).map_err(|error| {
                format!(
                    "não foi possível ler {}: {error}",
                    game_version_path.display()
                )
            })?;
            for required in [
                "const u8 gGameVersion = GAME_VERSION;",
                "const u8 gGameLanguage = GAME_LANGUAGE;",
            ] {
                if !game_version_source.contains(required) {
                    return Err(format!(
                        "game_version.c não contém a definição upstream esperada: {required}"
                    ));
                }
            }
            println!("cargo:rerun-if-changed={}", game_version_path.display());

            for (source_name, helper_name, original_signature, local_signature, context) in [
                (
                    "charcode_util.c",
                    "CharCode_FillWith",
                    "charcode_t *CharCode_FillWith(",
                    "static charcode_t *Arkeon_MailboxInit_CharCodeFillWith(",
                    "Mailbox_Init / CharCode_FillWith",
                ),
                (
                    "charcode_util.c",
                    "CharCode_FillWithEOS",
                    "charcode_t *CharCode_FillWithEOS(",
                    "static charcode_t *Arkeon_MailboxInit_CharCodeFillWithEOS(",
                    "Mailbox_Init / CharCode_FillWithEOS",
                ),
                (
                    "easy_chat_sentence.c",
                    "EasyChatSentence_Init",
                    "void EasyChatSentence_Init(",
                    "static void Arkeon_MailboxInit_EasyChatSentenceInit(",
                    "Mailbox_Init / EasyChatSentence_Init",
                ),
                (
                    "mail.c",
                    "Mail_Reset",
                    "void Mail_Reset(",
                    "static void Arkeon_MailboxInit_MailReset(",
                    "Mailbox_Init / Mail_Reset",
                ),
            ] {
                let helper_path = source_dir.join(source_name);
                let helper_source = fs::read_to_string(&helper_path).map_err(|error| {
                    format!("não foi possível ler {}: {error}", helper_path.display())
                })?;
                if helper_source.len() > 512 * 1024 {
                    return Err(format!(
                        "fonte {} excede o limite de auditoria",
                        helper_path.display()
                    ));
                }
                println!("cargo:rerun-if-changed={}", helper_path.display());
                let mut helper = extract_c_function_named(&helper_source, helper_name)?;
                replace_upstream_once(&mut helper, original_signature, local_signature, context)?;

                match helper_name {
                    "CharCode_FillWith" => replace_upstream_once(
                        &mut helper,
                        "int i;\n    for (i = 0; i < num; i++) {",
                        "u32 i;\n    for (i = 0; i < num; i++) {",
                        "índice unsigned de CharCode_FillWith",
                    )?,
                    "CharCode_FillWithEOS" => replace_upstream_once(
                        &mut helper,
                        "CharCode_FillWith(str, CHAR_EOS, num);",
                        "Arkeon_MailboxInit_CharCodeFillWith(str, CHAR_EOS, num);",
                        "dependência CharCode_FillWith de CharCode_FillWithEOS",
                    )?,
                    "Mail_Reset" => {
                        replace_upstream_once(
                            &mut helper,
                            "gGameLanguage",
                            "Arkeon_MailboxInit_GameLanguage",
                            "game language global de Mail_Reset",
                        )?;
                        replace_upstream_once(
                            &mut helper,
                            "gGameVersion",
                            "Arkeon_MailboxInit_GameVersion",
                            "game version global de Mail_Reset",
                        )?;
                        replace_upstream_once(
                            &mut helper,
                            "mail->mailType = MAIL_TYPE_NONE;",
                            "mail->mailType = (u8)MAIL_TYPE_NONE;",
                            "conversão explícita do sentinel u16 para Mail.mailType u8",
                        )?;
                        replace_upstream_once(
                            &mut helper,
                            "CharCode_FillWithEOS(mail->trainerName, TRAINER_NAME_LEN + 1);",
                            "Arkeon_MailboxInit_CharCodeFillWithEOS(mail->trainerName, TRAINER_NAME_LEN + 1);",
                            "dependência CharCode_FillWithEOS de Mail_Reset",
                        )?;
                        replace_upstream_once(
                            &mut helper,
                            "EasyChatSentence_Init(&mail->sentences[i]);",
                            "Arkeon_MailboxInit_EasyChatSentenceInit(&mail->sentences[i]);",
                            "dependência EasyChatSentence_Init de Mail_Reset",
                        )?;
                    }
                    _ => {}
                }
                generated_unit.push_str(&helper);
                generated_unit.push_str("\n\n");
            }
        }

        if init_function == "Party_Init" {
            let pokemon_source_path = source_dir.join("pokemon.c");
            let math_source_path = source_dir.join("math_util.c");
            let math_header_path = source_dir
                .parent()
                .unwrap_or(source_dir)
                .join("include/math_util.h");
            let pokemon_source = fs::read_to_string(&pokemon_source_path).map_err(|error| {
                format!(
                    "não foi possível ler {}: {error}",
                    pokemon_source_path.display()
                )
            })?;
            let math_source = fs::read_to_string(&math_source_path).map_err(|error| {
                format!(
                    "não foi possível ler {}: {error}",
                    math_source_path.display()
                )
            })?;
            let math_header = fs::read_to_string(&math_header_path).map_err(|error| {
                format!(
                    "não foi possível ler {}: {error}",
                    math_header_path.display()
                )
            })?;
            if pokemon_source.len() > 2 * 1024 * 1024 || math_source.len() > 512 * 1024 {
                return Err("fontes Party/Pokémon/RNG excedem o limite de auditoria".to_owned());
            }
            println!("cargo:rerun-if-changed={}", pokemon_source_path.display());
            println!("cargo:rerun-if-changed={}", math_source_path.display());
            println!("cargo:rerun-if-changed={}", math_header_path.display());

            generated_unit.push_str("#include \"pokemon.h\"\n");
            generated_unit.push_str(&extract_c_macro(&math_header, "LCRNG_MULTIPLIER")?);
            generated_unit.push('\n');
            generated_unit.push_str(&extract_c_macro(&math_header, "LCRNG_INCREMENT")?);
            generated_unit.push_str("\n\n");

            // A Party original inicializa seis Pokémon. Cada Pokémon codifica
            // seus blocos com EncodeData; extraímos o helper e seu LCRNG original
            // da revisão fixada, em vez de zerar os dados ou duplicar o algoritmo.
            generated_unit.push_str(&extract_c_function(
                &math_source,
                "static u16 LCRNG_NextFrom(u32 *seed)",
            )?);
            generated_unit.push_str("\n\n");
            let mut encode_data = extract_c_function(
                &math_source,
                "void EncodeData(void *data, u32 size, u32 seed)",
            )?;
            replace_upstream_once(
                &mut encode_data,
                "for (int i = 0; i < size / 2; i++) {",
                "for (u32 i = 0; i < size / 2; i++) {",
                "índice unsigned da rotina EncodeData no host",
            )?;
            replace_upstream_once(
                &mut encode_data,
                "void EncodeData(",
                "static void Arkeon_PokemonInit_EncodeData(",
                "símbolo local EncodeData de Party_Init",
            )?;
            generated_unit.push_str(&encode_data);
            generated_unit.push_str("\n\n");
            let mut encrypt_data = extract_c_function(
                &pokemon_source,
                "static void Pokemon_EncryptData(void *data, u32 bytes, u32 seed)",
            )?;
            replace_upstream_once(
                &mut encrypt_data,
                "EncodeData(data, bytes, seed);",
                "Arkeon_PokemonInit_EncodeData(data, bytes, seed);",
                "dependência EncodeData de Pokemon_Init",
            )?;
            generated_unit.push_str(&encrypt_data);
            generated_unit.push_str("\n\n");
            generated_unit.push_str(&extract_c_function(
                &pokemon_source,
                "void Pokemon_Init(Pokemon *mon)",
            )?);
            generated_unit.push_str("\n\n");
            let mut party_init_with_capacity = extract_c_function(
                &source,
                "void Party_InitWithCapacity(Party *party, int capacity)",
            )?;
            replace_upstream_once(
                &mut party_init_with_capacity,
                "GF_ASSERT(capacity <= MAX_PARTY_SIZE);",
                "GF_ASSERT(capacity <= (int)MAX_PARTY_SIZE);",
                "comparação de capacidade da Party no host",
            )?;
            generated_unit.push_str(&party_init_with_capacity);
            generated_unit.push_str("\n\n");
        }

        if init_function == "PalParkTransfer_Init" {
            let pokemon_source_path = source_dir.join("pokemon.c");
            let math_source_path = source_dir.join("math_util.c");
            let math_header_path = source_dir
                .parent()
                .unwrap_or(source_dir)
                .join("include/math_util.h");
            let pokemon_source = fs::read_to_string(&pokemon_source_path).map_err(|error| {
                format!(
                    "não foi possível ler {}: {error}",
                    pokemon_source_path.display()
                )
            })?;
            let math_source = fs::read_to_string(&math_source_path).map_err(|error| {
                format!(
                    "não foi possível ler {}: {error}",
                    math_source_path.display()
                )
            })?;
            let math_header = fs::read_to_string(&math_header_path).map_err(|error| {
                format!(
                    "não foi possível ler {}: {error}",
                    math_header_path.display()
                )
            })?;
            if pokemon_source.len() > 2 * 1024 * 1024 || math_source.len() > 512 * 1024 {
                return Err("fontes PalPark/Pokémon/RNG excedem o limite de auditoria".to_owned());
            }
            println!("cargo:rerun-if-changed={}", pokemon_source_path.display());
            println!("cargo:rerun-if-changed={}", math_source_path.display());
            println!("cargo:rerun-if-changed={}", math_header_path.display());

            generated_unit.push_str("#include \"pokemon.h\"\n");
            generated_unit.push_str(&extract_c_macro(&math_header, "LCRNG_MULTIPLIER")?);
            generated_unit.push('\n');
            generated_unit.push_str(&extract_c_macro(&math_header, "LCRNG_INCREMENT")?);
            generated_unit.push_str("\n\n");
            generated_unit.push_str(&extract_c_function(
                &math_source,
                "static u16 LCRNG_NextFrom(u32 *seed)",
            )?);
            generated_unit.push_str("\n\n");

            let mut encode_data = extract_c_function(
                &math_source,
                "void EncodeData(void *data, u32 size, u32 seed)",
            )?;
            replace_upstream_once(
                &mut encode_data,
                "for (int i = 0; i < size / 2; i++) {",
                "for (u32 i = 0; i < size / 2; i++) {",
                "índice unsigned da rotina EncodeData de PalParkTransfer_Init",
            )?;
            replace_upstream_once(
                &mut encode_data,
                "void EncodeData(",
                "static void Arkeon_PalParkTransfer_EncodeData(",
                "símbolo local EncodeData de PalParkTransfer_Init",
            )?;
            generated_unit.push_str(&encode_data);
            generated_unit.push_str("\n\n");

            let mut encrypt_data = extract_c_function(
                &pokemon_source,
                "static void Pokemon_EncryptData(void *data, u32 bytes, u32 seed)",
            )?;
            replace_upstream_once(
                &mut encrypt_data,
                "EncodeData(data, bytes, seed);",
                "Arkeon_PalParkTransfer_EncodeData(data, bytes, seed);",
                "dependência EncodeData de Pokemon_EncryptData no PalPark",
            )?;
            replace_upstream_once(
                &mut encrypt_data,
                "static void Pokemon_EncryptData(",
                "static void Arkeon_PalParkTransfer_PokemonEncryptData(",
                "símbolo local Pokemon_EncryptData do PalPark",
            )?;
            generated_unit.push_str(&encrypt_data);
            generated_unit.push_str("\n\n");

            let mut pokemon_init =
                extract_c_function(&pokemon_source, "void Pokemon_Init(Pokemon *mon)")?;
            replace_upstream_once(
                &mut pokemon_init,
                "Pokemon_EncryptData(&mon->box.dataBlocks,",
                "Arkeon_PalParkTransfer_PokemonEncryptData(&mon->box.dataBlocks,",
                "primeiro uso de Pokemon_EncryptData em Pokemon_Init do PalPark",
            )?;
            replace_upstream_once(
                &mut pokemon_init,
                "Pokemon_EncryptData(&mon->party,",
                "Arkeon_PalParkTransfer_PokemonEncryptData(&mon->party,",
                "segundo uso de Pokemon_EncryptData em Pokemon_Init do PalPark",
            )?;
            replace_upstream_once(
                &mut pokemon_init,
                "void Pokemon_Init(",
                "static void Arkeon_PalParkTransfer_PokemonInit(",
                "símbolo local Pokemon_Init de PalParkTransfer_Init",
            )?;
            generated_unit.push_str(&pokemon_init);
            generated_unit.push_str("\n\n");
        }

        if init_function == "Daycare_Init" {
            let pokemon_source_path = source_dir.join("pokemon.c");
            let math_source_path = source_dir.join("math_util.c");
            let math_header_path = source_dir
                .parent()
                .unwrap_or(source_dir)
                .join("include/math_util.h");
            let pokemon_source = fs::read_to_string(&pokemon_source_path).map_err(|error| {
                format!(
                    "não foi possível ler {}: {error}",
                    pokemon_source_path.display()
                )
            })?;
            let math_source = fs::read_to_string(&math_source_path).map_err(|error| {
                format!(
                    "não foi possível ler {}: {error}",
                    math_source_path.display()
                )
            })?;
            let math_header = fs::read_to_string(&math_header_path).map_err(|error| {
                format!(
                    "não foi possível ler {}: {error}",
                    math_header_path.display()
                )
            })?;
            if pokemon_source.len() > 2 * 1024 * 1024 || math_source.len() > 512 * 1024 {
                return Err("fontes Daycare/Pokémon/RNG excedem o limite de auditoria".to_owned());
            }
            println!("cargo:rerun-if-changed={}", pokemon_source_path.display());
            println!("cargo:rerun-if-changed={}", math_source_path.display());
            println!("cargo:rerun-if-changed={}", math_header_path.display());

            generated_unit.push_str("#include \"pokemon.h\"\n");
            generated_unit.push_str(&extract_c_macro(&math_header, "LCRNG_MULTIPLIER")?);
            generated_unit.push('\n');
            generated_unit.push_str(&extract_c_macro(&math_header, "LCRNG_INCREMENT")?);
            generated_unit.push_str("\n\n");
            generated_unit.push_str(&extract_c_function(
                &math_source,
                "static u16 LCRNG_NextFrom(u32 *seed)",
            )?);
            generated_unit.push_str("\n\n");

            let mut encode_data = extract_c_function(
                &math_source,
                "void EncodeData(void *data, u32 size, u32 seed)",
            )?;
            replace_upstream_once(
                &mut encode_data,
                "for (int i = 0; i < size / 2; i++) {",
                "for (u32 i = 0; i < size / 2; i++) {",
                "índice unsigned da rotina EncodeData no host para Daycare",
            )?;
            replace_upstream_once(
                &mut encode_data,
                "void EncodeData(",
                "static void Arkeon_DaycareInit_EncodeData(",
                "símbolo local EncodeData de Daycare_Init",
            )?;
            generated_unit.push_str(&encode_data);
            generated_unit.push_str("\n\n");

            let mut encrypt_data = extract_c_function(
                &pokemon_source,
                "static void Pokemon_EncryptData(void *data, u32 bytes, u32 seed)",
            )?;
            replace_upstream_once(
                &mut encrypt_data,
                "EncodeData(data, bytes, seed);",
                "Arkeon_DaycareInit_EncodeData(data, bytes, seed);",
                "dependência EncodeData de BoxPokemon_Init",
            )?;
            generated_unit.push_str(&encrypt_data);
            generated_unit.push_str("\n\n");
            generated_unit.push_str(&extract_c_function(
                &pokemon_source,
                "void BoxPokemon_Init(BoxPokemon *boxMon)",
            )?);
            generated_unit.push_str(
                "\n\nvoid Arkeon_Daycare_Init_Layout(size_t *values)\n\
                 {\n\
                     if (values == NULL) return;\n\
                     values[0] = sizeof(Daycare);\n\
                     values[1] = sizeof(BoxPokemon);\n\
                     values[2] = offsetof(Daycare, mons) + offsetof(DaycareMon, boxMon);\n\
                     values[3] = offsetof(Daycare, mons) + sizeof(DaycareMon) + offsetof(DaycareMon, boxMon);\n\
                     values[4] = offsetof(BoxPokemon, dataBlocks);\n\
                     values[5] = sizeof(((BoxPokemon *)0)->dataBlocks);\n\
                     values[6] = offsetof(Daycare, offspringPersonality);\n\
                     values[7] = offsetof(Daycare, stepCounter);\n\
                     values[8] = offsetof(Daycare, mons) + offsetof(DaycareMon, steps);\n\
                     values[9] = offsetof(Daycare, mons) + sizeof(DaycareMon) + offsetof(DaycareMon, steps);\n\
                 }\n",
            );
        }

        if init_function == "FieldOverworldState_Init" {
            generated_unit.push_str(
                "#include \"overworld_map_history.h\"\n\
                 #include \"struct_defs/player_data.h\"\n",
            );
            for (source_name, helper) in [
                ("overworld_map_history.c", "OverworldMapHistory_Clear"),
                ("player_avatar.c", "PlayerData_Init"),
                ("spawn_locations.c", "FieldOverworldState_GetDefaultWarpID"),
            ] {
                let helper_path = source_dir.join(source_name);
                let helper_source = fs::read_to_string(&helper_path).map_err(|error| {
                    format!("não foi possível ler {}: {error}", helper_path.display())
                })?;
                if helper_source.len() > 2 * 1024 * 1024 {
                    return Err(format!(
                        "fonte {} excede o limite de auditoria",
                        helper_path.display()
                    ));
                }
                println!("cargo:rerun-if-changed={}", helper_path.display());
                generated_unit.push_str(&extract_c_function_named(&helper_source, helper)?);
                generated_unit.push_str("\n\n");
            }
            generated_unit.push_str(
                "\nvoid Arkeon_FieldOverworldState_Init_Layout(size_t *values)\n{\n\
                     if (values == NULL) return;\n\
                     values[0] = sizeof(FieldOverworldState);\n\
                     values[1] = _Alignof(FieldOverworldState);\n\
                     values[2] = offsetof(FieldOverworldState, blackOutWarpId);\n\
                     values[3] = offsetof(FieldOverworldState, mapHistory);\n\
                     values[4] = sizeof(OverworldMapHistory);\n\
                     values[5] = offsetof(FieldOverworldState, playerData);\n\
                     values[6] = sizeof(PlayerData);\n\
                 }\n",
            );
        }

        if init_function == "ImageClips_Init" {
            generated_unit.push_str("#include \"generated/backdrops.h\"\n");
            generated_unit.push_str(&extract_c_macro(&source, "PHOTO_EMPTY_MAGIC")?);
            generated_unit.push_str("\n\n");
            for helper in [
                "DressUpPhoto_InitInternal",
                "inline_02029BFC_1",
                "BackdropFlags_SetCount",
                "FashionCase_Init",
            ] {
                generated_unit.push_str(&extract_c_function_named(&source, helper)?);
                generated_unit.push_str("\n\n");
            }
            generated_unit.push_str(
                "\nvoid Arkeon_ImageClips_Init_Layout(size_t *values)\n{\n\
                     if (values == NULL) return;\n\
                     values[0] = sizeof(ImageClips);\n\
                     values[1] = offsetof(ImageClips, savedPhotos);\n\
                     values[2] = SAVED_PHOTOS_COUNT;\n\
                     values[3] = sizeof(DressUpPhoto);\n\
                     values[4] = offsetof(DressUpPhoto, integrity);\n\
                     values[5] = offsetof(ImageClips, unk_4C8);\n\
                     values[6] = 5;\n\
                     values[7] = sizeof(UnkStruct_02029C88);\n\
                     values[8] = offsetof(UnkStruct_02029C88, integrity);\n\
                     values[9] = offsetof(ImageClips, fashionCase);\n\
                     values[10] = offsetof(FashionCase, backdropFlags);\n\
                     values[11] = sizeof(((FashionCase *)0)->backdropFlags);\n\
                     values[12] = BACKDROP_COUNT;\n\
                 }\n",
            );
        }

        if init_function == "PoffinCase_Init" {
            generated_unit.push_str("#include \"poffin_types.h\"\n");
            generated_unit.push_str(&extract_c_macro(&source, "TYPE_NONE")?);
            generated_unit.push('\n');
            generated_unit.push_str(&extract_c_function_named(&source, "Poffin_Clear")?);
            generated_unit.push_str("\n\n");
        }

        if init_function == "TrainerCaseSaveData_Init" {
            generated_unit.push_str(&extract_c_function_named(
                &source,
                "TrainerCaseSaveData_GetTrainerCaseSaveDataBadges",
            )?);
            generated_unit.push_str("\n\n");
            generated_unit.push_str(&extract_c_function_named(
                &source,
                "TrainerCaseSaveDataBadge_SetPolish",
            )?);
            generated_unit.push_str("\n\n");
        }

        if init_function == "PalPad_Init" {
            generated_unit.push_str("#include \"constants/charcode.h\"\n");
        }

        if init_function == "Poketch_Init" {
            generated_unit.push_str(&extract_c_static_initializer_named(
                &source,
                "sDefaultMapMarkers",
            )?);
            generated_unit.push_str("\n\n");
            generated_unit.push_str(&extract_c_function_named(&source, "Poketch_RegisterApp")?);
            generated_unit.push_str("\n\n");
        }

        if init_function == "Pokedex_Init" {
            generated_unit.push_str("#include \"constants/forms.h\"\n");
            for helper in ["WriteBit_Deoxys", "UpdateFormArray_Deoxys", "InitDeoxys"] {
                generated_unit.push_str(&extract_c_function_named(&source, helper)?);
                generated_unit.push_str("\n\n");
            }
        }

        if init_function == "GameRecords_Init" {
            let math_source_path = source_dir.join("math_util.c");
            let math_header_path = source_dir
                .parent()
                .unwrap_or(source_dir)
                .join("include/math_util.h");
            let records_list_path = source_dir
                .parent()
                .unwrap_or(source_dir)
                .join("generated/game_records.txt");
            let math_source = fs::read_to_string(&math_source_path).map_err(|error| {
                format!(
                    "não foi possível ler {}: {error}",
                    math_source_path.display()
                )
            })?;
            let math_header = fs::read_to_string(&math_header_path).map_err(|error| {
                format!(
                    "não foi possível ler {}: {error}",
                    math_header_path.display()
                )
            })?;
            let records_list = fs::read_to_string(&records_list_path).map_err(|error| {
                format!(
                    "não foi possível ler {}: {error}",
                    records_list_path.display()
                )
            })?;
            if math_source.len() > 512 * 1024 || records_list.len() > 64 * 1024 {
                return Err("fontes de GameRecords/LCRNG excedem o limite de auditoria".to_owned());
            }
            println!("cargo:rerun-if-changed={}", math_source_path.display());
            println!("cargo:rerun-if-changed={}", math_header_path.display());
            println!("cargo:rerun-if-changed={}", records_list_path.display());

            let record_index = |name: &str| -> Result<usize, String> {
                records_list
                    .lines()
                    .map(str::trim)
                    .position(|entry| entry == name)
                    .ok_or_else(|| format!("{name} ausente em generated/game_records.txt"))
            };
            let record_steps = record_index("RECORD_STEPS")?;
            let trainer_score = record_index("RECORD_TRAINER_SCORE")?;
            generated_unit.push_str(&format!(
                "#define RECORD_STEPS {record_steps}\n\
                 #define RECORD_TRAINER_SCORE {trainer_score}\n\
                 #define START_ENCODED_RECORDS RECORD_TRAINER_SCORE\n\
                 #define SIZE_ENCODED_RECORDS (sizeof(GameRecords) - sizeof(EncodingSeed) - (START_ENCODED_RECORDS * sizeof(u32)))\n\n"
            ));
            generated_unit.push_str(&extract_c_macro(&math_header, "LCRNG_MULTIPLIER")?);
            generated_unit.push('\n');
            generated_unit.push_str(&extract_c_macro(&math_header, "LCRNG_INCREMENT")?);
            generated_unit.push_str("\n\n");
            generated_unit.push_str(&extract_c_function(
                &math_source,
                "static u16 LCRNG_NextFrom(u32 *seed)",
            )?);
            generated_unit.push_str("\n\n");

            let mut sum_bytes = extract_c_function_named(&math_source, "SumBytes")?;
            replace_upstream_once(
                &mut sum_bytes,
                "for (int i = 0; i < size; i++) {",
                "for (u32 i = 0; i < size; i++) {",
                "índice unsigned da rotina SumBytes de GameRecords_Init",
            )?;
            replace_upstream_once(
                &mut sum_bytes,
                "u32 SumBytes(",
                "static u32 Arkeon_GameRecordsInit_SumBytes(",
                "símbolo local SumBytes de GameRecords_Init",
            )?;
            generated_unit.push_str(&sum_bytes);
            generated_unit.push_str("\n\n");

            let mut encode_data = extract_c_function_named(&math_source, "EncodeData")?;
            replace_upstream_once(
                &mut encode_data,
                "for (int i = 0; i < size / 2; i++) {",
                "for (u32 i = 0; i < size / 2; i++) {",
                "índice unsigned da rotina EncodeData de GameRecords_Init",
            )?;
            replace_upstream_once(
                &mut encode_data,
                "void EncodeData(",
                "static void Arkeon_GameRecordsInit_EncodeData(",
                "símbolo local EncodeData de GameRecords_Init",
            )?;
            generated_unit.push_str(&encode_data);
            generated_unit.push_str("\n\n");

            generated_unit.push_str(&extract_c_function_named(&source, "HashEncodingSeed")?);
            generated_unit.push_str("\n\n");
            let mut encode_game_records = extract_c_function_named(&source, "EncodeGameRecords")?;
            replace_upstream_once(
                &mut encode_game_records,
                "SumBytes(",
                "Arkeon_GameRecordsInit_SumBytes(",
                "dependência SumBytes de EncodeGameRecords",
            )?;
            replace_upstream_once(
                &mut encode_game_records,
                "EncodeData(",
                "Arkeon_GameRecordsInit_EncodeData(",
                "dependência EncodeData de EncodeGameRecords",
            )?;
            generated_unit.push_str(&encode_game_records);
            generated_unit.push_str("\n\n");
            generated_unit.push_str(
                "/* NitroSDK ABI service supplied by the persistent engine runtime. */\n\
                 extern u32 OS_GetVBlankCount(void);\n\n",
            );
        }

        if init_function == "RecordMixedRNG_Init" {
            generated_unit.push_str("#include \"constants/charcode.h\"\n");
            generated_unit.push_str("RecordMixedRNG *sRNGCollection;\n\n");
        }

        if matches!(
            init_function.as_str(),
            "TVBroadcast_Init"
                | "Rankings_Init"
                | "WiFiHistory_Init"
                | "MysteryGift_Init"
                | "LinkContestRecords_Init"
                | "UnlockedEasyChatWords_Init"
                | "Email_Init"
        ) {
            generated_unit.push_str(
                r#"
static void Arkeon_SaveInit_SetChecksum(void *page, size_t rawSize)
{
    u8 *bytes = (u8 *)page;
    size_t checksumSize = rawSize + 4 - (rawSize % 4);
    u16 crc = 0xFFFF;
    size_t i;
    int bit;

    for (i = 0; i < checksumSize; i++) {
        crc ^= (u16)bytes[i] << 8;
        for (bit = 0; bit < 8; bit++) {
            crc = (crc & 0x8000) ? (u16)((crc << 1) ^ 0x1021) : (u16)(crc << 1);
        }
    }

    bytes[checksumSize] = (u8)(crc & 0xFF);
    bytes[checksumSize + 1] = (u8)(crc >> 8);
}
"#,
            );
        }

        if init_function == "Rankings_Init" {
            generated_unit.push_str("#include \"constants/charcode.h\"\n");
            generated_unit.push_str("#include \"charcode_util.h\"\n");
            let charcode_source_path = source_dir.join("charcode_util.c");
            let charcode_source = fs::read_to_string(&charcode_source_path).map_err(|error| {
                format!(
                    "não foi possível ler {}: {error}",
                    charcode_source_path.display()
                )
            })?;
            if charcode_source.len() > 512 * 1024 {
                return Err(format!(
                    "fonte {} excede o limite de auditoria",
                    charcode_source_path.display()
                ));
            }
            println!("cargo:rerun-if-changed={}", charcode_source_path.display());
            let mut fill_with = extract_c_function_named(&charcode_source, "CharCode_FillWith")?;
            replace_upstream_once(
                &mut fill_with,
                "int i;\n    for (i = 0; i < num; i++) {",
                "u32 i;\n    for (i = 0; i < num; i++) {",
                "índice unsigned de CharCode_FillWith em Rankings_Init",
            )?;
            replace_upstream_once(
                &mut fill_with,
                "charcode_t *CharCode_FillWith(",
                "static charcode_t *Arkeon_RankingsInit_CharCodeFillWith(",
                "símbolo local CharCode_FillWith de Rankings_Init",
            )?;
            generated_unit.push_str(&fill_with);
            generated_unit.push_str("\n\n");

            let mut fill_with_eos =
                extract_c_function_named(&charcode_source, "CharCode_FillWithEOS")?;
            replace_upstream_once(
                &mut fill_with_eos,
                "CharCode_FillWith(",
                "Arkeon_RankingsInit_CharCodeFillWith(",
                "dependência CharCode_FillWith de CharCode_FillWithEOS",
            )?;
            replace_upstream_once(
                &mut fill_with_eos,
                "charcode_t *CharCode_FillWithEOS(",
                "static charcode_t *Arkeon_RankingsInit_CharCodeFillWithEOS(",
                "símbolo local CharCode_FillWithEOS de Rankings_Init",
            )?;
            generated_unit.push_str(&fill_with_eos);
            generated_unit.push_str("\n\n");

            let mut ranking_entry_clear = extract_c_function_named(&source, "RankingEntry_Clear")?;
            replace_upstream_once(
                &mut ranking_entry_clear,
                "CharCode_FillWithEOS(",
                "Arkeon_RankingsInit_CharCodeFillWithEOS(",
                "dependência CharCode_FillWithEOS de RankingEntry_Clear",
            )?;
            replace_upstream_once(
                &mut ranking_entry_clear,
                "void RankingEntry_Clear(",
                "static void Arkeon_RankingsInit_RankingEntryClear(",
                "símbolo local RankingEntry_Clear de Rankings_Init",
            )?;
            replace_upstream_once(
                &mut ranking_entry_clear,
                "    SaveData_SetChecksum(SAVE_TABLE_ENTRY_RANKINGS);",
                "    /* Rankings_Init grava o checksum uma vez após limpar todas as entradas. */",
                "adiar checksum individual de RankingEntry_Clear",
            )?;
            generated_unit.push_str(&ranking_entry_clear);
            generated_unit.push_str("\n\n");
        }

        if init_function == "MiscSaveBlock_Init" {
            generated_unit.push_str(
                r#"#include "constants/charcode.h"
#include "generated/text_banks.h"
#include "berry_patches.h"
#include "easy_chat_sentence.h"
#include "easy_chat_words.h"
#include "persisted_map_features.h"
"#,
            );

            append_easy_chat_text_bank_counts(&mut generated_unit, source_dir)?;

            append_text_message_define(
                &mut generated_unit,
                source_dir,
                "union_room_sentences",
                "UnionRoomSentences_Text_BlankHello",
            )?;
            append_text_message_define(
                &mut generated_unit,
                source_dir,
                "greetings",
                "Greetings_Text_Regards",
            )?;

            for (source_name, helper_name, original_signature, local_signature) in [
                (
                    "berry_patches.c",
                    "BerryPatches_Clear",
                    "void BerryPatches_Clear(",
                    "static void Arkeon_MiscSaveBlock_BerryPatchesClear(",
                ),
                (
                    "persisted_map_features.c",
                    "PersistedMapFeatures_Init",
                    "void PersistedMapFeatures_Init(",
                    "static void Arkeon_MiscSaveBlock_PersistedMapFeaturesInit(",
                ),
                (
                    "easy_chat_sentence.c",
                    "EasyChatSentence_InitWithType",
                    "void EasyChatSentence_InitWithType(",
                    "static void Arkeon_MiscSaveBlock_EasyChatSentenceInitWithType(",
                ),
                (
                    "easy_chat_words.c",
                    "EasyChatWord_FromBankAndEntry",
                    "u16 EasyChatWord_FromBankAndEntry(",
                    "static u16 Arkeon_MiscSaveBlock_EasyChatWordFromBankAndEntry(",
                ),
            ] {
                let helper_path = source_dir.join(source_name);
                let helper_source = fs::read_to_string(&helper_path).map_err(|error| {
                    format!("não foi possível ler {}: {error}", helper_path.display())
                })?;
                if helper_source.len() > 512 * 1024 {
                    return Err(format!(
                        "fonte {} excede o limite de auditoria",
                        helper_path.display()
                    ));
                }
                println!("cargo:rerun-if-changed={}", helper_path.display());
                let mut helper = extract_c_function_named(&helper_source, helper_name)?;
                replace_upstream_once(
                    &mut helper,
                    original_signature,
                    local_signature,
                    "helper determinístico de MiscSaveBlock_Init",
                )?;
                if helper_name == "EasyChatWord_FromBankAndEntry" {
                    // As arrays globais vêm antes da função no source original,
                    // preserve a mesma ordem para que o C compile sem declarações
                    // implícitas ou protótipos fabricados.
                    for declaration in ["sTextBankEntryCounts", "sTextBanks"] {
                        generated_unit.push_str(&extract_c_line_range(
                            &helper_source,
                            &format!("static const u16 {declaration}[] = {{"),
                            "};",
                        )?);
                        generated_unit.push_str("\n\n");
                    }
                }

                generated_unit.push_str(&helper);
                generated_unit.push_str("\n\n");
            }
        }

        if init_function == "BattleFrontier_Init" {
            generated_unit.push_str(
                r#"#include "battle_tower_save.h"
#include "battle_factory_save.h"
#include "battle_hall_save.h"
#include "battle_castle_save.h"
#include "battle_arcade_save.h"
#include "easy_chat_sentence.h"
#include "easy_chat_words.h"
#include "applications/easy_chat/defs.h"
#include "generated/text_banks.h"
"#,
            );

            for (bank_name, message_symbol) in [
                (
                    "pre_battle_sentences",
                    "PreBattleSentences_Text_PleaseBlank",
                ),
                ("win_sentences", "WinSentences_Text_IWinBlank"),
                ("win_sentences", "WinSentences_Text_BlankYay"),
                ("loss_sentences", "LossSentences_Text_YouWinBlank"),
                ("trainer_words", "TrainerWords_Text_ComeOn"),
                ("trainer_words", "TrainerWords_Text_Easy"),
                ("trainer_words", "TrainerWords_Text_No1"),
                ("feelings", "Feelings_Text_Regret"),
            ] {
                append_text_message_define(
                    &mut generated_unit,
                    source_dir,
                    bank_name,
                    message_symbol,
                )?;
            }

            append_easy_chat_text_bank_counts(&mut generated_unit, source_dir)?;

            let easy_chat_words_path = source_dir.join("easy_chat_words.c");
            let easy_chat_words_source =
                fs::read_to_string(&easy_chat_words_path).map_err(|error| {
                    format!(
                        "não foi possível ler {}: {error}",
                        easy_chat_words_path.display()
                    )
                })?;
            if easy_chat_words_source.len() > 512 * 1024 {
                return Err(format!(
                    "fonte {} excede o limite de auditoria",
                    easy_chat_words_path.display()
                ));
            }
            println!("cargo:rerun-if-changed={}", easy_chat_words_path.display());

            for declaration in ["sTextBankEntryCounts", "sTextBanks"] {
                generated_unit.push_str(&extract_c_line_range(
                    &easy_chat_words_source,
                    &format!("static const u16 {declaration}[] = {{"),
                    "};",
                )?);
                generated_unit.push_str("\n\n");
            }

            let mut easy_chat_word =
                extract_c_function_named(&easy_chat_words_source, "EasyChatWord_FromBankAndEntry")?;
            replace_upstream_once(
                &mut easy_chat_word,
                "u16 EasyChatWord_FromBankAndEntry(",
                "static u16 Arkeon_BattleFrontier_EasyChatWordFromBankAndEntry(",
                "símbolo local EasyChatWord_FromBankAndEntry de BattleFrontier_Init",
            )?;
            generated_unit.push_str(&easy_chat_word);
            generated_unit.push_str("\n\n");

            let easy_chat_sentence_path = source_dir.join("easy_chat_sentence.c");
            let easy_chat_sentence_source =
                fs::read_to_string(&easy_chat_sentence_path).map_err(|error| {
                    format!(
                        "não foi possível ler {}: {error}",
                        easy_chat_sentence_path.display()
                    )
                })?;
            if easy_chat_sentence_source.len() > 512 * 1024 {
                return Err(format!(
                    "fonte {} excede o limite de auditoria",
                    easy_chat_sentence_path.display()
                ));
            }
            println!(
                "cargo:rerun-if-changed={}",
                easy_chat_sentence_path.display()
            );

            let mut sentence_init = extract_c_function_named(
                &easy_chat_sentence_source,
                "EasyChatSentence_InitWithType",
            )?;
            replace_upstream_once(
                &mut sentence_init,
                "void EasyChatSentence_InitWithType(",
                "static void Arkeon_BattleFrontier_EasyChatSentenceInitWithType(",
                "símbolo local EasyChatSentence_InitWithType de BattleFrontier_Init",
            )?;
            generated_unit.push_str(&sentence_init);
            generated_unit.push_str("\n\n");

            let mut sentence_defaults = extract_c_function_named(
                &easy_chat_sentence_source,
                "EasyChatSentence_SetDefaultFrontierFields",
            )?;
            replace_upstream_once(
                &mut sentence_defaults,
                "void EasyChatSentence_SetDefaultFrontierFields(",
                "static void Arkeon_BattleFrontier_EasyChatSentenceSetDefaultFrontierFields(",
                "símbolo local EasyChatSentence_SetDefaultFrontierFields de BattleFrontier_Init",
            )?;

            let signed_bound_count = sentence_defaults
                .matches("type < NELEMS(defaultFrontierSentenceData)")
                .count();
            if signed_bound_count != 2 {
                return Err(format!(
                    "EasyChatSentence_SetDefaultFrontierFields deveria comparar o índice duas vezes com NELEMS; encontradas {signed_bound_count}"
                ));
            }
            sentence_defaults = sentence_defaults.replace(
                "type < NELEMS(defaultFrontierSentenceData)",
                "type < (int)NELEMS(defaultFrontierSentenceData)",
            );
            replace_upstream_once(
                &mut sentence_defaults,
                "EasyChatSentence_InitWithType(",
                "Arkeon_BattleFrontier_EasyChatSentenceInitWithType(",
                "dependência EasyChatSentence_InitWithType de defaults Frontier",
            )?;
            let easy_chat_word_call_count = sentence_defaults
                .matches("EasyChatWord_FromBankAndEntry(")
                .count();
            if easy_chat_word_call_count != 2 {
                return Err(format!(
                    "EasyChatSentence_SetDefaultFrontierFields deveria ter exatamente duas chamadas EasyChatWord_FromBankAndEntry; encontradas {easy_chat_word_call_count}"
                ));
            }
            sentence_defaults = sentence_defaults.replace(
                "EasyChatWord_FromBankAndEntry(",
                "Arkeon_BattleFrontier_EasyChatWordFromBankAndEntry(",
            );
            generated_unit.push_str(&sentence_defaults);
            generated_unit.push_str("\n\n");

            for (source_name, helper_name, original_signature, local_signature) in [
                (
                    "battle_tower_save.c",
                    "WifiBattleTowerRecord_Init",
                    "void WifiBattleTowerRecord_Init(",
                    "static void Arkeon_BattleFrontier_WifiBattleTowerRecordInit(",
                ),
                (
                    "battle_tower_save.c",
                    "FrontierEasyChatMessages_Init",
                    "void FrontierEasyChatMessages_Init(",
                    "static void Arkeon_BattleFrontier_FrontierEasyChatMessagesInit(",
                ),
                (
                    "battle_tower_save.c",
                    "WifiBattleTowerDownloadData_Init",
                    "void WifiBattleTowerDownloadData_Init(",
                    "static void Arkeon_BattleFrontier_WifiBattleTowerDownloadDataInit(",
                ),
                (
                    "battle_factory_save.c",
                    "BattleFactoryStreakFlags_Init",
                    "void BattleFactoryStreakFlags_Init(",
                    "static void Arkeon_BattleFrontier_BattleFactoryStreakFlagsInit(",
                ),
                (
                    "battle_hall_save.c",
                    "BattleHallStreakFlags_Init",
                    "void BattleHallStreakFlags_Init(",
                    "static void Arkeon_BattleFrontier_BattleHallStreakFlagsInit(",
                ),
                (
                    "battle_castle_save.c",
                    "BattleCastlePersistentSave_Init",
                    "void BattleCastlePersistentSave_Init(",
                    "static void Arkeon_BattleFrontier_BattleCastlePersistentSaveInit(",
                ),
                (
                    "battle_arcade_save.c",
                    "BattleArcadeStreakFlags_Init",
                    "void BattleArcadeStreakFlags_Init(",
                    "static void Arkeon_BattleFrontier_BattleArcadeStreakFlagsInit(",
                ),
            ] {
                let helper_path = source_dir.join(source_name);
                let helper_source = fs::read_to_string(&helper_path).map_err(|error| {
                    format!("não foi possível ler {}: {error}", helper_path.display())
                })?;
                if helper_source.len() > 512 * 1024 {
                    return Err(format!(
                        "fonte {} excede o limite de auditoria",
                        helper_path.display()
                    ));
                }
                println!("cargo:rerun-if-changed={}", helper_path.display());
                let mut helper = extract_c_function_named(&helper_source, helper_name)?;
                replace_upstream_once(
                    &mut helper,
                    original_signature,
                    local_signature,
                    "helper autossuficiente de BattleFrontier_Init",
                )?;
                if helper_name == "FrontierEasyChatMessages_Init" {
                    let default_sentence_call_count = helper
                        .matches("EasyChatSentence_SetDefaultFrontierFields(")
                        .count();
                    if default_sentence_call_count != 4 {
                        return Err(format!(
                            "FrontierEasyChatMessages_Init deveria ter exatamente quatro chamadas EasyChatSentence_SetDefaultFrontierFields; encontradas {default_sentence_call_count}"
                        ));
                    }
                    helper = helper.replace(
                        "EasyChatSentence_SetDefaultFrontierFields(",
                        "Arkeon_BattleFrontier_EasyChatSentenceSetDefaultFrontierFields(",
                    );
                }
                generated_unit.push_str(&helper);
                generated_unit.push_str("\n\n");
            }
        }

        if init_function == "UnlockedEasyChatWords_Init" {
            generated_unit.push_str(
                "#include \"constants/versions.h\"\n\
                 #define GAME_LANGUAGE LANGUAGE_ENGLISH\n",
            );
            for symbol in [
                "Greetings_Text_Konnichiwa",
                "Greetings_Text_Hello",
                "Greetings_Text_Bonjour",
                "Greetings_Text_Ciao",
                "Greetings_Text_Hallo",
                "Greetings_Text_Hola",
            ] {
                append_text_message_define(&mut generated_unit, source_dir, "greetings", symbol)?;
            }
            let mut unlock_greeting =
                extract_c_function_named(&source, "EasyChatWords_UnlockGreeting")?;
            replace_upstream_once(
                &mut unlock_greeting,
                "void EasyChatWords_UnlockGreeting(",
                "static void Arkeon_UnlockedEasyChatWords_UnlockGreeting(",
                "símbolo local EasyChatWords_UnlockGreeting de init",
            )?;
            replace_upstream_once(
                &mut unlock_greeting,
                "    SaveData_SetChecksum(SAVE_TABLE_ENTRY_UNLOCKED_EASY_CHAT_WORDS);",
                "    /* O checksum é gravado após o mapeamento de saudação. */",
                "adiar checksum de EasyChatWords_UnlockGreeting",
            )?;
            generated_unit.push_str(&unlock_greeting);
            generated_unit.push_str("\n\n");
        }

        generated_unit.push('\n');

        if init_function == "WiFiList_Init" {
            // Keep only the original WiFiList data-page initializer and the
            // original helper that creates/clears its persisted user record.
            // DWC online transport/authentication is intentionally not pulled
            // into this save-initialization path.
            let helper_path = source_dir.join("unk_02038FFC.c");
            let helper_source = fs::read_to_string(&helper_path).map_err(|error| {
                format!("não foi possível ler {}: {error}", helper_path.display())
            })?;
            if helper_source.len() > 128 * 1024 {
                return Err(format!(
                    "fonte {} excede o limite de extração WiFiList",
                    helper_path.display()
                ));
            }
            println!("cargo:rerun-if-changed={}", helper_path.display());
            generated_unit
                .push_str("#include \"struct_defs/wi_fi_list.h\"\n#include \"unk_02038FFC.h\"\n");

            let get_user_data = extract_c_function_named(&source, "WiFiList_GetUserData")?;
            let mut init_user_data = extract_c_function_named(&helper_source, "sub_02039034")?;
            let wifi_list_init = extract_c_function_named(&source, "WiFiList_Init")?;

            // Nitro toolchains encode the four-character Platinum game code
            // as ADAJ. Spell out the same big-endian tag numerically so host
            // compilers do not depend on multicharacter-literal extensions.
            replace_upstream_once(
                &mut init_user_data,
                "DWC_CreateUserData(userData, 'ADAJ');",
                "DWC_CreateUserData(userData, UINT32_C(0x4144414A));",
                "game code ADAJ in original sub_02039034",
            )?;

            generated_unit.push_str(&get_user_data);
            generated_unit.push_str("\n\n");
            generated_unit.push_str(&init_user_data);
            generated_unit.push_str("\n\n");
            generated_unit.push_str(&wifi_list_init);
            generated_unit.push_str(&format!(
                "\nint Arkeon_SaveInitEntry_{index:02}(void *page)\n{{\n    if (page == NULL || !Arkeon_Dwc_HasHostIdentity()) return 0;\n    WiFiList_Init((WiFiList *)page);\n    return 1;\n}}\n"
            ));
            let unit_path = out_dir.join(format!("save_table_init_{index:02}.c"));
            fs::write(&unit_path, generated_unit).map_err(|error| {
                format!("não foi possível gerar {}: {error}", unit_path.display())
            })?;
            println!("cargo:rerun-if-changed={}", unit_path.display());
            supported_init_cases.push((*data_id, index));
            continue;
        }

        // PCBoxes_Init is compiled once in the dedicated original unit above:
        // it needs the same host heap, NitroFS and session-bound SaveData
        // services used by the integration fixture. The SaveTable dispatcher
        // only forwards the exact page pointer; it does not duplicate or
        // replace the upstream initializer body.
        if init_function == "PCBoxes_Init" {
            // Keep the Platinum initializer behind a thread-local callback.
            // The pokeplatinum crate can validate its other SaveTable entries
            // without linking engine-only NitroFS/heap services. The engine
            // binds the original PCBoxes unit only when those session services
            // and SaveData are active on the calling thread.
            generated_unit.push_str(
                r#"
typedef void (*ArkeonPCBoxesInitCallback)(void *storage);

#if defined(_MSC_VER)
#define ARKEON_THREAD_LOCAL __declspec(thread)
#else
#define ARKEON_THREAD_LOCAL _Thread_local
#endif

static ARKEON_THREAD_LOCAL ArkeonPCBoxesInitCallback sArkeonPCBoxesInitCallback;

ArkeonPCBoxesInitCallback Arkeon_SaveTable_BindPCBoxesInitializer(
    ArkeonPCBoxesInitCallback callback)
{
    ArkeonPCBoxesInitCallback previous = sArkeonPCBoxesInitCallback;
    sArkeonPCBoxesInitCallback = callback;
    return previous;
}

void Arkeon_SaveTable_RestorePCBoxesInitializer(
    ArkeonPCBoxesInitCallback previous)
{
    sArkeonPCBoxesInitCallback = previous;
}
"#,
            );
            generated_unit.push_str(&format!(
                "\nint Arkeon_SaveInitEntry_{index:02}(void *page)\n{{\n    if (page == NULL || sArkeonPCBoxesInitCallback == NULL) return 0;\n    sArkeonPCBoxesInitCallback(page);\n    return 1;\n}}\n"
            ));
            let unit_path = out_dir.join(format!("save_table_init_{index:02}.c"));
            fs::write(&unit_path, generated_unit).map_err(|error| {
                format!("não foi possível gerar {}: {error}", unit_path.display())
            })?;
            println!("cargo:rerun-if-changed={}", unit_path.display());
            supported_init_cases.push((*data_id, index));
            continue;
        }

        let mut init_body = extract_c_function_named(&source, init_function)?;

        match init_function.as_str() {
            "BattleFrontier_Init" => {
                for (original, local) in [
                    (
                        "WifiBattleTowerRecord_Init(",
                        "Arkeon_BattleFrontier_WifiBattleTowerRecordInit(",
                    ),
                    (
                        "FrontierEasyChatMessages_Init(",
                        "Arkeon_BattleFrontier_FrontierEasyChatMessagesInit(",
                    ),
                    (
                        "WifiBattleTowerDownloadData_Init(",
                        "Arkeon_BattleFrontier_WifiBattleTowerDownloadDataInit(",
                    ),
                    (
                        "BattleFactoryStreakFlags_Init(",
                        "Arkeon_BattleFrontier_BattleFactoryStreakFlagsInit(",
                    ),
                    (
                        "BattleHallStreakFlags_Init(",
                        "Arkeon_BattleFrontier_BattleHallStreakFlagsInit(",
                    ),
                    (
                        "BattleCastlePersistentSave_Init(",
                        "Arkeon_BattleFrontier_BattleCastlePersistentSaveInit(",
                    ),
                    (
                        "BattleArcadeStreakFlags_Init(",
                        "Arkeon_BattleFrontier_BattleArcadeStreakFlagsInit(",
                    ),
                ] {
                    replace_upstream_once(
                        &mut init_body,
                        original,
                        local,
                        "chamada original de sub-inicializador Battle Frontier",
                    )?;
                }
            }
            "MiscSaveBlock_Init" => {
                replace_upstream_once(
                    &mut init_body,
                    "BerryPatches_Clear(miscSave->berryPatches);",
                    "Arkeon_MiscSaveBlock_BerryPatchesClear(miscSave->berryPatches);",
                    "BerryPatches_Clear de MiscSaveBlock_Init",
                )?;
                replace_upstream_once(
                    &mut init_body,
                    "PersistedMapFeatures_Init(&miscSave->persistedMapFeatures);",
                    "Arkeon_MiscSaveBlock_PersistedMapFeaturesInit(&miscSave->persistedMapFeatures);",
                    "PersistedMapFeatures_Init de MiscSaveBlock_Init",
                )?;
                replace_upstream_once(
                    &mut init_body,
                    "EasyChatSentence_InitWithType(&miscSave->introMsg, EASY_CHAT_SENTENCE_TYPE_UNION_ROOM);",
                    "Arkeon_MiscSaveBlock_EasyChatSentenceInitWithType(&miscSave->introMsg, EASY_CHAT_SENTENCE_TYPE_UNION_ROOM);",
                    "EasyChatSentence_InitWithType de MiscSaveBlock_Init",
                )?;
                replace_upstream_once(
                    &mut init_body,
                    "EasyChatWord_FromBankAndEntry(TEXT_BANK_GREETINGS, Greetings_Text_Regards)",
                    "Arkeon_MiscSaveBlock_EasyChatWordFromBankAndEntry(TEXT_BANK_GREETINGS, Greetings_Text_Regards)",
                    "EasyChatWord_FromBankAndEntry de MiscSaveBlock_Init",
                )?;
            }
            "TVBroadcast_Init" => replace_upstream_once(
                &mut init_body,
                "SaveData_SetChecksum(SAVE_TABLE_ENTRY_TV_BROADCAST);",
                "Arkeon_SaveInit_SetChecksum(broadcast, sizeof(*broadcast));",
                "checksum da página TVBroadcast original",
            )?,
            "WiFiHistory_Init" => replace_upstream_once(
                &mut init_body,
                "SaveData_SetChecksum(SAVE_TABLE_ENTRY_WIFI_HISTORY);",
                "Arkeon_SaveInit_SetChecksum(wiFiHistory, sizeof(*wiFiHistory));",
                "checksum da página WiFiHistory original",
            )?,
            "MysteryGift_Init" => replace_upstream_once(
                &mut init_body,
                "SaveData_SetChecksum(SAVE_TABLE_ENTRY_MYSTERY_GIFT);",
                "Arkeon_SaveInit_SetChecksum(mysteryGift, sizeof(*mysteryGift));",
                "checksum da página MysteryGift original",
            )?,
            "LinkContestRecords_Init" => replace_upstream_once(
                &mut init_body,
                "SaveData_SetChecksum(SAVE_TABLE_ENTRY_LINK_CONTEST_RECORDS);",
                "Arkeon_SaveInit_SetChecksum(linkContestRecords, sizeof(*linkContestRecords));",
                "checksum da página LinkContestRecords original",
            )?,
            "Email_Init" => replace_upstream_once(
                &mut init_body,
                "SaveData_SetChecksum(SAVE_TABLE_ENTRY_EMAIL);",
                "Arkeon_SaveInit_SetChecksum(param0, sizeof(*param0));",
                "checksum da página Email original",
            )?,
            "Rankings_Init" => {
                replace_upstream_once(
                    &mut init_body,
                    "RankingEntry_Clear(",
                    "Arkeon_RankingsInit_RankingEntryClear(",
                    "RankingEntry_Clear original de Rankings_Init",
                )?;
                replace_upstream_once(
                    &mut init_body,
                    "SaveData_SetChecksum(SAVE_TABLE_ENTRY_RANKINGS);",
                    "Arkeon_SaveInit_SetChecksum(rankings, sizeof(*rankings));",
                    "checksum da página Rankings original",
                )?;
            }
            "UnlockedEasyChatWords_Init" => {
                replace_upstream_once(
                    &mut init_body,
                    "EasyChatWords_UnlockGreeting(",
                    "Arkeon_UnlockedEasyChatWords_UnlockGreeting(",
                    "EasyChatWords_UnlockGreeting original de UnlockedEasyChatWords_Init",
                )?;
                replace_upstream_once(
                    &mut init_body,
                    "SaveData_SetChecksum(SAVE_TABLE_ENTRY_UNLOCKED_EASY_CHAT_WORDS);",
                    "Arkeon_SaveInit_SetChecksum(unlockedWords, sizeof(*unlockedWords));",
                    "checksum da página UnlockedEasyChatWords original",
                )?;

                let greeting_bound_comparisons =
                    init_body.matches("i < NELEMS(greetingMapping)").count();
                if greeting_bound_comparisons != 1 {
                    return Err(format!(
                        "UnlockedEasyChatWords_Init deveria ter uma comparação de limite greetingMapping; encontradas {greeting_bound_comparisons}"
                    ));
                }
                init_body = init_body.replace(
                    "i < NELEMS(greetingMapping)",
                    "i < (int)NELEMS(greetingMapping)",
                );
            }
            _ => {}
        }

        if init_function == "PalParkTransfer_Init" {
            replace_upstream_once(
                &mut init_body,
                "Pokemon_Init(&transferData->mons[i]);",
                "Arkeon_PalParkTransfer_PokemonInit(&transferData->mons[i]);",
                "Pokemon_Init original de PalParkTransfer_Init",
            )?;
            replace_upstream_once(
                &mut init_body,
                "GF_ASSERT(Pokemon_GetValue(&transferData->mons[i], MON_DATA_SPECIES_EXISTS, NULL) == FALSE);",
                "(void)0; /* empty species is verified by the isolated full-page probe */",
                "assert de Pokemon_GetValue isolado do PalParkTransfer_Init",
            )?;
        }
        if init_function == "Mailbox_Init" {
            replace_upstream_once(
                &mut init_body,
                "Mail_Reset(&mailbox->mail[i]);",
                "Arkeon_MailboxInit_MailReset(&mailbox->mail[i]);",
                "Mail_Reset original de Mailbox_Init",
            )?;
        }
        if init_function == "Player_Init" {
            replace_upstream_once(
                &mut init_body,
                "Options_Init(&player->options);",
                "Arkeon_PlayerInit_OptionsInit(&player->options);",
                "Options_Init original de Player_Init",
            )?;
            replace_upstream_once(
                &mut init_body,
                "TrainerInfo_Init(&player->info);",
                "Arkeon_PlayerInit_TrainerInfoInit(&player->info);",
                "TrainerInfo_Init original de Player_Init",
            )?;
            replace_upstream_once(
                &mut init_body,
                "Coins_Init(&player->coins);",
                "Arkeon_PlayerInit_CoinsInit(&player->coins);",
                "Coins_Init original de Player_Init",
            )?;
            replace_upstream_once(
                &mut init_body,
                "PlayTime_Init(&player->playTime);",
                "Arkeon_PlayerInit_PlayTimeInit(&player->playTime);",
                "PlayTime_Init original de Player_Init",
            )?;
        }
        generated_unit.push_str(&init_body);
        generated_unit.push_str(&format!(
            "\nint Arkeon_SaveInitEntry_{index:02}(void *page)\n{{\n    if (page == NULL) return 0;\n    {init_function}(page);\n    return 1;\n}}\n"
        ));
        if init_function == "UnlockedEasyChatWords_Init" {
            generated_unit.push_str(
                r#"
int Arkeon_UnlockedEasyChatWords_Init_Probe(
    const UnlockedEasyChatWords *unlockedWords
)
{
    if (unlockedWords == NULL) return 0;
    return unlockedWords->unlockedGreetingBits == (1u << Greetings_Text_Hello)
        && unlockedWords->unlockedToughWordBits == 0;
}
"#,
            );
        }
        if init_function == "BattleFrontier_Init" {
            generated_unit.push_str(
                r#"
int Arkeon_BattleFrontier_Init_Probe(const BattleFrontierSave *frontier)
{
    BattleFrontierSave expected;
    const EasyChatSentence *sentences;
    static const u16 expectedTypes[4] = {
        EASY_CHAT_SENTENCE_TYPE_PRE_BATTLE,
        EASY_CHAT_SENTENCE_TYPE_WIN,
        EASY_CHAT_SENTENCE_TYPE_LOSS,
        EASY_CHAT_SENTENCE_TYPE_WIN
    };
    static const u16 expectedIDs[4] = {
        PreBattleSentences_Text_PleaseBlank,
        WinSentences_Text_IWinBlank,
        LossSentences_Text_YouWinBlank,
        WinSentences_Text_BlankYay
    };
    const u16 expectedWords[4] = {
        Arkeon_BattleFrontier_EasyChatWordFromBankAndEntry(
            TEXT_BANK_TRAINER_WORDS, TrainerWords_Text_ComeOn
        ),
        Arkeon_BattleFrontier_EasyChatWordFromBankAndEntry(
            TEXT_BANK_TRAINER_WORDS, TrainerWords_Text_Easy
        ),
        Arkeon_BattleFrontier_EasyChatWordFromBankAndEntry(
            TEXT_BANK_FEELINGS, Feelings_Text_Regret
        ),
        Arkeon_BattleFrontier_EasyChatWordFromBankAndEntry(
            TEXT_BANK_TRAINER_WORDS, TrainerWords_Text_No1
        )
    };
    int i;

    if (frontier == NULL) return 0;
    if (frontier->unk_950.wifiBattleTowerRecord.rank != 1) return 0;

    sentences = frontier->unk_950.easyChatMessages.sentences;
    for (i = 0; i < 4; i++) {
        if (sentences[i].type != expectedTypes[i]
            || sentences[i].id != expectedIDs[i]
            || sentences[i].words[0] != expectedWords[i]
            || sentences[i].words[1] != WORD_NONE) return 0;
    }

    MI_CpuClear8(&expected, sizeof(expected));
    Arkeon_BattleFrontier_WifiBattleTowerRecordInit(
        &expected.unk_950.wifiBattleTowerRecord
    );
    Arkeon_BattleFrontier_FrontierEasyChatMessagesInit(
        &expected.unk_950.easyChatMessages
    );
    Arkeon_BattleFrontier_WifiBattleTowerDownloadDataInit(
        &expected.unk_950.wifiBattleTowerDownloadData
    );
    Arkeon_BattleFrontier_BattleFactoryStreakFlagsInit(
        &expected.factory.streakFlags
    );
    Arkeon_BattleFrontier_BattleHallStreakFlagsInit(
        &expected.hall.streakFlags
    );
    Arkeon_BattleFrontier_BattleCastlePersistentSaveInit(
        &expected.castle.persistentSave
    );
    Arkeon_BattleFrontier_BattleArcadeStreakFlagsInit(
        &expected.arcade.streakFlags
    );

    return memcmp(frontier, &expected, sizeof(expected)) == 0;
}
"#,
            );
        }

        if init_function == "MiscSaveBlock_Init" {
            generated_unit.push_str(
                r#"
int Arkeon_MiscSaveBlock_Init_Probe(const MiscSaveBlock *miscSave)
{
    int i;
    if (miscSave == NULL) return 1;

    for (i = 0; i < MAX_BERRY_PATCHES; i++) {
        if (miscSave->berryPatches[i].growthStage != BERRY_GROWTH_STAGE_NONE
            || miscSave->berryPatches[i].berryID != 0) return 2;
    }

    if (miscSave->persistedMapFeatures.id != 0) return 3;
    for (i = 0; i < PERSISTED_MAP_FEATURES_BUFFER_SIZE; i++) {
        if (miscSave->persistedMapFeatures.buffer[i] != 0) return 4;
    }

    /*
     * Preserve the exact upstream MI_CpuFill16 byte-count contract:
     * savedata_misc.c passes TRAINER_NAME_LEN + 1 / TABLET_NAME_LEN + 1
     * bytes, not a count of u16 elements. The preceding fast clear leaves
     * the remainder as CHAR_NONE (zero); do not silently "correct" upstream.
     */
    for (i = 0; i < (TRAINER_NAME_LEN + 1) * (int)sizeof(u16); i++) {
        u8 expected = i < TRAINER_NAME_LEN + 1
            ? ((i & 1) ? (u8)(CHAR_EOS >> 8) : (u8)CHAR_EOS)
            : 0;
        if (((const u8 *)miscSave->rivalName)[i] != expected) return 5;
    }
    for (i = 0; i < (TABLET_NAME_LEN + 1) * (int)sizeof(u16); i++) {
        u8 expected = i < TABLET_NAME_LEN + 1
            ? ((i & 1) ? (u8)(CHAR_EOS >> 8) : (u8)CHAR_EOS)
            : 0;
        if (((const u8 *)miscSave->tabletName)[i] != expected) return 6;
    }

    if (miscSave->introMsg.type != EASY_CHAT_SENTENCE_TYPE_UNION_ROOM) return 7;
    if (miscSave->introMsg.id != UnionRoomSentences_Text_BlankHello) return 8;
    if (miscSave->introMsg.words[0] != Arkeon_MiscSaveBlock_EasyChatWordFromBankAndEntry(
        TEXT_BANK_GREETINGS, Greetings_Text_Regards
    )) return 9;
    if (miscSave->introMsg.words[1] != WORD_NONE) return 10;

    for (i = 0; i < EXTRA_SAVE_TABLE_ENTRY_MAX - 1; i++) {
        if (miscSave->extraKey.keys[i] != EXTRA_SAVE_TABLE_ENTRY_NONE
            || miscSave->extraKey.oldKeys[i] != EXTRA_SAVE_TABLE_ENTRY_NONE
            || miscSave->extraKey.keyFlags[i] != 0) return 11;
    }
    for (i = 0; i < (int)sizeof(miscSave->extraKey.padding); i++) {
        if (miscSave->extraKey.padding[i] != 0) return 12;
    }

    return 0;
}
"#,
            );
        }

        if init_function == "PalParkTransfer_Init" {
            generated_unit.push_str(
                r#"
int Arkeon_PalParkTransfer_Init_Probe(const MigratedPokemon *transferData)
{
    MigratedPokemon expected;
    int i;
    if (transferData == NULL) return 0;
    memset(&expected, 0, sizeof(expected));
    for (i = 0; i < CATCHING_SHOW_MONS; i++) {
        Arkeon_PalParkTransfer_PokemonInit(&expected.mons[i]);
    }
    return memcmp(transferData, &expected, sizeof(expected)) == 0;
}
"#,
            );
        }

        if init_function == "Underground_Init" {
            generated_unit.push_str(
                r#"
u32 Arkeon_Underground_Init_SetVBlankCounter(u32 value)
{
    u32 previous = gSystem.vblankCounter;
    gSystem.vblankCounter = value;
    return previous;
}

int Arkeon_Underground_Init_Probe(const Underground *underground, u32 expectedSeed)
{
    Underground expected;
    if (underground == NULL) return 0;
    memset(&expected, 0, sizeof(expected));
    expected.randomSeed = expectedSeed;
    expected.shouldSpawnNewBuriedObjects = TRUE;
    return memcmp(underground, &expected, sizeof(expected)) == 0;
}
"#,
            );
        }

        if init_function == "SpecialEncounter_Init" {
            generated_unit.push_str(
                r#"
int Arkeon_SpecialEncounter_Init_Probe(
    const SpecialEncounter *encounter, u32 expectedMarsh, u32 expectedSwarm
)
{
    int i;
    if (encounter == NULL) return 0;
    if ((u32)encounter->marshDaily != expectedMarsh
        || (u32)encounter->swarmDaily != expectedSwarm
        || encounter->trophyGarden.unused != 0
        || encounter->trophyGarden.slot1 != TROPHY_GARDEN_SLOT_NONE
        || encounter->trophyGarden.slot2 != TROPHY_GARDEN_SLOT_NONE
        || encounter->treeStates.lastSlatheredTree != NUM_HONEY_TREES
        || encounter->recentRoutes.currentMapId != 0
        || encounter->recentRoutes.previousMapId != 0
        || encounter->swarmEnabled != 0
        || encounter->repelSteps != 0
        || encounter->radarCharge != 0
        || encounter->fluteFactor != FLUTE_FACTOR_NONE) return 0;
    for (i = 0; i < NUM_HONEY_TREES; i++) {
        const HoneyTree *tree = &encounter->treeStates.honeyTrees[i];
        if (tree->minutesRemaining != 0 || tree->encounterSlot != 0
            || tree->encounterTableIndex != 0 || tree->encounterGroup != 0
            || tree->numShakes != 0) return 0;
    }
    for (i = 0; i < NUM_RADAR_RECORDS; i++) {
        if (encounter->chainRecords.records[i].species != 0
            || encounter->chainRecords.records[i].chainCount != 0) return 0;
    }
    for (i = 0; i < ROAMING_SLOT_MAX; i++) {
        const Roamer *roamer = &encounter->roamers[i];
        if (roamer->currentMapId != 0 || roamer->ivs != 0
            || roamer->personality != 0 || roamer->species != 0
            || roamer->currentHP != 0 || roamer->level != 0
            || roamer->status != 0 || roamer->active != 0
            || encounter->roamerRouteIndexes[i] != 0) return 0;
    }
    return 1;
}
"#,
            );
        }

        if init_function == "Player_Init" {
            generated_unit.push_str(
                r#"
int Arkeon_PlayerInit_Probe(const PlayerSave *player)
{
    return player != NULL
        && player->options.textSpeed == OPTIONS_TEXT_SPEED_NORMAL
        && player->options.soundMode == OPTIONS_SOUND_MODE_STEREO
        && player->options.battleStyle == OPTIONS_BATTLE_STYLE_SHIFT
        && player->options.battleScene == OPTIONS_BATTLE_SCENE_ON
        && player->options.buttonMode == OPTIONS_BUTTON_MODE_NORMAL
        && player->options.frame == OPTIONS_FRAME_1
        && player->info.language == GAME_LANGUAGE
        && player->info.gameCode == GAME_VERSION
        && player->coins == 0
        && player->playTime.hours == 0
        && player->playTime.minutes == 0
        && player->playTime.seconds == 0
        && player->padding_2A[0] == 0
        && player->padding_2A[1] == 0;
}
"#,
            );
        }
        if init_function == "SystemData_Clear" {
            generated_unit.push_str(
                r#"
int Arkeon_SystemDataClear_Probe(const SystemData *systemData)
{
    const GameTime *gameTime;
    if (systemData == NULL) return 0;
    gameTime = &systemData->gameTime;
    return systemData->rtcOffset == 0
        && systemData->macAddress[0] == 0
        && systemData->macAddress[1] == 0
        && systemData->macAddress[2] == 0
        && systemData->macAddress[3] == 0
        && systemData->macAddress[4] == 0
        && systemData->macAddress[5] == 0
        && systemData->ownerBirthMonth == 0
        && systemData->ownerBirthDayOfMonth == 0
        && gameTime->canary == TRUE
        && gameTime->date.year == 26
        && gameTime->date.month == 12
        && gameTime->date.day == 7
        && gameTime->date.week == 1
        && gameTime->time.hour == 12
        && gameTime->time.minute == 34
        && gameTime->time.second == 56
        && gameTime->day == 9837
        && gameTime->startTimestamp == (s64)9837 * 86400 + 12 * 3600 + 34 * 60 + 56
        && gameTime->firstCompletionTimestamp == 0
        && gameTime->penaltyInMinutes == 0
        && systemData->isMysteryGiftUnlocked == 0
        && systemData->dwcProfileId == 0
        && systemData->unused_50[0] == 0
        && systemData->unused_50[1] == 0
        && systemData->unused_50[2] == 0;
}
"#,
            );
        }

        if init_function == "Mailbox_Init" {
            generated_unit.push_str(
                r#"
int Arkeon_MailboxInit_Probe(const Mailbox *mailbox)
{
    if (mailbox == NULL) {
        return 0;
    }

    for (int mailIndex = 0; mailIndex < MAILBOX_SIZE; mailIndex++) {
        const Mail *mail = &mailbox->mail[mailIndex];
        if (mail->trainerID != 0
            || mail->trainerGender != GENDER_MALE
            || mail->language != LANGUAGE_ENGLISH
            || mail->gameVersion != VERSION_PLATINUM
            || mail->mailType != (u8)MAIL_TYPE_NONE
            || mail->platExclusiveFormIcons != 0) {
            return 0;
        }

        for (int nameIndex = 0; nameIndex < TRAINER_NAME_LEN + 1; nameIndex++) {
            if (mail->trainerName[nameIndex] != CHAR_EOS) {
                return 0;
            }
        }
        for (int iconIndex = 0; iconIndex < MAIL_MAX_ICONS; iconIndex++) {
            if (mail->iconData[iconIndex].asValue != MAIL_MON_ICON_NONE) {
                return 0;
            }
        }
        for (int sentenceIndex = 0; sentenceIndex < MAIL_MAX_SENTENCES; sentenceIndex++) {
            const EasyChatSentence *sentence = &mail->sentences[sentenceIndex];
            if (sentence->type != EASY_CHAT_SENTENCE_TYPE_NONE || sentence->id != 0) {
                return 0;
            }
            for (int wordIndex = 0; wordIndex < MAX_EASY_CHAT_SENTENCE_WORD_SLOTS; wordIndex++) {
                if (sentence->words[wordIndex] != WORD_NONE) {
                    return 0;
                }
            }
        }
    }

    return 1;
}
"#,
            );
        }

        let unit_path = out_dir.join(format!("save_table_init_{index:02}.c"));
        fs::write(&unit_path, generated_unit)
            .map_err(|error| format!("não foi possível gerar {}: {error}", unit_path.display()))?;
        println!("cargo:rerun-if-changed={}", unit_path.display());
        supported_init_cases.push((*data_id, index));
    }

    let mut init_dispatch = String::from(
        "/* Dispatcher apenas para initFunc upstream auditadas. */\n\\
         #include <stddef.h>\n\\
         #include <stdint.h>\n",
    );
    for (_, index) in &supported_init_cases {
        init_dispatch.push_str(&format!(
            "int Arkeon_SaveInitEntry_{index:02}(void *page);\n"
        ));
    }
    init_dispatch.push_str(
        "\nint Arkeon_SaveTable_InitializeSupported(uint32_t data_id, void *page)\n{\n    if (page == NULL) return -1;\n    switch (data_id) {\n",
    );
    for (data_id, index) in &supported_init_cases {
        init_dispatch.push_str(&format!(
            "    case {data_id}: return Arkeon_SaveInitEntry_{index:02}(page);\n"
        ));
    }
    init_dispatch.push_str("    default: return 0;\n    }\n}\n");
    fs::write(out_dir.join("save_table_init_dispatch.c"), init_dispatch)
        .map_err(|error| format!("não foi possível gerar dispatcher: {error}"))?;

    let mut generated_c = String::from(
        "/* Agregador de tamanhos das sizeFunc originais de pret/pokeplatinum. */\n#include <stddef.h>\n",
    );
    for (index, (function_name, _)) in SAVE_TABLE_SIZE_SOURCES.iter().enumerate() {
        generated_c.push_str(&format!(
            "size_t Arkeon_SaveTable_RawSize_{index:02}(void);\n"
        ));
        let _ = function_name;
    }
    generated_c.push_str("\nvoid Arkeon_SaveTable_RawSizes(size_t *values)\n{\n");
    generated_c.push_str("    if (values == NULL) return;\n");
    for (index, _) in SAVE_TABLE_SIZE_SOURCES.iter().enumerate() {
        generated_c.push_str(&format!(
            "    values[{index}] = Arkeon_SaveTable_RawSize_{index:02}();\n"
        ));
    }
    generated_c.push_str("}\n");

    for (index, (function_name, source_name)) in SAVE_TABLE_SIZE_SOURCES.iter().enumerate() {
        let path = source_dir.join(source_name);
        let source = fs::read_to_string(&path)
            .map_err(|error| format!("não foi possível ler {}: {error}", path.display()))?;
        if source.len() > 512 * 1024 {
            return Err(format!(
                "fonte {} excede o limite de auditoria",
                path.display()
            ));
        }
        println!("cargo:rerun-if-changed={}", path.display());

        let primary_header = source
            .lines()
            .find_map(|line| {
                let line = line.trim();
                line.strip_prefix("#include \"")
                    .and_then(|include| include.strip_suffix('"'))
            })
            .ok_or_else(|| {
                format!(
                    "fonte {} não declara um header principal para {function_name}",
                    path.display()
                )
            })?;

        let mut generated_unit = String::from(
            "/* sizeFunc original isolada; não incluir fontes de gameplay. */\n\
             #include <nitro.h>\n\
             #include <stddef.h>\n",
        );
        if *function_name == "SpecialEncounter_SaveSize" {
            // Select the isolated field-system shim first and define the exact
            // upstream guard, preventing transient field/overlay declarations
            // from entering this save-layout-only translation unit.
            generated_unit.push_str("#include \"field/field_system.h\"\n");
        }
        generated_unit.push_str(&format!("#include \"{primary_header}\"\n"));

        // WiFiList is forward-declared by wifi_list.h. Its concrete persisted
        // definition and NITRO-DWC storage types are required for sizeof.
        if *function_name == "WiFiList_SaveSize" {
            generated_unit.push_str("#include \"struct_defs/wi_fi_list.h\"\n");
        }

        generated_unit.push('\n');
        generated_unit.push_str(&extract_c_function_named(&source, function_name)?);
        generated_unit.push_str(&format!(
            "\nsize_t Arkeon_SaveTable_RawSize_{index:02}(void)\n{{\n    return (size_t){function_name}();\n}}\n"
        ));

        let unit_path = out_dir.join(format!("save_table_size_{index:02}.c"));
        fs::write(&unit_path, generated_unit)
            .map_err(|error| format!("não foi possível gerar {}: {error}", unit_path.display()))?;
        println!("cargo:rerun-if-changed={}", unit_path.display());
    }

    let savedata_source_path = source_dir.join("savedata.c");
    let savedata_source = fs::read_to_string(&savedata_source_path).map_err(|error| {
        format!(
            "não foi possível ler {}: {error}",
            savedata_source_path.display()
        )
    })?;
    if savedata_source.len() > 512 * 1024 {
        return Err("savedata.c excede o limite do harness C de layout".to_owned());
    }
    println!("cargo:rerun-if-changed={}", savedata_source_path.display());

    let entry_type_start = save_table_types_header
        .find("typedef int (*SaveEntrySizeFunc)(void);")
        .ok_or_else(|| "typedef SaveEntrySizeFunc ausente no header upstream".to_owned())?;
    let entry_type_end_marker = "} SaveTableEntry;";
    let entry_type_end = save_table_types_header[entry_type_start..]
        .find(entry_type_end_marker)
        .map(|offset| entry_type_start + offset + entry_type_end_marker.len())
        .ok_or_else(|| "tipo SaveTableEntry incompleto no header upstream".to_owned())?;
    let save_table_entry_type = &save_table_types_header[entry_type_start..entry_type_end];

    if supported_init_cases.len() != expected_count {
        return Err(format!(
            "SaveTable_Clear exige todos os initFunc originais: {}/{} disponíveis",
            supported_init_cases.len(),
            expected_count
        ));
    }

    let mut save_data_clear_c = String::from(
        "/* Harness de integração para SaveData_Clear/SaveTable_Clear originais. */\n\\
         #include <nitro.h>\n\\
         #include <stddef.h>\n\\
         #include <stdint.h>\n\\
         #include <string.h>\n\\
         #include \"savedata.h\"\n\\
         ",
    );
    save_data_clear_c.push_str(save_table_entry_type);
    save_data_clear_c.push_str("\n\n");

    for (index, _) in metadata.iter().enumerate() {
        save_data_clear_c.push_str(&format!(
            "extern int Arkeon_SaveInitEntry_{index:02}(void *page);\n"
        ));
    }
    save_data_clear_c.push_str("\nstatic int sArkeonSaveDataClearFailed;\n");
    for (index, _) in metadata.iter().enumerate() {
        save_data_clear_c.push_str(&format!(
            "static void Arkeon_SaveDataClear_Init_{index:02}(void *page)\n{{\n    if (Arkeon_SaveInitEntry_{index:02}(page) != 1) sArkeonSaveDataClearFailed = 1;\n}}\n"
        ));
    }

    save_data_clear_c.push_str(
        "\nstatic const SaveTableEntry sArkeonSaveDataClearTable[SAVE_TABLE_ENTRY_MAX] = {\n",
    );
    for (data_id, block_id, _, _) in &metadata {
        let index = *data_id as usize;
        save_data_clear_c.push_str(&format!(
            "    {{ {data_id}, {block_id}, NULL, Arkeon_SaveDataClear_Init_{index:02} }},\n"
        ));
    }
    save_data_clear_c.push_str("};\n\n");

    let mut original_save_table_clear =
        extract_c_function_named(&savedata_source, "SaveTable_Clear")?;
    replace_upstream_once(
        &mut original_save_table_clear,
        "static void SaveTable_Clear(",
        "static void Arkeon_SaveDataClear_SaveTableClear(",
        "símbolo local SaveTable_Clear original",
    )?;
    replace_upstream_once(
        &mut original_save_table_clear,
        "gSaveTableSize",
        "SAVE_TABLE_ENTRY_MAX",
        "tamanho da gSaveTable local do harness",
    )?;
    replace_upstream_once(
        &mut original_save_table_clear,
        "gSaveTable",
        "sArkeonSaveDataClearTable",
        "tabela de inicializadores original do harness",
    )?;
    save_data_clear_c.push_str(&original_save_table_clear);
    save_data_clear_c.push_str("\n\n");

    let mut original_save_data_clear =
        extract_c_function_named(&savedata_source, "SaveData_Clear")?;
    replace_upstream_once(
        &mut original_save_data_clear,
        "void SaveData_Clear(",
        "static void Arkeon_SaveDataClear_RunOriginal(",
        "símbolo local SaveData_Clear original",
    )?;
    replace_upstream_once(
        &mut original_save_data_clear,
        "SaveTable_Clear(",
        "Arkeon_SaveDataClear_SaveTableClear(",
        "chamada original SaveTable_Clear de SaveData_Clear",
    )?;
    save_data_clear_c.push_str(&original_save_data_clear);
    save_data_clear_c.push('\n');
    save_data_clear_c.push('\n');

    save_data_clear_c.push_str(
        r#"
size_t Arkeon_SaveData_ClearProbe_SizeOf(void)
{
    return sizeof(SaveData);
}

size_t Arkeon_SaveData_ClearProbe_BodyCapacity(void)
{
    return sizeof(((SaveData *)0)->body.data);
}

int Arkeon_SaveData_ClearProbe_Run(
    void *storage,
    size_t capacity,
    const uint32_t *page_values,
    const uint32_t *block_values)
{
    SaveData *saveData = (SaveData *)storage;
    size_t page_cursor = 0;
    size_t block_cursor = 0;
    int i;

    if (saveData == NULL || capacity < sizeof(*saveData)
        || page_values == NULL || block_values == NULL) {
        return 0;
    }

    memset(saveData, 0, sizeof(*saveData));
    for (i = 0; i < SAVE_TABLE_ENTRY_MAX; i++) {
        saveData->pageInfo[i].pageID = (int32_t)page_values[page_cursor++];
        saveData->pageInfo[i].size = page_values[page_cursor++];
        saveData->pageInfo[i].location = page_values[page_cursor++];
        saveData->pageInfo[i].checksum = (u16)page_values[page_cursor++];
        saveData->pageInfo[i].blockID = (u16)page_values[page_cursor++];
    }
    for (i = 0; i < SAVE_BLOCK_ID_MAX; i++) {
        saveData->blockInfo[i].saveBlockID = (u8)block_values[block_cursor++];
        saveData->blockInfo[i].sectorStartPos = (u8)block_values[block_cursor++];
        saveData->blockInfo[i].sectorsInUse = (u8)block_values[block_cursor++];
        saveData->blockInfo[i].offset = block_values[block_cursor++];
        saveData->blockInfo[i].size = block_values[block_cursor++];
    }

    sArkeonSaveDataClearFailed = 0;
    Arkeon_SaveDataClear_RunOriginal(saveData);

    return sArkeonSaveDataClearFailed == 0
        && saveData->isNewGameData == TRUE
        && saveData->fullSaveRequired == TRUE;
}

int Arkeon_SaveData_ClearProbe_RunOriginal(void *storage)
{
    SaveData *saveData = (SaveData *)storage;
    if (saveData == NULL) {
        return 0;
    }

    sArkeonSaveDataClearFailed = 0;
    Arkeon_SaveDataClear_RunOriginal(saveData);
    return sArkeonSaveDataClearFailed == 0
        && saveData->isNewGameData == TRUE
        && saveData->fullSaveRequired == TRUE;
}

void *Arkeon_SaveData_ClearProbe_GetPage(void *storage, uint32_t data_id)
{
    SaveData *saveData = (SaveData *)storage;
    SavePageInfo *pageInfo;
    size_t capacity;
    if (saveData == NULL || data_id >= SAVE_TABLE_ENTRY_MAX) {
        return NULL;
    }
    pageInfo = &saveData->pageInfo[data_id];
    capacity = sizeof(saveData->body.data);
    if (pageInfo->location > capacity || pageInfo->size > capacity - pageInfo->location) {
        return NULL;
    }
    return &saveData->body.data[pageInfo->location];
}

uint32_t Arkeon_SaveData_ClearProbe_GetPageSize(
    const void *storage,
    uint32_t data_id)
{
    const SaveData *saveData = (const SaveData *)storage;
    const SavePageInfo *pageInfo;
    size_t capacity;
    if (saveData == NULL || data_id >= SAVE_TABLE_ENTRY_MAX) {
        return 0;
    }
    pageInfo = &saveData->pageInfo[data_id];
    capacity = sizeof(saveData->body.data);
    if (pageInfo->location > capacity || pageInfo->size > capacity - pageInfo->location) {
        return 0;
    }
    return pageInfo->size;
}

int Arkeon_SaveData_ClearProbe_IsNewGameData(const void *storage)
{
    const SaveData *saveData = (const SaveData *)storage;
    return saveData != NULL && saveData->isNewGameData == TRUE ? 1 : 0;
}

int Arkeon_SaveData_ClearProbe_IsFullSaveRequired(const void *storage)
{
    const SaveData *saveData = (const SaveData *)storage;
    return saveData != NULL && saveData->fullSaveRequired == TRUE ? 1 : 0;
}
"#,
    );

    fs::write(out_dir.join("savedata_clear_probe.c"), save_data_clear_c)
        .map_err(|error| format!("não foi possível gerar harness SaveData_Clear: {error}"))?;

    let mut save_data_empty_probe_c = String::from(
        "/* Host orchestration for Platinum's original empty-save branch. */\n\\
         #include <nitro.h>\n\\
         #include <stddef.h>\n\\
         #include <stdint.h>\n\\
         #include <string.h>\n\\
         #include \"savedata.h\"\n\\
         #include \"savedata/save_table.h\"\n\\
         #include \"savedata_misc.h\"\n\\
         #include \"heap.h\"\n\\
         #include \"math_util.h\"\n",
    );
    save_data_empty_probe_c
        .push_str("extern BOOL Arkeon_SaveData_CardLoad(u32 address, void *data, u32 size);\n\n");
    for signature in [
        "static void SaveData_CheckInfoInit(",
        "static u16 SaveData_CalculateFooterChecksum(",
        "static SaveBlockFooter *SaveBlockFooter_Ptr(",
        "static BOOL SaveBlockFooter_Validate(",
        "static void SaveBlockFooter_CheckInfo(",
        "static int SaveCheckInfo_CompareCounters(",
        "static int SaveCheckInfo_CompareSectors(",
        "static void SaveData_SetBlockCheckInfo(",
        "BOOL SaveData_MiscSaveBlock_InitFlag(",
        "static BOOL SaveCheckFooter_Validate(",
        "static void SaveDataExtra_SaveKey(",
        "static void SaveDataExtra_SetSaveKey(",
        "void *SaveDataExtra_Mirror(",
        "static void SaveDataExtra_LoadCheck(",
        "static u32 SaveData_SaveOffset(",
        "static BOOL SaveBlock_Load(",
        "static BOOL SaveDataState_Load(",
        "static int SaveData_LoadCheck(",
    ] {
        let function_name = signature
            .split('(')
            .next()
            .and_then(|prefix| prefix.split_whitespace().last())
            .map(|name| name.trim_start_matches('*'))
            .ok_or_else(|| format!("assinatura SaveData incompleta: {signature}"))?;
        let mut function = extract_c_function_named(&savedata_source, function_name)?;
        match function_name {
            "SaveData_CalculateFooterChecksum" => replace_upstream_once(
                &mut function,
                "{\n    return CalcCRC16Checksum(startAddress, size - sizeof(SaveBlockFooter));",
                "{\n    (void)saveData;\n    return CalcCRC16Checksum(startAddress, size - sizeof(SaveBlockFooter));",
                "parâmetro de contexto não utilizado no checksum original",
            )?,
            "SaveBlockFooter_Ptr" => {
                replace_upstream_once(
                    &mut function,
                    "SaveBlockFooter_Ptr(SaveData *saveData, u32 bodyAddress, int blockID)",
                    "SaveBlockFooter_Ptr(SaveData *saveData, void *bodyAddress, int blockID)",
                    "buffer host ao localizar footer SaveData",
                )?;
                replace_upstream_once(
                    &mut function,
                    "u32 footerAddress;",
                    "u8 *footerAddress;",
                    "ponteiro byte a byte do footer SaveData",
                )?;
                replace_upstream_once(
                    &mut function,
                    "footerAddress = bodyAddress + blockInfo->offset;",
                    "footerAddress = (u8 *)bodyAddress + blockInfo->offset;",
                    "aritmética byte a byte para o footer SaveData",
                )?;
            }
            "SaveBlockFooter_Validate" => {
                replace_upstream_once(
                    &mut function,
                    "SaveBlockFooter_Validate(SaveData *saveData, u32 bodyAddress, int blockID)",
                    "SaveBlockFooter_Validate(SaveData *saveData, void *bodyAddress, int blockID)",
                    "buffer host ao validar footer SaveData",
                )?;
                replace_upstream_once(
                    &mut function,
                    "u32 startAddress = bodyAddress + blockInfo->offset;",
                    "u8 *startAddress = (u8 *)bodyAddress + blockInfo->offset;",
                    "ponteiro byte a byte para checksum do footer",
                )?;
            }
            "SaveBlockFooter_CheckInfo" => replace_upstream_once(
                &mut function,
                "SaveBlockFooter_CheckInfo(SaveCheckInfo *checkInfo, SaveData *saveData, u32 bodyAddress, int blockID)",
                "SaveBlockFooter_CheckInfo(SaveCheckInfo *checkInfo, SaveData *saveData, void *bodyAddress, int blockID)",
                "buffer host ao inspecionar footer",
            )?,
            "SaveCheckFooter_Validate" => {
                replace_upstream_once(
                    &mut function,
                    "static BOOL SaveCheckFooter_Validate(",
                    "static BOOL Arkeon_SaveCheckFooter_Validate_Original(",
                    "validação de footer para extras usa rotina original isolada",
                )?;
                replace_upstream_once(
                    &mut function,
                    "SaveCheckFooter *footer = (SaveCheckFooter *)(saveBody + size);",
                    "SaveCheckFooter *footer = (SaveCheckFooter *)((u8 *)saveBody + size);",
                    "ponteiro byte a byte para footer de save extra",
                )?;
                replace_upstream_once(
                    &mut function,
                    "{\n    SaveCheckFooter *footer =",
                    "{\n    (void)saveData;\n    SaveCheckFooter *footer =",
                    "parâmetro SaveData não usado na validação do footer extra",
                )?;
            }
            "SaveDataExtra_SaveKey" => replace_upstream_once(
                &mut function,
                "static void SaveDataExtra_SaveKey(",
                "static void Arkeon_SaveDataExtra_SaveKey_Original(",
                "leitura original de chaves para save extra",
            )?,
            "SaveDataExtra_SetSaveKey" => replace_upstream_once(
                &mut function,
                "static void SaveDataExtra_SetSaveKey(",
                "static void Arkeon_SaveDataExtra_SetSaveKey_Original(",
                "atualização original de chaves para save extra",
            )?,
            "SaveDataExtra_Mirror" => {
                let copy_count = function.matches("MI_CpuCopy8(").count();
                if copy_count != 2 {
                    return Err(format!(
                        "SaveDataExtra_Mirror deveria copiar duas chaves com MI_CpuCopy8; encontrado {copy_count}"
                    ));
                }
                replace_upstream_once(
                    &mut function,
                    "MI_CpuCopy8(ret, &primaryKey, sizeof(u32));",
                    "memcpy(&primaryKey, ret, sizeof(u32));",
                    "cópia da chave primária preserva a ordem origem/destino",
                )?;
                replace_upstream_once(
                    &mut function,
                    "MI_CpuCopy8(ret, &backupKey, sizeof(u32));",
                    "memcpy(&backupKey, ret, sizeof(u32));",
                    "cópia da chave backup preserva a ordem origem/destino",
                )?;
                for (old, new) in [
                    (
                        "SaveCheckFooter_Validate(",
                        "Arkeon_SaveCheckFooter_Validate_Original(",
                    ),
                    (
                        "SaveDataExtra_SaveKey(",
                        "Arkeon_SaveDataExtra_SaveKey_Original(",
                    ),
                    (
                        "SaveDataExtra_SetSaveKey(",
                        "Arkeon_SaveDataExtra_SetSaveKey_Original(",
                    ),
                    ("SaveData_CardLoad(", "Arkeon_SaveData_CardLoad("),
                ] {
                    if !function.contains(old) {
                        return Err(format!(
                            "dependência esperada ausente em SaveDataExtra_Mirror: {old}"
                        ));
                    }
                    function = function.replace(old, new);
                }
                replace_upstream_once(
                    &mut function,
                    "void *SaveDataExtra_Mirror(",
                    "static void *Arkeon_SaveDataExtra_Mirror_Original(",
                    "espelhamento original de save extra ligado à CARD host",
                )?;
            }
            "SaveDataExtra_LoadCheck" => {
                let mirror_call_count = function.matches("SaveDataExtra_Mirror(").count();
                if mirror_call_count != 2 {
                    return Err(format!(
                        "SaveDataExtra_LoadCheck deveria chamar SaveDataExtra_Mirror duas vezes; encontrado {mirror_call_count}"
                    ));
                }
                function = function.replace(
                    "SaveDataExtra_Mirror(",
                    "Arkeon_SaveDataExtra_Mirror_Original(",
                );
                replace_upstream_once(
                    &mut function,
                    "static void SaveDataExtra_LoadCheck(",
                    "static void Arkeon_SaveDataExtra_LoadCheck_Original(",
                    "SaveDataExtra_LoadCheck original isolado para o host",
                )?;
            }
            "SaveData_SaveOffset" => replace_upstream_once(
                &mut function,
                "static u32 SaveData_SaveOffset(",
                "static u32 Arkeon_SaveData_SaveOffset_Original(",
                "SaveData_SaveOffset original isolada para leitura de blocos",
            )?,
            "SaveBlock_Load" => {
                replace_upstream_once(
                    &mut function,
                    "SaveData_SaveOffset(",
                    "Arkeon_SaveData_SaveOffset_Original(",
                    "SaveBlock_Load usa o offset original de CARD",
                )?;
                if !function.contains("SaveData_CardLoad(") {
                    return Err("SaveBlock_Load não chama SaveData_CardLoad".to_owned());
                }
                function = function.replace("SaveData_CardLoad(", "Arkeon_SaveData_CardLoad(");
                replace_upstream_once(
                    &mut function,
                    "static BOOL SaveBlock_Load(",
                    "static BOOL Arkeon_SaveBlock_Load_Original(",
                    "SaveBlock_Load original ligada à CARD host",
                )?;
            }
            "SaveDataState_Load" => {
                replace_upstream_once(
                    &mut function,
                    "SaveBlock_Load(",
                    "Arkeon_SaveBlock_Load_Original(",
                    "SaveDataState_Load usa o carregador original de blocos",
                )?;
                replace_upstream_once(
                    &mut function,
                    "SaveBlockFooter_Validate(saveData, (u32)saveData->body.data, i)",
                    "SaveBlockFooter_Validate(saveData, saveData->body.data, i)",
                    "SaveDataState_Load valida footer sobre ponteiro host sem truncar endereço",
                )?;
                replace_upstream_once(
                    &mut function,
                    "SaveData_SaveTable(saveData, i)",
                    "&saveData->body.data[saveData->pageInfo[i].location]",
                    "SaveDataState_Load calcula CRC sobre o offset de página medido",
                )?;
                replace_upstream_once(
                    &mut function,
                    "static BOOL SaveDataState_Load(",
                    "static BOOL Arkeon_SaveDataState_Load_Original(",
                    "SaveDataState_Load original disponível ao probe de leitura",
                )?;
            }
            "SaveData_LoadCheck" => {
                let card_load_count = function.matches("SaveData_CardLoad(").count();
                if card_load_count != 2 {
                    return Err(format!(
                        "SaveData_LoadCheck deveria chamar SaveData_CardLoad duas vezes; encontrado {card_load_count}"
                    ));
                }
                function = function.replace("SaveData_CardLoad(", "Arkeon_SaveData_CardLoad(");
                for (old, new) in [
                    ("(u32)primaryBuffer", "primaryBuffer"),
                    ("(u32)backupBuffer", "backupBuffer"),
                ] {
                    if !function.contains(old) {
                        return Err(format!(
                            "cast esperado ausente em SaveData_LoadCheck: {old}"
                        ));
                    }
                    function = function.replace(old, new);
                }
                replace_upstream_once(
                    &mut function,
                    "static int SaveData_LoadCheck(",
                    "static int Arkeon_SaveData_LoadCheck_Original(",
                    "SaveData_LoadCheck original isolada para novo jogo",
                )?;
            }
            _ => {}
        }
        save_data_empty_probe_c.push_str(&function);
        save_data_empty_probe_c.push_str("\n\n");
    }

    // O host não compila savedata_misc.c inteiro: essa unidade também depende
    // de berry patches, easy chat e persisted map features. Extraímos somente
    // os três acessores usados por SaveDataExtra_LoadCheck/Mirror e fornecemos
    // o adapter SaveData_MiscSaveBlock sobre os metadados reais do SaveData.
    let savedata_misc_source_path = source_dir.join("savedata_misc.c");
    let savedata_misc_source = fs::read_to_string(&savedata_misc_source_path).map_err(|error| {
        format!(
            "não foi possível ler {}: {error}",
            savedata_misc_source_path.display()
        )
    })?;
    if savedata_misc_source.len() > 512 * 1024 {
        return Err("savedata_misc.c excede o limite de extração do SaveData".to_owned());
    }
    println!(
        "cargo:rerun-if-changed={}",
        savedata_misc_source_path.display()
    );
    for function_name in [
        "MiscSaveBlock_InitFlag",
        "MiscSaveBlock_ExtraSaveKey",
        "MiscSaveBlock_SetExtraSaveKey",
    ] {
        save_data_empty_probe_c.push_str(&extract_c_function_named(
            &savedata_misc_source,
            function_name,
        )?);
        save_data_empty_probe_c.push_str("\n\n");
    }

    save_data_empty_probe_c.push_str(
        r#"
MiscSaveBlock *SaveData_MiscSaveBlock(SaveData *saveData)
{
    if (saveData == NULL || saveData->pageInfo[SAVE_TABLE_ENTRY_MISC].location
        > sizeof(saveData->body.data)
        || saveData->pageInfo[SAVE_TABLE_ENTRY_MISC].size
        > sizeof(saveData->body.data) - saveData->pageInfo[SAVE_TABLE_ENTRY_MISC].location) {
        return NULL;
    }
    return (MiscSaveBlock *)&saveData->body.data[
        saveData->pageInfo[SAVE_TABLE_ENTRY_MISC].location
    ];
}

extern size_t Arkeon_ExtraSaveTable_RawSize_00(void);
extern size_t Arkeon_ExtraSaveTable_RawSize_01(void);
extern size_t Arkeon_ExtraSaveTable_RawSize_02(void);

static int Arkeon_ExtraSaveTable_Size_00(void)
{
    return (int)Arkeon_ExtraSaveTable_RawSize_00();
}

static int Arkeon_ExtraSaveTable_Size_01(void)
{
    return (int)Arkeon_ExtraSaveTable_RawSize_01();
}

static int Arkeon_ExtraSaveTable_Size_02(void)
{
    return (int)Arkeon_ExtraSaveTable_RawSize_02();
}

/* Read-only mirror metadata generated from the pinned upstream gExtraSaveTable.
 * initFunc is intentionally NULL: SaveDataExtra_Mirror only consumes dataID,
 * sector and sizeFunc; it never runs an extra-save initializer while loading.
 */
const SaveTableEntry gExtraSaveTable[] = {
    { EXTRA_SAVE_TABLE_ENTRY_HALL_OF_FAME, SAVE_PAGE_MAX,
      (SaveEntrySizeFunc)Arkeon_ExtraSaveTable_Size_00, NULL },
    { EXTRA_SAVE_TABLE_ENTRY_FRONTIER, SAVE_PAGE_MAX + 3,
      (SaveEntrySizeFunc)Arkeon_ExtraSaveTable_Size_01, NULL },
    { EXTRA_SAVE_TABLE_ENTRY_MY_RECORDINGS, SAVE_PAGE_MAX + 4,
      (SaveEntrySizeFunc)Arkeon_ExtraSaveTable_Size_02, NULL },
    { EXTRA_SAVE_TABLE_ENTRY_DL_RECORDINGS_0, SAVE_PAGE_MAX + 6,
      (SaveEntrySizeFunc)Arkeon_ExtraSaveTable_Size_02, NULL },
    { EXTRA_SAVE_TABLE_ENTRY_DL_RECORDINGS_1, SAVE_PAGE_MAX + 8,
      (SaveEntrySizeFunc)Arkeon_ExtraSaveTable_Size_02, NULL },
    { EXTRA_SAVE_TABLE_ENTRY_DL_RECORDINGS_2, SAVE_PAGE_MAX + 10,
      (SaveEntrySizeFunc)Arkeon_ExtraSaveTable_Size_02, NULL },
};
const int gExtraSaveTableSize = (int)(sizeof(gExtraSaveTable) / sizeof(gExtraSaveTable[0]));

"#,
    );

    let mut original_save_data_init = extract_c_function_named(&savedata_source, "SaveData_Init")?;
    original_save_data_init = original_save_data_init.replace("\r\n", "\n");
    replace_upstream_once(
        &mut original_save_data_init,
        "SaveData *SaveData_Init(void)\n{",
        "static SaveData *Arkeon_SaveData_Init_OriginalBody(void)\n{\n    SaveData *previousThreadSaveData;",
        "entrypoint original SaveData_Init isolado para host",
    )?;
    replace_upstream_once(
        &mut original_save_data_init,
        "sSaveDataPtr = saveData;",
        "sArkeonSaveDataInitProbePointer = saveData;\n    previousThreadSaveData = Arkeon_SaveData_BindThread(saveData);",
        "binding thread-local do SaveData durante o inicializador original",
    )?;
    replace_upstream_once(
        &mut original_save_data_init,
        "SavePageInfo_Init(saveData->pageInfo);\n    SaveBlockInfo_Init(saveData->blockInfo, saveData->pageInfo);",
        "Arkeon_SaveTable_InitializeSaveDataMetadata(saveData);",
        "ponte para o layout medido pelas funções originais SavePageInfo_Init/SaveBlockInfo_Init",
    )?;
    replace_upstream_once(
        &mut original_save_data_init,
        "int loadResult = SaveData_LoadCheck(saveData);",
        "int loadResult = Arkeon_SaveData_LoadCheck_Original(saveData);\n    sArkeonSaveDataInitProbeLoadResult = loadResult;",
        "observação do resultado original de SaveData_LoadCheck",
    )?;
    replace_upstream_once(
        &mut original_save_data_init,
        "SaveData_Clear(saveData);",
        "if (!Arkeon_SaveData_ClearProbe_RunOriginal(saveData)) {\n        Arkeon_SaveData_RestoreThread(previousThreadSaveData);\n        sArkeonSaveDataInitProbePointer = NULL;\n        Heap_Free(saveData);\n        return NULL;\n    }",
        "dispatch ao SaveData_Clear/SaveTable_Clear originais com falha recuperável do harness",
    )?;
    replace_upstream_once(
        &mut original_save_data_init,
        "saveData->fullSaveRequired = FALSE;\n    case LOAD_RESULT_CORRUPT:",
        "saveData->fullSaveRequired = FALSE;\n        /* fall through */\n    case LOAD_RESULT_CORRUPT:",
        "anotação explícita do fall-through original entre Ok e Corrupt",
    )?;
    replace_upstream_once(
        &mut original_save_data_init,
        "saveData->loadCheckStatus |= NORMAL_LOAD_ERROR;\n    case LOAD_RESULT_EMPTY:",
        "saveData->loadCheckStatus |= NORMAL_LOAD_ERROR;\n        /* fall through */\n    case LOAD_RESULT_EMPTY:",
        "anotação explícita do fall-through original entre Error e Empty",
    )?;
    replace_upstream_once(
        &mut original_save_data_init,
        "    return saveData;",
        "    Arkeon_SaveData_RestoreThread(previousThreadSaveData);\n    return saveData;",
        "restauração do binding de SaveData após o corpo original",
    )?;

    save_data_empty_probe_c.push_str(
        r#"
#include <stdlib.h>

extern BOOL SaveData_CardBackupType(void);
extern BOOL Arkeon_SaveData_CardLoad(u32 address, void *data, u32 size);
extern SaveData *Arkeon_SaveData_BindThread(SaveData *saveData);
extern void Arkeon_SaveData_RestoreThread(SaveData *previous);
extern void Arkeon_SaveTable_InitializeSaveDataMetadata(SaveData *saveData);
extern int Arkeon_SaveData_ClearProbe_RunOriginal(void *storage);

static SaveData *sArkeonSaveDataInitProbePointer;
static int sArkeonSaveDataInitProbeLoadResult;
static int sArkeonSaveDataInitProbeStateLoadResult;
static int sArkeonSaveDataInitProbeExtraLoadCheckCalled;
static int sArkeonSaveDataInitProbeFrontierResult;
static int sArkeonSaveDataInitProbeVideoResult;

/* The original SaveData_Init wrappers observe the results of the real
 * SaveDataState_Load and SaveDataExtra_LoadCheck calls. This lets the host
 * refuse a partially restored object without replacing either game routine.
 */
static BOOL SaveDataState_Load(SaveData *saveData)
{
    BOOL loaded = Arkeon_SaveDataState_Load_Original(saveData);
    sArkeonSaveDataInitProbeStateLoadResult = loaded ? 1 : 0;
    return loaded;
}

static void SaveDataExtra_LoadCheck(SaveData *saveData, int *frontierResult, int *videoResult)
{
    Arkeon_SaveDataExtra_LoadCheck_Original(saveData, frontierResult, videoResult);
    sArkeonSaveDataInitProbeExtraLoadCheckCalled = 1;
    sArkeonSaveDataInitProbeFrontierResult = frontierResult != NULL ? *frontierResult : -1;
    sArkeonSaveDataInitProbeVideoResult = videoResult != NULL ? *videoResult : -1;
}

int Arkeon_SaveData_LoadStateProbe(
    void *storage,
    int *loadResult,
    int *frontierResult,
    int *videoResult)
{
    SaveData *saveData = (SaveData *)storage;
    int result;

    if (saveData == NULL) {
        return 0;
    }

    MI_CpuClearFast(saveData, sizeof(*saveData));
    saveData->backupExists = SaveData_CardBackupType();
    saveData->dataExists = FALSE;
    saveData->isNewGameData = TRUE;
    saveData->fullSaveRequired = TRUE;
    Arkeon_SaveTable_InitializeSaveDataMetadata(saveData);
    MI_CpuClearFast(saveData->blockCounters, sizeof(saveData->blockCounters));

    result = Arkeon_SaveData_LoadCheck_Original(saveData);
    if (loadResult != NULL) {
        *loadResult = result;
    }
    if (result != LOAD_RESULT_OK) {
        return 0;
    }

    if (!Arkeon_SaveDataState_Load_Original(saveData)) {
        return 0;
    }
    Arkeon_SaveDataExtra_LoadCheck_Original(saveData, frontierResult, videoResult);
    return 1;
}

int Arkeon_SaveData_LoadStateProbe_LoadResultOk(void)
{
    return LOAD_RESULT_OK;
}

int Arkeon_SaveData_LoadCheckFooterProbe(void *storage, u32 *values)
{
    SaveData *saveData = (SaveData *)storage;
    const u32 bufferSize = SAVE_SECTOR_SIZE * SAVE_PAGE_MAX;
    u8 *primaryBuffer;
    u8 *backupBuffer;
    const int blockIDs[2] = { SAVE_BLOCK_ID_NORMAL, SAVE_BLOCK_ID_BOXES };
    int sectorIndex;
    int blockIndex;

    if (saveData == NULL || values == NULL) {
        return 0;
    }

    /* The diagnostic owns raw SaveData storage; populate the same original
     * page/block metadata that SaveData_Init establishes before LoadCheck. */
    MI_CpuClearFast(saveData, sizeof(*saveData));
    Arkeon_SaveTable_InitializeSaveDataMetadata(saveData);
    MI_CpuClearFast(saveData->blockCounters, sizeof(saveData->blockCounters));
    MI_CpuClearFast(values, sizeof(u32) * 22);
    primaryBuffer = Heap_AllocAtEnd(HEAP_ID_APPLICATION, bufferSize);
    backupBuffer = Heap_AllocAtEnd(HEAP_ID_APPLICATION, bufferSize);
    if (primaryBuffer == NULL || backupBuffer == NULL) {
        if (primaryBuffer != NULL) Heap_Free(primaryBuffer);
        if (backupBuffer != NULL) Heap_Free(backupBuffer);
        return 0;
    }

    values[0] = Arkeon_SaveData_CardLoad(
        PRIMARY_SECTOR_START * SAVE_SECTOR_SIZE, primaryBuffer, bufferSize
    ) ? 1 : 0;
    values[1] = Arkeon_SaveData_CardLoad(
        BACKUP_SECTOR_START * SAVE_SECTOR_SIZE, backupBuffer, bufferSize
    ) ? 1 : 0;

    for (sectorIndex = 0; sectorIndex < 2; sectorIndex++) {
        u8 *body = sectorIndex == 0 ? primaryBuffer : backupBuffer;
        if (values[sectorIndex] == 0) {
            continue;
        }
        for (blockIndex = 0; blockIndex < 2; blockIndex++) {
            const int blockID = blockIDs[blockIndex];
            const SaveBlockInfo *blockInfo = &saveData->blockInfo[blockID];
            SaveBlockFooter *footer;
            u8 *startAddress;
            u32 base = 2 + sectorIndex * 10 + blockIndex * 5;

            footer = SaveBlockFooter_Ptr(saveData, body, blockID);
            startAddress = body + blockInfo->offset;
            values[base] = SaveBlockFooter_Validate(saveData, body, blockID) ? 1 : 0;
            values[base + 1] = footer->size;
            values[base + 2] = footer->signature;
            values[base + 3] = footer->saveBlockID;
            values[base + 4] = footer->checksum
                ^ SaveData_CalculateFooterChecksum(saveData, startAddress, blockInfo->size);
        }
    }

    Heap_Free(primaryBuffer);
    Heap_Free(backupBuffer);
    return 1;
}

"#,
    );
    save_data_empty_probe_c.push_str(&original_save_data_init);
    save_data_empty_probe_c.push_str(
        r#"

/* Run the original LoadCheck on disposable metadata before entering
 * SaveData_Init. EMPTY and OK are accepted only after the complete original
 * body succeeds; CORRUPT/ERROR remain fail-closed until recovery is integrated.
 */
static int Arkeon_SaveData_Init_Preflight(void)
{
    SaveData *saveData;
    SaveData *previous;
    int result;

    saveData = (SaveData *)Heap_Alloc(HEAP_ID_SAVE, sizeof(SaveData));
    if (saveData == NULL) {
        return -1;
    }

    MI_CpuClearFast(saveData, sizeof(SaveData));
    previous = Arkeon_SaveData_BindThread(saveData);
    saveData->backupExists = SaveData_CardBackupType();
    saveData->dataExists = FALSE;
    saveData->isNewGameData = TRUE;
    saveData->fullSaveRequired = TRUE;
    Arkeon_SaveTable_InitializeSaveDataMetadata(saveData);
    MI_CpuClearFast(saveData->blockCounters, sizeof(saveData->blockCounters));

    result = Arkeon_SaveData_LoadCheck_Original(saveData);

    Arkeon_SaveData_RestoreThread(previous);
    Heap_Free(saveData);
    return result;
}

int Arkeon_SaveData_Init_EmptySaveProbe(void **resultStorage, int *loadResult)
{
    SaveData *saveData;
    int preflightResult;

    if (resultStorage == NULL) {
        return 0;
    }
    *resultStorage = NULL;
    sArkeonSaveDataInitProbePointer = NULL;
    sArkeonSaveDataInitProbeLoadResult = -1;
    sArkeonSaveDataInitProbeStateLoadResult = -1;
    sArkeonSaveDataInitProbeExtraLoadCheckCalled = 0;
    sArkeonSaveDataInitProbeFrontierResult = -1;
    sArkeonSaveDataInitProbeVideoResult = -1;

    preflightResult = Arkeon_SaveData_Init_Preflight();
    if (loadResult != NULL) {
        *loadResult = preflightResult;
    }
    if (preflightResult != LOAD_RESULT_EMPTY && preflightResult != LOAD_RESULT_OK) {
        return 0;
    }

    saveData = Arkeon_SaveData_Init_OriginalBody();
    if (saveData == NULL) {
        return 0;
    }
    if (loadResult != NULL) {
        *loadResult = sArkeonSaveDataInitProbeLoadResult;
    }
    if (sArkeonSaveDataInitProbeLoadResult != preflightResult
        || (preflightResult == LOAD_RESULT_OK
            && (sArkeonSaveDataInitProbeStateLoadResult != 1
                || sArkeonSaveDataInitProbeExtraLoadCheckCalled != 1))) {
        if (sArkeonSaveDataInitProbePointer == saveData) {
            sArkeonSaveDataInitProbePointer = NULL;
        }
        Heap_Free(saveData);
        return 0;
    }

    *resultStorage = saveData;
    return 1;
}

void Arkeon_SaveData_Init_EmptySaveProbe_Free(void *storage)
{
    if (storage != NULL) {
        if (sArkeonSaveDataInitProbePointer == (SaveData *)storage) {
            sArkeonSaveDataInitProbePointer = NULL;
        }
        Heap_Free(storage);
    }
}

void Arkeon_SaveData_Init_EmptySaveProbe_ResetGlobals(void)
{
    sArkeonSaveDataInitProbePointer = NULL;
    sArkeonSaveDataInitProbeLoadResult = 0;
    sArkeonSaveDataInitProbeStateLoadResult = -1;
    sArkeonSaveDataInitProbeExtraLoadCheckCalled = 0;
    sArkeonSaveDataInitProbeFrontierResult = -1;
    sArkeonSaveDataInitProbeVideoResult = -1;
}

int Arkeon_SaveData_Init_EmptySaveProbe_IsBackupExists(const void *storage)
{
    const SaveData *saveData = (const SaveData *)storage;
    return saveData != NULL && saveData->backupExists == TRUE ? 1 : 0;
}

int Arkeon_SaveData_Init_EmptySaveProbe_IsDataExists(const void *storage)
{
    const SaveData *saveData = (const SaveData *)storage;
    return saveData != NULL && saveData->dataExists == TRUE ? 1 : 0;
}

int Arkeon_SaveData_Init_EmptySaveProbe_LoadResultEmpty(void)
{
    return LOAD_RESULT_EMPTY;
}

int Arkeon_SaveData_Init_EmptySaveProbe_LoadResultOk(void)
{
    return LOAD_RESULT_OK;
}

int Arkeon_SaveData_Init_EmptySaveProbe_GetFrontierResult(void)
{
    return sArkeonSaveDataInitProbeFrontierResult;
}

int Arkeon_SaveData_Init_EmptySaveProbe_GetVideoResult(void)
{
    return sArkeonSaveDataInitProbeVideoResult;
}
"#,
    );

    fs::write(
        out_dir.join("savedata_empty_boot_probe.c"),
        save_data_empty_probe_c,
    )
    .map_err(|error| format!("não foi possível gerar harness de novo save vazio: {error}"))?;

    // Keep the original cancellation state machine available to NitroMain.
    // The host CARD backend completes asynchronous operations inline, so its
    // CARD_CancelBackupAsync provider only observes the no-pending-operation case.
    let save_state_cancel_helper =
        extract_c_function_named(&savedata_source, "SaveDataState_Cancel")?;
    let save_state_cancel_entry =
        extract_c_function_named(&savedata_source, "SaveData_SaveStateCancel")?;
    let mut save_state_cancel_c =
        String::from("#include <nitro.h>\n#include \"savedata.h\"\n#include \"system.h\"\n\n");
    save_state_cancel_c.push_str(&save_state_cancel_helper);
    save_state_cancel_c.push_str("\n\n");
    save_state_cancel_c.push_str(&save_state_cancel_entry);
    fs::write(out_dir.join("savedata_cancel_state.c"), save_state_cancel_c).map_err(|error| {
        format!("não foi possível gerar SaveData_SaveStateCancel original: {error}")
    })?;

    let mut layout_c = String::from(
        "/* Harness C: executa SavePageInfo_Init e SaveBlockInfo_Init originais. */\n\
         #include <nitro.h>\n\
         #include <stddef.h>\n\
         #include \"savedata.h\"\n\n",
    );
    layout_c.push_str(save_table_entry_type);
    layout_c.push_str("\n\n");

    for (function_name, _) in SAVE_TABLE_SIZE_SOURCES {
        layout_c.push_str(&format!("extern int {function_name}(void);\n"));
    }
    layout_c.push_str("\nconst SaveTableEntry gSaveTable[] = {\n");
    for (data_id, block_id, function_name, _init_function) in &metadata {
        layout_c.push_str(&format!(
            "    {{ {data_id}, {block_id}, (SaveEntrySizeFunc){function_name}, NULL }},\n"
        ));
    }
    layout_c.push_str("};\n");
    layout_c.push_str(&format!("const int gSaveTableSize = {expected_count};\n\n"));

    layout_c.push_str("#include \"savedata_misc.h\"\n");
    layout_c.push_str("void Arkeon_MiscSaveExtraKey_Layout(size_t *values)\n");
    layout_c.push_str("{\n");
    layout_c.push_str("    if (values == NULL) return;\n");
    layout_c.push_str("    values[0] = sizeof(MiscSaveBlock);\n");
    layout_c.push_str("    values[1] = _Alignof(MiscSaveBlock);\n");
    layout_c.push_str("    values[2] = offsetof(MiscSaveBlock, extraKey);\n");
    layout_c.push_str("    values[3] = sizeof(ExtraSaveKey);\n");
    layout_c.push_str("    values[4] = _Alignof(ExtraSaveKey);\n");
    layout_c.push_str("    values[5] = offsetof(ExtraSaveKey, keys);\n");
    layout_c.push_str("    values[6] = offsetof(ExtraSaveKey, oldKeys);\n");
    layout_c.push_str("    values[7] = offsetof(ExtraSaveKey, keyFlags);\n");
    layout_c.push_str("    values[8] = offsetof(ExtraSaveKey, padding);\n");
    layout_c.push_str("    values[9] = sizeof(((ExtraSaveKey *)0)->keys) / sizeof(u32);\n");
    layout_c.push_str("    values[10] = sizeof(((ExtraSaveKey *)0)->oldKeys) / sizeof(u32);\n");
    layout_c.push_str("    values[11] = sizeof(((ExtraSaveKey *)0)->keyFlags) / sizeof(u8);\n");
    layout_c.push_str("}\n\n");

    // Platinum disables GF_ASSERT in ordinary builds. This C oracle follows
    // that default and exposes the debug assertion separately in Rust.
    layout_c.push_str("#undef GF_ASSERT\n#define GF_ASSERT(...) ((void)0)\n\n");
    for function_name in [
        "SaveTableEntry_BodySize",
        "SavePageInfo_Init",
        "SaveBlockInfo_Init",
    ] {
        layout_c.push_str(&extract_c_function_named(&savedata_source, function_name)?);
        layout_c.push_str("\n\n");
    }
    layout_c.push_str(
        "void Arkeon_SaveTable_InitializeSaveDataMetadata(SaveData *saveData)\n\
         {\n\
             if (saveData == NULL) return;\n\
             SavePageInfo_Init(saveData->pageInfo);\n\
             SaveBlockInfo_Init(saveData->blockInfo, saveData->pageInfo);\n\
         }\n\n",
    );

    // A zero sentinel mirrors the zeroed storage immediately following
    // SaveData.pageInfo in SaveData_Init; the upstream block loop reads this
    // entry before checking page < gSaveTableSize.
    layout_c.push_str(
        "void Arkeon_SaveTable_OriginalLayout(size_t *values)\n\
         {\n\
             if (values == NULL) return;\n\
             SavePageInfo pages[SAVE_TABLE_ENTRY_MAX + 1] = { 0 };\n\
             SaveBlockInfo blocks[SAVE_BLOCK_ID_MAX] = { 0 };\n\
             size_t cursor = 0;\n\
             int i;\n\
             SavePageInfo_Init(pages);\n\
             SaveBlockInfo_Init(blocks, pages);\n\
             for (i = 0; i < SAVE_TABLE_ENTRY_MAX; i++) {\n\
                 values[cursor++] = (size_t)pages[i].pageID;\n\
                 values[cursor++] = (size_t)pages[i].size;\n\
                 values[cursor++] = (size_t)pages[i].location;\n\
                 values[cursor++] = (size_t)pages[i].checksum;\n\
                 values[cursor++] = (size_t)pages[i].blockID;\n\
             }\n\
             for (i = 0; i < SAVE_BLOCK_ID_MAX; i++) {\n\
                 values[cursor++] = (size_t)blocks[i].saveBlockID;\n\
                 values[cursor++] = (size_t)blocks[i].sectorStartPos;\n\
                 values[cursor++] = (size_t)blocks[i].sectorsInUse;\n\
                 values[cursor++] = (size_t)blocks[i].offset;\n\
                 values[cursor++] = (size_t)blocks[i].size;\n\
             }\n\
         }\n",
    );

    let layout_value_count = expected_count
        .checked_mul(5)
        .and_then(|pages| pages.checked_add(block_count as usize * 5))
        .ok_or_else(|| "quantidade de campos SaveTable excede usize".to_owned())?;

    let mut generated_rust = format!(
        "pub(crate) const UPSTREAM_SAVE_TABLE_ENTRY_COUNT: usize = {expected_count};\n\
         #[cfg(test)]\n\
         pub(crate) const UPSTREAM_SAVE_TABLE_LAYOUT_VALUE_COUNT: usize = {layout_value_count};\n\
         pub(crate) const UPSTREAM_SAVE_TABLE_METADATA: [(u32, u8, &str, &str); {expected_count}] = [\n"
    );
    for (data_id, block_id, size_function, init_function) in &metadata {
        generated_rust.push_str(&format!(
            "    ({data_id}, {block_id}, {size_function:?}, {init_function:?}),\n"
        ));
    }
    generated_rust.push_str("];\n");
    generated_rust.push_str(&format!(
        "#[cfg(test)] pub(crate) const UPSTREAM_SAVE_TABLE_SUPPORTED_INIT_COUNT: usize = {};\n",
        supported_init_cases.len()
    ));
    generated_rust.push_str(&format!(
        "#[cfg(test)] pub(crate) const UPSTREAM_SAVE_TABLE_SUPPORTED_INIT_IDS: [u32; {}] = [{}];\n",
        supported_init_cases.len(),
        supported_init_cases
            .iter()
            .map(|(data_id, _)| data_id.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    ));

    fs::create_dir_all(out_dir)
        .map_err(|error| format!("não foi possível criar {}: {error}", out_dir.display()))?;
    fs::write(out_dir.join("save_table_layout_probe.c"), layout_c)
        .map_err(|error| format!("não foi possível gerar harness SaveTable C: {error}"))?;
    fs::write(out_dir.join("save_table_size_probe.c"), generated_c)
        .map_err(|error| format!("não foi possível gerar probe SaveTable: {error}"))?;
    fs::write(out_dir.join("save_table_manifest.rs"), generated_rust)
        .map_err(|error| format!("não foi possível gerar manifesto SaveTable: {error}"))?;

    println!(
        "cargo:warning=SaveTable Platinum validada: {} entradas em {} blocos; sizeFunc originais compiladas",
        metadata.len(),
        block_count
    );
    Ok(())
}

fn write_upstream_party_accessors(source_path: &Path, out_dir: &Path) -> Result<(), String> {
    let source = fs::read_to_string(source_path)
        .map_err(|error| format!("não foi possível ler {}: {error}", source_path.display()))?;
    if source.len() > 256 * 1024 {
        return Err("party.c excede o limite de tamanho do extrator".to_owned());
    }

    let slot_assert = extract_c_macro(&source, "PARTY_ASSERT_SLOT")?;
    let functions = [
        "int Party_GetCapacity(const Party *party)",
        "int Party_GetCurrentCount(const Party *party)",
        "Pokemon *Party_GetPokemonBySlotIndex(const Party *party, int slot)",
    ];
    let mut generated = String::from(
        "/* Extraído sem alterações de pret/pokeplatinum/src/party.c na revisão fixada. */\n#include <nitro.h>\n#include \"party.h\"\n\n",
    );
    generated.push_str(&slot_assert);
    generated.push_str("\n\n");
    for signature in functions {
        generated.push_str(&extract_c_function(&source, signature)?);
        generated.push_str("\n\n");
    }

    fs::create_dir_all(out_dir)
        .map_err(|error| format!("não foi possível criar {}: {error}", out_dir.display()))?;
    fs::write(out_dir.join("party_accessors.c"), generated)
        .map_err(|error| format!("não foi possível gerar Party accessors C: {error}"))?;
    Ok(())
}

fn write_upstream_save_data_party_accessors(
    party_source_path: &Path,
    savedata_source_path: &Path,
    out_dir: &Path,
) -> Result<(), String> {
    let party_source = fs::read_to_string(party_source_path).map_err(|error| {
        format!(
            "não foi possível ler {}: {error}",
            party_source_path.display()
        )
    })?;
    let savedata_source = fs::read_to_string(savedata_source_path).map_err(|error| {
        format!(
            "não foi possível ler {}: {error}",
            savedata_source_path.display()
        )
    })?;
    if party_source.len() > 256 * 1024 || savedata_source.len() > 512 * 1024 {
        return Err("fontes Party/SaveData excedem o limite do extrator".to_owned());
    }

    let save_table = extract_c_function(
        &savedata_source,
        "void *SaveData_SaveTable(SaveData *saveData, int saveTableID)",
    )?;
    let save_party = extract_c_function(
        &party_source,
        "Party *SaveData_GetParty(SaveData *saveData)",
    )?;

    let mut generated = String::from(
        "/* Extraído sem alterações de pret/pokeplatinum na revisão fixada. */\n\
         #include <nitro.h>\n\
         #include \"party.h\"\n\
         #include \"savedata.h\"\n\
         #include \"constants/savedata/save_table.h\"\n\n",
    );
    generated.push_str(&save_table);
    generated.push_str("\n\n");
    generated.push_str(&save_party);
    generated.push_str(
        "\n\nvoid *Arkeon_Pokeplatinum_SaveDataGetParty(void *saveData)\n\
         {\n\
             return SaveData_GetParty((SaveData *)saveData);\n\
         }\n",
    );

    fs::create_dir_all(out_dir)
        .map_err(|error| format!("não foi possível criar {}: {error}", out_dir.display()))?;
    fs::write(out_dir.join("save_data_party_accessors.c"), generated)
        .map_err(|error| format!("não foi possível gerar SaveData Party accessor C: {error}"))?;
    Ok(())
}

fn extract_c_switch_case(function_source: &str, label: &str) -> Result<String, String> {
    let expected = if label == "default" {
        "default:".to_owned()
    } else {
        format!("case {label}:")
    };
    if !function_source.contains("switch (param)") {
        return Err("switch (param) não encontrado no getter BoxPokemon upstream".to_owned());
    }

    let lines: Vec<_> = function_source.lines().collect();
    let matches: Vec<_> = lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| (line.trim() == expected).then_some(index))
        .collect();
    if matches.len() != 1 {
        return Err(format!(
            "arm {expected} deveria aparecer uma vez no getter upstream; encontrados {}",
            matches.len()
        ));
    }

    let start = matches[0];
    let end = (start + 1..lines.len())
        .find(|index| {
            let candidate = lines[*index].trim();
            candidate == "default:" || (candidate.starts_with("case ") && candidate.ends_with(':'))
        })
        .unwrap_or(lines.len());
    Ok(lines[start..end].join("\n").trim().to_owned())
}

fn write_upstream_size_contest_box_accessors(
    pokemon_source_path: &Path,
    math_source_path: &Path,
    math_header_path: &Path,
    out_dir: &Path,
) -> Result<(), String> {
    let pokemon_source = fs::read_to_string(pokemon_source_path).map_err(|error| {
        format!(
            "não foi possível ler {}: {error}",
            pokemon_source_path.display()
        )
    })?;
    let math_source = fs::read_to_string(math_source_path).map_err(|error| {
        format!(
            "não foi possível ler {}: {error}",
            math_source_path.display()
        )
    })?;
    let math_header = fs::read_to_string(math_header_path).map_err(|error| {
        format!(
            "não foi possível ler {}: {error}",
            math_header_path.display()
        )
    })?;
    if pokemon_source.len() > 2 * 1024 * 1024 || math_source.len() > 512 * 1024 {
        return Err("fontes upstream excedem o limite do extrator BoxPokemon".to_owned());
    }

    let block_enum = extract_c_function(&pokemon_source, "enum PokemonDataBlockID")?;
    let shuffle_macro = extract_c_macro(&pokemon_source, "DATA_BLOCK_SHUFFLE_CASE")?;
    let lcrng_multiplier = extract_c_macro(&math_header, "LCRNG_MULTIPLIER")?;
    let lcrng_increment = extract_c_macro(&math_header, "LCRNG_INCREMENT")?;

    let pokemon_helpers = [
        "static void Pokemon_EncryptData(void *data, u32 bytes, u32 seed)",
        "static void Pokemon_DecryptData(void *data, u32 bytes, u32 seed)",
        "static u16 Pokemon_GetDataChecksum(void *data, u32 bytes)",
        "static void *BoxPokemon_GetDataBlock(BoxPokemon *boxMon, u32 personality, enum PokemonDataBlockID dataBlockID)",
    ];
    let math_helpers = [
        "static u16 LCRNG_NextFrom(u32 *seed)",
        "void EncodeData(void *data, u32 size, u32 seed)",
        "void DecodeData(void *data, u32 size, u32 seed)",
    ];

    let internal = extract_c_function(
        &pokemon_source,
        "static u32 BoxPokemon_GetDataInternal(BoxPokemon *boxMon, enum PokemonDataParam param, void *dest)",
    )?;
    let required_cases = [
        "MON_DATA_PERSONALITY",
        "MON_DATA_SPECIES",
        "MON_DATA_HP_IV",
        "MON_DATA_ATK_IV",
        "MON_DATA_DEF_IV",
        "MON_DATA_SPEED_IV",
        "MON_DATA_SPATK_IV",
        "MON_DATA_SPDEF_IV",
        "MON_DATA_LANGUAGE",
        "MON_DATA_MET_GAME",
    ];
    if !internal.contains("default:\n        result = 0;\n        break;") {
        return Err("o caso default do getter BoxPokemon mudou no upstream".to_owned());
    }
    let mut selected_cases = vec!["default:\n        result = 0;\n        break;".to_owned()];
    for case_name in required_cases {
        selected_cases.push(extract_c_switch_case(&internal, case_name)?);
    }

    let mut box_get_value = extract_c_function(
        &pokemon_source,
        "u32 BoxPokemon_GetValue(BoxPokemon *boxMon, enum PokemonDataParam param, void *dest)",
    )?;
    const ORIGINAL_INTERNAL_CALL: &str = "BoxPokemon_GetDataInternal(boxMon, param, dest)";
    if box_get_value.matches(ORIGINAL_INTERNAL_CALL).count() != 1 {
        return Err(
            "BoxPokemon_GetValue não contém exatamente uma chamada ao getter interno esperado"
                .to_owned(),
        );
    }
    box_get_value = box_get_value
        .replace(
            "u32 BoxPokemon_GetValue(",
            "static u32 Arkeon_BoxPokemon_GetValue(",
        )
        .replace(
            ORIGINAL_INTERNAL_CALL,
            "Arkeon_BoxPokemon_GetDataInternal(boxMon, param)",
        )
        .replace(
            "static u32 Arkeon_BoxPokemon_GetValue(BoxPokemon *boxMon, enum PokemonDataParam param, void *dest)\n{",
            "static u32 Arkeon_BoxPokemon_GetValue(BoxPokemon *boxMon, enum PokemonDataParam param, void *dest)\n{\n    (void)dest;",
        );

    let mut generated = String::from(
        "/* Adaptador derivado de pret/pokeplatinum na revisão fixada. */\n\
         #include <nitro.h>\n\
         #include \"party.h\"\n\
         #include \"generated/pokemon_data_params.h\"\n\n",
    );
    generated.push_str("#include \"generated/species.h\"\n");
    generated.push_str(&lcrng_multiplier);
    generated.push('\n');
    generated.push_str(&lcrng_increment);
    generated.push_str("\n\n");
    generated.push_str(&block_enum);
    generated.push_str(";\n\n");
    generated.push_str(&shuffle_macro);
    generated.push_str("\n\n");

    for signature in math_helpers {
        generated.push_str(&extract_c_function(&math_source, signature)?);
        generated.push_str("\n\n");
    }
    for signature in &pokemon_helpers {
        generated.push_str(&extract_c_function(&pokemon_source, signature)?);
        generated.push_str("\n\n");
    }

    generated.push_str(
        "static u32 Arkeon_BoxPokemon_GetDataInternal(BoxPokemon *boxMon, enum PokemonDataParam param)\n\
         {\n\
             u32 result = 0;\n\
             PokemonDataBlockA *monDataBlockA = BoxPokemon_GetDataBlock(boxMon, boxMon->personality, DATA_BLOCK_A);\n\
             PokemonDataBlockB *monDataBlockB = BoxPokemon_GetDataBlock(boxMon, boxMon->personality, DATA_BLOCK_B);\n\
             PokemonDataBlockC *monDataBlockC = BoxPokemon_GetDataBlock(boxMon, boxMon->personality, DATA_BLOCK_C);\n\
             switch (param) {\n",
    );
    for selected_case in selected_cases {
        generated.push_str(&selected_case);
        generated.push('\n');
    }
    generated.push_str(
        "    }\n\
             return result;\n\
         }\n\n",
    );
    generated.push_str(&box_get_value);
    generated.push_str("\n\n");
    generated.push_str(
        "u32 Arkeon_Pokeplatinum_BoxPokemonGetValue(void *pokemon, int param, void *dest)\n\
         {\n\
             Pokemon *mon = (Pokemon *)pokemon;\n\
             return Arkeon_BoxPokemon_GetValue(&mon->box, (enum PokemonDataParam)param, dest);\n\
         }\n\n\
         static void Arkeon_InitializeContestTestPokemon(Pokemon *mon, u32 personality)
         {
             *mon = (Pokemon){ 0 };
             mon->box.personality = personality;
             PokemonDataBlockA *block_a = (PokemonDataBlockA *)BoxPokemon_GetDataBlock(&mon->box, personality, DATA_BLOCK_A);
             PokemonDataBlockB *block_b = (PokemonDataBlockB *)BoxPokemon_GetDataBlock(&mon->box, personality, DATA_BLOCK_B);
             block_a->species = 25;
             block_b->hpIV = 1;
             block_b->atkIV = 2;
             block_b->defIV = 3;
             block_b->speedIV = 4;
             block_b->spAtkIV = 5;
             block_b->spDefIV = 6;
             mon->box.checksum = Pokemon_GetDataChecksum(mon->box.dataBlocks, sizeof(PokemonDataBlock) * 4);
             Pokemon_EncryptData(mon->box.dataBlocks, sizeof(PokemonDataBlock) * 4, mon->box.checksum);
         }

         int Arkeon_Pokeplatinum_InitializeSizeContestPokemon(void *pokemon, u32 personality)
         {
             if (pokemon == NULL) {
                 return 0;
             }
             Arkeon_InitializeContestTestPokemon((Pokemon *)pokemon, personality);
             return 1;
         }

         int Arkeon_Pokeplatinum_TestBoxPokemonContestFields(u32 personality, u32 *values)\n\
         {\n\
             if (values == NULL) {\n\
                 return 0;\n\
             }\n\
             Pokemon mon = { 0 };\n\
             mon.box.personality = personality;\n\
             PokemonDataBlockA *block_a = (PokemonDataBlockA *)BoxPokemon_GetDataBlock(&mon.box, personality, DATA_BLOCK_A);\n\
             PokemonDataBlockB *block_b = (PokemonDataBlockB *)BoxPokemon_GetDataBlock(&mon.box, personality, DATA_BLOCK_B);\n\
             block_a->species = 25;\n\
             block_b->hpIV = 1;\n\
             block_b->atkIV = 2;\n\
             block_b->defIV = 3;\n\
             block_b->speedIV = 4;\n\
             block_b->spAtkIV = 5;\n\
             block_b->spDefIV = 6;\n\
             mon.box.checksum = Pokemon_GetDataChecksum(mon.box.dataBlocks, sizeof(PokemonDataBlock) * 4);\n\
             Pokemon_EncryptData(mon.box.dataBlocks, sizeof(PokemonDataBlock) * 4, mon.box.checksum);\n\
             values[0] = Arkeon_BoxPokemon_GetValue(&mon.box, MON_DATA_PERSONALITY, NULL);\n\
             values[1] = Arkeon_BoxPokemon_GetValue(&mon.box, MON_DATA_SPECIES, NULL);\n\
             values[2] = Arkeon_BoxPokemon_GetValue(&mon.box, MON_DATA_HP_IV, NULL);\n\
             values[3] = Arkeon_BoxPokemon_GetValue(&mon.box, MON_DATA_ATK_IV, NULL);\n\
             values[4] = Arkeon_BoxPokemon_GetValue(&mon.box, MON_DATA_DEF_IV, NULL);\n\
             values[5] = Arkeon_BoxPokemon_GetValue(&mon.box, MON_DATA_SPEED_IV, NULL);\n\
             values[6] = Arkeon_BoxPokemon_GetValue(&mon.box, MON_DATA_SPATK_IV, NULL);\n\
             values[7] = Arkeon_BoxPokemon_GetValue(&mon.box, MON_DATA_SPDEF_IV, NULL);\n\
             values[8] = mon.box.checksumFailed;\n\
             values[9] = mon.box.boxDecrypted;\n\
             return 1;\n\
         }\n",
    );

    fs::create_dir_all(out_dir)
        .map_err(|error| format!("não foi possível criar {}: {error}", out_dir.display()))?;
    fs::write(out_dir.join("size_contest_box_accessors.c"), generated)
        .map_err(|error| format!("não foi possível gerar acessor BoxPokemon: {error}"))?;
    Ok(())
}

fn replace_upstream_once(
    source: &mut String,
    expected: &str,
    replacement: &str,
    label: &str,
) -> Result<(), String> {
    let count = source.matches(expected).count();
    if count != 1 {
        return Err(format!(
            "transformação {label} deveria ocorrer uma vez no upstream; encontradas {count}"
        ));
    }
    *source = source.replacen(expected, replacement, 1);
    Ok(())
}

fn write_upstream_tv_size_segment_accessor(
    tv_source_path: &Path,
    tv_segment_source_path: &Path,
    field_system_header_path: &Path,
    out_dir: &Path,
) -> Result<(), String> {
    let tv_source = fs::read_to_string(tv_source_path)
        .map_err(|error| format!("não foi possível ler {}: {error}", tv_source_path.display()))?;
    let tv_segment_source = fs::read_to_string(tv_segment_source_path).map_err(|error| {
        format!(
            "não foi possível ler {}: {error}",
            tv_segment_source_path.display()
        )
    })?;
    let field_system_header = fs::read_to_string(field_system_header_path).map_err(|error| {
        format!(
            "não foi possível ler {}: {error}",
            field_system_header_path.display()
        )
    })?;
    if tv_source.len() > 1024 * 1024
        || tv_segment_source.len() > 3 * 1024 * 1024
        || field_system_header.len() > 256 * 1024
    {
        return Err("fontes TV/FieldSystem excedem o limite do extrator".to_owned());
    }

    let required_field_system_prefix = concat!(
        "FieldProcessManager *processManager;\n",
        "    FieldSystem_sub2 *unk_04;\n",
        "    BgConfig *bgConfig;\n",
        "    SaveData *saveData;"
    );
    if !field_system_header.contains(required_field_system_prefix) {
        return Err(
            "o prefixo FieldSystem até saveData divergiu do ABI upstream esperado".to_owned(),
        );
    }

    let mut write_segment = extract_c_function(
        &tv_source,
        "static void sub_0202E3F4(TVSegmentInstance *param0, int segmentID, const u8 *param2)",
    )?;
    let mut save_segment = extract_c_function(
        &tv_source,
        "BOOL TVBroadcast_SaveSegmentData(TVBroadcast *broadcast, int param1, int param2, const u8 *param3)",
    )?;
    let mut resolve_program = extract_c_function(
        &tv_source,
        "static TVSegmentInstance *sub_0202E4DC(TVBroadcast *broadcast, int param1)",
    )?;
    let mut pokemon_size_type =
        extract_c_function(&tv_segment_source, "typedef struct TVSegment_PokemonSize")?;
    replace_upstream_once(
        &mut pokemon_size_type,
        "typedef struct TVSegment_PokemonSize",
        "struct TVSegment_PokemonSize",
        "TV Pokémon Size struct tag",
    )?;

    replace_upstream_once(
        &mut write_segment,
        "static void sub_0202E3F4(TVSegmentInstance *param0, int segmentID, const u8 *param2)",
        "static void Arkeon_TVSegmentWrite(TVSegmentInstance *param0, int segmentID, const u8 *param2, void *saveData, void *context, u32 (*timestamp)(void *), void (*setChecksum)(void *, int, void *))",
        "TVSegment writer signature",
    )?;
    replace_upstream_once(
        &mut write_segment,
        "    RTCDate time;\n    GetCurrentDate(&time);\n\n    param0->timestamp = Date_Encode(&time);",
        "    param0->timestamp = timestamp(context);",
        "timestamp adapter",
    )?;
    replace_upstream_once(
        &mut write_segment,
        "    SaveData_SetChecksum(SAVE_TABLE_ENTRY_TV_BROADCAST);",
        "    setChecksum(saveData, SAVE_TABLE_ENTRY_TV_BROADCAST, context);",
        "TV save checksum adapter",
    )?;
    replace_upstream_once(
        &mut write_segment,
        "    MI_CpuCopyFast(param2, param0->segment, 40);",
        "    memcpy(param0->segment, param2, 40);",
        "host TV segment byte copy",
    )?;

    replace_upstream_once(
        &mut resolve_program,
        "static TVSegmentInstance *sub_0202E4DC(",
        "static TVSegmentInstance *Arkeon_TVSegmentGetProgramInstances(",
        "TV program segment resolver rename",
    )?;
    save_segment = save_segment.replace(
        "BOOL TVBroadcast_SaveSegmentData(",
        "static BOOL Arkeon_TVBroadcast_SaveSegmentData(",
    );
    replace_upstream_once(
        &mut save_segment,
        "TVSegmentInstance *v1 = sub_0202E4DC(broadcast, param1);",
        "TVSegmentInstance *v1 = Arkeon_TVSegmentGetProgramInstances(broadcast, param1);",
        "TV program segment resolver call",
    )?;
    let original_write_call = "sub_0202E3F4(&v1[i], param2, param3);";
    let replacement_write_call =
        "Arkeon_TVSegmentWrite(&v1[i], param2, param3, saveData, context, timestamp, setChecksum);";
    let write_call_count = save_segment.matches(original_write_call).count();
    if write_call_count != 3 {
        return Err(format!(
            "TVBroadcast_SaveSegmentData deveria chamar o writer em três pontos; encontrados {write_call_count}"
        ));
    }
    save_segment = save_segment.replace(original_write_call, replacement_write_call);
    replace_upstream_once(
        &mut save_segment,
        "    SaveData_SetChecksum(SAVE_TABLE_ENTRY_TV_BROADCAST);",
        "    setChecksum(saveData, SAVE_TABLE_ENTRY_TV_BROADCAST, context);",
        "checksum when no slot is reusable",
    )?;
    replace_upstream_once(
        &mut save_segment,
        "BOOL Arkeon_TVBroadcast_SaveSegmentData(TVBroadcast *broadcast, int param1, int param2, const u8 *param3)",
        "BOOL Arkeon_TVBroadcast_SaveSegmentData(TVBroadcast *broadcast, int param1, int param2, const u8 *param3, void *saveData, void *context, u32 (*timestamp)(void *), void (*setChecksum)(void *, int, void *))",
        "TVBroadcast writer callback signature",
    )?;

    let mut generated = String::from(
        r#"/* Política de gravação Records extraída de pret/pokeplatinum na revisão fixada. */
#include <nitro.h>
#include <string.h>
#include "party.h"
#include "savedata.h"
#include "constants/savedata/save_table.h"
#include "constants/tv_broadcast.h"
#include "struct_defs/tv.h"

typedef struct Arkeon_FieldSystemSaveDataPrefix {
    void *processManager;
    void *unk_04;
    void *bgConfig;
    SaveData *saveData;
} Arkeon_FieldSystemSaveDataPrefix;

typedef u32 (*Arkeon_TvTimestampFn)(void *context);
typedef int (*Arkeon_TvValidateChecksumFn)(void *saveData, int entry, void *context);
typedef void (*Arkeon_TvSetChecksumFn)(void *saveData, int entry, void *context);

"#,
    );
    generated.push_str(&pokemon_size_type);
    generated.push_str(";\n\n");
    generated.push_str(&resolve_program);
    generated.push_str("\n\n");
    generated.push_str(&write_segment);
    generated.push_str("\n\n");
    generated.push_str(&save_segment);
    generated.push_str(
        r#"

int Arkeon_Pokeplatinum_SaveRecordsPokemonSize(
    void *saveDataPointer,
    void *pokemonPointer,
    u32 millimeters,
    void *context,
    Arkeon_TvTimestampFn timestamp,
    Arkeon_TvValidateChecksumFn validateChecksum,
    Arkeon_TvSetChecksumFn setChecksum)
{
    SaveData *saveData = (SaveData *)saveDataPointer;
    Pokemon *pokemon = (Pokemon *)pokemonPointer;
    size_t bodySize;
    size_t location;
    size_t pageSize;
    u8 segmentBytes[40] = { 0 };
    struct TVSegment_PokemonSize *segment = (struct TVSegment_PokemonSize *)segmentBytes;
    TVBroadcast *broadcast;

    if (saveData == NULL || pokemon == NULL || timestamp == NULL
        || validateChecksum == NULL || setChecksum == NULL) {
        return -1;
    }

    bodySize = sizeof(saveData->body.data);
    location = saveData->pageInfo[SAVE_TABLE_ENTRY_TV_BROADCAST].location;
    pageSize = saveData->pageInfo[SAVE_TABLE_ENTRY_TV_BROADCAST].size;
    if (location > bodySize || sizeof(TVBroadcast) > bodySize - location
        || pageSize < sizeof(TVBroadcast)) {
        return -1;
    }

    if (validateChecksum(saveData, SAVE_TABLE_ENTRY_TV_BROADCAST, context) == 0) {
        return -2;
    }

    broadcast = (TVBroadcast *)SaveData_SaveTable(saveData, SAVE_TABLE_ENTRY_TV_BROADCAST);
    if (broadcast == NULL) {
        return -1;
    }

    segment->species = (u16)Arkeon_BoxPokemon_GetValue(&pokemon->box, MON_DATA_SPECIES, NULL);
    segment->gender = (u8)Arkeon_BoxPokemon_GetValue(&pokemon->box, MON_DATA_GENDER, NULL);
    segment->language = (u8)Arkeon_BoxPokemon_GetValue(&pokemon->box, MON_DATA_LANGUAGE, NULL);
    segment->metGame = (u8)Arkeon_BoxPokemon_GetValue(&pokemon->box, MON_DATA_MET_GAME, NULL);
    segment->millimeters = millimeters;

    return Arkeon_TVBroadcast_SaveSegmentData(
        broadcast,
        TV_PROGRAM_TYPE_RECORDS,
        3,
        segmentBytes,
        saveData,
        context,
        timestamp,
        setChecksum
    );
}



int Arkeon_Pokeplatinum_FieldSystemSaveRecordsPokemonSize(
    void *fieldSystemPointer,
    u16 partySlot,
    u32 millimeters,
    void *context,
    Arkeon_TvTimestampFn timestamp,
    Arkeon_TvValidateChecksumFn validateChecksum,
    Arkeon_TvSetChecksumFn setChecksum)
{
    Arkeon_FieldSystemSaveDataPrefix *fieldSystem =
        (Arkeon_FieldSystemSaveDataPrefix *)fieldSystemPointer;
    SaveData *saveData;
    Party *party;
    Pokemon *pokemon;

    if (fieldSystem == NULL || fieldSystem->saveData == NULL) {
        return -1;
    }

    saveData = fieldSystem->saveData;
    party = SaveData_GetParty(saveData);
    if (party == NULL || (int)partySlot >= Party_GetCurrentCount(party)) {
        return -3;
    }

    pokemon = Party_GetPokemonBySlotIndex(party, (int)partySlot);
    if (pokemon == NULL) {
        return -3;
    }

    return Arkeon_Pokeplatinum_SaveRecordsPokemonSize(
        saveData,
        pokemon,
        millimeters,
        context,
        timestamp,
        validateChecksum,
        setChecksum
    );
}

void Arkeon_Pokeplatinum_FieldSystemLayout(size_t *values)
{
    values[0] = sizeof(Arkeon_FieldSystemSaveDataPrefix);
    values[1] = _Alignof(Arkeon_FieldSystemSaveDataPrefix);
    values[2] = offsetof(Arkeon_FieldSystemSaveDataPrefix, saveData);
}

void *Arkeon_Pokeplatinum_FieldSystemGetSaveData(void *fieldSystemPointer)
{
    Arkeon_FieldSystemSaveDataPrefix *fieldSystem =
        (Arkeon_FieldSystemSaveDataPrefix *)fieldSystemPointer;
    return fieldSystem != NULL ? fieldSystem->saveData : NULL;
}

void Arkeon_Pokeplatinum_TvBroadcastLayout(size_t *values)
{
    values[0] = sizeof(TVBroadcast);
    values[1] = _Alignof(TVBroadcast);
    values[2] = offsetof(TVBroadcast, unk_C4);
    values[3] = sizeof(TVSegmentInstance);
    values[4] = offsetof(TVSegmentInstance, segmentID);
    values[5] = offsetof(TVSegmentInstance, timesPlayed);
    values[6] = offsetof(TVSegmentInstance, timestamp);
    values[7] = offsetof(TVSegmentInstance, segment);
    values[8] = sizeof(struct TVSegment_PokemonSize);
    values[9] = _Alignof(struct TVSegment_PokemonSize);
    values[10] = offsetof(struct TVSegment_PokemonSize, species);
    values[11] = offsetof(struct TVSegment_PokemonSize, gender);
    values[12] = offsetof(struct TVSegment_PokemonSize, language);
    values[13] = offsetof(struct TVSegment_PokemonSize, metGame);
    values[14] = offsetof(struct TVSegment_PokemonSize, millimeters);
    values[15] = SAVE_TABLE_ENTRY_TV_BROADCAST;
}
"#,
    );

    fs::create_dir_all(out_dir)
        .map_err(|error| format!("não foi possível criar {}: {error}", out_dir.display()))?;
    fs::write(out_dir.join("size_contest_tv_accessors.c"), generated)
        .map_err(|error| format!("não foi possível gerar acessor TV Records: {error}"))?;
    Ok(())
}

fn require_ordered_source_fragments(
    function_name: &str,
    body: &str,
    fragments: &[&str],
) -> Result<(), String> {
    let mut offset = 0;
    for fragment in fragments {
        let remaining = body
            .get(offset..)
            .ok_or_else(|| format!("offset inválido ao auditar {function_name}"))?;
        let relative = remaining.find(fragment).ok_or_else(|| {
            format!("{function_name}: chamada/trecho ausente ou fora de ordem: {fragment}")
        })?;
        offset += relative + fragment.len();
    }
    Ok(())
}

/// Audita a ordem do entrypoint original de Platinum.
/// A aprovação desta verificação não significa que NitroMain foi executado:
/// seu objeto host é compilado separadamente e permanece fora do link ativo
/// até que a closure de serviços, overlays e scheduler esteja pronta.
fn validate_platinum_native_entry_sources(
    main_source_path: &Path,
    system_source_path: &Path,
) -> Result<(), String> {
    let main_source = fs::read_to_string(main_source_path).map_err(|error| {
        format!(
            "não foi possível ler {}: {error}",
            main_source_path.display()
        )
    })?;
    let system_source = fs::read_to_string(system_source_path).map_err(|error| {
        format!(
            "não foi possível ler {}: {error}",
            system_source_path.display()
        )
    })?;
    if main_source.len() > 2 * 1024 * 1024 || system_source.len() > 2 * 1024 * 1024 {
        return Err("main.c/system.c excede o limite de auditoria de 2 MiB".to_owned());
    }

    let nitro_main = extract_c_function(&main_source, "void NitroMain(void)")?;
    require_ordered_source_fragments(
        "NitroMain",
        &nitro_main,
        &[
            "InitSystem();",
            "InitVRAM();",
            "InitKeypadAndTouchpad();",
            "SetGBACartridgeVersion(VERSION_NONE);",
            "PM_GetBackLight(",
            "sub_0202419C();",
            "InitRTC();",
            "InitApplication();",
            "SaveData_Init()",
            "SoundSystem_Init(",
            "Timer_Start();",
            "InitRNG();",
            "while (TRUE) {",
            "CheckHeapCanary();",
            "HandleConsoleFold();",
            "ReadKeypadAndTouchpad();",
            "RunApplication();",
            "SysTaskManager_ExecuteTasks(gSystem.mainTaskMgr);",
            "OS_WaitIrq(TRUE, OS_IE_V_BLANK);",
            "gSystem.vblankCounter++;",
            "BrightnessController_Update();",
            "gSystem.vblankCallback(gSystem.vblankCallbackData);",
            "SoundSystem_Tick();",
            "SysTaskManager_ExecuteTasks(gSystem.postVBlankTaskMgr);",
        ],
    )?;

    let init_system = extract_c_function(&system_source, "void InitSystem(void)")?;
    require_ordered_source_fragments(
        "InitSystem",
        &init_system,
        &[
            "OS_Init();",
            "FX_Init();",
            "GX_SetPower(GX_POWER_ALL);",
            "GX_Init();",
            "OS_InitTick();",
            "InitHeapSystem();",
            "gSystem.mainTaskMgr = SysTaskManager_Init(MAIN_TASK_MAX",
            "gSystem.vBlankTaskMgr = SysTaskManager_Init(VBLANK_TASK_MAX",
            "gSystem.postVBlankTaskMgr = SysTaskManager_Init(POST_VBLANK_TASK_MAX",
            "gSystem.printTaskMgr = SysTaskManager_Init(PRINT_TASK_MAX",
            "GX_DispOff();",
            "GXS_DispOff();",
            "GX_SetDispSelect(GX_DISP_SELECT_MAIN_SUB);",
            "OS_SetIrqFunction(OS_IE_V_BLANK, VBlankIntr);",
            "OS_EnableIrqMask(OS_IE_V_BLANK);",
            "OS_EnableIrqMask(OS_IE_FIFO_RECV);",
            "OS_EnableIrq();",
            "GX_VBlankIntr(TRUE);",
            "FS_Init(1);",
            "CheckForMemoryTampering();",
            "FS_GetTableSize();",
            "FS_LoadTable(fsTable, fsTableSize);",
            "CARD_SetCacheFlushThreshold(0x500, 0x2400);",
            "InitCRC16Table(HEAP_ID_SYSTEM);",
        ],
    )?;

    Ok(())
}

/// Gera `arkeon/platinum_overlay_ids.h` com `ARKEON_FS_OVERLAY_ID_<nome>` para
/// cada seção ARM9 do catálogo validado. O valor é a ordem makelcf
/// (`list->num++` por bloco `Overlay`), o mesmo ID que o NitroSDK grava em
/// `SDK_OVERLAY_<nome>_ID`; ver `docs/OVERLAY_RUNTIME.md`.
fn write_platinum_overlay_id_header(catalog_path: &Path, out_dir: &Path) -> Result<(), String> {
    let text = fs::read_to_string(catalog_path)
        .map_err(|error| format!("não foi possível ler {}: {error}", catalog_path.display()))?;
    let mut header = String::from(
        "/* Gerado por crates/pokeplatinum/build.rs a partir de overlay_sources.tsv. */\n\
         #ifndef ARKEON_PLATINUM_OVERLAY_IDS_H\n\
         #define ARKEON_PLATINUM_OVERLAY_IDS_H\n\n",
    );
    let mut expected = 0u32;
    for line in text.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.first() != Some(&"section") {
            continue;
        }
        if fields.len() != 4 {
            return Err(format!("linha section malformada: {line}"));
        }
        let order: u32 = fields[1]
            .parse()
            .map_err(|_| format!("ordem LSF inválida: {line}"))?;
        if order != expected {
            return Err(format!(
                "ordem LSF fora de sequência em {line}; esperado {expected}"
            ));
        }
        let name = fields[2];
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(format!("nome de overlay inválido para C: {name}"));
        }
        header.push_str(&format!("#define ARKEON_FS_OVERLAY_ID_{name} {order}u\n"));
        expected += 1;
    }
    if expected == 0 {
        return Err("catálogo sem seções".to_owned());
    }
    header.push_str(&format!(
        "\n#define ARKEON_FS_OVERLAY_COUNT {expected}u\n\n#endif\n"
    ));
    let directory = out_dir.join("arkeon");
    fs::create_dir_all(&directory)
        .map_err(|error| format!("não foi possível criar {}: {error}", directory.display()))?;
    fs::write(directory.join("platinum_overlay_ids.h"), header)
        .map_err(|error| format!("não foi possível gravar platinum_overlay_ids.h: {error}"))
}

/// Gera somente a pequena superfície String_* exigida pela unidade original
/// de MessageBank, extraindo os corpos diretamente do string_gf.c fixado.
///
/// O arquivo upstream completo contém rotinas numéricas com avisos de GCC
/// antigos sob -Werror. Esta unidade estreita mantém as três implementações
/// referenciadas pelo MessageBank e o seu validador original, sem compilar
/// funções de formatação que não pertencem à closure atual.
fn write_upstream_message_string_unit(
    source_path: &Path,
    out_dir: &Path,
) -> Result<PathBuf, String> {
    let source = fs::read_to_string(source_path)
        .map_err(|error| format!("não foi possível ler {}: {error}", source_path.display()))?;
    if source.len() > 256 * 1024 {
        return Err("string_gf.c excede o limite de extração".to_owned());
    }
    println!("cargo:rerun-if-changed={}", source_path.display());

    let mut generated = String::from(
        r#"/* Generated from pret/pokeplatinum src/string_gf.c.
 * Upstream revision: 79f40c44924565dc1e88a498db9728f633dabe01.
 * Only MessageBank's original managed-string dependency closure is included.
 */
#include <nitro.h>
#include <string.h>

#include "string_gf.h"
#include "constants/charcode.h"
#include "heap.h"

#define SIZEOF_STRING_HEADER (sizeof(String) - sizeof(charcode_t))
#define STRING_MAGIC_NUMBER  (0xB6F8D2EC)

#if defined(__clang__)
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wsign-compare"
#elif defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wsign-compare"
#endif

"#,
    );

    for signature in [
        "static inline void String_Check(const String *string)",
        "String *String_Init(u32 size, u32 heapID)",
        "void String_Free(String *string)",
        "void String_Clear(String *string)",
        "void String_CopyNumChars(String *dst, const charcode_t *src, u32 num)",
    ] {
        generated.push_str(&extract_c_function(&source, signature)?);
        generated.push_str("\n\n");
    }

    generated.push_str(
        r#"
int Arkeon_Pokeplatinum_StringStorageProbe(void)
{
    const charcode_t source[4] = {0x0041, 0x0042, CHAR_EOS, 0x0043};
    String *string = String_Init(4, 7);
    int valid;

    if (string == NULL) {
        return 0;
    }

    valid = string->integrity == STRING_MAGIC_NUMBER
        && string->maxSize == 4
        && string->size == 0
        && string->data[0] == CHAR_EOS;

    if (valid) {
        String_CopyNumChars(string, source, 4);
        valid = string->size == 2
            && string->data[0] == 0x0041
            && string->data[1] == 0x0042
            && string->data[2] == CHAR_EOS;
    }

    if (valid) {
        String_Clear(string);
        valid = string->size == 0 && string->data[0] == CHAR_EOS;
    }

    String_Free(string);
    return valid ? 1 : 0;
}
"#,
    );

    generated.push_str(
        r#"
#if defined(__clang__)
#pragma clang diagnostic pop
#elif defined(__GNUC__)
#pragma GCC diagnostic pop
#endif
"#,
    );

    let generated_path = out_dir.join("platinum_string_upstream.c");
    fs::write(&generated_path, generated)
        .map_err(|error| format!("não foi possível gerar String_* original: {error}"))?;
    println!("cargo:rerun-if-changed={}", generated_path.display());
    Ok(generated_path)
}

/// Compila os entrypoints originais de PCBoxes sobre BoxPokemon/MessageLoader
/// já presentes no arquivo nativo. A unidade só é puxada pelo linker quando
/// o runtime ou o harness de integração chama seu wrapper.
fn write_upstream_pc_boxes_init_unit(
    source_path: &Path,
    out_dir: &Path,
) -> Result<PathBuf, String> {
    let source = fs::read_to_string(source_path)
        .map_err(|error| format!("não foi possível ler {}: {error}", source_path.display()))?;
    if source.len() > 256 * 1024 {
        return Err("pc_boxes.c excede o limite de extração".to_owned());
    }
    println!("cargo:rerun-if-changed={}", source_path.display());
    let upstream_root = source_path
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| "source pc_boxes.c não possui raiz do upstream".to_owned())?;
    let text_banks_path = upstream_root.join("generated/text_banks.txt");
    let text_banks = fs::read_to_string(&text_banks_path).map_err(|error| {
        format!(
            "não foi possível ler {}: {error}",
            text_banks_path.display()
        )
    })?;
    if text_banks.len() > 64 * 1024 {
        return Err("generated/text_banks.txt excede o limite de tamanho".to_owned());
    }
    println!("cargo:rerun-if-changed={}", text_banks_path.display());
    let storage_text_bank_id = text_banks
        .lines()
        .filter_map(|line| line.split('#').next())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .position(|name| name == "TEXT_BANK_POKEMON_STORAGE_SYSTEM")
        .ok_or_else(|| "TEXT_BANK_POKEMON_STORAGE_SYSTEM ausente no upstream".to_owned())?;

    let mut generated = format!(
        r#"/* Generated from pret/pokeplatinum src/pc_boxes.c.
 * Upstream revision: 79f40c44924565dc1e88a498db9728f633dabe01.
 * PCBoxes_Init and PCBoxes_InitInternal retain their original function bodies.
 */
#include <nitro.h>
#include <stddef.h>
#include <string.h>

#define ARKEON_TEXT_BANK_POKEMON_STORAGE_SYSTEM_ID {storage_text_bank_id}

#include "constants/heap.h"
#include "constants/narc.h"
#include "pc_boxes.h"
#include "message.h"
#include "pokemon.h"
#include "savedata.h"
#include "real_text_banks/res/text/bank/pokemon_storage_system.h"

"#
    );

    generated.push_str(&extract_c_function(
        &source,
        "static void PCBoxes_InitInternal(PCBoxes *pcBoxes)",
    )?);
    generated.push_str("\n\n");
    generated.push_str(&extract_c_function(
        &source,
        "void PCBoxes_Init(PCBoxes *pcBoxes)",
    )?);
    generated.push_str(
        r#"

u32 Arkeon_PCBoxes_Init_SizeOf(void)
{
    return (u32)sizeof(PCBoxes);
}

u32 Arkeon_PCBoxes_Init_AlignOf(void)
{
    return (u32)_Alignof(PCBoxes);
}

u32 Arkeon_PCBoxes_StorageTextBankId(void)
{
    return (u32)ARKEON_TEXT_BANK_POKEMON_STORAGE_SYSTEM_ID;
}

void Arkeon_PCBoxes_Init_Run(void *storage)
{
    PCBoxes_Init((PCBoxes *)storage);
}

/* The expected names are supplied by the synthetic MessageBank fixture.
 * Every BoxPokemon is compared with the result of the original initializer,
 * avoiding assumptions about the encrypted zero-state byte pattern.
 */
int Arkeon_PCBoxes_Init_Validate(
    const void *storage,
    const charcode_t expectedNames[MAX_PC_BOXES][PC_BOX_NAME_BUFFER_LEN])
{
    const PCBoxes *pcBoxes = (const PCBoxes *)storage;
    BoxPokemon expectedBoxPokemon;
    u32 boxID;
    u32 monID;

    if (pcBoxes == NULL || expectedNames == NULL
        || pcBoxes->currentBoxID != 0
        || pcBoxes->unlockedWallpapers != 0) {
        return 0;
    }

    BoxPokemon_Init(&expectedBoxPokemon);
    for (boxID = 0; boxID < MAX_PC_BOXES; boxID++) {
        if (pcBoxes->wallpapers[boxID] != boxID % MAX_DEFAULT_WALLPAPERS
            || memcmp(pcBoxes->names[boxID], expectedNames[boxID],
                      sizeof(pcBoxes->names[boxID])) != 0) {
            return 0;
        }
        for (monID = 0; monID < MAX_MONS_PER_BOX; monID++) {
            if (memcmp(&pcBoxes->boxMons[boxID][monID], &expectedBoxPokemon,
                       sizeof(expectedBoxPokemon)) != 0) {
                return 0;
            }
        }
    }
    return 1;
}
"#,
    );

    let generated_path = out_dir.join("platinum_pc_boxes_init.c");
    fs::write(&generated_path, generated)
        .map_err(|error| format!("não foi possível gerar PCBoxes_Init original: {error}"))?;
    println!("cargo:rerun-if-changed={}", generated_path.display());
    Ok(generated_path)
}

/// Produz um relatório de closure nativa do overlay game_opening (ID 77).
///
/// O linker parcial parte dos templates originais de Title Screen e Opening
/// Cutscene, percorre membros dos arquivos estáticos C desta crate e preserva
/// referências externas não resolvidas. Não cria executável, não define stubs
/// e não registra o overlay. O resultado é apenas um inventário de símbolos
/// para orientar a implementação real dos serviços faltantes.
fn audit_game_opening_link_closure(out_dir: &Path) {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return;
    }

    let mut archives: Vec<PathBuf> = match fs::read_dir(out_dir) {
        Ok(entries) => entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "a"))
            .collect(),
        Err(error) => {
            println!(
                "cargo:warning=game_opening link audit ignorada: não foi possível listar OUT_DIR: {error}"
            );
            return;
        }
    };

    // O crate Platinum depende diretamente de arkeon-ds-sdk-compat. Sua
    // biblioteca C é um provider real de MI/FX/MTX, mas fica no OUT_DIR do
    // crate dependente e não deve ser contado como indefinido da closure.
    let mut dependency_archives = 0usize;
    // OUT_DIR is <target>/<profile>/build/<package-hash>/out. The build
    // directory is therefore two parents above OUT_DIR's parent; walking
    // from the profile directory and appending "build" would skip every
    // dependency archive and silently make the audit less complete.
    let dependency_entries = out_dir
        .parent()
        .and_then(Path::parent)
        .and_then(|dependency_build_root| fs::read_dir(dependency_build_root).ok());
    if let Some(entries) = dependency_entries {
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name();
            if !name
                .to_str()
                .is_some_and(|value| value.starts_with("arkeon-ds-sdk-compat-"))
            {
                continue;
            }

            let dependency_out = entry.path().join("out");
            let Ok(outputs) = fs::read_dir(dependency_out) else {
                continue;
            };
            for output in outputs.filter_map(Result::ok) {
                let archive = output.path();
                if archive
                    .extension()
                    .is_some_and(|extension| extension == "a")
                {
                    archives.push(archive);
                    dependency_archives += 1;
                }
            }
        }
    }
    archives.sort();
    archives.dedup();

    if archives.is_empty() {
        println!(
            "cargo:warning=game_opening link audit ignorada: nenhum arquivo estático C em OUT_DIR"
        );
        return;
    }

    let partial_object = out_dir.join("game_opening_link_closure.o");
    let mut linker = Command::new("ld");
    linker
        .arg("-r")
        .arg("--gc-sections")
        .arg("--undefined=gTitleScreenAppTemplate")
        .arg("--undefined=gOpeningCutsceneAppTemplate")
        .arg("--start-group");
    for archive in &archives {
        linker.arg(archive);
    }
    linker.arg("--end-group").arg("-o").arg(&partial_object);

    let link_output = match linker.output() {
        Ok(output) => output,
        Err(error) => {
            println!(
                "cargo:warning=game_opening link audit ignorada: não foi possível executar ld: {error}"
            );
            return;
        }
    };
    if !link_output.status.success() {
        let stderr = String::from_utf8_lossy(&link_output.stderr);
        let detail = stderr.lines().take(8).collect::<Vec<_>>().join(" | ");
        println!(
            "cargo:warning=game_opening link audit não pôde produzir objeto parcial: {detail}"
        );
        return;
    }

    let nm_output = match Command::new("nm")
        .arg("--undefined-only")
        .arg(&partial_object)
        .output()
    {
        Ok(output) => output,
        Err(error) => {
            println!(
                "cargo:warning=game_opening link audit ignorada: não foi possível executar nm: {error}"
            );
            return;
        }
    };
    if !nm_output.status.success() {
        let stderr = String::from_utf8_lossy(&nm_output.stderr);
        let detail = stderr.lines().take(5).collect::<Vec<_>>().join(" | ");
        println!("cargo:warning=game_opening link audit: nm falhou: {detail}");
        return;
    }

    let mut unresolved = BTreeSet::new();
    for line in String::from_utf8_lossy(&nm_output.stdout).lines() {
        if let Some(symbol) = line.split_whitespace().last() {
            unresolved.insert(symbol.to_owned());
        }
    }

    let report_path = out_dir.join("game_opening_undefined_symbols.txt");
    let mut report = String::from(
        "Arkeon game_opening (overlay 77) partial-link symbol audit\n\
         Roots: gTitleScreenAppTemplate, gOpeningCutsceneAppTemplate\n\
         Scope: this crate C archives plus discovered arkeon-ds-sdk-compat C archives; other Rust/workspace providers are not resolved here.\n\
         This is not proof of a complete link or executable overlay.\n\n",
    );
    for symbol in &unresolved {
        report.push_str(symbol);
        report.push('\n');
    }
    if let Err(error) = fs::write(&report_path, report) {
        println!(
            "cargo:warning=game_opening link audit: não foi possível gravar relatório: {error}"
        );
    }

    let preview = unresolved
        .iter()
        .take(64)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    let remaining = unresolved.len().saturating_sub(64);
    println!(
        "cargo:warning=game_opening partial-link audit: {} símbolos indefinidos após resolver arquivos C locais e {} arquivos C de arkeon-ds-sdk-compat; relatório: {}",
        unresolved.len(),
        dependency_archives,
        report_path.display()
    );
    if !preview.is_empty() {
        println!(
            "cargo:warning=game_opening unresolved preview: {preview}{}",
            if remaining == 0 {
                String::new()
            } else {
                format!(", ... +{remaining}")
            }
        );
    }
    if !unresolved.is_empty() {
        let full_list = unresolved.iter().cloned().collect::<Vec<_>>().join(", ");
        println!("cargo:warning=game_opening unresolved symbols (C archives only): {full_list}");
    }
}

fn write_easy3d_host_source(upstream_source_dir: &Path, out_dir: &Path) -> Result<PathBuf, String> {
    let source_path = upstream_source_dir.join("easy3d.c");
    let source = fs::read_to_string(&source_path).map_err(|error| {
        format!(
            "easy3d.c upstream não pôde ser lido em {}: {error}",
            source_path.display()
        )
    })?;
    if source.len() > 1024 * 1024 {
        return Err("easy3d.c upstream excede o limite de preparação host".to_owned());
    }

    // The decompilation preserves an intentionally ignored bind result in a
    // named local. Mark that value explicitly unused rather than weakening
    // -Werror for the entire Platinum translation unit.
    const BIND_RESULT: &str = "BOOL v1 = NNS_G3dBindMdlSet(modelSet, texture);";
    if source.matches(BIND_RESULT).count() != 1 {
        return Err(
            "easy3d.c mudou a declaração do resultado de NNS_G3dBindMdlSet; revisar adaptação host"
                .to_owned(),
        );
    }
    let host_source = source.replacen(
        BIND_RESULT,
        "BOOL v1 = NNS_G3dBindMdlSet(modelSet, texture);\n        (void)v1;",
        1,
    );

    fs::create_dir_all(out_dir)
        .map_err(|error| format!("não foi possível criar {}: {error}", out_dir.display()))?;
    let output_path = out_dir.join("easy3d_host.c");
    fs::write(&output_path, host_source)
        .map_err(|error| format!("cópia host de easy3d.c não pôde ser gerada: {error}"))?;
    Ok(output_path)
}

fn write_graphics_host_source(
    upstream_source_dir: &Path,
    out_dir: &Path,
) -> Result<PathBuf, String> {
    let source_path = upstream_source_dir.join("graphics.c");
    let source = fs::read_to_string(&source_path).map_err(|error| {
        format!(
            "graphics.c upstream não pôde ser lido em {}: {error}",
            source_path.display()
        )
    })?;
    if source.len() > 2 * 1024 * 1024 {
        return Err("graphics.c upstream excede o limite de preparação host".to_owned());
    }

    // The upstream code casts its host pointer through u32. On a 64-bit host
    // that truncates the pointer before adding the source palette offset. Keep
    // the original resource unchanged and use uintptr_t for the adjusted view.
    const PALETTE_OFFSET: &str = "if (NNS_G2dGetUnpackedPaletteData(nclrBuffer, &palette)) {\n            palette->pRawData = (void *)((u32)palette->pRawData + srcOffset);\n\n            if (size == 0) {\n                size = palette->szByte - srcOffset;\n            }";
    const PALETTE_OFFSET_HOST: &str = "if (NNS_G2dGetUnpackedPaletteData(nclrBuffer, &palette)) {\n            if (srcOffset > palette->szByte) {\n                Heap_Free(nclrBuffer);\n                return;\n            }\n            if (size == 0) {\n                size = palette->szByte - srcOffset;\n            }\n            if (size > palette->szByte - srcOffset) {\n                Heap_Free(nclrBuffer);\n                return;\n            }\n            palette->pRawData = (void *)((uintptr_t)palette->pRawData + (uintptr_t)srcOffset);";
    if source.matches(PALETTE_OFFSET).count() != 1 {
        return Err(
            "graphics.c mudou o cálculo do offset da paleta; revisar a adaptação de ponteiros host"
                .to_owned(),
        );
    }
    let mut host_source = source.replacen(PALETTE_OFFSET, PALETTE_OFFSET_HOST, 1);

    // The original function-pointer table is indexed by an enum. Refuse an
    // invalid caller value before indexing it, and still release the NCLR.
    const PALETTE_FUNCTION: &str = "static void LoadPaletteWithSrcOffset(void *nclrBuffer, enum PaletteLoadLocation loadLocation, u32 srcOffset, u32 offset, u32 size)\n{\n    if (nclrBuffer != NULL) {";
    const PALETTE_FUNCTION_HOST: &str = "static void LoadPaletteWithSrcOffset(void *nclrBuffer, enum PaletteLoadLocation loadLocation, u32 srcOffset, u32 offset, u32 size)\n{\n    if (nclrBuffer != NULL) {\n        if ((u32)loadLocation >= (u32)(sizeof(sPaletteLoadFuncs) / sizeof(sPaletteLoadFuncs[0]))) {\n            Heap_Free(nclrBuffer);\n            return;\n        }";
    if host_source.matches(PALETTE_FUNCTION).count() != 1 {
        return Err("graphics.c mudou o ponto de validação de PaletteLoadLocation".to_owned());
    }
    host_source = host_source.replacen(PALETTE_FUNCTION, PALETTE_FUNCTION_HOST, 1);

    const OBJECT_FUNCTION: &str = "static u32 LoadObjectTiles(void *ncgrBuffer, enum DSScreen display, u32 offset, u32 size)\n{\n\n    if (ncgrBuffer != NULL) {";
    const OBJECT_FUNCTION_HOST: &str = "static u32 LoadObjectTiles(void *ncgrBuffer, enum DSScreen display, u32 offset, u32 size)\n{\n\n    if (ncgrBuffer != NULL) {\n        if ((u32)display >= (u32)(sizeof(sDisplayObjectLoadFunc) / sizeof(sDisplayObjectLoadFunc[0]))) {\n            Heap_Free(ncgrBuffer);\n            return 0;\n        }";
    if host_source.matches(OBJECT_FUNCTION).count() != 1 {
        return Err("graphics.c mudou o ponto de validação de DSScreen".to_owned());
    }
    host_source = host_source.replacen(OBJECT_FUNCTION, OBJECT_FUNCTION_HOST, 1);

    // Guard the ImageMappingLayout function tables and refuse unsupported
    // 3D/BG-combined VRAM targets rather than dispatching an invalid transfer.
    const IMAGE_MAPPING_FUNCTION: &str = "static u32 LoadImageMapping(void *ncgrBuffer, enum ImageMappingLayout layout, u32 size, NNS_G2D_VRAM_TYPE vramType, u32 baseAddr, NNSG2dImageProxy *imageProxy)\\n{\\n    u32 result = 0;\\n\\n    if (ncgrBuffer != NULL) {";
    const IMAGE_MAPPING_FUNCTION_HOST: &str = "static u32 LoadImageMapping(void *ncgrBuffer, enum ImageMappingLayout layout, u32 size, NNS_G2D_VRAM_TYPE vramType, u32 baseAddr, NNSG2dImageProxy *imageProxy)\\n{\\n    u32 result = 0;\\n\\n    if (ncgrBuffer != NULL) {\\n        if ((u32)layout >= (u32)(sizeof(sImageLayoutLoadFuncs) / sizeof(sImageLayoutLoadFuncs[0]))) {\\n            Heap_Free(ncgrBuffer);\\n            return 0;\\n        }";
    if host_source.matches(IMAGE_MAPPING_FUNCTION).count() != 1 {
        return Err("graphics.c mudou a função LoadImageMapping".to_owned());
    }
    host_source = host_source.replacen(IMAGE_MAPPING_FUNCTION, IMAGE_MAPPING_FUNCTION_HOST, 1);

    const IMAGE_MAPPING_MODE_FUNCTION: &str = "static void LoadImageMappingAndSetVramMode(void *ncgrBuffer, enum ImageMappingLayout layout, u32 size, NNS_G2D_VRAM_TYPE vramType, u32 baseAddr, NNSG2dImageProxy *imageProxy)\\n{\\n    if (ncgrBuffer != NULL) {";
    const IMAGE_MAPPING_MODE_FUNCTION_HOST: &str = "static void LoadImageMappingAndSetVramMode(void *ncgrBuffer, enum ImageMappingLayout layout, u32 size, NNS_G2D_VRAM_TYPE vramType, u32 baseAddr, NNSG2dImageProxy *imageProxy)\\n{\\n    if (ncgrBuffer != NULL) {\\n        if ((u32)layout >= (u32)(sizeof(sImageLayoutLoadFuncs2) / sizeof(sImageLayoutLoadFuncs2[0]))) {\\n            Heap_Free(ncgrBuffer);\\n            return;\\n        }";
    if host_source.matches(IMAGE_MAPPING_MODE_FUNCTION).count() != 1 {
        return Err("graphics.c mudou a função LoadImageMappingAndSetVramMode".to_owned());
    }
    host_source = host_source.replacen(
        IMAGE_MAPPING_MODE_FUNCTION,
        IMAGE_MAPPING_MODE_FUNCTION_HOST,
        1,
    );

    const VRAM_SWITCH: &str = "            case NNS_G2D_VRAM_TYPE_2DSUB:\\n                tiles->mappingType = GXS_GetOBJVRamModeChar();\\n                break;\\n            }\\n\\n            sImageLayoutLoadFuncs2[layout](tiles, baseAddr, vramType, imageProxy);";
    const VRAM_SWITCH_HOST: &str = "            case NNS_G2D_VRAM_TYPE_2DSUB:\\n                tiles->mappingType = GXS_GetOBJVRamModeChar();\\n                break;\\n            default:\\n                tiles = NULL;\\n                break;\\n            }\\n\\n            if (tiles != NULL) {\\n                sImageLayoutLoadFuncs2[layout](tiles, baseAddr, vramType, imageProxy);\\n            }";
    if host_source.matches(VRAM_SWITCH).count() != 1 {
        return Err("graphics.c mudou os casos de VRAM em LoadImageMappingAndSetVramMode".to_owned());
    }
    host_source = host_source.replacen(VRAM_SWITCH, VRAM_SWITCH_HOST, 1);

    // Avoid leaking the compressed member if allocating its decoded buffer fails.
    let old_failure = "            if (uncompBuf) {\n                MI_UncompressLZ8(data, uncompBuf);\n                Heap_Free(data);\n            }\n\n            data = uncompBuf;";
    let new_failure = "            if (uncompBuf) {\n                MI_UncompressLZ8(data, uncompBuf);\n            }\n            Heap_Free(data);\n            data = uncompBuf;";
    let occurrences = host_source.matches(old_failure).count();
    if occurrences != 3 {
        return Err(format!(
            "graphics.c tem {occurrences} blocos de descompressão esperados; revisar o contrato host"
        ));
    }
    host_source = host_source.replace(old_failure, new_failure);

    fs::create_dir_all(out_dir)
        .map_err(|error| format!("não foi possível criar {}: {error}", out_dir.display()))?;
    let output_path = out_dir.join("graphics_host.c");
    fs::write(&output_path, host_source)
        .map_err(|error| format!("cópia host de graphics.c não pôde ser gerada: {error}"))?;
    Ok(output_path)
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
        upstream_root.join("generated/fade_types.txt"),
        upstream_root.join("generated/vars_flags.txt"),
        upstream_root.join("generated/pokemon_data_params.txt"),
        upstream_root.join("generated/species.txt"),
        upstream_root.join("generated/seals.txt"),
        upstream_root.join("generated/pokemon_stats.txt"),
        upstream_root.join("generated/pokemon_types.txt"),
        upstream_root.join("generated/species_data_params.txt"),
        upstream_root.join("generated/move_attributes.txt"),
        upstream_root.join("generated/move_classes.txt"),
        upstream_root.join("generated/moves.txt"),
        upstream_root.join("generated/items.txt"),
        upstream_root.join("generated/poketch_apps.txt"),
        upstream_root.join("generated/backdrops.txt"),
        upstream_root.join("generated/trainer_classes.txt"),
        upstream_root.join("generated/pokemon_sprite_attributes.txt"),
        upstream_root.join("generated/pokemon_contest_types.txt"),
        upstream_root.join("generated/goods.txt"),
        upstream_root.join("generated/sphere_types.txt"),
        upstream_root.join("generated/traps.txt"),
        upstream_root.join("generated/pokemon_contest_ranks.txt"),
        upstream_root.join("generated/item_ai_categories.txt"),
        upstream_root.join("generated/item_battle_categories.txt"),
        upstream_root.join("generated/item_hold_effects.txt"),
        upstream_root.join("generated/object_events_gfx.txt"),
        upstream_root.join("generated/move_flags.txt"),
        upstream_root.join("generated/move_ranges.txt"),
        upstream_root.join("generated/evolution_methods.txt"),
        upstream_root.join("generated/time_of_day.txt"),
        upstream_root.join("generated/abilities.txt"),
        upstream_root.join("generated/genders.txt"),
        upstream_root.join("generated/badges.txt"),
        upstream_root.join("generated/text_banks.txt"),
        upstream_root.join("generated/movement_actions.txt"),
        upstream_root.join("generated/berry_growth_stages.txt"),
        upstream_root.join("generated/roaming_slots.txt"),
        upstream_root.join("generated/battle_actions.txt"),
        upstream_root.join("generated/battle_boot_states.txt"),
        upstream_root.join("generated/battle_context_params.txt"),
        upstream_root.join("generated/battle_message_tags.txt"),
        upstream_root.join("generated/battle_mon_params.txt"),
        upstream_root.join("generated/battle_move_subscript_ptrs.txt"),
        upstream_root.join("generated/battle_side_effect_types.txt"),
        upstream_root.join("generated/battle_stats.txt"),
        upstream_root.join("generated/battle_sub_animations.txt"),
        upstream_root.join("generated/battle_terrains.txt"),
        upstream_root.join("generated/move_battle_effects.txt"),
        upstream_source_dir.join("vars_flags.c"),
        upstream_source_dir.join("system_vars.c"),
        upstream_include_dir.join("vars_flags.h"),
        upstream_include_dir.join("system_vars.h"),
        upstream_include_dir.join("constants/savedata/vars_flags.h"),
        upstream_source_dir.join("coins.c"),
        upstream_source_dir.join("party.c"),
        upstream_source_dir.join("savedata.c"),
        upstream_source_dir.join("savedata/save_table.c"),
        upstream_source_dir.join("hall_of_fame_entries.c"),
        upstream_source_dir.join("battle_hall_win_records.c"),
        upstream_source_dir.join("unk_0202F1D4.c"),
        upstream_include_dir.join("constants/savedata/save_table.h"),
        upstream_include_dir.join("hall_of_fame_entries.h"),
        upstream_include_dir.join("battle_hall_win_records.h"),
        upstream_include_dir.join("unk_0202F1D4.h"),
        upstream_include_dir.join("struct_defs/battle_recording.h"),
        upstream_include_dir.join("savedata/save_table.h"),
        upstream_source_dir.join("pokemon.c"),
        upstream_source_dir.join("unk_0202E2CC.c"),
        upstream_source_dir.join("tv_segment.c"),
        upstream_source_dir.join("math_util.c"),
        upstream_source_dir.join("main.c"),
        upstream_source_dir.join("camera.c"),
        upstream_source_dir.join("easy3d.c"),
        upstream_source_dir.join("easy3d_object.c"),
        upstream_source_dir.join("vram_transfer.c"),
        upstream_include_dir.join("vram_transfer.h"),
        upstream_source_dir.join("char_transfer.c"),
        upstream_include_dir.join("char_transfer.h"),
        upstream_source_dir.join("pltt_transfer.c"),
        upstream_include_dir.join("pltt_transfer.h"),
        upstream_source_dir.join("cell_transfer.c"),
        upstream_include_dir.join("cell_transfer.h"),
        upstream_source_dir.join("render_oam.c"),
        upstream_include_dir.join("render_oam.h"),
        upstream_source_dir.join("render_view.c"),
        upstream_include_dir.join("render_view.h"),
        upstream_source_dir.join("gx_layers.c"),
        upstream_source_dir.join("bg_window.c"),
        upstream_source_dir.join("graphics.c"),
        upstream_include_dir.join("graphics.h"),
        upstream_include_dir.join("bg_window.h"),
        upstream_include_dir.join("heap.h"),
        upstream_include_dir.join("gx_layers.h"),
        upstream_include_dir.join("camera.h"),
        upstream_include_dir.join("constants/graphics.h"),
        upstream_source_dir.join("applications/title_screen.c"),
        upstream_root.join("res/graphics/title_screen/titledemo.order"),
        upstream_root.join("res/text/title_screen.json"),
        upstream_source_dir.join("game_opening/ov77_021D25B0.c"),
        upstream_source_dir.join("game_opening/ov77_021D54B0.c"),
        upstream_source_dir.join("game_opening/ov77_021D6670.c"),
        upstream_source_dir.join("game_opening/ov77_021D6C70.c"),
        upstream_root.join("lib/spl/include/spl.h"),
        upstream_root.join("lib/spl/include/spl_manager.h"),
        upstream_root.join("lib/spl/include/spl_emitter.h"),
        upstream_root.join("lib/spl/include/spl_particle.h"),
        upstream_root.join("lib/spl/include/spl_resource.h"),
        upstream_root.join("lib/spl/include/spl_texture.h"),
        upstream_root.join("lib/spl/include/spl_behavior.h"),
        upstream_root.join("lib/spl/include/spl_random.h"),
        upstream_root.join("lib/spl/include/spl_list.h"),
        upstream_root.join("lib/spl/include/spl_internal.h"),
        upstream_source_dir.join("system.c"),
        upstream_source_dir.join("narc.c"),
        upstream_source_dir.join("message.c"),
        upstream_source_dir.join("string_gf.c"),
        upstream_include_dir.join("message.h"),
        upstream_include_dir.join("narc.h"),
        upstream_include_dir.join("constants/narc.h"),
        upstream_source_dir.join("field_overworld_state.c"),
        upstream_source_dir.join("overworld_map_history.c"),
        upstream_source_dir.join("player_avatar.c"),
        upstream_source_dir.join("spawn_locations.c"),
        upstream_include_dir.join("math_util.h"),
        upstream_include_dir.join("main.h"),
        upstream_include_dir.join("system.h"),
        upstream_include_dir.join("easy3d.h"),
        upstream_include_dir.join("party.h"),
        upstream_include_dir.join("struct_defs/pokemon.h"),
        upstream_include_dir.join("struct_defs/seal_case.h"),
        upstream_include_dir.join("constants/pokemon.h"),
        upstream_include_dir.join("constants/moves.h"),
        upstream_include_dir.join("constants/ball_capsule.h"),
        upstream_include_dir.join("mail.h"),
        upstream_include_dir.join("easy_chat_sentence.h"),
        upstream_include_dir.join("coins.h"),
        upstream_include_dir.join("save_player.h"),
        upstream_include_dir.join("game_options.h"),
        upstream_include_dir.join("play_time.h"),
        upstream_source_dir.join("play_time.c"),
        upstream_source_dir.join("play_time_manager.c"),
        upstream_source_dir.join("brightness_controller.c"),
        upstream_source_dir.join("screen_fade.c"),
        upstream_source_dir.join("screen_fade_funcs.c"),
        upstream_source_dir.join("hardware_window.c"),
        upstream_include_dir.join("hardware_window.h"),
        upstream_include_dir.join("play_time_manager.h"),
        upstream_include_dir.join("brightness_controller.h"),
        upstream_include_dir.join("screen_fade.h"),
        upstream_include_dir.join("screen_fade_funcs.h"),
        upstream_include_dir.join("savedata.h"),
        upstream_include_dir.join("savedata_misc.h"),
        upstream_include_dir.join("constants/tv_broadcast.h"),
        upstream_include_dir.join("struct_defs/tv.h"),
        upstream_include_dir.join("field/field_system.h"),
        upstream_include_dir.join("struct_defs/struct_0202E7E4.h"),
        upstream_include_dir.join("struct_defs/struct_0202E7F0.h"),
        upstream_include_dir.join("struct_defs/struct_0202E7FC.h"),
        upstream_include_dir.join("struct_defs/struct_0202E808.h"),
        upstream_include_dir.join("struct_defs/struct_0202E810.h"),
        upstream_include_dir.join("struct_defs/struct_0202E81C.h"),
        upstream_include_dir.join("struct_defs/struct_0202E828.h"),
        upstream_include_dir.join("struct_defs/struct_0202E834.h"),
        upstream_include_dir.join("struct_defs/tv_segment_contest_hall_showcased_pokemon.h"),
        upstream_include_dir.join("charcode.h"),
        upstream_include_dir.join("constants/heap.h"),
        upstream_include_dir.join("constants/game_options.h"),
        upstream_include_dir.join("constants/savedata/save_table.h"),
        upstream_include_dir.join("constants/savedata/savedata.h"),
        upstream_include_dir.join("trainer_info.h"),
        upstream_include_dir.join("constants/string.h"),
        upstream_include_dir.join("constants/charcode.h"),
        upstream_include_dir.join("chatot_cry.h"),
        upstream_include_dir.join("struct_defs/chatot_cry.h"),
        upstream_include_dir.join("global_trade.h"),
        upstream_include_dir.join("pokemon.h"),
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

    validate_platinum_native_entry_sources(
        &upstream_source_dir.join("main.c"),
        &upstream_source_dir.join("system.c"),
    )
    .unwrap_or_else(|error| panic!("auditoria da entrada nativa Platinum falhou: {error}"));
    println!(
        "cargo:warning=preflight da ordem de main.c/system.c aprovado; esta verificação não executa nenhuma rotina do jogo."
    );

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

    let generated_vars_path = upstream_root.join("generated/vars_flags.txt");
    let vars_flags_header_path = upstream_include_dir.join("vars_flags.h");
    let out_dir =
        PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR deve estar definido pelo Cargo"));

    let _easy3d_host_source = write_easy3d_host_source(&upstream_source_dir, &out_dir)
        .unwrap_or_else(|error| panic!("adaptação host Easy3D falhou: {error}"));

    write_platinum_overlay_id_header(&catalog_path, &out_dir).unwrap_or_else(|error| {
        panic!("IDs FSOverlayID de Platinum não puderam ser gerados: {error}")
    });

    let upstream_system_source_path = upstream_source_dir.join("system.c");
    let upstream_system_source = fs::read_to_string(&upstream_system_source_path)
        .unwrap_or_else(|error| panic!("system.c upstream não pôde ser lido: {error}"));
    if upstream_system_source.len() > 2 * 1024 * 1024 {
        panic!("system.c upstream excede o limite de preparação da unidade host");
    }
    let system_global_definition = "System gSystem;";
    if upstream_system_source
        .split(system_global_definition)
        .count()
        != 2
    {
        panic!("system.c deve conter exatamente uma definição global de System gSystem");
    }
    let system_without_global = upstream_system_source.replacen(
        system_global_definition,
        "extern System gSystem; /* storage isolated in system_global_upstream.c */",
        1,
    );
    let print_manager_init = "gSystem.printTaskMgr = SysTaskManager_Init(PRINT_TASK_MAX, OS_AllocFromMainArenaLo(SysTaskManager_GetRequiredSize(PRINT_TASK_MAX), 4));";
    if system_without_global.matches(print_manager_init).count() != 1 {
        panic!("system.c deve conter exatamente uma inicialização do print SysTaskManager");
    }
    let system_with_task_manager_binding = system_without_global.replacen(
        print_manager_init,
        "gSystem.printTaskMgr = SysTaskManager_Init(PRINT_TASK_MAX, OS_AllocFromMainArenaLo(SysTaskManager_GetRequiredSize(PRINT_TASK_MAX), 4));\n    Arkeon_Pokeplatinum_RequireSysTaskManagerBinding();",
        1,
    );
    if !system_with_task_manager_binding
        .contains("Arkeon_Pokeplatinum_RequireSysTaskManagerBinding();")
    {
        panic!("hook de binding dos SysTaskManagers não foi inserido em InitSystem");
    }
    fs::write(
        out_dir.join("system_without_global.c"),
        system_with_task_manager_binding,
    )
    .unwrap_or_else(|error| {
        panic!("system.c sem storage e com binding não pôde ser gerado: {error}")
    });
    write_size_contest_save_layout(&generated_vars_path, &vars_flags_header_path, &out_dir)
        .unwrap_or_else(|error| {
            panic!("layout VarsFlags do concurso não pôde ser gerado: {error}")
        });
    write_size_contest_pokemon_data_params(
        &upstream_root.join("generated/pokemon_data_params.txt"),
        &out_dir,
    )
    .unwrap_or_else(|error| panic!("parâmetros PokemonDataParam não puderam ser gerados: {error}"));
    write_poketch_apps_header(&upstream_root.join("generated/poketch_apps.txt"), &out_dir)
        .unwrap_or_else(|error| panic!("enum PoketchAppID upstream não pôde ser gerado: {error}"));
    write_c_enum_header(
        &upstream_root.join("generated/backdrops.txt"),
        &out_dir,
        "backdrops.h",
        "Backdrop",
        "ARKEON_GENERATED_BACKDROPS_H",
    )
    .unwrap_or_else(|error| panic!("enum Backdrop upstream não pôde ser gerado: {error}"));
    write_c_enum_header(
        &upstream_root.join("generated/trainer_classes.txt"),
        &out_dir,
        "trainer_classes.h",
        "TrainerClass",
        "ARKEON_GENERATED_TRAINER_CLASSES_H",
    )
    .unwrap_or_else(|error| panic!("enum TrainerClass upstream não pôde ser gerado: {error}"));
    write_c_enum_header(
        &upstream_root.join("generated/pokemon_sprite_attributes.txt"),
        &out_dir,
        "pokemon_sprite_attributes.h",
        "PokemonSpriteAttribute",
        "ARKEON_GENERATED_POKEMON_SPRITE_ATTRIBUTES_H",
    )
    .unwrap_or_else(|error| {
        panic!("enum PokemonSpriteAttribute upstream não pôde ser gerado: {error}")
    });
    write_c_enum_header(
        &upstream_root.join("generated/items.txt"),
        &out_dir,
        "items.h",
        "Item",
        "ARKEON_GENERATED_ITEMS_H",
    )
    .unwrap_or_else(|error| panic!("enum C de itens upstream não pôde ser gerado: {error}"));
    write_upstream_party_accessors(&upstream_source_dir.join("party.c"), &out_dir).unwrap_or_else(
        |error| panic!("acessores Party upstream não puderam ser extraídos: {error}"),
    );
    write_upstream_save_data_party_accessors(
        &upstream_source_dir.join("party.c"),
        &upstream_source_dir.join("savedata.c"),
        &out_dir,
    )
    .unwrap_or_else(|error| {
        panic!("acessor SaveData/Party upstream não pôde ser extraído: {error}")
    });
    write_upstream_size_contest_box_accessors(
        &upstream_source_dir.join("pokemon.c"),
        &upstream_source_dir.join("math_util.c"),
        &upstream_include_dir.join("math_util.h"),
        &out_dir,
    )
    .unwrap_or_else(|error| panic!("acessor BoxPokemon upstream não pôde ser extraído: {error}"));
    write_upstream_tv_size_segment_accessor(
        &upstream_source_dir.join("unk_0202E2CC.c"),
        &upstream_source_dir.join("tv_segment.c"),
        &upstream_include_dir.join("field/field_system.h"),
        &out_dir,
    )
    .unwrap_or_else(|error| panic!("acessor TV Records upstream não pôde ser extraído: {error}"));
    write_upstream_save_table_size_probe(
        &upstream_source_dir.join("savedata/save_table.c"),
        &upstream_include_dir.join("constants/savedata/save_table.h"),
        &upstream_include_dir.join("savedata/save_table.h"),
        &upstream_source_dir,
        &out_dir,
    )
    .unwrap_or_else(|error| panic!("tamanhos reais da SaveTable não puderam ser medidos: {error}"));
    write_upstream_extra_save_table_size_probe(
        &upstream_source_dir.join("savedata/save_table.c"),
        &upstream_include_dir.join("constants/savedata/save_table.h"),
        &upstream_source_dir,
        &out_dir,
    )
    .unwrap_or_else(|error| {
        panic!("tamanhos reais da gExtraSaveTable não puderam ser medidos: {error}")
    });
    write_seal_id_header(&upstream_root.join("generated/seals.txt"), &out_dir)
        .unwrap_or_else(|error| panic!("enum SealID do upstream não pôde ser gerado: {error}"));
    write_c_enum_header(
        &upstream_root.join("generated/fade_types.txt"),
        &out_dir,
        "fade_types.h",
        "FadeType",
        "ARKEON_GENERATED_FADE_TYPES_H",
    )
    .unwrap_or_else(|error| panic!("enum FadeType upstream não pôde ser gerado: {error}"));
    write_c_enum_header(
        &upstream_root.join("generated/game_records.txt"),
        &out_dir,
        "game_records.h",
        "GameRecord",
        "ARKEON_GENERATED_GAME_RECORDS_H",
    )
    .unwrap_or_else(|error| panic!("enum GameRecord upstream não pôde ser gerado: {error}"));
    // `player_transitions` é do tipo `mask` em generated/meson.build: o item de
    // índice n vale (1 << n). O texto é convertido para valores explícitos e
    // passa pelo mesmo gerador validado dos demais enums.
    // Headers de banco de texto: apenas os IDs (ordem de `messages[].id` = índice
    // da mensagem). Texto não é lido nem embutido; só nomes simbólicos.
    // Ficam em `real_text_banks/` (include path só das unidades originais inteiras);
    // os shims vazios em `shims/res/text/bank` seguem valendo para as sondas antigas.
    {
        let text_dir = upstream_root.join("res/text");
        let bank_out = out_dir.join("real_text_banks/res/text/bank");
        fs::create_dir_all(&bank_out).expect("res/text/bank");
        println!("cargo:rerun-if-changed={}", text_dir.display());
        if let Ok(entries) = fs::read_dir(&text_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("json") {
                    continue;
                }
                let name = path.file_stem().and_then(|n| n.to_str()).unwrap_or("");
                if name.is_empty() {
                    continue;
                }
                let json = fs::read_to_string(&path).expect("text bank json");
                let ids: Vec<&str> = json
                    .lines()
                    .filter_map(|line| line.trim().strip_prefix("\"id\": \""))
                    .filter_map(|rest| rest.split('"').next())
                    .collect();
                let mut header = format!(
                    "#ifndef ARKEON_GENERATED_TEXT_BANK_{0}_H\n#define ARKEON_GENERATED_TEXT_BANK_{0}_H\nenum {{\n",
                    name.to_ascii_uppercase()
                );
                for (index, id) in ids.iter().enumerate() {
                    header.push_str(&format!("    {id} = {index},\n"));
                }
                header.push_str("};\n#endif\n");
                fs::write(bank_out.join(format!("{name}.h")), header).expect("bank header");
            }
        }
    }
    {
        let source_path = upstream_root.join("generated/player_transitions.txt");
        println!("cargo:rerun-if-changed={}", source_path.display());
        let source = fs::read_to_string(&source_path)
            .unwrap_or_else(|error| panic!("{}: {error}", source_path.display()));
        let mut masked = String::new();
        let mut bit = 0_u32;
        for line in source.lines() {
            let name = line.split('#').next().unwrap_or("").trim();
            if name.is_empty() {
                continue;
            }
            assert!(bit < 32, "player_transitions excede 32 bits");
            masked.push_str(&format!("{name} = {}\n", 1_u64 << bit));
            bit += 1;
        }
        let masked_path = out_dir.join("player_transitions_masked.txt");
        fs::write(&masked_path, masked).expect("player_transitions_masked.txt");
        write_c_enum_header(
            &masked_path,
            &out_dir,
            "player_transitions.h",
            "PlayerTransition",
            "ARKEON_GENERATED_PLAYER_TRANSITIONS_H",
        )
        .unwrap_or_else(|error| panic!("máscara PlayerTransition não pôde ser gerada: {error}"));
    }
    write_c_enum_header(
        &upstream_root.join("generated/species.txt"),
        &out_dir,
        "species.h",
        "Species",
        "ARKEON_GENERATED_SPECIES_H",
    )
    .unwrap_or_else(|error| panic!("enum C de espécies upstream não pôde ser gerado: {error}"));
    for (source, header, enum_name, guard) in [
        (
            "first_arrival_to_zones.txt",
            "first_arrival_to_zones.h",
            "FirstArrivalToZone",
            "ARKEON_GENERATED_FIRST_ARRIVAL_TO_ZONES_H",
        ),
        (
            "pokemon_contest_types.txt",
            "pokemon_contest_types.h",
            "PokemonContestType",
            "ARKEON_GENERATED_POKEMON_CONTEST_TYPES_H",
        ),
        (
            "villa_furniture_type.txt",
            "villa_furniture_type.h",
            "VillaFurnitureType",
            "ARKEON_GENERATED_VILLA_FURNITURE_TYPE_H",
        ),
    ] {
        let source_path = upstream_root.join("generated").join(source);
        println!("cargo:rerun-if-changed={}", source_path.display());
        write_c_enum_header(&source_path, &out_dir, header, enum_name, guard).unwrap_or_else(
            |error| panic!("enum {enum_name} gerado do upstream não pôde ser preparado: {error}"),
        );
    }
    for (source, header, enum_name, guard) in [
        (
            "pokemon_stats.txt",
            "pokemon_stats.h",
            "PokemonStat",
            "ARKEON_GENERATED_POKEMON_STATS_H",
        ),
        (
            "pokemon_types.txt",
            "pokemon_types.h",
            "PokemonType",
            "ARKEON_GENERATED_POKEMON_TYPES_H",
        ),
        (
            "species_data_params.txt",
            "species_data_params.h",
            "SpeciesDataParam",
            "ARKEON_GENERATED_SPECIES_DATA_PARAMS_H",
        ),
        (
            "move_attributes.txt",
            "move_attributes.h",
            "MoveAttribute",
            "ARKEON_GENERATED_MOVE_ATTRIBUTES_H",
        ),
        (
            "move_classes.txt",
            "move_classes.h",
            "MoveClass",
            "ARKEON_GENERATED_MOVE_CLASSES_H",
        ),
        ("moves.txt", "moves.h", "Move", "ARKEON_GENERATED_MOVES_H"),
        (
            "vars_flags.txt",
            "vars_flags.h",
            "VarFlag",
            "ARKEON_GENERATED_VARS_FLAGS_H",
        ),
        (
            "pokemon_contest_types.txt",
            "pokemon_contest_types.h",
            "PokemonContestType",
            "ARKEON_GENERATED_POKEMON_CONTEST_TYPES_H",
        ),
        ("goods.txt", "goods.h", "Good", "ARKEON_GENERATED_GOODS_H"),
        (
            "sphere_types.txt",
            "sphere_types.h",
            "SphereType",
            "ARKEON_GENERATED_SPHERE_TYPES_H",
        ),
        ("traps.txt", "traps.h", "Trap", "ARKEON_GENERATED_TRAPS_H"),
        (
            "pokemon_contest_ranks.txt",
            "pokemon_contest_ranks.h",
            "PokemonContestRank",
            "ARKEON_GENERATED_POKEMON_CONTEST_RANKS_H",
        ),
        (
            "item_ai_categories.txt",
            "item_ai_categories.h",
            "ItemAiCategory",
            "ARKEON_GENERATED_ITEM_AI_CATEGORIES_H",
        ),
        (
            "item_battle_categories.txt",
            "item_battle_categories.h",
            "ItemBattleCategory",
            "ARKEON_GENERATED_ITEM_BATTLE_CATEGORIES_H",
        ),
        (
            "item_hold_effects.txt",
            "item_hold_effects.h",
            "ItemHoldEffect",
            "ARKEON_GENERATED_ITEM_HOLD_EFFECTS_H",
        ),
        (
            "object_events_gfx.txt",
            "object_events_gfx.h",
            "ObjectEventGfx",
            "ARKEON_GENERATED_OBJECT_EVENTS_GFX_H",
        ),
        (
            "move_flags.txt",
            "move_flags.h",
            "MoveFlag",
            "ARKEON_GENERATED_MOVE_FLAGS_H",
        ),
        (
            "move_ranges.txt",
            "move_ranges.h",
            "MoveRange",
            "ARKEON_GENERATED_MOVE_RANGES_H",
        ),
        (
            "evolution_methods.txt",
            "evolution_methods.h",
            "EvolutionMethod",
            "ARKEON_GENERATED_EVOLUTION_METHODS_H",
        ),
        (
            "time_of_day.txt",
            "time_of_day.h",
            "TimeOfDay",
            "ARKEON_GENERATED_TIME_OF_DAY_H",
        ),
        (
            "abilities.txt",
            "abilities.h",
            "Ability",
            "ARKEON_GENERATED_ABILITIES_H",
        ),
        (
            "genders.txt",
            "genders.h",
            "Gender",
            "ARKEON_GENERATED_GENDERS_H",
        ),
        (
            "badges.txt",
            "badges.h",
            "Badge",
            "ARKEON_GENERATED_BADGES_H",
        ),
        (
            "text_banks.txt",
            "text_banks.h",
            "TextBank",
            "ARKEON_GENERATED_TEXT_BANKS_H",
        ),
        (
            "movement_actions.txt",
            "movement_actions.h",
            "MovementAction",
            "ARKEON_GENERATED_MOVEMENT_ACTIONS_H",
        ),
        (
            "berry_growth_stages.txt",
            "berry_growth_stages.h",
            "BerryGrowthStage",
            "ARKEON_GENERATED_BERRY_GROWTH_STAGES_H",
        ),
        (
            "roaming_slots.txt",
            "roaming_slots.h",
            "RoamingSlot",
            "ARKEON_GENERATED_ROAMING_SLOTS_H",
        ),
        (
            "battle_actions.txt",
            "battle_actions.h",
            "BattleAction",
            "ARKEON_GENERATED_BATTLE_ACTIONS_H",
        ),
        (
            "battle_boot_states.txt",
            "battle_boot_states.h",
            "BattleBootState",
            "ARKEON_GENERATED_BATTLE_BOOT_STATES_H",
        ),
        (
            "battle_context_params.txt",
            "battle_context_params.h",
            "BattleContextParam",
            "ARKEON_GENERATED_BATTLE_CONTEXT_PARAMS_H",
        ),
        (
            "battle_message_tags.txt",
            "battle_message_tags.h",
            "BattleMessageTag",
            "ARKEON_GENERATED_BATTLE_MESSAGE_TAGS_H",
        ),
        (
            "battle_mon_params.txt",
            "battle_mon_params.h",
            "BattleMonParam",
            "ARKEON_GENERATED_BATTLE_MON_PARAMS_H",
        ),
        (
            "battle_move_subscript_ptrs.txt",
            "battle_move_subscript_ptrs.h",
            "BattleMoveSubscriptPtr",
            "ARKEON_GENERATED_BATTLE_MOVE_SUBSCRIPT_PTRS_H",
        ),
        (
            "battle_side_effect_types.txt",
            "battle_side_effect_types.h",
            "BattleSideEffectType",
            "ARKEON_GENERATED_BATTLE_SIDE_EFFECT_TYPES_H",
        ),
        (
            "battle_stats.txt",
            "battle_stats.h",
            "BattleStat",
            "ARKEON_GENERATED_BATTLE_STATS_H",
        ),
        (
            "battle_sub_animations.txt",
            "battle_sub_animations.h",
            "BattleSubAnimation",
            "ARKEON_GENERATED_BATTLE_SUB_ANIMATIONS_H",
        ),
        (
            "battle_terrains.txt",
            "battle_terrains.h",
            "BattleTerrain",
            "ARKEON_GENERATED_BATTLE_TERRAINS_H",
        ),
        (
            "move_battle_effects.txt",
            "move_battle_effects.h",
            "MoveBattleEffect",
            "ARKEON_GENERATED_MOVE_BATTLE_EFFECTS_H",
        ),
    ] {
        write_c_enum_header(
            &upstream_root.join("generated").join(source),
            &out_dir,
            header,
            enum_name,
            guard,
        )
        .unwrap_or_else(|error| panic!("enum C upstream {enum_name} não pôde ser gerado: {error}"));
    }

    println!("cargo:rerun-if-changed=src/coins_upstream.c");
    println!("cargo:rerun-if-changed=src/party_upstream.c");
    println!(
        "cargo:rerun-if-changed={}",
        upstream_source_dir.join("savedata.c").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        upstream_source_dir.join("pokemon.c").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        upstream_source_dir.join("math_util.c").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        upstream_include_dir.join("math_util.h").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        upstream_source_dir.join("party.c").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        upstream_source_dir.join("system.c").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        upstream_source_dir.join("narc.c").display()
    );
    println!("cargo:rerun-if-changed=src/system_upstream.c");
    println!("cargo:rerun-if-changed=src/system_global_upstream.c");
    println!("cargo:rerun-if-changed=src/narc_upstream.c");
    println!("cargo:rerun-if-changed=src/message_upstream.c");
    println!("cargo:rerun-if-changed=src/charcode_upstream.c");
    println!("cargo:rerun-if-changed=src/font_manager_upstream.c");
    for unit in ["charcode.c", "font_manager.c"] {
        println!(
            "cargo:rerun-if-changed={}",
            upstream_source_dir.join(unit).display()
        );
    }
    println!("cargo:rerun-if-changed=src/rtc_upstream.c");
    println!("cargo:rerun-if-changed=src/scene_state_upstream.c");
    println!("cargo:rerun-if-changed=src/player_save_layout.c");
    println!("cargo:rerun-if-changed=src/save_data_layout.c");
    println!("cargo:rerun-if-changed=src/nitro_fs_host_layout_probe.c");
    println!("cargo:rerun-if-changed=shims/nitro.h");
    println!("cargo:rerun-if-changed=src/gx_layers.c");
    println!("cargo:rerun-if-changed=external/pokeplatinum/src/bg_window.c");
    println!("cargo:rerun-if-changed=external/pokeplatinum/src/graphics.c");
    println!("cargo:rerun-if-changed=external/pokeplatinum/include/graphics.h");
    println!("cargo:rerun-if-changed=external/pokeplatinum/include/bg_window.h");
    println!("cargo:rerun-if-changed=include/gx_layers.h");
    println!("cargo:rerun-if-changed=include/constants/graphics.h");
    println!("cargo:rerun-if-changed=include/system.h");
    println!("cargo:rerun-if-changed=shims/nitro/types.h");
    println!("cargo:rerun-if-changed=src/game_opening_ov77_021D25B0_upstream.c");
    println!("cargo:rerun-if-changed=shims/nitro/hw/ARM9/mmap_global.h");
    println!("cargo:rerun-if-changed=shims/nnsys.h");
    println!("cargo:rerun-if-changed=src/nns_g3d_model.c");
    println!("cargo:rerun-if-changed=src/g3d_pipeline_host.c");
    println!("cargo:rerun-if-changed=src/dc_cache_host.c");
    println!("cargo:rerun-if-changed=src/easy3d_upstream.c");
    println!("cargo:rerun-if-changed=external/pokeplatinum/src/easy3d.c");
    println!("cargo:rerun-if-changed=external/pokeplatinum/include/easy3d.h");
    println!("cargo:rerun-if-changed=external/pokeplatinum/src/easy3d_object.c");
    println!("cargo:rerun-if-changed=src/easy3d_object_upstream.c");
    println!("cargo:rerun-if-changed=src/nns_gfd_vram_transfer.c");
    println!("cargo:rerun-if-changed=src/vram_transfer_upstream.c");
    println!("cargo:rerun-if-changed=src/nns_g2d_host.c");
    println!("cargo:rerun-if-changed=src/nns_g2d_resource.c");
    println!("cargo:rerun-if-changed=src/graphics_upstream.c");
    println!("cargo:rerun-if-changed=src/render_view_upstream.c");
    println!("cargo:rerun-if-changed=src/render_oam_upstream.c");
    println!("cargo:rerun-if-changed=src/char_transfer_upstream.c");
    println!("cargo:rerun-if-changed=src/pltt_transfer_upstream.c");
    println!("cargo:rerun-if-changed=src/cell_transfer_upstream.c");
    println!(
        "cargo:rerun-if-changed={}",
        workspace_root
            .join("crates/eidos-native/include/arkeon_eidos_model_api.h")
            .display()
    );
    println!("cargo:rerun-if-changed=shims/pokemon.h");
    println!("cargo:rerun-if-changed=shims/nitro/gx.h");
    println!("cargo:rerun-if-changed=shims/nitro/gx/g3.h");
    println!("cargo:rerun-if-changed=shims/nitro/gx/gxcommon.h");
    println!("cargo:rerun-if-changed=shims/nitro/gx/gx_bgcnt.h");
    println!("cargo:rerun-if-changed=shims/sound.h");
    println!("cargo:rerun-if-changed=shims/sound_playback.h");
    println!("cargo:rerun-if-changed=shims/nitro/gx/gx_vramcnt.h");
    println!("cargo:rerun-if-changed=shims/nitro/gx/gx_load.h");
    println!("cargo:rerun-if-changed=shims/nitro/os.h");
    println!("cargo:rerun-if-changed=shims/nitro/mi.h");
    println!("cargo:rerun-if-changed=shims/nitro/card.h");
    println!("cargo:rerun-if-changed=shims/nitro/ctrdg.h");
    println!("cargo:rerun-if-changed=shims/nitro/pm.h");
    println!("cargo:rerun-if-changed=shims/nitro/math.h");
    println!("cargo:rerun-if-changed=shims/nitro/fx/fx.h");
    println!("cargo:rerun-if-changed=shims/nitro/fx/fx_const.h");
    println!("cargo:rerun-if-changed=shims/nitro/fx/fx_vec.h");
    println!("cargo:rerun-if-changed=shims/nitro/fx/fx_trig.h");
    println!("cargo:rerun-if-changed=shims/nitro/pad/common/pad.h");
    println!("cargo:rerun-if-changed=shims/heap.h");
    println!("cargo:rerun-if-changed=shims/arkeon/ds_address.h");
    println!("cargo:rerun-if-changed=shims/nitro/fs/file.h");
    println!("cargo:rerun-if-changed=shims/nitro/fs/archive.h");

    let mut save_table_probe_build = cc::Build::new();
    save_table_probe_build
        .file(out_dir.join("save_table_size_probe.c"))
        .file(out_dir.join("save_table_layout_probe.c"))
        .file(out_dir.join("extra_save_table_sizes.c"))
        .include("shims")
        .include(&out_dir)
        .include(&upstream_include_dir)
        .include(&upstream_source_dir)
        .std("c11")
        .warnings(false);
    for index in 0..SAVE_TABLE_SIZE_SOURCES.len() {
        save_table_probe_build.file(out_dir.join(format!("save_table_size_{index:02}.c")));
    }
    for index in 0..EXTRA_SAVE_TABLE_SIZE_SOURCES.len() {
        save_table_probe_build.file(out_dir.join(format!("extra_save_table_size_{index:02}.c")));
    }
    save_table_probe_build.compile("arkeon_save_table_probe");

    let savedata_source_path = upstream_source_dir.join("savedata.c");
    let savedata_source = fs::read_to_string(&savedata_source_path).unwrap_or_else(|error| {
        panic!(
            "não foi possível ler {}: {error}",
            savedata_source_path.display()
        )
    });
    if savedata_source.len() > 2 * 1024 * 1024 {
        panic!("savedata.c excede o limite de extração do probe CARD");
    }
    println!("cargo:rerun-if-changed={}", savedata_source_path.display());
    let original_card_backup_type =
        extract_c_function_named(&savedata_source, "SaveData_CardBackupType").unwrap_or_else(
            |error| panic!("SaveData_CardBackupType original não pôde ser extraída: {error}"),
        );
    let original_full_save_required =
        extract_c_function_named(&savedata_source, "SaveData_FullSaveRequired").unwrap_or_else(
            |error| panic!("SaveData_FullSaveRequired original não pôde ser extraída: {error}"),
        );
    let original_set_full_save_required =
        extract_c_function_named(&savedata_source, "SaveData_SetFullSaveRequired").unwrap_or_else(
            |error| panic!("SaveData_SetFullSaveRequired original não pôde ser extraída: {error}"),
        );
    let mut save_data_thread_binding = String::from(
        r#"/* Binding host thread-local para as funções originais de SaveData. */
#include <nitro.h>
#include <savedata.h>
#include <string.h>

#if defined(_MSC_VER)
#define ARKEON_SAVE_DATA_THREAD_LOCAL __declspec(thread)
#else
#define ARKEON_SAVE_DATA_THREAD_LOCAL _Thread_local
#endif

/* O objeto de binding fica separado do probe CARD para que reset/RAII não
 * puxem para o link de teste as rotinas de cartão e seus serviços externos.
 */
static ARKEON_SAVE_DATA_THREAD_LOCAL SaveData *sSaveDataPtr = NULL;

SaveData *Arkeon_SaveData_BindThread(SaveData *saveData)
{
    SaveData *previous = sSaveDataPtr;
    sSaveDataPtr = saveData;
    return previous;
}

void Arkeon_SaveData_RestoreThread(SaveData *previous)
{
    sSaveDataPtr = previous;
}

void Arkeon_SaveData_ResetThread(void)
{
    sSaveDataPtr = NULL;
}

int Arkeon_SaveData_IsThreadBound(void)
{
    return sSaveDataPtr != NULL ? 1 : 0;
}

"#,
    );
    save_data_thread_binding.push_str(&original_full_save_required);
    save_data_thread_binding.push_str("\n\n");
    save_data_thread_binding.push_str(&original_set_full_save_required);
    save_data_thread_binding.push_str("\n\n");
    for name in ["SaveData_Ptr", "SaveData_BackupExists"] {
        let body = extract_c_function_named(&savedata_source, name)
            .unwrap_or_else(|error| panic!("{name} original não pôde ser extraída: {error}"));
        save_data_thread_binding.push_str(&body);
        save_data_thread_binding.push_str("\n\n");
    }
    save_data_thread_binding.push_str(
        r#"/*
 * NitroMain calls SaveData_Init after the host has already initialized and
 * attached the original SaveData object to GameRuntime. At that point this is
 * a hand-off, not a second allocation/initialization: return the object bound
 * to the current game thread by the runtime's RAII scope.
 */
SaveData *SaveData_Init(void)
{
    return SaveData_Ptr();
}

int Arkeon_SaveData_InitThreadProbe(void)
{
    SaveData saveData = {0};
    SaveData *previous = Arkeon_SaveData_BindThread(&saveData);
    int returnedBoundObject = SaveData_Init() == &saveData;
    Arkeon_SaveData_RestoreThread(previous);
    return returnedBoundObject ? 1 : 0;
}

"#,
    );
    save_data_thread_binding.push_str(
        r#"int Arkeon_SaveData_FullSaveRequiredSessionProbe(void)
{
    SaveData saveData = {0};
    SaveData *previous = Arkeon_SaveData_BindThread(&saveData);
    int wasClear = SaveData_FullSaveRequired(&saveData) == FALSE;
    int wasBound = Arkeon_SaveData_IsThreadBound();

    SaveData_SetFullSaveRequired();
    int wasSet = SaveData_FullSaveRequired(&saveData) == TRUE;

    Arkeon_SaveData_ResetThread();
    int wasReset = !Arkeon_SaveData_IsThreadBound();

    Arkeon_SaveData_RestoreThread(previous);
    int wasRestored = Arkeon_SaveData_IsThreadBound() == (previous != NULL);
    return wasClear && wasBound && wasSet && wasReset && wasRestored ? 1 : 0;
}

u32 Arkeon_SaveData_SizeOf(void)
{
    return (u32)sizeof(SaveData);
}

u32 Arkeon_SaveData_AlignOf(void)
{
    return (u32)_Alignof(SaveData);
}

int Arkeon_SaveData_InitializeProbe(void *storage, u32 capacity)
{
    if (storage == NULL || capacity < sizeof(SaveData)
        || ((uintptr_t)storage % _Alignof(SaveData)) != 0) {
        return 0;
    }
    memset(storage, 0, sizeof(SaveData));
    return 1;
}

int Arkeon_SaveData_SetFullSaveRequiredProbe(SaveData *saveData)
{
    if (saveData == NULL || sSaveDataPtr != saveData) {
        return 0;
    }
    SaveData_SetFullSaveRequired();
    return SaveData_FullSaveRequired(saveData) == TRUE ? 1 : 0;
}

int Arkeon_SaveData_IsFullSaveRequired(const SaveData *saveData)
{
    return saveData != NULL && SaveData_FullSaveRequired(saveData) == TRUE ? 1 : 0;
}

"#,
    );
    fs::write(
        out_dir.join("savedata_thread_binding.c"),
        save_data_thread_binding,
    )
    .expect("gerar binding host thread-local da flag SaveData");

    // Acessores originais de entradas da SaveTable usados por NitroMain.
    let mut save_data_accessors = String::from(
        "/* Gerado de pret/pokeplatinum na revisão fixada; corpos originais. */\n\
         #include <nitro.h>\n\
         #include \"chatot_cry.h\"\n\
         #include \"save_player.h\"\n\
         #include \"savedata.h\"\n\n",
    );
    for (source_name, name) in [
        ("save_player.c", "SaveData_GetOptions"),
        ("chatot_cry.c", "SaveData_GetChatotCry"),
    ] {
        let path = upstream_source_dir.join(source_name);
        let source = fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("{} não pôde ser lido: {error}", path.display()));
        let body = extract_c_function_named(&source, name)
            .unwrap_or_else(|error| panic!("{name} original não pôde ser extraída: {error}"));
        save_data_accessors.push_str(&body);
        save_data_accessors.push_str("\n\n");
    }
    save_data_accessors.push_str(
        r#"#include <stddef.h>
#include <stdlib.h>

SaveData *Arkeon_SaveData_BindThread(SaveData *saveData);
void Arkeon_SaveData_RestoreThread(SaveData *previous);

/* Harness host: executa os acessores originais sobre um SaveData sintético. */
int Arkeon_SaveData_AccessorsProbe(void)
{
    SaveData *saveData = calloc(1, sizeof(SaveData));
    if (saveData == NULL) {
        return 0;
    }
    saveData->pageInfo[SAVE_TABLE_ENTRY_PLAYER].location = 0x100;
    saveData->pageInfo[SAVE_TABLE_ENTRY_CHATOT].location = 0x400;
    saveData->backupExists = TRUE;

    PlayerSave *player = (PlayerSave *)&saveData->body.data[0x100];
    int ok = SaveData_GetOptions(saveData) == &player->options
        && (const void *)SaveData_GetChatotCry(saveData) == (const void *)&saveData->body.data[0x400]
        && SaveData_BackupExists(saveData) == TRUE;

    SaveData *previous = Arkeon_SaveData_BindThread(saveData);
    ok = ok && SaveData_Ptr() == saveData;
    Arkeon_SaveData_RestoreThread(previous);

    free(saveData);
    return ok;
}
"#,
    );
    fs::write(out_dir.join("savedata_accessors.c"), save_data_accessors)
        .expect("gerar acessores originais de SaveData");

    let mut card_backup_probe = String::from(
        r#"/* Funções originais de backup CARD da revisão pret/pokeplatinum fixada. */
#include <nitro.h>
#include <savedata.h>
#include <string.h>

"#,
    );
    card_backup_probe.push_str(&original_card_backup_type);
    card_backup_probe.push_str(
        r#"

int Arkeon_SaveData_CardBackupTypeProbe(void)
{
    return SaveData_CardBackupType() ? 1 : 0;
}
"#,
    );

    let mut original_card_load = extract_c_function_named(&savedata_source, "SaveData_CardLoad")
        .unwrap_or_else(|error| {
            panic!("SaveData_CardLoad original não pôde ser extraída: {error}")
        });
    original_card_load = original_card_load.replace("\r\n", "\n");
    replace_upstream_once(
        &mut original_card_load,
        "BOOL SaveData_CardLoad(",
        "BOOL Arkeon_SaveData_CardLoad(",
        "nome da rotina de leitura C original em seu probe",
    )
    .unwrap_or_else(|error| panic!("{error}"));
    replace_upstream_once(
        &mut original_card_load,
        "if (!result) {\n        Heap_Free(sSaveDataPtr);\n        sub_0209A74C(HEAP_ID_SAVE);\n    }",
        "if (!result) {\n        abort(); /* o fatal original abre UI e aguarda VBlank; o probe falha fechado */\n    }",
        "tela de erro de leitura fora do probe headless",
    )
    .unwrap_or_else(|error| panic!("{error}"));
    card_backup_probe.push_str(&original_card_load);
    card_backup_probe.push_str(
        r#"

int Arkeon_SaveData_CardLoadProbe(u32 address, void *destination, u32 length)
{
    return Arkeon_SaveData_CardLoad(address, destination, length) ? 1 : 0;
}
"#,
    );
    let mut original_save_callback = extract_c_function_named(&savedata_source, "CB_SaveComplete")
        .unwrap_or_else(|error| panic!("CB_SaveComplete original não pôde ser extraída: {error}"));
    original_save_callback = original_save_callback.replace("\r\n", "\n");
    replace_upstream_once(
        &mut original_save_callback,
        "static void CB_SaveComplete(void *unused)\n{\n    sSaveComplete = TRUE;\n}",
        "static void CB_SaveComplete(void *unused)\n{\n    (void)unused;\n    sSaveComplete = TRUE;\n}",
        "supressão do parâmetro não utilizado no callback original",
    )
    .unwrap_or_else(|error| panic!("{error}"));

    let original_card_save_init =
        extract_c_function_named(&savedata_source, "SaveData_CardSave_Init").unwrap_or_else(
            |error| panic!("SaveData_CardSave_Init original não pôde ser extraída: {error}"),
        );
    let mut original_card_save_main =
        extract_c_function_named(&savedata_source, "SaveData_CardSave_Main").unwrap_or_else(
            |error| panic!("SaveData_CardSave_Main original não pôde ser extraída: {error}"),
        );
    original_card_save_main = original_card_save_main.replace("\r\n", "\n");
    replace_upstream_once(
        &mut original_card_save_main,
        "GF_ASSERT(FALSE);",
        "abort(); /* assert de falha desativado no probe headless */",
        "assert fatal no caminho de erro da gravação original",
    )
    .unwrap_or_else(|error| panic!("{error}"));
    replace_upstream_once(
        &mut original_card_save_main,
        "SaveData_CardSave_Error(lockID, SAVE_ERROR_DISABLE_WRITE);",
        "abort(); /* erro de gravação fatal no probe headless */",
        "tela de erro de gravação fora do probe headless",
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let mut original_card_save_error =
        extract_c_function_named(&savedata_source, "SaveData_CardSave_Error").unwrap_or_else(
            |error| panic!("SaveData_CardSave_Error original não pôde ser extraída: {error}"),
        );
    original_card_save_error = original_card_save_error.replace("\r\n", "\n");
    replace_upstream_once(
        &mut original_card_save_error,
        "static void SaveData_CardSave_Error(s32 lockID, int errorID)\n{\n    CARD_UnlockBackup(lockID);\n    OS_ReleaseLockID(lockID);\n\n    Heap_Free(sSaveDataPtr);\n    sub_0209AA74(HEAP_ID_SAVE, errorID);\n}",
        "static void SaveData_CardSave_Error(s32 lockID, int errorID)\n{\n    (void)lockID;\n    (void)errorID;\n    abort(); /* a tela de erro original depende do loop gráfico/VBlank */\n}",
        "ramo fatal de erro da gravação fora do probe headless",
    )
    .unwrap_or_else(|error| panic!("{error}"));

    let original_card_save_init = original_card_save_init.replace("\r\n", "\n");
    let original_card_save_main = original_card_save_main.replace("\r\n", "\n");
    let mut original_card_save = extract_c_function_named(&savedata_source, "SaveData_CardSave")
        .unwrap_or_else(|error| {
            panic!("SaveData_CardSave original não pôde ser extraída: {error}")
        });
    original_card_save = original_card_save.replace("\r\n", "\n");
    replace_upstream_once(
        &mut original_card_save,
        "BOOL SaveData_CardSave(",
        "BOOL Arkeon_SaveData_CardSave(",
        "nome da rotina C original de gravação em seu probe",
    )
    .unwrap_or_else(|error| panic!("{error}"));

    card_backup_probe.push_str(
        "\n\nstatic BOOL sSaveComplete;\nstatic void SaveData_CardSave_Error(s32 lockID, int errorID);\n\n",
    );
    card_backup_probe.push_str(&original_save_callback);
    card_backup_probe.push_str("\n\n");
    card_backup_probe.push_str(&original_card_save_init);
    card_backup_probe.push_str("\n\n");
    card_backup_probe.push_str(&original_card_save_main);
    card_backup_probe.push_str("\n\n");
    card_backup_probe.push_str(&original_card_save_error);
    card_backup_probe.push_str("\n\n");
    card_backup_probe.push_str(&original_card_save);
    card_backup_probe.push_str(
        r#"

int Arkeon_SaveData_CardSaveProbe(u32 address, const void *source, u32 length)
{
    return Arkeon_SaveData_CardSave(address, (void *)source, length) ? 1 : 0;
}
"#,
    );
    fs::write(
        out_dir.join("savedata_card_backup_type_probe.c"),
        card_backup_probe,
    )
    .expect("gerar probes C das funções originais do backup/save");

    write_pl_font_naix(
        &upstream_root
            .join("res")
            .join("fonts")
            .join("pl_font.order"),
        &out_dir,
    )
    .unwrap_or_else(|error| panic!("índice pl_font.naix não pôde ser gerado: {error}"));
    write_title_screen_naix(
        &upstream_root
            .join("res")
            .join("graphics")
            .join("title_screen")
            .join("titledemo.order"),
        &out_dir,
    )
    .unwrap_or_else(|error| panic!("índice titledemo.naix não pôde ser gerado: {error}"));
    write_title_screen_text_header(
        &upstream_root
            .join("res")
            .join("text")
            .join("title_screen.json"),
        &out_dir,
    )
    .unwrap_or_else(|error| panic!("header title_screen.h não pôde ser gerado: {error}"));
    write_upstream_font_unit(
        &upstream_source_dir.join("font.c"),
        &upstream_source_dir.join("text.c"),
        &out_dir,
    )
    .unwrap_or_else(|error| {
        panic!("rotinas de fonte originais de Platinum não puderam ser preparadas: {error}")
    });
    write_upstream_rng_unit(
        &upstream_source_dir.join("math_util.c"),
        &upstream_include_dir.join("math_util.h"),
        &out_dir,
    )
    .unwrap_or_else(|error| {
        panic!("rotinas RNG originais de Platinum não puderam ser preparadas: {error}")
    });

    let string_upstream_unit =
        write_upstream_message_string_unit(&upstream_source_dir.join("string_gf.c"), &out_dir)
            .unwrap_or_else(|error| {
                panic!("rotinas String_* originais de Platinum não puderam ser preparadas: {error}")
            });
    let pc_boxes_init_unit =
        write_upstream_pc_boxes_init_unit(&upstream_source_dir.join("pc_boxes.c"), &out_dir)
            .unwrap_or_else(|error| {
                panic!("PCBoxes_Init original não pôde ser preparado: {error}")
            });

    // O upstream usa (u32)src/dest apenas para testes de alinhamento,
    // um cast válido no alvo ARM de 32 bits mas warning fatal em hosts 64-bit.
    // Criamos uma cópia de build com uintptr_t; o checkout upstream permanece intacto.
    let _graphics_host_source = write_graphics_host_source(&upstream_source_dir, &out_dir)
        .unwrap_or_else(|error| panic!("adaptação host graphics.c falhou: {error}"));

    let bg_window_source_path = upstream_source_dir.join("bg_window.c");
    let bg_window_source = fs::read_to_string(&bg_window_source_path)
        .unwrap_or_else(|error| panic!("bg_window.c original não pôde ser lido: {error}"));
    let old_alignment_check =
        "if ((((u32)src % 4) == 0) && (((u32)dest % 4) == 0) && (((u16)size % 4) == 0)) {";
    let new_alignment_check = "if ((((uintptr_t)src % 4u) == 0u) && (((uintptr_t)dest % 4u) == 0u) && (((u16)size % 4u) == 0u)) {";
    if bg_window_source.matches(old_alignment_check).count() != 1 {
        panic!(
            "bg_window.c mudou o teste de alinhamento esperado; revisar o patch host antes de compilar"
        );
    }
    let bg_window_host_source = out_dir.join("bg_window_host.c");
    let bg_window_host = format!(
        "#include <stdint.h>\n{}",
        bg_window_source.replace(old_alignment_check, new_alignment_check)
    );
    fs::write(&bg_window_host_source, bg_window_host)
        .unwrap_or_else(|error| panic!("cópia host de bg_window.c não pôde ser gerada: {error}"));

    let mut native_build = cc::Build::new();
    native_build
        .file("src/coins_upstream.c")
        .file("src/party_upstream.c")
        .file("src/system_upstream.c")
        // Measure the native host ABI of Nitro OSThread as seen by original Platinum C.
        .file("src/os_thread_host_abi.c")
        .file("src/system_task_binding_hook.c")
        .file("src/system_global_upstream.c")
        // Compile the original NitroMain as an isolated archive member. The
        // opt-in link probe may take its address to force native symbol
        // resolution, but it never invokes the entry point. The interactive
        // game runtime must remain disconnected until its session/IRQ/overlay
        // contracts are implemented and tested.
        .file("src/main_upstream.c")
        // Host adaptation for NitroMain's SoundSystem_Init/Tick calls. The Rust
        // implementation is active only while a PlatinumAudioRuntime is bound.
        .file("src/platinum_audio_sound_system_host.c")
        // Original GXLayers_SetBanks/plane toggles use the per-session GX providers.
        .file(upstream_source_dir.join("gx_layers.c"))
        // Original BgConfig/Window implementation; remains an archive member
        // until the title/opening application roots pull its services in.
        .file(&bg_window_host_source)
        .file("src/graphics_upstream.c")
        // Original title-screen application callback and templates.
        // Host implementation of NitroSystem's NNS_G3dGlb camera/projection state.
        .file("src/nns_g3d_global.c")
        // Nitro cache maintenance is a no-op for coherent host memory.
        .file("src/dc_cache_host.c")
        // Original Platinum Easy3D loading/drawing helpers with a safe host lifecycle wrapper.
        .file("src/easy3d_upstream.c")
        // Eidos-backed single-model NNS resource and render-object adapter.
        .file("src/nns_g3d_model.c")
        // Session-aware host replacement for Platinum's G3DPipeline_InitEx.
        .file("src/g3d_pipeline_host.c")
        // Host NitroSystem Gfd VRAM transfer queue and the original Platinum
        // vram_transfer.c that drives it.
        .file("src/nns_gfd_vram_transfer.c")
        .file("src/vram_transfer_upstream.c")
        // Original Platinum char/palette/cell transfer managers, built on the
        // host NNS G2D implementation, plus render_view.c and render_oam.c.
        .file("src/nns_g2d_host.c")
        .file("src/nns_g2d_resource.c")
        .file("src/render_view_upstream.c")
        .file("src/render_oam_upstream.c")
        .file("src/char_transfer_upstream.c")
        .file("src/pltt_transfer_upstream.c")
        .file("src/cell_transfer_upstream.c")
        .file("src/nns_g3d_animation.c")
        // Original Platinum camera state and view/projection calculations.
        .file("src/camera_upstream.c")
        // Original Easy3D model, animation and render-object lifecycle used by title/opening.
        .file("src/easy3d_object_upstream.c")
        .file("src/title_screen_upstream.c")
        .file("src/game_start_upstream.c")
        // All five C translation units in Platinum's game_opening (ov77)
        // LSF section are now included in the archive. The generated title
        // NARC/text headers are derived from pinned metadata at build time.
        // The overlay remains unregistered until its native service/link
        // closure and repeat-load reset contract are complete.
        .file("src/game_opening_ov77_021D25B0_upstream.c")
        .file("src/game_opening_ov77_021D54B0_upstream.c")
        .file("src/game_opening_ov77_021D6670_upstream.c")
        .file("src/game_opening_ov77_021D6C70_upstream.c")
        .file("src/overlay_manager_upstream.c")
        .file("src/game_overlay_upstream.c")
        .file("src/nitro_fs_overlay.c")
        .file("src/native_overlay_modules.c")
        .file("src/camera_abi_probe.c")
        .file("src/narc_upstream.c")
        .file("src/message_upstream.c")
        .file("src/rtc_upstream.c")
        .file("src/brightness_controller_upstream.c")
        .file("src/play_time_upstream.c")
        .file(out_dir.join("savedata_accessors.c"))
        .file("src/scene_state_upstream.c")
        .file(out_dir.join("platinum_rng_upstream.c"))
        .file(out_dir.join("platinum_font_upstream.c"))
        .file("src/charcode_upstream.c")
        .file("src/font_manager_upstream.c")
        .file(string_upstream_unit)
        .file(pc_boxes_init_unit)
        .file("src/dwc_user_data_host.c")
        // Unreachable DS recovery screens fail closed if the offline
        // backup/DWC invariants are ever violated by the PC runtime.
        .file("src/offline_startup_fatal_paths.c")
        .file(out_dir.join("savedata_clear_probe.c"))
        .file(out_dir.join("savedata_empty_boot_probe.c"))
        .file(out_dir.join("savedata_cancel_state.c"))
        .file("src/player_save_layout.c")
        .file("src/save_data_layout.c")
        .file("src/nitro_fs_host_layout_probe.c")
        .file(out_dir.join("save_table_init_dispatch.c"))
        .file(out_dir.join("savedata_card_backup_type_probe.c"))
        .file(out_dir.join("savedata_thread_binding.c"))
        .include("shims")
        .include(&out_dir)
        .include(&upstream_include_dir)
        .include(upstream_root.join("lib/spl/include"))
        .include(&upstream_source_dir)
        .include(workspace_root.join("crates/eidos-native/include"))
        .std("c11")
        .warnings(true)
        .extra_warnings(true)
        .flag_if_supported("-Werror")
        .flag_if_supported("-fdata-sections")
        // Keep unrelated functions from the original system.c discardable.
        // GNU/Clang use function sections; MSVC uses COMDAT function sections.
        .flag_if_supported("-ffunction-sections")
        .flag_if_supported("/Gy")
        // A estrutura Poffin do upstream usa membros anônimos nomeados
        // (extensão MSVC); habilita a mesma ABI em GCC/Clang host.
        .flag_if_supported("-fms-extensions")
        // O Clang Android sinaliza especificamente a extensão já habilitada;
        // suprimi-la não desativa os demais avisos nem o -Werror.
        .flag_if_supported("-Wno-microsoft-anon-tag");

    for (index, init_function) in SAVE_TABLE_INIT_FUNCTIONS.iter().enumerate() {
        if HOST_SAFE_SAVE_TABLE_INIT_FUNCTIONS.contains(init_function) {
            native_build.file(out_dir.join(format!("save_table_init_{index:02}.c")));
        }
    }

    native_build.compile("arkeon_pokeplatinum");

    // Compile the original fade implementation in its own static archive.
    // It is intentionally not pulled into active binaries until GX master
    // brightness, HBlank/VCount and hardware-window providers are implemented.
    // The warning suppressions are limited to known legacy-source categories;
    // implicit declarations and all other diagnostics remain errors.
    let mut screen_fade_build = cc::Build::new();
    screen_fade_build
        .file("src/screen_fade_upstream.c")
        .file(upstream_source_dir.join("hardware_window.c"))
        .include("shims")
        .include(&out_dir)
        .include(&upstream_include_dir)
        .include(upstream_root.join("lib/spl/include"))
        .include(&upstream_source_dir)
        .std("c11")
        .warnings(true)
        .extra_warnings(true)
        .flag_if_supported("-Werror")
        .flag_if_supported("-fdata-sections")
        .flag_if_supported("-ffunction-sections")
        .flag_if_supported("/Gy")
        .flag_if_supported("-fms-extensions")
        .flag_if_supported("-Wno-unused-parameter")
        .flag_if_supported("-Wno-unused-variable")
        .flag_if_supported("-Wno-unused-but-set-variable")
        .flag_if_supported("-Wno-switch")
        .flag_if_supported("-Wno-microsoft-anon-tag");
    screen_fade_build.compile("arkeon_screen_fade");

    audit_game_opening_link_closure(&out_dir);

    println!(
        "cargo:warning=main.c foi compilado como objeto host; o runtime interativo ainda não invoca NitroMain."
    );
}
