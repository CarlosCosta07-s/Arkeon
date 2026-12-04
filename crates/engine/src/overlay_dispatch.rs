//! Resolução de entradas de funções nativas para overlays residentes.
//!
//! Esta camada relaciona endereços de função do Nintendo DS a nomes de símbolos
//! produzidos pelo link nativo do host. Ela não chama os símbolos, não converte
//! endereços guest em ponteiros e não executa código ARM. O despacho/ABI real
//! permanece responsabilidade de uma camada posterior e tipada.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::{self, Display, Formatter};

use arkeon_cartridge::OverlayProcessor;
use arkeon_pokeplatinum::overlay_catalog::{OverlayIdMap, OverlaySourceCatalog};

use crate::guest_memory::GuestAddress;
use crate::overlay_runtime::{OverlayMemoryBinding, OverlayResidencyManager};

/// Estado de instrução codificado no bit menos significativo de um ponteiro DS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayInstructionSet {
    /// Código ARM, cujo endereço de entrada deve ser alinhado a quatro bytes.
    Arm,
    /// Código Thumb, cujo bit 0 do ponteiro wire é o marcador de estado.
    Thumb,
}

/// Endereço de entrada de função com o bit de estado separado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlayFunctionAddress {
    address: GuestAddress,
    instruction_set: OverlayInstructionSet,
}

impl OverlayFunctionAddress {
    /// Interpreta um ponteiro de função DS e separa o marcador ARM/Thumb.
    ///
    /// O bit 0 indica Thumb. Endereços ARM precisam de alinhamento a quatro
    /// bytes; endereços Thumb são normalizados para o endereço par da instrução.
    pub fn from_wire(raw_address: u32) -> Result<Self, OverlayFunctionRegistryError> {
        let instruction_set = if raw_address & 1 == 1 {
            OverlayInstructionSet::Thumb
        } else {
            OverlayInstructionSet::Arm
        };
        let address = raw_address & !1;
        let alignment_mask = match instruction_set {
            OverlayInstructionSet::Arm => 0b11,
            OverlayInstructionSet::Thumb => 0b1,
        };
        if address == 0 || address & alignment_mask != 0 {
            return Err(OverlayFunctionRegistryError::InvalidGuestFunctionAddress { raw_address });
        }

        Ok(Self {
            address: GuestAddress::new(address),
            instruction_set,
        })
    }

    /// Endereço guest sem o bit marcador de estado.
    #[must_use]
    pub const fn address(self) -> GuestAddress {
        self.address
    }

    /// Estado de instrução associado à entrada.
    #[must_use]
    pub const fn instruction_set(self) -> OverlayInstructionSet {
        self.instruction_set
    }

    /// Ponteiro wire reconstruído, incluindo o bit Thumb quando aplicável.
    #[must_use]
    pub const fn wire_value(self) -> u32 {
        match self.instruction_set {
            OverlayInstructionSet::Arm => self.address.get(),
            OverlayInstructionSet::Thumb => self.address.get() | 1,
        }
    }
}

/// Descrição de uma função compilada pelo host para um overlay específico.
///
/// host_symbol é o nome emitido pelo link nativo, não um ponteiro de função.
/// linker_name associa a entrada ao grupo de overlay ARM9 quando houver
/// catálogo simbólico; overlays sem esse catálogo podem usar None.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlayNativeFunction {
    processor: OverlayProcessor,
    overlay_id: u32,
    linker_name: Option<String>,
    entry: OverlayFunctionAddress,
    host_symbol: String,
}

impl OverlayNativeFunction {
    /// Cria uma associação explícita entre entrada guest e símbolo nativo.
    pub fn new(
        processor: OverlayProcessor,
        overlay_id: u32,
        linker_name: Option<&str>,
        guest_entry_wire: u32,
        host_symbol: &str,
    ) -> Result<Self, OverlayFunctionRegistryError> {
        if !is_identifier(host_symbol) {
            return Err(OverlayFunctionRegistryError::InvalidHostSymbol {
                symbol: host_symbol.to_owned(),
            });
        }
        if let Some(name) = linker_name
            && !is_identifier(name)
        {
            return Err(OverlayFunctionRegistryError::InvalidLinkerName {
                linker_name: name.to_owned(),
            });
        }

        Ok(Self {
            processor,
            overlay_id,
            linker_name: linker_name.map(str::to_owned),
            entry: OverlayFunctionAddress::from_wire(guest_entry_wire)?,
            host_symbol: host_symbol.to_owned(),
        })
    }

    /// Processador dono da entrada.
    #[must_use]
    pub const fn processor(&self) -> OverlayProcessor {
        self.processor
    }

    /// ID numérico do overlay.
    #[must_use]
    pub const fn overlay_id(&self) -> u32 {
        self.overlay_id
    }

    /// Nome de seção do linker, quando coberto por catálogo.
    #[must_use]
    pub fn linker_name(&self) -> Option<&str> {
        self.linker_name.as_deref()
    }

    /// Endereço e estado de instrução da função guest.
    #[must_use]
    pub const fn entry(&self) -> OverlayFunctionAddress {
        self.entry
    }

    /// Nome do símbolo esperado no executável nativo do host.
    #[must_use]
    pub fn host_symbol(&self) -> &str {
        &self.host_symbol
    }
}

/// Erros ao registrar ou resolver uma entrada nativa de overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverlayFunctionRegistryError {
    /// Endereço guest nulo ou desalinhado para o estado ARM/Thumb indicado.
    InvalidGuestFunctionAddress {
        /// Valor wire original.
        raw_address: u32,
    },
    /// Nome de símbolo do executável host não é um identificador C válido.
    InvalidHostSymbol {
        /// Nome recusado.
        symbol: String,
    },
    /// Nome de seção de linker não é um identificador válido.
    InvalidLinkerName {
        /// Nome recusado.
        linker_name: String,
    },
    /// Duas funções do mesmo overlay reivindicaram a mesma entrada guest.
    DuplicateGuestEntry {
        /// Processador dono.
        processor: OverlayProcessor,
        /// Overlay dono.
        overlay_id: u32,
        /// Endereço normalizado.
        address: u32,
    },
    /// Um nome do executável host foi atribuído a mais de uma função guest.
    DuplicateHostSymbol {
        /// Símbolo duplicado.
        host_symbol: String,
    },
    /// A lista não pôde reservar espaço para mais uma entrada.
    RegistryAllocationFailed {
        /// Quantidade de itens solicitada.
        requested: usize,
    },
    /// Nenhum overlay ocupa o endereço no processador consultado.
    NoResidentOverlay {
        /// Processador consultado.
        processor: OverlayProcessor,
        /// Endereço consultado, normalizado.
        address: u32,
    },
    /// O endereço está em BSS, não na imagem inicializada.
    AddressOutsideOverlayImage {
        /// Overlay que contém a região guest.
        overlay_id: u32,
        /// Endereço consultado.
        address: u32,
    },
    /// O overlay residente não tem entrada de função compilada para o endereço.
    NativeFunctionNotRegistered {
        /// Processador do código.
        processor: OverlayProcessor,
        /// Overlay residente.
        overlay_id: u32,
        /// Endereço de entrada.
        address: u32,
    },
    /// A identidade simbólica do registro não corresponde à identidade residente.
    LinkerIdentityMismatch {
        /// Processador do código.
        processor: OverlayProcessor,
        /// Overlay residente.
        overlay_id: u32,
    },
}

impl Display for OverlayFunctionRegistryError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidGuestFunctionAddress { raw_address } => write!(
                formatter,
                "endereço de função guest inválido ou desalinhado: {raw_address:#010x}"
            ),
            Self::InvalidHostSymbol { symbol } => {
                write!(formatter, "símbolo nativo do host inválido: {symbol}")
            }
            Self::InvalidLinkerName { linker_name } => {
                write!(formatter, "nome de seção de linker inválido: {linker_name}")
            }
            Self::DuplicateGuestEntry {
                processor,
                overlay_id,
                address,
            } => write!(
                formatter,
                "entrada guest duplicada em {processor} overlay #{overlay_id}: {address:#010x}"
            ),
            Self::DuplicateHostSymbol { host_symbol } => {
                write!(formatter, "símbolo nativo do host duplicado: {host_symbol}")
            }
            Self::RegistryAllocationFailed { requested } => write!(
                formatter,
                "não foi possível reservar espaço para {requested} associações nativas"
            ),
            Self::NoResidentOverlay { processor, address } => write!(
                formatter,
                "nenhum overlay {processor} residente no endereço {address:#010x}"
            ),
            Self::AddressOutsideOverlayImage {
                overlay_id,
                address,
            } => write!(
                formatter,
                "endereço {address:#010x} pertence ao BSS, não à imagem executável \
do overlay #{overlay_id}"
            ),
            Self::NativeFunctionNotRegistered {
                processor,
                overlay_id,
                address,
            } => write!(
                formatter,
                "função nativa não registrada em {processor} overlay #{overlay_id}: {address:#010x}"
            ),
            Self::LinkerIdentityMismatch {
                processor,
                overlay_id,
            } => write!(
                formatter,
                "identidade de linker não corresponde ao overlay {processor} #{overlay_id}"
            ),
        }
    }
}

impl Error for OverlayFunctionRegistryError {}

/// Registro das entradas de código compiladas nativamente para overlays.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct OverlayFunctionRegistry {
    functions: Vec<OverlayNativeFunction>,
}

impl OverlayFunctionRegistry {
    /// Cria um registro vazio.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            functions: Vec::new(),
        }
    }

    /// Quantidade de entradas registradas.
    #[must_use]
    pub fn len(&self) -> usize {
        self.functions.len()
    }

    /// Informa se o registro não contém entradas.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.functions.is_empty()
    }

    /// Todas as associações registradas, na ordem de importação.
    #[must_use]
    pub fn functions(&self) -> &[OverlayNativeFunction] {
        &self.functions
    }

    /// Adiciona uma associação validada, recusando colisões guest e host.
    pub fn register(
        &mut self,
        function: OverlayNativeFunction,
    ) -> Result<(), OverlayFunctionRegistryError> {
        if self.functions.iter().any(|existing| {
            existing.processor == function.processor
                && existing.overlay_id == function.overlay_id
                && existing.entry == function.entry
        }) {
            return Err(OverlayFunctionRegistryError::DuplicateGuestEntry {
                processor: function.processor,
                overlay_id: function.overlay_id,
                address: function.entry.address.get(),
            });
        }
        if self
            .functions
            .iter()
            .any(|existing| existing.host_symbol == function.host_symbol)
        {
            return Err(OverlayFunctionRegistryError::DuplicateHostSymbol {
                host_symbol: function.host_symbol,
            });
        }

        let requested = self.functions.len().saturating_add(1);
        self.functions
            .try_reserve(1)
            .map_err(|_| OverlayFunctionRegistryError::RegistryAllocationFailed { requested })?;
        self.functions.push(function);
        Ok(())
    }

    /// Resolve uma entrada guest para o símbolo nativo do overlay atualmente residente.
    ///
    /// A consulta considera processador, overlay atualmente residente, ID,
    /// endereço, estado ARM/Thumb e identidade de linker. Ela não executa o símbolo.
    pub fn resolve<'a>(
        &'a self,
        residency: &'a OverlayResidencyManager,
        processor: OverlayProcessor,
        guest_entry_wire: u32,
    ) -> Result<ResolvedOverlayFunction<'a>, OverlayFunctionRegistryError> {
        let entry = OverlayFunctionAddress::from_wire(guest_entry_wire)?;
        let address = entry.address();
        let resident = residency.resident_at(processor, address).ok_or(
            OverlayFunctionRegistryError::NoResidentOverlay {
                processor,
                address: address.get(),
            },
        )?;
        if !resident.contains_image_address(address) {
            return Err(OverlayFunctionRegistryError::AddressOutsideOverlayImage {
                overlay_id: resident.overlay_id(),
                address: address.get(),
            });
        }

        let function = self
            .functions
            .iter()
            .find(|function| {
                function.processor == processor
                    && function.overlay_id == resident.overlay_id()
                    && function.entry == entry
            })
            .ok_or(OverlayFunctionRegistryError::NativeFunctionNotRegistered {
                processor,
                overlay_id: resident.overlay_id(),
                address: address.get(),
            })?;

        if function.linker_name.as_deref() != resident.linker_name() {
            return Err(OverlayFunctionRegistryError::LinkerIdentityMismatch {
                processor,
                overlay_id: resident.overlay_id(),
            });
        }

        Ok(ResolvedOverlayFunction { function, resident })
    }
}

/// Resultado emprestado de uma resolução de função nativa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedOverlayFunction<'a> {
    function: &'a OverlayNativeFunction,
    resident: &'a OverlayMemoryBinding,
}

impl ResolvedOverlayFunction<'_> {
    /// Nome do símbolo que o link nativo deve fornecer.
    #[must_use]
    pub fn host_symbol(&self) -> &str {
        self.function.host_symbol()
    }

    /// Endereço guest original e estado ARM/Thumb.
    #[must_use]
    pub const fn entry(&self) -> OverlayFunctionAddress {
        self.function.entry()
    }

    /// Processador do alvo.
    #[must_use]
    pub const fn processor(&self) -> OverlayProcessor {
        self.function.processor()
    }

    /// ID do overlay que está efetivamente residente.
    #[must_use]
    pub const fn overlay_id(&self) -> u32 {
        self.resident.overlay_id()
    }

    /// Nome de linker associado ao overlay residente, quando disponível.
    #[must_use]
    pub fn linker_name(&self) -> Option<&str> {
        self.resident.linker_name()
    }

    /// Identificador opaco da região de memória residente.
    #[must_use]
    pub const fn region_id(&self) -> crate::guest_memory::GuestMemoryRegionId {
        self.resident.region_id()
    }
}

const MAX_FUNCTION_MANIFEST_BYTES: usize = 8 * 1024 * 1024;
const MAX_FUNCTION_MANIFEST_ENTRIES: usize = 131_072;

/// Falhas ao importar um manifesto de entradas de função nativa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverlayFunctionManifestError {
    /// O arquivo excedeu o limite defensivo de tamanho.
    ManifestTooLarge {
        /// Tamanho recebido em bytes.
        size: usize,
    },
    /// Cabeçalho ou versão de schema não reconhecida.
    UnsupportedHeader,
    /// Metadado ausente ou fora da posição definida.
    InvalidMetadata {
        /// Linha do metadado.
        line: usize,
        /// Chave esperada.
        expected: &'static str,
    },
    /// Repositório, revisão ou processador diverge do catálogo/mapa validado.
    ProvenanceMismatch {
        /// Campo que divergiu.
        field: &'static str,
    },
    /// Linha de função malformada ou com campo inválido.
    InvalidRecord {
        /// Linha que foi recusada.
        line: usize,
        /// Motivo da recusa.
        reason: &'static str,
    },
    /// ID não existe no mapa de IDs importado.
    OverlayIdNotMapped {
        /// Linha que foi recusada.
        line: usize,
        /// ID consultado.
        overlay_id: u32,
    },
    /// Nome LSF da linha não corresponde ao símbolo associado ao ID.
    LinkerNameMismatch {
        /// Linha que foi recusada.
        line: usize,
        /// ID consultado.
        overlay_id: u32,
        /// Nome exigido pelo mapa.
        expected: String,
        /// Nome recebido no manifesto.
        actual: String,
    },
    /// O manifesto excedeu a quantidade máxima de entradas.
    TooManyFunctions {
        /// Linha que ultrapassou o limite.
        line: usize,
        /// Limite configurado.
        limit: usize,
    },
    /// Um manifesto sem entradas não pode ser usado como registro válido.
    EmptyManifest,
    /// Uma associação violou as regras do registro de funções.
    Registry(OverlayFunctionRegistryError),
}

impl Display for OverlayFunctionManifestError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::ManifestTooLarge { size } => write!(
                formatter,
                "manifesto de funções excede o limite de tamanho: {size} bytes"
            ),
            Self::UnsupportedHeader => {
                formatter.write_str("cabeçalho ou versão de manifesto não suportada")
            }
            Self::InvalidMetadata { line, expected } => write!(
                formatter,
                "metadado inválido na linha {line}; esperado: {expected}"
            ),
            Self::ProvenanceMismatch { field } => write!(
                formatter,
                "proveniência do manifesto diverge do catálogo/mapa em {field}"
            ),
            Self::InvalidRecord { line, reason } => {
                write!(formatter, "manifesto de funções na linha {line}: {reason}")
            }
            Self::OverlayIdNotMapped { line, overlay_id } => write!(
                formatter,
                "manifesto de funções na linha {line}: ID de overlay #{overlay_id} não mapeado"
            ),
            Self::LinkerNameMismatch {
                line,
                overlay_id,
                expected,
                actual,
            } => write!(
                formatter,
                "manifesto de funções na linha {line}: ID #{overlay_id} pertence a {expected}, \
não a {actual}"
            ),
            Self::TooManyFunctions { line, limit } => write!(
                formatter,
                "manifesto de funções na linha {line}: limite de {limit} entradas excedido"
            ),
            Self::EmptyManifest => {
                formatter.write_str("manifesto de funções não contém nenhuma entrada")
            }
            Self::Registry(error) => Display::fmt(error, formatter),
        }
    }
}

impl Error for OverlayFunctionManifestError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Registry(error) => Some(error),
            _ => None,
        }
    }
}

/// Manifesto versionado de entradas ARM9 ligadas ao host.
///
/// O formato importa somente metadados: não carrega código, ponteiros host,
/// assinaturas de função ou instruções executáveis. Todas as entradas precisam
/// corresponder a um ID e a um nome LSF já validados pelo catálogo do jogo.
#[derive(Debug, PartialEq, Eq)]
pub struct OverlayFunctionManifest {
    upstream_repository: String,
    upstream_revision: String,
    processor: OverlayProcessor,
    registry: OverlayFunctionRegistry,
}

impl OverlayFunctionManifest {
    /// Analisa um manifesto TSV e confere sua proveniência e seus IDs.
    ///
    /// Formato:
    ///
    /// ARKEON_OVERLAY_FUNCTION_MANIFEST<TAB>1
    /// upstream<TAB>pret/pokeplatinum
    /// revision<TAB><revisão de 40 dígitos hexadecimais>
    /// processor<TAB>ARM9
    /// function<TAB><ID decimal><TAB><nome LSF><TAB><entrada wire hex><TAB><símbolo host>
    ///
    /// O campo de entrada deve conter exatamente oito dígitos hexadecimais,
    /// sem prefixo. O manifesto pode listar apenas funções já portadas; não é
    /// necessário declarar todas as seções do catálogo.
    pub fn parse(
        input: &str,
        catalog: &OverlaySourceCatalog,
        id_map: &OverlayIdMap,
    ) -> Result<Self, OverlayFunctionManifestError> {
        const HEADER: &str = "ARKEON_OVERLAY_FUNCTION_MANIFEST\t1";

        if input.len() > MAX_FUNCTION_MANIFEST_BYTES {
            return Err(OverlayFunctionManifestError::ManifestTooLarge { size: input.len() });
        }

        let lines: Vec<_> = input.lines().collect();
        if lines.first().copied() != Some(HEADER) {
            return Err(OverlayFunctionManifestError::UnsupportedHeader);
        }

        let upstream_repository = parse_function_manifest_metadata(&lines, 1, "upstream")?;
        let upstream_revision = parse_function_manifest_metadata(&lines, 2, "revision")?;
        let processor_name = parse_function_manifest_metadata(&lines, 3, "processor")?;

        if upstream_repository != catalog.upstream_repository()
            || upstream_repository != id_map.upstream_repository()
        {
            return Err(OverlayFunctionManifestError::ProvenanceMismatch { field: "upstream" });
        }
        if upstream_revision != catalog.upstream_revision()
            || upstream_revision != id_map.upstream_revision()
        {
            return Err(OverlayFunctionManifestError::ProvenanceMismatch { field: "revision" });
        }
        if processor_name != catalog.processor()
            || processor_name != id_map.processor()
            || processor_name != "ARM9"
        {
            return Err(OverlayFunctionManifestError::ProvenanceMismatch { field: "processor" });
        }

        let mut registry = OverlayFunctionRegistry::new();
        let mut function_count = 0_usize;

        for (line_index, line) in lines.iter().enumerate().skip(4) {
            let line_number = line_index + 1;
            if line.is_empty() {
                return Err(OverlayFunctionManifestError::InvalidRecord {
                    line: line_number,
                    reason: "linha vazia não permitida",
                });
            }

            let fields: Vec<_> = line.split('\t').collect();
            if fields.len() != 5 || fields[0] != "function" {
                return Err(OverlayFunctionManifestError::InvalidRecord {
                    line: line_number,
                    reason: "registro esperado: function, ID, nome LSF, entrada hex e símbolo host",
                });
            }
            if function_count >= MAX_FUNCTION_MANIFEST_ENTRIES {
                return Err(OverlayFunctionManifestError::TooManyFunctions {
                    line: line_number,
                    limit: MAX_FUNCTION_MANIFEST_ENTRIES,
                });
            }

            let id_text = fields[1];
            if id_text.is_empty() || !id_text.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(OverlayFunctionManifestError::InvalidRecord {
                    line: line_number,
                    reason: "ID do overlay deve ser decimal sem sinal",
                });
            }
            let overlay_id = id_text.parse::<u32>().map_err(|_| {
                OverlayFunctionManifestError::InvalidRecord {
                    line: line_number,
                    reason: "ID do overlay excede u32",
                }
            })?;

            let expected_linker_name = id_map.linker_name_for_id(overlay_id).ok_or(
                OverlayFunctionManifestError::OverlayIdNotMapped {
                    line: line_number,
                    overlay_id,
                },
            )?;
            let linker_name = fields[2];
            if linker_name != expected_linker_name
                || catalog.section_by_linker_name(linker_name).is_none()
            {
                return Err(OverlayFunctionManifestError::LinkerNameMismatch {
                    line: line_number,
                    overlay_id,
                    expected: expected_linker_name.to_owned(),
                    actual: linker_name.to_owned(),
                });
            }

            let entry_text = fields[3];
            if entry_text.len() != 8 || !entry_text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err(OverlayFunctionManifestError::InvalidRecord {
                    line: line_number,
                    reason: "entrada wire deve conter exatamente oito dígitos hexadecimais",
                });
            }
            let guest_entry_wire = u32::from_str_radix(entry_text, 16).map_err(|_| {
                OverlayFunctionManifestError::InvalidRecord {
                    line: line_number,
                    reason: "entrada wire hexadecimal inválida",
                }
            })?;

            let function = OverlayNativeFunction::new(
                OverlayProcessor::Arm9,
                overlay_id,
                Some(linker_name),
                guest_entry_wire,
                fields[4],
            )
            .map_err(OverlayFunctionManifestError::Registry)?;
            registry
                .register(function)
                .map_err(OverlayFunctionManifestError::Registry)?;
            function_count += 1;
        }

        if function_count == 0 {
            return Err(OverlayFunctionManifestError::EmptyManifest);
        }

        Ok(Self {
            upstream_repository: upstream_repository.to_owned(),
            upstream_revision: upstream_revision.to_owned(),
            processor: OverlayProcessor::Arm9,
            registry,
        })
    }

    /// Repositório de origem do manifesto.
    #[must_use]
    pub fn upstream_repository(&self) -> &str {
        &self.upstream_repository
    }

    /// Revisão de origem do manifesto.
    #[must_use]
    pub fn upstream_revision(&self) -> &str {
        &self.upstream_revision
    }

    /// Processador coberto pelo manifesto.
    #[must_use]
    pub const fn processor(&self) -> OverlayProcessor {
        self.processor
    }

    /// Quantidade de entradas de função importadas.
    #[must_use]
    pub fn function_count(&self) -> usize {
        self.registry.len()
    }

    /// Registro validado das entradas, ainda sem capacidade de invocação.
    #[must_use]
    pub const fn registry(&self) -> &OverlayFunctionRegistry {
        &self.registry
    }
}


const MAX_HOST_SYMBOL_INVENTORY_BYTES: usize = 16 * 1024 * 1024;
const MAX_HOST_SYMBOL_INVENTORY_ENTRIES: usize = 262_144;

/// Falhas ao interpretar a lista de símbolos POSIX produzida por nm/llvm-nm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverlayHostSymbolTableError {
    /// A saída do linker excedeu o limite defensivo de tamanho.
    InventoryTooLarge {
        /// Número de bytes recebido.
        size: usize,
    },
    /// Uma linha não corresponde ao formato POSIX esperado.
    InvalidRecord {
        /// Linha rejeitada.
        line: usize,
        /// Motivo da recusa.
        reason: &'static str,
    },
    /// Um símbolo aparece mais de uma vez na mesma saída.
    DuplicateSymbol {
        /// Linha da duplicidade.
        line: usize,
        /// Nome repetido.
        symbol: String,
    },
    /// A saída excedeu a quantidade máxima de símbolos permitida.
    TooManySymbols {
        /// Linha que ultrapassou o limite.
        line: usize,
        /// Limite configurado.
        limit: usize,
    },
}

impl Display for OverlayHostSymbolTableError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InventoryTooLarge { size } => write!(
                formatter,
                "inventário de símbolos do host excede o limite: {size} bytes"
            ),
            Self::InvalidRecord { line, reason } => {
                write!(formatter, "inventário de símbolos na linha {line}: {reason}")
            }
            Self::DuplicateSymbol { line, symbol } => write!(
                formatter,
                "inventário de símbolos na linha {line}: símbolo duplicado {symbol}"
            ),
            Self::TooManySymbols { line, limit } => write!(
                formatter,
                "inventário de símbolos na linha {line}: limite de {limit} símbolos excedido"
            ),
        }
    }
}

impl Error for OverlayHostSymbolTableError {}

/// Índice dos símbolos definidos no executável ou objeto nativo do host.
///
/// A entrada é o formato POSIX de nm/llvm-nm: nome, tipo, valor e tamanho opcional.
/// O inventário deve ser gerado apenas para um artefato do próprio build Arkeon,
/// usando --extern-only --defined-only --format=posix.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OverlayHostSymbolTable {
    symbol_kinds: BTreeMap<String, char>,
}

impl OverlayHostSymbolTable {
    /// Interpreta uma saída POSIX de nm/llvm-nm.
    ///
    /// Símbolos globais e locais são preservados pelo tipo retornado pelo
    /// utilitário. A validação posterior aceita somente tipo T, que denota
    /// símbolo definido na seção de código/texto. Símbolos de dados, absolutos
    /// ou indefinidos não satisfazem uma entrada de função nativa.
    pub fn parse_posix_nm(input: &str) -> Result<Self, OverlayHostSymbolTableError> {
        if input.len() > MAX_HOST_SYMBOL_INVENTORY_BYTES {
            return Err(OverlayHostSymbolTableError::InventoryTooLarge {
                size: input.len(),
            });
        }

        let mut symbol_kinds = BTreeMap::new();
        for (line_index, line) in input.lines().enumerate() {
            let line_number = line_index + 1;
            if line.trim().is_empty() {
                continue;
            }

            let fields: Vec<_> = line.split_whitespace().collect();
            if !(fields.len() == 3 || fields.len() == 4) {
                return Err(OverlayHostSymbolTableError::InvalidRecord {
                    line: line_number,
                    reason: "registro esperado: nome, tipo, valor e tamanho opcional",
                });
            }

            let name = fields[0];
            let kind = fields[1];
            if name.is_empty()
                || name.chars().any(char::is_control)
                || kind.len() != 1
                || !kind.as_bytes()[0].is_ascii_alphabetic()
            {
                return Err(OverlayHostSymbolTableError::InvalidRecord {
                    line: line_number,
                    reason: "nome ou tipo de símbolo inválido",
                });
            }

            if fields[2].is_empty()
                || !fields[2].bytes().all(|byte| byte.is_ascii_hexdigit())
            {
                return Err(OverlayHostSymbolTableError::InvalidRecord {
                    line: line_number,
                    reason: "valor do símbolo deve ser hexadecimal",
                });
            }
            if fields.len() == 4
                && (fields[3].is_empty()
                    || !fields[3].bytes().all(|byte| byte.is_ascii_hexdigit()))
            {
                return Err(OverlayHostSymbolTableError::InvalidRecord {
                    line: line_number,
                    reason: "tamanho do símbolo deve ser hexadecimal",
                });
            }

            if symbol_kinds.contains_key(name) {
                return Err(OverlayHostSymbolTableError::DuplicateSymbol {
                    line: line_number,
                    symbol: name.to_owned(),
                });
            }
            if symbol_kinds.len() >= MAX_HOST_SYMBOL_INVENTORY_ENTRIES {
                return Err(OverlayHostSymbolTableError::TooManySymbols {
                    line: line_number,
                    limit: MAX_HOST_SYMBOL_INVENTORY_ENTRIES,
                });
            }

            symbol_kinds.insert(name.to_owned(), kind.as_bytes()[0] as char);
        }

        Ok(Self { symbol_kinds })
    }

    /// Número de símbolos únicos encontrados.
    #[must_use]
    pub fn len(&self) -> usize {
        self.symbol_kinds.len()
    }

    /// Informa se o inventário não contém símbolos.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.symbol_kinds.is_empty()
    }

    /// Retorna o tipo POSIX registrado para um nome exato.
    #[must_use]
    pub fn symbol_kind(&self, name: &str) -> Option<char> {
        self.symbol_kinds.get(name).copied()
    }
}

/// Falha ao comparar as entradas do manifesto com os símbolos do host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverlayFunctionSymbolValidationError {
    /// O manifesto referencia um símbolo ausente no artefato host.
    MissingHostSymbol {
        /// Nome esperado pelo manifesto.
        host_symbol: String,
    },
    /// O símbolo existe, mas não é uma definição de código/texto global.
    HostSymbolIsNotText {
        /// Nome encontrado.
        host_symbol: String,
        /// Tipo informado por nm/llvm-nm.
        actual_kind: char,
    },
}

impl Display for OverlayFunctionSymbolValidationError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingHostSymbol { host_symbol } => write!(
                formatter,
                "símbolo nativo não encontrado no artefato host: {host_symbol}"
            ),
            Self::HostSymbolIsNotText {
                host_symbol,
                actual_kind,
            } => write!(
                formatter,
                "símbolo nativo {host_symbol} não é código/texto (tipo nm: {actual_kind})"
            ),
        }
    }
}

impl Error for OverlayFunctionSymbolValidationError {}

/// Relatório da verificação estática dos símbolos do host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlayFunctionSymbolValidation {
    function_count: usize,
}

impl OverlayFunctionSymbolValidation {
    /// Quantidade de associações do manifesto confirmadas no inventário host.
    #[must_use]
    pub const fn function_count(self) -> usize {
        self.function_count
    }
}

impl OverlayFunctionManifest {
    /// Confere se cada símbolo do manifesto existe como função global no host.
    ///
    /// A verificação exige o tipo POSIX T. Ela prova presença em código/texto,
    /// mas não verifica a assinatura, convenção de chamada, layout de dados ou
    /// compatibilidade semântica da função.
    pub fn verify_host_symbols(
        &self,
        symbols: &OverlayHostSymbolTable,
    ) -> Result<OverlayFunctionSymbolValidation, OverlayFunctionSymbolValidationError> {
        for function in self.registry.functions() {
            let host_symbol = function.host_symbol();
            let actual_kind = symbols.symbol_kind(host_symbol).ok_or_else(|| {
                OverlayFunctionSymbolValidationError::MissingHostSymbol {
                    host_symbol: host_symbol.to_owned(),
                }
            })?;
            if actual_kind != 'T' {
                return Err(OverlayFunctionSymbolValidationError::HostSymbolIsNotText {
                    host_symbol: host_symbol.to_owned(),
                    actual_kind,
                });
            }
        }

        Ok(OverlayFunctionSymbolValidation {
            function_count: self.registry.len(),
        })
    }
}


fn parse_function_manifest_metadata<'a>(
    lines: &[&'a str],
    index: usize,
    expected: &'static str,
) -> Result<&'a str, OverlayFunctionManifestError> {
    let line = lines
        .get(index)
        .ok_or(OverlayFunctionManifestError::InvalidMetadata {
            line: index + 1,
            expected,
        })?;
    let fields: Vec<_> = line.split('\t').collect();
    if fields.len() != 2 || fields[0] != expected || fields[1].is_empty() {
        return Err(OverlayFunctionManifestError::InvalidMetadata {
            line: index + 1,
            expected,
        });
    }
    Ok(fields[1])
}

fn is_identifier(value: &str) -> bool {
    let mut bytes = value.bytes();
    matches!(bytes.next(), Some(b'A'..=b'Z' | b'a'..=b'z' | b'_'))
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

#[cfg(test)]
mod manifest_tests {
    use super::{
        OverlayFunctionManifest, OverlayFunctionManifestError, OverlayFunctionRegistryError,
        OverlayInstructionSet,
    };
    use arkeon_pokeplatinum::overlay_catalog::{OverlayIdMap, OverlaySourceCatalog};

    fn synthetic_catalog_and_map() -> (OverlaySourceCatalog, OverlayIdMap) {
        let catalog = OverlaySourceCatalog::parse(
            "ARKEON_OVERLAY_SOURCE_CATALOG\t1\n\
             upstream\tpret/pokeplatinum\n\
             revision\t0000000000000000000000000000000000000000\n\
             processor\tARM9\n\
             section\t0\talpha\t0\n\
             section\t1\tbeta\t0",
        )
        .expect("catálogo sintético válido");
        let id_map = OverlayIdMap::parse(
            "ARKEON_OVERLAY_ID_MAP\t1\n\
             upstream\tpret/pokeplatinum\n\
             revision\t0000000000000000000000000000000000000000\n\
             processor\tARM9\n\
             binding\t42\talpha\n\
             binding\t79\tbeta",
            &catalog,
        )
        .expect("mapa de IDs sintético válido");
        (catalog, id_map)
    }

    fn manifest(records: &str) -> String {
        format!(
            "ARKEON_OVERLAY_FUNCTION_MANIFEST\t1\n\
             upstream\tpret/pokeplatinum\n\
             revision\t0000000000000000000000000000000000000000\n\
             processor\tARM9\n\
             {records}"
        )
    }

    #[test]
    fn imports_only_functions_bound_to_validated_ids_and_symbols() {
        let (catalog, id_map) = synthetic_catalog_and_map();
        let input = manifest(
            "function\t42\talpha\t02001001\tarkeon_overlay_alpha_init\n\
             function\t79\tbeta\t02002000\tarkeon_overlay_beta_init",
        );

        let parsed = OverlayFunctionManifest::parse(&input, &catalog, &id_map)
            .expect("manifesto sintético válido");

        assert_eq!(parsed.upstream_repository(), "pret/pokeplatinum");
        assert_eq!(
            parsed.upstream_revision(),
            "0000000000000000000000000000000000000000"
        );
        assert_eq!(parsed.processor().to_string(), "ARM9");
        assert_eq!(parsed.function_count(), 2);
        assert_eq!(
            parsed.registry().functions()[0].entry().wire_value(),
            0x0200_1001
        );
        assert_eq!(
            parsed.registry().functions()[1].host_symbol(),
            "arkeon_overlay_beta_init"
        );
    }

    #[test]
    fn preserves_instruction_set_as_part_of_guest_entry_identity() {
        let (catalog, id_map) = synthetic_catalog_and_map();
        let input = manifest(concat!(
            "function\t42\talpha\t02001000\tarkeon_overlay_alpha_arm\n",
            "function\t42\talpha\t02001001\tarkeon_overlay_alpha_thumb",
        ));

        let parsed = OverlayFunctionManifest::parse(&input, &catalog, &id_map)
            .expect("entradas ARM e Thumb distintas");

        assert_eq!(parsed.function_count(), 2);
        assert_eq!(
            parsed.registry().functions()[0].entry().instruction_set(),
            OverlayInstructionSet::Arm
        );
        assert_eq!(
            parsed.registry().functions()[1].entry().instruction_set(),
            OverlayInstructionSet::Thumb
        );
        assert_eq!(
            parsed.registry().functions()[0].entry().address(),
            parsed.registry().functions()[1].entry().address()
        );
    }

    #[test]
    fn rejects_function_rows_with_unknown_ids_or_wrong_linker_names() {
        let (catalog, id_map) = synthetic_catalog_and_map();
        let unknown_id = manifest("function\t99\talpha\t02001001\tarkeon_overlay_alpha_init");
        assert!(matches!(
            OverlayFunctionManifest::parse(&unknown_id, &catalog, &id_map),
            Err(OverlayFunctionManifestError::OverlayIdNotMapped { overlay_id: 99, .. })
        ));

        let wrong_name = manifest("function\t42\tbeta\t02001001\tarkeon_overlay_alpha_init");
        assert!(matches!(
            OverlayFunctionManifest::parse(&wrong_name, &catalog, &id_map),
            Err(OverlayFunctionManifestError::LinkerNameMismatch { overlay_id: 42, .. })
        ));
    }

    #[test]
    fn rejects_duplicate_guest_entries_and_duplicate_host_symbols() {
        let (catalog, id_map) = synthetic_catalog_and_map();
        let duplicate_guest = manifest(
            "function\t42\talpha\t02001001\tarkeon_overlay_alpha_init\n\
             function\t42\talpha\t02001001\tarkeon_overlay_alpha_other",
        );
        assert!(matches!(
            OverlayFunctionManifest::parse(&duplicate_guest, &catalog, &id_map),
            Err(OverlayFunctionManifestError::Registry(
                OverlayFunctionRegistryError::DuplicateGuestEntry { .. }
            ))
        ));

        let duplicate_host = manifest(
            "function\t42\talpha\t02001001\tarkeon_overlay_shared\n\
             function\t79\tbeta\t02002000\tarkeon_overlay_shared",
        );
        assert!(matches!(
            OverlayFunctionManifest::parse(&duplicate_host, &catalog, &id_map),
            Err(OverlayFunctionManifestError::Registry(
                OverlayFunctionRegistryError::DuplicateHostSymbol { .. }
            ))
        ));
    }

    #[test]
    fn rejects_invalid_addresses_and_noncanonical_rows() {
        let (catalog, id_map) = synthetic_catalog_and_map();
        let misaligned = manifest("function\t42\talpha\t02001002\tarkeon_overlay_alpha_init");
        assert!(matches!(
            OverlayFunctionManifest::parse(&misaligned, &catalog, &id_map),
            Err(OverlayFunctionManifestError::Registry(
                OverlayFunctionRegistryError::InvalidGuestFunctionAddress { .. }
            ))
        ));

        let short_address = manifest("function\t42\talpha\t201001\tarkeon_overlay_alpha_init");
        assert!(matches!(
            OverlayFunctionManifest::parse(&short_address, &catalog, &id_map),
            Err(OverlayFunctionManifestError::InvalidRecord { .. })
        ));

        let extra_column =
            manifest("function\t42\talpha\t02001001\tarkeon_overlay_alpha_init\textra");
        assert!(matches!(
            OverlayFunctionManifest::parse(&extra_column, &catalog, &id_map),
            Err(OverlayFunctionManifestError::InvalidRecord { .. })
        ));
    }

    #[test]
    fn verifies_manifest_symbols_against_posix_nm_text_symbols() {
        let (catalog, id_map) = synthetic_catalog_and_map();
        let input = manifest(
            "function\t42\talpha\t02001001\tarkeon_overlay_alpha_init\n\
             function\t79\tbeta\t02002000\tarkeon_overlay_beta_init",
        );
        let parsed = OverlayFunctionManifest::parse(&input, &catalog, &id_map)
            .expect("manifesto sintético válido");
        let symbols = super::OverlayHostSymbolTable::parse_posix_nm(
            "arkeon_overlay_alpha_init T 0000000000001010 0000000000000020\n\
             arkeon_overlay_beta_init T 0000000000002050 0000000000000018\n\
             some_global_data B 0000000000004000 0000000000000008",
        )
        .expect("inventário nm sintético válido");

        let report = parsed
            .verify_host_symbols(&symbols)
            .expect("todos os símbolos do manifesto são funções host");

        assert_eq!(symbols.len(), 3);
        assert_eq!(symbols.symbol_kind("some_global_data"), Some('B'));
        assert_eq!(report.function_count(), 2);
    }

    #[test]
    fn rejects_missing_or_non_text_host_symbols() {
        let (catalog, id_map) = synthetic_catalog_and_map();
        let input = manifest("function\t42\talpha\t02001001\tarkeon_overlay_alpha_init");
        let parsed = OverlayFunctionManifest::parse(&input, &catalog, &id_map)
            .expect("manifesto sintético válido");

        let missing = super::OverlayHostSymbolTable::parse_posix_nm(
            "some_other_function T 0000000000001010 0000000000000020",
        )
        .expect("inventário sem a função");
        assert!(matches!(
            parsed.verify_host_symbols(&missing),
            Err(super::OverlayFunctionSymbolValidationError::MissingHostSymbol {
                host_symbol
            }) if host_symbol == "arkeon_overlay_alpha_init"
        ));

        let data_symbol = super::OverlayHostSymbolTable::parse_posix_nm(
            "arkeon_overlay_alpha_init B 0000000000001010 0000000000000020",
        )
        .expect("inventário com símbolo de dados");
        assert!(matches!(
            parsed.verify_host_symbols(&data_symbol),
            Err(super::OverlayFunctionSymbolValidationError::HostSymbolIsNotText {
                actual_kind: 'B',
                ..
            })
        ));
    }

    #[test]
    fn rejects_duplicate_or_malformed_posix_nm_records() {
        let duplicate = super::OverlayHostSymbolTable::parse_posix_nm(
            "arkeon_overlay_alpha_init T 00001000 20\n\
             arkeon_overlay_alpha_init T 00002000 20",
        );
        assert!(matches!(
            duplicate,
            Err(super::OverlayHostSymbolTableError::DuplicateSymbol { .. })
        ));

        let malformed = super::OverlayHostSymbolTable::parse_posix_nm(
            "arkeon_overlay_alpha_init T not-hex 20",
        );
        assert!(matches!(
            malformed,
            Err(super::OverlayHostSymbolTableError::InvalidRecord { .. })
        ));
    }

    #[test]
    fn rejects_wrong_provenance_and_empty_manifests() {
        let (catalog, id_map) = synthetic_catalog_and_map();
        let wrong_revision = manifest("function\t42\talpha\t02001001\tarkeon_overlay_alpha_init")
            .replace(
                "0000000000000000000000000000000000000000",
                "1111111111111111111111111111111111111111",
            );
        assert!(matches!(
            OverlayFunctionManifest::parse(&wrong_revision, &catalog, &id_map),
            Err(OverlayFunctionManifestError::ProvenanceMismatch { field: "revision" })
        ));

        let empty = manifest("");
        assert!(matches!(
            OverlayFunctionManifest::parse(&empty, &catalog, &id_map),
            Err(OverlayFunctionManifestError::EmptyManifest)
        ));
    }
}
