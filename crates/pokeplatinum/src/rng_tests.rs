//! Testes de ABI das rotinas RNG originais extraídas de math_util.c de Platinum.

use crate::UPSTREAM_GAME_GLOBALS_TEST_LOCK;

#[allow(unsafe_code)]
unsafe extern "C" {
    fn LCRNG_GetSeed() -> u32;
    fn LCRNG_SetSeed(seed: u32);
    fn LCRNG_Next() -> u16;
    fn ARNG_Next(seed: u32) -> u32;
    fn MTRNG_SetSeed(seed: u32);
    fn MTRNG_Next() -> u32;
    fn Arkeon_Pokeplatinum_ResetRngUnitGlobals();
}

#[test]
#[allow(unsafe_code)]
fn original_platinum_rngs_match_their_upstream_sequences_and_reset() {
    let _rng_guard = UPSTREAM_GAME_GLOBALS_TEST_LOCK
        .lock()
        .expect("lock global de RNG Platinum");
    // SAFETY: a crate test accesses these original process-global RNG states
    // serially within this one test, then restores their power-on state.
    unsafe {
        LCRNG_SetSeed(1);
        assert_eq!(LCRNG_GetSeed(), 1);
        assert_eq!(LCRNG_Next(), 0x41C6);
        assert_eq!(LCRNG_GetSeed(), 0x41C6_AEE0);
        assert_eq!(LCRNG_Next(), 0xAC21);
        assert_eq!(LCRNG_GetSeed(), 0xAC21_15D3);
        assert_eq!(ARNG_Next(1), 1_812_433_254);

        MTRNG_SetSeed(5489);
        assert_eq!(MTRNG_Next(), 3_499_211_612);
        assert_eq!(MTRNG_Next(), 581_869_302);

        MTRNG_SetSeed(5489);
        assert_eq!(MTRNG_Next(), 3_499_211_612);

        Arkeon_Pokeplatinum_ResetRngUnitGlobals();
        assert_eq!(LCRNG_GetSeed(), 0);
        assert_eq!(LCRNG_Next(), 0);
        // The original lazy default-seed path is restored by machine reset.
        assert_eq!(MTRNG_Next(), 3_499_211_612);
        Arkeon_Pokeplatinum_ResetRngUnitGlobals();
    }
}
