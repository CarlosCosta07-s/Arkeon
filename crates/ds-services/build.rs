//! Compiles the narrow C helper for the physical Platinum heap-init block.

fn main() {
    println!("cargo:rerun-if-changed=src/platinum_heap_init_block.c");

    cc::Build::new()
        .file("src/platinum_heap_init_block.c")
        .std("c11")
        .warnings(true)
        .extra_warnings(true)
        .flag_if_supported("-Werror")
        .compile("arkeon_platinum_heap_init_block");
}
