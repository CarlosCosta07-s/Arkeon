//! Testes C/Rust das vistas NCGR, NSCR, NCLR, NCER, PCMP e NANR do carregador gráfico 2D.

#[test]
fn nitro_g2d_unpackers_validate_and_relocate_resource_and_animation_fields() {
    unsafe extern "C" {
        fn Arkeon_NNS_G2dUnpackedResourceProbe() -> i32;
    }

    // SAFETY: o probe usa apenas recursos sintéticos em buffers stack-local;
    // toda view alocada é liberada pelo hook de ciclo de vida antes de retornar.
    let result = unsafe { Arkeon_NNS_G2dUnpackedResourceProbe() };
    assert_eq!(result, 0, "NNS G2D unpack probe stage {result}");
}
