//! Compila a primeira unidade C real de pret/pokeplatinum para o host.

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
    let upstream_source = upstream_source_dir.join("coins.c");
    let upstream_header = upstream_include_dir.join("coins.h");

    for path in [&upstream_source, &upstream_header] {
        if !path.is_file() {
            panic!(
                "fonte pret/pokeplatinum ausente: {}. Execute scripts/sync_pokeplatinum.sh antes do build.",
                path.display()
            );
        }
        println!("cargo:rerun-if-changed={}", path.display());
    }

    println!("cargo:rerun-if-changed=src/coins_upstream.c");
    println!("cargo:rerun-if-changed=shims/nitro.h");

    cc::Build::new()
        .file("src/coins_upstream.c")
        .include("shims")
        .include(upstream_include_dir)
        .include(upstream_source_dir)
        .std("c11")
        .warnings(true)
        .extra_warnings(true)
        .flag_if_supported("-Werror")
        .compile("arkeon_pokeplatinum_coins");
}
