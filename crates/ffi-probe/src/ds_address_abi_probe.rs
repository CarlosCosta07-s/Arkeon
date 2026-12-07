//! Confirma que C consegue escrever através do tradutor de endereço guest.

#[cfg(test)]
#[allow(unsafe_code)]
mod ffi {
    unsafe extern "C" {
        fn arkeon_ds_address_probe_write_u32(address: u32, value: u32) -> i32;
    }

    pub(super) fn write_u32(address: u32, value: u32) -> i32 {
        // SAFETY: a fixture recebe dois escalares u32 e só acessa a região
        // validada pelo símbolo Arkeon_DsPtr durante o binding da sessão.
        unsafe { arkeon_ds_address_probe_write_u32(address, value) }
    }
}

#[cfg(test)]
mod tests {
    use super::ffi;
    use arkeon_engine::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};

    #[test]
    fn c_abi_translates_a_guest_address_and_writes_the_same_session_backing() {
        let mut session = GuestMemorySession::new(4096, 4096);
        session
            .allocate_region(GuestMemoryDomain::Arm9, GuestAddress::new(0x0200_8000), 64)
            .expect("mapear RAM guest");

        {
            let _binding = session.bind_ds_address_c_api(GuestMemoryDomain::Arm9);
            assert_eq!(ffi::write_u32(0x0200_8008, 0xC0DE_2026), 0);
        }

        assert_eq!(
            session.read_u32_le(GuestMemoryDomain::Arm9, GuestAddress::new(0x0200_8008),),
            Ok(0xC0DE_2026)
        );
    }

    #[test]
    fn c_abi_receives_null_for_unmapped_or_hardware_addresses() {
        let mut session = GuestMemorySession::new(4096, 4096);
        session
            .allocate_region(GuestMemoryDomain::Arm9, GuestAddress::new(0x0200_8000), 64)
            .expect("mapear RAM guest");

        let _binding = session.bind_ds_address_c_api(GuestMemoryDomain::Arm9);
        assert_eq!(ffi::write_u32(0x0200_8040, 0x1234_5678), -1);
        assert_eq!(ffi::write_u32(0x0400_0000, 0x1234_5678), -1);
        assert_eq!(ffi::write_u32(0x0600_0000, 0x1234_5678), -1);
    }

    #[test]
    fn c_translates_palette_oam_and_contiguous_enabled_lcdc_backings() {
        let mut session = GuestMemorySession::new(4096, 4096);

        // Primeiro, banco A na janela Main BG (MST=1). O código C deve
        // resolver a página pelo mapa VRAMCNT, não por um alias LCDC fixo.
        session
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0400_0240),
                &[0x81],
            )
            .expect("mapear banco A em Main BG");
        {
            let _binding = session.bind_ds_address_c_api(GuestMemoryDomain::Arm9);
            assert_eq!(ffi::write_u32(0x0600_0020, 0xB16B_00B5), 0);
        }

        // InitVRAM muda a atribuição dos bancos para LCDC. A mesma alocação
        // física deve manter os bytes já gravados pela janela Main BG.
        session
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0400_0240),
                &[0x80; 7],
            )
            .expect("mapear bancos A-G em LCDC");
        session
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0400_0248),
                &[0x80; 2],
            )
            .expect("mapear bancos H-I em LCDC");

        {
            let _binding = session.bind_ds_address_c_api(GuestMemoryDomain::Arm9);
            assert_eq!(ffi::write_u32(0x0500_0020, 0x1234_5678), 0);
            assert_eq!(ffi::write_u32(0x0700_0040, 0xA55A_C33C), 0);
            assert_eq!(ffi::write_u32(0x0680_0008, 0xC0DE_2026), 0);

            // Um acesso que cruza o fim físico da palette não pode receber
            // ponteiro contíguo, ainda que o endereço pertença a um espelho.
            assert_eq!(ffi::write_u32(0x0500_07FE, 0xFFFF_FFFF), -1);
        }

        let display = session.display_memory_snapshot();
        assert_eq!(
            &display.palette_ram()[0x20..0x24],
            &0x1234_5678_u32.to_le_bytes()
        );
        assert_eq!(&display.oam()[0x40..0x44], &0xA55A_C33C_u32.to_le_bytes());
        assert!(display.generation() >= 2);

        let vram = session.vram_memory_snapshot();
        assert_eq!(
            &vram.physical_bytes()[0x20..0x24],
            &0xB16B_00B5_u32.to_le_bytes()
        );
        assert_eq!(
            &vram.physical_bytes()[8..12],
            &0xC0DE_2026_u32.to_le_bytes()
        );
        assert!(vram.generation() >= 1);
    }

    #[test]
    fn arm7_cannot_obtain_arm9_palette_oam_or_vram_pointers() {
        let mut session = GuestMemorySession::new(4096, 4096);
        let _binding = session.bind_ds_address_c_api(GuestMemoryDomain::Arm7);

        assert_eq!(ffi::write_u32(0x0500_0000, 0x1234_5678), -1);
        assert_eq!(ffi::write_u32(0x0700_0000, 0x1234_5678), -1);
        assert_eq!(ffi::write_u32(0x0680_0000, 0x1234_5678), -1);
    }
}
