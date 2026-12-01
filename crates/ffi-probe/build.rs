//! Compila a unidade C sintética usada pelo teste da fronteira ABI.

fn main() {
    println!("cargo:rerun-if-changed=src/abi_probe.c");
    println!("cargo:rerun-if-changed=include/arkeon_abi_probe.h");

    cc::Build::new()
        .file("src/abi_probe.c")
        .include("include")
        .std("c11")
        .warnings(true)
        .extra_warnings(true)
        .flag_if_supported("-Werror")
        .compile("arkeon_abi_probe");
}
