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

/// Layout ABI do footer de um bloco Normal/Boxes, medido no C upstream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveBlockFooterLayout {
    /// Tamanho total em bytes.
    pub size: usize,
    /// Alinhamento em bytes.
    pub alignment: usize,
    /// Offset de `saveCounter`.
    pub save_counter_offset: usize,
    /// Offset de `blockCounter`.
    pub block_counter_offset: usize,
    /// Offset de `size`.
    pub size_offset: usize,
    /// Offset de `signature`.
    pub signature_offset: usize,
    /// Offset de `saveBlockID`.
    pub save_block_id_offset: usize,
    /// Offset de `checksum`.
    pub checksum_offset: usize,
}

/// Layout ABI dos metadados de bloco usados para agrupar setores.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveBlockInfoLayout {
    /// Tamanho total em bytes.
    pub size: usize,
    /// Alinhamento em bytes.
    pub alignment: usize,
    /// Offset de `saveBlockID`.
    pub save_block_id_offset: usize,
    /// Offset de `sectorStartPos`.
    pub sector_start_pos_offset: usize,
    /// Offset de `sectorsInUse`.
    pub sectors_in_use_offset: usize,
    /// Offset de `offset`.
    pub offset_offset: usize,
    /// Offset de `size`.
    pub size_offset: usize,
}

/// Layout ABI dos metadados de cada página SaveTable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavePageInfoLayout {
    /// Tamanho total em bytes.
    pub size: usize,
    /// Alinhamento em bytes.
    pub alignment: usize,
    /// Offset de `pageID`.
    pub page_id_offset: usize,
    /// Offset de `size`.
    pub size_offset: usize,
    /// Offset de `location`.
    pub location_offset: usize,
    /// Offset de `checksum`.
    pub checksum_offset: usize,
    /// Offset de `blockID`.
    pub block_id_offset: usize,
}

/// Layout ABI do footer das tabelas de save extra.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveCheckFooterLayout {
    /// Tamanho total em bytes.
    pub size: usize,
    /// Alinhamento em bytes.
    pub alignment: usize,
    /// Offset de `signature`.
    pub signature_offset: usize,
    /// Offset de `saveCounter`.
    pub save_counter_offset: usize,
    /// Offset de `size`.
    pub size_offset: usize,
    /// Offset de `id`.
    pub id_offset: usize,
    /// Offset de `checksum`.
    pub checksum_offset: usize,
}

/// Constantes estruturais retiradas diretamente dos headers de SaveData.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveDataConstants {
    /// Tamanho de setor em bytes.
    pub sector_size: usize,
    /// Número máximo de páginas no corpo em memória.
    pub page_max: usize,
    /// Quantidade de blocos Normal/Boxes.
    pub block_id_max: usize,
    /// Quantidade de entradas na tabela SaveTable.
    pub table_entry_max: usize,
    /// Assinatura usada nos footers.
    pub sector_signature: u32,
    /// Extensão secundária do footer.
    pub secondary_footer_size: usize,
    /// Primeiro setor da cópia primária.
    pub primary_sector_start: usize,
    /// Primeiro setor da cópia de backup.
    pub backup_sector_start: usize,
}

/// Layouts e constantes de SaveData medidos por código C que inclui os headers upstream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveDataLayoutInfo {
    /// Layout do footer de Normal/Boxes.
    pub block_footer: SaveBlockFooterLayout,
    /// Layout da descrição de um bloco.
    pub block_info: SaveBlockInfoLayout,
    /// Layout de uma página SaveTable.
    pub page_info: SavePageInfoLayout,
    /// Layout do footer SaveCheck usado por saves extras.
    pub check_footer: SaveCheckFooterLayout,
    /// Constantes de formato do upstream.
    pub constants: SaveDataConstants,
}

#[allow(dead_code)]
#[repr(C)]
struct SaveBlockFooterAbi {
    save_counter: u32,
    block_counter: u32,
    size: u32,
    signature: u32,
    save_block_id: u8,
    checksum: u16,
}

#[allow(dead_code)]
#[repr(C)]
struct SaveBlockInfoAbi {
    save_block_id: u8,
    sector_start_pos: u8,
    sectors_in_use: u8,
    offset: u32,
    size: u32,
}

#[allow(dead_code)]
#[repr(C)]
struct SavePageInfoAbi {
    page_id: i32,
    size: u32,
    location: u32,
    checksum: u16,
    block_id: u16,
}

#[allow(dead_code)]
#[repr(C)]
struct SaveCheckFooterAbi {
    signature: u32,
    save_counter: u32,
    size: u32,
    id: u16,
    checksum: u16,
}

impl SaveDataLayoutInfo {
    fn rust_struct_layouts() -> (
        SaveBlockFooterLayout,
        SaveBlockInfoLayout,
        SavePageInfoLayout,
        SaveCheckFooterLayout,
    ) {
        (
            SaveBlockFooterLayout {
                size: size_of::<SaveBlockFooterAbi>(),
                alignment: align_of::<SaveBlockFooterAbi>(),
                save_counter_offset: offset_of!(SaveBlockFooterAbi, save_counter),
                block_counter_offset: offset_of!(SaveBlockFooterAbi, block_counter),
                size_offset: offset_of!(SaveBlockFooterAbi, size),
                signature_offset: offset_of!(SaveBlockFooterAbi, signature),
                save_block_id_offset: offset_of!(SaveBlockFooterAbi, save_block_id),
                checksum_offset: offset_of!(SaveBlockFooterAbi, checksum),
            },
            SaveBlockInfoLayout {
                size: size_of::<SaveBlockInfoAbi>(),
                alignment: align_of::<SaveBlockInfoAbi>(),
                save_block_id_offset: offset_of!(SaveBlockInfoAbi, save_block_id),
                sector_start_pos_offset: offset_of!(SaveBlockInfoAbi, sector_start_pos),
                sectors_in_use_offset: offset_of!(SaveBlockInfoAbi, sectors_in_use),
                offset_offset: offset_of!(SaveBlockInfoAbi, offset),
                size_offset: offset_of!(SaveBlockInfoAbi, size),
            },
            SavePageInfoLayout {
                size: size_of::<SavePageInfoAbi>(),
                alignment: align_of::<SavePageInfoAbi>(),
                page_id_offset: offset_of!(SavePageInfoAbi, page_id),
                size_offset: offset_of!(SavePageInfoAbi, size),
                location_offset: offset_of!(SavePageInfoAbi, location),
                checksum_offset: offset_of!(SavePageInfoAbi, checksum),
                block_id_offset: offset_of!(SavePageInfoAbi, block_id),
            },
            SaveCheckFooterLayout {
                size: size_of::<SaveCheckFooterAbi>(),
                alignment: align_of::<SaveCheckFooterAbi>(),
                signature_offset: offset_of!(SaveCheckFooterAbi, signature),
                save_counter_offset: offset_of!(SaveCheckFooterAbi, save_counter),
                size_offset: offset_of!(SaveCheckFooterAbi, size),
                id_offset: offset_of!(SaveCheckFooterAbi, id),
                checksum_offset: offset_of!(SaveCheckFooterAbi, checksum),
            },
        )
    }
}

/// Retorna os layouts e constantes medidos pelos headers reais do save.
#[must_use]
pub fn save_data_layout() -> SaveDataLayoutInfo {
    ffi::save_data_layout()
}

/// Confere se os layouts C medidos coincidem com as estruturas Rust.
#[must_use]
pub fn save_data_layout_matches_rust(layout: &SaveDataLayoutInfo) -> bool {
    let (footer, block, page, check_footer) = SaveDataLayoutInfo::rust_struct_layouts();
    layout.block_footer == footer
        && layout.block_info == block
        && layout.page_info == page
        && layout.check_footer == check_footer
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
    use super::{PlayerSaveLayoutInfo, SaveDataLayoutInfo};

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
        fn Arkeon_SaveData_Layout(values: *mut usize);
    }

    pub(super) fn save_data_layout() -> SaveDataLayoutInfo {
        const VALUE_COUNT: usize = 37;
        let mut values = [0_usize; VALUE_COUNT];

        // SAFETY: C escreve exatamente 37 valores size_t no buffer exclusivo,
        // correspondente ao contrato documentado no probe save_data_layout.c.
        unsafe { Arkeon_SaveData_Layout(values.as_mut_ptr()) };

        let mut i = 0;
        let mut next = || {
            let value = values[i];
            i += 1;
            value
        };

        SaveDataLayoutInfo {
            block_footer: super::SaveBlockFooterLayout {
                size: next(),
                alignment: next(),
                save_counter_offset: next(),
                block_counter_offset: next(),
                size_offset: next(),
                signature_offset: next(),
                save_block_id_offset: next(),
                checksum_offset: next(),
            },
            block_info: super::SaveBlockInfoLayout {
                size: next(),
                alignment: next(),
                save_block_id_offset: next(),
                sector_start_pos_offset: next(),
                sectors_in_use_offset: next(),
                offset_offset: next(),
                size_offset: next(),
            },
            page_info: super::SavePageInfoLayout {
                size: next(),
                alignment: next(),
                page_id_offset: next(),
                size_offset: next(),
                location_offset: next(),
                checksum_offset: next(),
                block_id_offset: next(),
            },
            check_footer: super::SaveCheckFooterLayout {
                size: next(),
                alignment: next(),
                signature_offset: next(),
                save_counter_offset: next(),
                size_offset: next(),
                id_offset: next(),
                checksum_offset: next(),
            },
            constants: super::SaveDataConstants {
                sector_size: next(),
                page_max: next(),
                block_id_max: next(),
                table_entry_max: next(),
                sector_signature: next() as u32,
                secondary_footer_size: next(),
                primary_sector_start: next(),
                backup_sector_start: next(),
            },
        }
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
        save_data_layout, save_data_layout_matches_rust, CoinCase, CoinSetError, MAX_COINS,
        PlayerSaveLayoutInfo, PlayerSaveView, PlayerSaveViewError, player_save_layout,
    };

    #[test]
    fn save_metadata_c_and_rust_layouts_match() {
        let layout = save_data_layout();
        assert!(save_data_layout_matches_rust(&layout));

        assert_eq!(layout.block_footer.size, 20);
        assert_eq!(layout.block_footer.alignment, 4);
        assert_eq!(layout.block_footer.save_counter_offset, 0);
        assert_eq!(layout.block_footer.block_counter_offset, 4);
        assert_eq!(layout.block_footer.size_offset, 8);
        assert_eq!(layout.block_footer.signature_offset, 12);
        assert_eq!(layout.block_footer.save_block_id_offset, 16);
        assert_eq!(layout.block_footer.checksum_offset, 18);

        assert_eq!(layout.block_info.size, 12);
        assert_eq!(layout.block_info.alignment, 4);
        assert_eq!(layout.block_info.save_block_id_offset, 0);
        assert_eq!(layout.block_info.sector_start_pos_offset, 1);
        assert_eq!(layout.block_info.sectors_in_use_offset, 2);
        assert_eq!(layout.block_info.offset_offset, 4);
        assert_eq!(layout.block_info.size_offset, 8);

        assert_eq!(layout.page_info.size, 16);
        assert_eq!(layout.page_info.alignment, 4);
        assert_eq!(layout.page_info.page_id_offset, 0);
        assert_eq!(layout.page_info.size_offset, 4);
        assert_eq!(layout.page_info.location_offset, 8);
        assert_eq!(layout.page_info.checksum_offset, 12);
        assert_eq!(layout.page_info.block_id_offset, 14);

        assert_eq!(layout.check_footer.size, 16);
        assert_eq!(layout.check_footer.alignment, 4);
        assert_eq!(layout.check_footer.signature_offset, 0);
        assert_eq!(layout.check_footer.save_counter_offset, 4);
        assert_eq!(layout.check_footer.size_offset, 8);
        assert_eq!(layout.check_footer.id_offset, 12);
        assert_eq!(layout.check_footer.checksum_offset, 14);

        assert_eq!(layout.constants.sector_size, 0x1000);
        assert_eq!(layout.constants.page_max, 32);
        assert_eq!(layout.constants.block_id_max, 2);
        assert_eq!(layout.constants.table_entry_max, 38);
        assert_eq!(layout.constants.sector_signature, 0x2006_0623);
        assert_eq!(layout.constants.secondary_footer_size, 8);
        assert_eq!(layout.constants.primary_sector_start, 0);
        assert_eq!(layout.constants.backup_sector_start, 64);
    }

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
            let mut view = PlayerSaveView::new(&mut page).expect("página PlayerSave completa");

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
