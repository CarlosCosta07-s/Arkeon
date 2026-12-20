//! Modelo atômico do registrador ARM9 MI_EXMEMCNT usado por NitroSDK.
//!
//! A implementação reproduz somente os campos MP/CP usados por
//! MIi_SetCardProcessor e MIi_SetCartridgeProcessor. O backing é um registrador
//! host em memória; esta camada ainda não o conecta ao mapa MMIO guest em
//! 0x04000204. A sessão guest de arkeon-engine encaminha acessos MMIO de 16
//! bits para esta mesma instância; ela continua sendo um backing host, não um
//! ponteiro para memória física nem uma janela de registradores volatile.

use std::sync::atomic::{AtomicU16, Ordering};

use crate::os_system_work::{OsInitLockHardware, OsInitLockHardwareError};

/// Endereço guest do registrador MI_EXMEMCNT no ARM9.
pub const MI_EXMEMCNT_GUEST_ADDRESS: u32 = 0x0400_0204;
/// Bit MP: proprietário do bus de cartão Game Pak.
pub const MI_EXMEMCNT_CARD_PROCESSOR_MASK: u16 = 0x0800;
/// Posição do campo MP no registrador MI_EXMEMCNT.
pub const MI_EXMEMCNT_CARD_PROCESSOR_SHIFT: u32 = 11;
/// Bit CP: proprietário do bus de cartucho DS.
pub const MI_EXMEMCNT_CARTRIDGE_PROCESSOR_MASK: u16 = 0x0080;
/// Posição do campo CP no registrador MI_EXMEMCNT.
pub const MI_EXMEMCNT_CARTRIDGE_PROCESSOR_SHIFT: u32 = 7;

/// Identidade de processador definida pelo NitroSDK MIProcessor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum MiProcessor {
    /// ARM9 principal.
    Arm9 = 0,
    /// ARM7 secundário.
    Arm7 = 1,
}

/// Backing atômico host do registrador MI_EXMEMCNT do ARM9.
///
/// O tipo preserva os campos não relacionados durante escritas MP/CP
/// concorrentes. Não é um ponteiro para MMIO: GuestMemorySession encaminha
/// acessos guest de 16 bits para este backing e mantém sua identidade compartilhada.
#[derive(Debug)]
pub struct MiExMemcntRegister {
    value: AtomicU16,
}

impl Default for MiExMemcntRegister {
    fn default() -> Self {
        Self::new(0)
    }
}

impl MiExMemcntRegister {
    /// Cria o backing com o valor inicial observado no registrador.
    #[must_use]
    pub const fn new(initial_value: u16) -> Self {
        Self {
            value: AtomicU16::new(initial_value),
        }
    }

    /// Lê o valor completo do registrador.
    #[must_use]
    pub fn read(&self) -> u16 {
        self.value.load(Ordering::Acquire)
    }

    /// Escreve os 16 bits do registrador, como um store MMIO de largura completa.
    ///
    /// O valor é integralmente substituído; as atualizações MP/CP continuam
    /// usando read-modify-write atômico para preservar os outros campos.
    pub fn write(&self, value: u16) {
        self.value.store(value, Ordering::Release);
    }

    /// Retorna o proprietário atual do bus de cartão Game Pak.
    #[must_use]
    pub fn card_processor(&self) -> MiProcessor {
        if self.read() & MI_EXMEMCNT_CARD_PROCESSOR_MASK == 0 {
            MiProcessor::Arm9
        } else {
            MiProcessor::Arm7
        }
    }

    /// Retorna o proprietário atual do bus de cartucho DS.
    #[must_use]
    pub fn cartridge_processor(&self) -> MiProcessor {
        if self.read() & MI_EXMEMCNT_CARTRIDGE_PROCESSOR_MASK == 0 {
            MiProcessor::Arm9
        } else {
            MiProcessor::Arm7
        }
    }

    /// Atualiza somente o campo MP, preservando os demais bits.
    pub fn set_card_processor(&self, processor: MiProcessor) {
        self.update_field(
            MI_EXMEMCNT_CARD_PROCESSOR_MASK,
            MI_EXMEMCNT_CARD_PROCESSOR_SHIFT,
            processor,
        );
    }

    /// Atualiza somente o campo CP, preservando os demais bits.
    pub fn set_cartridge_processor(&self, processor: MiProcessor) {
        self.update_field(
            MI_EXMEMCNT_CARTRIDGE_PROCESSOR_MASK,
            MI_EXMEMCNT_CARTRIDGE_PROCESSOR_SHIFT,
            processor,
        );
    }

    fn update_field(&self, mask: u16, shift: u32, processor: MiProcessor) {
        let field = (processor as u16) << shift;
        let _ = self
            .value
            .try_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                Some((current & !mask) | (field & mask))
            });
    }
}

/// Adaptador de estado MI para as duas operações de propriedade exigidas
/// pela metade ARM9 de OS_InitLock.
///
/// Esta implementação usa o backing atômico acima. Ela permite validar a
/// semântica read-modify-write e a ordem de OS_InitLock, mas não substitui a
/// futura integração desse backing ao registrador MMIO guest.
impl OsInitLockHardware for MiExMemcntRegister {
    fn set_card_processor_arm7(&mut self) -> Result<(), OsInitLockHardwareError> {
        self.set_card_processor(MiProcessor::Arm7);
        Ok(())
    }

    fn set_cartridge_processor_arm7(&mut self) -> Result<(), OsInitLockHardwareError> {
        self.set_cartridge_processor(MiProcessor::Arm7);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        MI_EXMEMCNT_CARD_PROCESSOR_MASK, MI_EXMEMCNT_CARTRIDGE_PROCESSOR_MASK,
        MI_EXMEMCNT_GUEST_ADDRESS, MiExMemcntRegister, MiProcessor,
    };
    use crate::os_system_work::{OsArm7LockInit, OsArm9LockInit, OsInitLockProgress, OsSystemWork};

    #[test]
    fn nitro_mi_exmemcnt_address_and_field_masks_match_the_pinned_arm9_sdk() {
        assert_eq!(MI_EXMEMCNT_GUEST_ADDRESS, 0x0400_0204);
        assert_eq!(MI_EXMEMCNT_CARD_PROCESSOR_MASK, 0x0800);
        assert_eq!(MI_EXMEMCNT_CARTRIDGE_PROCESSOR_MASK, 0x0080);
    }

    #[test]
    fn processor_updates_preserve_unrelated_exmemcnt_bits() {
        let initial = 0xA55A;
        let register = MiExMemcntRegister::new(initial);
        let unrelated =
            initial & !(MI_EXMEMCNT_CARD_PROCESSOR_MASK | MI_EXMEMCNT_CARTRIDGE_PROCESSOR_MASK);

        register.set_card_processor(MiProcessor::Arm7);
        assert_eq!(register.card_processor(), MiProcessor::Arm7);
        assert_eq!(register.cartridge_processor(), MiProcessor::Arm9);
        assert_eq!(
            register.read()
                & !(MI_EXMEMCNT_CARD_PROCESSOR_MASK | MI_EXMEMCNT_CARTRIDGE_PROCESSOR_MASK),
            unrelated
        );

        register.set_cartridge_processor(MiProcessor::Arm7);
        assert_eq!(register.card_processor(), MiProcessor::Arm7);
        assert_eq!(register.cartridge_processor(), MiProcessor::Arm7);
        assert_eq!(
            register.read()
                & !(MI_EXMEMCNT_CARD_PROCESSOR_MASK | MI_EXMEMCNT_CARTRIDGE_PROCESSOR_MASK),
            unrelated
        );

        register.set_card_processor(MiProcessor::Arm9);
        register.set_cartridge_processor(MiProcessor::Arm9);
        assert_eq!(
            register.read()
                & (MI_EXMEMCNT_CARD_PROCESSOR_MASK | MI_EXMEMCNT_CARTRIDGE_PROCESSOR_MASK),
            0
        );
        assert_eq!(
            register.read()
                & !(MI_EXMEMCNT_CARD_PROCESSOR_MASK | MI_EXMEMCNT_CARTRIDGE_PROCESSOR_MASK),
            unrelated
        );
    }

    #[test]
    fn nitro_arm9_os_init_lock_adapter_updates_both_mi_bus_owner_fields() {
        let system_work = OsSystemWork::new();
        let mut arm9 = OsArm9LockInit::new();
        let mut arm7 = OsArm7LockInit::new();
        let mut exmemcnt = MiExMemcntRegister::new(0xA55A);

        assert_eq!(
            arm9.step(&system_work, &mut exmemcnt),
            Ok(OsInitLockProgress::Pending)
        );
        assert_eq!(
            arm9.step(&system_work, &mut exmemcnt),
            Ok(OsInitLockProgress::Pending)
        );
        assert_eq!(arm7.step(&system_work), OsInitLockProgress::Pending);
        assert_eq!(
            arm9.step(&system_work, &mut exmemcnt),
            Ok(OsInitLockProgress::Pending)
        );
        assert_eq!(
            arm9.step(&system_work, &mut exmemcnt),
            Ok(OsInitLockProgress::Pending)
        );

        assert_eq!(exmemcnt.card_processor(), MiProcessor::Arm9);
        assert_eq!(exmemcnt.cartridge_processor(), MiProcessor::Arm9);
        assert_eq!(
            arm9.step(&system_work, &mut exmemcnt),
            Ok(OsInitLockProgress::Pending)
        );
        assert_eq!(exmemcnt.card_processor(), MiProcessor::Arm7);
        assert_eq!(exmemcnt.cartridge_processor(), MiProcessor::Arm9);

        assert_eq!(
            arm9.step(&system_work, &mut exmemcnt),
            Ok(OsInitLockProgress::Pending)
        );
        assert_eq!(exmemcnt.card_processor(), MiProcessor::Arm7);
        assert_eq!(exmemcnt.cartridge_processor(), MiProcessor::Arm7);
        assert_eq!(
            arm9.step(&system_work, &mut exmemcnt),
            Ok(OsInitLockProgress::Pending)
        );
        assert_eq!(
            arm9.step(&system_work, &mut exmemcnt),
            Ok(OsInitLockProgress::Complete)
        );
        assert_eq!(arm7.step(&system_work), OsInitLockProgress::Complete);

        assert_eq!(
            system_work.init_lock_word().read_owner(),
            crate::os_lock::OS_MAINP_SYSTEM_LOCK_ID
        );
        assert_eq!(
            system_work.init_lock_word().extension(),
            crate::os_lock::OS_SUBP_SYSTEM_LOCK_ID
        );
    }
}
