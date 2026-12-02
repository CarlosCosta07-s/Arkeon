//! Compila as unidades upstream e mede o layout de PlayerSave para o host.

use std::env;
use std::path::PathBuf;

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
