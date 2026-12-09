//! Leitor de NitroFS com acesso sob demanda.
//!
//! A implementação mantém somente as tabelas FAT/FNT e metadados de caminhos
//! em memória. O conteúdo de cada arquivo é lido do cartucho somente quando
//! solicitado, evitando carregar a ROM inteira na memória.

use std::collections::{BTreeMap, VecDeque};
use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;

use crate::{
    HeaderError, MAX_NDS_OVERLAY_TABLE_SIZE, NDS_HEADER_LENGTH, NDS_OVERLAY_ENTRY_SIZE,
    NdsArm9MemoryFootprint, NdsArm9MemoryFootprintError, NdsArm9ModuleParams,
    NdsArm9ModuleParamsError, NdsHeader, NdsOverlayPayload, NdsOverlayTable, NdsOverlayTableError,
    NintendoBlzError, OverlayProcessor, PlatinumSdkTsDtcMemoryBackingError,
    PlatinumSdkTsDtcMemoryLayout, PlatinumSdkTsDtcMemoryLayoutError, PlatinumSdkTsMainArenaLayout,
    PlatinumSdkTsMainMemoryBackingError, decompress_nintendo_blz,
};

const FAT_ENTRY_SIZE: usize = 8;
const DIRECTORY_ENTRY_SIZE: usize = 8;
const MAX_DIRECTORY_COUNT: usize = 0x1000;
const MAX_FNT_SIZE: u32 = 16 * 1024 * 1024;
const MAX_FAT_SIZE: u32 = 8 * 65_536;

/// Erros encontrados ao abrir ou consultar um sistema de arquivos NitroFS.
#[derive(Debug)]
pub enum NitroFsError {
    /// Falha de leitura ou posicionamento no arquivo do cartucho.
    Io(io::Error),
    /// O cabeçalho do cartucho não pôde ser validado.
    Header(HeaderError),
    /// Uma tabela de overlays não possui tamanho múltiplo de 32 ou excede o limite.
    InvalidOverlayTableSize {
        /// Processador dono da tabela.
        processor: OverlayProcessor,
        /// Tamanho declarado em bytes.
        size: u32,
    },
    /// Duas tabelas declaradas pelo cabeçalho ocupam a mesma região da ROM.
    OverlappingTables {
        /// Primeira tabela sobreposta.
        first: &'static str,
        /// Segunda tabela sobreposta.
        second: &'static str,
    },
    /// Um registro de overlay é inconsistente com a FAT ou com a RAM.
    OverlayTable(NdsOverlayTableError),
    /// O ID não existe na tabela de overlays selecionada.
    OverlayNotFound {
        /// Processador proprietário da tabela.
        processor: OverlayProcessor,
        /// ID solicitado.
        overlay_id: u32,
    },
    /// O tamanho requerido pelo registro de overlay excede a entrada FAT.
    OverlayStoredSizeExceedsFat {
        /// ID do overlay.
        overlay_id: u32,
        /// Tamanho que o contrato do overlay pede para ler.
        requested_size: u32,
        /// Tamanho real da entrada FAT.
        fat_size: u32,
    },
    /// O arquivo FAT do overlay excede o limite de bytes armazenados permitido.
    OverlayStoredPayloadTooLarge {
        /// ID do overlay.
        overlay_id: u32,
        /// Tamanho encontrado na FAT.
        stored_size: u32,
        /// Limite configurado pelo chamador.
        maximum: usize,
    },
    /// O payload não comprimido excede o limite de bytes expandidos permitido.
    OverlayOutputTooLarge {
        /// ID do overlay.
        overlay_id: u32,
        /// Tamanho do payload.
        output_size: usize,
        /// Limite configurado pelo chamador.
        maximum: usize,
    },
    /// A descompressão BLZ do payload falhou.
    OverlayBlz(NintendoBlzError),
    /// A imagem ARM9 excede o limite de segurança definido pelo chamador.
    Arm9ProgramTooLarge {
        /// Comprimento indicado pelo cabeçalho NDS.
        size: u32,
        /// Limite máximo permitido.
        maximum: usize,
    },
    /// A descompressão BLZ da imagem ARM9 falhou.
    Arm9Blz(NintendoBlzError),
    /// Os parâmetros de módulo ARM9 não puderam ser interpretados.
    Arm9ModuleParams(NdsArm9ModuleParamsError),
    /// O footprint da imagem ARM9 não pôde ser medido.
    Arm9MemoryFootprint(NdsArm9MemoryFootprintError),
    /// O layout DTCM Platinum não pôde ser reconstruído ou invade as stacks.
    Arm9DtcMemoryLayout(PlatinumSdkTsDtcMemoryLayoutError),
    /// O payload autoload DTCM não pôde ser materializado com segurança.
    Arm9DtcMemoryBacking(PlatinumSdkTsDtcMemoryBackingError),
    /// A imagem estática e as seções autoload Main RAM não puderam ser materializadas.
    Arm9MainMemoryBacking(PlatinumSdkTsMainMemoryBackingError),
    /// Uma tabela está fora dos limites da imagem.
    InvalidTableRange {
        /// Nome da tabela inválida.
        table: &'static str,
        /// Posição inicial no cartucho.
        offset: u32,
        /// Tamanho declarado da tabela.
        size: u32,
        /// Comprimento real do cartucho.
        image_size: u64,
    },
    /// O tamanho da tabela FAT não é múltiplo de oito bytes.
    InvalidFatSize(u32),
    /// A tabela FNT declarou uma quantidade inválida de diretórios.
    InvalidDirectoryCount(u16),
    /// A tabela de diretórios não cabe dentro do FNT.
    DirectoryTableTooLarge {
        /// Tamanho da tabela de diretórios em bytes.
        required: u32,
        /// Tamanho disponível do FNT.
        available: u32,
    },
    /// Um diretório aponta para uma subtabela fora da região de dados do FNT.
    InvalidSubtableOffset {
        /// Identificador do diretório.
        directory_id: u16,
        /// Offset inválido relativo ao início do FNT.
        offset: u32,
    },
    /// Uma entrada de nome é inválida ou contém caracteres separadores.
    InvalidName {
        /// Identificador do diretório em que o nome foi encontrado.
        directory_id: u16,
        /// Posição da entrada no FNT.
        offset: u32,
    },
    /// Um identificador de diretório não pertence à faixa reservada do FNT.
    InvalidDirectoryId(u16),
    /// O diretório filho não declara corretamente seu diretório pai.
    InvalidParentDirectory {
        /// Identificador do diretório filho.
        directory_id: u16,
        /// Identificador de pai gravado no FNT.
        parent_id: u16,
    },
    /// Uma entrada de diretório foi referenciada mais de uma vez.
    DuplicateDirectory(u16),
    /// Uma entrada de arquivo recebeu um ID já utilizado.
    DuplicateFileId(u16),
    /// Uma entrada de arquivo referencia um ID inexistente na FAT.
    FileIdOutOfRange {
        /// Identificador referenciado pelo FNT.
        file_id: u32,
        /// Quantidade de entradas FAT disponíveis.
        fat_entries: usize,
    },
    /// Um caminho aparece mais de uma vez no FNT.
    DuplicatePath(String),
    /// Uma subtabela de diretório terminou sem um marcador nulo.
    UnterminatedDirectoryTable(u16),
    /// Uma entrada FAT aponta para uma região inválida do cartucho.
    InvalidFatEntry {
        /// Identificador da entrada FAT.
        file_id: u32,
        /// Offset inicial da entrada.
        start: u32,
        /// Offset final da entrada.
        end: u32,
        /// Comprimento real da ROM.
        image_size: u64,
    },
    /// Uma leitura absoluta da imagem sai dos limites físicos do cartucho.
    InvalidImageReadRange {
        /// Offset absoluto solicitado na imagem NDS.
        offset: u32,
        /// Comprimento solicitado em bytes.
        length: usize,
        /// Comprimento real da imagem em bytes.
        image_size: u64,
    },
    /// Não foi possível reservar memória para o conteúdo solicitado.
    AllocationFailed(u32),
}

impl Display for NitroFsError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "erro de I/O do cartucho: {error}"),
            Self::Header(error) => write!(formatter, "cabeçalho NDS inválido: {error}"),
            Self::InvalidOverlayTableSize { processor, size } => write!(
                formatter,
                "tabela de overlays {processor} possui tamanho inválido: {size} bytes"
            ),
            Self::OverlappingTables { first, second } => {
                write!(formatter, "tabelas {first} e {second} se sobrepõem na ROM")
            }
            Self::OverlayTable(error) => write!(formatter, "tabela de overlays inválida: {error}"),
            Self::OverlayNotFound {
                processor,
                overlay_id,
            } => write!(
                formatter,
                "overlay {overlay_id} não encontrado na tabela {processor}"
            ),
            Self::OverlayStoredSizeExceedsFat {
                overlay_id,
                requested_size,
                fat_size,
            } => write!(
                formatter,
                "overlay {overlay_id} pede {requested_size} bytes, mas sua entrada FAT contém {fat_size}"
            ),
            Self::OverlayStoredPayloadTooLarge {
                overlay_id,
                stored_size,
                maximum,
            } => write!(
                formatter,
                "payload FAT do overlay {overlay_id} tem {stored_size} bytes; limite {maximum}"
            ),
            Self::OverlayOutputTooLarge {
                overlay_id,
                output_size,
                maximum,
            } => write!(
                formatter,
                "payload expandido do overlay {overlay_id} tem {output_size} bytes; limite {maximum}"
            ),
            Self::OverlayBlz(error) => write!(formatter, "BLZ do overlay inválido: {error}"),
            Self::Arm9ProgramTooLarge { size, maximum } => write!(
                formatter,
                "imagem ARM9 tem {size} bytes; limite para a medição é {maximum}"
            ),
            Self::Arm9Blz(error) => write!(formatter, "BLZ da imagem ARM9 inválido: {error}"),
            Self::Arm9ModuleParams(error) => {
                write!(formatter, "module params ARM9 inválidos: {error}")
            }
            Self::Arm9MemoryFootprint(error) => {
                write!(formatter, "footprint ARM9 inválido: {error}")
            }
            Self::Arm9DtcMemoryLayout(error) => {
                write!(formatter, "layout DTCM ARM9 Platinum inválido: {error}")
            }
            Self::Arm9DtcMemoryBacking(error) => {
                write!(formatter, "payload DTCM ARM9 Platinum inválido: {error}")
            }
            Self::Arm9MainMemoryBacking(error) => {
                write!(formatter, "imagem Main RAM ARM9 Platinum inválida: {error}")
            }
            Self::InvalidTableRange {
                table,
                offset,
                size,
                image_size,
            } => write!(
                formatter,
                "tabela {table} fora da ROM: offset {offset:#x}, tamanho {size:#x}, ROM {image_size:#x}"
            ),
            Self::InvalidFatSize(size) => {
                write!(formatter, "tamanho FAT inválido: {size} bytes")
            }
            Self::InvalidDirectoryCount(count) => {
                write!(formatter, "quantidade de diretórios FNT inválida: {count}")
            }
            Self::DirectoryTableTooLarge {
                required,
                available,
            } => write!(
                formatter,
                "tabela de diretórios precisa de {required} bytes, mas o FNT tem {available}"
            ),
            Self::InvalidSubtableOffset {
                directory_id,
                offset,
            } => write!(
                formatter,
                "diretório {directory_id:#06x} aponta para subtabela inválida em {offset:#x}"
            ),
            Self::InvalidName {
                directory_id,
                offset,
            } => write!(
                formatter,
                "nome inválido no diretório {directory_id:#06x}, offset {offset:#x}"
            ),
            Self::InvalidDirectoryId(id) => {
                write!(formatter, "ID de diretório inválido: {id:#06x}")
            }
            Self::InvalidParentDirectory {
                directory_id,
                parent_id,
            } => write!(
                formatter,
                "diretório {directory_id:#06x} declara pai inválido {parent_id:#06x}"
            ),
            Self::DuplicateDirectory(id) => {
                write!(
                    formatter,
                    "diretório referenciado mais de uma vez: {id:#06x}"
                )
            }
            Self::DuplicateFileId(id) => {
                write!(formatter, "ID de arquivo duplicado na FNT: {id}")
            }
            Self::FileIdOutOfRange {
                file_id,
                fat_entries,
            } => write!(
                formatter,
                "ID de arquivo {file_id} excede a FAT com {fat_entries} entradas"
            ),
            Self::DuplicatePath(path) => {
                write!(formatter, "caminho duplicado no FNT: {path}")
            }
            Self::UnterminatedDirectoryTable(id) => {
                write!(
                    formatter,
                    "subtabela do diretório {id:#06x} não foi terminada"
                )
            }
            Self::InvalidFatEntry {
                file_id,
                start,
                end,
                image_size,
            } => write!(
                formatter,
                "entrada FAT {file_id} inválida: [{start:#x}, {end:#x}) na ROM de {image_size:#x} bytes"
            ),
            Self::InvalidImageReadRange {
                offset,
                length,
                image_size,
            } => write!(
                formatter,
                "leitura absoluta fora da ROM: offset {offset:#x}, tamanho {length:#x}, ROM {image_size:#x} bytes"
            ),
            Self::AllocationFailed(size) => {
                write!(formatter, "não foi possível reservar {size} bytes")
            }
        }
    }
}

impl Error for NitroFsError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Header(error) => Some(error),
            Self::OverlayTable(error) => Some(error),
            Self::OverlayBlz(error) | Self::Arm9Blz(error) => Some(error),
            Self::Arm9ModuleParams(error) => Some(error),
            Self::Arm9MemoryFootprint(error) => Some(error),
            Self::Arm9DtcMemoryLayout(error) => Some(error),
            Self::Arm9DtcMemoryBacking(error) => Some(error),
            Self::Arm9MainMemoryBacking(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for NitroFsError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<HeaderError> for NitroFsError {
    fn from(error: HeaderError) -> Self {
        Self::Header(error)
    }
}

impl From<NdsOverlayTableError> for NitroFsError {
    fn from(error: NdsOverlayTableError) -> Self {
        Self::OverlayTable(error)
    }
}

impl From<NintendoBlzError> for NitroFsError {
    fn from(error: NintendoBlzError) -> Self {
        Self::OverlayBlz(error)
    }
}

/// Metadados de um arquivo nomeado no FNT do cartucho.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NitroFile {
    id: u16,
    path: String,
    offset: u32,
    size: u32,
}

impl NitroFile {
    /// Retorna o identificador numérico utilizado pela FAT.
    #[must_use]
    pub const fn id(&self) -> u16 {
        self.id
    }

    /// Retorna o caminho canônico, começando por /.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Retorna o offset absoluto do arquivo dentro da ROM.
    #[must_use]
    pub const fn offset(&self) -> u32 {
        self.offset
    }

    /// Retorna o tamanho do arquivo em bytes.
    #[must_use]
    pub const fn size(&self) -> u32 {
        self.size
    }
}

#[derive(Debug, Clone, Copy)]
struct FileExtent {
    start: u32,
    end: u32,
}

#[derive(Debug, Clone, Copy)]
struct DirectoryEntry {
    subtable_offset: u32,
    first_file_id: u16,
    parent_id: u16,
}

#[derive(Debug)]
struct PendingDirectory {
    index: usize,
    path: String,
    parent_index: Option<usize>,
}

struct ParsedFnt {
    files: Vec<NitroFile>,
    by_path: BTreeMap<String, usize>,
    by_id: Vec<Option<usize>>,
}

/// Sistema de arquivos NitroFS que lê conteúdo do cartucho sob demanda.
///
/// O tipo genérico permite usar File na aplicação e Cursor nos testes.
pub struct NitroFs<R> {
    reader: R,
    header: NdsHeader,
    image_size: u64,
    fat_entries: Vec<FileExtent>,
    arm9_overlays: NdsOverlayTable,
    arm7_overlays: NdsOverlayTable,
    files: Vec<NitroFile>,
    by_path: BTreeMap<String, usize>,
    by_id: Vec<Option<usize>>,
}

impl<R: Read + Seek> NitroFs<R> {
    /// Abre e valida as tabelas FAT/FNT sem carregar a imagem inteira em RAM.
    pub fn open(mut reader: R) -> Result<Self, NitroFsError> {
        let image_size = reader.seek(SeekFrom::End(0))?;
        if image_size < NDS_HEADER_LENGTH as u64 {
            return Err(HeaderError::TooShort {
                actual: usize::try_from(image_size).unwrap_or(usize::MAX),
                required: NDS_HEADER_LENGTH,
            }
            .into());
        }

        reader.seek(SeekFrom::Start(0))?;
        let mut header_bytes = [0_u8; NDS_HEADER_LENGTH];
        reader.read_exact(&mut header_bytes)?;
        let header = NdsHeader::parse(&header_bytes)?;
        header.validate_image_length(image_size)?;

        validate_table_range("FNT", header.fnt_offset(), header.fnt_size(), image_size)?;
        validate_table_range("FAT", header.fat_offset(), header.fat_size(), image_size)?;

        if header.fnt_size() > MAX_FNT_SIZE {
            return Err(NitroFsError::InvalidTableRange {
                table: "FNT (limite de segurança)",
                offset: header.fnt_offset(),
                size: header.fnt_size(),
                image_size,
            });
        }
        if header.fat_size() > MAX_FAT_SIZE || header.fat_size() % FAT_ENTRY_SIZE as u32 != 0 {
            return Err(NitroFsError::InvalidFatSize(header.fat_size()));
        }

        let fnt_range = u64::from(header.fnt_offset())
            ..u64::from(header.fnt_offset()) + u64::from(header.fnt_size());
        let fat_range = u64::from(header.fat_offset())
            ..u64::from(header.fat_offset()) + u64::from(header.fat_size());
        let arm9_overlay_range = optional_overlay_table_range(
            OverlayProcessor::Arm9,
            header.arm9_overlay_offset(),
            header.arm9_overlay_size(),
            image_size,
        )?;
        let arm7_overlay_range = optional_overlay_table_range(
            OverlayProcessor::Arm7,
            header.arm7_overlay_offset(),
            header.arm7_overlay_size(),
            image_size,
        )?;

        let mut table_ranges = vec![("FNT", fnt_range), ("FAT", fat_range)];
        if let Some(range) = arm9_overlay_range {
            table_ranges.push(("ARM9 overlays", range));
        }
        if let Some(range) = arm7_overlay_range {
            table_ranges.push(("ARM7 overlays", range));
        }
        for first in 0..table_ranges.len() {
            for second in (first + 1)..table_ranges.len() {
                if ranges_overlap(&table_ranges[first].1, &table_ranges[second].1) {
                    return Err(NitroFsError::OverlappingTables {
                        first: table_ranges[first].0,
                        second: table_ranges[second].0,
                    });
                }
            }
        }

        let fnt = read_region(&mut reader, header.fnt_offset(), header.fnt_size())?;
        let fat = read_region(&mut reader, header.fat_offset(), header.fat_size())?;
        let fat_entries = parse_fat(&fat, image_size)?;
        let arm9_overlays = read_overlay_table(
            &mut reader,
            OverlayProcessor::Arm9,
            header.arm9_overlay_offset(),
            header.arm9_overlay_size(),
            fat_entries.len(),
        )?;
        let arm7_overlays = read_overlay_table(
            &mut reader,
            OverlayProcessor::Arm7,
            header.arm7_overlay_offset(),
            header.arm7_overlay_size(),
            fat_entries.len(),
        )?;
        let parsed_fnt = parse_fnt(&fnt, &fat_entries)?;

        Ok(Self {
            reader,
            header,
            image_size,
            fat_entries,
            arm9_overlays,
            arm7_overlays,
            files: parsed_fnt.files,
            by_path: parsed_fnt.by_path,
            by_id: parsed_fnt.by_id,
        })
    }

    /// Retorna o cabeçalho validado do cartucho.
    #[must_use]
    pub const fn header(&self) -> &NdsHeader {
        &self.header
    }

    fn read_expanded_arm9_image(
        &mut self,
        maximum_arm9_size: usize,
    ) -> Result<Vec<u8>, NitroFsError> {
        let arm9 = self.header.arm9_program();
        let arm9_size =
            usize::try_from(arm9.size()).map_err(|_| NitroFsError::Arm9ProgramTooLarge {
                size: arm9.size(),
                maximum: maximum_arm9_size,
            })?;
        if arm9_size > maximum_arm9_size {
            return Err(NitroFsError::Arm9ProgramTooLarge {
                size: arm9.size(),
                maximum: maximum_arm9_size,
            });
        }

        let mut stored_arm9 = Vec::new();
        stored_arm9
            .try_reserve_exact(arm9_size)
            .map_err(|_| NitroFsError::AllocationFailed(arm9.size()))?;
        stored_arm9.resize(arm9_size, 0);
        self.read_image_range(arm9.rom_offset(), &mut stored_arm9)?;

        match decompress_nintendo_blz(&stored_arm9, maximum_arm9_size) {
            Ok(output) => Ok(output.into_bytes()),
            Err(NintendoBlzError::FooterNotFound) => Ok(stored_arm9),
            Err(error) => Err(NitroFsError::Arm9Blz(error)),
        }
    }

    fn read_arm9_module_params(
        &mut self,
        maximum_arm9_size: usize,
    ) -> Result<(Vec<u8>, NdsArm9ModuleParams), NitroFsError> {
        let expanded_arm9 = self.read_expanded_arm9_image(maximum_arm9_size)?;
        let params = self
            .header
            .parse_arm9_module_params(&expanded_arm9)
            .map_err(NitroFsError::Arm9ModuleParams)?;
        Ok((expanded_arm9, params))
    }

    /// Mede as regiões residentes ARM9 usando a imagem e a tabela de overlays do cartucho.
    ///
    /// O método lê somente a região ARM9 inicial e as tabelas já validadas do
    /// NitroFS. Se a imagem tiver um trailer BLZ válido, expande o conteúdo antes
    /// de interpretar os module params; sem trailer BLZ, usa a imagem sem expansão.
    /// O limite explícito evita alocar uma imagem ARM9 maior do que a política do
    /// chamador permite.
    pub fn measure_arm9_memory_footprint(
        &mut self,
        memory_window: Range<u32>,
        maximum_arm9_size: usize,
    ) -> Result<NdsArm9MemoryFootprint, NitroFsError> {
        let (_expanded_arm9, module_params) = self.read_arm9_module_params(maximum_arm9_size)?;
        NdsArm9MemoryFootprint::measure(&module_params, &self.arm9_overlays, memory_window)
            .map_err(NitroFsError::Arm9MemoryFootprint)
    }

    /// Reconstructs Platinum's SDK_4M/SDK_TS Main Arena from the selected image.
    ///
    /// This reads and expands the ARM9 program only as needed, uses the parsed
    /// ARM9 module parameters and the validated ARM9 overlay table, and applies
    /// the exact Main RAM window selected by the pinned Platinum NitroSDK build.
    /// The returned DS addresses must never be used as host pointers.
    pub fn measure_platinum_main_arena(
        &mut self,
        maximum_arm9_size: usize,
    ) -> Result<PlatinumSdkTsMainArenaLayout, NitroFsError> {
        let (_expanded_arm9, module_params) = self.read_arm9_module_params(maximum_arm9_size)?;
        PlatinumSdkTsMainArenaLayout::measure(&module_params, &self.arm9_overlays)
            .map_err(NitroFsError::Arm9MemoryFootprint)
    }

    /// Prepara Main Arena e DTCM de Platinum lendo/expandindo a imagem ARM9 uma única vez.
    ///
    /// A Main RAM recebe a seção estática inicial até `auto_load_start` e as
    /// seções copy/autoload cujo destino pertence à arena Main. BSS e a faixa
    /// reservada acima de `0x023E0000` permanecem zerados. Overlays não são
    /// copiados aqui; continuam a ser carregados sob demanda.
    ///
    /// O DTCM é filtrado separadamente pelas seções copy/autoload da imagem.
    /// Ambos os backings são materializados a partir da mesma imagem ARM9 expandida.
    pub fn prepare_platinum_bootstrap_memory(
        &mut self,
        maximum_arm9_size: usize,
    ) -> Result<
        (
            PlatinumSdkTsMainArenaLayout,
            PlatinumSdkTsDtcMemoryLayout,
            Vec<u8>,
            Vec<u8>,
        ),
        NitroFsError,
    > {
        let (expanded_arm9, module_params) = self.read_arm9_module_params(maximum_arm9_size)?;
        let main = PlatinumSdkTsMainArenaLayout::measure(&module_params, &self.arm9_overlays)
            .map_err(NitroFsError::Arm9MemoryFootprint)?;
        let dtcm = PlatinumSdkTsDtcMemoryLayout::measure(&module_params, &self.arm9_overlays)
            .map_err(NitroFsError::Arm9DtcMemoryLayout)?;
        let main_backing = main
            .materialize_backing(&module_params, &expanded_arm9)
            .map_err(NitroFsError::Arm9MainMemoryBacking)?;
        let dtcm_backing = dtcm
            .materialize_backing(&module_params, &expanded_arm9)
            .map_err(NitroFsError::Arm9DtcMemoryBacking)?;
        Ok((main, dtcm, main_backing, dtcm_backing))
    }

    /// Retorna a tabela ARM9 validada sem carregar os payloads dos overlays.
    #[must_use]
    pub const fn arm9_overlays(&self) -> &NdsOverlayTable {
        &self.arm9_overlays
    }

    /// Retorna a tabela ARM7 validada sem carregar os payloads dos overlays.
    #[must_use]
    pub const fn arm7_overlays(&self) -> &NdsOverlayTable {
        &self.arm7_overlays
    }

    /// Seleciona a tabela de overlays pelo processador.
    #[must_use]
    pub const fn overlays(&self, processor: OverlayProcessor) -> &NdsOverlayTable {
        match processor {
            OverlayProcessor::Arm9 => &self.arm9_overlays,
            OverlayProcessor::Arm7 => &self.arm7_overlays,
        }
    }

    /// Lê o payload FAT de um overlay e expande BLZ quando a flag estiver ativa.
    ///
    /// A leitura tem limites separados para bytes armazenados e expandidos. O
    /// resultado preserva os metadados, informa se o tamanho expandido coincide
    /// com ram_size e expõe a flag de hash; não verifica hash, limpa BSS, aplica
    /// inicializadores estáticos, mapeia memória nem inicia o código do overlay.
    pub fn read_overlay_payload(
        &mut self,
        processor: OverlayProcessor,
        overlay_id: u32,
        maximum_stored_size: usize,
        maximum_output_size: usize,
    ) -> Result<NdsOverlayPayload, NitroFsError> {
        let entry = self.overlays(processor).by_id(overlay_id).copied().ok_or(
            NitroFsError::OverlayNotFound {
                processor,
                overlay_id,
            },
        )?;

        let file_id = u16::try_from(entry.file_id).map_err(|_| NitroFsError::FileIdOutOfRange {
            file_id: entry.file_id,
            fat_entries: self.fat_entries.len(),
        })?;
        let fat_size = self.file_size_by_id(file_id)?;
        let stored_size = if entry.is_compressed() {
            entry.compressed_size
        } else {
            entry.ram_size
        };
        if stored_size > fat_size {
            return Err(NitroFsError::OverlayStoredSizeExceedsFat {
                overlay_id,
                requested_size: stored_size,
                fat_size,
            });
        }
        if usize::try_from(stored_size).is_ok_and(|size| size > maximum_stored_size) {
            return Err(NitroFsError::OverlayStoredPayloadTooLarge {
                overlay_id,
                stored_size,
                maximum: maximum_stored_size,
            });
        }

        let stored_capacity = usize::try_from(stored_size)
            .map_err(|_| NitroFsError::AllocationFailed(stored_size))?;
        let mut stored_bytes = Vec::new();
        stored_bytes
            .try_reserve_exact(stored_capacity)
            .map_err(|_| NitroFsError::AllocationFailed(stored_size))?;
        stored_bytes.resize(stored_capacity, 0);
        self.read_file_range_by_id(file_id, 0, &mut stored_bytes)?;

        let (bytes, was_decompressed) = if entry.is_compressed() {
            let decompressed = decompress_nintendo_blz(&stored_bytes, maximum_output_size)?;
            let was_decompressed = decompressed.was_compressed();
            (decompressed.into_bytes(), was_decompressed)
        } else {
            if stored_bytes.len() > maximum_output_size {
                return Err(NitroFsError::OverlayOutputTooLarge {
                    overlay_id,
                    output_size: stored_bytes.len(),
                    maximum: maximum_output_size,
                });
            }
            (stored_bytes, false)
        };

        Ok(NdsOverlayPayload::new(
            processor,
            entry,
            stored_size,
            bytes,
            was_decompressed,
        ))
    }

    /// Retorna o tamanho real da imagem do cartucho.
    #[must_use]
    pub const fn image_size(&self) -> u64 {
        self.image_size
    }

    /// Lê um intervalo absoluto e integralmente contido na imagem do cartucho.
    ///
    /// Diferentemente de `read_file_range_by_id`, este acesso não aplica
    /// limites FAT: ele atende ao backend de leitura do FSArchive ROM, cujos
    /// callbacks recebem offsets no espaço bruto da imagem. O intervalo inteiro
    /// é validado antes de mover o cursor ou escrever no destino.
    pub fn read_image_range(
        &mut self,
        offset: u32,
        destination: &mut [u8],
    ) -> Result<(), NitroFsError> {
        let length =
            u64::try_from(destination.len()).map_err(|_| NitroFsError::InvalidImageReadRange {
                offset,
                length: destination.len(),
                image_size: self.image_size,
            })?;
        let end = u64::from(offset)
            .checked_add(length)
            .filter(|end| *end <= self.image_size)
            .ok_or(NitroFsError::InvalidImageReadRange {
                offset,
                length: destination.len(),
                image_size: self.image_size,
            })?;

        if destination.is_empty() {
            return Ok(());
        }

        self.reader.seek(SeekFrom::Start(u64::from(offset)))?;
        self.reader.read_exact(destination)?;
        debug_assert_eq!(end, u64::from(offset) + length);
        Ok(())
    }

    /// Retorna a quantidade total de entradas na FAT, incluindo arquivos sem nome.
    #[must_use]
    pub fn file_count(&self) -> usize {
        self.fat_entries.len()
    }

    /// Retorna a quantidade de arquivos que possuem caminho no FNT.
    #[must_use]
    pub fn named_file_count(&self) -> usize {
        self.files.len()
    }

    /// Retorna os metadados dos arquivos nomeados.
    #[must_use]
    pub fn files(&self) -> &[NitroFile] {
        &self.files
    }

    /// Retorna o caminho de um ID, quando ele está nomeado no FNT.
    #[must_use]
    pub fn file_path_by_id(&self, file_id: u16) -> Option<&str> {
        let index = self.by_id.get(usize::from(file_id))?.as_ref()?;
        Some(self.files[*index].path())
    }

    /// Resolve um caminho NitroFS para seu ID FAT.
    ///
    /// Aceita prefixo opcional `rom:`, barra inicial, segmentos `.` e `..`
    /// sem permitir escapar da raiz, separadores repetidos e diferenças ASCII
    /// entre maiúsculas/minúsculas. Diretórios não são retornados como arquivos.
    #[must_use]
    pub fn file_id_by_path(&self, path: &str) -> Option<u16> {
        let key = normalize_nitrofs_path(path)?;
        let index = self.by_path.get(&key).copied()?;
        Some(self.files[index].id())
    }

    /// Retorna a região FAT absoluta de um ID, mesmo quando ele não tem nome FNT.
    #[must_use]
    pub fn file_extent_by_id(&self, file_id: u16) -> Option<Range<u32>> {
        let extent = self.fat_entries.get(usize::from(file_id))?;
        Some(extent.start..extent.end)
    }

    /// Retorna o tamanho de uma entrada FAT pelo ID.
    pub fn file_size_by_id(&self, file_id: u16) -> Result<u32, NitroFsError> {
        let Some(extent) = self.fat_entries.get(usize::from(file_id)) else {
            return Err(NitroFsError::FileIdOutOfRange {
                file_id: u32::from(file_id),
                fat_entries: self.fat_entries.len(),
            });
        };
        Ok(extent.end - extent.start)
    }

    /// Lê parte de uma entrada FAT sem alocar um buffer para o arquivo inteiro.
    ///
    /// A leitura termina no fim do arquivo quando o destino é maior do que os
    /// bytes restantes. Um offset igual ou posterior ao fim retorna zero.
    pub fn read_file_range_by_id(
        &mut self,
        file_id: u16,
        offset: u32,
        destination: &mut [u8],
    ) -> Result<usize, NitroFsError> {
        let Some(extent) = self.fat_entries.get(usize::from(file_id)).copied() else {
            return Err(NitroFsError::FileIdOutOfRange {
                file_id: u32::from(file_id),
                fat_entries: self.fat_entries.len(),
            });
        };

        let file_size = extent.end - extent.start;
        if offset >= file_size || destination.is_empty() {
            return Ok(0);
        }

        let available = usize::try_from(file_size - offset)
            .expect("a diferença entre offsets u32 cabe em usize");
        let bytes_to_read = destination.len().min(available);
        let absolute_offset = extent
            .start
            .checked_add(offset)
            .expect("o offset permanece dentro da extensão FAT validada");

        self.reader
            .seek(SeekFrom::Start(u64::from(absolute_offset)))?;
        self.reader.read_exact(&mut destination[..bytes_to_read])?;
        Ok(bytes_to_read)
    }

    /// Lê um arquivo nomeado. Retorna None quando o caminho não existe.
    pub fn read_file(&mut self, path: &str) -> Result<Option<Vec<u8>>, NitroFsError> {
        let Some(file_id) = self.file_id_by_path(path) else {
            return Ok(None);
        };
        self.read_file_by_id(file_id).map(Some)
    }

    /// Lê uma entrada FAT pelo ID, mesmo quando não existe nome no FNT.
    pub fn read_file_by_id(&mut self, file_id: u16) -> Result<Vec<u8>, NitroFsError> {
        let size = self.file_size_by_id(file_id)?;
        let capacity = usize::try_from(size).map_err(|_| NitroFsError::AllocationFailed(size))?;
        let mut contents = Vec::new();
        contents
            .try_reserve_exact(capacity)
            .map_err(|_| NitroFsError::AllocationFailed(size))?;
        contents.resize(capacity, 0);

        self.read_file_range_by_id(file_id, 0, &mut contents)?;
        Ok(contents)
    }
}

fn optional_overlay_table_range(
    processor: OverlayProcessor,
    offset: u32,
    size: u32,
    image_size: u64,
) -> Result<Option<std::ops::Range<u64>>, NitroFsError> {
    if size == 0 {
        return Ok(None);
    }
    if size > MAX_NDS_OVERLAY_TABLE_SIZE
        || !usize::try_from(size)
            .is_ok_and(|table_size| table_size.is_multiple_of(NDS_OVERLAY_ENTRY_SIZE))
    {
        return Err(NitroFsError::InvalidOverlayTableSize { processor, size });
    }

    let table_name = match processor {
        OverlayProcessor::Arm9 => "ARM9 overlays",
        OverlayProcessor::Arm7 => "ARM7 overlays",
    };
    validate_table_range(table_name, offset, size, image_size)?;

    let start = u64::from(offset);
    let end = start
        .checked_add(u64::from(size))
        .expect("validate_table_range já confirmou a soma");
    Ok(Some(start..end))
}

fn read_overlay_table<R: Read + Seek>(
    reader: &mut R,
    processor: OverlayProcessor,
    offset: u32,
    size: u32,
    fat_entry_count: usize,
) -> Result<NdsOverlayTable, NitroFsError> {
    if size == 0 {
        return Ok(NdsOverlayTable::empty(processor));
    }

    let bytes = read_region(reader, offset, size)?;
    NdsOverlayTable::parse(processor, &bytes, fat_entry_count).map_err(NitroFsError::from)
}

fn validate_table_range(
    table: &'static str,
    offset: u32,
    size: u32,
    image_size: u64,
) -> Result<(), NitroFsError> {
    let start = u64::from(offset);
    let end = start.checked_add(u64::from(size));
    if size == 0 || start < NDS_HEADER_LENGTH as u64 || end.is_none_or(|value| value > image_size) {
        return Err(NitroFsError::InvalidTableRange {
            table,
            offset,
            size,
            image_size,
        });
    }
    Ok(())
}

fn ranges_overlap(first: &std::ops::Range<u64>, second: &std::ops::Range<u64>) -> bool {
    first.start < second.end && second.start < first.end
}

fn read_region<R: Read + Seek>(
    reader: &mut R,
    offset: u32,
    size: u32,
) -> Result<Vec<u8>, NitroFsError> {
    let capacity = usize::try_from(size).map_err(|_| NitroFsError::AllocationFailed(size))?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(capacity)
        .map_err(|_| NitroFsError::AllocationFailed(size))?;
    bytes.resize(capacity, 0);
    reader.seek(SeekFrom::Start(u64::from(offset)))?;
    reader.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn parse_fat(bytes: &[u8], image_size: u64) -> Result<Vec<FileExtent>, NitroFsError> {
    if bytes.is_empty() || !bytes.len().is_multiple_of(FAT_ENTRY_SIZE) {
        return Err(NitroFsError::InvalidFatSize(
            u32::try_from(bytes.len()).unwrap_or(u32::MAX),
        ));
    }

    let mut entries = Vec::with_capacity(bytes.len() / FAT_ENTRY_SIZE);
    for (index, entry) in bytes.as_chunks::<FAT_ENTRY_SIZE>().0.iter().enumerate() {
        let start = read_u32_le(entry, 0);
        let end = read_u32_le(entry, 4);
        if start > end || u64::from(end) > image_size {
            return Err(NitroFsError::InvalidFatEntry {
                file_id: index as u32,
                start,
                end,
                image_size,
            });
        }
        entries.push(FileExtent { start, end });
    }
    Ok(entries)
}

fn parse_fnt(bytes: &[u8], fat_entries: &[FileExtent]) -> Result<ParsedFnt, NitroFsError> {
    if bytes.len() < DIRECTORY_ENTRY_SIZE {
        return Err(NitroFsError::DirectoryTableTooLarge {
            required: DIRECTORY_ENTRY_SIZE as u32,
            available: u32::try_from(bytes.len()).unwrap_or(u32::MAX),
        });
    }

    // No FNT, o campo parent_id da entrada raiz guarda a quantidade de diretórios.
    let directory_count = usize::from(read_u16_le(bytes, 6));
    if directory_count == 0 || directory_count > MAX_DIRECTORY_COUNT {
        return Err(NitroFsError::InvalidDirectoryCount(
            u16::try_from(directory_count).unwrap_or(u16::MAX),
        ));
    }

    let table_size = directory_count.checked_mul(DIRECTORY_ENTRY_SIZE).ok_or(
        NitroFsError::InvalidDirectoryCount(u16::try_from(directory_count).unwrap_or(u16::MAX)),
    )?;
    if table_size > bytes.len() {
        return Err(NitroFsError::DirectoryTableTooLarge {
            required: u32::try_from(table_size).unwrap_or(u32::MAX),
            available: u32::try_from(bytes.len()).unwrap_or(u32::MAX),
        });
    }

    let mut directories = Vec::with_capacity(directory_count);
    for index in 0..directory_count {
        let offset = index * DIRECTORY_ENTRY_SIZE;
        let entry = DirectoryEntry {
            subtable_offset: read_u32_le(bytes, offset),
            first_file_id: read_u16_le(bytes, offset + 4),
            parent_id: read_u16_le(bytes, offset + 6),
        };
        let directory_id = 0xF000_u16 + index as u16;

        if index == 0 {
            if usize::from(entry.parent_id) != directory_count {
                return Err(NitroFsError::InvalidParentDirectory {
                    directory_id,
                    parent_id: entry.parent_id,
                });
            }
        } else if entry.parent_id < 0xF000
            || usize::from(entry.parent_id - 0xF000) >= directory_count
        {
            return Err(NitroFsError::InvalidParentDirectory {
                directory_id,
                parent_id: entry.parent_id,
            });
        }

        if entry.subtable_offset < table_size as u32 || entry.subtable_offset >= bytes.len() as u32
        {
            return Err(NitroFsError::InvalidSubtableOffset {
                directory_id,
                offset: entry.subtable_offset,
            });
        }
        directories.push(entry);
    }

    let mut files = Vec::new();
    let mut by_path = BTreeMap::new();
    let mut by_id = vec![None; fat_entries.len()];
    let mut visited = vec![false; directory_count];
    let mut pending = VecDeque::new();
    pending.push_back(PendingDirectory {
        index: 0,
        path: String::new(),
        parent_index: None,
    });

    while let Some(directory) = pending.pop_front() {
        if directory.index >= directory_count {
            return Err(NitroFsError::InvalidDirectoryId(
                0xF000_u16 + directory.index as u16,
            ));
        }
        if visited[directory.index] {
            return Err(NitroFsError::DuplicateDirectory(
                0xF000_u16 + directory.index as u16,
            ));
        }
        visited[directory.index] = true;

        let directory_id = 0xF000_u16 + directory.index as u16;
        let metadata = directories[directory.index];
        if let Some(parent_index) = directory.parent_index {
            let expected_parent = 0xF000_u16 + parent_index as u16;
            if metadata.parent_id != expected_parent {
                return Err(NitroFsError::InvalidParentDirectory {
                    directory_id,
                    parent_id: metadata.parent_id,
                });
            }
        }

        let mut cursor = metadata.subtable_offset as usize;
        let mut next_file_id = u32::from(metadata.first_file_id);
        let mut terminated = false;

        loop {
            if cursor >= bytes.len() {
                break;
            }
            let entry_offset = cursor;
            let marker = bytes[cursor];
            cursor += 1;
            if marker == 0 {
                terminated = true;
                break;
            }

            let is_directory = marker & 0x80 != 0;
            let name_length = usize::from(marker & 0x7F);
            if name_length == 0
                || cursor
                    .checked_add(name_length)
                    .is_none_or(|end| end > bytes.len())
            {
                return Err(NitroFsError::InvalidName {
                    directory_id,
                    offset: entry_offset as u32,
                });
            }

            let name_bytes = &bytes[cursor..cursor + name_length];
            if name_bytes
                .iter()
                .any(|byte| matches!(*byte, 0 | b'/' | b'\\'))
                || name_bytes == b"."
                || name_bytes == b".."
            {
                return Err(NitroFsError::InvalidName {
                    directory_id,
                    offset: entry_offset as u32,
                });
            }
            // O FNT usa nomes de um byte; Latin-1 preserva todos os valores
            // sem reinterpretar sequências UTF-8 inválidas.
            let name: String = name_bytes.iter().map(|byte| char::from(*byte)).collect();
            cursor += name_length;

            if is_directory {
                if cursor.checked_add(2).is_none_or(|end| end > bytes.len()) {
                    return Err(NitroFsError::InvalidName {
                        directory_id,
                        offset: entry_offset as u32,
                    });
                }
                let child_id = read_u16_le(bytes, cursor);
                cursor += 2;
                if child_id < 0xF000 || usize::from(child_id - 0xF000) >= directory_count {
                    return Err(NitroFsError::InvalidDirectoryId(child_id));
                }
                let child_index = usize::from(child_id - 0xF000);
                let child_path = if directory.path.is_empty() {
                    format!("/{name}")
                } else {
                    format!("{}/{name}", directory.path)
                };
                pending.push_back(PendingDirectory {
                    index: child_index,
                    path: child_path,
                    parent_index: Some(directory.index),
                });
            } else {
                if next_file_id > u32::from(u16::MAX) {
                    return Err(NitroFsError::FileIdOutOfRange {
                        file_id: next_file_id,
                        fat_entries: fat_entries.len(),
                    });
                }
                let file_id = next_file_id as u16;
                next_file_id += 1;
                let id_index = usize::from(file_id);
                if id_index >= fat_entries.len() {
                    return Err(NitroFsError::FileIdOutOfRange {
                        file_id: u32::from(file_id),
                        fat_entries: fat_entries.len(),
                    });
                }
                if by_id[id_index].is_some() {
                    return Err(NitroFsError::DuplicateFileId(file_id));
                }

                let path = if directory.path.is_empty() {
                    format!("/{name}")
                } else {
                    format!("{}/{name}", directory.path)
                };
                let path_key = path.trim_start_matches('/').to_ascii_lowercase();
                if by_path.contains_key(&path_key) {
                    return Err(NitroFsError::DuplicatePath(path));
                }

                let extent = fat_entries[id_index];
                let file = NitroFile {
                    id: file_id,
                    path,
                    offset: extent.start,
                    size: extent.end - extent.start,
                };
                let file_index = files.len();
                files.push(file);
                by_path.insert(path_key, file_index);
                by_id[id_index] = Some(file_index);
            }
        }

        if !terminated {
            return Err(NitroFsError::UnterminatedDirectoryTable(directory_id));
        }
    }

    Ok(ParsedFnt {
        files,
        by_path,
        by_id,
    })
}

/// Normaliza um caminho para comparação com o FNT e com as raízes do VFS.
///
/// Aceita prefixo opcional `rom:`, barra inicial, separadores repetidos e
/// segmentos `.`/`..` sem permitir escapar da raiz. Retorna segmentos em
/// minúsculas ASCII, sem barra inicial ou final.
pub fn normalize_nitrofs_path(path: &str) -> Option<String> {
    let path = path.trim();
    let path = if path
        .get(..4)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("rom:"))
    {
        &path[4..]
    } else {
        path
    };

    if path.is_empty() || path.ends_with('/') || path.contains('\\') {
        return None;
    }

    let mut segments: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop()?;
            }
            value if value.chars().any(char::is_control) => return None,
            value => segments.push(value),
        }
    }

    if segments.is_empty() {
        return None;
    }

    Some(
        segments
            .into_iter()
            .map(str::to_ascii_lowercase)
            .collect::<Vec<_>>()
            .join("/"),
    )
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
    use std::io::Cursor;

    use crate::{
        NDS_HEADER_LENGTH, NdsOverlayTableError, NintendoBlzError, OverlayProcessor,
        crc16_nintendo_ds,
    };

    use super::{NitroFs, NitroFsError};

    fn write_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn synthetic_rom() -> Vec<u8> {
        const FNT_OFFSET: usize = 0x180;
        const FAT_OFFSET: usize = 0x194;
        const FILE_OFFSET: usize = 0x200;
        const FILE_END: usize = 0x204;

        let mut image = vec![0_u8; FILE_END];
        image[..10].copy_from_slice(b"POKEMON PL");
        image[0x0C..0x10].copy_from_slice(b"CPUE");
        image[0x10..0x12].copy_from_slice(b"01");
        write_u32(&mut image, 0x40, FNT_OFFSET as u32);
        write_u32(&mut image, 0x44, 13);
        write_u32(&mut image, 0x48, FAT_OFFSET as u32);
        write_u32(&mut image, 0x4C, 8);
        write_u32(&mut image, 0x80, FILE_END as u32);

        // Um diretório raiz, contendo o arquivo a.b.
        write_u32(&mut image, FNT_OFFSET, 8);
        write_u16(&mut image, FNT_OFFSET + 4, 0);
        write_u16(&mut image, FNT_OFFSET + 6, 1);
        image[FNT_OFFSET + 8..FNT_OFFSET + 13].copy_from_slice(&[3, b'a', b'.', b'b', 0]);

        write_u32(&mut image, FAT_OFFSET, FILE_OFFSET as u32);
        write_u32(&mut image, FAT_OFFSET + 4, FILE_END as u32);
        image[FILE_OFFSET..FILE_END].copy_from_slice(b"DATA");

        let crc = crc16_nintendo_ds(&image[..0x15E]);
        write_u16(&mut image, 0x15E, crc);
        image
    }

    fn synthetic_overlay_rom(file_id: u32, overlay_offset: u32, overlay_size: u32) -> Vec<u8> {
        const OVERLAY_OFFSET: usize = 0x210;
        const OVERLAY_SIZE: usize = 32;
        const FILE_END: usize = OVERLAY_OFFSET + OVERLAY_SIZE;

        let mut image = synthetic_rom();
        image.resize(FILE_END, 0);
        write_u32(&mut image, 0x50, overlay_offset);
        write_u32(&mut image, 0x54, overlay_size);
        write_u32(&mut image, 0x58, 0);
        write_u32(&mut image, 0x5C, 0);
        write_u32(&mut image, 0x80, FILE_END as u32);

        if overlay_offset == OVERLAY_OFFSET as u32 && overlay_size == OVERLAY_SIZE as u32 {
            write_u32(&mut image, OVERLAY_OFFSET, 5);
            write_u32(&mut image, OVERLAY_OFFSET + 4, 0x0200_0000);
            write_u32(&mut image, OVERLAY_OFFSET + 8, 0x100);
            write_u32(&mut image, OVERLAY_OFFSET + 12, 0x20);
            write_u32(&mut image, OVERLAY_OFFSET + 16, 0);
            write_u32(&mut image, OVERLAY_OFFSET + 20, 0);
            write_u32(&mut image, OVERLAY_OFFSET + 24, file_id);
            write_u32(&mut image, OVERLAY_OFFSET + 28, 0x0300_0100);
        }

        let crc = crc16_nintendo_ds(&image[..0x15E]);
        write_u16(&mut image, 0x15E, crc);
        image
    }

    #[test]
    fn reads_an_absolute_cartridge_image_range_for_archive_callbacks() {
        let mut fs = NitroFs::open(Cursor::new(synthetic_rom())).expect("NitroFS sintético válido");
        let mut bytes = [0_u8; 4];

        fs.read_image_range(0x200, &mut bytes)
            .expect("ler faixa absoluta da imagem");

        assert_eq!(&bytes, b"DATA");
    }

    #[test]
    fn rejects_absolute_image_reads_outside_the_cart_and_preserves_destination() {
        let mut fs = NitroFs::open(Cursor::new(synthetic_rom())).expect("NitroFS sintético válido");
        let mut bytes = [0xA5_u8; 4];

        assert!(matches!(
            fs.read_image_range(0x202, &mut bytes),
            Err(NitroFsError::InvalidImageReadRange {
                offset: 0x202,
                length: 4,
                image_size: 0x204,
            })
        ));
        assert_eq!(bytes, [0xA5; 4]);

        assert!(matches!(
            fs.read_image_range(0x205, &mut []),
            Err(NitroFsError::InvalidImageReadRange {
                offset: 0x205,
                length: 0,
                image_size: 0x204,
            })
        ));
    }

    #[test]
    fn accepts_an_empty_image_read_at_the_exclusive_end() {
        let mut fs = NitroFs::open(Cursor::new(synthetic_rom())).expect("NitroFS sintético válido");

        fs.read_image_range(0x204, &mut [])
            .expect("leitura vazia no limite exclusivo");
    }

    #[test]
    fn measures_arm9_footprint_from_cartridge_program_and_overlay_table() {
        let mut fs = NitroFs::open(Cursor::new(synthetic_arm9_footprint_rom()))
            .expect("cartucho com módulo ARM9 sintético válido");
        let footprint = fs
            .measure_arm9_memory_footprint(0x0200_0000..0x023E_0000, 0x1000)
            .expect("medir footprint ARM9");

        assert_eq!(footprint.highest_occupied_address(), Some(0x0200_20A0));
        assert_eq!(footprint.candidate_arena_low(), Some(0x0200_20A0));
        footprint
            .validate_linker_arena_low(0x0200_20A0)
            .expect("low acima do footprint medido");
    }

    #[test]
    fn reconstructs_platinum_sdk_ts_main_arena_from_cartridge_metadata() {
        let mut fs = NitroFs::open(Cursor::new(synthetic_arm9_footprint_rom()))
            .expect("cartucho com módulo ARM9 sintético válido");
        let layout = fs
            .measure_platinum_main_arena(0x1000)
            .expect("layout Platinum SDK_TS");

        assert_eq!(layout.linker_low(), 0x0200_20A0);
        assert_eq!(layout.arena_high(), 0x023E_0000);
        assert_eq!(layout.capacity(), 0x023E_0000 - 0x0200_20A0);
        assert_eq!(
            layout.footprint().highest_occupied_address(),
            Some(0x0200_20A0)
        );
    }

    #[test]
    fn enforces_arm9_image_size_limit_before_allocating_program_bytes() {
        let mut fs = NitroFs::open(Cursor::new(synthetic_arm9_footprint_rom()))
            .expect("cartucho com módulo ARM9 sintético válido");

        assert!(matches!(
            fs.measure_arm9_memory_footprint(0x0200_0000..0x023E_0000, 0x3FF),
            Err(NitroFsError::Arm9ProgramTooLarge {
                size: 0x400,
                maximum: 0x3FF,
            })
        ));
    }

    #[test]
    fn opens_nitrofs_without_loading_rom_payload() {
        let image = synthetic_rom();
        let fs = NitroFs::open(Cursor::new(image.clone())).expect("NitroFS sintético válido");

        assert_eq!(fs.file_count(), 1);
        assert_eq!(fs.named_file_count(), 1);
        assert_eq!(fs.files()[0].path(), "/a.b");
        assert_eq!(fs.files()[0].offset(), 0x200);
        assert_eq!(fs.file_path_by_id(0), Some("/a.b"));
    }

    fn synthetic_nested_rom() -> Vec<u8> {
        const FNT_OFFSET: usize = 0x180;
        const FNT_SIZE: usize = 30;
        const FAT_OFFSET: usize = 0x1A0;
        const FILE_OFFSET: usize = 0x200;
        const FILE_END: usize = 0x204;

        let mut image = vec![0_u8; FILE_END];
        image[..10].copy_from_slice(b"POKEMON PL");
        image[0x0C..0x10].copy_from_slice(b"CPUE");
        image[0x10..0x12].copy_from_slice(b"01");
        write_u32(&mut image, 0x40, FNT_OFFSET as u32);
        write_u32(&mut image, 0x44, FNT_SIZE as u32);
        write_u32(&mut image, 0x48, FAT_OFFSET as u32);
        write_u32(&mut image, 0x4C, 8);
        write_u32(&mut image, 0x80, FILE_END as u32);

        // Diretório raiz com a pasta "dir", cujo único arquivo é "hello".
        write_u32(&mut image, FNT_OFFSET, 16);
        write_u16(&mut image, FNT_OFFSET + 4, 0);
        write_u16(&mut image, FNT_OFFSET + 6, 2);

        write_u32(&mut image, FNT_OFFSET + 8, 23);
        write_u16(&mut image, FNT_OFFSET + 12, 0);
        write_u16(&mut image, FNT_OFFSET + 14, 0xF000);

        image[FNT_OFFSET + 16..FNT_OFFSET + 23]
            .copy_from_slice(&[0x83, b'd', b'i', b'r', 0x01, 0xF0, 0x00]);
        image[FNT_OFFSET + 23..FNT_OFFSET + 30]
            .copy_from_slice(&[5, b'h', b'e', b'l', b'l', b'o', 0]);

        write_u32(&mut image, FAT_OFFSET, FILE_OFFSET as u32);
        write_u32(&mut image, FAT_OFFSET + 4, FILE_END as u32);
        image[FILE_OFFSET..FILE_END].copy_from_slice(b"DATA");

        let crc = crc16_nintendo_ds(&image[..0x15E]);
        write_u16(&mut image, 0x15E, crc);
        image
    }

    fn update_header_crc(image: &mut [u8]) {
        let crc = crc16_nintendo_ds(&image[..0x15E]);
        write_u16(image, 0x15E, crc);
    }

    fn synthetic_arm9_footprint_rom() -> Vec<u8> {
        const LOAD_ADDRESS: u32 = 0x0200_0000;
        const ARM9_ROM_OFFSET: usize = 0x200;
        const ARM9_SIZE: usize = 0x400;
        const OVERLAY_TABLE_OFFSET: usize = 0x610;
        const OVERLAY_TABLE_SIZE: usize = 32;
        const FAT_OFFSET: usize = 0x194;
        const FILE_OFFSET: usize = 0x700;
        const FILE_END: usize = 0x720;

        let mut image = synthetic_rom();
        image.resize(FILE_END, 0);
        write_u32(&mut image, 0x20, ARM9_ROM_OFFSET as u32);
        write_u32(&mut image, 0x24, LOAD_ADDRESS + 0x20);
        write_u32(&mut image, 0x28, LOAD_ADDRESS);
        write_u32(&mut image, 0x2C, ARM9_SIZE as u32);
        write_u32(&mut image, 0x70, LOAD_ADDRESS + 0x40);
        write_u32(&mut image, 0x50, OVERLAY_TABLE_OFFSET as u32);
        write_u32(&mut image, 0x54, OVERLAY_TABLE_SIZE as u32);
        write_u32(&mut image, 0x80, FILE_END as u32);
        write_u32(&mut image, FAT_OFFSET, FILE_OFFSET as u32);
        write_u32(&mut image, FAT_OFFSET + 4, FILE_END as u32);
        image[FILE_OFFSET..FILE_END].copy_from_slice(&[0x5A; FILE_END - FILE_OFFSET]);

        let mut arm9 = vec![0_u8; ARM9_SIZE];
        write_u32(&mut arm9, 0x3C, LOAD_ADDRESS + 0x100);
        let words = [
            LOAD_ADDRESS + 0x200,
            LOAD_ADDRESS + 0x20C,
            LOAD_ADDRESS + 0x280,
            LOAD_ADDRESS + 0x300,
            LOAD_ADDRESS + 0x380,
            0,
            0x0200_0001,
            0xDEC0_0621,
            0x2106_C0DE,
        ];
        for (index, word) in words.into_iter().enumerate() {
            write_u32(&mut arm9, 0x100 + index * 4, word);
        }
        write_u32(&mut arm9, 0x200, LOAD_ADDRESS + 0x1000);
        write_u32(&mut arm9, 0x204, 0x20);
        write_u32(&mut arm9, 0x208, 0x10);
        arm9[0x280..0x2A0].fill(0xA5);
        image[ARM9_ROM_OFFSET..ARM9_ROM_OFFSET + ARM9_SIZE].copy_from_slice(&arm9);

        write_u32(&mut image, OVERLAY_TABLE_OFFSET, 5);
        write_u32(&mut image, OVERLAY_TABLE_OFFSET + 4, LOAD_ADDRESS + 0x2000);
        write_u32(&mut image, OVERLAY_TABLE_OFFSET + 8, 0x80);
        write_u32(&mut image, OVERLAY_TABLE_OFFSET + 12, 0x20);
        write_u32(&mut image, OVERLAY_TABLE_OFFSET + 16, 0);
        write_u32(&mut image, OVERLAY_TABLE_OFFSET + 20, 0);
        write_u32(&mut image, OVERLAY_TABLE_OFFSET + 24, 0);
        write_u32(&mut image, OVERLAY_TABLE_OFFSET + 28, 0);

        update_header_crc(&mut image);
        image
    }

    fn synthetic_compressed_overlay_rom() -> Vec<u8> {
        let mut image = synthetic_overlay_rom(0, 0x210, 32);
        let compressed_data = [0x00, 0xF0, b'A', b'A', 0x20];
        let compressed_length = u32::try_from(compressed_data.len() + 8).unwrap();
        let mut stored = compressed_data.to_vec();
        stored.extend_from_slice(&((8_u32 << 24) | compressed_length).to_le_bytes());
        stored.extend_from_slice(&7_u32.to_le_bytes());

        image[0x200..0x200 + stored.len()].copy_from_slice(&stored);
        write_u32(
            &mut image,
            0x198,
            u32::try_from(0x200 + stored.len()).unwrap(),
        );
        write_u32(&mut image, 0x218, 20);
        write_u32(&mut image, 0x21C, 0);
        write_u32(&mut image, 0x22C, 0x0300_000D);
        update_header_crc(&mut image);
        image
    }

    #[test]
    fn reads_only_the_declared_uncompressed_image_from_a_larger_fat_file() {
        let mut image = synthetic_overlay_rom(0, 0x210, 32);
        write_u32(&mut image, 0x198, 0x208);
        image[0x200..0x208].copy_from_slice(b"DATAEXTR");
        write_u32(&mut image, 0x218, 4);
        write_u32(&mut image, 0x21C, 0);
        write_u32(&mut image, 0x22C, 4);
        update_header_crc(&mut image);

        let mut fs = NitroFs::open(Cursor::new(image)).expect("FAT contém bytes adicionais");
        let payload = fs
            .read_overlay_payload(OverlayProcessor::Arm9, 5, 16, 16)
            .expect("ler apenas a imagem declarada");

        assert_eq!(payload.stored_size(), 4);
        assert_eq!(payload.bytes(), b"DATA");
        assert!(payload.matches_declared_ram_size());
    }

    #[test]
    fn reads_an_uncompressed_overlay_payload_from_its_fat_id() {
        let mut image = synthetic_overlay_rom(0, 0x210, 32);
        write_u32(&mut image, 0x218, 4);
        write_u32(&mut image, 0x21C, 0);
        write_u32(&mut image, 0x22C, 4);
        update_header_crc(&mut image);

        let mut fs = NitroFs::open(Cursor::new(image)).expect("cartucho sintético");
        let payload = fs
            .read_overlay_payload(OverlayProcessor::Arm9, 5, 16, 16)
            .expect("payload do overlay");

        assert_eq!(payload.processor(), OverlayProcessor::Arm9);
        assert_eq!(payload.entry().id, 5);
        assert_eq!(payload.stored_size(), 4);
        assert_eq!(payload.bytes(), b"DATA");
        assert!(!payload.was_decompressed());
        assert!(payload.matches_declared_ram_size());
        assert!(!payload.requires_authentication());
    }

    #[test]
    fn expands_a_compressed_overlay_and_preserves_hash_requirement() {
        let mut fs = NitroFs::open(Cursor::new(synthetic_compressed_overlay_rom()))
            .expect("cartucho sintético com overlay BLZ");
        let payload = fs
            .read_overlay_payload(OverlayProcessor::Arm9, 5, 16, 24)
            .expect("expandir payload BLZ");

        assert_eq!(payload.stored_size(), 13);
        assert_eq!(payload.bytes(), &[b'A'; 20]);
        assert!(payload.was_decompressed());
        assert!(payload.matches_declared_ram_size());
        assert!(payload.requires_authentication());
    }

    #[test]
    fn enforces_stored_and_expanded_overlay_payload_limits() {
        let mut uncompressed = synthetic_overlay_rom(0, 0x210, 32);
        write_u32(&mut uncompressed, 0x218, 4);
        write_u32(&mut uncompressed, 0x21C, 0);
        write_u32(&mut uncompressed, 0x22C, 4);
        update_header_crc(&mut uncompressed);
        let mut fs = NitroFs::open(Cursor::new(uncompressed)).expect("overlay sem compressão");

        assert!(matches!(
            fs.read_overlay_payload(OverlayProcessor::Arm9, 5, 3, 16),
            Err(NitroFsError::OverlayStoredPayloadTooLarge {
                overlay_id: 5,
                stored_size: 4,
                maximum: 3,
            })
        ));

        let mut fs =
            NitroFs::open(Cursor::new(synthetic_compressed_overlay_rom())).expect("overlay BLZ");
        assert!(matches!(
            fs.read_overlay_payload(OverlayProcessor::Arm9, 5, 16, 19),
            Err(NitroFsError::OverlayBlz(NintendoBlzError::OutputTooLarge {
                requested: 20,
                maximum: 19,
            }))
        ));
    }

    #[test]
    fn rejects_overlay_read_length_larger_than_the_fat_extent() {
        let mut fs = NitroFs::open(Cursor::new(synthetic_overlay_rom(0, 0x210, 32)))
            .expect("cartucho sintético");
        assert!(matches!(
            fs.read_overlay_payload(OverlayProcessor::Arm9, 5, 512, 512),
            Err(NitroFsError::OverlayStoredSizeExceedsFat {
                overlay_id: 5,
                requested_size: 0x100,
                fat_size: 4,
            })
        ));
    }

    #[test]
    fn rejects_unknown_overlay_ids_before_reading_fat() {
        let mut fs = NitroFs::open(Cursor::new(synthetic_overlay_rom(0, 0x210, 32)))
            .expect("cartucho sintético");
        assert!(matches!(
            fs.read_overlay_payload(OverlayProcessor::Arm9, 99, 16, 16),
            Err(NitroFsError::OverlayNotFound {
                processor: OverlayProcessor::Arm9,
                overlay_id: 99,
            })
        ));
    }

    #[test]
    fn loads_arm9_overlay_metadata_and_keeps_arm7_empty() {
        let image = synthetic_overlay_rom(0, 0x210, 32);
        let fs = NitroFs::open(Cursor::new(image)).expect("cartucho sintético com overlay");
        let overlay = fs.arm9_overlays().by_id(5).expect("overlay ARM9");

        assert_eq!(fs.arm9_overlays().processor(), OverlayProcessor::Arm9);
        assert_eq!(fs.arm9_overlays().len(), 1);
        assert_eq!(overlay.file_id, 0);
        assert_eq!(overlay.ram_address, 0x0200_0000);
        assert_eq!(overlay.ram_size, 0x100);
        assert_eq!(overlay.bss_size, 0x20);
        assert_eq!(overlay.compressed_size, 0x100);
        assert_eq!(overlay.flags, 3);
        assert!(overlay.is_compressed());
        assert!(overlay.verify_hash());
        assert!(fs.arm7_overlays().is_empty());
    }

    #[test]
    fn rejects_overlay_table_file_ids_outside_the_fat() {
        let image = synthetic_overlay_rom(1, 0x210, 32);
        assert!(matches!(
            NitroFs::open(Cursor::new(image)),
            Err(NitroFsError::OverlayTable(
                NdsOverlayTableError::FileIdOutOfRange {
                    overlay_id: 5,
                    file_id: 1,
                    fat_entries: 1,
                }
            ))
        ));
    }

    #[test]
    fn rejects_overlay_tables_that_overlap_fnt() {
        let image = synthetic_overlay_rom(0, 0x180, 32);
        assert!(matches!(
            NitroFs::open(Cursor::new(image)),
            Err(NitroFsError::OverlappingTables {
                first: "FNT",
                second: "ARM9 overlays",
            })
        ));
    }

    #[test]
    fn rejects_overlay_table_sizes_not_multiple_of_thirty_two() {
        let image = synthetic_overlay_rom(0, 0x210, 31);
        assert!(matches!(
            NitroFs::open(Cursor::new(image)),
            Err(NitroFsError::InvalidOverlayTableSize {
                processor: OverlayProcessor::Arm9,
                size: 31,
            })
        ));
    }

    #[test]
    fn resolves_nested_directories_and_reads_nested_files() {
        let image = synthetic_nested_rom();
        let mut fs = NitroFs::open(Cursor::new(image)).expect("NitroFS aninhado válido");

        assert_eq!(fs.named_file_count(), 1);
        assert_eq!(fs.files()[0].path(), "/dir/hello");
        assert_eq!(fs.file_path_by_id(0), Some("/dir/hello"));
        assert_eq!(
            fs.read_file("/dir/hello").expect("leitura aninhada"),
            Some(b"DATA".to_vec())
        );
    }

    #[test]
    fn reads_file_by_normalized_path() {
        let image = synthetic_rom();
        let mut fs = NitroFs::open(Cursor::new(image)).expect("NitroFS sintético válido");

        assert_eq!(
            fs.read_file("/a.b").expect("leitura"),
            Some(b"DATA".to_vec())
        );
        assert_eq!(
            fs.read_file("a.b").expect("leitura"),
            Some(b"DATA".to_vec())
        );
        assert_eq!(fs.read_file("/missing").expect("consulta"), None);
        assert_eq!(fs.read_file("../a.b").expect("caminho inseguro"), None);
    }

    #[test]
    fn resolves_nitro_paths_with_rom_prefix_casefold_and_safe_dot_segments() {
        let image = synthetic_rom();
        let fs = NitroFs::open(Cursor::new(image)).expect("NitroFS sintético válido");

        for path in [
            "a.b",
            "/a.b",
            "A.B",
            "rom:/a.b",
            "ROM:/A.B",
            "./a.b",
            "folder/../a.b",
            "rom:/folder//../A.B",
        ] {
            assert_eq!(fs.file_id_by_path(path), Some(0), "path {path}");
        }

        for path in ["", "/", "rom:/", "../a.b", "a.b/", "a\\b", "missing"] {
            assert_eq!(fs.file_id_by_path(path), None, "path {path}");
        }
    }

    #[test]
    fn exposes_fat_extents_and_reads_partial_file_ranges() {
        let image = synthetic_rom();
        let mut fs = NitroFs::open(Cursor::new(image)).expect("NitroFS sintético válido");

        assert_eq!(fs.file_extent_by_id(0), Some(0x200..0x204));
        assert_eq!(fs.file_size_by_id(0).unwrap(), 4);
        assert_eq!(fs.file_extent_by_id(1), None);
        assert!(matches!(
            fs.file_size_by_id(1),
            Err(NitroFsError::FileIdOutOfRange { file_id: 1, .. })
        ));

        let mut buffer = [0xCC; 3];
        assert_eq!(fs.read_file_range_by_id(0, 1, &mut buffer).unwrap(), 3);
        assert_eq!(&buffer, b"ATA");

        let mut short_buffer = [0xCC; 8];
        assert_eq!(
            fs.read_file_range_by_id(0, 2, &mut short_buffer).unwrap(),
            2
        );
        assert_eq!(&short_buffer[..2], b"TA");
        assert_eq!(&short_buffer[2..], &[0xCC; 6]);

        assert_eq!(
            fs.read_file_range_by_id(0, 4, &mut short_buffer).unwrap(),
            0
        );
        assert_eq!(
            fs.read_file_range_by_id(0, 5, &mut short_buffer).unwrap(),
            0
        );
        assert_eq!(fs.read_file_range_by_id(0, 0, &mut []).unwrap(), 0);
    }

    #[test]
    fn file_reads_accept_case_insensitive_paths_after_normalization() {
        let image = synthetic_rom();
        let mut fs = NitroFs::open(Cursor::new(image)).expect("NitroFS sintético válido");

        assert_eq!(
            fs.read_file("ROM:/A.B").expect("caminho com prefixo"),
            Some(b"DATA".to_vec())
        );
    }

    #[test]
    fn rejects_overlapping_file_tables() {
        let mut image = synthetic_rom();
        write_u32(&mut image, 0x48, 0x184);
        let crc = crc16_nintendo_ds(&image[..0x15E]);
        write_u16(&mut image, 0x15E, crc);

        assert!(matches!(
            NitroFs::open(Cursor::new(image)),
            Err(NitroFsError::OverlappingTables {
                first: "FNT",
                second: "FAT",
            })
        ));
    }

    #[test]
    fn rejects_bad_fat_extent() {
        let mut image = synthetic_rom();
        write_u32(&mut image, 0x194, 0x300);
        write_u32(&mut image, 0x198, 0x400);
        let crc = crc16_nintendo_ds(&image[..0x15E]);
        write_u16(&mut image, 0x15E, crc);

        assert!(matches!(
            NitroFs::open(Cursor::new(image)),
            Err(NitroFsError::InvalidFatEntry { .. })
        ));
    }

    #[test]
    fn rejects_short_fnt_directory_table() {
        let mut image = synthetic_rom();
        write_u16(&mut image, 0x186, 2);
        let crc = crc16_nintendo_ds(&image[..0x15E]);
        write_u16(&mut image, 0x15E, crc);

        assert!(matches!(
            NitroFs::open(Cursor::new(image)),
            Err(NitroFsError::DirectoryTableTooLarge { .. })
        ));
    }

    #[test]
    fn header_is_consumed_from_the_same_reader() {
        let image = synthetic_rom();
        let fs = NitroFs::open(Cursor::new(image)).expect("NitroFS sintético válido");
        assert_eq!(fs.header().title(), "POKEMON PL");
        assert_eq!(fs.header().game_code_text(), "CPUE");
        assert_eq!(fs.image_size(), 0x204);
        assert_eq!(NDS_HEADER_LENGTH, 0x160);
    }
}
