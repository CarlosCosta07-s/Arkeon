//! Compila a pequena camada C de funções MI reutilizadas sob MIT.

fn main() {
    println!("cargo:rerun-if-changed=src/mi_memory.c");
    println!("cargo:rerun-if-changed=src/mtx.c");
    println!("cargo:rerun-if-changed=include/arkeon_mi.h");
    println!("cargo:rerun-if-changed=include/arkeon_mtx.h");

    cc::Build::new()
        .file("src/mi_memory.c")
        .file("src/mtx.c")
        .include("include")
        .std("c11")
        .warnings(true)
        .extra_warnings(true)
        .flag_if_supported("-Werror")
        .compile("arkeon_ds_sdk_compat");
}
