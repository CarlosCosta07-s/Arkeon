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
/// Marcador NitroSDK usado para detectar aproximação do limite superior da pilha IRQ.
pub const PLATINUM_IRQ_STACK_WARNING_MAGIC: u32 = 0x597D_FBD9;

/// Resultado de `OS_GetIrqStackStatus` para a pilha IRQ ARM9.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum PlatinumIrqStackStatus {
    /// Os dois marcadores originais permanecem intactos.
    NoError = 0,
    /// O marcador do topo foi sobrescrito.
    Overflow = 1,
    /// O marcador intermediário de aviso foi sobrescrito.
    AboutToOverflow = 2,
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
    /// O SDK não permite configurar zero como deslocamento de aviso.
    WarningOffsetZero,
    /// O deslocamento precisa ser alinhado a quatro bytes.
    WarningOffsetUnaligned(u32),
    /// O deslocamento precisa ficar dentro da pilha IRQ de Platinum.
    WarningOffsetOutOfRange {
        /// Deslocamento solicitado em bytes a partir do topo da pilha IRQ.
        offset: u32,
        /// Tamanho total da pilha IRQ de Platinum em bytes.
        stack_size: u32,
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
            Self::WarningOffsetZero => {
                formatter.write_str("o deslocamento de aviso da pilha IRQ não pode ser zero")
            }
            Self::WarningOffsetUnaligned(offset) => write!(
                formatter,
                "o deslocamento de aviso da pilha IRQ precisa ser alinhado a 4 bytes: {offset:#x}"
            ),
            Self::WarningOffsetOutOfRange { offset, stack_size } => write!(
                formatter,
                "o deslocamento de aviso {offset:#x} excede a pilha IRQ de {stack_size:#x} bytes"
            ),
        }
    }
}

impl Error for PlatinumIrqStackError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::GuestMemory(error) => Some(error),
            Self::RollbackFailed { write_error, .. } => Some(write_error),
            Self::WarningOffsetZero
            | Self::WarningOffsetUnaligned(_)
            | Self::WarningOffsetOutOfRange { .. } => None,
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
        let rollback =
            session.write_u32_le(GuestMemoryDomain::Arm9, bottom_address, previous_bottom);
        return match rollback {
            Ok(()) => Err(PlatinumIrqStackError::GuestMemory(write_error)),
            Err(rollback_error) => Err(PlatinumIrqStackError::RollbackFailed {
                write_error,
                rollback_error,
            }),
        };
    }

    Ok(())
}

/// Configura o marcador intermediário usado por
/// `OS_SetIrqStackWarningOffset`, mantendo o deslocamento isolado nesta sessão.
///
/// O contrato Nitro exige offset não zero, alinhamento de quatro bytes e valor
/// estritamente menor que o tamanho da pilha IRQ. O estado da sessão só muda
/// depois que a gravação do marcador no DTCM guest for concluída.
pub fn set_platinum_irq_stack_warning_offset(
    session: &mut GuestMemorySession,
    offset: u32,
) -> Result<(), PlatinumIrqStackError> {
    let stack_size = arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_END
        - arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_START;

    if offset == 0 {
        return Err(PlatinumIrqStackError::WarningOffsetZero);
    }
    if offset & 3 != 0 {
        return Err(PlatinumIrqStackError::WarningOffsetUnaligned(offset));
    }
    if offset >= stack_size {
        return Err(PlatinumIrqStackError::WarningOffsetOutOfRange { offset, stack_size });
    }

    let warning_address =
        GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_START + offset);
    session
        .write_u32_le(
            GuestMemoryDomain::Arm9,
            warning_address,
            PLATINUM_IRQ_STACK_WARNING_MAGIC,
        )
        .map_err(PlatinumIrqStackError::GuestMemory)?;
    session.set_irq_stack_warning_offset(offset);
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

    let warning_offset = session.irq_stack_warning_offset();
    if warning_offset != 0 {
        let warning_address =
            GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_START + warning_offset);
        let warning = session
            .read_u32_le(GuestMemoryDomain::Arm9, warning_address)
            .map_err(PlatinumIrqStackError::GuestMemory)?;
        if warning != PLATINUM_IRQ_STACK_WARNING_MAGIC {
            return Ok(PlatinumIrqStackStatus::AboutToOverflow);
        }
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
        PLATINUM_IRQ_STACK_WARNING_MAGIC, PlatinumIrqStackError, PlatinumIrqStackStatus,
        initialize_platinum_irq_stack_checker, platinum_irq_stack_status,
        set_platinum_irq_stack_warning_offset,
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
                GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_END - 4)
            ),
            Ok(PLATINUM_IRQ_STACK_BOTTOM_MAGIC)
        );
        assert_eq!(
            platinum_irq_stack_status(&session),
            Ok(PlatinumIrqStackStatus::NoError)
        );
    }

    #[test]
    fn warning_marker_reports_about_to_overflow() {
        let mut session = session_with_dtcm();
        initialize_platinum_irq_stack_checker(&mut session).expect("gravar marcadores IRQ");
        let offset = 0x100;
        set_platinum_irq_stack_warning_offset(&mut session, offset)
            .expect("configurar marcador de aviso");
        let warning_address =
            GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_START + offset);
        assert_eq!(
            session.read_u32_le(GuestMemoryDomain::Arm9, warning_address),
            Ok(PLATINUM_IRQ_STACK_WARNING_MAGIC)
        );
        assert_eq!(
            platinum_irq_stack_status(&session),
            Ok(PlatinumIrqStackStatus::NoError)
        );

        session
            .write_u32_le(GuestMemoryDomain::Arm9, warning_address, 0)
            .expect("corromper marcador de aviso");
        assert_eq!(
            platinum_irq_stack_status(&session),
            Ok(PlatinumIrqStackStatus::AboutToOverflow)
        );
    }

    #[test]
    fn status_checks_overflow_before_warning_and_underflow() {
        let mut session = session_with_dtcm();
        initialize_platinum_irq_stack_checker(&mut session).expect("gravar marcadores IRQ");
        set_platinum_irq_stack_warning_offset(&mut session, 0x100)
            .expect("configurar marcador de aviso");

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
                GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_START + 0x100),
                0,
            )
            .expect("corromper marcador de aviso");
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
    fn warning_status_has_priority_over_underflow() {
        let mut session = session_with_dtcm();
        initialize_platinum_irq_stack_checker(&mut session).expect("gravar marcadores IRQ");
        set_platinum_irq_stack_warning_offset(&mut session, 0x100)
            .expect("configurar marcador de aviso");
        session
            .write_u32_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_START + 0x100),
                0,
            )
            .expect("corromper marcador de aviso");
        session
            .write_u32_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_END - 4),
                0,
            )
            .expect("corromper marcador de base");

        assert_eq!(
            platinum_irq_stack_status(&session),
            Ok(PlatinumIrqStackStatus::AboutToOverflow)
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

    #[test]
    fn warning_offset_validation_matches_the_nitro_contract() {
        let mut session = session_with_dtcm();
        initialize_platinum_irq_stack_checker(&mut session).expect("gravar marcadores IRQ");

        assert_eq!(
            set_platinum_irq_stack_warning_offset(&mut session, 0),
            Err(PlatinumIrqStackError::WarningOffsetZero)
        );
        assert_eq!(
            set_platinum_irq_stack_warning_offset(&mut session, 3),
            Err(PlatinumIrqStackError::WarningOffsetUnaligned(3))
        );
        assert_eq!(
            set_platinum_irq_stack_warning_offset(&mut session, 0x800),
            Err(PlatinumIrqStackError::WarningOffsetOutOfRange {
                offset: 0x800,
                stack_size: 0x800,
            })
        );
        assert_eq!(
            platinum_irq_stack_status(&session),
            Ok(PlatinumIrqStackStatus::NoError)
        );
    }

    #[test]
    fn warning_offsets_are_isolated_between_guest_sessions() {
        let mut configured = session_with_dtcm();
        let mut untouched = session_with_dtcm();
        initialize_platinum_irq_stack_checker(&mut configured).expect("gravar checker A");
        initialize_platinum_irq_stack_checker(&mut untouched).expect("gravar checker B");
        set_platinum_irq_stack_warning_offset(&mut configured, 0x100)
            .expect("configurar aviso apenas na sessão A");
        configured
            .write_u32_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(arkeon_cartridge::PLATINUM_SDK_TS_IRQ_STACK_START + 0x100),
                0,
            )
            .expect("corromper marcador da sessão A");

        assert_eq!(
            platinum_irq_stack_status(&configured),
            Ok(PlatinumIrqStackStatus::AboutToOverflow)
        );
        assert_eq!(
            platinum_irq_stack_status(&untouched),
            Ok(PlatinumIrqStackStatus::NoError)
        );
    }
}
