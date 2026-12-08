//! Compila as fixtures C sintéticas usadas nos testes da fronteira ABI.

fn main() {
    println!("cargo:rerun-if-changed=src/abi_probe.c");
    println!("cargo:rerun-if-changed=include/arkeon_abi_probe.h");
    println!("cargo:rerun-if-changed=src/platinum_heap_init_abi.c");
    println!("cargo:rerun-if-changed=include/arkeon_platinum_heap_init_abi.h");
    println!("cargo:rerun-if-changed=src/timer3_abi_probe.c");
    println!("cargo:rerun-if-changed=include/arkeon_timer3_abi_probe.h");
    println!("cargo:rerun-if-changed=src/os_tick_abi_probe.c");
    println!("cargo:rerun-if-changed=include/arkeon_os_tick_abi_probe.h");
    println!("cargo:rerun-if-changed=src/sys_task_abi_probe.c");
    println!("cargo:rerun-if-changed=include/arkeon_sys_task_abi_probe.h");
    println!("cargo:rerun-if-changed=src/os_arena_abi_probe.c");
    println!("cargo:rerun-if-changed=include/arkeon_os_arena_abi_probe.h");
    println!("cargo:rerun-if-changed=src/os_lock_abi_probe.c");
    println!("cargo:rerun-if-changed=include/arkeon_os_lock_abi_probe.h");
    println!("cargo:rerun-if-changed=src/nns_exp_heap_abi_probe.c");
    println!("cargo:rerun-if-changed=include/arkeon_nns_exp_heap_abi_probe.h");
    println!("cargo:rerun-if-changed=src/pxi_abi_probe.c");
    println!("cargo:rerun-if-changed=include/arkeon_pxi_abi_probe.h");
    println!("cargo:rerun-if-changed=src/platinum_irq_stack_abi_probe.c");
    println!("cargo:rerun-if-changed=src/mi_init_abi_probe.c");
    println!("cargo:rerun-if-changed=include/arkeon_mi_init_abi_probe.h");
    println!("cargo:rerun-if-changed=src/ds_address_abi_probe.c");
    println!("cargo:rerun-if-changed=include/arkeon_ds_address_abi_probe.h");
    println!("cargo:rerun-if-changed=include/arkeon_platinum_irq_stack_abi_probe.h");

    cc::Build::new()
        .file("src/abi_probe.c")
        .file("src/platinum_heap_init_abi.c")
        .file("src/timer3_abi_probe.c")
        .file("src/os_tick_abi_probe.c")
        .file("src/sys_task_abi_probe.c")
        .file("src/os_arena_abi_probe.c")
        .file("src/os_lock_abi_probe.c")
        .file("src/nns_exp_heap_abi_probe.c")
        .file("src/pxi_abi_probe.c")
        .file("src/platinum_irq_stack_abi_probe.c")
        .file("src/mi_init_abi_probe.c")
        .file("src/ds_address_abi_probe.c")
        .include("include")
        .std("c11")
        .warnings(true)
        .extra_warnings(true)
        .flag_if_supported("-Werror")
        .compile("arkeon_abi_probe");
}
