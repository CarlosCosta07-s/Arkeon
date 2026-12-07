//! Fluxos determinísticos de números pseudoaleatórios usados por Platinum.
//!
//! Pokémon Platinum usa fluxos distintos: o LCRNG do NitroSDK para chamadas
//! gerais do jogo e o gerador SPL para efeitos/partículas. Eles não compartilham
//! estado nem constantes. Esta camada fornece os estados e operações exatas;
//! a ligação dos símbolos globais do NitroSDK e de `gSPLRandomState` ao código
//! C do jogo continua sendo responsabilidade da ponte ABI.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Multiplicador do LCRNG do NitroSDK usado pelo jogo.
pub const LCRNG_MULTIPLIER: u32 = 0x41C6_4E6D;
/// Incremento do LCRNG do NitroSDK usado pelo jogo.
pub const LCRNG_INCREMENT: u32 = 0x0000_6073;
/// Multiplicador do fluxo SPL de Platinum.
pub const SPL_RANDOM_MULTIPLIER: u32 = 0x5EED_F715;
/// Incremento do fluxo SPL de Platinum.
pub const SPL_RANDOM_INCREMENT: u32 = 0x1B0C_B173;

/// Erros de argumentos nas operações de RNG.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RngError {
    /// `LCRNG_RandMod` não aceita um divisor zero.
    ZeroModulus,
    /// O número de bits solicitado deve estar entre 1 e 32.
    InvalidBitCount(u8),
}

impl Display for RngError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroModulus => formatter.write_str("LCRNG_RandMod não aceita divisor zero"),
            Self::InvalidBitCount(bits) => {
                write!(
                    formatter,
                    "quantidade de bits inválida para SPL RNG: {bits}"
                )
            }
        }
    }
}

impl Error for RngError {}

/// Estado independente do LCRNG de 32 bits do NitroSDK.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lcrng {
    state: u32,
}

impl Lcrng {
    /// Cria um fluxo com a semente informada.
    #[must_use]
    pub const fn new(seed: u32) -> Self {
        Self { state: seed }
    }

    /// Substitui a semente atual.
    pub fn reseed(&mut self, seed: u32) {
        self.state = seed;
    }

    /// Retorna o estado interno sem avançar o fluxo.
    #[must_use]
    pub const fn state(&self) -> u32 {
        self.state
    }

    /// Avança o LCRNG e retorna o novo estado de 32 bits.
    pub fn next_u32(&mut self) -> u32 {
        self.state = self
            .state
            .wrapping_mul(LCRNG_MULTIPLIER)
            .wrapping_add(LCRNG_INCREMENT);
        self.state
    }

    /// Equivalente à saída de 16 bits de `LCRNG_Next`.
    pub fn next_u16(&mut self) -> u16 {
        (self.next_u32() >> 16) as u16
    }

    /// Equivalente à redução por divisão de `LCRNG_RandMod` de Platinum.
    ///
    /// A rotina original calcula `(0xFFFF / modulus) + 1` e divide a saída
    /// de `LCRNG_Next` por esse valor; não substitua por `% modulus`.
    pub fn rand_mod(&mut self, modulus: u16) -> Result<u16, RngError> {
        if modulus == 0 {
            return Err(RngError::ZeroModulus);
        }
        if modulus == 1 {
            return Ok(0);
        }
        let divisor = (u32::from(u16::MAX) / u32::from(modulus)) + 1;
        Ok((u32::from(self.next_u16()) / divisor) as u16)
    }
}

/// Estado independente de `gSPLRandomState` do SDK SPL usado por Platinum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplRandom {
    state: u32,
}

impl SplRandom {
    /// Cria o fluxo SPL com a semente informada.
    #[must_use]
    pub const fn new(seed: u32) -> Self {
        Self { state: seed }
    }

    /// Substitui a semente do fluxo SPL.
    pub fn reseed(&mut self, seed: u32) {
        self.state = seed;
    }

    /// Retorna `gSPLRandomState` sem avançar o fluxo.
    #[must_use]
    pub const fn state(&self) -> u32 {
        self.state
    }

    /// Executa exatamente a recorrência de `SPLRandom_Next`.
    pub fn next_u32(&mut self) -> u32 {
        self.state = self
            .state
            .wrapping_mul(SPL_RANDOM_MULTIPLIER)
            .wrapping_add(SPL_RANDOM_INCREMENT);
        self.state
    }

    /// Equivalente a `SPLRandom_U32(bits)`, retornando os bits mais altos.
    pub fn next_bits(&mut self, bits: u8) -> Result<u32, RngError> {
        if !(1..=32).contains(&bits) {
            return Err(RngError::InvalidBitCount(bits));
        }
        Ok(self.next_u32() >> (u32::from(32 - bits)))
    }

    /// Equivalente a `SPLRandom_S32(bits)` com a conversão signed original.
    pub fn next_signed_bits(&mut self, bits: u8) -> Result<i32, RngError> {
        self.next_bits(bits).map(|value| value as i32)
    }
}

/// Os dois fluxos independentes usados pelo runtime de Platinum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumRng {
    lcrng: Lcrng,
    spl: SplRandom,
}

impl PlatinumRng {
    /// Cria os dois fluxos com sementes separadas.
    #[must_use]
    pub const fn new(lcrng_seed: u32, spl_seed: u32) -> Self {
        Self {
            lcrng: Lcrng::new(lcrng_seed),
            spl: SplRandom::new(spl_seed),
        }
    }

    /// Acessa o fluxo LCRNG.
    #[must_use]
    pub const fn lcrng(&self) -> &Lcrng {
        &self.lcrng
    }

    /// Acessa o fluxo LCRNG para semear ou avançar estado.
    pub fn lcrng_mut(&mut self) -> &mut Lcrng {
        &mut self.lcrng
    }

    /// Acessa o fluxo SPL.
    #[must_use]
    pub const fn spl(&self) -> &SplRandom {
        &self.spl
    }

    /// Acessa o fluxo SPL para semear ou avançar estado.
    pub fn spl_mut(&mut self) -> &mut SplRandom {
        &mut self.spl
    }
}

impl Default for PlatinumRng {
    fn default() -> Self {
        Self::new(0, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::{Lcrng, PlatinumRng, RngError, SplRandom};

    #[test]
    fn lcrng_uses_nitro_multiplier_increment_and_high_halfword() {
        let mut rng = Lcrng::new(0x1234_5678);

        assert_eq!(rng.next_u32(), 0x0B71_C18B);
        assert_eq!(rng.next_u16(), 0x84EA);
        assert_eq!(rng.state(), 0x84EA_22A2);
        assert_eq!(rng.next_u16(), 0xD98A);
    }

    #[test]
    fn lcrng_rand_mod_matches_original_division_algorithm() {
        let mut rng = Lcrng::new(0x1234_5678);

        assert_eq!(rng.rand_mod(0), Err(RngError::ZeroModulus));
        assert_eq!(rng.state(), 0x1234_5678);
        assert_eq!(rng.rand_mod(1), Ok(0));
        assert_eq!(rng.state(), 0x1234_5678);
        assert_eq!(rng.rand_mod(10), Ok(0));
        assert_eq!(rng.state(), 0x0B71_C18B);
    }

    #[test]
    fn spl_random_uses_its_own_recurrence_and_top_bits() {
        let mut rng = SplRandom::new(0x1234_5678);

        assert_eq!(rng.next_u32(), 0x35DD_914B);
        assert_eq!(rng.next_bits(8), Ok(0x59));
        assert_eq!(rng.state(), 0x59D7_F99A);
        assert_eq!(rng.next_bits(32), Ok(0x7B29_C115));
    }

    #[test]
    fn spl_random_rejects_invalid_bit_counts_without_advancing() {
        let mut rng = SplRandom::new(0x1234_5678);

        assert_eq!(rng.next_bits(0), Err(RngError::InvalidBitCount(0)));
        assert_eq!(rng.next_bits(33), Err(RngError::InvalidBitCount(33)));
        assert_eq!(rng.state(), 0x1234_5678);
    }

    #[test]
    fn game_and_spl_rng_streams_keep_independent_seeds() {
        let mut rng = PlatinumRng::new(1, 2);

        let lcrng_state = rng.lcrng_mut().next_u32();
        let spl_state = rng.spl_mut().next_u32();

        assert_ne!(lcrng_state, spl_state);
        assert_eq!(rng.lcrng().state(), lcrng_state);
        assert_eq!(rng.spl().state(), spl_state);
    }
}
