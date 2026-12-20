//! Locks de exclusividade dos nove bancos VRAM do Nintendo DS.
//!
//! Reproduz a semântica de OSi_InitVramExclusive, OSi_TryLockVram e
//! OSi_UnlockVram do NitroSDK ARM9. O estado é por sessão guest, não global.

/// Máscara válida dos nove bancos VRAM A–I.
pub const OS_VRAM_BANK_ID_ALL: u16 = 0x01FF;
/// Quantidade de bancos VRAM que possuem lock independente.
pub const OS_VRAM_BANK_KINDS: usize = 9;

/// Estado de exclusividade das banks VRAM A–I.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DsVramExclusiveLocks {
    occupied: u16,
    owners: [u16; OS_VRAM_BANK_KINDS],
}

impl Default for DsVramExclusiveLocks {
    fn default() -> Self {
        Self::new()
    }
}

impl DsVramExclusiveLocks {
    /// Cria todos os locks livres, como OSi_InitVramExclusive.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            occupied: 0,
            owners: [0; OS_VRAM_BANK_KINDS],
        }
    }

    /// Reinicializa o bitmap e os nove lock IDs.
    pub fn initialize(&mut self) {
        self.occupied = 0;
        self.owners = [0; OS_VRAM_BANK_KINDS];
    }

    /// Tenta adquirir atomicamente as banks selecionadas.
    ///
    /// A operação é all-or-nothing: caso qualquer bank já esteja ocupada por
    /// outro lock ID, nenhuma bank nova é adquirida. Um lock ID pode adquirir
    /// novamente uma bank que já possui, conforme o contrato NitroSDK.
    pub fn try_lock(&mut self, bank_mask: u16, lock_id: u16) -> bool {
        let mut conflicts = bank_mask & self.occupied;
        while conflicts != 0 {
            let index = conflicts.trailing_zeros() as usize;
            if self.owners[index] != lock_id {
                return false;
            }
            conflicts &= conflicts - 1;
        }

        let mut requested = bank_mask & OS_VRAM_BANK_ID_ALL;
        while requested != 0 {
            let index = requested.trailing_zeros() as usize;
            self.owners[index] = lock_id;
            self.occupied |= 1 << index;
            requested &= requested - 1;
        }
        true
    }

    /// Libera somente banks pertencentes ao lock ID informado.
    pub fn unlock(&mut self, bank_mask: u16, lock_id: u16) {
        let mut owned = bank_mask & self.occupied & OS_VRAM_BANK_ID_ALL;
        while owned != 0 {
            let index = owned.trailing_zeros() as usize;
            if self.owners[index] == lock_id {
                self.owners[index] = 0;
                self.occupied &= !(1 << index);
            }
            owned &= owned - 1;
        }
    }

    /// Retorna o bitmap das banks atualmente ocupadas.
    #[must_use]
    pub const fn occupied_mask(&self) -> u16 {
        self.occupied
    }

    /// Retorna o lock ID proprietário da bank, ou None quando livre/inválida.
    #[must_use]
    pub fn owner(&self, bank_index: usize) -> Option<u16> {
        if bank_index >= OS_VRAM_BANK_KINDS || self.occupied & (1 << bank_index) == 0 {
            None
        } else {
            Some(self.owners[bank_index])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{DsVramExclusiveLocks, OS_VRAM_BANK_ID_ALL};

    #[test]
    fn multi_bank_acquisition_is_all_or_nothing() {
        let mut locks = DsVramExclusiveLocks::new();
        assert!(locks.try_lock(0b0000_0011, 7));
        assert!(!locks.try_lock(0b0000_0110, 8));
        assert_eq!(locks.occupied_mask(), 0b0000_0011);
        assert_eq!(locks.owner(1), Some(7));
        assert_eq!(locks.owner(2), None);
    }

    #[test]
    fn same_lock_id_can_reacquire_and_unlock_only_owned_banks() {
        let mut locks = DsVramExclusiveLocks::new();
        assert!(locks.try_lock(0b0000_0011, 7));
        assert!(locks.try_lock(0b0000_0110, 7));
        assert_eq!(locks.occupied_mask(), 0b0000_0111);

        locks.unlock(0b0000_0011, 8);
        assert_eq!(locks.occupied_mask(), 0b0000_0111);

        locks.unlock(0b0000_0011, 7);
        assert_eq!(locks.occupied_mask(), 0b0000_0100);
        assert_eq!(locks.owner(2), Some(7));
    }

    #[test]
    fn masks_out_nonexistent_banks_and_handles_zero_mask() {
        let mut locks = DsVramExclusiveLocks::new();
        assert!(locks.try_lock(0xFFFF, 3));
        assert_eq!(locks.occupied_mask(), OS_VRAM_BANK_ID_ALL);
        assert!(locks.try_lock(0, 9));
        assert_eq!(locks.occupied_mask(), OS_VRAM_BANK_ID_ALL);
        locks.unlock(0xFFFF, 3);
        assert_eq!(locks.occupied_mask(), 0);
    }

    #[test]
    fn initialization_releases_all_previous_owners() {
        let mut locks = DsVramExclusiveLocks::new();
        assert!(locks.try_lock(OS_VRAM_BANK_ID_ALL, 11));
        locks.initialize();
        assert_eq!(locks.occupied_mask(), 0);
        for bank in 0..9 {
            assert_eq!(locks.owner(bank), None);
        }
    }
}
