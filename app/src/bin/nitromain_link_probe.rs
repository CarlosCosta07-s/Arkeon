//! Link-only diagnostic for the original Platinum entry point.
//!
//! This binary forces the host linker to include the native NitroMain object.
//! It deliberately takes the entry point's address without calling it.

use std::hint::black_box;

#[allow(unsafe_code)]
unsafe extern "C" {
    fn NitroMain();
}

fn main() {
    let entry: unsafe extern "C" fn() = black_box(NitroMain);
    let entry_address = entry as *const () as usize;

    // Keep representative Rust roots from the provider crates in the link graph.
    // Neither function is invoked: the game session is not initialized here.
    let runtime_factory = black_box(
        arkeon_engine::GameRuntime::new as fn() -> arkeon_engine::GameRuntime,
    );
    let machine_reset = black_box(
        arkeon_pokeplatinum::machine_reset::reset_unit_globals_for_machine_reset as unsafe fn(),
    );
    let reset_table_entries =
        black_box(arkeon_pokeplatinum::machine_reset::WRITABLE_UNIT_GLOBALS.len());

    assert_ne!(
        entry_address, 0,
        "the NitroMain symbol must resolve to a non-null entry address"
    );
    assert!(
        reset_table_entries > 0,
        "the Platinum native crate should expose its machine-reset inventory"
    );
    black_box((runtime_factory, machine_reset));

    println!(
        "NitroMain foi ligado em {entry_address:#x}; a função de entrada NÃO foi executada."
    );
}
