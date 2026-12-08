//! Build script for the optional SDL3 desktop host.

use std::env;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=SDL3_ROOT");
    println!("cargo:rerun-if-env-changed=PKG_CONFIG_PATH");
    println!("cargo:rerun-if-env-changed=CARGO_FEATURE_SDL3_GL_HOST");
    println!("cargo:rerun-if-changed=src/sdl3_host.c");

    if env::var_os("CARGO_FEATURE_SDL3_HOST").is_none() {
        return;
    }

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let gl_host = env::var_os("CARGO_FEATURE_SDL3_GL_HOST").is_some();
    if target_os == "android" {
        panic!(
            "sdl3-host for Android requires an SDL3 NDK package and toolchain mapping;              keep the Winit/WGPU host enabled until that package is configured"
        );
    }

    let mut build = cc::Build::new();
    build
        .file("src/sdl3_host.c")
        .std("c11")
        .warnings(true)
        .extra_warnings(true)
        .flag_if_supported("-fwrapv");
    if gl_host {
        build.define("ARKEON_SDL3_GL_HOST", None);
        match target_os.as_str() {
            "windows" => println!("cargo:rustc-link-lib=dylib=opengl32"),
            "macos" => println!("cargo:rustc-link-lib=framework=OpenGL"),
            "linux" | "freebsd" | "dragonfly" | "netbsd" | "openbsd" => {
                println!("cargo:rustc-link-lib=dylib=GL");
            }
            other => panic!("sdl3-gl-host is not configured for target OS: {other}"),
        }
    }

    if let Some(root) = env::var_os("SDL3_ROOT") {
        let root = PathBuf::from(root);
        build.include(root.join("include"));
        println!(
            "cargo:rustc-link-search=native={}",
            root.join("lib").display()
        );
        if target_os == "windows" {
            println!(
                "cargo:rustc-link-search=native={}",
                root.join("lib/x64").display()
            );
        }
        println!("cargo:rustc-link-lib=dylib=SDL3");
    } else {
        pkg_config::Config::new()
            .atleast_version("3.2.0")
            .probe("sdl3")
            .unwrap_or_else(|error| {
                panic!(
                    "sdl3-host requires SDL3 development files (pkg-config sdl3)                      or SDL3_ROOT: {error}"
                )
            });
    }

    build.compile("arkeon_sdl3_host");
}
