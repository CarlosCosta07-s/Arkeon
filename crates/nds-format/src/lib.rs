//! Leitura segura e independente dos cabeçalhos de cartuchos Nintendo DS.
//!
//! Este crate não contém dados do jogo. Ele recebe bytes ou arquivos escolhidos
//! localmente pelo usuário e valida somente estruturas do formato do cartucho.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

mod blz;
mod compression;
mod huffman;
mod narc;
mod ncgr;
mod nclr;
mod nitro_resource;
mod nitrofs;
mod overlay;
mod rle;

pub use blz::{
    MAX_BLZ_APPENDED_DATA, NintendoBlzError, NintendoBlzOutput, decompress_nintendo_blz,
};
pub use compression::{
    NintendoLzError, NintendoLzFormat, NintendoLzOutput, decompress_nintendo_lz,
};
pub use huffman::{
    NintendoHuffmanError, NintendoHuffmanFormat, NintendoHuffmanOutput, decompress_nintendo_huffman,
};
pub use narc::{NarcArchive, NarcError, NarcPackError};
pub use ncgr::{NcgrError, NcgrFile, NcgrPixelFormat, NcgrTileDimensions};
pub use nclr::{
    NclrColor, NclrError, NclrFile, NclrLengthFieldMeaning, NclrPalette, NclrPaletteLayout,
};
pub use nitro_resource::{
    NitroResourceError, NitroResourceFile, NitroResourceKind, NitroResourceSection,
};
pub use nitrofs::{NitroFile, NitroFs, NitroFsError, normalize_nitrofs_path};
pub use overlay::{
    MAX_NDS_OVERLAY_TABLE_SIZE, NDS_OVERLAY_ENTRY_SIZE, NdsOverlayEntry, NdsOverlayImageError,
    NdsOverlayImagePlan, NdsOverlayPayload, NdsOverlayStagedImage, NdsOverlayStagingError,
    NdsOverlayTable, NdsOverlayTableError, OverlayProcessor,
};
pub use rle::{NintendoRleError, NintendoRleOutput, decompress_nintendo_rle};

/// Número mínimo de bytes necessários para ler o cabeçalho e seu CRC16.
pub const NDS_HEADER_LENGTH: usize = 0x160;
const HEADER_CRC_OFFSET: usize = 0x15E;
const DECLARED_ROM_SIZE_OFFSET: usize = 0x80;

/// Falhas possíveis ao interpretar ou validar um cabeçalho Nintendo DS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeaderError {
    /// O buffer recebido não contém o cabeçalho inteiro.
    TooShort {
        /// Quantidade de bytes recebidos.
        actual: usize,
        /// Quantidade mínima de bytes exigida.
        required: usize,
    },
    /// O CRC16 armazenado não corresponde ao conteúdo do cabeçalho.
    InvalidHeaderCrc {
        /// CRC armazenado no cartucho.
        stored: u16,
        /// CRC calculado a partir dos bytes recebidos.
        calculated: u16,
    },
    /// O tamanho declarado no cabeçalho é impossível para um cartucho NDS.
    InvalidDeclaredRomSize(u32),
    /// O arquivo é menor que o tamanho declarado no cabeçalho.
    FileShorterThanDeclared {
        /// Comprimento real do arquivo selecionado.
        actual: u64,
        /// Comprimento indicado pelo cabeçalho.
        declared: u32,
    },
    /// O código de jogo não pertence a uma edição de Pokémon Platinum suportada.
    UnsupportedGameCode([u8; 4]),
}

impl Display for HeaderError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort { actual, required } => write!(
                formatter,
                "cabeçalho incompleto: {actual} bytes recebidos; são necessários {required}"
            ),
            Self::InvalidHeaderCrc { stored, calculated } => write!(
                formatter,
                "CRC16 inválido: armazenado {stored:#06x}, calculado {calculated:#06x}"
            ),
            Self::InvalidDeclaredRomSize(size) => {
                write!(formatter, "tamanho declarado inválido: {size} bytes")
            }
            Self::FileShorterThanDeclared { actual, declared } => write!(
                formatter,
                "arquivo truncado: {actual} bytes disponíveis, mas o cabeçalho declara {declared}"
            ),
            Self::UnsupportedGameCode(code) => write!(
                formatter,
                "código de jogo não suportado: {}",
                String::from_utf8_lossy(code)
            ),
        }
    }
}

impl Error for HeaderError {}

/// Região de uma edição de Pokémon Platinum identificada pelo código de jogo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatinumRegion {
    /// Edição norte-americana (`CPUE`).
    UnitedStates,
    /// Edição francesa (`CPUF`).
    France,
}

impl Display for PlatinumRegion {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnitedStates => formatter.write_str("Estados Unidos"),
            Self::France => formatter.write_str("França"),
        }
    }
}

/// Identificação mínima da edição reconhecida.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumIdentity {
    /// Região inferida pelo código de jogo.
    pub region: PlatinumRegion,
    /// Revisão indicada pelo byte de versão do cabeçalho.
    pub revision: u8,
}

/// Campos do cabeçalho Nintendo DS necessários à identificação inicial.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NdsHeader {
    title: String,
    game_code: [u8; 4],
    maker_code: [u8; 2],
    unit_code: u8,
    device_capacity: u8,
    revision: u8,
    declared_rom_size: u32,
    fnt_offset: u32,
    fnt_size: u32,
    fat_offset: u32,
    fat_size: u32,
    arm9_overlay_offset: u32,
    arm9_overlay_size: u32,
    arm7_overlay_offset: u32,
    arm7_overlay_size: u32,
    stored_header_crc: u16,
    calculated_header_crc: u16,
}

impl NdsHeader {
    /// Interpreta um cabeçalho e rejeita CRC16 incorreto.
    pub fn parse(bytes: &[u8]) -> Result<Self, HeaderError> {
        if bytes.len() < NDS_HEADER_LENGTH {
            return Err(HeaderError::TooShort {
                actual: bytes.len(),
                required: NDS_HEADER_LENGTH,
            });
        }

        let stored_header_crc = read_u16_le(bytes, HEADER_CRC_OFFSET);
        let calculated_header_crc = crc16_nintendo_ds(&bytes[..HEADER_CRC_OFFSET]);
        if stored_header_crc != calculated_header_crc {
            return Err(HeaderError::InvalidHeaderCrc {
                stored: stored_header_crc,
                calculated: calculated_header_crc,
            });
        }

        let declared_rom_size = read_u32_le(bytes, DECLARED_ROM_SIZE_OFFSET);
        if declared_rom_size < NDS_HEADER_LENGTH as u32 {
            return Err(HeaderError::InvalidDeclaredRomSize(declared_rom_size));
        }

        let title = decode_ascii_field(&bytes[0x00..0x0C]);
        let game_code = bytes[0x0C..0x10]
            .try_into()
            .expect("a faixa do código possui quatro bytes");
        let maker_code = bytes[0x10..0x12]
            .try_into()
            .expect("a faixa do fabricante possui dois bytes");

        Ok(Self {
            title,
            game_code,
            maker_code,
            unit_code: bytes[0x12],
            device_capacity: bytes[0x14],
            revision: bytes[0x1E],
            declared_rom_size,
            fnt_offset: read_u32_le(bytes, 0x40),
            fnt_size: read_u32_le(bytes, 0x44),
            fat_offset: read_u32_le(bytes, 0x48),
            fat_size: read_u32_le(bytes, 0x4C),
            arm9_overlay_offset: read_u32_le(bytes, 0x50),
            arm9_overlay_size: read_u32_le(bytes, 0x54),
            arm7_overlay_offset: read_u32_le(bytes, 0x58),
            arm7_overlay_size: read_u32_le(bytes, 0x5C),
            stored_header_crc,
            calculated_header_crc,
        })
    }

    /// Nome do produto gravado no cabeçalho, sem bytes nulos finais.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Código de jogo em sua representação ASCII.
    #[must_use]
    pub fn game_code_text(&self) -> String {
        String::from_utf8_lossy(&self.game_code).into_owned()
    }

    /// Código de fabricante gravado no cabeçalho.
    #[must_use]
    pub fn maker_code(&self) -> [u8; 2] {
        self.maker_code
    }

    /// Código do tipo de unidade do cartucho.
    #[must_use]
    pub fn unit_code(&self) -> u8 {
        self.unit_code
    }

    /// Expoente de capacidade gravado no cabeçalho.
    #[must_use]
    pub fn device_capacity(&self) -> u8 {
        self.device_capacity
    }

    /// Revisão indicada pelo cabeçalho.
    #[must_use]
    pub fn revision(&self) -> u8 {
        self.revision
    }

    /// Tamanho declarado para a imagem do cartucho, em bytes.
    #[must_use]
    pub fn declared_rom_size(&self) -> u32 {
        self.declared_rom_size
    }

    /// Offset absoluto da tabela de nomes de arquivo (FNT).
    #[must_use]
    pub const fn fnt_offset(&self) -> u32 {
        self.fnt_offset
    }

    /// Tamanho da tabela de nomes de arquivo (FNT), em bytes.
    #[must_use]
    pub const fn fnt_size(&self) -> u32 {
        self.fnt_size
    }

    /// Offset absoluto da tabela de alocação de arquivos (FAT).
    #[must_use]
    pub const fn fat_offset(&self) -> u32 {
        self.fat_offset
    }

    /// Tamanho da tabela de alocação de arquivos (FAT), em bytes.
    #[must_use]
    pub const fn fat_size(&self) -> u32 {
        self.fat_size
    }

    /// Offset absoluto da tabela de overlays ARM9.
    #[must_use]
    pub const fn arm9_overlay_offset(&self) -> u32 {
        self.arm9_overlay_offset
    }

    /// Tamanho da tabela de overlays ARM9, em bytes.
    #[must_use]
    pub const fn arm9_overlay_size(&self) -> u32 {
        self.arm9_overlay_size
    }

    /// Offset absoluto da tabela de overlays ARM7.
    #[must_use]
    pub const fn arm7_overlay_offset(&self) -> u32 {
        self.arm7_overlay_offset
    }

    /// Tamanho da tabela de overlays ARM7, em bytes.
    #[must_use]
    pub const fn arm7_overlay_size(&self) -> u32 {
        self.arm7_overlay_size
    }

    /// CRC16 armazenado no cabeçalho.
    #[must_use]
    pub fn stored_header_crc(&self) -> u16 {
        self.stored_header_crc
    }

    /// CRC16 recalculado a partir dos bytes do cabeçalho.
    #[must_use]
    pub fn calculated_header_crc(&self) -> u16 {
        self.calculated_header_crc
    }

    /// Confere se o arquivo completo contém o tamanho anunciado no cabeçalho.
    pub fn validate_image_length(&self, actual_length: u64) -> Result<(), HeaderError> {
        if actual_length < u64::from(self.declared_rom_size) {
            return Err(HeaderError::FileShorterThanDeclared {
                actual: actual_length,
                declared: self.declared_rom_size,
            });
        }
        Ok(())
    }

    /// Reconhece as regiões inicialmente contempladas pelo projeto.
    pub fn pokemon_platinum_identity(&self) -> Result<PlatinumIdentity, HeaderError> {
        let region = if self.game_code == *b"CPUE" {
            PlatinumRegion::UnitedStates
        } else if self.game_code == *b"CPUF" {
            PlatinumRegion::France
        } else {
            return Err(HeaderError::UnsupportedGameCode(self.game_code));
        };

        Ok(PlatinumIdentity {
            region,
            revision: self.revision,
        })
    }
}

/// Calcula o CRC16 usado na região de cabeçalho do Nintendo DS.
#[must_use]
pub fn crc16_nintendo_ds(bytes: &[u8]) -> u16 {
    let mut crc = 0xFFFF_u16;
    for byte in bytes {
        crc ^= u16::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xA001
            } else {
                crc >> 1
            };
        }
    }
    crc
}

fn decode_ascii_field(bytes: &[u8]) -> String {
    let end = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    bytes[..end]
        .iter()
        .map(|byte| {
            if byte.is_ascii_graphic() || *byte == b' ' {
                char::from(*byte)
            } else {
                '\u{FFFD}'
            }
        })
        .collect()
}

fn read_u16_le(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn read_u32_le(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

#[cfg(test)]
mod tests {
    use super::{HeaderError, NDS_HEADER_LENGTH, NdsHeader, PlatinumRegion, crc16_nintendo_ds};

    fn synthetic_header(game_code: &[u8; 4], revision: u8) -> Vec<u8> {
        let mut bytes = vec![0_u8; NDS_HEADER_LENGTH];
        bytes[..10].copy_from_slice(b"POKEMON PL");
        bytes[0x0C..0x10].copy_from_slice(game_code);
        bytes[0x10..0x12].copy_from_slice(b"01");
        bytes[0x14] = 10;
        bytes[0x1E] = revision;
        bytes[0x80..0x84].copy_from_slice(&0x0800_0000_u32.to_le_bytes());
        let crc = crc16_nintendo_ds(&bytes[..0x15E]);
        bytes[0x15E..0x160].copy_from_slice(&crc.to_le_bytes());
        bytes
    }

    #[test]
    fn identifies_us_revision_one() {
        let bytes = synthetic_header(b"CPUE", 1);
        let header = NdsHeader::parse(&bytes).expect("cabeçalho sintético válido");
        let identity = header
            .pokemon_platinum_identity()
            .expect("código de Platinum americano");

        assert_eq!(header.title(), "POKEMON PL");
        assert_eq!(identity.region, PlatinumRegion::UnitedStates);
        assert_eq!(identity.revision, 1);
        assert_eq!(header.declared_rom_size(), 0x0800_0000);
        assert_eq!(header.fnt_offset(), 0);
        assert_eq!(header.fnt_size(), 0);
        assert_eq!(header.fat_offset(), 0);
        assert_eq!(header.fat_size(), 0);
    }

    #[test]
    fn reads_arm9_and_arm7_overlay_table_offsets_and_sizes() {
        let mut bytes = synthetic_header(b"CPUE", 1);
        bytes[0x50..0x54].copy_from_slice(&0x300_u32.to_le_bytes());
        bytes[0x54..0x58].copy_from_slice(&0x40_u32.to_le_bytes());
        bytes[0x58..0x5C].copy_from_slice(&0x340_u32.to_le_bytes());
        bytes[0x5C..0x60].copy_from_slice(&0x20_u32.to_le_bytes());
        let crc = crc16_nintendo_ds(&bytes[..0x15E]);
        bytes[0x15E..0x160].copy_from_slice(&crc.to_le_bytes());

        let header = NdsHeader::parse(&bytes).expect("cabeçalho com tabelas de overlay");
        assert_eq!(header.arm9_overlay_offset(), 0x300);
        assert_eq!(header.arm9_overlay_size(), 0x40);
        assert_eq!(header.arm7_overlay_offset(), 0x340);
        assert_eq!(header.arm7_overlay_size(), 0x20);
    }

    #[test]
    fn identifies_french_region() {
        let bytes = synthetic_header(b"CPUF", 0);
        let header = NdsHeader::parse(&bytes).expect("cabeçalho sintético válido");
        let identity = header
            .pokemon_platinum_identity()
            .expect("código de Platinum francês");
        assert_eq!(identity.region, PlatinumRegion::France);
    }

    #[test]
    fn rejects_incomplete_header() {
        let error = NdsHeader::parse(&[0_u8; 64]).expect_err("cabeçalho incompleto");
        assert_eq!(
            error,
            HeaderError::TooShort {
                actual: 64,
                required: NDS_HEADER_LENGTH,
            }
        );
    }

    #[test]
    fn rejects_corrupted_header_crc() {
        let mut bytes = synthetic_header(b"CPUE", 1);
        bytes[0x30] ^= 0x40;
        assert!(matches!(
            NdsHeader::parse(&bytes),
            Err(HeaderError::InvalidHeaderCrc { .. })
        ));
    }

    #[test]
    fn rejects_unsupported_game_code() {
        let bytes = synthetic_header(b"ABCD", 0);
        let header = NdsHeader::parse(&bytes).expect("cabeçalho válido");
        assert_eq!(
            header.pokemon_platinum_identity(),
            Err(HeaderError::UnsupportedGameCode(*b"ABCD"))
        );
    }

    #[test]
    fn rejects_truncated_image() {
        let bytes = synthetic_header(b"CPUE", 1);
        let header = NdsHeader::parse(&bytes).expect("cabeçalho válido");
        assert_eq!(
            header.validate_image_length(0x1000),
            Err(HeaderError::FileShorterThanDeclared {
                actual: 0x1000,
                declared: 0x0800_0000,
            })
        );
    }
}
