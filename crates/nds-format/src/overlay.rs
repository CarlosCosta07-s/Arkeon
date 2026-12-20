//! Metadados das tabelas de overlays ARM9/ARM7 de uma imagem NDS.
//!
//! Este módulo lê somente os registros de índice. O conteúdo executável de cada
//! overlay continua na entrada FAT indicada por file_id e é aberto sob demanda.

use std::collections::BTreeSet;
use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Processador proprietário da tabela de overlays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayProcessor {
    /// Overlay executado pelo ARM9.
    Arm9,
    /// Overlay executado pelo ARM7.
    Arm7,
}

impl Display for OverlayProcessor {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Arm9 => formatter.write_str("ARM9"),
            Self::Arm7 => formatter.write_str("ARM7"),
        }
    }
}

/// Tamanho em bytes de um registro da tabela de overlays NDS.
pub const NDS_OVERLAY_ENTRY_SIZE: usize = 32;

/// Limite defensivo para a tabela de metadados carregada em memória.
pub const MAX_NDS_OVERLAY_TABLE_SIZE: u32 = 4 * 1024 * 1024;

/// Um registro de overlay do cabeçalho de cartucho NDS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NdsOverlayEntry {
    /// Identificador de overlay usado pelas rotinas do NitroSDK.
    pub id: u32,
    /// Endereço de destino do segmento carregado.
    pub ram_address: u32,
    /// Comprimento do segmento inicializado.
    pub ram_size: u32,
    /// Comprimento da região BSS a zerar após a cópia.
    pub bss_size: u32,
    /// Início da região de inicialização estática, como armazenado na tabela.
    pub static_init_start: u32,
    /// Fim da região de inicialização estática, como armazenado na tabela.
    pub static_init_end: u32,
    /// Índice da entrada FAT que contém o payload do overlay.
    pub file_id: u32,
    /// Tamanho do payload comprimido, armazenado nos 24 bits inferiores.
    pub compressed_size: u32,
    /// Flags armazenadas no byte superior; o bit 0 indica BLZ e o bit 1 verificação de hash.
    pub flags: u8,
}

impl NdsOverlayEntry {
    /// Informa se o payload requer descompressão BLZ.
    #[must_use]
    pub const fn is_compressed(self) -> bool {
        self.flags & 0x01 != 0
    }

    /// Informa se a flag de autenticação está ativa.
    ///
    /// O NitroSDK só compara o digest em perfis de execução que habilitam essa
    /// política (por exemplo, quando o dispositivo é filho de MultiBoot).
    #[must_use]
    pub const fn requires_authentication(self) -> bool {
        self.flags & 0x02 != 0
    }

    /// Alias descritivo para a flag de autenticação do formato de tabela.
    #[must_use]
    pub const fn verify_hash(self) -> bool {
        self.requires_authentication()
    }

    /// Tamanho total da região RAM ocupada após considerar o BSS.
    #[must_use]
    pub const fn total_ram_size(self) -> u64 {
        self.ram_size as u64 + self.bss_size as u64
    }

    /// Retorna o fim exclusivo da região RAM, se a soma não transbordar u32.
    #[must_use]
    pub fn ram_end(self) -> Option<u32> {
        self.ram_address
            .checked_add(self.ram_size)?
            .checked_add(self.bss_size)
    }
}

/// Payload lido da FAT e opcionalmente expandido, sem ser mapeado para RAM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NdsOverlayPayload {
    processor: OverlayProcessor,
    entry: NdsOverlayEntry,
    stored_size: u32,
    bytes: Vec<u8>,
    was_decompressed: bool,
    matches_declared_ram_size: bool,
}

impl NdsOverlayPayload {
    /// Processador dono do overlay.
    #[must_use]
    pub const fn processor(&self) -> OverlayProcessor {
        self.processor
    }

    /// Metadados originais da entrada de overlay.
    #[must_use]
    pub const fn entry(&self) -> &NdsOverlayEntry {
        &self.entry
    }

    /// Tamanho real da entrada FAT lida, antes da descompressão.
    #[must_use]
    pub const fn stored_size(&self) -> u32 {
        self.stored_size
    }

    /// Bytes lidos ou expandidos; ainda não foram copiados para RAM.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Informa se a flag BLZ estava ativa e a expansão foi executada.
    #[must_use]
    pub const fn was_decompressed(&self) -> bool {
        self.was_decompressed
    }

    /// Indica se os bytes preparados têm exatamente o tamanho de ram_size.
    ///
    /// Dados anexados ao fluxo BLZ podem tornar esse valor falso; a camada de
    /// memória deverá interpretar isso antes de preparar a região executável.
    #[must_use]
    pub const fn matches_declared_ram_size(&self) -> bool {
        self.matches_declared_ram_size
    }

    /// Informa se a flag de autenticação da tabela está ativa.
    ///
    /// Este método não indica que um digest foi calculado ou validado.
    #[must_use]
    pub const fn requires_authentication(&self) -> bool {
        self.entry.requires_authentication()
    }

    /// Valida o tamanho e os offsets de inicialização estática antes de qualquer mapeamento.
    ///
    /// Retorna faixas relativas à região de imagem/BSS; não aloca RAM virtual,
    /// não limpa BSS, não valida HMAC e não chama ponteiros de inicialização.
    pub fn validate_image_layout(&self) -> Result<NdsOverlayImagePlan<'_>, NdsOverlayImageError> {
        let actual_size = self.bytes.len();
        if !self.matches_declared_ram_size {
            return Err(NdsOverlayImageError::RamSizeMismatch {
                overlay_id: self.entry.id,
                declared_size: self.entry.ram_size,
                actual_size,
            });
        }

        let image_end = self
            .entry
            .ram_address
            .checked_add(self.entry.ram_size)
            .expect("a tabela já validou a soma da imagem e do BSS");
        let static_init_offsets =
            if self.entry.static_init_start == 0 && self.entry.static_init_end == 0 {
                None
            } else {
                let start = self.entry.static_init_start;
                let end = self.entry.static_init_end;
                if start == 0
                    || end == 0
                    || start < self.entry.ram_address
                    || end < start
                    || end > image_end
                {
                    return Err(NdsOverlayImageError::InvalidStaticInitRange {
                        overlay_id: self.entry.id,
                        start,
                        end,
                        ram_address: self.entry.ram_address,
                        image_end,
                    });
                }
                if !start.is_multiple_of(4) || !end.is_multiple_of(4) {
                    return Err(NdsOverlayImageError::UnalignedStaticInitRange {
                        overlay_id: self.entry.id,
                        start,
                        end,
                    });
                }
                Some((start - self.entry.ram_address)..(end - self.entry.ram_address))
            };

        let bss_end = self
            .entry
            .ram_size
            .checked_add(self.entry.bss_size)
            .expect("a tabela já validou a soma da imagem e do BSS");

        Ok(NdsOverlayImagePlan {
            processor: self.processor,
            entry: self.entry,
            image_bytes: &self.bytes,
            bss_offset: self.entry.ram_size..bss_end,
            static_init_offsets,
            authentication_required: self.entry.requires_authentication(),
        })
    }

    /// Transfere os bytes preparados para o chamador.
    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    pub(crate) fn new(
        processor: OverlayProcessor,
        entry: NdsOverlayEntry,
        stored_size: u32,
        bytes: Vec<u8>,
        was_decompressed: bool,
    ) -> Self {
        let matches_declared_ram_size =
            u32::try_from(bytes.len()).is_ok_and(|size| size == entry.ram_size);
        Self {
            processor,
            entry,
            stored_size,
            bytes,
            was_decompressed,
            matches_declared_ram_size,
        }
    }
}

/// Erros ao validar uma imagem preparada para o layout RAM de um overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NdsOverlayImageError {
    /// A quantidade de bytes preparada difere do tamanho de imagem declarado.
    RamSizeMismatch {
        /// ID do overlay.
        overlay_id: u32,
        /// Tamanho de imagem declarado pela tabela.
        declared_size: u32,
        /// Quantidade de bytes realmente preparada.
        actual_size: usize,
    },
    /// A faixa de inicializadores estáticos não cabe na região de imagem.
    InvalidStaticInitRange {
        /// ID do overlay.
        overlay_id: u32,
        /// Endereço inicial declarado.
        start: u32,
        /// Endereço final declarado.
        end: u32,
        /// Base RAM do overlay.
        ram_address: u32,
        /// Fim exclusivo da imagem na RAM.
        image_end: u32,
    },
    /// Os endereços de inicialização estática não têm alinhamento de ponteiro.
    UnalignedStaticInitRange {
        /// ID do overlay.
        overlay_id: u32,
        /// Endereço inicial declarado.
        start: u32,
        /// Endereço final declarado.
        end: u32,
    },
}

impl Display for NdsOverlayImageError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::RamSizeMismatch {
                overlay_id,
                declared_size,
                actual_size,
            } => write!(
                formatter,
                "overlay {overlay_id} declara {declared_size} bytes de imagem, mas foram preparados {actual_size}"
            ),
            Self::InvalidStaticInitRange {
                overlay_id,
                start,
                end,
                ram_address,
                image_end,
            } => write!(
                formatter,
                "overlay {overlay_id} tem faixa estática inválida [{start:#x}, {end:#x}) para imagem RAM [{ram_address:#x}, {image_end:#x})"
            ),
            Self::UnalignedStaticInitRange {
                overlay_id,
                start,
                end,
            } => write!(
                formatter,
                "overlay {overlay_id} tem faixa estática sem alinhamento de 4 bytes: [{start:#x}, {end:#x})"
            ),
        }
    }
}

impl Error for NdsOverlayImageError {}

/// Plano de layout para uma imagem de overlay validada, sem mapear memória.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NdsOverlayImagePlan<'a> {
    processor: OverlayProcessor,
    entry: NdsOverlayEntry,
    image_bytes: &'a [u8],
    bss_offset: std::ops::Range<u32>,
    static_init_offsets: Option<std::ops::Range<u32>>,
    authentication_required: bool,
}

/// Erros ao materializar um buffer hospedeiro de imagem + BSS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NdsOverlayStagingError {
    /// O buffer de imagem/BSS excede o limite configurado.
    TotalSizeTooLarge {
        /// ID do overlay.
        overlay_id: u32,
        /// Tamanho combinado de imagem e BSS.
        requested_size: u64,
        /// Limite fornecido pelo chamador.
        maximum_size: usize,
    },
    /// Não foi possível reservar o buffer de staging.
    AllocationFailed {
        /// ID do overlay.
        overlay_id: u32,
        /// Tamanho solicitado.
        requested_size: usize,
    },
}

impl Display for NdsOverlayStagingError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::TotalSizeTooLarge {
                overlay_id,
                requested_size,
                maximum_size,
            } => write!(
                formatter,
                "buffer de staging do overlay {overlay_id} tem {requested_size} bytes; limite {maximum_size}"
            ),
            Self::AllocationFailed {
                overlay_id,
                requested_size,
            } => write!(
                formatter,
                "não foi possível reservar {requested_size} bytes para o overlay {overlay_id}"
            ),
        }
    }
}

impl Error for NdsOverlayStagingError {}

/// Buffer hospedeiro com a imagem expandida e a região BSS zerada.
///
/// Este buffer não está associado a um endereço de processador e não contém
/// ponteiros executados. O runtime ainda precisa autenticar quando necessário,
/// mapear a região virtual, aplicar a política de cache e só então executar
/// os inicializadores estáticos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NdsOverlayStagedImage {
    processor: OverlayProcessor,
    entry: NdsOverlayEntry,
    bytes: Vec<u8>,
    bss_offset: std::ops::Range<u32>,
    static_init_offsets: Option<std::ops::Range<u32>>,
    authentication_required: bool,
}

impl NdsOverlayStagedImage {
    /// Processador proprietário do overlay.
    #[must_use]
    pub const fn processor(&self) -> OverlayProcessor {
        self.processor
    }

    /// Metadados originais do overlay.
    #[must_use]
    pub const fn entry(&self) -> &NdsOverlayEntry {
        &self.entry
    }

    /// Imagem completa seguida da região BSS já preenchida com zero.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Região inicializada da imagem, sem o BSS.
    #[must_use]
    pub fn image_bytes(&self) -> &[u8] {
        let end =
            usize::try_from(self.entry.ram_size).expect("ram_size cabe no buffer já materializado");
        &self.bytes[..end]
    }

    /// Região BSS materializada, que contém apenas zeros.
    #[must_use]
    pub fn bss_bytes(&self) -> &[u8] {
        let start = usize::try_from(self.bss_offset.start)
            .expect("offset BSS cabe no buffer já materializado");
        let end = usize::try_from(self.bss_offset.end)
            .expect("offset BSS cabe no buffer já materializado");
        &self.bytes[start..end]
    }

    /// Offset da região BSS relativa ao início do buffer.
    #[must_use]
    pub fn bss_offset(&self) -> std::ops::Range<u32> {
        self.bss_offset.clone()
    }

    /// Faixa de inicializadores estáticos relativa ao início da imagem.
    ///
    /// Os endereços são preservados como offsets; nenhum callback é executado.
    #[must_use]
    pub fn static_init_offsets(&self) -> Option<std::ops::Range<u32>> {
        self.static_init_offsets.clone()
    }

    /// Informa se o perfil de runtime ainda precisa aplicar a política AUTH/HMAC.
    #[must_use]
    pub const fn requires_authentication(&self) -> bool {
        self.authentication_required
    }

    /// Transfere o buffer hospedeiro para o chamador.
    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

impl<'a> NdsOverlayImagePlan<'a> {
    /// Processador proprietário do overlay.
    #[must_use]
    pub const fn processor(&self) -> OverlayProcessor {
        self.processor
    }

    /// Metadados originais do overlay.
    #[must_use]
    pub const fn entry(&self) -> &NdsOverlayEntry {
        &self.entry
    }

    /// Bytes da imagem que ocupariam a região inicializada em RAM.
    #[must_use]
    pub const fn image_bytes(&self) -> &'a [u8] {
        self.image_bytes
    }

    /// Faixa de BSS a zerar, expressa como offsets após a imagem inicializada.
    #[must_use]
    pub fn bss_offset(&self) -> std::ops::Range<u32> {
        self.bss_offset.clone()
    }

    /// Faixa de ponteiros de inicialização estática, como offsets da imagem.
    ///
    /// A faixa vazia/ausente é representada por None. Nenhum ponteiro é chamado.
    #[must_use]
    pub fn static_init_offsets(&self) -> Option<std::ops::Range<u32>> {
        self.static_init_offsets.clone()
    }

    /// Indica se o perfil de execução precisará avaliar a política AUTH/HMAC.
    #[must_use]
    pub const fn requires_authentication(&self) -> bool {
        self.authentication_required
    }

    /// Materializa imagem + BSS zero em um buffer hospedeiro limitado.
    ///
    /// A operação produz somente bytes de staging; não mapeia memória virtual,
    /// não faz HMAC, não altera cache e não executa os offsets de inicialização.
    pub fn materialize_staging_buffer(
        &self,
        maximum_total_size: usize,
    ) -> Result<NdsOverlayStagedImage, NdsOverlayStagingError> {
        let requested_size = self.entry.total_ram_size();
        let total_size = usize::try_from(requested_size).map_err(|_| {
            NdsOverlayStagingError::TotalSizeTooLarge {
                overlay_id: self.entry.id,
                requested_size,
                maximum_size: maximum_total_size,
            }
        })?;
        if total_size > maximum_total_size {
            return Err(NdsOverlayStagingError::TotalSizeTooLarge {
                overlay_id: self.entry.id,
                requested_size,
                maximum_size: maximum_total_size,
            });
        }

        let mut bytes = Vec::new();
        bytes.try_reserve_exact(total_size).map_err(|_| {
            NdsOverlayStagingError::AllocationFailed {
                overlay_id: self.entry.id,
                requested_size: total_size,
            }
        })?;
        bytes.extend_from_slice(self.image_bytes);
        bytes.resize(total_size, 0);

        Ok(NdsOverlayStagedImage {
            processor: self.processor,
            entry: self.entry,
            bytes,
            bss_offset: self.bss_offset.clone(),
            static_init_offsets: self.static_init_offsets.clone(),
            authentication_required: self.authentication_required,
        })
    }
}

/// Erros de validação das tabelas de overlays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NdsOverlayTableError {
    /// O comprimento declarado não é múltiplo de 32 bytes.
    InvalidTableSize(u32),
    /// A tabela excede o limite defensivo de metadados.
    TableTooLarge(u32),
    /// Dois registros usam o mesmo ID no mesmo processador.
    DuplicateOverlayId(u32),
    /// A entrada aponta para um File ID inexistente na FAT do cartucho.
    FileIdOutOfRange {
        /// Overlay que contém o File ID.
        overlay_id: u32,
        /// File ID inválido.
        file_id: u32,
        /// Quantidade de registros FAT disponíveis.
        fat_entries: usize,
    },
    /// O endereço RAM somado a código e BSS excede u32.
    RamRangeOverflow {
        /// Overlay que contém o intervalo inválido.
        overlay_id: u32,
        /// Endereço base declarado.
        ram_address: u32,
        /// Tamanho de código declarado.
        ram_size: u32,
        /// Tamanho BSS declarado.
        bss_size: u32,
    },
    /// Não foi possível reservar a memória dos metadados.
    AllocationFailed(usize),
}

impl Display for NdsOverlayTableError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidTableSize(size) => {
                write!(
                    formatter,
                    "tamanho de tabela de overlays inválido: {size} bytes"
                )
            }
            Self::TableTooLarge(size) => {
                write!(
                    formatter,
                    "tabela de overlays excede o limite: {size} bytes"
                )
            }
            Self::DuplicateOverlayId(id) => {
                write!(formatter, "ID de overlay duplicado: {id}")
            }
            Self::FileIdOutOfRange {
                overlay_id,
                file_id,
                fat_entries,
            } => write!(
                formatter,
                "overlay {overlay_id} referencia File ID {file_id}, fora da FAT com {fat_entries} entradas"
            ),
            Self::RamRangeOverflow {
                overlay_id,
                ram_address,
                ram_size,
                bss_size,
            } => write!(
                formatter,
                "região RAM do overlay {overlay_id} transborda: base {ram_address:#x}, código {ram_size:#x}, BSS {bss_size:#x}"
            ),
            Self::AllocationFailed(count) => {
                write!(
                    formatter,
                    "não foi possível reservar {count} registros de overlay"
                )
            }
        }
    }
}

impl Error for NdsOverlayTableError {}

/// Tabela de overlays validada para um processador NDS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NdsOverlayTable {
    processor: OverlayProcessor,
    entries: Vec<NdsOverlayEntry>,
}

impl NdsOverlayTable {
    /// Cria uma tabela vazia para uma imagem sem overlays daquele processador.
    #[must_use]
    pub const fn empty(processor: OverlayProcessor) -> Self {
        Self {
            processor,
            entries: Vec::new(),
        }
    }

    /// Interpreta registros de 32 bytes e valida IDs, FAT e regiões RAM.
    pub fn parse(
        processor: OverlayProcessor,
        bytes: &[u8],
        fat_entry_count: usize,
    ) -> Result<Self, NdsOverlayTableError> {
        let table_size = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
        if table_size > MAX_NDS_OVERLAY_TABLE_SIZE {
            return Err(NdsOverlayTableError::TableTooLarge(table_size));
        }
        if !bytes.len().is_multiple_of(NDS_OVERLAY_ENTRY_SIZE) {
            return Err(NdsOverlayTableError::InvalidTableSize(table_size));
        }

        let count = bytes.len() / NDS_OVERLAY_ENTRY_SIZE;
        let mut entries = Vec::new();
        entries
            .try_reserve_exact(count)
            .map_err(|_| NdsOverlayTableError::AllocationFailed(count))?;

        let mut ids = BTreeSet::new();
        for raw in bytes.as_chunks::<NDS_OVERLAY_ENTRY_SIZE>().0 {
            let entry = NdsOverlayEntry {
                id: read_u32_le(raw, 0),
                ram_address: read_u32_le(raw, 4),
                ram_size: read_u32_le(raw, 8),
                bss_size: read_u32_le(raw, 12),
                static_init_start: read_u32_le(raw, 16),
                static_init_end: read_u32_le(raw, 20),
                file_id: read_u32_le(raw, 24),
                compressed_size: read_u32_le(raw, 28) & 0x00FF_FFFF,
                flags: (read_u32_le(raw, 28) >> 24) as u8,
            };

            if !ids.insert(entry.id) {
                return Err(NdsOverlayTableError::DuplicateOverlayId(entry.id));
            }
            if usize::try_from(entry.file_id).map_or(true, |id| id >= fat_entry_count) {
                return Err(NdsOverlayTableError::FileIdOutOfRange {
                    overlay_id: entry.id,
                    file_id: entry.file_id,
                    fat_entries: fat_entry_count,
                });
            }
            if entry.ram_end().is_none() {
                return Err(NdsOverlayTableError::RamRangeOverflow {
                    overlay_id: entry.id,
                    ram_address: entry.ram_address,
                    ram_size: entry.ram_size,
                    bss_size: entry.bss_size,
                });
            }

            entries.push(entry);
        }

        Ok(Self { processor, entries })
    }

    /// Processador associado à tabela.
    #[must_use]
    pub const fn processor(&self) -> OverlayProcessor {
        self.processor
    }

    /// Registros preservados na ordem original do cartucho.
    #[must_use]
    pub fn entries(&self) -> &[NdsOverlayEntry] {
        &self.entries
    }

    /// Quantidade de registros na tabela.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Informa se a tabela não contém overlays.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Procura um overlay pelo ID, sem assumir que IDs são índices contíguos.
    #[must_use]
    pub fn by_id(&self, id: u32) -> Option<&NdsOverlayEntry> {
        self.entries.iter().find(|entry| entry.id == id)
    }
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
        NDS_OVERLAY_ENTRY_SIZE, NdsOverlayEntry, NdsOverlayTable, NdsOverlayTableError,
        OverlayProcessor,
    };

    fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn entry(
        id: u32,
        ram_address: u32,
        ram_size: u32,
        bss_size: u32,
        file_id: u32,
    ) -> [u8; NDS_OVERLAY_ENTRY_SIZE] {
        let mut bytes = [0_u8; NDS_OVERLAY_ENTRY_SIZE];
        write_u32(&mut bytes, 0, id);
        write_u32(&mut bytes, 4, ram_address);
        write_u32(&mut bytes, 8, ram_size);
        write_u32(&mut bytes, 12, bss_size);
        write_u32(&mut bytes, 16, ram_address);
        write_u32(&mut bytes, 20, ram_address + ram_size);
        write_u32(&mut bytes, 24, file_id);
        write_u32(&mut bytes, 28, 0);
        bytes
    }

    fn test_payload(
        ram_size: u32,
        bss_size: u32,
        static_init_start: u32,
        static_init_end: u32,
        flags: u8,
        bytes: Vec<u8>,
    ) -> super::NdsOverlayPayload {
        let entry = NdsOverlayEntry {
            id: 11,
            ram_address: 0x0200_0000,
            ram_size,
            bss_size,
            static_init_start,
            static_init_end,
            file_id: 0,
            compressed_size: 0,
            flags,
        };
        super::NdsOverlayPayload::new(
            OverlayProcessor::Arm9,
            entry,
            u32::try_from(bytes.len()).unwrap(),
            bytes,
            false,
        )
    }

    #[test]
    fn validates_image_size_bss_and_static_init_offsets_without_mapping_memory() {
        let payload = test_payload(8, 4, 0x0200_0004, 0x0200_0008, 2, vec![0xAA; 8]);
        let plan = payload.validate_image_layout().expect("layout válido");

        assert_eq!(plan.processor(), OverlayProcessor::Arm9);
        assert_eq!(plan.image_bytes(), &[0xAA; 8]);
        assert_eq!(plan.bss_offset(), 8..12);
        assert_eq!(plan.static_init_offsets(), Some(4..8));
        assert!(plan.requires_authentication());
    }

    #[test]
    fn materializes_image_and_zeroed_bss_with_static_init_offsets() {
        let payload = test_payload(8, 4, 0x0200_0004, 0x0200_0008, 2, vec![0xAA; 8]);
        let plan = payload.validate_image_layout().expect("layout válido");
        let staged = plan
            .materialize_staging_buffer(12)
            .expect("buffer hospedeiro");

        assert_eq!(staged.image_bytes(), &[0xAA; 8]);
        assert_eq!(staged.bss_bytes(), &[0; 4]);
        assert_eq!(
            staged.bytes(),
            &[0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0, 0, 0, 0]
        );
        assert_eq!(staged.bss_offset(), 8..12);
        assert_eq!(staged.static_init_offsets(), Some(4..8));
        assert!(staged.requires_authentication());
    }

    #[test]
    fn rejects_staging_buffers_above_the_configured_limit() {
        let payload = test_payload(8, 4, 0, 0, 0, vec![0xAA; 8]);
        let plan = payload.validate_image_layout().expect("layout válido");

        assert_eq!(
            plan.materialize_staging_buffer(11),
            Err(super::NdsOverlayStagingError::TotalSizeTooLarge {
                overlay_id: 11,
                requested_size: 12,
                maximum_size: 11,
            })
        );
    }

    #[test]
    fn treats_zero_static_init_addresses_as_an_empty_list() {
        let payload = test_payload(8, 0, 0, 0, 0, vec![0; 8]);
        let plan = payload
            .validate_image_layout()
            .expect("sem inicializadores");
        assert_eq!(plan.static_init_offsets(), None);
    }

    #[test]
    fn rejects_payloads_with_a_size_different_from_ram_size() {
        let payload = test_payload(8, 4, 0, 0, 0, vec![0; 7]);
        assert!(matches!(
            payload.validate_image_layout(),
            Err(super::NdsOverlayImageError::RamSizeMismatch {
                overlay_id: 11,
                declared_size: 8,
                actual_size: 7,
            })
        ));
    }

    #[test]
    fn rejects_static_init_addresses_outside_the_initialized_image() {
        let payload = test_payload(8, 4, 0x0200_0004, 0x0200_000C, 0, vec![0; 8]);
        assert!(matches!(
            payload.validate_image_layout(),
            Err(super::NdsOverlayImageError::InvalidStaticInitRange { overlay_id: 11, .. })
        ));
    }

    #[test]
    fn rejects_unaligned_static_init_addresses() {
        let payload = test_payload(8, 4, 0x0200_0001, 0x0200_0005, 0, vec![0; 8]);
        assert!(matches!(
            payload.validate_image_layout(),
            Err(super::NdsOverlayImageError::UnalignedStaticInitRange { overlay_id: 11, .. })
        ));
    }

    #[test]
    fn parses_records_and_preserves_non_contiguous_overlay_ids() {
        let first = entry(2, 0x0200_0000, 0x100, 0x20, 0);
        let second = entry(7, 0x0220_0000, 0x80, 0x10, 1);
        let bytes = [first.as_slice(), second.as_slice()].concat();

        let table =
            NdsOverlayTable::parse(OverlayProcessor::Arm9, &bytes, 2).expect("tabela válida");

        assert_eq!(table.processor(), OverlayProcessor::Arm9);
        assert_eq!(table.len(), 2);
        assert_eq!(table.entries()[0].id, 2);
        assert_eq!(table.by_id(7).unwrap().file_id, 1);
        assert_eq!(table.by_id(3), None);
        assert_eq!(table.entries()[0].total_ram_size(), 0x120);
        assert_eq!(table.entries()[0].ram_end(), Some(0x0200_0120));
    }

    #[test]
    fn decodes_compressed_size_and_overlay_flags() {
        let mut raw = entry(5, 0x0200_0000, 0x100, 0, 0);
        write_u32(&mut raw, 28, 0x0301_2345);

        let table = NdsOverlayTable::parse(OverlayProcessor::Arm9, &raw, 1)
            .expect("metadata comprimido válido");
        let parsed = table.by_id(5).expect("overlay encontrado");

        assert_eq!(parsed.compressed_size, 0x01_2345);
        assert_eq!(parsed.flags, 0x03);
        assert!(parsed.is_compressed());
        assert!(parsed.verify_hash());
    }

    #[test]
    fn accepts_an_empty_arm7_table() {
        let table = NdsOverlayTable::parse(OverlayProcessor::Arm7, &[], 0).expect("tabela vazia");
        assert!(table.is_empty());
        assert_eq!(table.processor(), OverlayProcessor::Arm7);
    }

    #[test]
    fn rejects_non_multiple_table_sizes() {
        assert_eq!(
            NdsOverlayTable::parse(OverlayProcessor::Arm9, &[0; 31], 1),
            Err(NdsOverlayTableError::InvalidTableSize(31))
        );
    }

    #[test]
    fn rejects_duplicate_overlay_ids() {
        let raw = entry(4, 0x0200_0000, 0x100, 0, 0);
        let bytes = [raw.as_slice(), raw.as_slice()].concat();

        assert_eq!(
            NdsOverlayTable::parse(OverlayProcessor::Arm9, &bytes, 1),
            Err(NdsOverlayTableError::DuplicateOverlayId(4))
        );
    }

    #[test]
    fn rejects_file_ids_outside_the_fat() {
        let raw = entry(1, 0x0200_0000, 0x100, 0, 2);

        assert!(matches!(
            NdsOverlayTable::parse(OverlayProcessor::Arm9, &raw, 2),
            Err(NdsOverlayTableError::FileIdOutOfRange {
                overlay_id: 1,
                file_id: 2,
                fat_entries: 2,
            })
        ));
    }

    #[test]
    fn rejects_ram_ranges_that_overflow_u32() {
        let raw = entry(3, u32::MAX - 8, 8, 1, 0);

        assert!(matches!(
            NdsOverlayTable::parse(OverlayProcessor::Arm9, &raw, 1),
            Err(NdsOverlayTableError::RamRangeOverflow { overlay_id: 3, .. })
        ));
    }
}
