//! Build script that compiles the audited, portable Eidos C engine sources.
//!
//! Game-specific host shims and platform UI are intentionally excluded; the
//! selected software renderers, audio engine and frame timing are linked into
//! the Arkeon native bridge.

use std::env;
use std::path::PathBuf;

const EIDOS_CORE_SOURCES: &[&str] = &[
    "engine/g2d/affine.c",
    "engine/g2d/bg.c",
    "engine/g2d/bg_affine.c",
    "engine/g2d/compose.c",
    "engine/g2d/lzss.c",
    "engine/g2d/resources.c",
    "engine/g2d/rig.c",
    "engine/g2d/window.c",
    "engine/g2d/hwcompose.c",
    "engine/g3d/gx.c",
    "engine/g3d/hw3d.c",
    "engine/g3d/light.c",
    "engine/g3d/mtx.c",
    "engine/g3d/nsbmd.c",
    "engine/g3d/raster.c",
    "engine/g3d/texture.c",
    "engine/audio/mixer.c",
    "engine/audio/player.c",
    "engine/audio/sbnk.c",
    "engine/audio/sdat.c",
    "engine/audio/sseq.c",
    "engine/audio/swav.c",
    "engine/frame/frame.c",
];

fn main() {
    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo defines CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir
        .parent()
        .and_then(|path| path.parent())
        .expect("crate lives in crates/eidos-native");
    let eidos_root = workspace_root.join("third_party/eidos");

    let mut build = cc::Build::new();
    build
        .file(manifest_dir.join("src/native_bridge.c"))
        .include(eidos_root.join("sdk"))
        .include(manifest_dir.join("include"))
        .include(eidos_root.join("engine/g2d"))
        .include(eidos_root.join("engine/g3d"))
        .include(eidos_root.join("engine/frame"))
        .include(eidos_root.join("engine/audio"))
        .include(eidos_root.join("engine/platform"))
        .std("c11")
        .define("ARKEON_EIDOS_NO_DSMEM", None)
        .define("ARKEON_EIDOS_NO_AVATAR_RECOLOUR", None)
        .define("ARKEON_EIDOS_SINGLE_THREADED", None)
        .define("ARKEON_EIDOS_NO_WEAK_HOOKS", None)
        .warnings(true)
        .extra_warnings(true)
        .flag_if_supported("-fwrapv")
        // The Eidos SDK and Nintendo DS toolchain require signed plain char.
        // Android AArch64 Clang defaults to unsigned char, so make the ABI
        // explicit on compilers that support this option.
        .flag_if_supported("-fsigned-char");

    println!("cargo:rerun-if-changed=src/native_bridge.c");
    for source in EIDOS_CORE_SOURCES {
        let absolute = eidos_root.join(source);
        if !absolute.is_file() {
            panic!(
                "Eidos source missing from vendored tree: {}",
                absolute.display()
            );
        }
        build.file(&absolute);
        println!("cargo:rerun-if-changed={}", absolute.display());
    }

    for header in [
        "LICENSE",
        "sdk/types.h",
        "sdk/port.h",
        "sdk/dsmem.h",
        "engine/g2d/g2d.h",
        "engine/g2d/g2d_gpu.h",
        "engine/g3d/g3d.h",
        "engine/g3d/hw3d.h",
        "engine/audio/audio.h",
        "engine/frame/frame.h",
    ] {
        println!(
            "cargo:rerun-if-changed={}",
            eidos_root.join(header).display()
        );
    }

    build.compile("arkeon_eidos_native");

    // The Eidos audio mixer uses libm for pitch, envelopes and sample-rate conversion.
    if !env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        println!("cargo:rustc-link-lib=m");
    }
}
