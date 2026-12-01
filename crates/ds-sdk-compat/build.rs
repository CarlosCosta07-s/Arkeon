//! Compila a pequena camada C de funções MI reutilizadas sob MIT.

fn main() {
    println!("cargo:rerun-if-changed=src/mi_memory.c");
    println!("cargo:rerun-if-changed=include/arkeon_mi.h");

    cc::Build::new()
        .file("src/mi_memory.c")
        .include("include")
        .std("c11")
        .warnings(true)
        .extra_warnings(true)
        .flag_if_supported("-Werror")
        .compile("arkeon_ds_mi");
}
