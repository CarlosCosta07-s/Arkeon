//! Prova de integração C → ABI NitroFS exportada pelo Arkeon.
//!
//! O cartucho usado pelo teste é sintético e contém apenas um arquivo pequeno.

use std::io::Cursor;

use arkeon_engine::nitro_fs_ffi::bind_nitro_fs_api;
use arkeon_engine::nitro_fs_runtime::NitroFsRuntime;

unsafe extern "C" {
    fn arkeon_nitro_fs_abi_probe() -> i32;
}

fn synthetic_rom() -> Vec<u8> {
    const FNT_OFFSET: usize = 0x180;
    const FAT_OFFSET: usize = 0x194;
    const FILE_OFFSET: usize = 0x200;
    const FILE_END: usize = 0x204;

    let mut image = vec![0_u8; FILE_END];
    image[..10].copy_from_slice(b"POKEMON PL");
    image[0x0C..0x10].copy_from_slice(b"CPUE");
    image[0x10..0x12].copy_from_slice(b"01");
    image[0x40..0x44].copy_from_slice(&(FNT_OFFSET as u32).to_le_bytes());
    image[0x44..0x48].copy_from_slice(&13_u32.to_le_bytes());
    image[0x48..0x4C].copy_from_slice(&(FAT_OFFSET as u32).to_le_bytes());
    image[0x4C..0x50].copy_from_slice(&8_u32.to_le_bytes());
    image[0x80..0x84].copy_from_slice(&(FILE_END as u32).to_le_bytes());
    image[FNT_OFFSET..FNT_OFFSET + 4].copy_from_slice(&8_u32.to_le_bytes());
    image[FNT_OFFSET + 4..FNT_OFFSET + 6].copy_from_slice(&0_u16.to_le_bytes());
    image[FNT_OFFSET + 6..FNT_OFFSET + 8].copy_from_slice(&1_u16.to_le_bytes());
    image[FNT_OFFSET + 8..FNT_OFFSET + 13].copy_from_slice(&[3, b'a', b'.', b'b', 0]);
    image[FAT_OFFSET..FAT_OFFSET + 4].copy_from_slice(&(FILE_OFFSET as u32).to_le_bytes());
    image[FAT_OFFSET + 4..FAT_OFFSET + 8].copy_from_slice(&(FILE_END as u32).to_le_bytes());
    image[FILE_OFFSET..FILE_END].copy_from_slice(b"DATA");
    let crc = arkeon_cartridge::crc16_nintendo_ds(&image[..0x15E]);
    image[0x15E..0x160].copy_from_slice(&crc.to_le_bytes());
    image
}

#[test]
fn c_caller_runs_nitro_fs_init_tables_file_read_seek_and_close() {
    let mut reader = Cursor::new(synthetic_rom());
    let mut runtime = NitroFsRuntime::new(&mut reader).expect("runtime NitroFS sintético válido");
    let status = {
        let _binding = bind_nitro_fs_api(&mut runtime);

        // SAFETY: o binding mantém o runtime vivo na mesma thread durante toda a chamada C.
        unsafe { arkeon_nitro_fs_abi_probe() }
    };

    assert_eq!(status, 0, "a fixture C falhou no estágio {status}");
    let tables = runtime
        .loaded_tables()
        .expect("FS_LoadTable carregou FAT/FNT");
    assert!(tables.fat_size > 0);
    assert!(tables.fnt_size > 0);
    assert_eq!(runtime.files().open_file_count(), 0);
}
