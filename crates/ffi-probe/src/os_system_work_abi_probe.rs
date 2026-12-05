//! Fixture C/Rust para o layout Nitro OSSystemWork.

use arkeon_ds_services::OsSystemWork;

/// Layout de OSSystemWork medido pelo compilador C.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OsSystemWorkCLayout {
    /// Tamanho total em bytes.
    pub size: usize,
    /// Alinhamento da estrutura.
    pub alignment: usize,
    /// Offset do array pxiSignalParam.
    pub pxi_signal_parameters_offset: usize,
    /// Offset do array pxiHandleChecker.
    pub pxi_handle_checker_offset: usize,
    /// Offset das máscaras de IDs ARM9.
    pub lock_id_flags_mainp_offset: usize,
    /// Offset das máscaras de IDs ARM7.
    pub lock_id_flags_subp_offset: usize,
    /// Offset do primeiro OSLockWord (VRAM C).
    pub lock_vram_c_offset: usize,
    /// Offset do lock da unidade de cartão.
    pub lock_card_offset: usize,
    /// Offset do lock do cartucho.
    pub lock_cartridge_offset: usize,
    /// Offset do lock de inicialização compartilhado.
    pub lock_init_offset: usize,
    /// Offset da área de comandos.
    pub command_area_offset: usize,
}

/// Consulta o layout medido em C através do módulo FFI seguro do crate.
#[must_use]
pub fn c_layout() -> OsSystemWorkCLayout {
    let [
        size,
        alignment,
        pxi_signal_parameters_offset,
        pxi_handle_checker_offset,
        lock_id_flags_mainp_offset,
        lock_id_flags_subp_offset,
        lock_vram_c_offset,
        lock_card_offset,
        lock_cartridge_offset,
        lock_init_offset,
        command_area_offset,
    ] = crate::ffi::os_system_work_layout();
    OsSystemWorkCLayout {
        size,
        alignment,
        pxi_signal_parameters_offset,
        pxi_handle_checker_offset,
        lock_id_flags_mainp_offset,
        lock_id_flags_subp_offset,
        lock_vram_c_offset,
        lock_card_offset,
        lock_cartridge_offset,
        lock_init_offset,
        command_area_offset,
    }
}

#[cfg(test)]
mod tests {
    use arkeon_ds_services::OsSystemWork;

    use super::c_layout;

    #[test]
    fn c_and_rust_agree_on_nitro_os_system_work_size_alignment_and_offsets() {
        let c = c_layout();
        let rust = OsSystemWork::layout();

        assert_eq!(c.size, rust.size);
        assert_eq!(c.alignment, rust.alignment);
        assert_eq!(
            c.pxi_signal_parameters_offset,
            rust.pxi_signal_parameters_offset
        );
        assert_eq!(c.pxi_handle_checker_offset, rust.pxi_handle_checker_offset);
        assert_eq!(
            c.lock_id_flags_mainp_offset,
            rust.lock_id_flags_mainp_offset
        );
        assert_eq!(
            c.lock_id_flags_subp_offset,
            rust.lock_id_flags_subp_offset
        );
        assert_eq!(c.lock_vram_c_offset, rust.lock_vram_c_offset);
        assert_eq!(c.lock_card_offset, rust.lock_card_offset);
        assert_eq!(c.lock_cartridge_offset, rust.lock_cartridge_offset);
        assert_eq!(c.lock_init_offset, rust.lock_init_offset);
        assert_eq!(c.command_area_offset, rust.command_area_offset);

        assert_eq!(rust.size, 0x400);
        assert_eq!(rust.alignment, 4);
        assert_eq!(rust.pxi_signal_parameters_offset, 0x380);
        assert_eq!(rust.pxi_handle_checker_offset, 0x388);
        assert_eq!(rust.lock_id_flags_mainp_offset, 0x3B0);
        assert_eq!(rust.lock_id_flags_subp_offset, 0x3B8);
        assert_eq!(rust.lock_vram_c_offset, 0x3C0);
        assert_eq!(rust.lock_card_offset, 0x3E0);
        assert_eq!(rust.lock_cartridge_offset, 0x3E8);
        assert_eq!(rust.lock_init_offset, 0x3F0);
        assert_eq!(rust.command_area_offset, 0x3FE);
    }
}
