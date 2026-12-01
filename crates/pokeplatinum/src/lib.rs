//! Unidade de jogo Coins compilada a partir de pret/pokeplatinum.
//!
//! O C upstream permanece na cópia local ignorada pelo Git. Este crate fornece
//! uma fronteira Rust segura e testa o contrato da unidade original.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Limite de moedas definido pelo código original de Platinum.
pub const MAX_COINS: u16 = 50_000;

/// Estado da carteira do jogador, manipulado pelas funções C upstream.
#[derive(Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct CoinCase {
    value: u16,
}

impl CoinCase {
    /// Cria uma carteira vazia usando `Coins_Init` do código original.
    #[must_use]
    pub fn new() -> Self {
        let mut value = 0;
        ffi::init(&mut value);
        Self { value }
    }

    /// Retorna o saldo atual usando `Coins_GetValue` do código original.
    #[must_use]
    pub fn balance(&self) -> u16 {
        ffi::get(&self.value)
    }

    /// Define o saldo após validar o limite documentado pelo jogo.
    ///
    /// A função C original usa `GF_ASSERT` para valores acima de 50.000.
    /// A API Rust transforma essa pré-condição em um erro explícito.
    pub fn set(&mut self, value: u32) -> Result<(), CoinSetError> {
        if value > u32::from(MAX_COINS) {
            return Err(CoinSetError::AboveMaximum {
                requested: value,
                maximum: MAX_COINS,
            });
        }

        ffi::set(&mut self.value, value);
        Ok(())
    }

    /// Verifica se a adição é permitida pelo contrato original.
    #[must_use]
    pub fn can_add(&self, amount: u16) -> bool {
        ffi::can_add(&self.value, amount)
    }

    /// Executa `Coins_Add`, preservando exatamente sua semântica de u16.
    pub fn add(&mut self, amount: u16) -> bool {
        ffi::add(&mut self.value, amount)
    }

    /// Executa `Coins_Subtract` do código original.
    pub fn subtract(&mut self, amount: u16) -> bool {
        ffi::subtract(&mut self.value, amount)
    }
}

impl Default for CoinCase {
    fn default() -> Self {
        Self::new()
    }
}

/// Erro ao tentar definir um saldo acima do limite do jogo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoinSetError {
    /// O valor excede o máximo de moedas permitido pelo jogo.
    AboveMaximum {
        /// Saldo solicitado.
        requested: u32,
        /// Máximo permitido.
        maximum: u16,
    },
}

impl Display for CoinSetError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::AboveMaximum { requested, maximum } => {
                write!(
                    formatter,
                    "saldo {requested} excede o máximo de {maximum} moedas"
                )
            }
        }
    }
}

impl Error for CoinSetError {}

#[allow(unsafe_code)]
mod ffi {
    unsafe extern "C" {
        fn Coins_Init(coins: *mut u16);
        fn Coins_SetValue(coins: *mut u16, value: u32);
        fn Coins_GetValue(coins: *const u16) -> u16;
        fn Coins_Add(coins: *mut u16, amount: u16) -> i32;
        fn Coins_CanAdd(coins: *const u16, amount: u16) -> i32;
        fn Coins_Subtract(coins: *mut u16, amount: u16) -> i32;
    }

    pub(super) fn init(value: &mut u16) {
        // SAFETY: o ponteiro é não nulo, alinhado e exclusivo durante a chamada.
        unsafe { Coins_Init(std::ptr::from_mut(value)) };
    }

    pub(super) fn set(value: &mut u16, amount: u32) {
        // SAFETY: o ponteiro é válido e o wrapper valida amount <= MAX_COINS.
        unsafe { Coins_SetValue(std::ptr::from_mut(value), amount) };
    }

    pub(super) fn get(value: &u16) -> u16 {
        // SAFETY: a implementação upstream apenas lê o valor apontado.
        unsafe { Coins_GetValue(std::ptr::from_ref(value)) }
    }

    pub(super) fn can_add(value: &u16, amount: u16) -> bool {
        // SAFETY: a implementação upstream apenas lê o valor apontado.
        unsafe { Coins_CanAdd(std::ptr::from_ref(value), amount) != 0 }
    }

    pub(super) fn add(value: &mut u16, amount: u16) -> bool {
        // SAFETY: o ponteiro é não nulo, alinhado e exclusivo durante a chamada.
        unsafe { Coins_Add(std::ptr::from_mut(value), amount) != 0 }
    }

    pub(super) fn subtract(value: &mut u16, amount: u16) -> bool {
        // SAFETY: o ponteiro é não nulo, alinhado e exclusivo durante a chamada.
        unsafe { Coins_Subtract(std::ptr::from_mut(value), amount) != 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::{CoinCase, CoinSetError, MAX_COINS};

    #[test]
    fn initializes_to_zero_through_upstream_function() {
        assert_eq!(CoinCase::new().balance(), 0);
    }

    #[test]
    fn sets_and_reads_balance_through_upstream_functions() {
        let mut coins = CoinCase::new();
        coins.set(12_345).expect("saldo dentro do limite");
        assert_eq!(coins.balance(), 12_345);
    }

    #[test]
    fn rejects_values_above_game_limit_without_mutation() {
        let mut coins = CoinCase::new();
        coins.set(400).expect("saldo inicial");
        let original = coins.balance();

        assert_eq!(
            coins.set(u32::from(MAX_COINS) + 1),
            Err(CoinSetError::AboveMaximum {
                requested: u32::from(MAX_COINS) + 1,
                maximum: MAX_COINS,
            })
        );
        assert_eq!(coins.balance(), original);
    }

    #[test]
    fn can_add_observes_the_game_limit() {
        let mut coins = CoinCase::new();
        coins.set(40_000).expect("saldo dentro do limite");
        assert!(coins.can_add(10_000));
        assert!(!coins.can_add(10_001));
    }

    #[test]
    fn add_saturates_when_the_u16_intermediate_does_not_wrap() {
        let mut coins = CoinCase::new();
        coins.set(49_000).expect("saldo dentro do limite");
        assert!(coins.add(2_000));
        assert_eq!(coins.balance(), MAX_COINS);
    }

    #[test]
    fn preserves_upstream_u16_wrap_before_saturation_check() {
        let mut coins = CoinCase::new();
        coins.set(40_000).expect("saldo dentro do limite");
        assert!(!coins.can_add(30_000));
        assert!(coins.add(30_000));
        assert_eq!(coins.balance(), 4_464);
    }

    #[test]
    fn subtract_rejects_insufficient_balance_and_preserves_state() {
        let mut coins = CoinCase::new();
        coins.set(700).expect("saldo dentro do limite");
        assert!(!coins.subtract(701));
        assert_eq!(coins.balance(), 700);
        assert!(coins.subtract(200));
        assert_eq!(coins.balance(), 500);
    }
}
