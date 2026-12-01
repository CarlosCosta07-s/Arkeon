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

/// Calcula CRC-16/CCITT usado pelo NitroSDK em `MATH_CalcCRC16CCITT`.
///
/// Parâmetros do upstream: polinômio 0x1021, valor inicial 0xFFFF,
/// processamento MSB-first, sem reflexão e sem XOR final.
#[must_use]
pub fn crc16_ccitt(bytes: &[u8]) -> u16 {
    let mut crc = 0xFFFF_u16;
    for &byte in bytes {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            crc = if (crc & 0x8000) != 0 {
                crc.wrapping_shl(1) ^ 0x1021
            } else {
                crc.wrapping_shl(1)
            };
        }
    }
    crc
}

/// Campos estruturais de um footer de bloco Normal/Boxes já verificado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveBlockFooter {
    /// Contador global de gravações.
    pub save_counter: u32,
    /// Contador da gravação deste bloco.
    pub block_counter: u32,
    /// Tamanho lógico do bloco, incluindo o footer.
    pub size: u32,
    /// Assinatura de setor definida pelo NitroSDK.
    pub signature: u32,
    /// Identificador do bloco Normal ou Boxes.
    pub save_block_id: u8,
    /// CRC16 do conteúdo do bloco anterior ao footer.
    pub checksum: u16,
}

impl SaveBlockFooter {
    /// Analisa um bloco já reconstruído para seu tamanho lógico exato e valida
    /// layout, tamanho, assinatura, ID e CRC16 usando o contrato de Platinum.
    ///
    /// A fatia precisa começar no primeiro byte do bloco e terminar no último
    /// byte lógico do footer. Não passe setores com padding nem um arquivo .sav
    /// bruto: a reconstrução dos setores e a seleção da cópia ainda pertencem
    /// ao leitor de SaveData.
    pub fn parse(block_bytes: &[u8], expected_block_id: u8) -> Result<Self, SaveBlockFooterError> {
        let layout = save_data_layout();
        let rust_footer_layout = SaveDataLayoutInfo::rust_struct_layouts().0;
        if layout.block_footer != rust_footer_layout {
            return Err(SaveBlockFooterError::LayoutMismatch {
                c_size: layout.block_footer.size,
                c_alignment: layout.block_footer.alignment,
                rust_size: rust_footer_layout.size,
                rust_alignment: rust_footer_layout.alignment,
            });
        }

        let footer_size = layout.block_footer.size;
        if block_bytes.len() < footer_size {
            return Err(SaveBlockFooterError::BlockTooShort {
                actual: block_bytes.len(),
                required: footer_size,
            });
        }

        let actual_size =
            u32::try_from(block_bytes.len()).map_err(|_| SaveBlockFooterError::BlockTooLarge {
                actual: block_bytes.len(),
            })?;
        let footer_start = block_bytes.len() - footer_size;
        let footer = &block_bytes[footer_start..];

        let save_counter = read_u32_le(footer, layout.block_footer.save_counter_offset).ok_or(
            SaveBlockFooterError::InvalidFieldOffset {
                offset: layout.block_footer.save_counter_offset,
                width: 4,
                footer_size,
            },
        )?;
        let block_counter = read_u32_le(footer, layout.block_footer.block_counter_offset).ok_or(
            SaveBlockFooterError::InvalidFieldOffset {
                offset: layout.block_footer.block_counter_offset,
                width: 4,
                footer_size,
            },
        )?;
        let declared_size = read_u32_le(footer, layout.block_footer.size_offset).ok_or(
            SaveBlockFooterError::InvalidFieldOffset {
                offset: layout.block_footer.size_offset,
                width: 4,
                footer_size,
            },
        )?;
        let signature = read_u32_le(footer, layout.block_footer.signature_offset).ok_or(
            SaveBlockFooterError::InvalidFieldOffset {
                offset: layout.block_footer.signature_offset,
                width: 4,
                footer_size,
            },
        )?;
        let save_block_id = *footer.get(layout.block_footer.save_block_id_offset).ok_or(
            SaveBlockFooterError::InvalidFieldOffset {
                offset: layout.block_footer.save_block_id_offset,
                width: 1,
                footer_size,
            },
        )?;
        let checksum = read_u16_le(footer, layout.block_footer.checksum_offset).ok_or(
            SaveBlockFooterError::InvalidFieldOffset {
                offset: layout.block_footer.checksum_offset,
                width: 2,
                footer_size,
            },
        )?;

        if declared_size != actual_size {
            return Err(SaveBlockFooterError::SizeMismatch {
                declared: declared_size,
                actual: actual_size,
            });
        }

        if signature != layout.constants.sector_signature {
            return Err(SaveBlockFooterError::SignatureMismatch {
                found: signature,
                expected: layout.constants.sector_signature,
            });
        }

        if save_block_id != expected_block_id {
            return Err(SaveBlockFooterError::BlockIdMismatch {
                found: save_block_id,
                expected: expected_block_id,
            });
        }

        let computed_checksum = crc16_ccitt(&block_bytes[..footer_start]);
        if checksum != computed_checksum {
            return Err(SaveBlockFooterError::ChecksumMismatch {
                stored: checksum,
                computed: computed_checksum,
            });
        }

        Ok(Self {
            save_counter,
            block_counter,
            size: declared_size,
            signature,
            save_block_id,
            checksum,
        })
    }
}

fn read_u16_le(bytes: &[u8], offset: usize) -> Option<u16> {
    let end = offset.checked_add(2)?;
    let field = bytes.get(offset..end)?;
    Some(u16::from_le_bytes([field[0], field[1]]))
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Option<u32> {
    let end = offset.checked_add(4)?;
    let field = bytes.get(offset..end)?;
    Some(u32::from_le_bytes([field[0], field[1], field[2], field[3]]))
}

/// Erros de validação estrutural e de checksum do footer de SaveData.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveBlockFooterError {
    /// O layout C do upstream divergiu da representação Rust.
    LayoutMismatch {
        /// Tamanho medido pelo compilador C.
        c_size: usize,
        /// Alinhamento medido pelo compilador C.
        c_alignment: usize,
        /// Tamanho da representação Rust.
        rust_size: usize,
        /// Alinhamento da representação Rust.
        rust_alignment: usize,
    },
    /// O buffer não contém nem mesmo o footer completo.
    BlockTooShort {
        /// Bytes recebidos.
        actual: usize,
        /// Bytes mínimos necessários.
        required: usize,
    },
    /// O tamanho lógico não cabe no campo u32 do upstream.
    BlockTooLarge {
        /// Tamanho recebido.
        actual: usize,
    },
    /// O campo size do footer difere do tamanho da fatia.
    SizeMismatch {
        /// Tamanho informado pelo footer.
        declared: u32,
        /// Tamanho lógico da fatia.
        actual: u32,
    },
    /// A assinatura não corresponde ao valor do NitroSDK.
    SignatureMismatch {
        /// Assinatura lida.
        found: u32,
        /// Assinatura esperada.
        expected: u32,
    },
    /// O ID do footer não corresponde ao bloco esperado.
    BlockIdMismatch {
        /// ID lido.
        found: u8,
        /// ID esperado.
        expected: u8,
    },
    /// O campo excede os limites do footer segundo o layout medido.
    InvalidFieldOffset {
        /// Offset inválido.
        offset: usize,
        /// Largura do campo.
        width: usize,
        /// Tamanho medido do footer.
        footer_size: usize,
    },
    /// CRC16 armazenado diferente do checksum calculado.
    ChecksumMismatch {
        /// CRC16 do footer.
        stored: u16,
        /// CRC16 calculado sobre o bloco antes do footer.
        computed: u16,
    },
}

impl Display for SaveBlockFooterError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::LayoutMismatch {
                c_size,
                c_alignment,
                rust_size,
                rust_alignment,
            } => write!(
                formatter,
                "layout SaveBlockFooter incompatível: C size/alignment {c_size}/{c_alignment}, Rust {rust_size}/{rust_alignment}"
            ),
            Self::BlockTooShort { actual, required } => write!(
                formatter,
                "bloco SaveData truncado: {actual} bytes disponíveis, {required} necessários"
            ),
            Self::BlockTooLarge { actual } => {
                write!(
                    formatter,
                    "bloco SaveData possui {actual} bytes e excede o limite u32"
                )
            }
            Self::SizeMismatch { declared, actual } => write!(
                formatter,
                "tamanho do footer divergente: declarado {declared}, recebido {actual}"
            ),
            Self::SignatureMismatch { found, expected } => write!(
                formatter,
                "assinatura de SaveData inválida: {found:#010x}, esperada {expected:#010x}"
            ),
            Self::BlockIdMismatch { found, expected } => write!(
                formatter,
                "ID de bloco SaveData inválido: {found}, esperado {expected}"
            ),
            Self::InvalidFieldOffset {
                offset,
                width,
                footer_size,
            } => write!(
                formatter,
                "campo de footer fora dos limites: offset {offset}, largura {width}, footer {footer_size}"
            ),
            Self::ChecksumMismatch { stored, computed } => write!(
                formatter,
                "CRC16 de SaveData inválido: armazenado {stored:#06x}, calculado {computed:#06x}"
            ),
        }
    }
}

impl Error for SaveBlockFooterError {}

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
        CoinCase, CoinSetError, MAX_COINS, PlayerSaveLayoutInfo, PlayerSaveView,
        PlayerSaveViewError, SaveBlockFooter, SaveBlockFooterError, crc16_ccitt,
        player_save_layout, save_data_layout, save_data_layout_matches_rust,
    };

    fn synthetic_save_block(block_id: u8) -> Vec<u8> {
        let layout = save_data_layout();
        let footer_layout = layout.block_footer;
        let mut block = (0_u8..48).collect::<Vec<_>>();
        let block_size = block.len() + footer_layout.size;
        let mut footer = vec![0_u8; footer_layout.size];

        let write_u32 = |target: &mut [u8], offset: usize, value: u32| {
            target[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        };
        write_u32(&mut footer, footer_layout.save_counter_offset, 12_345);
        write_u32(&mut footer, footer_layout.block_counter_offset, 67);
        write_u32(&mut footer, footer_layout.size_offset, block_size as u32);
        write_u32(
            &mut footer,
            footer_layout.signature_offset,
            layout.constants.sector_signature,
        );
        footer[footer_layout.save_block_id_offset] = block_id;
        let checksum = crc16_ccitt(&block);
        footer[footer_layout.checksum_offset..footer_layout.checksum_offset + 2]
            .copy_from_slice(&checksum.to_le_bytes());
        block.extend_from_slice(&footer);
        block
    }

    #[test]
    fn nitro_sdk_crc16_ccitt_matches_standard_check_vector() {
        assert_eq!(crc16_ccitt(b"123456789"), 0x29B1);
    }

    #[test]
    fn save_block_footer_accepts_valid_reconstructed_block() {
        let block = synthetic_save_block(0);
        let footer = SaveBlockFooter::parse(&block, 0).expect("footer válido");

        assert_eq!(footer.save_counter, 12_345);
        assert_eq!(footer.block_counter, 67);
        assert_eq!(footer.size as usize, block.len());
        assert_eq!(footer.signature, 0x2006_0623);
        assert_eq!(footer.save_block_id, 0);
        assert_eq!(footer.checksum, crc16_ccitt(&block[..block.len() - 20]));
    }

    #[test]
    fn save_block_footer_rejects_truncated_block() {
        assert_eq!(
            SaveBlockFooter::parse(&[0_u8; 19], 0),
            Err(SaveBlockFooterError::BlockTooShort {
                actual: 19,
                required: 20,
            })
        );
    }

    #[test]
    fn save_block_footer_rejects_declared_size_mismatch() {
        let mut block = synthetic_save_block(0);
        let layout = save_data_layout().block_footer;
        let footer_start = block.len() - layout.size;
        block[footer_start + layout.size_offset..footer_start + layout.size_offset + 4]
            .copy_from_slice(&1_u32.to_le_bytes());

        assert_eq!(
            SaveBlockFooter::parse(&block, 0),
            Err(SaveBlockFooterError::SizeMismatch {
                declared: 1,
                actual: block.len() as u32,
            })
        );
    }

    #[test]
    fn save_block_footer_rejects_wrong_signature_and_block_id() {
        let mut block = synthetic_save_block(0);
        let layout = save_data_layout().block_footer;
        let footer_start = block.len() - layout.size;
        block[footer_start + layout.signature_offset] ^= 0x01;

        assert!(matches!(
            SaveBlockFooter::parse(&block, 0),
            Err(SaveBlockFooterError::SignatureMismatch { .. })
        ));

        let block = synthetic_save_block(1);
        assert_eq!(
            SaveBlockFooter::parse(&block, 0),
            Err(SaveBlockFooterError::BlockIdMismatch {
                found: 1,
                expected: 0,
            })
        );
    }

    #[test]
    fn save_block_footer_rejects_checksum_mismatch() {
        let mut block = synthetic_save_block(0);
        block[0] ^= 0x80;

        assert!(matches!(
            SaveBlockFooter::parse(&block, 0),
            Err(SaveBlockFooterError::ChecksumMismatch { .. })
        ));
    }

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
