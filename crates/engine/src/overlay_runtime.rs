//! Mapeamento de overlays Nitro preparados para o espaço guest do Arkeon.
//!
//! Esta camada associa bytes de imagem + BSS a um endereço guest validado.
//! Ela não torna a região executável, não invoca inicializadores estáticos,
//! não implementa HMAC/AUTH e não declara o boot do jogo como funcional.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::ops::Range;

use arkeon_cartridge::{NdsOverlayEntry, NdsOverlayStagedImage, OverlayProcessor};

use crate::guest_memory::{
    GuestAddress, GuestAddressRange, GuestMemoryDomain, GuestMemoryError, GuestMemoryMap,
    GuestMemoryRegionId, GuestMemorySession,
};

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
    region_id: GuestMemoryRegionId,
    static_init_offsets: Option<Range<u32>>,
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
    /// Identidade opaca da região no mapa guest.
    #[must_use]
    pub const fn region_id(&self) -> GuestMemoryRegionId {
        self.region_id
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

struct PreparedOverlay<'a> {
    processor: OverlayProcessor,
    entry: NdsOverlayEntry,
    bytes: &'a [u8],
    bss_offset: Range<u32>,
    static_init_offsets: Option<Range<u32>>,
    authentication_required: bool,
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
    let prepared = PreparedOverlay {
        processor: staged.processor(),
        entry: *staged.entry(),
        bytes: staged.bytes(),
        bss_offset: staged.bss_offset(),
        static_init_offsets: staged.static_init_offsets(),
        authentication_required: staged.requires_authentication(),
    };
    map_prepared_overlay_in_session(memory, prepared)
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
        region_id,
        static_init_offsets: prepared.static_init_offsets,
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
        region_id,
        static_init_offsets: prepared.static_init_offsets,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        OverlayRuntimeError, PreparedOverlay, map_prepared_overlay, map_prepared_overlay_in_session,
    };
    use crate::guest_memory::{
        GuestAddress, GuestMemoryDomain, GuestMemoryMap, GuestMemorySession,
    };
    use arkeon_cartridge::{NdsOverlayEntry, OverlayProcessor};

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
        let arm9_binding = map_prepared_overlay_in_session(&mut session, arm9)
            .expect("mapear overlay ARM9");
        let arm7_binding = map_prepared_overlay_in_session(&mut session, arm7)
            .expect("mapear overlay ARM7");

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
