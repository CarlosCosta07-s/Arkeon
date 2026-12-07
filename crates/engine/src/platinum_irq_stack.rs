//! Stack checker IRQ ARM9 para o layout DTCM específico de Platinum.
//!
//! A implementação segue `OS_SetIrqStackChecker` e `OS_GetIrqStackStatus`
//! do NitroSDK fixado. Os marcadores são escritos no DTCM guest da sessão,
//! nunca em ponteiros ou pilhas do processo host.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemoryError, GuestMemorySession};

/// Marcador NitroSDK escrito no limite inferior da pilha IRQ ARM9.
pub const PLATINUM_IRQ_STACK_BOTTOM_MAGIC: u32 = 0xFDDB_597D;
/// Marcador NitroSDK escrito no topo da pilha IRQ ARM9.
pub const PLATINUM_IRQ_STACK_TOP_MAGIC: u32 = 0x7BF9_DD5B;

/// Resultado de `OS_GetIrqStackStatus` para a pilha IRQ ARM9.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum PlatinumIrqStackStatus {
    /// Os dois marcadores originais permanecem intactos.
    NoError = 0,
    /// O marcador do topo foi sobrescrito.
    Overflow = 1,
    /// O marcador da base foi sobrescrito.
    Underflow = 3,
}

/// Falhas ao inicializar ou consultar os marcadores IRQ no DTCM guest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatinumIrqStackError {
    /// Uma leitura ou escrita da memória guest falhou.
    GuestMemory(GuestMemoryError),
    /// A escrita do marcador superior falhou e o rollback da base também.
    RollbackFailed {
        /// Falha ao escrever o marcador superior.
        write_error: GuestMemoryError,
        /// Falha ao restaurar o valor anterior do marcador inferior.
        rollback_error: GuestMemoryError,
    },
}

impl Display for PlatinumIrqStackError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::GuestMemory(error) => {
                write!(formatter, "memória DTCM do stack IRQ: {error}")
            }
            Self::RollbackFailed {
                write_error,
                rollback_error,
            } => write!(
                formatter,
                "falha ao gravar o marcador IRQ ({write_error}) e ao reverter a base ({rollback_error})"
            ),
        }
    }
}

impl Error for PlatinumIrqStackError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::GuestMemory(error) => Some(error),
            Self::RollbackFailed { write_error, .. } => Some(write_error),
        }
    }
}

/// Escreve os marcadores nos endereços exatos definidos pelo NitroSDK ARM9.
///
/// `OSi_IRQ_STACK_TOP = HW_DTCM_SVC_STACK - SDK_IRQ_STACKSIZE` e
/// `OSi_IRQ_STACK_BOTTOM = HW_DTCM_SVC_STACK`. No Platinum SDK_4M/SDK_TS,
/// o linker usa pilha IRQ de `0x800` bytes. O Nitro grava primeiro a palavra
/// na base menos quatro bytes e, em seguida, a palavra no topo.
///
/// A função preserva o valor anterior da base se a segunda escrita falhar.
pub fn initialize_platinum_irq_stack_checker(
    session: &mut GuestMemorySession,
) -> Result<(), PlatinumIrqStackError> {
    let bottom_address = GuestAddress::new(
        arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_END - std::mem::size_of::<u32>() as u32,
    );
    let top_address = GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_START);

    let previous_bottom = session
        .read_u32_le(GuestMemoryDomain::Arm9, bottom_address)
        .map_err(PlatinumIrqStackError::GuestMemory)?;
    // Confirma também que o endereço superior está mapeado antes de modificar a base.
    let _previous_top = session
        .read_u32_le(GuestMemoryDomain::Arm9, top_address)
        .map_err(PlatinumIrqStackError::GuestMemory)?;

    session
        .write_u32_le(
            GuestMemoryDomain::Arm9,
            bottom_address,
            PLATINUM_IRQ_STACK_BOTTOM_MAGIC,
        )
        .map_err(PlatinumIrqStackError::GuestMemory)?;

    if let Err(write_error) = session.write_u32_le(
        GuestMemoryDomain::Arm9,
        top_address,
        PLATINUM_IRQ_STACK_TOP_MAGIC,
    ) {
        return match session.write_u32_le(
            GuestMemoryDomain::Arm9,
            bottom_address,
            previous_bottom,
        ) {
            Ok(()) => Err(PlatinumIrqStackError::GuestMemory(write_error)),
            Err(rollback_error) => Err(PlatinumIrqStackError::RollbackFailed {
                write_error,
                rollback_error,
            }),
        };
    }

    Ok(())
}

/// Consulta os marcadores conforme a ordem de prioridade do NitroSDK.
///
/// O Nitro verifica primeiro o topo (overflow) e somente depois a base
/// (underflow). O warning offset permanece desabilitado, como no estado
/// inicial estático `OSi_IrqStackWarningOffset = 0`.
pub fn platinum_irq_stack_status(
    session: &GuestMemorySession,
) -> Result<PlatinumIrqStackStatus, PlatinumIrqStackError> {
    let top_address = GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_START);
    let bottom_address = GuestAddress::new(
        arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_END - std::mem::size_of::<u32>() as u32,
    );

    let top = session
        .read_u32_le(GuestMemoryDomain::Arm9, top_address)
        .map_err(PlatinumIrqStackError::GuestMemory)?;
    if top != PLATINUM_IRQ_STACK_TOP_MAGIC {
        return Ok(PlatinumIrqStackStatus::Overflow);
    }

    let bottom = session
        .read_u32_le(GuestMemoryDomain::Arm9, bottom_address)
        .map_err(PlatinumIrqStackError::GuestMemory)?;
    if bottom != PLATINUM_IRQ_STACK_BOTTOM_MAGIC {
        return Ok(PlatinumIrqStackStatus::Underflow);
    }

    Ok(PlatinumIrqStackStatus::NoError)
}

#[cfg(test)]
mod tests {
    use super::{
        PLATINUM_IRQ_STACK_BOTTOM_MAGIC, PLATINUM_IRQ_STACK_TOP_MAGIC,
        PlatinumIrqStackStatus, initialize_platinum_irq_stack_checker, platinum_irq_stack_status,
    };
    use crate::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};

    fn session_with_dtcm() -> GuestMemorySession {
        let size = arkeon_cartridge::PLATINUM_SDK_TS_DTCM_SIZE as usize;
        let mut session = GuestMemorySession::new(size, size);
        session
            .allocate_region(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_DTCM_BASE),
                size,
            )
            .expect("mapear DTCM de 16 KiB");
        session
    }

    #[test]
    fn initializes_nitro_markers_at_the_exact_platinum_irq_stack_addresses() {
        let mut session = session_with_dtcm();
        initialize_platinum_irq_stack_checker(&mut session).expect("gravar marcadores IRQ");

        assert_eq!(
            session.read_u32_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_START)
            ),
            Ok(PLATINUM_IRQ_STACK_TOP_MAGIC)
        );
        assert_eq!(
            session.read_u32_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(
                    arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_END - 4
                )
            ),
            Ok(PLATINUM_IRQ_STACK_BOTTOM_MAGIC)
        );
        assert_eq!(
            platinum_irq_stack_status(&session),
            Ok(PlatinumIrqStackStatus::NoError)
        );
    }

    #[test]
    fn status_checks_top_before_bottom_like_the_nitro_sdk() {
        let mut session = session_with_dtcm();
        initialize_platinum_irq_stack_checker(&mut session).expect("gravar marcadores IRQ");

        session
            .write_u32_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_START),
                0,
            )
            .expect("corromper marcador de topo");
        session
            .write_u32_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_END - 4),
                0,
            )
            .expect("corromper marcador de base");
        assert_eq!(
            platinum_irq_stack_status(&session),
            Ok(PlatinumIrqStackStatus::Overflow)
        );
    }

    #[test]
    fn detects_irq_stack_underflow_when_only_the_bottom_marker_changes() {
        let mut session = session_with_dtcm();
        initialize_platinum_irq_stack_checker(&mut session).expect("gravar marcadores IRQ");
        session
            .write_u32_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_END - 4),
                0,
            )
            .expect("corromper marcador inferior");

        assert_eq!(
            platinum_irq_stack_status(&session),
            Ok(PlatinumIrqStackStatus::Underflow)
        );
    }
}
