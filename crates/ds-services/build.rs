//! Compiles the narrow C helper for the physical Platinum heap-init block.

fn main() {
    println!("cargo:rerun-if-changed=src/platinum_heap_init_block.c");
    println!("cargo:rerun-if-changed=src/system_prefix_abi_probe.c");

    cc::Build::new()
        .file("src/platinum_heap_init_block.c")
        .file("src/system_prefix_abi_probe.c")
        .std("c11")
        .warnings(true)
        .extra_warnings(true)
        .flag_if_supported("-Werror")
        .compile("arkeon_ds_services_abi_probes");
}
