//! Leitura segura e independente dos cabeçalhos de cartuchos Nintendo DS.
//!
//! Este crate não contém dados do jogo. Ele recebe bytes ou arquivos escolhidos
//! localmente pelo usuário e valida somente estruturas do formato do cartucho.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

mod blz;
mod cartridge_assessment;
mod compression;
mod huffman;
mod message_bank;
mod module_params;
mod nanr;
mod nanr_player;
mod narc;
mod ncer;
mod ncgr;
mod nclr;
mod nitro_resource;
mod nitrofs;
mod nmcr;
mod overlay;
mod pcm_envelope;
mod psg_voice;
mod rle;
mod sbnk;
mod sdat;
mod sdat_audio;
mod sdat_audio_runtime;
mod sdat_channel_allocator;
mod sdat_group;
mod sdat_metadata;
mod sdat_mixer;
mod sdat_player;
mod sdat_track_pool;
mod sdat_voice;
mod sseq;
mod sseq_frames;
mod sseq_timeline;
mod sseq_variables;
mod swar;
mod swav;
mod swav_voice;

pub use blz::{
    MAX_BLZ_APPENDED_DATA, NintendoBlzError, NintendoBlzOutput, decompress_nintendo_blz,
};
pub use cartridge_assessment::{
    CartridgeAssessment, CartridgeAssessmentError, CartridgeVerdict, KnownImageFingerprint,
    Sha1Digest, Sha1Hasher, assess_platinum_image,
};
pub use compression::{
    NintendoLzError, NintendoLzFormat, NintendoLzOutput, decompress_nintendo_lz,
};
pub use huffman::{
    NintendoHuffmanError, NintendoHuffmanFormat, NintendoHuffmanOutput, decompress_nintendo_huffman,
};
pub use message_bank::{MessageBank, MessageBankError};
pub use module_params::{
    MAX_NDS_ARM9_COPY_SECTIONS, NDS_ARM9_MODULE_MARKER_OFFSET, NDS_ARM9_MODULE_PARAMS_SIZE,
    NdsArm9CopySection, NdsArm9MemoryFootprint, NdsArm9MemoryFootprintError, NdsArm9ModuleParams,
    NdsArm9ModuleParamsError, NdsArm9ResidentRange, NdsArm9ResidentRangeSource,
    PLATINUM_MAIN_ARENA_ALIGNMENT, PLATINUM_SDK_TS_DTCM_BASE, PLATINUM_SDK_TS_DTCM_END,
    PLATINUM_SDK_TS_DTCM_SIZE, PLATINUM_SDK_TS_IRQ_STACK_END, PLATINUM_SDK_TS_IRQ_STACK_SIZE,
    PLATINUM_SDK_TS_IRQ_STACK_START, PLATINUM_SDK_TS_MAIN_RAM_END,
    PLATINUM_SDK_TS_MAIN_RAM_PHYSICAL_END, PLATINUM_SDK_TS_MAIN_RAM_PHYSICAL_SIZE,
    PLATINUM_SDK_TS_MAIN_RAM_SIZE, PLATINUM_SDK_TS_MAIN_RAM_START,
    PLATINUM_SDK_TS_SYSTEM_STACK_SIZE, PLATINUM_SDK_TS_SYSTEM_STACK_START,
    PlatinumSdkTsDtcMemoryBackingError, PlatinumSdkTsDtcMemoryLayout,
    PlatinumSdkTsDtcMemoryLayoutError, PlatinumSdkTsMainArenaLayout,
    PlatinumSdkTsMainMemoryBackingError,
};
pub use nanr::{
    NanrAnimationType, NanrCellType, NanrError, NanrFile, NanrFrame, NanrFrameProperty,
    NanrLoopMode, NanrSequence,
};
pub use nanr_player::{
    NanrCellFrame, NanrCellResolveError, NanrMultiCellFrame, NanrPlaybackDirection,
    NanrPlaybackPosition, NanrPlayer, NanrPlayerError,
};
pub use narc::{NarcArchive, NarcError, NarcPackError};
pub use ncer::{
    NcerCell, NcerCellBounds, NcerError, NcerFile, NcerObjectAttribute, NcerObjectDimensions,
    NcerObjectIter,
};
pub use ncgr::{NcgrError, NcgrFile, NcgrPixelFormat, NcgrTileDimensions};
pub use nclr::{
    NclrColor, NclrError, NclrFile, NclrLengthFieldMeaning, NclrPalette, NclrPaletteLayout,
};
pub use nitro_resource::{
    NitroResourceError, NitroResourceFile, NitroResourceKind, NitroResourceSection,
};
pub use nitrofs::{NitroFile, NitroFs, NitroFsError, normalize_nitrofs_path};
pub use nmcr::{NmcrError, NmcrFile, NmcrFrameMode, NmcrMultiCell, NmcrMultiCellProperty};
pub use overlay::{
    MAX_NDS_OVERLAY_TABLE_SIZE, NDS_OVERLAY_ENTRY_SIZE, NdsOverlayEntry, NdsOverlayImageError,
    NdsOverlayImagePlan, NdsOverlayPayload, NdsOverlayStagedImage, NdsOverlayStagingError,
    NdsOverlayTable, NdsOverlayTableError, OverlayProcessor,
};
pub use pcm_envelope::{PcmAdsrConfig, PcmAdsrEnvelope, PcmAdsrError};
pub use psg_voice::{
    DS_SOUND_TIMER_CLOCK_HZ, MAX_PSG_CHANNEL_TIMER_RATE_HZ, PsgChannelTimer, PsgNoiseVoice,
    PsgSquareVoice, PsgVoiceError,
};
pub use rle::{NintendoRleError, NintendoRleOutput, decompress_nintendo_rle};
pub use sbnk::{
    MAX_SBNK_INSTRUMENTS, SbnkError, SbnkFile, SbnkInstrument, SbnkInstrumentEntry,
    SbnkInstrumentType, SbnkNoteInfo, SbnkNoteRegion, SbnkNoteSelection,
};
pub use sdat::{SdatArchive, SdatBlock, SdatBlockKind, SdatError, SdatFileEntry, SdatResourceKind};
pub use sdat_audio::{
    SdatAdsrError, SdatAdsrParameters, SdatAudioError, SdatPsgKind, SdatResolvedNote,
    SdatSequenceAudioResolver, SdatTimelineNote,
};
pub use sdat_audio_runtime::{
    SdatAudioRuntime, SdatAudioRuntimeAllocation, SdatAudioRuntimeError, SdatRuntimeVoiceReference,
};
pub use sdat_channel_allocator::{
    DS_AUDIO_CHANNEL_COUNT, DsAudioChannelAllocation, DsAudioChannelAllocator, DsAudioChannelClass,
    DsAudioChannelError, DsAudioChannelHandle, DsAudioChannelRequest,
};
pub use sdat_group::{SdatGroupError, SdatGroupResource, SdatGroupResourceKind};
pub use sdat_metadata::{
    SdatInfo, SdatInfoEntry, SdatInfoTable, SdatMetadataError, SdatRecordKind,
    SdatSequenceArchiveSymbol, SdatSymbolEntry, SdatSymbolTable, SdatSymbols,
};
pub use sdat_mixer::{
    SDAT_MIXER_INITIAL_VOICE_CAPACITY, SdatMixParameters, SdatMixerError, SdatStereoMixer,
    SdatVoiceHandle,
};
pub use sdat_player::{
    SDAT_ENGINE_SEQUENCE_CAPACITY, SDAT_HARDWARE_CHANNEL_COUNT, SdatAudioEngine,
    SdatAudioEngineError, SdatPlayerControlState, SdatPlayerError, SdatPlayerGroupError,
    SdatPlayerMuteMode, SdatSequencePlayer, render_sdat_players,
};
pub use sdat_track_pool::{
    SDAT_SEQUENCE_TRACK_COUNT, SDAT_SHARED_TRACK_COUNT, SdatTrackHandle, SdatTrackPool,
    SdatTrackPoolError,
};
pub use sdat_voice::{SdatAudioVoice, SdatAudioVoiceKind, SdatVoiceError};
pub use sseq::{
    MAX_SSEQ_VARIABLE_LENGTH_BYTES, SseqCommand, SseqCommandKind, SseqComparison, SseqError,
    SseqFile, SseqOperandSource, SseqParameter, SseqVariableOperation,
};
pub use sseq_frames::{SseqFrameError, SseqFrameEvent, SseqFrameTimeline};
pub use sseq_timeline::{
    SSEQ_TRACK_COUNT, SseqAdsrOverrides, SseqRunLimits, SseqTimeline, SseqTimelineError,
    SseqTimelineEvent,
};
pub use sseq_variables::{SSEQ_FIRST_GLOBAL_VARIABLE, SSEQ_VARIABLE_COUNT, SseqVariables};
pub use swar::{MAX_SWAR_SAMPLES, SwarArchive, SwarError, SwarSampleEntry};
pub use swav::{
    MAX_SWAV_DECODED_SAMPLES, SwavEncoding, SwavError, SwavFile, SwavPlaybackCursor, SwavSample,
};
pub use swav_voice::{MAX_SWAV_VOICE_SOURCE_STEP, SwavPcmVoice, SwavVoiceError};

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
    /// Uma região declarada no cabeçalho ultrapassa a imagem ou invade o cabeçalho.
    InvalidImageRegion {
        /// Nome da região estrutural.
        region: &'static str,
        /// Offset absoluto na imagem.
        offset: u32,
        /// Comprimento em bytes.
        size: u32,
        /// Comprimento declarado para a imagem.
        declared: u32,
    },
    /// Uma tabela possui comprimento incompatível com o tamanho de suas entradas.
    InvalidImageTableLength {
        /// Nome da tabela estrutural.
        region: &'static str,
        /// Comprimento em bytes.
        size: u32,
        /// Tamanho exigido para cada entrada.
        entry_size: u32,
    },
    /// Uma tabela é menor que o seu cabeçalho estrutural mínimo.
    ImageTableTooSmall {
        /// Nome da tabela estrutural.
        region: &'static str,
        /// Comprimento encontrado em bytes.
        actual: u32,
        /// Comprimento mínimo em bytes.
        minimum: u32,
    },
    /// A tabela FAT ou FNT necessária está vazia.
    EmptyNitroFsTable(&'static str),
    /// As regiões FAT e FNT ocupam bytes em comum na imagem.
    OverlappingNitroFsTables,
    /// O código de jogo não pertence a uma edição de Pokémon Platinum suportada.
    UnsupportedGameCode([u8; 4]),
    /// A imagem principal ARM9/ARM7 está vazia.
    EmptyProgramRegion(&'static str),
    /// A região carregada em memória pelo programa ARM9/ARM7 excede o espaço de endereçamento.
    ProgramAddressRangeOverflow {
        /// Identifica qual programa declarou a região inválida.
        region: &'static str,
        /// Endereço inicial declarado para a região carregada.
        load_address: u32,
        /// Comprimento da região em bytes.
        size: u32,
    },
    /// O ponto de entrada não pertence à imagem carregada pelo respectivo processador.
    InvalidProgramEntryPoint {
        /// Identifica qual programa declarou o ponto de entrada.
        region: &'static str,
        /// Endereço de entrada ARM/Thumb declarado no cabeçalho.
        entry_address: u32,
        /// Endereço inicial declarado para a imagem carregada.
        load_address: u32,
        /// Comprimento da imagem carregada em bytes.
        size: u32,
    },
    /// Duas regiões físicas distintas do cartucho ocupam os mesmos bytes.
    OverlappingImageRegions {
        /// Nome da primeira região física sobreposta.
        first: &'static str,
        /// Nome da segunda região física sobreposta.
        second: &'static str,
    },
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
            Self::InvalidImageRegion {
                region,
                offset,
                size,
                declared,
            } => write!(
                formatter,
                "região {region} inválida: offset {offset:#x}, tamanho {size:#x}, fora da área de dados declarada ({declared:#x})"
            ),
            Self::InvalidImageTableLength {
                region,
                size,
                entry_size,
            } => write!(
                formatter,
                "comprimento da tabela {region} inválido: {size} bytes não é múltiplo de {entry_size}"
            ),
            Self::ImageTableTooSmall {
                region,
                actual,
                minimum,
            } => write!(
                formatter,
                "tabela {region} pequena demais: {actual} bytes; mínimo exigido {minimum}"
            ),
            Self::EmptyNitroFsTable(region) => {
                write!(formatter, "tabela NitroFS {region} vazia")
            }
            Self::OverlappingNitroFsTables => {
                formatter.write_str("as tabelas FAT e FNT se sobrepõem na imagem")
            }
            Self::UnsupportedGameCode(code) => write!(
                formatter,
                "código de jogo não suportado: {}",
                String::from_utf8_lossy(code)
            ),
            Self::EmptyProgramRegion(region) => {
                write!(formatter, "região de programa {region} vazia")
            }
            Self::ProgramAddressRangeOverflow {
                region,
                load_address,
                size,
            } => write!(
                formatter,
                "região {region} excede o espaço de endereçamento: base {load_address:#x}, tamanho {size:#x}"
            ),
            Self::InvalidProgramEntryPoint {
                region,
                entry_address,
                load_address,
                size,
            } => write!(
                formatter,
                "ponto de entrada {entry_address:#x} de {region} não pertence à imagem carregada em {load_address:#x} com {size:#x} bytes"
            ),
            Self::OverlappingImageRegions { first, second } => write!(
                formatter,
                "regiões do cartucho se sobrepõem: {first} e {second}"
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

/// Região de programa declarada no cabeçalho Nintendo DS.
///
/// Os bytes continuam sendo dados ARM da imagem original; este descritor não
/// os interpreta como instruções host nem autoriza sua execução pelo Arkeon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NdsProgramRegion {
    rom_offset: u32,
    entry_address: u32,
    load_address: u32,
    size: u32,
}

impl NdsProgramRegion {
    /// Offset absoluto da imagem do programa dentro do cartucho.
    #[must_use]
    pub const fn rom_offset(self) -> u32 {
        self.rom_offset
    }

    /// Endereço de entrada ARM/Thumb indicado pelo cabeçalho.
    #[must_use]
    pub const fn entry_address(self) -> u32 {
        self.entry_address
    }

    /// Endereço de memória no qual o programa declara ser carregado.
    #[must_use]
    pub const fn load_address(self) -> u32 {
        self.load_address
    }

    /// Tamanho da imagem inicializada, em bytes.
    #[must_use]
    pub const fn size(self) -> u32 {
        self.size
    }

    fn validate(self, region: &'static str, declared_rom_size: u32) -> Result<(), HeaderError> {
        if self.size == 0 {
            return Err(HeaderError::EmptyProgramRegion(region));
        }
        validate_nonempty_image_region(region, self.rom_offset, self.size, declared_rom_size)?;

        let memory_end = self.load_address.checked_add(self.size).ok_or(
            HeaderError::ProgramAddressRangeOverflow {
                region,
                load_address: self.load_address,
                size: self.size,
            },
        )?;
        let entry_address = self.entry_address & !1;
        if self.entry_address == 0
            || entry_address < self.load_address
            || entry_address >= memory_end
        {
            return Err(HeaderError::InvalidProgramEntryPoint {
                region,
                entry_address: self.entry_address,
                load_address: self.load_address,
                size: self.size,
            });
        }
        Ok(())
    }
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
    arm9_program: NdsProgramRegion,
    arm7_program: NdsProgramRegion,
    arm9_code_settings_pointer_address: u32,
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
            arm9_program: NdsProgramRegion {
                rom_offset: read_u32_le(bytes, 0x20),
                entry_address: read_u32_le(bytes, 0x24),
                load_address: read_u32_le(bytes, 0x28),
                size: read_u32_le(bytes, 0x2C),
            },
            arm7_program: NdsProgramRegion {
                rom_offset: read_u32_le(bytes, 0x30),
                entry_address: read_u32_le(bytes, 0x34),
                load_address: read_u32_le(bytes, 0x38),
                size: read_u32_le(bytes, 0x3C),
            },
            arm9_code_settings_pointer_address: read_u32_le(bytes, 0x70),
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

    /// Região de programa principal do processador ARM9.
    #[must_use]
    pub const fn arm9_program(&self) -> NdsProgramRegion {
        self.arm9_program
    }

    /// Região de programa principal do processador ARM7.
    #[must_use]
    pub const fn arm7_program(&self) -> NdsProgramRegion {
        self.arm7_program
    }

    /// Endereço ARM9 do ponteiro para o bloco Nitro module-parameters.
    ///
    /// Corresponde ao campo de quatro bytes no offset 0x70 do cabeçalho NDS.
    #[must_use]
    pub const fn arm9_code_settings_pointer_address(&self) -> u32 {
        self.arm9_code_settings_pointer_address
    }

    /// Lê e valida module params Nitro ARM9 a partir da imagem ARM9 expandida.
    ///
    /// Usa o load address e o code-settings pointer presentes no próprio
    /// cabeçalho, evitando que o chamador combine valores de jogos diferentes.
    /// A descompressão BLZ/code-compression deve ocorrer antes desta chamada.
    pub fn parse_arm9_module_params(
        &self,
        expanded_arm9: &[u8],
    ) -> Result<NdsArm9ModuleParams, NdsArm9ModuleParamsError> {
        NdsArm9ModuleParams::parse(
            expanded_arm9,
            self.arm9_program.load_address,
            self.arm9_code_settings_pointer_address,
        )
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

    /// Valida a estrutura mínima do cartucho antes da extração ou do boot.
    ///
    /// A validação verifica a identidade Platinum, o comprimento físico,
    /// os limites FAT/FNT e os limites/alinhamento das tabelas de overlays.
    /// Ela não calcula hash do conteúdo nem prova que a imagem é original:
    /// um dump modificado com cabeçalho válido pode passar nesta etapa e
    /// ainda precisa ser tratado como não verificado pelo instalador.
    pub fn validate_platinum_image_layout(
        &self,
        actual_length: u64,
    ) -> Result<PlatinumIdentity, HeaderError> {
        self.validate_image_length(actual_length)?;
        let identity = self.pokemon_platinum_identity()?;
        self.arm9_program
            .validate("ARM9 program", self.declared_rom_size)?;
        self.arm7_program
            .validate("ARM7 program", self.declared_rom_size)?;

        validate_nonempty_image_region(
            "FNT",
            self.fnt_offset,
            self.fnt_size,
            self.declared_rom_size,
        )?;
        validate_nonempty_image_region(
            "FAT",
            self.fat_offset,
            self.fat_size,
            self.declared_rom_size,
        )?;

        if self.fnt_size < 8 {
            return Err(HeaderError::ImageTableTooSmall {
                region: "FNT",
                actual: self.fnt_size,
                minimum: 8,
            });
        }
        if !self.fat_size.is_multiple_of(8) {
            return Err(HeaderError::InvalidImageTableLength {
                region: "FAT",
                size: self.fat_size,
                entry_size: 8,
            });
        }

        validate_optional_image_table(
            "ARM9 overlay",
            self.arm9_overlay_offset,
            self.arm9_overlay_size,
            self.declared_rom_size,
            32,
        )?;
        validate_optional_image_table(
            "ARM7 overlay",
            self.arm7_overlay_offset,
            self.arm7_overlay_size,
            self.declared_rom_size,
            32,
        )?;

        let regions = [
            (
                "ARM9 program",
                self.arm9_program.rom_offset,
                self.arm9_program.size,
            ),
            (
                "ARM7 program",
                self.arm7_program.rom_offset,
                self.arm7_program.size,
            ),
            ("FNT", self.fnt_offset, self.fnt_size),
            ("FAT", self.fat_offset, self.fat_size),
            (
                "ARM9 overlay",
                self.arm9_overlay_offset,
                self.arm9_overlay_size,
            ),
            (
                "ARM7 overlay",
                self.arm7_overlay_offset,
                self.arm7_overlay_size,
            ),
        ];
        for (first_index, (first_name, first_offset, first_size)) in regions.iter().enumerate() {
            if *first_size == 0 {
                continue;
            }
            for (second_name, second_offset, second_size) in regions.iter().skip(first_index + 1) {
                if *second_size == 0 {
                    continue;
                }
                let first_end = u64::from(*first_offset) + u64::from(*first_size);
                let second_end = u64::from(*second_offset) + u64::from(*second_size);
                if u64::from(*first_offset) < second_end && u64::from(*second_offset) < first_end {
                    if *first_name == "FNT" && *second_name == "FAT" {
                        return Err(HeaderError::OverlappingNitroFsTables);
                    }
                    return Err(HeaderError::OverlappingImageRegions {
                        first: first_name,
                        second: second_name,
                    });
                }
            }
        }

        Ok(identity)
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

fn validate_nonempty_image_region(
    region: &'static str,
    offset: u32,
    size: u32,
    declared_rom_size: u32,
) -> Result<(), HeaderError> {
    if size == 0 {
        return Err(HeaderError::EmptyNitroFsTable(region));
    }
    let end = u64::from(offset) + u64::from(size);
    if offset < NDS_HEADER_LENGTH as u32 || end > u64::from(declared_rom_size) {
        return Err(HeaderError::InvalidImageRegion {
            region,
            offset,
            size,
            declared: declared_rom_size,
        });
    }
    Ok(())
}

fn validate_optional_image_table(
    region: &'static str,
    offset: u32,
    size: u32,
    declared_rom_size: u32,
    entry_size: u32,
) -> Result<(), HeaderError> {
    if size == 0 {
        return Ok(());
    }
    if !size.is_multiple_of(entry_size) {
        return Err(HeaderError::InvalidImageTableLength {
            region,
            size,
            entry_size,
        });
    }
    let end = u64::from(offset) + u64::from(size);
    if offset < NDS_HEADER_LENGTH as u32 || end > u64::from(declared_rom_size) {
        return Err(HeaderError::InvalidImageRegion {
            region,
            offset,
            size,
            declared: declared_rom_size,
        });
    }
    Ok(())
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

    fn set_valid_image_layout(bytes: &mut [u8]) {
        bytes[0x20..0x24].copy_from_slice(&0x160_u32.to_le_bytes());
        bytes[0x24..0x28].copy_from_slice(&0x0200_0000_u32.to_le_bytes());
        bytes[0x28..0x2C].copy_from_slice(&0x0200_0000_u32.to_le_bytes());
        bytes[0x2C..0x30].copy_from_slice(&0x20_u32.to_le_bytes());
        bytes[0x30..0x34].copy_from_slice(&0x180_u32.to_le_bytes());
        bytes[0x34..0x38].copy_from_slice(&0x0238_0000_u32.to_le_bytes());
        bytes[0x38..0x3C].copy_from_slice(&0x0238_0000_u32.to_le_bytes());
        bytes[0x3C..0x40].copy_from_slice(&0x20_u32.to_le_bytes());
        bytes[0x40..0x44].copy_from_slice(&0x200_u32.to_le_bytes());
        bytes[0x44..0x48].copy_from_slice(&0x10_u32.to_le_bytes());
        bytes[0x48..0x4C].copy_from_slice(&0x210_u32.to_le_bytes());
        bytes[0x4C..0x50].copy_from_slice(&0x10_u32.to_le_bytes());
        bytes[0x50..0x54].copy_from_slice(&0x300_u32.to_le_bytes());
        bytes[0x54..0x58].copy_from_slice(&0x20_u32.to_le_bytes());
        bytes[0x58..0x5C].copy_from_slice(&0x320_u32.to_le_bytes());
        bytes[0x5C..0x60].copy_from_slice(&0x20_u32.to_le_bytes());
        bytes[0x80..0x84].copy_from_slice(&0x1000_u32.to_le_bytes());
        let crc = crc16_nintendo_ds(&bytes[..0x15E]);
        bytes[0x15E..0x160].copy_from_slice(&crc.to_le_bytes());
    }

    #[test]
    fn validates_platinum_image_tables_and_overlay_ranges() {
        let mut bytes = synthetic_header(b"CPUE", 1);
        set_valid_image_layout(&mut bytes);
        let header = NdsHeader::parse(&bytes).expect("cabeçalho válido");
        let identity = header
            .validate_platinum_image_layout(0x1000)
            .expect("estrutura NitroFS/overlays válida");

        assert_eq!(identity.region, PlatinumRegion::UnitedStates);
        assert_eq!(identity.revision, 1);
    }

    #[test]
    fn exposes_arm9_code_settings_pointer_from_header_offset_0x70() {
        let mut bytes = synthetic_header(b"CPUE", 1);
        set_valid_image_layout(&mut bytes);
        bytes[0x70..0x74].copy_from_slice(&0x0200_0040_u32.to_le_bytes());
        let crc = crc16_nintendo_ds(&bytes[..0x15E]);
        bytes[0x15E..0x160].copy_from_slice(&crc.to_le_bytes());

        let header = NdsHeader::parse(&bytes).expect("cabeçalho válido");
        assert_eq!(header.arm9_code_settings_pointer_address(), 0x0200_0040);
    }

    #[test]
    fn exposes_main_program_regions_from_the_header() {
        let mut bytes = synthetic_header(b"CPUE", 1);
        set_valid_image_layout(&mut bytes);
        let header = NdsHeader::parse(&bytes).expect("cabeçalho com programas");

        assert_eq!(header.arm9_program().rom_offset(), 0x160);
        assert_eq!(header.arm9_program().entry_address(), 0x0200_0000);
        assert_eq!(header.arm9_program().load_address(), 0x0200_0000);
        assert_eq!(header.arm9_program().size(), 0x20);
        assert_eq!(header.arm7_program().rom_offset(), 0x180);
        assert_eq!(header.arm7_program().entry_address(), 0x0238_0000);
        assert_eq!(header.arm7_program().load_address(), 0x0238_0000);
        assert_eq!(header.arm7_program().size(), 0x20);
    }

    #[test]
    fn rejects_empty_main_program_regions() {
        let mut bytes = synthetic_header(b"CPUE", 1);
        set_valid_image_layout(&mut bytes);
        bytes[0x2C..0x30].copy_from_slice(&0_u32.to_le_bytes());
        let crc = crc16_nintendo_ds(&bytes[..0x15E]);
        bytes[0x15E..0x160].copy_from_slice(&crc.to_le_bytes());
        let header = NdsHeader::parse(&bytes).expect("CRC válido");

        assert_eq!(
            header.validate_platinum_image_layout(0x1000),
            Err(HeaderError::EmptyProgramRegion("ARM9 program"))
        );
    }

    #[test]
    fn rejects_program_entry_points_outside_the_loaded_image() {
        let mut bytes = synthetic_header(b"CPUE", 1);
        set_valid_image_layout(&mut bytes);
        bytes[0x24..0x28].copy_from_slice(&0x0200_0040_u32.to_le_bytes());
        let crc = crc16_nintendo_ds(&bytes[..0x15E]);
        bytes[0x15E..0x160].copy_from_slice(&crc.to_le_bytes());
        let header = NdsHeader::parse(&bytes).expect("CRC válido");

        assert!(matches!(
            header.validate_platinum_image_layout(0x1000),
            Err(HeaderError::InvalidProgramEntryPoint {
                region: "ARM9 program",
                ..
            })
        ));
    }

    #[test]
    fn rejects_program_address_ranges_that_overflow() {
        let mut bytes = synthetic_header(b"CPUE", 1);
        set_valid_image_layout(&mut bytes);
        bytes[0x24..0x28].copy_from_slice(&0xFFFF_FFF0_u32.to_le_bytes());
        bytes[0x28..0x2C].copy_from_slice(&0xFFFF_FFF0_u32.to_le_bytes());
        let crc = crc16_nintendo_ds(&bytes[..0x15E]);
        bytes[0x15E..0x160].copy_from_slice(&crc.to_le_bytes());
        let header = NdsHeader::parse(&bytes).expect("CRC válido");

        assert!(matches!(
            header.validate_platinum_image_layout(0x1000),
            Err(HeaderError::ProgramAddressRangeOverflow {
                region: "ARM9 program",
                ..
            })
        ));
    }

    #[test]
    fn rejects_program_regions_that_overlap_filesystem_tables() {
        let mut bytes = synthetic_header(b"CPUE", 1);
        set_valid_image_layout(&mut bytes);
        bytes[0x20..0x24].copy_from_slice(&0x200_u32.to_le_bytes());
        let crc = crc16_nintendo_ds(&bytes[..0x15E]);
        bytes[0x15E..0x160].copy_from_slice(&crc.to_le_bytes());
        let header = NdsHeader::parse(&bytes).expect("CRC válido");

        assert!(matches!(
            header.validate_platinum_image_layout(0x1000),
            Err(HeaderError::OverlappingImageRegions {
                first: "ARM9 program",
                second: "FNT"
            })
        ));
    }

    #[test]
    fn rejects_platinum_fnt_outside_declared_image() {
        let mut bytes = synthetic_header(b"CPUE", 0);
        set_valid_image_layout(&mut bytes);
        bytes[0x40..0x44].copy_from_slice(&0xFF8_u32.to_le_bytes());
        let crc = crc16_nintendo_ds(&bytes[..0x15E]);
        bytes[0x15E..0x160].copy_from_slice(&crc.to_le_bytes());

        let header = NdsHeader::parse(&bytes).expect("CRC válido");
        assert!(matches!(
            header.validate_platinum_image_layout(0x1000),
            Err(HeaderError::InvalidImageRegion { region: "FNT", .. })
        ));
    }

    #[test]
    fn rejects_fnt_smaller_than_its_directory_header() {
        let mut bytes = synthetic_header(b"CPUE", 0);
        set_valid_image_layout(&mut bytes);
        bytes[0x44..0x48].copy_from_slice(&4_u32.to_le_bytes());
        let crc = crc16_nintendo_ds(&bytes[..0x15E]);
        bytes[0x15E..0x160].copy_from_slice(&crc.to_le_bytes());
        let header = NdsHeader::parse(&bytes).expect("CRC válido");

        assert!(matches!(
            header.validate_platinum_image_layout(0x1000),
            Err(HeaderError::ImageTableTooSmall {
                region: "FNT",
                actual: 4,
                minimum: 8
            })
        ));
    }

    #[test]
    fn rejects_misaligned_fat_and_overlay_tables() {
        let mut bytes = synthetic_header(b"CPUE", 0);
        set_valid_image_layout(&mut bytes);
        bytes[0x4C..0x50].copy_from_slice(&0x11_u32.to_le_bytes());
        let crc = crc16_nintendo_ds(&bytes[..0x15E]);
        bytes[0x15E..0x160].copy_from_slice(&crc.to_le_bytes());
        let header = NdsHeader::parse(&bytes).expect("CRC válido");
        assert!(matches!(
            header.validate_platinum_image_layout(0x1000),
            Err(HeaderError::InvalidImageTableLength { region: "FAT", .. })
        ));

        let mut bytes = synthetic_header(b"CPUE", 0);
        set_valid_image_layout(&mut bytes);
        bytes[0x54..0x58].copy_from_slice(&0x21_u32.to_le_bytes());
        let crc = crc16_nintendo_ds(&bytes[..0x15E]);
        bytes[0x15E..0x160].copy_from_slice(&crc.to_le_bytes());
        let header = NdsHeader::parse(&bytes).expect("CRC válido");
        assert!(matches!(
            header.validate_platinum_image_layout(0x1000),
            Err(HeaderError::InvalidImageTableLength {
                region: "ARM9 overlay",
                ..
            })
        ));
    }

    #[test]
    fn rejects_overlapping_nitrofs_tables() {
        let mut bytes = synthetic_header(b"CPUE", 0);
        set_valid_image_layout(&mut bytes);
        bytes[0x48..0x4C].copy_from_slice(&0x208_u32.to_le_bytes());
        let crc = crc16_nintendo_ds(&bytes[..0x15E]);
        bytes[0x15E..0x160].copy_from_slice(&crc.to_le_bytes());
        let header = NdsHeader::parse(&bytes).expect("CRC válido");
        assert_eq!(
            header.validate_platinum_image_layout(0x1000),
            Err(HeaderError::OverlappingNitroFsTables)
        );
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
