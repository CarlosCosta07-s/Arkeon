//! Nitro ARM9 module parameters and the static/autoload copy table.
//!
//! Parsing operates on the expanded ARM9 image. It reads metadata only: it
//! never maps sections, clears BSS, executes code, or claims that the static
//! BSS end is the final SDK_MAIN_ARENA_LO linker symbol.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::ops::Range;

use crate::overlay::{NdsOverlayTable, OverlayProcessor};

/// Size in bytes of the Nitro ARM9 module-parameter block (nine u32 words).
pub const NDS_ARM9_MODULE_PARAMS_SIZE: usize = 9 * 4;
/// Offset of the two Nitro code marker words within module parameters.
pub const NDS_ARM9_MODULE_MARKER_OFFSET: usize = 0x1C;
/// Maximum number of 12-byte section records accepted from one image.
pub const MAX_NDS_ARM9_COPY_SECTIONS: usize = 16 * 1024;

/// Start of the SDK_4M/SDK_TS Nintendo DS ARM9 Main RAM window used by Platinum.
pub const PLATINUM_SDK_TS_MAIN_RAM_START: u32 = 0x0200_0000;
/// Size of ARM9 Main RAM selected by Platinum's pinned SDK_4M/SDK_TS build.
pub const PLATINUM_SDK_TS_MAIN_RAM_SIZE: u32 = 0x003E_0000;
/// Exclusive end of the SDK_4M/SDK_TS Platinum ARM9 Main RAM window.
pub const PLATINUM_SDK_TS_MAIN_RAM_END: u32 =
    PLATINUM_SDK_TS_MAIN_RAM_START + PLATINUM_SDK_TS_MAIN_RAM_SIZE;
/// Physical ARM9 Main RAM window size from the Nintendo DS memory map.
pub const PLATINUM_SDK_TS_MAIN_RAM_PHYSICAL_SIZE: u32 = 0x0040_0000;
/// Exclusive physical end of the 4 MiB ARM9 Main RAM window.
pub const PLATINUM_SDK_TS_MAIN_RAM_PHYSICAL_END: u32 =
    PLATINUM_SDK_TS_MAIN_RAM_START + PLATINUM_SDK_TS_MAIN_RAM_PHYSICAL_SIZE;
/// Alignment applied by the NitroSDK linker to the Main Arena start.
pub const PLATINUM_MAIN_ARENA_ALIGNMENT: u32 = 32;

/// Base address of the Platinum ARM9 DTCM autoload window from ARM9-TS.lcf.
pub const PLATINUM_SDK_TS_DTCM_BASE: u32 = 0x027E_0000;
/// Size of the ARM9 DTCM window from NitroSDK mmap_global.h.
pub const PLATINUM_SDK_TS_DTCM_SIZE: u32 = 0x0000_4000;
/// Exclusive end of the Platinum ARM9 DTCM window.
pub const PLATINUM_SDK_TS_DTCM_END: u32 = PLATINUM_SDK_TS_DTCM_BASE + PLATINUM_SDK_TS_DTCM_SIZE;
/// End of the IRQ stack, immediately below the ARM9 SVC stack.
pub const PLATINUM_SDK_TS_IRQ_STACK_END: u32 = PLATINUM_SDK_TS_DTCM_BASE + 0x3F80;
/// IRQ stack size selected by makelcf's 0x800-byte default for Platinum.
pub const PLATINUM_SDK_TS_IRQ_STACK_SIZE: u32 = 0x0000_0800;
/// System stack size declared by Platinum's `StackSize 0 2048` linker entry.
pub const PLATINUM_SDK_TS_SYSTEM_STACK_SIZE: u32 = 0x0000_0800;
/// Lowest address reserved for the IRQ stack.
pub const PLATINUM_SDK_TS_IRQ_STACK_START: u32 =
    PLATINUM_SDK_TS_IRQ_STACK_END - PLATINUM_SDK_TS_IRQ_STACK_SIZE;
/// Lowest address reserved for the initial system/launcher stack.
pub const PLATINUM_SDK_TS_SYSTEM_STACK_START: u32 =
    PLATINUM_SDK_TS_IRQ_STACK_START - PLATINUM_SDK_TS_SYSTEM_STACK_SIZE;

const MODULE_MARKER_BE: u32 = 0xDEC0_0621;
const MODULE_MARKER_LE: u32 = 0x2106_C0DE;
const SETTINGS_SEARCH_LIMIT: usize = 0x8000;
const COPY_SECTION_SIZE: usize = 12;

/// Errors while locating or validating Nitro ARM9 module parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NdsArm9ModuleParamsError {
    /// The ARM9 image is empty.
    EmptyImage,
    /// The load address plus expanded image size exceeds the u32 address space.
    ImageAddressOverflow {
        /// ARM9 load base from the NDS header.
        load_address: u32,
        /// Size of the expanded ARM9 image in bytes.
        image_size: usize,
    },
    /// No valid module-parameter block was found by pointer or marker search.
    ModuleParamsNotFound,
    /// The marker was found but the complete nine-word block is truncated.
    ModuleParamsTruncated {
        /// Candidate block offset within the expanded ARM9 image.
        offset: usize,
        /// Number of bytes available from the candidate to the image end.
        available: usize,
    },
    /// A candidate did not carry the expected Nitro marker words.
    InvalidModuleMarker {
        /// Candidate block offset within the expanded ARM9 image.
        offset: usize,
        /// First Nitro marker word found.
        marker_be: u32,
        /// Second Nitro marker word found.
        marker_le: u32,
    },
    /// The static BSS range has an end before its start.
    InvalidStaticBssRange {
        /// Static BSS start address.
        start: u32,
        /// Exclusive static BSS end address.
        end: u32,
    },
    /// Only one copy-table boundary is zero, or end precedes start.
    InvalidCopyTableRange {
        /// Copy-table start address.
        start: u32,
        /// Exclusive copy-table end address.
        end: u32,
    },
    /// Copy-table length is not a multiple of the 12-byte section record.
    MisalignedCopyTable {
        /// Declared copy-table length in bytes.
        length: u32,
    },
    /// Copy-table addresses are outside the expanded ARM9 image.
    CopyTableOutOfBounds {
        /// Copy-table start RAM address.
        start: u32,
        /// Exclusive copy-table end RAM address.
        end: u32,
        /// ARM9 load base from the NDS header.
        load_address: u32,
        /// Exclusive end of the expanded ARM9 image.
        image_end: u32,
    },
    /// The copy table declares more section records than the parser accepts.
    TooManyCopySections {
        /// Number of section records declared by the image.
        count: usize,
        /// Maximum number of records accepted by the parser.
        maximum: usize,
    },
    /// The auto-load data pointer is outside the expanded ARM9 image.
    AutoLoadDataOutOfBounds {
        /// Address of the first auto-load payload byte.
        address: u32,
        /// ARM9 load base from the NDS header.
        load_address: u32,
        /// Exclusive end of the expanded ARM9 image.
        image_end: u32,
    },
    /// A section's RAM address range overflows u32.
    SectionAddressOverflow {
        /// Section destination RAM address.
        ram_address: u32,
        /// Number of initialized bytes copied into the section.
        initialized_size: u32,
        /// Number of BSS bytes following initialized data.
        bss_size: u32,
    },
    /// The section's initialized payload exceeds the expanded image.
    SectionDataOutOfBounds {
        /// Start offset of the section payload within the ARM9 image.
        offset: usize,
        /// Number of initialized payload bytes requested.
        size: usize,
        /// Total size of the expanded ARM9 image.
        image_length: usize,
    },
    /// Allocation for section metadata failed.
    AllocationFailed {
        /// Number of section records for which allocation was attempted.
        count: usize,
    },
}

impl Display for NdsArm9ModuleParamsError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyImage => formatter.write_str("imagem ARM9 expandida vazia"),
            Self::ImageAddressOverflow {
                load_address,
                image_size,
            } => write!(
                formatter,
                "imagem ARM9 em {load_address:#010X} com {image_size} bytes excede o espaço de endereços"
            ),
            Self::ModuleParamsNotFound => {
                formatter.write_str("module params Nitro ARM9 não encontrados")
            }
            Self::ModuleParamsTruncated { offset, available } => write!(
                formatter,
                "module params em {offset:#X} truncados: apenas {available} bytes disponíveis"
            ),
            Self::InvalidModuleMarker {
                offset,
                marker_be,
                marker_le,
            } => write!(
                formatter,
                "marcador Nitro inválido em {offset:#X}: {marker_be:#010X}/{marker_le:#010X}"
            ),
            Self::InvalidStaticBssRange { start, end } => write!(
                formatter,
                "intervalo BSS estático inválido: {start:#010X}..{end:#010X}"
            ),
            Self::InvalidCopyTableRange { start, end } => write!(
                formatter,
                "intervalo da copy table inválido: {start:#010X}..{end:#010X}"
            ),
            Self::MisalignedCopyTable { length } => write!(
                formatter,
                "copy table de {length} bytes não é múltipla de 12"
            ),
            Self::CopyTableOutOfBounds {
                start,
                end,
                load_address,
                image_end,
            } => write!(
                formatter,
                "copy table {start:#010X}..{end:#010X} fora da imagem ARM9 {load_address:#010X}..{image_end:#010X}"
            ),
            Self::TooManyCopySections { count, maximum } => write!(
                formatter,
                "copy table declara {count} seções; limite do parser é {maximum}"
            ),
            Self::AutoLoadDataOutOfBounds {
                address,
                load_address,
                image_end,
            } => write!(
                formatter,
                "dados autoload em {address:#010X} fora da imagem ARM9 {load_address:#010X}..{image_end:#010X}"
            ),
            Self::SectionAddressOverflow {
                ram_address,
                initialized_size,
                bss_size,
            } => write!(
                formatter,
                "seção ARM9 em {ram_address:#010X} com {initialized_size}+{bss_size} bytes excede u32"
            ),
            Self::SectionDataOutOfBounds {
                offset,
                size,
                image_length,
            } => write!(
                formatter,
                "payload de seção ARM9 {offset:#X}..{:#X} excede imagem de {image_length:#X} bytes",
                offset.saturating_add(*size)
            ),
            Self::AllocationFailed { count } => {
                write!(
                    formatter,
                    "não foi possível reservar metadados para {count} seções ARM9"
                )
            }
        }
    }
}

impl Error for NdsArm9ModuleParamsError {}

/// One 12-byte entry in the ARM9 copy/autoload table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NdsArm9CopySection {
    /// Destination address in ARM9 memory.
    pub ram_address: u32,
    /// Number of initialized bytes copied from the ARM9 image.
    pub initialized_size: u32,
    /// Number of bytes to zero after the initialized payload.
    pub bss_size: u32,
    /// Offset of the initialized payload within the expanded ARM9 image.
    pub payload_offset: usize,
}

impl NdsArm9CopySection {
    /// Exclusive end of this section's RAM allocation, including BSS.
    #[must_use]
    pub fn ram_end(self) -> Option<u32> {
        self.ram_address
            .checked_add(self.initialized_size)?
            .checked_add(self.bss_size)
    }
}

/// Parsed Nitro module-parameter block and its ARM9 copy/autoload records.
///
/// The first three words identify the copy-table range and the payload start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NdsArm9ModuleParams {
    arm9_load_address: u32,
    module_params_address: u32,
    auto_load_list_offset: u32,
    auto_load_list_end: u32,
    auto_load_start: u32,
    static_bss_start: u32,
    static_bss_end: u32,
    compressed_static_end: u32,
    sdk_version: u32,
    nitro_code_be: u32,
    nitro_code_le: u32,
    sections: Vec<NdsArm9CopySection>,
}

impl NdsArm9ModuleParams {
    /// Parses an already-expanded ARM9 program image.
    ///
    /// The header field at offset 0x70 gives the RAM address of a pointer word
    /// immediately before the module-parameter block. If it is zero or invalid,
    /// the parser searches for the Nitro marker in the first 0x8000 bytes.
    /// The caller is responsible for code decompression before this call.
    pub fn parse(
        expanded_arm9: &[u8],
        arm9_load_address: u32,
        code_settings_pointer_address: u32,
    ) -> Result<Self, NdsArm9ModuleParamsError> {
        if expanded_arm9.is_empty() {
            return Err(NdsArm9ModuleParamsError::EmptyImage);
        }
        let image_size = u32::try_from(expanded_arm9.len()).map_err(|_| {
            NdsArm9ModuleParamsError::ImageAddressOverflow {
                load_address: arm9_load_address,
                image_size: expanded_arm9.len(),
            }
        })?;
        let image_end = arm9_load_address.checked_add(image_size).ok_or(
            NdsArm9ModuleParamsError::ImageAddressOverflow {
                load_address: arm9_load_address,
                image_size: expanded_arm9.len(),
            },
        )?;

        let pointed_offset = resolve_code_settings_pointer(
            expanded_arm9,
            arm9_load_address,
            code_settings_pointer_address,
        );
        let params_offset = match pointed_offset {
            Some(offset) if has_nitro_marker(expanded_arm9, offset) => offset,
            _ => find_nitro_marker(expanded_arm9)
                .ok_or(NdsArm9ModuleParamsError::ModuleParamsNotFound)?,
        };

        let params_end = params_offset
            .checked_add(NDS_ARM9_MODULE_PARAMS_SIZE)
            .ok_or(NdsArm9ModuleParamsError::ModuleParamsTruncated {
                offset: params_offset,
                available: expanded_arm9.len().saturating_sub(params_offset),
            })?;
        if params_end > expanded_arm9.len() {
            return Err(NdsArm9ModuleParamsError::ModuleParamsTruncated {
                offset: params_offset,
                available: expanded_arm9.len().saturating_sub(params_offset),
            });
        }

        let mut words = [0_u32; 9];
        for (index, word) in words.iter_mut().enumerate() {
            *word = read_u32_le(expanded_arm9, params_offset + index * 4);
        }
        if words[7] != MODULE_MARKER_BE || words[8] != MODULE_MARKER_LE {
            return Err(NdsArm9ModuleParamsError::InvalidModuleMarker {
                offset: params_offset,
                marker_be: words[7],
                marker_le: words[8],
            });
        }

        let [
            auto_load_list_offset,
            auto_load_list_end,
            auto_load_start,
            static_bss_start,
            static_bss_end,
            compressed_static_end,
            sdk_version,
            nitro_code_be,
            nitro_code_le,
        ] = words;

        if (static_bss_start != 0 || static_bss_end != 0)
            && (static_bss_start == 0 || static_bss_end < static_bss_start)
        {
            return Err(NdsArm9ModuleParamsError::InvalidStaticBssRange {
                start: static_bss_start,
                end: static_bss_end,
            });
        }

        let sections = parse_copy_sections(
            expanded_arm9,
            arm9_load_address,
            image_end,
            auto_load_list_offset,
            auto_load_list_end,
            auto_load_start,
        )?;
        let module_params_address = arm9_load_address
            .checked_add(u32::try_from(params_offset).map_err(|_| {
                NdsArm9ModuleParamsError::ImageAddressOverflow {
                    load_address: arm9_load_address,
                    image_size: expanded_arm9.len(),
                }
            })?)
            .ok_or(NdsArm9ModuleParamsError::ImageAddressOverflow {
                load_address: arm9_load_address,
                image_size: expanded_arm9.len(),
            })?;

        Ok(Self {
            arm9_load_address,
            module_params_address,
            auto_load_list_offset,
            auto_load_list_end,
            auto_load_start,
            static_bss_start,
            static_bss_end,
            compressed_static_end,
            sdk_version,
            nitro_code_be,
            nitro_code_le,
            sections,
        })
    }

    /// ARM9 load base recorded in the NDS header.
    #[must_use]
    pub const fn arm9_load_address(&self) -> u32 {
        self.arm9_load_address
    }

    /// RAM address where the nine-word module-parameter structure was found.
    #[must_use]
    pub const fn module_params_address(&self) -> u32 {
        self.module_params_address
    }

    /// RAM address of the first copy-table record.
    #[must_use]
    pub const fn auto_load_list_offset(&self) -> u32 {
        self.auto_load_list_offset
    }

    /// Exclusive RAM address after the last copy-table record.
    #[must_use]
    pub const fn auto_load_list_end(&self) -> u32 {
        self.auto_load_list_end
    }

    /// RAM address of the first byte of section payload data in the ARM9 image.
    #[must_use]
    pub const fn auto_load_start(&self) -> u32 {
        self.auto_load_start
    }

    /// Start address of the static BSS region, or zero if absent.
    #[must_use]
    pub const fn static_bss_start(&self) -> u32 {
        self.static_bss_start
    }

    /// Exclusive end of the static BSS region, or zero if absent.
    #[must_use]
    pub const fn static_bss_end(&self) -> u32 {
        self.static_bss_end
    }

    /// End address of compressed static data, or zero for an uncompressed image.
    #[must_use]
    pub const fn compressed_static_end(&self) -> u32 {
        self.compressed_static_end
    }

    /// NitroSDK version stamp from the module-parameter block.
    #[must_use]
    pub const fn sdk_version(&self) -> u32 {
        self.sdk_version
    }

    /// First Nitro code marker word.
    #[must_use]
    pub const fn nitro_code_be(&self) -> u32 {
        self.nitro_code_be
    }

    /// Second Nitro code marker word.
    #[must_use]
    pub const fn nitro_code_le(&self) -> u32 {
        self.nitro_code_le
    }

    /// Copy/autoload table records in the order stored by the ARM9 image.
    #[must_use]
    pub fn sections(&self) -> &[NdsArm9CopySection] {
        &self.sections
    }

    /// Address range of the implicit initialized ARM9 section.
    ///
    /// Nitro's code loader maps the first `auto_load_start - load_address`
    /// bytes of the image at the ARM9 load base before processing copy-table
    /// sections. An empty or absent interval is returned as `None`.
    #[must_use]
    pub fn initial_static_image_range(&self) -> Option<Range<u32>> {
        (self.auto_load_start > self.arm9_load_address)
            .then_some(self.arm9_load_address..self.auto_load_start)
    }

    /// Static BSS address range when the module declares one.
    #[must_use]
    pub fn static_bss_range(&self) -> Option<Range<u32>> {
        if self.static_bss_start == 0 && self.static_bss_end == 0 {
            None
        } else {
            Some(self.static_bss_start..self.static_bss_end)
        }
    }

    /// Highest exclusive RAM address in copy/autoload sections and static BSS.
    ///
    /// This is a measured high-watermark for resident ARM9 sections, not the
    /// linker symbol SDK_MAIN_ARENA_LO. It excludes overlay tables and other
    /// linker-inserted reservations.
    #[must_use]
    pub fn resident_sections_high_watermark(&self) -> Option<u32> {
        let sections_end = self
            .sections
            .iter()
            .filter_map(|section| section.ram_end())
            .max()
            .unwrap_or(0);
        let high_watermark = sections_end.max(self.static_bss_end);
        (high_watermark != 0).then_some(high_watermark)
    }
}

/// Origin label for one ARM9 resident range intersecting a selected memory window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NdsArm9ResidentRangeSource {
    /// Implicit initial code/data section loaded at the ARM9 load base.
    InitialStaticImage,
    /// Static BSS declared in the module-parameter block.
    StaticBss,
    /// One copy/autoload table entry, indexed in table order.
    AutoLoadSection(usize),
    /// One resident ARM9 overlay, identified by the overlay table ID.
    Overlay(u32),
}

/// A resident ARM9 range clipped to the memory window being measured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NdsArm9ResidentRange {
    /// Origin of the region.
    pub source: NdsArm9ResidentRangeSource,
    /// Start-inclusive, end-exclusive range intersecting the selected window.
    pub range: Range<u32>,
}

/// Errors while measuring resident ARM9 memory from static and overlay metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NdsArm9MemoryFootprintError {
    /// The requested memory window is empty or reversed.
    InvalidMemoryWindow {
        /// Start address of the requested memory window.
        start: u32,
        /// Exclusive end address of the requested memory window.
        end: u32,
    },
    /// The overlay table belongs to ARM7, not ARM9.
    WrongOverlayProcessor(OverlayProcessor),
    /// The implicit initial section has an invalid or absent end address.
    InvalidInitialStaticImageRange {
        /// ARM9 load base from the NDS header.
        start: u32,
        /// Exclusive end of the implicit initial section.
        end: u32,
    },
    /// A resident range wraps the address space.
    ResidentRangeOverflow(NdsArm9ResidentRangeSource),
    /// The range list could not reserve the requested metadata capacity.
    AllocationFailed {
        /// Number of resident range records requested.
        count: usize,
    },
    /// The loader-provided low boundary is not aligned to Nitro's 32-byte arena boundary.
    MisalignedLinkerArenaLow(u32),
    /// The loader-provided low boundary overlaps a measured resident ARM9 range.
    LinkerArenaLowBelowResidentFootprint {
        /// Low boundary supplied by the loader/linker.
        low: u32,
        /// Minimum aligned boundary after measured resident ranges.
        minimum: u32,
    },
    /// No resident ARM9 address was measured, so a safe arena low cannot be validated.
    NoMeasuredResidentRanges,
    /// The resident image reaches the end of the selected window; no arena capacity remains.
    NoArenaCapacityAfterResidentFootprint {
        /// Highest exclusive address occupied by measured resident data.
        highest: u32,
        /// Exclusive end of the selected memory window.
        window_end: u32,
    },
    /// The supplied low boundary leaves no usable bytes in the measured window.
    LinkerArenaLowOutsideWindow {
        /// Low boundary supplied by the loader/linker.
        low: u32,
        /// Start-inclusive address of the measured memory window.
        start: u32,
        /// Exclusive end of the measured memory window.
        end: u32,
    },
    /// A measured footprint does not use the supported Platinum SDK_4M/SDK_TS window.
    UnexpectedMemoryWindow {
        /// Start-inclusive address of the measured memory window.
        start: u32,
        /// Exclusive end address of the measured memory window.
        end: u32,
    },
}
impl Display for NdsArm9MemoryFootprintError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidMemoryWindow { start, end } => write!(
                formatter,
                "janela de memória ARM9 inválida: {start:#010X}..{end:#010X}"
            ),
            Self::WrongOverlayProcessor(processor) => write!(
                formatter,
                "tabela de overlays {processor} fornecida para footprint ARM9"
            ),
            Self::InvalidInitialStaticImageRange { start, end } => write!(
                formatter,
                "seção inicial ARM9 inválida: {start:#010X}..{end:#010X}"
            ),
            Self::ResidentRangeOverflow(source) => {
                write!(formatter, "overflow em região residente ARM9: {source:?}")
            }
            Self::AllocationFailed { count } => {
                write!(
                    formatter,
                    "não foi possível reservar {count} metadados de região ARM9"
                )
            }
            Self::MisalignedLinkerArenaLow(low) => write!(
                formatter,
                "SDK_MAIN_ARENA_LO {low:#010X} não está alinhado a 32 bytes"
            ),
            Self::LinkerArenaLowBelowResidentFootprint { low, minimum } => write!(
                formatter,
                "SDK_MAIN_ARENA_LO {low:#010X} sobrepõe a faixa residente ARM9; mínimo medido {minimum:#010X}"
            ),
            Self::NoMeasuredResidentRanges => {
                formatter.write_str("nenhuma faixa residente ARM9 foi medida para validar a arena")
            }
            Self::NoArenaCapacityAfterResidentFootprint {
                highest,
                window_end,
            } => write!(
                formatter,
                "faixas residentes ARM9 chegam a {highest:#010X}; a janela termina em {window_end:#010X} e não resta capacidade para a arena"
            ),
            Self::LinkerArenaLowOutsideWindow { low, start, end } => write!(
                formatter,
                "SDK_MAIN_ARENA_LO {low:#010X} não deixa capacidade útil na janela {start:#010X}..{end:#010X}"
            ),
            Self::UnexpectedMemoryWindow { start, end } => write!(
                formatter,
                "footprint ARM9 usa janela {start:#010X}..{end:#010X}, diferente do perfil Platinum SDK_4M/SDK_TS"
            ),
        }
    }
}

impl Error for NdsArm9MemoryFootprintError {}

/// Errors while materializing the Platinum ARM9 static Main RAM image and copy table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatinumSdkTsMainMemoryBackingError {
    /// The zeroed physical Main RAM backing could not reserve its fixed storage.
    AllocationFailed {
        /// Number of bytes requested from the host allocator.
        size: usize,
    },
    /// The initial static image does not fit inside the SDK-owned Main RAM arena.
    InitialImageOutsideArena {
        /// Guest start address of the static image.
        start: u32,
        /// Exclusive guest end address of the static image.
        end: u32,
    },
    /// The implicit initial ARM9 payload exceeds the expanded image bytes.
    InitialImagePayloadOutOfBounds {
        /// Number of bytes required by the guest load interval.
        required: usize,
        /// Number of bytes available in the expanded ARM9 image.
        image_length: usize,
    },
    /// Static BSS intersects Main RAM but crosses the SDK-owned Main RAM arena.
    StaticBssOutsideArena {
        /// Guest start address of the static BSS interval.
        start: u32,
        /// Exclusive guest end address of the static BSS interval.
        end: u32,
    },
    /// Static BSS overlaps the initial initialized ARM9 image.
    StaticBssOverlapsInitialImage,
    /// Static BSS overlaps an initialized copy/autoload section.
    StaticBssOverlapsSection {
        /// Index of the overlapping copy/autoload entry in the module parameters.
        section_index: usize,
    },
    /// A copy/autoload section intersects Main RAM but touches memory outside the arena.
    SectionOutsideArena {
        /// Index of the copy/autoload entry in the module parameters.
        section_index: usize,
        /// Guest start address of the copy/autoload destination.
        start: u32,
        /// Exclusive guest end address of the copy/autoload destination.
        end: u32,
    },
    /// Two copy/autoload sections overlap in Main RAM.
    OverlappingSections {
        /// Index of the first overlapping copy/autoload entry.
        first_section: usize,
        /// Index of the second overlapping copy/autoload entry.
        second_section: usize,
    },
    /// A copy/autoload section overlaps the initial static image.
    SectionOverlapsInitialImage {
        /// Index of the copy/autoload entry in the module parameters.
        section_index: usize,
    },
    /// A copy/autoload source range exceeds the expanded ARM9 image.
    SectionPayloadOutOfBounds {
        /// Index of the copy/autoload entry in the module parameters.
        section_index: usize,
        /// Byte offset of the payload within the expanded ARM9 image.
        offset: usize,
        /// Number of initialized bytes copied for this entry.
        size: usize,
        /// Number of bytes available in the expanded ARM9 image.
        image_length: usize,
    },
    /// A copy/autoload destination range overflows the guest address space.
    SectionAddressOverflow {
        /// Index of the copy/autoload entry in the module parameters.
        section_index: usize,
    },
}

impl Display for PlatinumSdkTsMainMemoryBackingError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::AllocationFailed { size } => write!(
                formatter,
                "não foi possível reservar o backing Main RAM ARM9 de {size} bytes"
            ),
            Self::InitialImageOutsideArena { start, end } => write!(
                formatter,
                "imagem ARM9 inicial {start:#010X}..{end:#010X} excede a arena Main do SDK"
            ),
            Self::InitialImagePayloadOutOfBounds {
                required,
                image_length,
            } => write!(
                formatter,
                "imagem ARM9 inicial requer {required:#X} bytes, mas a imagem expandida tem {image_length:#X}"
            ),
            Self::StaticBssOutsideArena { start, end } => write!(
                formatter,
                "BSS estático ARM9 {start:#010X}..{end:#010X} excede a arena Main do SDK"
            ),
            Self::StaticBssOverlapsInitialImage => {
                formatter.write_str("BSS estático ARM9 se sobrepõe à imagem inicializada")
            }
            Self::StaticBssOverlapsSection { section_index } => write!(
                formatter,
                "BSS estático ARM9 se sobrepõe à seção autoload {section_index}"
            ),
            Self::SectionOutsideArena {
                section_index,
                start,
                end,
            } => write!(
                formatter,
                "seção autoload ARM9 {section_index} ({start:#010X}..{end:#010X}) toca memória fora da arena Main do SDK"
            ),
            Self::OverlappingSections {
                first_section,
                second_section,
            } => write!(
                formatter,
                "seções autoload ARM9 {first_section} e {second_section} se sobrepõem na Main RAM"
            ),
            Self::SectionOverlapsInitialImage { section_index } => write!(
                formatter,
                "seção autoload ARM9 {section_index} se sobrepõe à imagem estática inicial"
            ),
            Self::SectionPayloadOutOfBounds {
                section_index,
                offset,
                size,
                image_length,
            } => write!(
                formatter,
                "payload da seção autoload ARM9 {section_index} ({offset:#X}+{size:#X}) excede a imagem de {image_length:#X} bytes"
            ),
            Self::SectionAddressOverflow { section_index } => write!(
                formatter,
                "intervalo da seção autoload ARM9 {section_index} excede 32 bits"
            ),
        }
    }
}

impl Error for PlatinumSdkTsMainMemoryBackingError {}

/// Exact Main Arena bounds reconstructed from a supported SDK_4M/SDK_TS Platinum image.
///
/// NitroSDK's ARM9 linker template defines `SDK_MAIN_ARENA_LO` as
/// `SDK_SECTION_ARENA_START`. That section follows the static image and the
/// overlays linked into Main RAM, aligned to 32 bytes. The final NDS module
/// parameters and ARM9 overlay table carry those resident ranges, so this
/// profile can reconstruct the symbol without inventing a fixed low address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatinumSdkTsMainArenaLayout {
    footprint: NdsArm9MemoryFootprint,
    linker_low: u32,
}

impl PlatinumSdkTsMainArenaLayout {
    /// Reconstructs `SDK_MAIN_ARENA_LO` and the available Main Arena capacity.
    ///
    /// The pinned NitroSDK Meson configuration explicitly defines `SDK_TS`
    /// and `SDK_4M`; its `HW_MAIN_MEM_MAIN_SIZE` is therefore `0x3E0000`.
    pub fn measure(
        params: &NdsArm9ModuleParams,
        overlays: &NdsOverlayTable,
    ) -> Result<Self, NdsArm9MemoryFootprintError> {
        let footprint = NdsArm9MemoryFootprint::measure(
            params,
            overlays,
            PLATINUM_SDK_TS_MAIN_RAM_START..PLATINUM_SDK_TS_MAIN_RAM_END,
        )?;
        Self::from_footprint(footprint)
    }

    /// Builds the Platinum layout from a footprint measured over the exact SDK window.
    pub fn from_footprint(
        footprint: NdsArm9MemoryFootprint,
    ) -> Result<Self, NdsArm9MemoryFootprintError> {
        let window = footprint.memory_window();
        if window.start != PLATINUM_SDK_TS_MAIN_RAM_START
            || window.end != PLATINUM_SDK_TS_MAIN_RAM_END
        {
            return Err(NdsArm9MemoryFootprintError::UnexpectedMemoryWindow {
                start: window.start,
                end: window.end,
            });
        }

        let Some(highest) = footprint.highest_occupied_address() else {
            return Err(NdsArm9MemoryFootprintError::NoMeasuredResidentRanges);
        };
        let Some(linker_low) = footprint.candidate_arena_low() else {
            return Err(
                NdsArm9MemoryFootprintError::NoArenaCapacityAfterResidentFootprint {
                    highest,
                    window_end: PLATINUM_SDK_TS_MAIN_RAM_END,
                },
            );
        };
        if linker_low <= PLATINUM_SDK_TS_MAIN_RAM_START
            || linker_low >= PLATINUM_SDK_TS_MAIN_RAM_END
        {
            return Err(
                NdsArm9MemoryFootprintError::NoArenaCapacityAfterResidentFootprint {
                    highest,
                    window_end: PLATINUM_SDK_TS_MAIN_RAM_END,
                },
            );
        }

        Ok(Self {
            footprint,
            linker_low,
        })
    }

    /// Reconstructed value of the linker symbol `SDK_MAIN_ARENA_LO`.
    #[must_use]
    pub const fn linker_low(&self) -> u32 {
        self.linker_low
    }

    /// Initial high boundary from `HW_MAIN_MEM_MAIN_END` in the pinned NitroSDK.
    #[must_use]
    pub const fn arena_high(&self) -> u32 {
        PLATINUM_SDK_TS_MAIN_RAM_END
    }

    /// Available Main Arena capacity before OS bookkeeping and game allocations.
    #[must_use]
    pub const fn capacity(&self) -> u32 {
        PLATINUM_SDK_TS_MAIN_RAM_END - self.linker_low
    }

    /// Full resident-range evidence used to reconstruct the linker low symbol.
    #[must_use]
    pub const fn footprint(&self) -> &NdsArm9MemoryFootprint {
        &self.footprint
    }

    /// Materializes the initial ARM9 static image and its copy/autoload sections.
    ///
    /// The backing covers the full 4 MiB physical Main RAM window, but initialized
    /// program bytes and BSS are accepted only below the SDK-owned Main Arena end
    /// (0x023E0000). The reserved 128 KiB at the top of physical Main RAM remains
    /// zero. ARM9 overlays are deliberately not copied here; they are loaded on
    /// demand by the overlay manager.
    ///
    /// Pass the same parsed module parameters and expanded ARM9 bytes used to
    /// measure this layout.
    pub fn materialize_backing(
        &self,
        params: &NdsArm9ModuleParams,
        expanded_arm9: &[u8],
    ) -> Result<Vec<u8>, PlatinumSdkTsMainMemoryBackingError> {
        let backing_size = PLATINUM_SDK_TS_MAIN_RAM_PHYSICAL_SIZE as usize;
        let mut backing = Vec::new();
        backing.try_reserve_exact(backing_size).map_err(|_| {
            PlatinumSdkTsMainMemoryBackingError::AllocationFailed { size: backing_size }
        })?;
        backing.resize(backing_size, 0);

        let main_start = PLATINUM_SDK_TS_MAIN_RAM_START;
        let arena_end = PLATINUM_SDK_TS_MAIN_RAM_END;
        let physical_end = PLATINUM_SDK_TS_MAIN_RAM_PHYSICAL_END;
        let initial_range = params.initial_static_image_range();

        if let Some(initial_range) = initial_range.as_ref() {
            if initial_range.start < main_start || initial_range.end > arena_end {
                return Err(
                    PlatinumSdkTsMainMemoryBackingError::InitialImageOutsideArena {
                        start: initial_range.start,
                        end: initial_range.end,
                    },
                );
            }
            let source_length = usize::try_from(initial_range.end - initial_range.start)
                .expect("intervalo u32 cabe em usize");
            if source_length > expanded_arm9.len() {
                return Err(
                    PlatinumSdkTsMainMemoryBackingError::InitialImagePayloadOutOfBounds {
                        required: source_length,
                        image_length: expanded_arm9.len(),
                    },
                );
            }
            let destination_offset =
                usize::try_from(initial_range.start - main_start).expect("offset cabe em usize");
            let destination_end = destination_offset + source_length;
            backing[destination_offset..destination_end]
                .copy_from_slice(&expanded_arm9[..source_length]);
        }

        let static_bss = params.static_bss_range();
        if let Some(range) = static_bss.as_ref()
            && range.start < physical_end
            && main_start < range.end
        {
            if range.start < main_start || range.end > arena_end {
                return Err(PlatinumSdkTsMainMemoryBackingError::StaticBssOutsideArena {
                    start: range.start,
                    end: range.end,
                });
            }
            if initial_range
                .as_ref()
                .is_some_and(|initial| range.start < initial.end && initial.start < range.end)
            {
                return Err(PlatinumSdkTsMainMemoryBackingError::StaticBssOverlapsInitialImage);
            }
        }

        let mut resident_sections = Vec::new();
        resident_sections
            .try_reserve_exact(params.sections.len())
            .map_err(|_| PlatinumSdkTsMainMemoryBackingError::AllocationFailed {
                size: params.sections.len().saturating_mul(std::mem::size_of::<(
                    u32,
                    u32,
                    usize,
                    NdsArm9CopySection,
                )>()),
            })?;

        for (section_index, section) in params.sections.iter().copied().enumerate() {
            let section_end = section.ram_end().ok_or(
                PlatinumSdkTsMainMemoryBackingError::SectionAddressOverflow { section_index },
            )?;
            if section.ram_end().is_some_and(|end| end <= main_start)
                || section.ram_address >= physical_end
            {
                continue;
            }
            if section.ram_address < main_start || section_end > arena_end {
                return Err(PlatinumSdkTsMainMemoryBackingError::SectionOutsideArena {
                    section_index,
                    start: section.ram_address,
                    end: section_end,
                });
            }
            if static_bss
                .as_ref()
                .is_some_and(|range| section.ram_address < range.end && range.start < section_end)
            {
                return Err(
                    PlatinumSdkTsMainMemoryBackingError::StaticBssOverlapsSection { section_index },
                );
            }
            if initial_range
                .as_ref()
                .is_some_and(|range| section.ram_address < range.end && range.start < section_end)
            {
                return Err(
                    PlatinumSdkTsMainMemoryBackingError::SectionOverlapsInitialImage {
                        section_index,
                    },
                );
            }
            resident_sections.push((section.ram_address, section_end, section_index, section));
        }

        resident_sections.sort_unstable_by_key(|entry| (entry.0, entry.1));
        for pair in resident_sections.windows(2) {
            if pair[1].0 < pair[0].1 {
                return Err(PlatinumSdkTsMainMemoryBackingError::OverlappingSections {
                    first_section: pair[0].2,
                    second_section: pair[1].2,
                });
            }
        }

        for (section_start, _section_end, section_index, section) in resident_sections {
            let source_end = section
                .payload_offset
                .checked_add(section.initialized_size as usize)
                .ok_or(
                    PlatinumSdkTsMainMemoryBackingError::SectionPayloadOutOfBounds {
                        section_index,
                        offset: section.payload_offset,
                        size: section.initialized_size as usize,
                        image_length: expanded_arm9.len(),
                    },
                )?;
            let source = expanded_arm9
                .get(section.payload_offset..source_end)
                .ok_or(
                    PlatinumSdkTsMainMemoryBackingError::SectionPayloadOutOfBounds {
                        section_index,
                        offset: section.payload_offset,
                        size: section.initialized_size as usize,
                        image_length: expanded_arm9.len(),
                    },
                )?;
            let destination_offset =
                usize::try_from(section_start - main_start).expect("offset cabe em usize");
            let destination_end = destination_offset + source.len();
            backing[destination_offset..destination_end].copy_from_slice(source);
            // The entire backing starts zeroed, so the section BSS remains clear.
        }

        Ok(backing)
    }
}

/// Errors while reconstructing Platinum's ARM9 DTCM and reserved stack layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatinumSdkTsDtcMemoryLayoutError {
    /// The underlying ARM9 DTCM resident-range scan failed.
    Footprint(NdsArm9MemoryFootprintError),
    /// DTCM autoload data or BSS would overlap the fixed system/IRQ stack area.
    AutoloadOverlapsSystemStack {
        /// Highest exclusive address occupied by DTCM autoload data/BSS.
        highest: u32,
        /// Aligned candidate DTCM arena low boundary.
        arena_low: u32,
        /// First address reserved for the system stack.
        system_stack_start: u32,
    },
}

impl Display for PlatinumSdkTsDtcMemoryLayoutError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Footprint(error) => Display::fmt(error, formatter),
            Self::AutoloadOverlapsSystemStack {
                highest,
                arena_low,
                system_stack_start,
            } => write!(
                formatter,
                "DTCM Platinum chega a {highest:#010X} (arena candidata {arena_low:#010X}) e invade a pilha ARM9 iniciada em {system_stack_start:#010X}"
            ),
        }
    }
}

impl Error for PlatinumSdkTsDtcMemoryLayoutError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Footprint(error) => Some(error),
            Self::AutoloadOverlapsSystemStack { .. } => None,
        }
    }
}

impl From<NdsArm9MemoryFootprintError> for PlatinumSdkTsDtcMemoryLayoutError {
    fn from(value: NdsArm9MemoryFootprintError) -> Self {
        Self::Footprint(value)
    }
}

/// Resident DTCM footprint and stack bounds for Platinum's pinned SDK_4M/SDK_TS build.
///
/// The DTCM base/size and stack endpoints come from the pinned NitroSDK linker
/// template and ARM9 memory-map headers. The autoload high-watermark comes from
/// the selected ARM9 image's actual copy-table records, including BSS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatinumSdkTsDtcMemoryLayout {
    footprint: NdsArm9MemoryFootprint,
    arena_low_candidate: u32,
}

impl PlatinumSdkTsDtcMemoryLayout {
    /// Measures DTCM autoload sections and checks that they stop before both stacks.
    pub fn measure(
        params: &NdsArm9ModuleParams,
        overlays: &NdsOverlayTable,
    ) -> Result<Self, PlatinumSdkTsDtcMemoryLayoutError> {
        let footprint = NdsArm9MemoryFootprint::measure(
            params,
            overlays,
            PLATINUM_SDK_TS_DTCM_BASE..PLATINUM_SDK_TS_DTCM_END,
        )?;
        let highest = footprint.highest_occupied_address();
        let arena_low_candidate = match (highest, footprint.candidate_arena_low()) {
            (None, None) => PLATINUM_SDK_TS_DTCM_BASE,
            (Some(_), Some(candidate)) => candidate,
            (Some(highest), None) => {
                return Err(
                    PlatinumSdkTsDtcMemoryLayoutError::AutoloadOverlapsSystemStack {
                        highest,
                        arena_low: PLATINUM_SDK_TS_DTCM_END,
                        system_stack_start: PLATINUM_SDK_TS_SYSTEM_STACK_START,
                    },
                );
            }
            (None, Some(_)) => unreachable!("sem footprint não há cursor DTCM"),
        };

        if arena_low_candidate > PLATINUM_SDK_TS_SYSTEM_STACK_START
            || highest.is_some_and(|address| address > PLATINUM_SDK_TS_SYSTEM_STACK_START)
        {
            return Err(
                PlatinumSdkTsDtcMemoryLayoutError::AutoloadOverlapsSystemStack {
                    highest: highest.unwrap_or(PLATINUM_SDK_TS_DTCM_BASE),
                    arena_low: arena_low_candidate,
                    system_stack_start: PLATINUM_SDK_TS_SYSTEM_STACK_START,
                },
            );
        }

        Ok(Self {
            footprint,
            arena_low_candidate,
        })
    }

    /// Full ARM9 DTCM window owned by the Platinum build.
    #[must_use]
    pub fn dtcm_range(&self) -> Range<u32> {
        PLATINUM_SDK_TS_DTCM_BASE..PLATINUM_SDK_TS_DTCM_END
    }

    /// Measured autoload/BSS high-watermark, or None when the image has no DTCM payload.
    #[must_use]
    pub const fn autoload_high_watermark(&self) -> Option<u32> {
        self.footprint.highest_occupied_address()
    }

    /// Aligned candidate for SDK_SECTION_ARENA_DTCM_START after resident DTCM data.
    ///
    /// This is a metadata lower bound; it is not a replacement for a final linker symbol.
    #[must_use]
    pub const fn arena_low_candidate(&self) -> u32 {
        self.arena_low_candidate
    }

    /// Capacity available between the measured DTCM payload and the system stack.
    #[must_use]
    pub const fn arena_capacity_before_stacks(&self) -> u32 {
        PLATINUM_SDK_TS_SYSTEM_STACK_START - self.arena_low_candidate
    }

    /// Reserved system/launcher stack range.
    #[must_use]
    pub fn system_stack_range(&self) -> Range<u32> {
        PLATINUM_SDK_TS_SYSTEM_STACK_START..PLATINUM_SDK_TS_IRQ_STACK_START
    }

    /// Reserved ARM9 IRQ-mode stack range.
    #[must_use]
    pub fn irq_stack_range(&self) -> Range<u32> {
        PLATINUM_SDK_TS_IRQ_STACK_START..PLATINUM_SDK_TS_IRQ_STACK_END
    }

    /// Resident ranges which intersected DTCM during measurement.
    #[must_use]
    pub fn footprint(&self) -> &NdsArm9MemoryFootprint {
        &self.footprint
    }

    /// Builds the fixed DTCM backing from the parsed Nitro autoload sections.
    ///
    /// Storage starts zeroed, so BSS and unused bytes stay cleared. Initialized
    /// bytes are copied from the expanded ARM9 image to their DS destination.
    /// The caller must pass the same parameters and expanded image used to
    /// measure this layout.
    pub fn materialize_backing(
        &self,
        params: &NdsArm9ModuleParams,
        expanded_arm9: &[u8],
    ) -> Result<Vec<u8>, PlatinumSdkTsDtcMemoryBackingError> {
        let size = PLATINUM_SDK_TS_DTCM_SIZE as usize;
        let mut backing = Vec::new();
        backing
            .try_reserve_exact(size)
            .map_err(|_| PlatinumSdkTsDtcMemoryBackingError::AllocationFailed { size })?;
        backing.resize(size, 0);

        let dtcm_start = PLATINUM_SDK_TS_DTCM_BASE;
        let dtcm_end = PLATINUM_SDK_TS_DTCM_END;
        let static_bss = params.static_bss_range();
        let metadata_size = params.sections().len().saturating_mul(std::mem::size_of::<(
            u32,
            u32,
            usize,
            NdsArm9CopySection,
        )>());
        let mut resident_sections = Vec::new();
        resident_sections
            .try_reserve_exact(params.sections().len())
            .map_err(|_| PlatinumSdkTsDtcMemoryBackingError::AllocationFailed {
                size: metadata_size,
            })?;

        for (section_index, section) in params.sections().iter().copied().enumerate() {
            let section_end = section.ram_end().ok_or(
                PlatinumSdkTsDtcMemoryBackingError::SectionAddressOverflow { section_index },
            )?;
            let clipped_start = section.ram_address.max(dtcm_start);
            let clipped_end = section_end.min(dtcm_end);
            if clipped_start >= clipped_end {
                continue;
            }
            if static_bss
                .as_ref()
                .is_some_and(|range| clipped_start < range.end && range.start < clipped_end)
            {
                return Err(
                    PlatinumSdkTsDtcMemoryBackingError::StaticBssOverlapsSection { section_index },
                );
            }
            resident_sections.push((clipped_start, clipped_end, section_index, section));
        }

        resident_sections.sort_unstable_by_key(|entry| (entry.0, entry.1));
        for pair in resident_sections.windows(2) {
            if pair[1].0 < pair[0].1 {
                return Err(PlatinumSdkTsDtcMemoryBackingError::OverlappingSections {
                    first_section: pair[0].2,
                    second_section: pair[1].2,
                });
            }
        }

        for (clipped_start, clipped_end, section_index, section) in resident_sections {
            let initialized_end = section
                .ram_address
                .checked_add(section.initialized_size)
                .ok_or(PlatinumSdkTsDtcMemoryBackingError::SectionAddressOverflow {
                    section_index,
                })?;
            let copy_start = clipped_start.max(section.ram_address);
            let copy_end = clipped_end.min(initialized_end);
            if copy_start >= copy_end {
                continue;
            }

            let source_offset = section
                .payload_offset
                .checked_add((copy_start - section.ram_address) as usize)
                .ok_or(
                    PlatinumSdkTsDtcMemoryBackingError::SectionPayloadOutOfBounds {
                        section_index,
                        offset: section.payload_offset,
                        size: section.initialized_size as usize,
                        image_length: expanded_arm9.len(),
                    },
                )?;
            let copy_length = (copy_end - copy_start) as usize;
            let source_end = source_offset.checked_add(copy_length).ok_or(
                PlatinumSdkTsDtcMemoryBackingError::SectionPayloadOutOfBounds {
                    section_index,
                    offset: source_offset,
                    size: copy_length,
                    image_length: expanded_arm9.len(),
                },
            )?;
            let source = expanded_arm9.get(source_offset..source_end).ok_or(
                PlatinumSdkTsDtcMemoryBackingError::SectionPayloadOutOfBounds {
                    section_index,
                    offset: source_offset,
                    size: copy_length,
                    image_length: expanded_arm9.len(),
                },
            )?;
            let destination_offset = (copy_start - dtcm_start) as usize;
            let destination_end = destination_offset + copy_length;
            backing[destination_offset..destination_end].copy_from_slice(source);
        }

        Ok(backing)
    }
}

/// Errors while materializing Platinum's 16 KiB ARM9 DTCM backing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatinumSdkTsDtcMemoryBackingError {
    /// The DTCM backing could not reserve its fixed storage.
    AllocationFailed {
        /// Requested DTCM backing size in bytes.
        size: usize,
    },
    /// A copy section's DS address range overflowed.
    SectionAddressOverflow {
        /// Index in the Nitro ARM9 copy/autoload table.
        section_index: usize,
    },
    /// Two autoload sections overlap inside DTCM.
    OverlappingSections {
        /// First overlapping copy-table section.
        first_section: usize,
        /// Second overlapping copy-table section.
        second_section: usize,
    },
    /// A DTCM section references bytes outside the expanded ARM9 image.
    SectionPayloadOutOfBounds {
        /// Index in the Nitro ARM9 copy/autoload table.
        section_index: usize,
        /// Offset of the payload in the expanded ARM9 image.
        offset: usize,
        /// Number of bytes required from the expanded image.
        size: usize,
        /// Total expanded ARM9 image length.
        image_length: usize,
    },
    /// An initialized DTCM section overlaps the module's static BSS range.
    StaticBssOverlapsSection {
        /// Index in the Nitro ARM9 copy/autoload table.
        section_index: usize,
    },
}

impl Display for PlatinumSdkTsDtcMemoryBackingError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::AllocationFailed { size } => {
                write!(
                    formatter,
                    "não foi possível reservar o backing DTCM de {size} bytes"
                )
            }
            Self::SectionAddressOverflow { section_index } => write!(
                formatter,
                "endereço da seção autoload DTCM {section_index} excede 32 bits"
            ),
            Self::OverlappingSections {
                first_section,
                second_section,
            } => write!(
                formatter,
                "seções autoload DTCM {first_section} e {second_section} se sobrepõem"
            ),
            Self::SectionPayloadOutOfBounds {
                section_index,
                offset,
                size,
                image_length,
            } => write!(
                formatter,
                "payload da seção DTCM {section_index} ({offset:#X}+{size:#X}) excede a imagem ARM9 de {image_length:#X} bytes"
            ),
            Self::StaticBssOverlapsSection { section_index } => write!(
                formatter,
                "seção autoload DTCM {section_index} se sobrepõe ao BSS estático"
            ),
        }
    }
}

impl Error for PlatinumSdkTsDtcMemoryBackingError {}

/// Measured resident ARM9 ranges for a caller-supplied memory window.
///
/// The high-watermark includes the implicit static image section, static BSS,
/// copy/autoload sections and ARM9 overlays that intersect the window. It does
/// not include unrelated heap reservations, thread stacks, SDK bookkeeping or
/// linker padding beyond the 32-byte alignment applied to the candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NdsArm9MemoryFootprint {
    memory_window: Range<u32>,
    occupied_ranges: Vec<NdsArm9ResidentRange>,
    highest_occupied_address: Option<u32>,
    candidate_arena_low: Option<u32>,
}

impl NdsArm9MemoryFootprint {
    /// Measures ARM9 occupancy inside a caller-supplied RAM/arena window.
    ///
    /// The candidate low cursor is the highest intersecting resident address
    /// rounded up to 32 bytes. It is a lower bound derived from loaded image
    /// metadata, not proof of the SDK_MAIN_ARENA_LO linker symbol.
    pub fn measure(
        params: &NdsArm9ModuleParams,
        overlays: &NdsOverlayTable,
        memory_window: Range<u32>,
    ) -> Result<Self, NdsArm9MemoryFootprintError> {
        if memory_window.start >= memory_window.end {
            return Err(NdsArm9MemoryFootprintError::InvalidMemoryWindow {
                start: memory_window.start,
                end: memory_window.end,
            });
        }
        if overlays.processor() != OverlayProcessor::Arm9 {
            return Err(NdsArm9MemoryFootprintError::WrongOverlayProcessor(
                overlays.processor(),
            ));
        }

        let initial_end = params.auto_load_start;
        if initial_end < params.arm9_load_address {
            return Err(
                NdsArm9MemoryFootprintError::InvalidInitialStaticImageRange {
                    start: params.arm9_load_address,
                    end: initial_end,
                },
            );
        }

        let capacity = 2_usize
            .checked_add(params.sections.len())
            .and_then(|count| count.checked_add(overlays.len()))
            .ok_or(NdsArm9MemoryFootprintError::AllocationFailed { count: usize::MAX })?;
        let mut occupied_ranges = Vec::new();
        occupied_ranges
            .try_reserve_exact(capacity)
            .map_err(|_| NdsArm9MemoryFootprintError::AllocationFailed { count: capacity })?;
        let mut highest_occupied_address = None;

        include_resident_range(
            &mut occupied_ranges,
            &mut highest_occupied_address,
            &memory_window,
            NdsArm9ResidentRangeSource::InitialStaticImage,
            params.arm9_load_address,
            initial_end,
        );

        if let Some(range) = params.static_bss_range() {
            include_resident_range(
                &mut occupied_ranges,
                &mut highest_occupied_address,
                &memory_window,
                NdsArm9ResidentRangeSource::StaticBss,
                range.start,
                range.end,
            );
        }

        for (index, section) in params.sections().iter().enumerate() {
            let end =
                section
                    .ram_end()
                    .ok_or(NdsArm9MemoryFootprintError::ResidentRangeOverflow(
                        NdsArm9ResidentRangeSource::AutoLoadSection(index),
                    ))?;
            include_resident_range(
                &mut occupied_ranges,
                &mut highest_occupied_address,
                &memory_window,
                NdsArm9ResidentRangeSource::AutoLoadSection(index),
                section.ram_address,
                end,
            );
        }

        for overlay in overlays.entries() {
            let end =
                overlay
                    .ram_end()
                    .ok_or(NdsArm9MemoryFootprintError::ResidentRangeOverflow(
                        NdsArm9ResidentRangeSource::Overlay(overlay.id),
                    ))?;
            include_resident_range(
                &mut occupied_ranges,
                &mut highest_occupied_address,
                &memory_window,
                NdsArm9ResidentRangeSource::Overlay(overlay.id),
                overlay.ram_address,
                end,
            );
        }

        let candidate_arena_low = highest_occupied_address
            .and_then(|address| address.checked_add(31))
            .map(|address| address & !31)
            .filter(|address| *address <= memory_window.end);

        Ok(Self {
            memory_window,
            occupied_ranges,
            highest_occupied_address,
            candidate_arena_low,
        })
    }

    /// Memory window used for the measurement.
    #[must_use]
    pub fn memory_window(&self) -> Range<u32> {
        self.memory_window.clone()
    }

    /// Resident ranges intersecting the selected window, in source order.
    #[must_use]
    pub fn occupied_ranges(&self) -> &[NdsArm9ResidentRange] {
        &self.occupied_ranges
    }

    /// Highest exclusive address occupied by the measured ARM9 ranges.
    #[must_use]
    pub const fn highest_occupied_address(&self) -> Option<u32> {
        self.highest_occupied_address
    }

    /// 32-byte-aligned candidate low cursor, when it fits the selected window.
    ///
    /// This remains a lower bound, not the final linker-generated arena symbol.
    #[must_use]
    pub const fn candidate_arena_low(&self) -> Option<u32> {
        self.candidate_arena_low
    }

    /// Validates a low boundary supplied by a link map or a trusted loader.
    ///
    /// This checks alignment, the measured resident-image lower bound and
    /// remaining capacity in the selected window. It does not derive or
    /// authenticate the SDK_MAIN_ARENA_LO linker symbol; the caller must
    /// supply that value from the actual linked Platinum image.
    pub fn validate_linker_arena_low(&self, low: u32) -> Result<(), NdsArm9MemoryFootprintError> {
        if !low.is_multiple_of(32) {
            return Err(NdsArm9MemoryFootprintError::MisalignedLinkerArenaLow(low));
        }
        if low <= self.memory_window.start || low >= self.memory_window.end {
            return Err(NdsArm9MemoryFootprintError::LinkerArenaLowOutsideWindow {
                low,
                start: self.memory_window.start,
                end: self.memory_window.end,
            });
        }
        let Some(highest) = self.highest_occupied_address else {
            return Err(NdsArm9MemoryFootprintError::NoMeasuredResidentRanges);
        };
        let Some(minimum) = self.candidate_arena_low else {
            return Err(
                NdsArm9MemoryFootprintError::NoArenaCapacityAfterResidentFootprint {
                    highest,
                    window_end: self.memory_window.end,
                },
            );
        };
        if minimum >= self.memory_window.end {
            return Err(
                NdsArm9MemoryFootprintError::NoArenaCapacityAfterResidentFootprint {
                    highest,
                    window_end: self.memory_window.end,
                },
            );
        }
        if low < minimum {
            return Err(
                NdsArm9MemoryFootprintError::LinkerArenaLowBelowResidentFootprint { low, minimum },
            );
        }
        Ok(())
    }
}

fn include_resident_range(
    occupied: &mut Vec<NdsArm9ResidentRange>,
    highest: &mut Option<u32>,
    window: &Range<u32>,
    source: NdsArm9ResidentRangeSource,
    start: u32,
    end: u32,
) {
    if start >= end || end <= window.start || start >= window.end {
        return;
    }

    let clipped_start = start.max(window.start);
    let clipped_end = end.min(window.end);
    occupied.push(NdsArm9ResidentRange {
        source,
        range: clipped_start..clipped_end,
    });
    *highest = Some(highest.map_or(clipped_end, |current| current.max(clipped_end)));
}

fn resolve_code_settings_pointer(
    image: &[u8],
    load_address: u32,
    pointer_address: u32,
) -> Option<usize> {
    if pointer_address == 0 {
        return None;
    }
    let pointer_word_address = pointer_address.checked_sub(4)?;
    let pointer_word_offset = pointer_word_address.checked_sub(load_address)?;
    let pointer_word_offset = usize::try_from(pointer_word_offset).ok()?;
    let pointer_word_end = pointer_word_offset.checked_add(4)?;
    if pointer_word_end > image.len() {
        return None;
    }
    let module_params_address = read_u32_le(image, pointer_word_offset);
    let module_params_offset = module_params_address.checked_sub(load_address)?;
    let module_params_offset = usize::try_from(module_params_offset).ok()?;
    let module_params_end = module_params_offset.checked_add(NDS_ARM9_MODULE_PARAMS_SIZE)?;
    if module_params_end > image.len() || !has_nitro_marker(image, module_params_offset) {
        return None;
    }
    Some(module_params_offset)
}

fn find_nitro_marker(image: &[u8]) -> Option<usize> {
    let search_end = image.len().min(SETTINGS_SEARCH_LIMIT);
    if search_end < NDS_ARM9_MODULE_PARAMS_SIZE {
        return None;
    }
    let last_candidate = search_end - NDS_ARM9_MODULE_PARAMS_SIZE;
    (0..=last_candidate)
        .step_by(4)
        .find(|offset| has_nitro_marker(image, *offset))
}

fn has_nitro_marker(image: &[u8], offset: usize) -> bool {
    let Some(marker_offset) = offset.checked_add(NDS_ARM9_MODULE_MARKER_OFFSET) else {
        return false;
    };
    let Some(marker_end) = marker_offset.checked_add(8) else {
        return false;
    };
    marker_end <= image.len()
        && read_u32_le(image, marker_offset) == MODULE_MARKER_BE
        && read_u32_le(image, marker_offset + 4) == MODULE_MARKER_LE
}

fn parse_copy_sections(
    image: &[u8],
    load_address: u32,
    image_end: u32,
    table_start: u32,
    table_end: u32,
    data_start: u32,
) -> Result<Vec<NdsArm9CopySection>, NdsArm9ModuleParamsError> {
    if table_start == 0 && table_end == 0 {
        return Ok(Vec::new());
    }
    if table_start == 0 || table_end < table_start {
        return Err(NdsArm9ModuleParamsError::InvalidCopyTableRange {
            start: table_start,
            end: table_end,
        });
    }
    let table_length = table_end - table_start;
    if !(table_length as usize).is_multiple_of(COPY_SECTION_SIZE) {
        return Err(NdsArm9ModuleParamsError::MisalignedCopyTable {
            length: table_length,
        });
    }
    if table_start < load_address || table_end > image_end {
        return Err(NdsArm9ModuleParamsError::CopyTableOutOfBounds {
            start: table_start,
            end: table_end,
            load_address,
            image_end,
        });
    }
    if data_start < load_address || data_start > image_end {
        return Err(NdsArm9ModuleParamsError::AutoLoadDataOutOfBounds {
            address: data_start,
            load_address,
            image_end,
        });
    }

    let count = usize::try_from(table_length / COPY_SECTION_SIZE as u32).unwrap_or(usize::MAX);
    if count > MAX_NDS_ARM9_COPY_SECTIONS {
        return Err(NdsArm9ModuleParamsError::TooManyCopySections {
            count,
            maximum: MAX_NDS_ARM9_COPY_SECTIONS,
        });
    }
    let table_offset = usize::try_from(table_start - load_address).unwrap_or(usize::MAX);
    let mut data_offset = usize::try_from(data_start - load_address).unwrap_or(usize::MAX);
    let mut sections = Vec::new();
    sections
        .try_reserve_exact(count)
        .map_err(|_| NdsArm9ModuleParamsError::AllocationFailed { count })?;

    for index in 0..count {
        let entry_offset = table_offset + index * COPY_SECTION_SIZE;
        let ram_address = read_u32_le(image, entry_offset);
        let initialized_size = read_u32_le(image, entry_offset + 4);
        let bss_size = read_u32_le(image, entry_offset + 8);
        ram_address
            .checked_add(initialized_size)
            .and_then(|end| end.checked_add(bss_size))
            .ok_or(NdsArm9ModuleParamsError::SectionAddressOverflow {
                ram_address,
                initialized_size,
                bss_size,
            })?;
        let payload_size = initialized_size as usize;
        let payload_end = data_offset.checked_add(payload_size).ok_or(
            NdsArm9ModuleParamsError::SectionDataOutOfBounds {
                offset: data_offset,
                size: payload_size,
                image_length: image.len(),
            },
        )?;
        if payload_end > image.len() {
            return Err(NdsArm9ModuleParamsError::SectionDataOutOfBounds {
                offset: data_offset,
                size: payload_size,
                image_length: image.len(),
            });
        }
        sections.push(NdsArm9CopySection {
            ram_address,
            initialized_size,
            bss_size,
            payload_offset: data_offset,
        });
        data_offset = payload_end;
    }

    Ok(sections)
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
    use super::{
        MODULE_MARKER_BE, MODULE_MARKER_LE, NDS_ARM9_MODULE_PARAMS_SIZE, NdsArm9ModuleParams,
        NdsArm9ModuleParamsError, PLATINUM_SDK_TS_MAIN_RAM_END,
        PLATINUM_SDK_TS_MAIN_RAM_PHYSICAL_SIZE, PLATINUM_SDK_TS_MAIN_RAM_SIZE,
        PlatinumSdkTsMainArenaLayout, PlatinumSdkTsMainMemoryBackingError,
    };
    use crate::overlay::{NdsOverlayTable, OverlayProcessor};

    const LOAD_ADDRESS: u32 = 0x0200_0000;

    fn make_module_image(pointer_address: u32) -> Vec<u8> {
        let mut image = vec![0_u8; 0x400];
        let params_offset = 0x100;
        let copy_table_offset = 0x200;
        let data_offset = 0x280;

        if pointer_address != 0 {
            let pointer_word_offset = usize::try_from(pointer_address - LOAD_ADDRESS - 4).unwrap();
            image[pointer_word_offset..pointer_word_offset + 4]
                .copy_from_slice(&(LOAD_ADDRESS + params_offset as u32).to_le_bytes());
        }

        let words = [
            LOAD_ADDRESS + copy_table_offset as u32,
            LOAD_ADDRESS + (copy_table_offset + 12) as u32,
            LOAD_ADDRESS + data_offset as u32,
            LOAD_ADDRESS + 0x300,
            LOAD_ADDRESS + 0x380,
            0,
            0x0200_0001,
            MODULE_MARKER_BE,
            MODULE_MARKER_LE,
        ];
        for (index, word) in words.into_iter().enumerate() {
            let offset = params_offset + index * 4;
            image[offset..offset + 4].copy_from_slice(&word.to_le_bytes());
        }
        image[copy_table_offset..copy_table_offset + 4]
            .copy_from_slice(&(LOAD_ADDRESS + 0x1000).to_le_bytes());
        image[copy_table_offset + 4..copy_table_offset + 8]
            .copy_from_slice(&0x20_u32.to_le_bytes());
        image[copy_table_offset + 8..copy_table_offset + 12]
            .copy_from_slice(&0x10_u32.to_le_bytes());
        image[data_offset..data_offset + 0x20].copy_from_slice(&[0xA5; 0x20]);
        image
    }

    #[test]
    fn materializes_initial_arm9_image_and_copy_sections_into_main_ram() {
        let mut image = make_module_image(0);
        image[0x20..0x30].fill(0x33);
        image[0x280..0x2A0].fill(0xA5);
        let params = NdsArm9ModuleParams::parse(&image, LOAD_ADDRESS, 0).unwrap();
        let overlays = NdsOverlayTable::empty(OverlayProcessor::Arm9);
        let layout = PlatinumSdkTsMainArenaLayout::measure(&params, &overlays).unwrap();

        let backing = layout.materialize_backing(&params, &image).unwrap();
        assert_eq!(
            backing.len(),
            PLATINUM_SDK_TS_MAIN_RAM_PHYSICAL_SIZE as usize
        );
        assert_eq!(&backing[0x20..0x30], &[0x33; 0x10]);
        assert_eq!(&backing[0x280..0x300], &[0; 0x80]);
        assert_eq!(&backing[0x300..0x380], &[0; 0x80]);
        assert_eq!(&backing[0x1000..0x1020], &[0xA5; 0x20]);
        assert_eq!(&backing[0x1020..0x1030], &[0; 0x10]);
        assert!(
            backing[PLATINUM_SDK_TS_MAIN_RAM_SIZE as usize..]
                .iter()
                .all(|byte| *byte == 0)
        );
    }

    #[test]
    fn main_ram_materialization_rejects_copy_sections_that_overlap_the_initial_image() {
        let image = make_module_image(0);
        let mut params = NdsArm9ModuleParams::parse(&image, LOAD_ADDRESS, 0).unwrap();
        params.sections[0].ram_address = LOAD_ADDRESS + 0x100;
        let overlays = NdsOverlayTable::empty(OverlayProcessor::Arm9);
        let layout = PlatinumSdkTsMainArenaLayout::measure(&params, &overlays).unwrap();

        assert!(matches!(
            layout.materialize_backing(&params, &image),
            Err(
                PlatinumSdkTsMainMemoryBackingError::SectionOverlapsInitialImage {
                    section_index: 0
                }
            )
        ));
    }

    #[test]
    fn main_ram_materialization_rejects_sections_in_the_reserved_top_memory_window() {
        let image = make_module_image(0);
        let mut params = NdsArm9ModuleParams::parse(&image, LOAD_ADDRESS, 0).unwrap();
        let overlays = NdsOverlayTable::empty(OverlayProcessor::Arm9);
        let layout = PlatinumSdkTsMainArenaLayout::measure(&params, &overlays).unwrap();
        params.sections[0].ram_address = PLATINUM_SDK_TS_MAIN_RAM_END - 0x10;

        assert!(matches!(
            layout.materialize_backing(&params, &image),
            Err(PlatinumSdkTsMainMemoryBackingError::SectionOutsideArena {
                section_index: 0,
                ..
            })
        ));
    }

    #[test]
    fn main_ram_materialization_rejects_sections_that_overlap_static_bss() {
        let image = make_module_image(0);
        let mut params = NdsArm9ModuleParams::parse(&image, LOAD_ADDRESS, 0).unwrap();
        params.sections[0].ram_address = LOAD_ADDRESS + 0x320;
        let overlays = NdsOverlayTable::empty(OverlayProcessor::Arm9);
        let layout = PlatinumSdkTsMainArenaLayout::measure(&params, &overlays).unwrap();

        assert!(matches!(
            layout.materialize_backing(&params, &image),
            Err(PlatinumSdkTsMainMemoryBackingError::StaticBssOverlapsSection { section_index: 0 })
        ));
    }

    #[test]
    fn resolves_module_params_through_header_pointer_and_parses_sections() {
        let pointer_address = LOAD_ADDRESS + 0x40;
        let image = make_module_image(pointer_address);
        let params = NdsArm9ModuleParams::parse(&image, LOAD_ADDRESS, pointer_address).unwrap();

        assert_eq!(params.module_params_address(), LOAD_ADDRESS + 0x100);
        assert_eq!(params.auto_load_list_offset(), LOAD_ADDRESS + 0x200);
        assert_eq!(params.auto_load_list_end(), LOAD_ADDRESS + 0x20C);
        assert_eq!(params.auto_load_start(), LOAD_ADDRESS + 0x280);
        assert_eq!(
            params.static_bss_range(),
            Some((LOAD_ADDRESS + 0x300)..(LOAD_ADDRESS + 0x380))
        );
        assert_eq!(params.sdk_version(), 0x0200_0001);
        assert_eq!(params.nitro_code_be(), MODULE_MARKER_BE);
        assert_eq!(params.nitro_code_le(), MODULE_MARKER_LE);
        assert_eq!(params.sections().len(), 1);
        assert_eq!(params.sections()[0].ram_address, LOAD_ADDRESS + 0x1000);
        assert_eq!(params.sections()[0].initialized_size, 0x20);
        assert_eq!(params.sections()[0].bss_size, 0x10);
        assert_eq!(params.sections()[0].payload_offset, 0x280);
        assert_eq!(params.sections()[0].ram_end(), Some(LOAD_ADDRESS + 0x1030));
        assert_eq!(
            params.resident_sections_high_watermark(),
            Some(LOAD_ADDRESS + 0x1030)
        );
        assert_eq!(NDS_ARM9_MODULE_PARAMS_SIZE, 0x24);
    }

    #[test]
    fn falls_back_to_marker_when_header_pointer_is_absent_or_invalid() {
        let mut image = make_module_image(0);
        assert_eq!(
            NdsArm9ModuleParams::parse(&image, LOAD_ADDRESS, 0)
                .unwrap()
                .module_params_address(),
            LOAD_ADDRESS + 0x100
        );

        let invalid_pointer = LOAD_ADDRESS + 0x3FC;
        image[0x3F8..0x3FC].copy_from_slice(&(LOAD_ADDRESS + 0x200).to_le_bytes());
        assert_eq!(
            NdsArm9ModuleParams::parse(&image, LOAD_ADDRESS, invalid_pointer)
                .unwrap()
                .module_params_address(),
            LOAD_ADDRESS + 0x100
        );
    }

    #[test]
    fn rejects_invalid_static_bss_order() {
        let mut image = make_module_image(0);
        image[0x10C..0x110].copy_from_slice(&(LOAD_ADDRESS + 0x380).to_le_bytes());
        image[0x110..0x114].copy_from_slice(&(LOAD_ADDRESS + 0x300).to_le_bytes());
        assert!(matches!(
            NdsArm9ModuleParams::parse(&image, LOAD_ADDRESS, 0),
            Err(NdsArm9ModuleParamsError::InvalidStaticBssRange { .. })
        ));
    }

    #[test]
    fn rejects_out_of_bounds_and_misaligned_copy_tables() {
        let mut image = make_module_image(0);
        image[0x100..0x104].copy_from_slice(&(LOAD_ADDRESS + 0x3F0).to_le_bytes());
        image[0x104..0x108].copy_from_slice(&(LOAD_ADDRESS + 0x408).to_le_bytes());
        assert!(matches!(
            NdsArm9ModuleParams::parse(&image, LOAD_ADDRESS, 0),
            Err(NdsArm9ModuleParamsError::CopyTableOutOfBounds { .. })
        ));

        let mut image = make_module_image(0);
        image[0x100..0x104].copy_from_slice(&(LOAD_ADDRESS + 0x200).to_le_bytes());
        image[0x104..0x108].copy_from_slice(&(LOAD_ADDRESS + 0x20D).to_le_bytes());
        assert!(matches!(
            NdsArm9ModuleParams::parse(&image, LOAD_ADDRESS, 0),
            Err(NdsArm9ModuleParamsError::MisalignedCopyTable { .. })
        ));
    }

    #[test]
    fn rejects_section_ram_overflow_and_truncated_payload() {
        let mut image = make_module_image(0);
        image[0x200..0x204].copy_from_slice(&0xFFFF_FFF0_u32.to_le_bytes());
        image[0x204..0x208].copy_from_slice(&0x20_u32.to_le_bytes());
        image[0x208..0x20C].copy_from_slice(&0x10_u32.to_le_bytes());
        assert!(matches!(
            NdsArm9ModuleParams::parse(&image, LOAD_ADDRESS, 0),
            Err(NdsArm9ModuleParamsError::SectionAddressOverflow { .. })
        ));

        let mut image = make_module_image(0);
        image[0x108..0x10C].copy_from_slice(&(LOAD_ADDRESS + 0x3F0).to_le_bytes());
        image[0x204..0x208].copy_from_slice(&0x20_u32.to_le_bytes());
        assert!(matches!(
            NdsArm9ModuleParams::parse(&image, LOAD_ADDRESS, 0),
            Err(NdsArm9ModuleParamsError::SectionDataOutOfBounds { .. })
        ));
    }

    #[test]
    fn measures_initial_image_bss_autoload_and_arm9_overlay_ranges() {
        use super::{NdsArm9MemoryFootprint, NdsArm9ResidentRangeSource};
        use crate::overlay::{NDS_OVERLAY_ENTRY_SIZE, NdsOverlayTable, OverlayProcessor};

        let image = make_module_image(0);
        let params = NdsArm9ModuleParams::parse(&image, LOAD_ADDRESS, 0).unwrap();
        let mut overlay_bytes = [0_u8; NDS_OVERLAY_ENTRY_SIZE];
        overlay_bytes[0..4].copy_from_slice(&7_u32.to_le_bytes());
        overlay_bytes[4..8].copy_from_slice(&(LOAD_ADDRESS + 0x4000).to_le_bytes());
        overlay_bytes[8..12].copy_from_slice(&0x60_u32.to_le_bytes());
        overlay_bytes[12..16].copy_from_slice(&0x20_u32.to_le_bytes());
        let overlays = NdsOverlayTable::parse(OverlayProcessor::Arm9, &overlay_bytes, 1)
            .expect("overlay ARM9 válido");

        let footprint = NdsArm9MemoryFootprint::measure(
            &params,
            &overlays,
            LOAD_ADDRESS..(LOAD_ADDRESS + 0x8000),
        )
        .expect("footprint ARM9");
        assert_eq!(
            footprint.highest_occupied_address(),
            Some(LOAD_ADDRESS + 0x4080)
        );
        assert_eq!(footprint.candidate_arena_low(), Some(LOAD_ADDRESS + 0x4080));
        assert_eq!(footprint.occupied_ranges().len(), 4);
        assert_eq!(
            footprint.occupied_ranges()[0].source,
            NdsArm9ResidentRangeSource::InitialStaticImage
        );
        assert_eq!(
            footprint.occupied_ranges()[3].source,
            NdsArm9ResidentRangeSource::Overlay(7)
        );
    }

    #[test]
    fn materializes_only_dtcm_autoload_bytes_and_leaves_bss_zeroed() {
        use super::{PLATINUM_SDK_TS_DTCM_BASE, PlatinumSdkTsDtcMemoryLayout};
        use crate::overlay::{NDS_OVERLAY_ENTRY_SIZE, NdsOverlayTable, OverlayProcessor};

        let mut image = make_module_image(0);
        image[0x200..0x204].copy_from_slice(&(PLATINUM_SDK_TS_DTCM_BASE + 0x100).to_le_bytes());
        image[0x204..0x208].copy_from_slice(&4_u32.to_le_bytes());
        image[0x208..0x20C].copy_from_slice(&4_u32.to_le_bytes());
        image[0x280..0x284].copy_from_slice(&[0x11, 0x22, 0x33, 0x44]);
        let params = NdsArm9ModuleParams::parse(&image, LOAD_ADDRESS, 0)
            .expect("module params com seção DTCM");

        let mut overlay_bytes = vec![0_u8; NDS_OVERLAY_ENTRY_SIZE];
        overlay_bytes[0..4].copy_from_slice(&1_u32.to_le_bytes());
        overlay_bytes[4..8].copy_from_slice(&0x0220_0000_u32.to_le_bytes());
        overlay_bytes[8..12].copy_from_slice(&0x100_u32.to_le_bytes());
        let overlays = NdsOverlayTable::parse(OverlayProcessor::Arm9, &overlay_bytes, 1)
            .expect("tabela ARM9 válida");
        let layout =
            PlatinumSdkTsDtcMemoryLayout::measure(&params, &overlays).expect("layout DTCM válido");
        let backing = layout
            .materialize_backing(&params, &image)
            .expect("materializar payload DTCM");

        assert_eq!(backing.len(), super::PLATINUM_SDK_TS_DTCM_SIZE as usize);
        assert_eq!(&backing[0x100..0x104], &[0x11, 0x22, 0x33, 0x44]);
        assert_eq!(&backing[0x104..0x108], &[0; 4]);
        assert!(backing[..0x100].iter().all(|byte| *byte == 0));
    }

    #[test]
    fn refuses_overlapping_dtcm_copy_sections_before_materializing() {
        use super::{
            PLATINUM_SDK_TS_DTCM_BASE, PlatinumSdkTsDtcMemoryBackingError,
            PlatinumSdkTsDtcMemoryLayout,
        };
        use crate::overlay::{NDS_OVERLAY_ENTRY_SIZE, NdsOverlayTable, OverlayProcessor};

        let mut image = make_module_image(0);
        image[0x100..0x104].copy_from_slice(&(LOAD_ADDRESS + 0x200).to_le_bytes());
        image[0x104..0x108].copy_from_slice(&(LOAD_ADDRESS + 0x218).to_le_bytes());
        image[0x200..0x204].copy_from_slice(&(PLATINUM_SDK_TS_DTCM_BASE + 0x100).to_le_bytes());
        image[0x204..0x208].copy_from_slice(&8_u32.to_le_bytes());
        image[0x208..0x20C].copy_from_slice(&0_u32.to_le_bytes());
        image[0x20C..0x210].copy_from_slice(&(PLATINUM_SDK_TS_DTCM_BASE + 0x104).to_le_bytes());
        image[0x210..0x214].copy_from_slice(&8_u32.to_le_bytes());
        image[0x214..0x218].copy_from_slice(&0_u32.to_le_bytes());
        let params = NdsArm9ModuleParams::parse(&image, LOAD_ADDRESS, 0)
            .expect("module params com duas seções DTCM");
        let mut overlay_bytes = vec![0_u8; NDS_OVERLAY_ENTRY_SIZE];
        overlay_bytes[0..4].copy_from_slice(&1_u32.to_le_bytes());
        overlay_bytes[4..8].copy_from_slice(&0x0220_0000_u32.to_le_bytes());
        overlay_bytes[8..12].copy_from_slice(&0x100_u32.to_le_bytes());
        let overlays = NdsOverlayTable::parse(OverlayProcessor::Arm9, &overlay_bytes, 1)
            .expect("tabela ARM9 válida");
        let layout =
            PlatinumSdkTsDtcMemoryLayout::measure(&params, &overlays).expect("footprint válido");

        assert!(matches!(
            layout.materialize_backing(&params, &image),
            Err(PlatinumSdkTsDtcMemoryBackingError::OverlappingSections {
                first_section: 0,
                second_section: 1
            })
        ));
    }

    #[test]
    fn reconstructs_platinum_dtcm_autoload_and_reserved_stack_bounds() {
        use super::{
            PLATINUM_SDK_TS_DTCM_BASE, PLATINUM_SDK_TS_DTCM_END, PLATINUM_SDK_TS_IRQ_STACK_END,
            PLATINUM_SDK_TS_IRQ_STACK_START, PLATINUM_SDK_TS_SYSTEM_STACK_START,
            PlatinumSdkTsDtcMemoryLayout,
        };
        use crate::overlay::{NDS_OVERLAY_ENTRY_SIZE, NdsOverlayTable, OverlayProcessor};

        let mut image = make_module_image(0);
        image[0x200..0x204].copy_from_slice(&(PLATINUM_SDK_TS_DTCM_BASE + 0x100).to_le_bytes());
        image[0x204..0x208].copy_from_slice(&0x20_u32.to_le_bytes());
        image[0x208..0x20C].copy_from_slice(&0x10_u32.to_le_bytes());
        let params = NdsArm9ModuleParams::parse(&image, LOAD_ADDRESS, 0)
            .expect("module params com uma seção DTCM");

        let mut overlay_bytes = vec![0_u8; NDS_OVERLAY_ENTRY_SIZE];
        overlay_bytes[0..4].copy_from_slice(&1_u32.to_le_bytes());
        overlay_bytes[4..8].copy_from_slice(&0x0220_0000_u32.to_le_bytes());
        overlay_bytes[8..12].copy_from_slice(&0x100_u32.to_le_bytes());
        let overlays = NdsOverlayTable::parse(OverlayProcessor::Arm9, &overlay_bytes, 1)
            .expect("tabela ARM9 válida");

        let layout = PlatinumSdkTsDtcMemoryLayout::measure(&params, &overlays)
            .expect("payload DTCM cabe antes das stacks");
        assert_eq!(
            layout.dtcm_range(),
            PLATINUM_SDK_TS_DTCM_BASE..PLATINUM_SDK_TS_DTCM_END
        );
        assert_eq!(
            layout.autoload_high_watermark(),
            Some(PLATINUM_SDK_TS_DTCM_BASE + 0x130)
        );
        assert_eq!(
            layout.arena_low_candidate(),
            PLATINUM_SDK_TS_DTCM_BASE + 0x140
        );
        assert_eq!(
            layout.system_stack_range(),
            PLATINUM_SDK_TS_SYSTEM_STACK_START..PLATINUM_SDK_TS_IRQ_STACK_START
        );
        assert_eq!(
            layout.irq_stack_range(),
            PLATINUM_SDK_TS_IRQ_STACK_START..PLATINUM_SDK_TS_IRQ_STACK_END
        );
        assert_eq!(
            layout.arena_capacity_before_stacks(),
            PLATINUM_SDK_TS_SYSTEM_STACK_START - (PLATINUM_SDK_TS_DTCM_BASE + 0x140)
        );
    }

    #[test]
    fn rejects_dtcm_autoload_that_overlaps_the_system_stack() {
        use super::{
            PLATINUM_SDK_TS_SYSTEM_STACK_START, PlatinumSdkTsDtcMemoryLayout,
            PlatinumSdkTsDtcMemoryLayoutError,
        };
        use crate::overlay::{NDS_OVERLAY_ENTRY_SIZE, NdsOverlayTable, OverlayProcessor};

        let mut image = make_module_image(0);
        image[0x200..0x204]
            .copy_from_slice(&(PLATINUM_SDK_TS_SYSTEM_STACK_START - 0x10).to_le_bytes());
        image[0x204..0x208].copy_from_slice(&0x40_u32.to_le_bytes());
        image[0x208..0x20C].copy_from_slice(&0_u32.to_le_bytes());
        let params = NdsArm9ModuleParams::parse(&image, LOAD_ADDRESS, 0)
            .expect("module params com seção que invade stack");

        let mut overlay_bytes = vec![0_u8; NDS_OVERLAY_ENTRY_SIZE];
        overlay_bytes[0..4].copy_from_slice(&1_u32.to_le_bytes());
        overlay_bytes[4..8].copy_from_slice(&0x0220_0000_u32.to_le_bytes());
        overlay_bytes[8..12].copy_from_slice(&0x100_u32.to_le_bytes());
        let overlays = NdsOverlayTable::parse(OverlayProcessor::Arm9, &overlay_bytes, 1)
            .expect("tabela ARM9 válida");

        assert!(matches!(
            PlatinumSdkTsDtcMemoryLayout::measure(&params, &overlays),
            Err(PlatinumSdkTsDtcMemoryLayoutError::AutoloadOverlapsSystemStack { .. })
        ));
    }

    #[test]
    fn empty_dtcm_autoload_keeps_the_arena_at_the_dtc_memory_base() {
        use super::{PLATINUM_SDK_TS_DTCM_BASE, PlatinumSdkTsDtcMemoryLayout};
        use crate::overlay::{NDS_OVERLAY_ENTRY_SIZE, NdsOverlayTable, OverlayProcessor};

        let image = make_module_image(0);
        let params = NdsArm9ModuleParams::parse(&image, LOAD_ADDRESS, 0)
            .expect("module params sem payload DTCM");
        let mut overlay_bytes = vec![0_u8; NDS_OVERLAY_ENTRY_SIZE];
        overlay_bytes[0..4].copy_from_slice(&1_u32.to_le_bytes());
        overlay_bytes[4..8].copy_from_slice(&0x0220_0000_u32.to_le_bytes());
        overlay_bytes[8..12].copy_from_slice(&0x100_u32.to_le_bytes());
        let overlays = NdsOverlayTable::parse(OverlayProcessor::Arm9, &overlay_bytes, 1)
            .expect("tabela ARM9 válida");

        let layout =
            PlatinumSdkTsDtcMemoryLayout::measure(&params, &overlays).expect("DTCM vazio válido");
        assert_eq!(layout.autoload_high_watermark(), None);
        assert_eq!(layout.arena_low_candidate(), PLATINUM_SDK_TS_DTCM_BASE);
    }

    #[test]
    fn reconstructs_platinum_sdk_ts_main_arena_from_image_metadata() {
        use super::{
            PLATINUM_MAIN_ARENA_ALIGNMENT, PLATINUM_SDK_TS_MAIN_RAM_END,
            PlatinumSdkTsMainArenaLayout,
        };
        use crate::overlay::{NDS_OVERLAY_ENTRY_SIZE, NdsOverlayTable, OverlayProcessor};

        let image = make_module_image(0);
        let params = NdsArm9ModuleParams::parse(&image, LOAD_ADDRESS, 0).unwrap();

        // One overlay occupies SDK_4M/SDK_TS Main RAM. The other two model MainEx
        // and ITCM placements and must not move the Main Arena low boundary.
        let mut overlay_bytes = vec![0_u8; NDS_OVERLAY_ENTRY_SIZE * 3];
        let records = [
            (1_u32, 0x0220_0000_u32, 0x101_u32, 0x0F_u32),
            (2_u32, 0x023E_0000_u32, 0x100_u32, 0x20_u32),
            (3_u32, 0x01FF_8000_u32, 0x020_u32, 0_u32),
        ];
        for (index, (id, address, size, bss)) in records.into_iter().enumerate() {
            let offset = index * NDS_OVERLAY_ENTRY_SIZE;
            overlay_bytes[offset..offset + 4].copy_from_slice(&id.to_le_bytes());
            overlay_bytes[offset + 4..offset + 8].copy_from_slice(&address.to_le_bytes());
            overlay_bytes[offset + 8..offset + 12].copy_from_slice(&size.to_le_bytes());
            overlay_bytes[offset + 12..offset + 16].copy_from_slice(&bss.to_le_bytes());
        }
        let overlays =
            NdsOverlayTable::parse(OverlayProcessor::Arm9, &overlay_bytes, records.len())
                .expect("tabela de overlays ARM9 válida");

        let layout =
            PlatinumSdkTsMainArenaLayout::measure(&params, &overlays).expect("layout Main");
        let expected_end = 0x0220_0000 + 0x101 + 0x0F;
        let expected_low = (expected_end + PLATINUM_MAIN_ARENA_ALIGNMENT - 1)
            & !(PLATINUM_MAIN_ARENA_ALIGNMENT - 1);

        assert_eq!(
            layout.footprint().highest_occupied_address(),
            Some(expected_end)
        );
        assert_eq!(layout.linker_low(), expected_low);
        assert_eq!(layout.linker_low() % PLATINUM_MAIN_ARENA_ALIGNMENT, 0);
        assert_eq!(layout.arena_high(), PLATINUM_SDK_TS_MAIN_RAM_END);
        assert_eq!(
            layout.capacity(),
            PLATINUM_SDK_TS_MAIN_RAM_END - expected_low
        );
        assert!(
            layout
                .footprint()
                .occupied_ranges()
                .iter()
                .all(|range| range.range.end <= PLATINUM_SDK_TS_MAIN_RAM_END)
        );
    }

    #[test]
    fn rejects_footprints_measured_for_a_different_memory_profile() {
        use super::{
            NdsArm9MemoryFootprint, NdsArm9MemoryFootprintError, PlatinumSdkTsMainArenaLayout,
        };
        use crate::overlay::{NdsOverlayTable, OverlayProcessor};

        let image = make_module_image(0);
        let params = NdsArm9ModuleParams::parse(&image, LOAD_ADDRESS, 0).unwrap();
        let overlays = NdsOverlayTable::empty(OverlayProcessor::Arm9);
        let footprint =
            NdsArm9MemoryFootprint::measure(&params, &overlays, 0x0200_0000..0x0238_0000).unwrap();

        assert!(matches!(
            PlatinumSdkTsMainArenaLayout::from_footprint(footprint),
            Err(NdsArm9MemoryFootprintError::UnexpectedMemoryWindow {
                start: 0x0200_0000,
                end: 0x0238_0000,
            })
        ));
    }

    #[test]
    fn rejects_platinum_main_arena_when_resident_overlays_consume_the_window() {
        use super::{
            NdsArm9MemoryFootprintError, PLATINUM_SDK_TS_MAIN_RAM_END, PlatinumSdkTsMainArenaLayout,
        };
        use crate::overlay::{NDS_OVERLAY_ENTRY_SIZE, NdsOverlayTable, OverlayProcessor};

        let image = make_module_image(0);
        let params = NdsArm9ModuleParams::parse(&image, LOAD_ADDRESS, 0).unwrap();
        let mut overlay_bytes = [0_u8; NDS_OVERLAY_ENTRY_SIZE];
        overlay_bytes[0..4].copy_from_slice(&9_u32.to_le_bytes());
        overlay_bytes[4..8].copy_from_slice(&(PLATINUM_SDK_TS_MAIN_RAM_END - 0x20).to_le_bytes());
        overlay_bytes[8..12].copy_from_slice(&0x20_u32.to_le_bytes());
        let overlays = NdsOverlayTable::parse(OverlayProcessor::Arm9, &overlay_bytes, 1)
            .expect("tabela de overlays ARM9 válida");

        assert!(matches!(
            PlatinumSdkTsMainArenaLayout::measure(&params, &overlays),
            Err(NdsArm9MemoryFootprintError::NoArenaCapacityAfterResidentFootprint { .. })
        ));
    }

    #[test]
    fn validates_linker_low_against_measured_resident_footprint() {
        use super::{NdsArm9MemoryFootprint, NdsArm9MemoryFootprintError};
        use crate::overlay::{NDS_OVERLAY_ENTRY_SIZE, NdsOverlayTable, OverlayProcessor};

        let image = make_module_image(0);
        let params = NdsArm9ModuleParams::parse(&image, LOAD_ADDRESS, 0).unwrap();
        let mut overlay_bytes = [0_u8; NDS_OVERLAY_ENTRY_SIZE];
        overlay_bytes[0..4].copy_from_slice(&7_u32.to_le_bytes());
        overlay_bytes[4..8].copy_from_slice(&(LOAD_ADDRESS + 0x4000).to_le_bytes());
        overlay_bytes[8..12].copy_from_slice(&0x60_u32.to_le_bytes());
        overlay_bytes[12..16].copy_from_slice(&0x20_u32.to_le_bytes());
        let overlays = NdsOverlayTable::parse(OverlayProcessor::Arm9, &overlay_bytes, 1)
            .expect("overlay ARM9 válido");
        let footprint = NdsArm9MemoryFootprint::measure(
            &params,
            &overlays,
            LOAD_ADDRESS..(LOAD_ADDRESS + 0x8000),
        )
        .expect("footprint ARM9");

        assert_eq!(
            footprint.validate_linker_arena_low(LOAD_ADDRESS + 0x4080),
            Ok(())
        );
        assert!(matches!(
            footprint.validate_linker_arena_low(LOAD_ADDRESS + 0x407F),
            Err(NdsArm9MemoryFootprintError::MisalignedLinkerArenaLow(_))
        ));
        assert!(matches!(
            footprint.validate_linker_arena_low(LOAD_ADDRESS + 0x4000),
            Err(NdsArm9MemoryFootprintError::LinkerArenaLowBelowResidentFootprint { .. })
        ));
        assert!(matches!(
            footprint.validate_linker_arena_low(LOAD_ADDRESS + 0x8000),
            Err(NdsArm9MemoryFootprintError::LinkerArenaLowOutsideWindow { .. })
        ));
    }

    #[test]
    fn rejects_linker_low_when_resident_image_consumes_the_entire_window() {
        use super::{NdsArm9MemoryFootprint, NdsArm9MemoryFootprintError};
        use crate::overlay::{NDS_OVERLAY_ENTRY_SIZE, NdsOverlayTable, OverlayProcessor};

        let image = make_module_image(0);
        let params = NdsArm9ModuleParams::parse(&image, LOAD_ADDRESS, 0).unwrap();
        let mut overlay_bytes = [0_u8; NDS_OVERLAY_ENTRY_SIZE];
        overlay_bytes[0..4].copy_from_slice(&9_u32.to_le_bytes());
        overlay_bytes[4..8].copy_from_slice(&(LOAD_ADDRESS + 0x7F00).to_le_bytes());
        overlay_bytes[8..12].copy_from_slice(&0x80_u32.to_le_bytes());
        overlay_bytes[12..16].copy_from_slice(&0x80_u32.to_le_bytes());
        let overlays = NdsOverlayTable::parse(OverlayProcessor::Arm9, &overlay_bytes, 1)
            .expect("overlay ARM9 válido");
        let window = LOAD_ADDRESS..(LOAD_ADDRESS + 0x8000);
        let footprint = NdsArm9MemoryFootprint::measure(&params, &overlays, window.clone())
            .expect("footprint ARM9");

        assert_eq!(footprint.highest_occupied_address(), Some(window.end));
        assert_eq!(footprint.candidate_arena_low(), Some(window.end));
        assert!(matches!(
            footprint.validate_linker_arena_low(window.end - 0x20),
            Err(NdsArm9MemoryFootprintError::NoArenaCapacityAfterResidentFootprint { .. })
        ));
    }

    #[test]
    fn memory_footprint_ignores_nonintersecting_tcm_ranges_and_rejects_arm7_table() {
        use super::NdsArm9MemoryFootprint;
        use crate::overlay::{NdsOverlayTable, OverlayProcessor};

        let image = make_module_image(0);
        let mut params = NdsArm9ModuleParams::parse(&image, LOAD_ADDRESS, 0).unwrap();
        params.sections[0].ram_address = 0x01FF_8000;
        params.sections[0].initialized_size = 0x20;
        params.sections[0].bss_size = 0x10;
        let empty_arm9 = NdsOverlayTable::empty(OverlayProcessor::Arm9);
        let footprint = NdsArm9MemoryFootprint::measure(
            &params,
            &empty_arm9,
            LOAD_ADDRESS..(LOAD_ADDRESS + 0x8000),
        )
        .expect("footprint sem seção TCM");
        assert_eq!(
            footprint.highest_occupied_address(),
            Some(LOAD_ADDRESS + 0x380)
        );
        assert!(footprint.occupied_ranges().iter().all(|range| {
            range.range.start >= LOAD_ADDRESS && range.range.end <= LOAD_ADDRESS + 0x8000
        }));

        let arm7 = NdsOverlayTable::empty(OverlayProcessor::Arm7);
        assert!(matches!(
            NdsArm9MemoryFootprint::measure(&params, &arm7, LOAD_ADDRESS..(LOAD_ADDRESS + 0x8000)),
            Err(super::NdsArm9MemoryFootprintError::WrongOverlayProcessor(
                OverlayProcessor::Arm7
            ))
        ));
    }

    #[test]
    fn rejects_empty_image_and_missing_marker() {
        assert_eq!(
            NdsArm9ModuleParams::parse(&[], LOAD_ADDRESS, 0),
            Err(NdsArm9ModuleParamsError::EmptyImage)
        );
        assert_eq!(
            NdsArm9ModuleParams::parse(&[0; 0x100], LOAD_ADDRESS, 0),
            Err(NdsArm9ModuleParamsError::ModuleParamsNotFound)
        );
    }
}
