//! Unidades de jogo compiladas a partir de pret/pokeplatinum.
//!
//! O C upstream permanece na cópia local ignorada pelo Git. Este crate fornece
//! fronteiras Rust seguras para as funções originais e para páginas PlayerSave.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::mem::{align_of, offset_of, size_of};

/// Limite de moedas definido pelo código original de Platinum.
pub const MAX_COINS: u16 = 50_000;

/// Layout C medido diretamente pelos headers upstream e pelo compilador C host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerSaveLayoutInfo {
    /// Tamanho total de PlayerSave em bytes.
    pub size: usize,
    /// Alinhamento de PlayerSave em bytes.
    pub alignment: usize,
    /// Offset do campo Options.
    pub options_offset: usize,
    /// Offset da estrutura TrainerInfo.
    pub trainer_info_offset: usize,
    /// Offset do campo de moedas.
    pub coins_offset: usize,
    /// Offset da estrutura PlayTime.
    pub play_time_offset: usize,
    /// Offset dos dois bytes finais de padding.
    pub trailing_padding_offset: usize,
}

#[allow(dead_code)]
#[repr(C)]
struct TrainerInfoAbi {
    name: [u16; 8],
    id: u32,
    money: u32,
    gender: u8,
    language: u8,
    badge_mask: u8,
    appearance: u8,
    game_code: u8,
    story_flags: u8,
}

#[allow(dead_code)]
#[repr(C)]
struct PlayTimeAbi {
    hours: u16,
    minutes: u8,
    seconds: u8,
}

#[allow(dead_code)]
#[repr(C)]
struct PlayerSaveAbi {
    options: u16,
    vanilla_padding_02: [u8; 2],
    info: TrainerInfoAbi,
    coins: u16,
    play_time: PlayTimeAbi,
    padding_2a: [u8; 2],
}

impl PlayerSaveLayoutInfo {
    fn rust() -> Self {
        Self {
            size: size_of::<PlayerSaveAbi>(),
            alignment: align_of::<PlayerSaveAbi>(),
            options_offset: offset_of!(PlayerSaveAbi, options),
            trainer_info_offset: offset_of!(PlayerSaveAbi, info),
            coins_offset: offset_of!(PlayerSaveAbi, coins),
            play_time_offset: offset_of!(PlayerSaveAbi, play_time),
            trailing_padding_offset: offset_of!(PlayerSaveAbi, padding_2a),
        }
    }
}

/// Retorna o layout de PlayerSave medido pelo compilador C no alvo atual.
///
/// O resultado deve coincidir com a representação Rust antes que a visualização
/// segura permita acessar bytes de uma página PlayerSave.
#[must_use]
pub fn player_save_layout() -> PlayerSaveLayoutInfo {
    ffi::player_save_layout()
}

/// Visualização limitada de uma entrada PlayerSave já isolada pelo leitor de save.
///
/// Não procura a página no arquivo bruto, não valida footers de setores e não
/// substitui o parser de SaveData. Só acessa coins depois que a camada de dados
/// entregar a página correta e o layout C/Rust for confirmado.
pub struct PlayerSaveView<'a> {
    bytes: &'a mut [u8],
    layout: PlayerSaveLayoutInfo,
}

impl<'a> PlayerSaveView<'a> {
    /// Cria uma visualização após conferir ABI C/Rust e o tamanho da página.
    pub fn new(bytes: &'a mut [u8]) -> Result<Self, PlayerSaveViewError> {
        let c_layout = player_save_layout();
        let rust_layout = PlayerSaveLayoutInfo::rust();

        if c_layout != rust_layout {
            return Err(PlayerSaveViewError::LayoutMismatch {
                c_layout,
                rust_layout,
            });
        }

        if bytes.len() < c_layout.size {
            return Err(PlayerSaveViewError::PageTooShort {
                actual: bytes.len(),
                required: c_layout.size,
            });
        }

        Ok(Self {
            bytes,
            layout: c_layout,
        })
    }

    /// Lê o campo coins no formato little-endian do Nintendo DS.
    #[must_use]
    pub fn coin_balance(&self) -> u16 {
        let offset = self.layout.coins_offset;
        u16::from_le_bytes([self.bytes[offset], self.bytes[offset + 1]])
    }

    /// Atualiza somente o campo coins, mantendo os demais bytes da página.
    pub fn set_coin_balance(&mut self, value: u16) -> Result<(), CoinSetError> {
        if value > MAX_COINS {
            return Err(CoinSetError::AboveMaximum {
                requested: u32::from(value),
                maximum: MAX_COINS,
            });
        }

        let offset = self.layout.coins_offset;
        self.bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }
}

/// Erro ao criar uma visualização segura de PlayerSave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerSaveViewError {
    /// O layout medido em C não corresponde à representação Rust.
    LayoutMismatch {
        /// Layout obtido por sizeof/_Alignof/offsetof em C.
        c_layout: PlayerSaveLayoutInfo,
        /// Layout calculado pelo compilador Rust.
        rust_layout: PlayerSaveLayoutInfo,
    },
    /// A fatia não contém uma estrutura PlayerSave completa.
    PageTooShort {
        /// Bytes recebidos.
        actual: usize,
        /// Bytes necessários.
        required: usize,
    },
}

impl Display for PlayerSaveViewError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::LayoutMismatch {
                c_layout,
                rust_layout,
            } => write!(
                formatter,
                "layout PlayerSave incompatível entre C ({c_layout:?}) e Rust ({rust_layout:?})"
            ),
            Self::PageTooShort { actual, required } => write!(
                formatter,
                "página PlayerSave truncada: {actual} bytes disponíveis, {required} necessários"
            ),
        }
    }
}

impl Error for PlayerSaveViewError {}

/// Estado da carteira do jogador, manipulado pelas funções C upstream.
#[derive(Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct CoinCase {
    value: u16,
}

impl CoinCase {
    /// Cria uma carteira vazia usando a função Coins_Init do código original.
    #[must_use]
    pub fn new() -> Self {
        let mut value = 0;
        ffi::init(&mut value);
        Self { value }
    }

    /// Retorna o saldo atual usando a função Coins_GetValue do código original.
    #[must_use]
    pub fn balance(&self) -> u16 {
        ffi::get(&self.value)
    }

    /// Define o saldo após validar o limite documentado pelo jogo.
    ///
    /// A função C original usa GF_ASSERT para valores acima de 50.000.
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

    /// Executa Coins_Add, preservando exatamente sua semântica de u16.
    pub fn add(&mut self, amount: u16) -> bool {
        ffi::add(&mut self.value, amount)
    }

    /// Executa Coins_Subtract do código original.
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
    use super::PlayerSaveLayoutInfo;

    unsafe extern "C" {
        fn Coins_Init(coins: *mut u16);
        fn Coins_SetValue(coins: *mut u16, value: u32);
        fn Coins_GetValue(coins: *const u16) -> u16;
        fn Coins_Add(coins: *mut u16, amount: u16) -> i32;
        fn Coins_CanAdd(coins: *const u16, amount: u16) -> i32;
        fn Coins_Subtract(coins: *mut u16, amount: u16) -> i32;

        fn Arkeon_PlayerSave_Size() -> usize;
        fn Arkeon_PlayerSave_Alignment() -> usize;
        fn Arkeon_PlayerSave_Options_Offset() -> usize;
        fn Arkeon_PlayerSave_TrainerInfo_Offset() -> usize;
        fn Arkeon_PlayerSave_Coins_Offset() -> usize;
        fn Arkeon_PlayerSave_PlayTime_Offset() -> usize;
        fn Arkeon_PlayerSave_TrailingPadding_Offset() -> usize;
    }

    pub(super) fn player_save_layout() -> PlayerSaveLayoutInfo {
        // SAFETY: as funções C consultam somente sizeof, _Alignof e offsetof.
        unsafe {
            PlayerSaveLayoutInfo {
                size: Arkeon_PlayerSave_Size(),
                alignment: Arkeon_PlayerSave_Alignment(),
                options_offset: Arkeon_PlayerSave_Options_Offset(),
                trainer_info_offset: Arkeon_PlayerSave_TrainerInfo_Offset(),
                coins_offset: Arkeon_PlayerSave_Coins_Offset(),
                play_time_offset: Arkeon_PlayerSave_PlayTime_Offset(),
                trailing_padding_offset: Arkeon_PlayerSave_TrailingPadding_Offset(),
            }
        }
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
    use super::{
        CoinCase, CoinSetError, MAX_COINS, PlayerSaveLayoutInfo, PlayerSaveView,
        PlayerSaveViewError, player_save_layout,
    };

    #[test]
    fn c_headers_and_rust_agree_on_player_save_layout() {
        let layout = player_save_layout();
        assert_eq!(layout, PlayerSaveLayoutInfo::rust());
        assert_eq!(layout.size, 44);
        assert_eq!(layout.alignment, 4);
        assert_eq!(layout.options_offset, 0);
        assert_eq!(layout.trainer_info_offset, 4);
        assert_eq!(layout.coins_offset, 36);
        assert_eq!(layout.play_time_offset, 38);
        assert_eq!(layout.trailing_padding_offset, 42);
    }

    #[test]
    fn player_save_view_reads_and_writes_only_the_coins_field() {
        let layout = player_save_layout();
        let mut page = vec![0xA5; layout.size];
        {
            let mut view =
                PlayerSaveView::new(&mut page).expect("página PlayerSave completa");

            assert_eq!(view.coin_balance(), 0xA5A5);
            view.set_coin_balance(12_345).expect("saldo válido");
            assert_eq!(view.coin_balance(), 12_345);
        }

        assert_eq!(
            &page[layout.coins_offset..layout.coins_offset + 2],
            &[0x39, 0x30]
        );
        assert_eq!(page[0], 0xA5);
        assert_eq!(page[layout.coins_offset + 2], 0xA5);
    }

    #[test]
    fn player_save_view_rejects_truncated_pages() {
        let mut page = [0_u8; 43];
        assert_eq!(
            PlayerSaveView::new(&mut page).err(),
            Some(PlayerSaveViewError::PageTooShort {
                actual: 43,
                required: 44,
            })
        );
    }

    #[test]
    fn player_save_view_rejects_invalid_balance_without_mutation() {
        let layout = player_save_layout();
        let mut page = vec![0_u8; layout.size];
        let mut view = PlayerSaveView::new(&mut page).expect("página PlayerSave completa");

        view.set_coin_balance(50_000)
            .expect("saldo máximo permitido");
        assert_eq!(
            view.set_coin_balance(50_001),
            Err(CoinSetError::AboveMaximum {
                requested: 50_001,
                maximum: 50_000,
            })
        );
        assert_eq!(view.coin_balance(), 50_000);
    }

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
