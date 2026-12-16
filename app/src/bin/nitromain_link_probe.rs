//! Link-only diagnostic for the original Platinum entry point.
//!
//! This binary forces the host linker to include NitroMain's native object.
//! It deliberately takes the entry point's address without calling it.
//! Runtime and machine-reset roots are tested separately: adding them here
//! would pull incomplete, unrelated overlay units into this symbol probe.

use std::hint::black_box;

#[allow(unsafe_code)]
unsafe extern "C" {
    fn NitroMain();
}

fn main() {
    let entry: unsafe extern "C" fn() = black_box(NitroMain);
    let entry_address = entry as *const () as usize;

    assert_ne!(
        entry_address, 0,
        "the NitroMain symbol must resolve to a non-null entry address"
    );

    println!(
        "Símbolo NitroMain ligado em {entry_address:#x}; a função de entrada NÃO foi executada."
    );
}
