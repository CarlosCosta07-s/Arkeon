//! Mapeamento de overlays Nitro preparados para o espaço guest do Arkeon.
//!
//! Esta camada associa bytes de imagem + BSS a um endereço guest validado.
//! Ela não torna a região executável, não invoca inicializadores estáticos,
//! não implementa HMAC/AUTH e não declara o boot do jogo como funcional.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::ops::Range;

use arkeon_cartridge::{
    NdsOverlayEntry, NdsOverlayStagedImage, NdsOverlayTable, NitroFs, OverlayProcessor,
};
use arkeon_pokeplatinum::overlay_catalog::{
    OverlayIdMap, OverlaySourceCatalog, OverlaySourceSection,
};

use crate::guest_memory::{
    GuestAddress, GuestAddressRange, GuestMemoryDomain, GuestMemoryError, GuestMemoryMap,
    GuestMemoryRegionId, GuestMemorySession,
};

/// Falhas ao associar a tabela Nitro de um cartucho ao catálogo de fontes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverlaySourceResolutionError {
    /// O catálogo e o mapa não pertencem ao processador da tabela do cartucho.
    ProcessorMismatch {
        /// Processador da tabela lida do cartucho.
        table_processor: OverlayProcessor,
        /// Processador declarado pelo catálogo de fontes.
        catalog_processor: String,
        /// Processador declarado pelo manifesto de IDs.
        map_processor: String,
    },
    /// O manifesto de IDs foi criado para outra origem ou revisão de fontes.
    ProvenanceMismatch {
        /// Repositório esperado pelo catálogo.
        expected_repository: String,
        /// Repositório declarado no mapa.
        map_repository: String,
        /// Revisão esperada pelo catálogo.
        expected_revision: String,
        /// Revisão declarada no mapa.
        map_revision: String,
    },
    /// A tabela do cartucho contém um ID sem símbolo correspondente no mapa.
    MissingLinkerBinding {
        /// ID numérico sem associação simbólica.
        overlay_id: u32,
    },
    /// O símbolo informado pelo mapa não existe no catálogo de fontes.
    UnknownLinkerSymbol {
        /// Nome simbólico não encontrado.
        linker_name: String,
    },
    /// Não foi possível reservar a capacidade dos resultados.
    AllocationFailed {
        /// Quantidade de entradas que se tentou reservar.
        requested: usize,
    },
}

impl Display for OverlaySourceResolutionError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::ProcessorMismatch {
                table_processor,
                catalog_processor,
                map_processor,
            } => write!(
                formatter,
                "processador incompatível: tabela {table_processor}, catálogo {catalog_processor}, mapa {map_processor}"
            ),
            Self::ProvenanceMismatch {
                expected_repository,
                map_repository,
                expected_revision,
                map_revision,
            } => write!(
                formatter,
                "proveniência do mapa incompatível: esperado {expected_repository}@{expected_revision}, recebido {map_repository}@{map_revision}"
            ),
            Self::MissingLinkerBinding { overlay_id } => write!(
                formatter,
                "overlay ID {overlay_id} da tabela do cartucho não possui símbolo de linker"
            ),
            Self::UnknownLinkerSymbol { linker_name } => write!(
                formatter,
                "símbolo de linker {linker_name} não existe no catálogo de fontes"
            ),
            Self::AllocationFailed { requested } => write!(
                formatter,
                "não foi possível reservar espaço para {requested} vínculos de overlay"
            ),
        }
    }
}

impl Error for OverlaySourceResolutionError {}

/// Associação entre uma entrada da tabela do cartucho e sua seção de fontes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedOverlaySource<'a> {
    processor: OverlayProcessor,
    table_entry: NdsOverlayEntry,
    source_section: &'a OverlaySourceSection,
}

impl<'a> ResolvedOverlaySource<'a> {
    /// Processador proprietário do registro.
    #[must_use]
    pub const fn processor(&self) -> OverlayProcessor {
        self.processor
    }

    /// Cópia dos metadados originais do cartucho, sem reter o borrow da tabela.
    #[must_use]
    pub const fn table_entry(&self) -> &NdsOverlayEntry {
        &self.table_entry
    }

    /// Seção simbólica e objetos de fonte associados ao ID do cartucho.
    #[must_use]
    pub const fn source_section(&self) -> &'a OverlaySourceSection {
        self.source_section
    }
}

/// Resultado do cruzamento entre tabela Nitro, mapa de IDs e catálogo de fontes.
///
/// Seções presentes no manifesto de linker, mas ausentes da tabela do cartucho,
/// são mantidas em linker_only_sections: isso permite representar placeholders
/// ou saídas que não fazem parte da imagem sem fabricar registros de overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlaySourceResolution<'a> {
    overlays: Vec<ResolvedOverlaySource<'a>>,
    linker_only_sections: Vec<&'a OverlaySourceSection>,
}

impl<'a> OverlaySourceResolution<'a> {
    /// Vínculos ordenados conforme a tabela de overlays do cartucho.
    #[must_use]
    pub fn overlays(&self) -> &[ResolvedOverlaySource<'a>] {
        &self.overlays
    }

    /// Seções com ID no mapa de linker, mas sem entrada na tabela do cartucho.
    #[must_use]
    pub fn linker_only_sections(&self) -> &[&'a OverlaySourceSection] {
        &self.linker_only_sections
    }
}

/// Cruza os IDs reais da tabela do cartucho com nomes simbólicos de linker.
///
/// A tabela do cartucho define quais overlays existem na imagem; o sidecar
/// define os IDs numéricos produzidos pelo link; o catálogo fornece as unidades
/// de fonte. As três proveniências e o processador precisam coincidir. Entradas
/// sem símbolo são recusadas. Símbolos do manifesto sem entrada no cartucho
/// são expostos separadamente, sem serem transformados em overlays carregáveis.
pub fn resolve_overlay_sources<'a>(
    catalog: &'a OverlaySourceCatalog,
    id_map: &OverlayIdMap,
    table: &NdsOverlayTable,
) -> Result<OverlaySourceResolution<'a>, OverlaySourceResolutionError> {
    let expected_processor = match table.processor() {
        OverlayProcessor::Arm9 => "ARM9",
        OverlayProcessor::Arm7 => "ARM7",
    };
    if catalog.processor() != expected_processor || id_map.processor() != expected_processor {
        return Err(OverlaySourceResolutionError::ProcessorMismatch {
            table_processor: table.processor(),
            catalog_processor: catalog.processor().to_owned(),
            map_processor: id_map.processor().to_owned(),
        });
    }
    if catalog.upstream_repository() != id_map.upstream_repository()
        || catalog.upstream_revision() != id_map.upstream_revision()
    {
        return Err(OverlaySourceResolutionError::ProvenanceMismatch {
            expected_repository: catalog.upstream_repository().to_owned(),
            map_repository: id_map.upstream_repository().to_owned(),
            expected_revision: catalog.upstream_revision().to_owned(),
            map_revision: id_map.upstream_revision().to_owned(),
        });
    }

    let mut overlays = Vec::new();
    overlays.try_reserve_exact(table.len()).map_err(|_| {
        OverlaySourceResolutionError::AllocationFailed {
            requested: table.len(),
        }
    })?;
    for entry in table.entries() {
        let linker_name = id_map.linker_name_for_id(entry.id).ok_or(
            OverlaySourceResolutionError::MissingLinkerBinding {
                overlay_id: entry.id,
            },
        )?;
        let source_section = catalog.section_by_linker_name(linker_name).ok_or_else(|| {
            OverlaySourceResolutionError::UnknownLinkerSymbol {
                linker_name: linker_name.to_owned(),
            }
        })?;
        overlays.push(ResolvedOverlaySource {
            processor: table.processor(),
            table_entry: *entry,
            source_section,
        });
    }

    let requested = id_map.bindings().len().saturating_sub(table.len());
    let mut linker_only_sections = Vec::new();
    linker_only_sections
        .try_reserve_exact(requested)
        .map_err(|_| OverlaySourceResolutionError::AllocationFailed { requested })?;
    for binding in id_map.bindings() {
        if table.by_id(binding.id()).is_none() {
            let section = catalog
                .section_by_linker_name(binding.linker_name())
                .ok_or_else(|| OverlaySourceResolutionError::UnknownLinkerSymbol {
                    linker_name: binding.linker_name().to_owned(),
                })?;
            linker_only_sections.push(section);
        }
    }

    Ok(OverlaySourceResolution {
        overlays,
        linker_only_sections,
    })
}

/// Limites independentes para ler e materializar um payload de overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlayPreparationLimits {
    maximum_stored_size: usize,
    maximum_image_size: usize,
    maximum_total_ram_size: usize,
}

impl OverlayPreparationLimits {
    /// Cria limites para bytes FAT, imagem expandida e imagem + BSS.
    #[must_use]
    pub const fn new(
        maximum_stored_size: usize,
        maximum_image_size: usize,
        maximum_total_ram_size: usize,
    ) -> Self {
        Self {
            maximum_stored_size,
            maximum_image_size,
            maximum_total_ram_size,
        }
    }

    /// Máximo de bytes lidos da entrada FAT.
    #[must_use]
    pub const fn maximum_stored_size(self) -> usize {
        self.maximum_stored_size
    }

    /// Máximo de bytes depois de expandir BLZ.
    #[must_use]
    pub const fn maximum_image_size(self) -> usize {
        self.maximum_image_size
    }

    /// Máximo de bytes ao materializar imagem + BSS.
    #[must_use]
    pub const fn maximum_total_ram_size(self) -> usize {
        self.maximum_total_ram_size
    }
}

/// Falhas ao ler e preparar o payload de um overlay resolvido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverlayPreparationError {
    /// A leitura FAT ou a expansão BLZ foi recusada pelo NitroFS.
    PayloadReadFailed {
        /// ID numérico do overlay.
        overlay_id: u32,
        /// Diagnóstico do leitor de cartucho.
        reason: String,
    },
    /// O NitroFS forneceu metadados diferentes dos que foram resolvidos.
    TableEntryMismatch {
        /// ID numérico do overlay.
        overlay_id: u32,
    },
    /// O layout da imagem ou os offsets estáticos são inválidos.
    InvalidImageLayout {
        /// ID numérico do overlay.
        overlay_id: u32,
        /// Diagnóstico da validação de imagem.
        reason: String,
    },
    /// A imagem + BSS ultrapassaram o limite ou não puderam ser alocados.
    StagingRejected {
        /// ID numérico do overlay.
        overlay_id: u32,
        /// Diagnóstico da materialização.
        reason: String,
    },
}

impl Display for OverlayPreparationError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::PayloadReadFailed { overlay_id, reason } => write!(
                formatter,
                "overlay #{overlay_id}: falha ao ler payload NitroFS: {reason}"
            ),
            Self::TableEntryMismatch { overlay_id } => write!(
                formatter,
                "overlay #{overlay_id}: entrada da tabela mudou entre resolução e leitura"
            ),
            Self::InvalidImageLayout { overlay_id, reason } => write!(
                formatter,
                "overlay #{overlay_id}: layout da imagem recusado: {reason}"
            ),
            Self::StagingRejected { overlay_id, reason } => write!(
                formatter,
                "overlay #{overlay_id}: staging recusado: {reason}"
            ),
        }
    }
}

impl Error for OverlayPreparationError {}

/// Payload de cartucho lido e materializado, ainda sem executar código.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedCartridgeOverlay {
    processor: OverlayProcessor,
    overlay_id: u32,
    linker_name: String,
    staged_image: NdsOverlayStagedImage,
}

impl StagedCartridgeOverlay {
    /// Processador proprietário do overlay.
    #[must_use]
    pub const fn processor(&self) -> OverlayProcessor {
        self.processor
    }

    /// ID numérico preservado da tabela do cartucho.
    #[must_use]
    pub const fn overlay_id(&self) -> u32 {
        self.overlay_id
    }

    /// Nome simbólico associado no catálogo de fontes.
    #[must_use]
    pub fn linker_name(&self) -> &str {
        &self.linker_name
    }

    /// Imagem + BSS prontas para validação e mapeamento de dados guest.
    #[must_use]
    pub const fn staged_image(&self) -> &NdsOverlayStagedImage {
        &self.staged_image
    }
}

/// Lê o payload NitroFS e o materializa usando uma resolução previamente validada.
///
/// A resolução mantém uma cópia dos metadados da tabela, liberando o borrow de
/// NitroFS para a leitura mutável. Antes de aceitar o conteúdo, esta função
/// compara novamente toda a entrada recebida com a entrada resolvida. Nenhum
/// byte é tornado executável; a flag AUTH continua preservada para a política
/// do runtime, que poderá recusar o mapeamento até validar HMAC.
pub fn stage_resolved_cartridge_overlay<R: std::io::Read + std::io::Seek>(
    nitro_fs: &mut NitroFs<R>,
    resolved: &ResolvedOverlaySource<'_>,
    limits: OverlayPreparationLimits,
) -> Result<StagedCartridgeOverlay, OverlayPreparationError> {
    let expected_entry = resolved.table_entry;
    let overlay_id = expected_entry.id;
    let payload = nitro_fs
        .read_overlay_payload(
            resolved.processor,
            overlay_id,
            limits.maximum_stored_size,
            limits.maximum_image_size,
        )
        .map_err(|error| OverlayPreparationError::PayloadReadFailed {
            overlay_id,
            reason: error.to_string(),
        })?;

    if payload.processor() != resolved.processor || payload.entry() != &expected_entry {
        return Err(OverlayPreparationError::TableEntryMismatch { overlay_id });
    }

    let plan = payload.validate_image_layout().map_err(|error| {
        OverlayPreparationError::InvalidImageLayout {
            overlay_id,
            reason: error.to_string(),
        }
    })?;
    let staged_image = plan
        .materialize_staging_buffer(limits.maximum_total_ram_size)
        .map_err(|error| OverlayPreparationError::StagingRejected {
            overlay_id,
            reason: error.to_string(),
        })?;

    Ok(StagedCartridgeOverlay {
        processor: resolved.processor,
        overlay_id,
        linker_name: resolved.source_section.linker_name().to_owned(),
        staged_image,
    })
}

/// Falhas ao ligar uma imagem de overlay ao backing de memória guest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverlayRuntimeError {
    /// A flag AUTH está ativa, mas a política HMAC do perfil ainda não existe.
    AuthenticationRequired {
        /// Processador proprietário do overlay.
        processor: OverlayProcessor,
        /// ID do overlay na tabela do cartucho.
        overlay_id: u32,
    },
    /// O buffer preparado não contém exatamente imagem + BSS declarados.
    StagedSizeMismatch {
        /// ID do overlay.
        overlay_id: u32,
        /// Quantidade de bytes esperada.
        expected: usize,
        /// Quantidade de bytes recebida.
        actual: usize,
    },
    /// O backing fornecido pelo runtime tem tamanho diferente do estágio.
    BackingSizeMismatch {
        /// ID do overlay.
        overlay_id: u32,
        /// Capacidade necessária para o estágio.
        expected: usize,
        /// Capacidade do backing fornecido.
        actual: usize,
    },
    /// A faixa BSS não corresponde ao layout de imagem + BSS declarado.
    InvalidImageLayout {
        /// ID do overlay.
        overlay_id: u32,
    },
    /// A região BSS do estágio contém bytes diferentes de zero.
    NonZeroBss {
        /// ID do overlay.
        overlay_id: u32,
    },
    /// A faixa estática foi solicitada fora da imagem inicializada.
    InvalidStaticInitRange {
        /// ID do overlay.
        overlay_id: u32,
        /// Início relativo à imagem.
        start: u32,
        /// Fim exclusivo relativo à imagem.
        end: u32,
        /// Tamanho da imagem inicializada.
        image_size: u32,
    },
    /// O estágio resolvido não corresponde ao processador ou ID de sua imagem.
    StagedIdentityMismatch {
        /// ID que o wrapper resolvido declara.
        overlay_id: u32,
    },
    /// O overlay novo pertence a outro processador que o vínculo residente.
    StagedProcessorMismatch {
        /// Processador da região residente.
        binding_processor: OverlayProcessor,
        /// Processador do estágio que se tentou instalar.
        staged_processor: OverlayProcessor,
    },
    /// Não foi possível registrar a residência depois de validar a imagem.
    ResidencyAllocationFailed {
        /// Quantidade de vínculos que a lista precisou comportar.
        requested: usize,
    },
    /// O identificador não consta no registro de overlays residentes.
    OverlayNotResident {
        /// Processador proprietário.
        processor: OverlayProcessor,
        /// ID do overlay não residente.
        overlay_id: u32,
    },
    /// O registro não existe mais ou não corresponde ao vínculo.
    RegionNotMapped {
        /// Processador proprietário do overlay.
        processor: OverlayProcessor,
        /// ID do overlay.
        overlay_id: u32,
    },
    /// Falha validada pelo mapa genérico de memória guest.
    GuestMemory(GuestMemoryError),
}

impl Display for OverlayRuntimeError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::AuthenticationRequired {
                processor,
                overlay_id,
            } => write!(
                formatter,
                "overlay {processor} #{overlay_id} exige autenticação HMAC ainda não implementada"
            ),
            Self::StagedSizeMismatch {
                overlay_id,
                expected,
                actual,
            } => write!(
                formatter,
                "overlay #{overlay_id}: estágio tem {actual} bytes; esperado {expected}"
            ),
            Self::BackingSizeMismatch {
                overlay_id,
                expected,
                actual,
            } => write!(
                formatter,
                "overlay #{overlay_id}: backing tem {actual} bytes; esperado {expected}"
            ),
            Self::InvalidImageLayout { overlay_id } => write!(
                formatter,
                "overlay #{overlay_id}: faixa BSS não corresponde a imagem + BSS declarados"
            ),
            Self::NonZeroBss { overlay_id } => write!(
                formatter,
                "overlay #{overlay_id}: BSS preparado contém bytes não zerados"
            ),
            Self::InvalidStaticInitRange {
                overlay_id,
                start,
                end,
                image_size,
            } => write!(
                formatter,
                "overlay #{overlay_id}: faixa estática [{start:#x}, {end:#x}) fora da imagem de {image_size:#x} bytes"
            ),
            Self::StagedIdentityMismatch { overlay_id } => write!(
                formatter,
                "overlay #{overlay_id}: identidade do estágio resolvido não corresponde à imagem"
            ),
            Self::StagedProcessorMismatch {
                binding_processor,
                staged_processor,
            } => write!(
                formatter,
                "overlay residente pertence a {binding_processor}, mas o novo estágio pertence a {staged_processor}"
            ),
            Self::ResidencyAllocationFailed { requested } => write!(
                formatter,
                "não foi possível reservar espaço para {requested} vínculos residentes"
            ),
            Self::OverlayNotResident {
                processor,
                overlay_id,
            } => write!(
                formatter,
                "overlay {processor} #{overlay_id} não consta como residente"
            ),
            Self::RegionNotMapped {
                processor,
                overlay_id,
            } => write!(
                formatter,
                "overlay {processor} #{overlay_id}: região guest já não está mapeada"
            ),
            Self::GuestMemory(error) => write!(formatter, "memória guest: {error}"),
        }
    }
}

impl Error for OverlayRuntimeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::GuestMemory(error) => Some(error),
            _ => None,
        }
    }
}

impl From<GuestMemoryError> for OverlayRuntimeError {
    fn from(value: GuestMemoryError) -> Self {
        Self::GuestMemory(value)
    }
}

/// Vínculo entre um overlay preparado e sua região guest.
///
/// O vínculo não executa a imagem. Seu consumo por unmap devolve o backing
/// ao proprietário e evita que a mesma instância seja removida duas vezes.
#[derive(Debug, PartialEq, Eq)]
pub struct OverlayMemoryBinding {
    processor: OverlayProcessor,
    overlay_id: u32,
    guest_range: GuestAddressRange,
    image_size: u32,
    region_id: GuestMemoryRegionId,
    static_init_offsets: Option<Range<u32>>,
    linker_name: Option<String>,
}

impl OverlayMemoryBinding {
    /// Processador proprietário da região.
    #[must_use]
    pub const fn processor(&self) -> OverlayProcessor {
        self.processor
    }
    /// ID numérico do overlay.
    #[must_use]
    pub const fn overlay_id(&self) -> u32 {
        self.overlay_id
    }
    /// Faixa guest ocupada pela imagem e pelo BSS.
    #[must_use]
    pub const fn guest_range(&self) -> GuestAddressRange {
        self.guest_range
    }
    /// Tamanho da imagem inicializada, sem incluir BSS.
    #[must_use]
    pub const fn image_size(&self) -> u32 {
        self.image_size
    }
    /// Informa se um endereço pertence aos bytes inicializados da imagem.
    ///
    /// A região BSS faz parte de guest_range, mas não pode conter entrada de código.
    #[must_use]
    pub fn contains_image_address(&self, address: GuestAddress) -> bool {
        let address = u64::from(address.get());
        let start = u64::from(self.guest_range.start().get());
        address >= start && address < start + u64::from(self.image_size)
    }
    /// Identidade opaca da região no mapa guest.
    #[must_use]
    pub const fn region_id(&self) -> GuestMemoryRegionId {
        self.region_id
    }
    /// Nome de linker preservado quando a região veio de um overlay resolvido.
    ///
    /// Retorna None para backings mapeados sem catálogo simbólico.
    #[must_use]
    pub fn linker_name(&self) -> Option<&str> {
        self.linker_name.as_deref()
    }

    /// Faixa relativa dos inicializadores estáticos, sem chamar os ponteiros.
    #[must_use]
    pub fn static_init_offsets(&self) -> Option<Range<u32>> {
        self.static_init_offsets.clone()
    }
    /// Desmapeia um backing emprestado e o devolve ao proprietário.
    pub fn unmap<'a>(
        self,
        memory: &mut GuestMemoryMap<'a>,
    ) -> Result<&'a mut [u8], OverlayRuntimeError> {
        if memory.region_range(self.region_id) != Some(self.guest_range) {
            return Err(OverlayRuntimeError::RegionNotMapped {
                processor: self.processor,
                overlay_id: self.overlay_id,
            });
        }
        memory
            .unmap_region(self.region_id)
            .ok_or(OverlayRuntimeError::RegionNotMapped {
                processor: self.processor,
                overlay_id: self.overlay_id,
            })
    }

    /// Libera um backing próprio de sessão e devolve o vetor ao chamador.
    pub fn unmap_from_session(
        self,
        memory: &mut GuestMemorySession,
    ) -> Result<Vec<u8>, OverlayRuntimeError> {
        let domain = guest_memory_domain(self.processor);
        if memory.region_range(domain, self.region_id) != Some(self.guest_range) {
            return Err(OverlayRuntimeError::RegionNotMapped {
                processor: self.processor,
                overlay_id: self.overlay_id,
            });
        }
        memory
            .release_region(domain, self.region_id)
            .map_err(OverlayRuntimeError::GuestMemory)
    }
}

fn guest_memory_domain(processor: OverlayProcessor) -> GuestMemoryDomain {
    match processor {
        OverlayProcessor::Arm9 => GuestMemoryDomain::Arm9,
        OverlayProcessor::Arm7 => GuestMemoryDomain::Arm7,
    }
}

/// Resultado de uma atualização do conjunto de overlays residentes.
///
/// A residência representa somente dados em memória guest. Ela não habilita
/// execução, inicializadores, relocations ou callbacks do NitroSDK.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayResidencyChange {
    /// Uma nova região foi adicionada sem expulsar outro overlay.
    Added {
        /// Processador proprietário.
        processor: OverlayProcessor,
        /// Identidade numérica adicionada.
        overlay_id: u32,
    },
    /// Um overlay foi substituído em uma janela já ocupada.
    Replaced {
        /// Processador proprietário.
        processor: OverlayProcessor,
        /// ID que deixou de ocupar a janela.
        previous_overlay_id: u32,
        /// ID que passou a ocupar a janela.
        overlay_id: u32,
    },
}

/// Registro dos overlays de dados atualmente residentes numa sessão.
///
/// O registro garante que overlays do mesmo processador não ocupem intervalos
/// guest sobrepostos simultaneamente. ARM9 e ARM7 permanecem domínios distintos
/// e podem usar os mesmos endereços numéricos.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct OverlayResidencyManager {
    residents: Vec<OverlayMemoryBinding>,
}

impl OverlayResidencyManager {
    /// Cria um registro sem overlays residentes.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            residents: Vec::new(),
        }
    }

    /// Quantidade de overlays de dados atualmente registrados.
    #[must_use]
    pub fn resident_count(&self) -> usize {
        self.residents.len()
    }

    /// Consulta um overlay por processador e ID da tabela Nitro.
    #[must_use]
    pub fn resident(
        &self,
        processor: OverlayProcessor,
        overlay_id: u32,
    ) -> Option<&OverlayMemoryBinding> {
        self.residents
            .iter()
            .find(|binding| binding.processor == processor && binding.overlay_id == overlay_id)
    }

    /// Informa se o overlay está presente no registro de residência.
    #[must_use]
    pub fn contains(&self, processor: OverlayProcessor, overlay_id: u32) -> bool {
        self.resident(processor, overlay_id).is_some()
    }

    /// Consulta qual overlay ocupa um endereço guest no processador informado.
    ///
    /// A consulta usa o intervalo semiaberto da imagem + BSS:
    /// [ram_address, ram_address + ram_size + bss_size). ARM9 e ARM7 são
    /// consultados separadamente, mesmo quando usam o mesmo endereço numérico.
    /// Retorna None para endereços fora de qualquer overlay residente.
    #[must_use]
    pub fn resident_at(
        &self,
        processor: OverlayProcessor,
        address: GuestAddress,
    ) -> Option<&OverlayMemoryBinding> {
        let address = u64::from(address.get());
        self.residents.iter().find(|binding| {
            binding.processor == processor
                && address >= u64::from(binding.guest_range.start().get())
                && address < binding.guest_range.end_exclusive()
        })
    }

    /// Instala um overlay com identidade simbólica de linker validada.
    ///
    /// Esse caminho representa as seções ARM9 cobertas pelo catálogo de fontes
    /// Platinum. Overlays sem catálogo simbólico usam o método genérico abaixo.
    pub fn reside(
        &mut self,
        memory: &mut GuestMemorySession,
        staged: StagedCartridgeOverlay,
    ) -> Result<OverlayResidencyChange, OverlayRuntimeError> {
        if staged.processor != staged.staged_image.processor()
            || staged.overlay_id != staged.staged_image.entry().id
        {
            return Err(OverlayRuntimeError::StagedIdentityMismatch {
                overlay_id: staged.overlay_id,
            });
        }

        let StagedCartridgeOverlay {
            linker_name,
            staged_image,
            ..
        } = staged;
        self.reside_prepared(memory, prepared_overlay(&staged_image), Some(linker_name))
    }

    /// Instala dados Nitro validados sem exigir um símbolo de linker.
    ///
    /// Esse caminho permite administrar overlays ARM7 e outros dados Nitro
    /// ainda não cobertos pelo catálogo simbólico. O vínculo mantém
    /// linker_name = None em vez de fabricar uma identidade de fonte.
    pub fn reside_staged_overlay_in_session(
        &mut self,
        memory: &mut GuestMemorySession,
        staged: &NdsOverlayStagedImage,
    ) -> Result<OverlayResidencyChange, OverlayRuntimeError> {
        self.reside_prepared(memory, prepared_overlay(staged), None)
    }

    fn reside_prepared(
        &mut self,
        memory: &mut GuestMemorySession,
        prepared: PreparedOverlay<'_>,
        linker_name: Option<String>,
    ) -> Result<OverlayResidencyChange, OverlayRuntimeError> {
        let (_, requested_range, _) = validate_prepared_overlay(&prepared)?;
        let processor = prepared.processor;
        let overlay_id = prepared.entry.id;

        let same_id_index = self
            .residents
            .iter()
            .position(|binding| binding.processor == processor && binding.overlay_id == overlay_id);
        let overlapping_index = self.residents.iter().position(|binding| {
            binding.processor == processor
                && guest_ranges_overlap(binding.guest_range, requested_range)
        });
        let replacement_index = same_id_index.or(overlapping_index);

        if let Some(index) = replacement_index {
            let previous_overlay_id = self.residents[index].overlay_id;
            replace_prepared_overlay_in_session(
                memory,
                &mut self.residents[index],
                prepared,
                linker_name,
            )?;
            return Ok(OverlayResidencyChange::Replaced {
                processor,
                previous_overlay_id,
                overlay_id,
            });
        }

        let requested = self.residents.len().saturating_add(1);
        self.residents
            .try_reserve(1)
            .map_err(|_| OverlayRuntimeError::ResidencyAllocationFailed { requested })?;
        let mut binding = map_prepared_overlay_in_session(memory, prepared)?;
        binding.linker_name = linker_name;
        self.residents.push(binding);
        Ok(OverlayResidencyChange::Added {
            processor,
            overlay_id,
        })
    }

    /// Descarrega os dados residentes sem executar destrutores ou callbacks.
    ///
    /// A memória é validada antes de remover a entrada do registro, de modo que
    /// um ID desconhecido ou uma região externa já liberada não alterem a lista.
    pub fn unload(
        &mut self,
        memory: &mut GuestMemorySession,
        processor: OverlayProcessor,
        overlay_id: u32,
    ) -> Result<(), OverlayRuntimeError> {
        let index = self
            .residents
            .iter()
            .position(|binding| binding.processor == processor && binding.overlay_id == overlay_id)
            .ok_or(OverlayRuntimeError::OverlayNotResident {
                processor,
                overlay_id,
            })?;
        let binding = &self.residents[index];
        let domain = guest_memory_domain(processor);
        if memory.region_range(domain, binding.region_id) != Some(binding.guest_range) {
            return Err(OverlayRuntimeError::RegionNotMapped {
                processor,
                overlay_id,
            });
        }

        let backing = memory
            .release_region(domain, binding.region_id)
            .map_err(OverlayRuntimeError::GuestMemory)?;
        drop(backing);
        self.residents.remove(index);
        Ok(())
    }
}

fn guest_ranges_overlap(left: GuestAddressRange, right: GuestAddressRange) -> bool {
    u64::from(left.start().get()) < right.end_exclusive()
        && u64::from(right.start().get()) < left.end_exclusive()
}

struct PreparedOverlay<'a> {
    processor: OverlayProcessor,
    entry: NdsOverlayEntry,
    bytes: &'a [u8],
    bss_offset: Range<u32>,
    static_init_offsets: Option<Range<u32>>,
    authentication_required: bool,
}

fn prepared_overlay(staged: &NdsOverlayStagedImage) -> PreparedOverlay<'_> {
    PreparedOverlay {
        processor: staged.processor(),
        entry: *staged.entry(),
        bytes: staged.bytes(),
        bss_offset: staged.bss_offset(),
        static_init_offsets: staged.static_init_offsets(),
        authentication_required: staged.requires_authentication(),
    }
}

/// Associa imagem + BSS já preparados ao endereço RAM declarado na tabela.
///
/// O chamador fornece o backing com o lifetime da sessão. A função valida os
/// comprimentos, as faixas e a política AUTH antes de registrar a região; os
/// bytes são copiados somente depois que o mapa aceita a faixa sem sobreposição.
/// Nenhum ponteiro é convertido em endereço executável e nenhum callback é chamado.
pub fn map_staged_overlay<'a>(
    memory: &mut GuestMemoryMap<'a>,
    backing: &'a mut [u8],
    staged: &NdsOverlayStagedImage,
) -> Result<OverlayMemoryBinding, OverlayRuntimeError> {
    let prepared = PreparedOverlay {
        processor: staged.processor(),
        entry: *staged.entry(),
        bytes: staged.bytes(),
        bss_offset: staged.bss_offset(),
        static_init_offsets: staged.static_init_offsets(),
        authentication_required: staged.requires_authentication(),
    };
    map_prepared_overlay(memory, backing, prepared)
}

/// Mapeia imagem + BSS usando armazenamento próprio e limites de uma sessão.
pub fn map_staged_overlay_in_session(
    memory: &mut GuestMemorySession,
    staged: &NdsOverlayStagedImage,
) -> Result<OverlayMemoryBinding, OverlayRuntimeError> {
    map_prepared_overlay_in_session(memory, prepared_overlay(staged))
}

/// Mapeia um payload resolvido e transfere sua identidade simbólica ao vínculo.
///
/// O payload é consumido para que o buffer temporário de staging seja liberado
/// ao concluir a cópia para a memória própria da sessão. A associação com o
/// símbolo de linker permanece acessível até o descarregamento do overlay.
pub fn map_resolved_cartridge_overlay_in_session(
    memory: &mut GuestMemorySession,
    staged: StagedCartridgeOverlay,
) -> Result<OverlayMemoryBinding, OverlayRuntimeError> {
    if staged.processor != staged.staged_image.processor()
        || staged.overlay_id != staged.staged_image.entry().id
    {
        return Err(OverlayRuntimeError::StagedIdentityMismatch {
            overlay_id: staged.overlay_id,
        });
    }

    let mut binding = map_staged_overlay_in_session(memory, &staged.staged_image)?;
    binding.linker_name = Some(staged.linker_name);
    Ok(binding)
}

/// Substitui atomicamente os bytes de um overlay resolvido já residente.
///
/// A região guest mantém seu ID, mas pode receber novo endereço e tamanho.
/// A identidade simbólica e os metadados do vínculo só mudam depois que o
/// novo backing foi validado, reservado e aceito pelo mapa. Em qualquer falha,
/// o overlay anterior continua mapeado e legível.
pub fn replace_resolved_cartridge_overlay_in_session(
    memory: &mut GuestMemorySession,
    binding: &mut OverlayMemoryBinding,
    staged: StagedCartridgeOverlay,
) -> Result<(), OverlayRuntimeError> {
    let StagedCartridgeOverlay {
        processor,
        overlay_id,
        linker_name,
        staged_image,
    } = staged;
    if processor != staged_image.processor() || overlay_id != staged_image.entry().id {
        return Err(OverlayRuntimeError::StagedIdentityMismatch { overlay_id });
    }

    replace_prepared_overlay_in_session(
        memory,
        binding,
        prepared_overlay(&staged_image),
        Some(linker_name),
    )
}

/// Substitui dados Nitro preparados sem atribuir um símbolo de linker.
pub fn replace_staged_overlay_in_session(
    memory: &mut GuestMemorySession,
    binding: &mut OverlayMemoryBinding,
    staged: &NdsOverlayStagedImage,
) -> Result<(), OverlayRuntimeError> {
    replace_prepared_overlay_in_session(memory, binding, prepared_overlay(staged), None)
}

fn replace_prepared_overlay_in_session(
    memory: &mut GuestMemorySession,
    binding: &mut OverlayMemoryBinding,
    prepared: PreparedOverlay<'_>,
    linker_name: Option<String>,
) -> Result<(), OverlayRuntimeError> {
    if prepared.processor != binding.processor {
        return Err(OverlayRuntimeError::StagedProcessorMismatch {
            binding_processor: binding.processor,
            staged_processor: prepared.processor,
        });
    }

    let domain = guest_memory_domain(binding.processor);
    if memory.region_range(domain, binding.region_id) != Some(binding.guest_range) {
        return Err(OverlayRuntimeError::RegionNotMapped {
            processor: binding.processor,
            overlay_id: binding.overlay_id,
        });
    }

    let overlay_id = prepared.entry.id;
    let (guest_start, guest_range, _) = validate_prepared_overlay(&prepared)?;
    memory.replace_region(domain, binding.region_id, guest_start, prepared.bytes)?;

    binding.overlay_id = overlay_id;
    binding.guest_range = guest_range;
    binding.image_size = prepared.entry.ram_size;
    binding.static_init_offsets = prepared.static_init_offsets;
    binding.linker_name = linker_name;
    Ok(())
}

fn validate_prepared_overlay(
    prepared: &PreparedOverlay<'_>,
) -> Result<(GuestAddress, GuestAddressRange, usize), OverlayRuntimeError> {
    let overlay_id = prepared.entry.id;
    if prepared.authentication_required || prepared.entry.requires_authentication() {
        return Err(OverlayRuntimeError::AuthenticationRequired {
            processor: prepared.processor,
            overlay_id,
        });
    }
    let total_size = usize::try_from(prepared.entry.total_ram_size())
        .map_err(|_| OverlayRuntimeError::InvalidImageLayout { overlay_id })?;
    if prepared.bytes.len() != total_size {
        return Err(OverlayRuntimeError::StagedSizeMismatch {
            overlay_id,
            expected: total_size,
            actual: prepared.bytes.len(),
        });
    }
    let total_size_u32 = u32::try_from(total_size)
        .map_err(|_| OverlayRuntimeError::InvalidImageLayout { overlay_id })?;
    if prepared.bss_offset.start != prepared.entry.ram_size
        || prepared.bss_offset.end != total_size_u32
    {
        return Err(OverlayRuntimeError::InvalidImageLayout { overlay_id });
    }
    match &prepared.static_init_offsets {
        Some(range)
            if range.start > range.end
                || range.end > prepared.entry.ram_size
                || !range.start.is_multiple_of(4)
                || !range.end.is_multiple_of(4) =>
        {
            return Err(OverlayRuntimeError::InvalidStaticInitRange {
                overlay_id,
                start: range.start,
                end: range.end,
                image_size: prepared.entry.ram_size,
            });
        }
        _ => {}
    }
    let bss_start = usize::try_from(prepared.bss_offset.start)
        .map_err(|_| OverlayRuntimeError::InvalidImageLayout { overlay_id })?;
    let bss_end = usize::try_from(prepared.bss_offset.end)
        .map_err(|_| OverlayRuntimeError::InvalidImageLayout { overlay_id })?;
    if prepared.bytes[bss_start..bss_end]
        .iter()
        .any(|byte| *byte != 0)
    {
        return Err(OverlayRuntimeError::NonZeroBss { overlay_id });
    }
    let guest_start = GuestAddress::new(prepared.entry.ram_address);
    let guest_range = GuestAddressRange::new(guest_start, total_size)?;
    Ok((guest_start, guest_range, total_size))
}

fn map_prepared_overlay<'a>(
    memory: &mut GuestMemoryMap<'a>,
    backing: &'a mut [u8],
    prepared: PreparedOverlay<'_>,
) -> Result<OverlayMemoryBinding, OverlayRuntimeError> {
    let overlay_id = prepared.entry.id;
    let (guest_start, guest_range, total_size) = validate_prepared_overlay(&prepared)?;
    if backing.len() != total_size {
        return Err(OverlayRuntimeError::BackingSizeMismatch {
            overlay_id,
            expected: total_size,
            actual: backing.len(),
        });
    }
    let region_id = memory.map_region(guest_start, backing)?;
    if let Err(error) = memory.write(guest_start, prepared.bytes) {
        let _ = memory.unmap_region(region_id);
        return Err(OverlayRuntimeError::GuestMemory(error));
    }
    Ok(OverlayMemoryBinding {
        processor: prepared.processor,
        overlay_id,
        guest_range,
        image_size: prepared.entry.ram_size,
        region_id,
        static_init_offsets: prepared.static_init_offsets,
        linker_name: None,
    })
}

fn map_prepared_overlay_in_session(
    memory: &mut GuestMemorySession,
    prepared: PreparedOverlay<'_>,
) -> Result<OverlayMemoryBinding, OverlayRuntimeError> {
    let (guest_start, guest_range, total_size) = validate_prepared_overlay(&prepared)?;
    let domain = guest_memory_domain(prepared.processor);
    let region_id = memory.allocate_region(domain, guest_start, total_size)?;
    if let Err(error) = memory.write(domain, guest_start, prepared.bytes) {
        let _ = memory.release_region(domain, region_id);
        return Err(OverlayRuntimeError::GuestMemory(error));
    }
    Ok(OverlayMemoryBinding {
        processor: prepared.processor,
        overlay_id: prepared.entry.id,
        guest_range,
        image_size: prepared.entry.ram_size,
        region_id,
        static_init_offsets: prepared.static_init_offsets,
        linker_name: None,
    })
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::{
        OverlayPreparationError, OverlayPreparationLimits, OverlayResidencyChange,
        OverlayResidencyManager, OverlayRuntimeError, OverlaySourceResolutionError,
        PreparedOverlay, map_prepared_overlay, map_prepared_overlay_in_session,
        map_resolved_cartridge_overlay_in_session, replace_resolved_cartridge_overlay_in_session,
        resolve_overlay_sources, stage_resolved_cartridge_overlay,
    };
    use crate::guest_memory::{
        GuestAddress, GuestMemoryDomain, GuestMemoryMap, GuestMemorySession,
    };
    use arkeon_cartridge::{
        NDS_OVERLAY_ENTRY_SIZE, NdsOverlayEntry, NdsOverlayStagedImage, NdsOverlayTable, NitroFs,
        OverlayProcessor, crc16_nintendo_ds,
    };
    use arkeon_pokeplatinum::overlay_catalog::{OverlayIdMap, OverlaySourceCatalog};

    fn write_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn synthetic_overlay_rom() -> Vec<u8> {
        const FNT_OFFSET: usize = 0x180;
        const FAT_OFFSET: usize = 0x194;
        const FILE_OFFSET: usize = 0x200;
        const FILE_END: usize = 0x204;
        const OVERLAY_TABLE_OFFSET: usize = 0x210;
        const OVERLAY_TABLE_SIZE: usize = NDS_OVERLAY_ENTRY_SIZE;
        const IMAGE_END: usize = OVERLAY_TABLE_OFFSET + OVERLAY_TABLE_SIZE;

        let mut image = vec![0_u8; IMAGE_END];
        image[..10].copy_from_slice(b"POKEMON PL");
        image[0x0C..0x10].copy_from_slice(b"CPUE");
        image[0x10..0x12].copy_from_slice(b"01");
        write_u32(&mut image, 0x40, FNT_OFFSET as u32);
        write_u32(&mut image, 0x44, 13);
        write_u32(&mut image, 0x48, FAT_OFFSET as u32);
        write_u32(&mut image, 0x4C, 8);
        write_u32(&mut image, 0x50, OVERLAY_TABLE_OFFSET as u32);
        write_u32(&mut image, 0x54, OVERLAY_TABLE_SIZE as u32);
        write_u32(&mut image, 0x58, 0);
        write_u32(&mut image, 0x5C, 0);
        write_u32(&mut image, 0x80, IMAGE_END as u32);

        write_u32(&mut image, FNT_OFFSET, 8);
        write_u16(&mut image, FNT_OFFSET + 4, 0);
        write_u16(&mut image, FNT_OFFSET + 6, 1);
        image[FNT_OFFSET + 8..FNT_OFFSET + 13].copy_from_slice(&[3, b'a', b'.', b'b', 0]);

        write_u32(&mut image, FAT_OFFSET, FILE_OFFSET as u32);
        write_u32(&mut image, FAT_OFFSET + 4, FILE_END as u32);
        image[FILE_OFFSET..FILE_END].copy_from_slice(b"DATA");

        for (offset, value) in [
            (0, 5_u32),
            (4, 0x0200_0000),
            (8, 4),
            (12, 4),
            (16, 0),
            (20, 0),
            (24, 0),
            (28, 4),
        ] {
            write_u32(&mut image, OVERLAY_TABLE_OFFSET + offset, value);
        }

        let header_crc = crc16_nintendo_ds(&image[..0x15E]);
        write_u16(&mut image, 0x15E, header_crc);
        image
    }

    fn staged_synthetic_overlay(overlay_id: u32) -> super::StagedCartridgeOverlay {
        let catalog = overlay_catalog();
        let map_text = "ARKEON_OVERLAY_ID_MAP\t1\nupstream\tpret/pokeplatinum\nrevision\t0000000000000000000000000000000000000000\nprocessor\tARM9\nbinding\t5\talpha\nbinding\t32\tbeta";
        let map = OverlayIdMap::parse(map_text, &catalog).expect("mapa sintético válido");

        let mut rom = synthetic_overlay_rom();
        write_u32(&mut rom, 0x210, overlay_id);
        let header_crc = crc16_nintendo_ds(&rom[..0x15E]);
        write_u16(&mut rom, 0x15E, header_crc);

        let mut nitro_fs = NitroFs::open(Cursor::new(rom)).expect("NitroFS sintético");
        let resolution = resolve_overlay_sources(&catalog, &map, nitro_fs.arm9_overlays())
            .expect("resolver tabela ARM9 sintética");
        let resolved = *resolution.overlays().first().expect("overlay resolvido");
        stage_resolved_cartridge_overlay(
            &mut nitro_fs,
            &resolved,
            OverlayPreparationLimits::new(16, 16, 8),
        )
        .expect("preparar overlay sintético")
    }

    fn staged_synthetic_image(
        processor: OverlayProcessor,
        overlay_id: u32,
    ) -> NdsOverlayStagedImage {
        let mut rom = synthetic_overlay_rom();
        write_u32(&mut rom, 0x210, overlay_id);
        match processor {
            OverlayProcessor::Arm9 => {
                write_u32(&mut rom, 0x50, 0x210);
                write_u32(&mut rom, 0x54, NDS_OVERLAY_ENTRY_SIZE as u32);
                write_u32(&mut rom, 0x58, 0);
                write_u32(&mut rom, 0x5C, 0);
            }
            OverlayProcessor::Arm7 => {
                write_u32(&mut rom, 0x50, 0);
                write_u32(&mut rom, 0x54, 0);
                write_u32(&mut rom, 0x58, 0x210);
                write_u32(&mut rom, 0x5C, NDS_OVERLAY_ENTRY_SIZE as u32);
            }
        }
        let header_crc = crc16_nintendo_ds(&rom[..0x15E]);
        write_u16(&mut rom, 0x15E, header_crc);

        let mut nitro_fs = NitroFs::open(Cursor::new(rom)).expect("NitroFS sintético");
        let payload = nitro_fs
            .read_overlay_payload(processor, overlay_id, 16, 16)
            .expect("ler payload Nitro sintético");
        payload
            .validate_image_layout()
            .expect("validar layout sintético")
            .materialize_staging_buffer(8)
            .expect("materializar imagem sintética")
    }

    fn overlay_catalog() -> OverlaySourceCatalog {
        OverlaySourceCatalog::parse(
            "ARKEON_OVERLAY_SOURCE_CATALOG\t1\n\
             upstream\tpret/pokeplatinum\n\
             revision\t0000000000000000000000000000000000000000\n\
             processor\tARM9\n\
             section\t0\talpha\t0\n\
             section\t1\tbeta\t0",
        )
        .expect("catálogo sintético válido")
    }

    fn overlay_id_map(catalog: &OverlaySourceCatalog) -> OverlayIdMap {
        OverlayIdMap::parse(
            "ARKEON_OVERLAY_ID_MAP\t1\n\
             upstream\tpret/pokeplatinum\n\
             revision\t0000000000000000000000000000000000000000\n\
             processor\tARM9\n\
             binding\t96\talpha\n\
             binding\t32\tbeta",
            catalog,
        )
        .expect("mapa sintético válido")
    }

    fn table_entry(id: u32, file_id: u32) -> [u8; NDS_OVERLAY_ENTRY_SIZE] {
        let mut bytes = [0_u8; NDS_OVERLAY_ENTRY_SIZE];
        for (offset, value) in [
            (0, id),
            (4, 0x0200_1000),
            (8, 4),
            (12, 4),
            (16, 0),
            (20, 0),
            (24, file_id),
            (28, 0),
        ] {
            bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        bytes
    }

    fn overlay_table(ids: &[(u32, u32)], processor: OverlayProcessor) -> NdsOverlayTable {
        let mut bytes = Vec::with_capacity(ids.len() * NDS_OVERLAY_ENTRY_SIZE);
        for (id, file_id) in ids {
            bytes.extend_from_slice(&table_entry(*id, *file_id));
        }
        NdsOverlayTable::parse(processor, &bytes, ids.len()).expect("tabela sintética válida")
    }

    #[test]
    fn resolves_and_stages_a_cart_overlay_through_nitrofs() {
        let catalog = overlay_catalog();
        let map = OverlayIdMap::parse(
            "ARKEON_OVERLAY_ID_MAP\t1\n\
             upstream\tpret/pokeplatinum\n\
             revision\t0000000000000000000000000000000000000000\n\
             processor\tARM9\n\
             binding\t5\talpha\n\
             binding\t32\tbeta",
            &catalog,
        )
        .expect("mapa válido");
        let mut nitro_fs =
            NitroFs::open(Cursor::new(synthetic_overlay_rom())).expect("NitroFS sintético");

        let resolution = resolve_overlay_sources(&catalog, &map, nitro_fs.arm9_overlays())
            .expect("resolver tabela NitroFS");
        let resolved = resolution.overlays()[0];
        assert_eq!(resolved.table_entry().id, 5);
        assert_eq!(resolved.source_section().linker_name(), "alpha");

        let staged = stage_resolved_cartridge_overlay(
            &mut nitro_fs,
            &resolved,
            OverlayPreparationLimits::new(16, 16, 8),
        )
        .expect("ler, validar e materializar o overlay");
        assert_eq!(staged.processor(), OverlayProcessor::Arm9);
        assert_eq!(staged.overlay_id(), 5);
        assert_eq!(staged.linker_name(), "alpha");
        assert_eq!(staged.staged_image().image_bytes(), b"DATA");
        assert_eq!(staged.staged_image().bss_bytes(), &[0, 0, 0, 0]);

        let mut memory = GuestMemorySession::new(8, 8);
        let mut binding = map_resolved_cartridge_overlay_in_session(&mut memory, staged)
            .expect("mapear payload resolvido como dados guest");
        assert_eq!(binding.processor(), OverlayProcessor::Arm9);
        assert_eq!(binding.overlay_id(), 5);
        assert_eq!(binding.linker_name(), Some("alpha"));
        let mut guest_bytes = [0_u8; 8];
        memory
            .read(
                crate::guest_memory::GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0200_0000),
                &mut guest_bytes,
            )
            .expect("ler dados guest");
        assert_eq!(&guest_bytes[..4], b"DATA");
        assert_eq!(&guest_bytes[4..], &[0, 0, 0, 0]);

        let mut replacement_rom = synthetic_overlay_rom();
        write_u32(&mut replacement_rom, 0x210, 32);
        let replacement_crc = crc16_nintendo_ds(&replacement_rom[..0x15E]);
        write_u16(&mut replacement_rom, 0x15E, replacement_crc);
        let mut replacement_fs =
            NitroFs::open(Cursor::new(replacement_rom)).expect("NitroFS do overlay substituto");
        let replacement_resolution =
            resolve_overlay_sources(&catalog, &map, replacement_fs.arm9_overlays())
                .expect("resolver símbolo do overlay substituto");
        let replacement_staged = stage_resolved_cartridge_overlay(
            &mut replacement_fs,
            &replacement_resolution.overlays()[0],
            OverlayPreparationLimits::new(16, 16, 8),
        )
        .expect("preparar overlay substituto");
        assert_eq!(replacement_staged.overlay_id(), 32);
        assert_eq!(replacement_staged.linker_name(), "beta");

        let resident_region_id = binding.region_id();
        replace_resolved_cartridge_overlay_in_session(
            &mut memory,
            &mut binding,
            replacement_staged,
        )
        .expect("substituir overlay sem desmontar a região");
        assert_eq!(binding.region_id(), resident_region_id);
        assert_eq!(binding.overlay_id(), 32);
        assert_eq!(binding.linker_name(), Some("beta"));
        let mut replacement_bytes = [0_u8; 8];
        memory
            .read(
                crate::guest_memory::GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0200_0000),
                &mut replacement_bytes,
            )
            .expect("ler overlay substituto");
        assert_eq!(&replacement_bytes[..4], b"DATA");
        assert_eq!(&replacement_bytes[4..], &[0, 0, 0, 0]);

        let returned = binding
            .unmap_from_session(&mut memory)
            .expect("descarregar overlay resolvido");
        assert_eq!(returned, b"DATA\0\0\0\0");
        assert_eq!(memory.allocated_bytes(), 0);
    }

    #[test]
    fn residency_manager_replaces_overlays_sharing_a_processor_window() {
        let mut manager = OverlayResidencyManager::new();
        let mut memory = GuestMemorySession::new(16, 8);
        let first = staged_synthetic_overlay(5);

        assert_eq!(
            manager.reside(&mut memory, first),
            Ok(OverlayResidencyChange::Added {
                processor: OverlayProcessor::Arm9,
                overlay_id: 5,
            })
        );
        let original_region = manager
            .resident(OverlayProcessor::Arm9, 5)
            .expect("primeiro overlay residente")
            .region_id();
        assert_eq!(
            manager
                .resident_at(OverlayProcessor::Arm9, GuestAddress::new(0x0200_0000))
                .map(|binding| binding.overlay_id()),
            Some(5)
        );
        assert_eq!(
            manager
                .resident_at(OverlayProcessor::Arm9, GuestAddress::new(0x0200_0007),)
                .map(|binding| binding.overlay_id()),
            Some(5)
        );
        assert_eq!(
            manager.resident_at(OverlayProcessor::Arm9, GuestAddress::new(0x0200_0008),),
            None
        );
        assert_eq!(
            manager.resident_at(OverlayProcessor::Arm7, GuestAddress::new(0x0200_0000)),
            None
        );

        let second = staged_synthetic_overlay(32);
        assert_eq!(
            manager.reside(&mut memory, second),
            Ok(OverlayResidencyChange::Replaced {
                processor: OverlayProcessor::Arm9,
                previous_overlay_id: 5,
                overlay_id: 32,
            })
        );
        assert_eq!(manager.resident_count(), 1);
        assert!(!manager.contains(OverlayProcessor::Arm9, 5));
        let resident = manager
            .resident(OverlayProcessor::Arm9, 32)
            .expect("segundo overlay residente");
        assert_eq!(resident.region_id(), original_region);
        assert_eq!(resident.linker_name(), Some("beta"));
        assert_eq!(
            manager
                .resident_at(OverlayProcessor::Arm9, GuestAddress::new(0x0200_0004))
                .map(|binding| binding.overlay_id()),
            Some(32)
        );
        assert_eq!(memory.allocated_bytes(), 8);

        let mut bytes = [0_u8; 8];
        memory
            .read(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0200_0000),
                &mut bytes,
            )
            .expect("ler conteúdo da janela residente");
        assert_eq!(&bytes[..4], b"DATA");
        assert_eq!(&bytes[4..], &[0; 4]);

        manager
            .unload(&mut memory, OverlayProcessor::Arm9, 32)
            .expect("descarregar residente");
        assert_eq!(manager.resident_count(), 0);
        assert_eq!(memory.allocated_bytes(), 0);
        assert_eq!(
            manager.unload(&mut memory, OverlayProcessor::Arm9, 32),
            Err(OverlayRuntimeError::OverlayNotResident {
                processor: OverlayProcessor::Arm9,
                overlay_id: 32,
            })
        );
    }

    #[test]
    fn residency_manager_keeps_arm9_and_arm7_address_spaces_independent() {
        let mut manager = OverlayResidencyManager::new();
        let mut memory = GuestMemorySession::new(16, 8);

        assert!(matches!(
            manager.reside(&mut memory, staged_synthetic_overlay(5)),
            Ok(OverlayResidencyChange::Added { .. })
        ));
        let arm7_staged = staged_synthetic_image(OverlayProcessor::Arm7, 5);
        assert!(matches!(
            manager.reside_staged_overlay_in_session(&mut memory, &arm7_staged),
            Ok(OverlayResidencyChange::Added { .. })
        ));

        assert_eq!(manager.resident_count(), 2);
        assert!(manager.contains(OverlayProcessor::Arm9, 5));
        assert!(manager.contains(OverlayProcessor::Arm7, 5));
        assert_eq!(
            manager
                .resident(OverlayProcessor::Arm9, 5)
                .and_then(|binding| binding.linker_name()),
            Some("alpha")
        );
        assert_eq!(
            manager
                .resident(OverlayProcessor::Arm7, 5)
                .and_then(|binding| binding.linker_name()),
            None
        );
        assert_eq!(
            manager
                .resident_at(OverlayProcessor::Arm9, GuestAddress::new(0x0200_0000))
                .and_then(|binding| binding.linker_name()),
            Some("alpha")
        );
        assert_eq!(
            manager
                .resident_at(OverlayProcessor::Arm7, GuestAddress::new(0x0200_0000))
                .and_then(|binding| binding.linker_name()),
            None
        );
        assert_eq!(memory.region_count(), 2);
        assert_eq!(memory.allocated_bytes(), 16);

        manager
            .unload(&mut memory, OverlayProcessor::Arm9, 5)
            .expect("liberar domínio ARM9");
        assert!(!manager.contains(OverlayProcessor::Arm9, 5));
        assert!(manager.contains(OverlayProcessor::Arm7, 5));
        assert_eq!(memory.region_count(), 1);
        assert_eq!(memory.allocated_bytes(), 8);

        manager
            .unload(&mut memory, OverlayProcessor::Arm7, 5)
            .expect("liberar domínio ARM7");
        assert_eq!(manager.resident_count(), 0);
        assert_eq!(memory.allocated_bytes(), 0);
    }

    #[test]
    fn native_function_registry_resolves_only_the_current_resident_overlay() {
        use crate::overlay_dispatch::{
            OverlayFunctionRegistry, OverlayInstructionSet, OverlayNativeFunction,
        };

        let mut residency = OverlayResidencyManager::new();
        let mut memory = GuestMemorySession::new(16, 8);
        residency
            .reside(&mut memory, staged_synthetic_overlay(5))
            .expect("residir alpha");

        let mut registry = OverlayFunctionRegistry::new();
        registry
            .register(
                OverlayNativeFunction::new(
                    OverlayProcessor::Arm9,
                    5,
                    Some("alpha"),
                    0x0200_0001,
                    "ov005_func_02000000",
                )
                .expect("descritor alpha"),
            )
            .expect("registrar alpha");
        registry
            .register(
                OverlayNativeFunction::new(
                    OverlayProcessor::Arm9,
                    32,
                    Some("beta"),
                    0x0200_0001,
                    "ov032_func_02000000",
                )
                .expect("descritor beta"),
            )
            .expect("registrar beta");

        let alpha = registry
            .resolve(&residency, OverlayProcessor::Arm9, 0x0200_0001)
            .expect("resolver função alpha");
        assert_eq!(alpha.overlay_id(), 5);
        assert_eq!(alpha.linker_name(), Some("alpha"));
        assert_eq!(alpha.host_symbol(), "ov005_func_02000000");
        assert_eq!(
            alpha.entry().instruction_set(),
            OverlayInstructionSet::Thumb
        );
        assert_eq!(alpha.entry().wire_value(), 0x0200_0001);

        residency
            .reside(&mut memory, staged_synthetic_overlay(32))
            .expect("substituir alpha por beta");
        let beta = registry
            .resolve(&residency, OverlayProcessor::Arm9, 0x0200_0001)
            .expect("resolver função beta depois da troca");
        assert_eq!(beta.overlay_id(), 32);
        assert_eq!(beta.linker_name(), Some("beta"));
        assert_eq!(beta.host_symbol(), "ov032_func_02000000");
    }

    #[test]
    fn native_function_registry_rejects_missing_resident_symbols_and_bss_entries() {
        use crate::overlay_dispatch::{
            OverlayFunctionRegistry, OverlayFunctionRegistryError, OverlayNativeFunction,
        };

        let mut residency = OverlayResidencyManager::new();
        let mut memory = GuestMemorySession::new(8, 8);
        residency
            .reside(&mut memory, staged_synthetic_overlay(5))
            .expect("residir alpha");

        let mut registry = OverlayFunctionRegistry::new();
        registry
            .register(
                OverlayNativeFunction::new(
                    OverlayProcessor::Arm9,
                    5,
                    Some("alpha"),
                    0x0200_0001,
                    "ov005_func_02000000",
                )
                .expect("descritor válido"),
            )
            .expect("registrar entrada");

        assert_eq!(
            registry.resolve(&residency, OverlayProcessor::Arm9, 0x0200_0005),
            Err(OverlayFunctionRegistryError::AddressOutsideOverlayImage {
                overlay_id: 5,
                address: 0x0200_0004,
            })
        );
        assert_eq!(
            registry.resolve(&residency, OverlayProcessor::Arm9, 0x0200_0009),
            Err(OverlayFunctionRegistryError::NoResidentOverlay {
                processor: OverlayProcessor::Arm9,
                address: 0x0200_0008,
            })
        );
        assert_eq!(
            registry.resolve(&residency, OverlayProcessor::Arm9, 0x0200_0003),
            Err(OverlayFunctionRegistryError::NativeFunctionNotRegistered {
                processor: OverlayProcessor::Arm9,
                overlay_id: 5,
                address: 0x0200_0002,
            })
        );
    }

    #[test]
    fn native_function_registry_rejects_duplicate_and_misaligned_entries() {
        use crate::overlay_dispatch::{
            OverlayFunctionRegistry, OverlayFunctionRegistryError, OverlayNativeFunction,
        };

        assert_eq!(
            OverlayNativeFunction::new(
                OverlayProcessor::Arm9,
                5,
                Some("alpha"),
                0x0200_0002,
                "ov005_bad_alignment",
            ),
            Err(OverlayFunctionRegistryError::InvalidGuestFunctionAddress {
                raw_address: 0x0200_0002,
            })
        );
        assert!(matches!(
            OverlayNativeFunction::new(
                OverlayProcessor::Arm9,
                5,
                Some("alpha"),
                0x0200_0001,
                "not a C symbol",
            ),
            Err(OverlayFunctionRegistryError::InvalidHostSymbol { .. })
        ));

        let mut registry = OverlayFunctionRegistry::new();
        registry
            .register(
                OverlayNativeFunction::new(
                    OverlayProcessor::Arm9,
                    5,
                    Some("alpha"),
                    0x0200_0001,
                    "ov005_func",
                )
                .expect("primeira entrada"),
            )
            .expect("registrar primeira entrada");
        assert_eq!(
            registry.register(
                OverlayNativeFunction::new(
                    OverlayProcessor::Arm9,
                    5,
                    Some("alpha"),
                    0x0200_0001,
                    "ov005_func_duplicate",
                )
                .expect("entrada duplicada"),
            ),
            Err(OverlayFunctionRegistryError::DuplicateGuestEntry {
                processor: OverlayProcessor::Arm9,
                overlay_id: 5,
                address: 0x0200_0000,
            })
        );
        assert_eq!(
            registry.register(
                OverlayNativeFunction::new(
                    OverlayProcessor::Arm7,
                    5,
                    None,
                    0x0200_0001,
                    "ov005_func",
                )
                .expect("símbolo host já usado"),
            ),
            Err(OverlayFunctionRegistryError::DuplicateHostSymbol {
                host_symbol: "ov005_func".to_owned(),
            })
        );
    }

    #[test]
    fn native_function_registry_keeps_arm7_identity_without_fabricating_linker_names() {
        use crate::overlay_dispatch::{OverlayFunctionRegistry, OverlayNativeFunction};

        let mut residency = OverlayResidencyManager::new();
        let mut memory = GuestMemorySession::new(16, 8);
        residency
            .reside(&mut memory, staged_synthetic_overlay(5))
            .expect("residir ARM9");
        let arm7_image = staged_synthetic_image(OverlayProcessor::Arm7, 5);
        residency
            .reside_staged_overlay_in_session(&mut memory, &arm7_image)
            .expect("residir ARM7");

        let mut registry = OverlayFunctionRegistry::new();
        registry
            .register(
                OverlayNativeFunction::new(
                    OverlayProcessor::Arm9,
                    5,
                    Some("alpha"),
                    0x0200_0001,
                    "arm9_ov005_func",
                )
                .expect("descritor ARM9"),
            )
            .expect("registrar ARM9");
        registry
            .register(
                OverlayNativeFunction::new(
                    OverlayProcessor::Arm7,
                    5,
                    None,
                    0x0200_0001,
                    "arm7_ov005_func",
                )
                .expect("descritor ARM7"),
            )
            .expect("registrar ARM7");

        let arm9 = registry
            .resolve(&residency, OverlayProcessor::Arm9, 0x0200_0001)
            .expect("resolver ARM9");
        let arm7 = registry
            .resolve(&residency, OverlayProcessor::Arm7, 0x0200_0001)
            .expect("resolver ARM7");
        assert_eq!(arm9.host_symbol(), "arm9_ov005_func");
        assert_eq!(arm7.host_symbol(), "arm7_ov005_func");
        assert_eq!(arm9.linker_name(), Some("alpha"));
        assert_eq!(arm7.linker_name(), None);
    }

    #[test]
    fn native_function_registry_rejects_wrong_linker_identity() {
        use crate::overlay_dispatch::{
            OverlayFunctionRegistry, OverlayFunctionRegistryError, OverlayNativeFunction,
        };

        let mut residency = OverlayResidencyManager::new();
        let mut memory = GuestMemorySession::new(8, 8);
        residency
            .reside(&mut memory, staged_synthetic_overlay(5))
            .expect("residir alpha");

        let mut registry = OverlayFunctionRegistry::new();
        registry
            .register(
                OverlayNativeFunction::new(
                    OverlayProcessor::Arm9,
                    5,
                    Some("beta"),
                    0x0200_0001,
                    "ov005_wrong_section",
                )
                .expect("descritor com identidade divergente"),
            )
            .expect("registrar entrada");

        assert_eq!(
            registry.resolve(&residency, OverlayProcessor::Arm9, 0x0200_0001),
            Err(OverlayFunctionRegistryError::LinkerIdentityMismatch {
                processor: OverlayProcessor::Arm9,
                overlay_id: 5,
            })
        );
    }

    #[test]
    fn rejects_cart_table_changes_between_resolution_and_payload_read() {
        let catalog = overlay_catalog();
        let map = OverlayIdMap::parse(
            "ARKEON_OVERLAY_ID_MAP\t1\n\
             upstream\tpret/pokeplatinum\n\
             revision\t0000000000000000000000000000000000000000\n\
             processor\tARM9\n\
             binding\t5\talpha\n\
             binding\t32\tbeta",
            &catalog,
        )
        .expect("mapa válido");
        let nitro_fs =
            NitroFs::open(Cursor::new(synthetic_overlay_rom())).expect("NitroFS sintético");
        let resolution = resolve_overlay_sources(&catalog, &map, nitro_fs.arm9_overlays())
            .expect("resolver tabela NitroFS");
        let resolved = resolution.overlays()[0];

        let mut different_rom = synthetic_overlay_rom();
        write_u32(&mut different_rom, 0x21C, 8);
        let new_crc = crc16_nintendo_ds(&different_rom[..0x15E]);
        write_u16(&mut different_rom, 0x15E, new_crc);
        let mut other_nitro_fs =
            NitroFs::open(Cursor::new(different_rom)).expect("segunda tabela NitroFS");

        assert!(matches!(
            stage_resolved_cartridge_overlay(
                &mut other_nitro_fs,
                &resolved,
                OverlayPreparationLimits::new(16, 16, 16)
            ),
            Err(OverlayPreparationError::TableEntryMismatch { overlay_id: 5 })
        ));
    }

    #[test]
    fn resolves_platinum_startup_overlays_with_the_makelcf_derived_id_map() {
        let catalog = OverlaySourceCatalog::bundled().expect("catálogo Platinum fixado");
        let map = OverlayIdMap::from_makelcf_order(&catalog)
            .expect("derivar mapa FSOverlayID pelo NitroSDK fixado");
        let table = overlay_table(
            &[(57, 0), (77, 1), (97, 2)],
            OverlayProcessor::Arm9,
        );

        let resolved = resolve_overlay_sources(&catalog, &map, &table)
            .expect("resolver tabela sintética com IDs reais derivados");
        assert_eq!(resolved.overlays().len(), 3);
        assert_eq!(
            resolved.overlays()[0].source_section().linker_name(),
            "game_start"
        );
        assert_eq!(
            resolved.overlays()[1].source_section().linker_name(),
            "game_opening"
        );
        assert_eq!(
            resolved.overlays()[2].source_section().linker_name(),
            "main_menu"
        );
        assert!(resolved.linker_only_sections().is_empty());
    }

    #[test]
    fn resolves_cart_overlay_ids_to_catalog_sections_without_using_lsf_order() {
        let catalog = overlay_catalog();
        let map = overlay_id_map(&catalog);
        let table = overlay_table(&[(32, 0), (96, 1)], OverlayProcessor::Arm9);

        let resolved = resolve_overlay_sources(&catalog, &map, &table)
            .expect("resolver símbolos para tabela sintética");
        assert_eq!(resolved.overlays().len(), 2);
        assert_eq!(resolved.linker_only_sections().len(), 0);
        assert_eq!(resolved.overlays()[0].table_entry().id, 32);
        assert_eq!(
            resolved.overlays()[0].source_section().linker_name(),
            "beta"
        );
        assert_eq!(resolved.overlays()[1].table_entry().id, 96);
        assert_eq!(
            resolved.overlays()[1].source_section().linker_name(),
            "alpha"
        );
    }

    #[test]
    fn keeps_linker_symbols_without_cart_entries_as_non_loadable_metadata() {
        let catalog = overlay_catalog();
        let map = overlay_id_map(&catalog);
        let table = overlay_table(&[(32, 0)], OverlayProcessor::Arm9);

        let resolved =
            resolve_overlay_sources(&catalog, &map, &table).expect("resolver tabela parcial");
        assert_eq!(resolved.overlays().len(), 1);
        assert_eq!(resolved.linker_only_sections().len(), 1);
        assert_eq!(resolved.linker_only_sections()[0].linker_name(), "alpha");
    }

    #[test]
    fn rejects_cart_overlay_ids_without_a_linker_symbol() {
        let catalog = overlay_catalog();
        let map = overlay_id_map(&catalog);
        let table = overlay_table(&[(112, 0)], OverlayProcessor::Arm9);

        assert!(matches!(
            resolve_overlay_sources(&catalog, &map, &table),
            Err(OverlaySourceResolutionError::MissingLinkerBinding { overlay_id: 112 })
        ));
    }

    #[test]
    fn rejects_overlay_id_maps_for_a_different_processor() {
        let catalog = overlay_catalog();
        let map = overlay_id_map(&catalog);
        let table = overlay_table(&[(32, 0)], OverlayProcessor::Arm7);

        assert!(matches!(
            resolve_overlay_sources(&catalog, &map, &table),
            Err(OverlaySourceResolutionError::ProcessorMismatch {
                table_processor: OverlayProcessor::Arm7,
                ..
            })
        ));
    }

    fn entry(flags: u8) -> NdsOverlayEntry {
        NdsOverlayEntry {
            id: 17,
            ram_address: 0x0200_1000,
            ram_size: 4,
            bss_size: 4,
            static_init_start: 0,
            static_init_end: 0,
            file_id: 3,
            compressed_size: 4,
            flags,
        }
    }
    fn prepared<'a>(
        bytes: &'a [u8],
        static_init_offsets: Option<std::ops::Range<u32>>,
        authentication_required: bool,
    ) -> PreparedOverlay<'a> {
        PreparedOverlay {
            processor: OverlayProcessor::Arm9,
            entry: entry(0),
            bytes,
            bss_offset: 4..8,
            static_init_offsets,
            authentication_required,
        }
    }

    #[test]
    fn maps_image_and_zeroed_bss_to_the_declared_guest_range() {
        let expected = [1_u8, 2, 3, 4, 0, 0, 0, 0];
        let mut backing = [0xAA_u8; 8];
        let mut memory = GuestMemoryMap::new();
        let binding = map_prepared_overlay(
            &mut memory,
            &mut backing,
            prepared(&expected, Some(0..4), false),
        )
        .expect("mapear overlay sintético");
        assert_eq!(binding.processor(), OverlayProcessor::Arm9);
        assert_eq!(binding.overlay_id(), 17);
        assert_eq!(binding.guest_range().start().get(), 0x0200_1000);
        assert_eq!(binding.guest_range().len(), 8);
        assert_eq!(binding.static_init_offsets(), Some(0..4));
        assert_eq!(binding.linker_name(), None);
        let mut observed = [0_u8; 8];
        memory
            .read(GuestAddress::new(0x0200_1000), &mut observed)
            .expect("ler imagem mapeada");
        assert_eq!(observed, expected);
        let returned = binding.unmap(&mut memory).expect("desmapear overlay");
        assert_eq!(returned, expected);
        assert_eq!(memory.region_count(), 0);
    }

    #[test]
    fn session_mapping_owns_overlay_bytes_until_binding_is_released() {
        let expected = [1_u8, 2, 3, 4, 0, 0, 0, 0];
        let mut session = GuestMemorySession::new(32, 16);
        let binding =
            map_prepared_overlay_in_session(&mut session, prepared(&expected, Some(0..4), false))
                .expect("mapear overlay na memória da sessão");

        assert_eq!(session.allocated_bytes(), expected.len());
        assert_eq!(session.region_count(), 1);
        let mut observed = [0_u8; 8];
        session
            .read(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0200_1000),
                &mut observed,
            )
            .expect("ler overlay residente");
        assert_eq!(observed, expected);

        let returned = binding
            .unmap_from_session(&mut session)
            .expect("liberar overlay da sessão");
        assert_eq!(returned, expected);
        assert_eq!(session.allocated_bytes(), 0);
        assert_eq!(session.region_count(), 0);
    }

    #[test]
    fn session_keeps_arm9_and_arm7_overlays_isolated_at_same_address() {
        let arm9_bytes = [1_u8, 2, 3, 4, 0, 0, 0, 0];
        let arm7_bytes = [5_u8, 6, 7, 8, 0, 0, 0, 0];
        let arm9 = prepared(&arm9_bytes, None, false);
        let mut arm7 = prepared(&arm7_bytes, None, false);
        arm7.processor = OverlayProcessor::Arm7;

        let mut session = GuestMemorySession::new(32, 16);
        let arm9_binding =
            map_prepared_overlay_in_session(&mut session, arm9).expect("mapear overlay ARM9");
        let arm7_binding =
            map_prepared_overlay_in_session(&mut session, arm7).expect("mapear overlay ARM7");

        assert_eq!(arm9_binding.guest_range(), arm7_binding.guest_range());
        assert_eq!(arm9_binding.region_id(), arm7_binding.region_id());
        assert_eq!(session.allocated_bytes(), 16);
        assert_eq!(session.region_count(), 2);

        let address = GuestAddress::new(0x0200_1000);
        let mut observed_arm9 = [0_u8; 8];
        let mut observed_arm7 = [0_u8; 8];
        session
            .read(GuestMemoryDomain::Arm9, address, &mut observed_arm9)
            .expect("ler overlay ARM9");
        session
            .read(GuestMemoryDomain::Arm7, address, &mut observed_arm7)
            .expect("ler overlay ARM7");
        assert_eq!(observed_arm9, arm9_bytes);
        assert_eq!(observed_arm7, arm7_bytes);

        let returned_arm7 = arm7_binding
            .unmap_from_session(&mut session)
            .expect("liberar overlay ARM7");
        assert_eq!(returned_arm7, arm7_bytes);
        assert_eq!(session.allocated_bytes(), 8);
        assert_eq!(session.region_count(), 1);

        let mut remaining_arm9 = [0_u8; 8];
        session
            .read(GuestMemoryDomain::Arm9, address, &mut remaining_arm9)
            .expect("ARM9 permanece residente após liberar ARM7");
        assert_eq!(remaining_arm9, arm9_bytes);
        assert!(matches!(
            session.read(GuestMemoryDomain::Arm7, address, &mut observed_arm7),
            Err(crate::guest_memory::GuestMemoryError::UnmappedRange { .. })
        ));

        let returned_arm9 = arm9_binding
            .unmap_from_session(&mut session)
            .expect("liberar overlay ARM9");
        assert_eq!(returned_arm9, arm9_bytes);
        assert_eq!(session.allocated_bytes(), 0);
        assert_eq!(session.region_count(), 0);
    }

    #[test]
    fn session_limits_reject_overlay_before_allocating_any_bytes() {
        let expected = [1_u8, 2, 3, 4, 0, 0, 0, 0];
        let mut session = GuestMemorySession::new(4, 4);
        assert!(matches!(
            map_prepared_overlay_in_session(&mut session, prepared(&expected, None, false),),
            Err(OverlayRuntimeError::GuestMemory(
                crate::guest_memory::GuestMemoryError::RegionTooLarge {
                    requested: 8,
                    maximum: 4
                }
            ))
        ));
        assert_eq!(session.allocated_bytes(), 0);
        assert_eq!(session.region_count(), 0);
    }

    #[test]
    fn authentication_flag_fails_closed_without_mutating_backing() {
        let flagged = entry(0x02);
        let prepared = PreparedOverlay {
            processor: OverlayProcessor::Arm9,
            entry: flagged,
            bytes: &[1, 2, 3, 4, 0, 0, 0, 0],
            bss_offset: 4..8,
            static_init_offsets: None,
            authentication_required: true,
        };
        let mut backing = [0xAA_u8; 8];
        {
            let mut memory = GuestMemoryMap::new();
            assert!(matches!(
                map_prepared_overlay(&mut memory, &mut backing, prepared),
                Err(OverlayRuntimeError::AuthenticationRequired {
                    processor: OverlayProcessor::Arm9,
                    overlay_id: 17
                })
            ));
            assert_eq!(memory.region_count(), 0);
        }
        assert_eq!(backing, [0xAA; 8]);
    }

    #[test]
    fn rejects_a_backing_with_the_wrong_size() {
        let mut backing = [0xAA_u8; 7];
        let mut memory = GuestMemoryMap::new();
        assert!(matches!(
            map_prepared_overlay(
                &mut memory,
                &mut backing,
                prepared(&[1, 2, 3, 4, 0, 0, 0, 0], None, false)
            ),
            Err(OverlayRuntimeError::BackingSizeMismatch {
                overlay_id: 17,
                expected: 8,
                actual: 7
            })
        ));
        assert_eq!(memory.region_count(), 0);
    }

    #[test]
    fn rejects_unaligned_or_out_of_image_static_init_ranges() {
        let mut backing = [0xAA_u8; 8];
        let mut memory = GuestMemoryMap::new();
        assert!(matches!(
            map_prepared_overlay(
                &mut memory,
                &mut backing,
                prepared(&[1, 2, 3, 4, 0, 0, 0, 0], Some(0..8), false)
            ),
            Err(OverlayRuntimeError::InvalidStaticInitRange { overlay_id: 17, .. })
        ));
        assert_eq!(memory.region_count(), 0);
    }

    #[test]
    fn rejects_a_nonzero_bss_region() {
        let mut backing = [0xAA_u8; 8];
        let mut memory = GuestMemoryMap::new();
        assert!(matches!(
            map_prepared_overlay(
                &mut memory,
                &mut backing,
                prepared(&[1, 2, 3, 4, 0, 1, 0, 0], None, false)
            ),
            Err(OverlayRuntimeError::NonZeroBss { overlay_id: 17 })
        ));
        assert_eq!(memory.region_count(), 0);
    }

    #[test]
    fn overlapping_guest_memory_does_not_modify_the_overlay_backing() {
        let mut existing = [0_u8; 4];
        let mut backing = [0xAA_u8; 8];
        {
            let mut memory = GuestMemoryMap::new();
            memory
                .map_region(GuestAddress::new(0x0200_1004), &mut existing)
                .expect("mapear região que sobrepõe o overlay");
            assert!(matches!(
                map_prepared_overlay(
                    &mut memory,
                    &mut backing,
                    prepared(&[1, 2, 3, 4, 0, 0, 0, 0], None, false)
                ),
                Err(OverlayRuntimeError::GuestMemory(
                    crate::guest_memory::GuestMemoryError::OverlappingRegions { .. }
                ))
            ));
            assert_eq!(memory.region_count(), 1);
        }
        assert_eq!(backing, [0xAA; 8]);
    }

    #[test]
    fn rejects_invalid_staged_length_before_mapping() {
        let mut backing = [0xAA_u8; 8];
        let mut memory = GuestMemoryMap::new();
        assert!(matches!(
            map_prepared_overlay(&mut memory, &mut backing, prepared(&[1, 2, 3], None, false)),
            Err(OverlayRuntimeError::StagedSizeMismatch {
                overlay_id: 17,
                expected: 8,
                actual: 3
            })
        ));
        assert_eq!(memory.region_count(), 0);
    }
}
