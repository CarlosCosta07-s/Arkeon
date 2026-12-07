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
            .allocate_region(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0200_8000),
                64,
            )
            .expect("mapear RAM guest");

        {
            let _binding = session.bind_ds_address_c_api(GuestMemoryDomain::Arm9);
            assert_eq!(ffi::write_u32(0x0200_8008, 0xC0DE_2026), 0);
        }

        assert_eq!(
            session.read_u32_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0200_8008),
            ),
            Ok(0xC0DE_2026)
        );
    }

    #[test]
    fn c_abi_receives_null_for_unmapped_or_hardware_addresses() {
        let mut session = GuestMemorySession::new(4096, 4096);
        session
            .allocate_region(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0200_8000),
                64,
            )
            .expect("mapear RAM guest");

        let _binding = session.bind_ds_address_c_api(GuestMemoryDomain::Arm9);
        assert_eq!(ffi::write_u32(0x0200_8040, 0x1234_5678), -1);
        assert_eq!(ffi::write_u32(0x0400_0000, 0x1234_5678), -1);
        assert_eq!(ffi::write_u32(0x0600_0000, 0x1234_5678), -1);
    }
}
