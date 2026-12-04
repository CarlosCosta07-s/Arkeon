//! Resolução de entradas de funções nativas para overlays residentes.
//!
//! Esta camada relaciona endereços de função do Nintendo DS a nomes de símbolos
//! produzidos pelo link nativo do host. Ela não chama os símbolos, não converte
//! endereços guest em ponteiros e não executa código ARM. O despacho/ABI real
//! permanece responsabilidade de uma camada posterior e tipada.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use arkeon_cartridge::OverlayProcessor;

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
            return Err(OverlayFunctionRegistryError::InvalidGuestFunctionAddress {
                raw_address,
            });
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
        if let Some(name) = linker_name {
            if !is_identifier(name) {
                return Err(OverlayFunctionRegistryError::InvalidLinkerName {
                    linker_name: name.to_owned(),
                });
            }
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
                "endereço {address:#010x} pertence ao BSS, não à imagem executável do overlay #{overlay_id}"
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

    /// Adiciona uma associação validada, recusando colisões guest e host.
    pub fn register(
        &mut self,
        function: OverlayNativeFunction,
    ) -> Result<(), OverlayFunctionRegistryError> {
        if self.functions.iter().any(|existing| {
            existing.processor == function.processor
                && existing.overlay_id == function.overlay_id
                && existing.entry.address == function.entry.address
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
        let resident = residency
            .resident_at(processor, address)
            .ok_or(OverlayFunctionRegistryError::NoResidentOverlay {
                processor,
                address: address.get(),
            })?;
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

fn is_identifier(value: &str) -> bool {
    let mut bytes = value.bytes();
    matches!(bytes.next(), Some(b'A'..=b'Z' | b'a'..=b'z' | b'_'))
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}
