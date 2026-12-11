//! Integração da inicialização original de PCBoxes com NitroFS, heap e SaveData.
//! O NARC e as mensagens são sintéticos; a rotina PCBoxes_Init é a original de
//! pret/pokeplatinum e os 540 BoxPokemon são validados contra BoxPokemon_Init.

use std::io::Cursor;
use std::ptr::NonNull;

use arkeon_ds_services::os_arena_ffi::{
    Arkeon_ConfigurePlatinumMainArena, OS_InitArena, bind_platinum_main_arena_backing,
};
use arkeon_ds_services::platinum_arm9_memory::PLATINUM_ARM9_MAIN_ARENA_HI;
use arkeon_ds_services::platinum_heap_ffi::{
    Arkeon_InitializePlatinumHeapSystem, HeapExp_FndGetTotalFreeSize,
};
use arkeon_ds_services::shared_memory::SharedMemoryBacking;
use arkeon_pokeplatinum::dwc_user_data::DwcUserDataThreadBinding;
use arkeon_pokeplatinum::pc_boxes_session::PcBoxesInitThreadBinding;
use arkeon_pokeplatinum::savedata_session::SaveDataThreadBinding;
use arkeon_pokeplatinum::{
    build_upstream_save_data_page_map, initialize_supported_upstream_save_table_entry,
    upstream_save_table_entries,
};

use crate::nitro_fs_ffi::tests::{
    synthetic_message_bank_with_entries, synthetic_narc, synthetic_rom_with_message_narc,
};
use crate::nitro_fs_ffi::{bind_nitro_fs_api, fs_init, nitro_fs_api_thread_failure_count};
use crate::nitro_fs_runtime::NitroFsRuntime;

unsafe extern "C" {
    fn Arkeon_SaveData_SizeOf() -> u32;
    fn Arkeon_SaveData_InitializeProbe(storage: *mut core::ffi::c_void, capacity: u32) -> i32;
    fn Arkeon_SaveData_IsFullSaveRequired(save_data: *const core::ffi::c_void) -> i32;
    fn Arkeon_SaveData_ClearProbe_SizeOf() -> usize;
    fn Arkeon_SaveData_ClearProbe_BodyCapacity() -> usize;
    fn Arkeon_SaveData_ClearProbe_Run(
        storage: *mut core::ffi::c_void,
        capacity: usize,
        page_values: *const u32,
        block_values: *const u32,
    ) -> i32;
    fn Arkeon_SaveData_ClearProbe_GetPage(
        storage: *mut core::ffi::c_void,
        data_id: u32,
    ) -> *mut core::ffi::c_void;
    fn Arkeon_SaveData_ClearProbe_GetPageSize(
        storage: *const core::ffi::c_void,
        data_id: u32,
    ) -> u32;
    fn Arkeon_SaveData_ClearProbe_IsNewGameData(storage: *const core::ffi::c_void) -> i32;
    fn Arkeon_SaveData_ClearProbe_IsFullSaveRequired(storage: *const core::ffi::c_void) -> i32;
    fn Arkeon_Pokeplatinum_SeedRtcUnitGlobalsForTest(
        year: u32,
        month: u32,
        day: u32,
        week: u32,
        hour: u32,
        minute: u32,
        second: u32,
    );
    fn Arkeon_Underground_Init_SetVBlankCounter(value: u32) -> u32;
    fn MTRNG_SetSeed(seed: u32);

    fn Arkeon_PCBoxes_Init_SizeOf() -> u32;
    fn Arkeon_PCBoxes_Init_AlignOf() -> u32;
    fn Arkeon_PCBoxes_Init_Run(storage: *mut core::ffi::c_void);
    fn Arkeon_PCBoxes_StorageTextBankId() -> u32;
    fn Arkeon_PCBoxes_Init_Validate(
        storage: *const core::ffi::c_void,
        expected_names: *const [u16; 20],
    ) -> i32;
}

const BOX_COUNT: usize = 18;
const BOX_NAME_LENGTH: usize = 20;
const CHAR_EOS: u16 = 0xFFFF;
const HEAP_ID_SYSTEM: u32 = 0;

fn expected_box_names_and_bank_messages() -> ([[u16; BOX_NAME_LENGTH]; BOX_COUNT], Vec<Vec<u16>>) {
    let mut expected = [[0_u16; BOX_NAME_LENGTH]; BOX_COUNT];
    let mut bank_entries = vec![vec![CHAR_EOS]; 24];

    for box_id in 0..BOX_COUNT {
        let label = format!("BOX {}", box_id + 1);
        let mut encoded = Vec::with_capacity(label.len() + 1);
        for (index, byte) in label.bytes().enumerate() {
            let value = u16::from(byte);
            expected[box_id][index] = value;
            encoded.push(value);
        }
        expected[box_id][label.len()] = CHAR_EOS;
        encoded.push(CHAR_EOS);

        // PokemonStorageSystem_Text_Box1 is message-bank entry 6; the next
        // 17 names are contiguous in the generated upstream text bank.
        bank_entries[6 + box_id] = encoded;
    }

    (expected, bank_entries)
}

fn aligned_u64_storage(size: usize) -> Vec<u64> {
    vec![0; size.div_ceil(core::mem::size_of::<u64>())]
}

fn crc16_ccitt_for_test(bytes: &[u8]) -> u16 {
    let mut crc = 0xFFFF_u16;
    for byte in bytes {
        crc ^= u16::from(*byte) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

#[test]
fn original_pc_boxes_init_runs_with_real_host_heap_nitrofs_and_bound_savedata() {
    let _global_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);

    // SAFETY: this lock serializes the process-global Platinum services and no
    // guest code or callback is executing when the machine state is reset.
    unsafe { crate::platinum_machine_reset::reset_platinum_machine_globals() };

    let main_low = 0x0210_0000;
    let capacity = (PLATINUM_ARM9_MAIN_ARENA_HI - main_low) as usize;
    assert_eq!(
        Arkeon_ConfigurePlatinumMainArena(main_low, PLATINUM_ARM9_MAIN_ARENA_HI, 32),
        1,
        "configure the same Main Arena window used by Platinum"
    );
    let guest_ram =
        SharedMemoryBacking::try_new(capacity + 0x1000, 64).expect("synthetic ARM9 Main RAM");
    assert!(bind_platinum_main_arena_backing(
        guest_ram
            .subrange(0x1000, capacity)
            .expect("Main Arena backing")
    ));
    OS_InitArena();
    assert_eq!(
        Arkeon_InitializePlatinumHeapSystem(0),
        1,
        "initialize the original Platinum heap table on the host"
    );

    let (expected_names, bank_entries) = expected_box_names_and_bank_messages();
    let message_bank = synthetic_message_bank_with_entries(&bank_entries);
    let text_bank_id = unsafe { Arkeon_PCBoxes_StorageTextBankId() } as usize;
    assert_eq!(
        text_bank_id, 18,
        "upstream text bank order must remain fixed"
    );

    let narc_members: Vec<Vec<u8>> = (0..=text_bank_id).map(|_| message_bank.clone()).collect();
    let narc_member_refs: Vec<&[u8]> = narc_members.iter().map(Vec::as_slice).collect();
    let message_narc = synthetic_narc(&narc_member_refs);
    let mut reader = Cursor::new(synthetic_rom_with_message_narc(&message_narc));
    let mut nitro_fs = NitroFsRuntime::new(&mut reader).expect("synthetic Platinum NitroFS");
    let nitro_fs_binding = bind_nitro_fs_api(&mut nitro_fs);
    fs_init(1);
    let fs_failures_before = nitro_fs_api_thread_failure_count();

    let save_size = unsafe { Arkeon_SaveData_SizeOf() } as usize;
    let mut save_storage = aligned_u64_storage(save_size + 16);
    let save_data = NonNull::new(save_storage.as_mut_ptr().cast::<core::ffi::c_void>())
        .expect("aligned original SaveData storage");
    assert_eq!(
        unsafe {
            Arkeon_SaveData_InitializeProbe(
                save_data.as_ptr(),
                u32::try_from(save_size).expect("SaveData size fits u32"),
            )
        },
        1,
        "initialize a bounded SaveData object using the measured upstream layout"
    );
    // Reserve a guard immediately after the measured SaveData object.
    {
        let save_storage_bytes = unsafe {
            std::slice::from_raw_parts_mut(
                save_storage.as_mut_ptr().cast::<u8>(),
                save_storage.len() * core::mem::size_of::<u64>(),
            )
        };
        save_storage_bytes[save_size..save_size + 16].fill(0xA5);
    }

    let pc_boxes_size = unsafe { Arkeon_PCBoxes_Init_SizeOf() } as usize;
    let pc_boxes_align = unsafe { Arkeon_PCBoxes_Init_AlignOf() } as usize;
    assert!(pc_boxes_align <= core::mem::align_of::<u64>());
    let save_table_entries = upstream_save_table_entries().expect("38 sizeFunc originais");
    let pc_boxes_entry = save_table_entries
        .iter()
        .find(|entry| entry.data_id == 37)
        .expect("entrada PCBoxes da gSaveTable");
    assert_eq!(pc_boxes_entry.raw_size as usize, pc_boxes_size);

    let pc_boxes_page_len = pc_boxes_size + 16;
    let mut pc_boxes_storage = aligned_u64_storage(pc_boxes_page_len);
    // SAFETY: the Vec<u64> owns this allocation; its u64 alignment is at
    // least the measured C alignment, and the byte slice stays within it.
    let pc_boxes_bytes = unsafe {
        std::slice::from_raw_parts_mut(
            pc_boxes_storage.as_mut_ptr().cast::<u8>(),
            pc_boxes_storage.len() * core::mem::size_of::<u64>(),
        )
    };
    pc_boxes_bytes[..pc_boxes_size].fill(0);
    pc_boxes_bytes[pc_boxes_size..pc_boxes_page_len].fill(0xA5);
    let free_before = HeapExp_FndGetTotalFreeSize(HEAP_ID_SYSTEM);

    {
        // SAFETY: save_data is a zero-initialized object of sizeof(SaveData),
        // aligned to at least 8 bytes, and stays alive until this guard drops.
        let _save_binding = unsafe { SaveDataThreadBinding::bind(save_data) };
        // SAFETY: this is the original Platinum wrapper in the same process;
        // NitroFS, HEAP_ID_SYSTEM and bound SaveData remain active for the
        // callback's entire lifetime.
        let _pc_boxes_binding = unsafe { PcBoxesInitThreadBinding::bind(Arkeon_PCBoxes_Init_Run) };
        assert_eq!(
            unsafe { Arkeon_SaveData_IsFullSaveRequired(save_data.as_ptr()) },
            0
        );

        // SAFETY: pc_boxes points to a zeroed, aligned host allocation of the
        // original PCBoxes size. NitroFS and HEAP_ID_SYSTEM are active above;
        // the bound SaveData remains alive for the entire original call.
        initialize_supported_upstream_save_table_entry(
            37,
            &mut pc_boxes_bytes[..pc_boxes_page_len],
        )
        .expect("despachar PCBoxes_Init original pela gSaveTable");
        let pc_boxes = pc_boxes_bytes.as_ptr().cast::<core::ffi::c_void>();

        assert_eq!(
            unsafe { Arkeon_SaveData_IsFullSaveRequired(save_data.as_ptr()) },
            1,
            "the original PCBoxes_Init must set SaveData's full-save flag"
        );
        assert_eq!(
            unsafe { Arkeon_PCBoxes_Init_Validate(pc_boxes, expected_names.as_ptr()) },
            1,
            "all 540 BoxPokemon, 18 names, wallpapers and current-box state must match the original initializers"
        );
        assert!(
            pc_boxes_bytes[pc_boxes_size..pc_boxes_page_len]
                .iter()
                .all(|byte| *byte == 0xA5),
            "PCBoxes_Init must not write beyond its measured SaveTable page"
        );

        // Execute the original SaveData_Clear -> SaveTable_Clear chain against
        // all 38 original initFunc bodies using the same active host services.
        let _dwc_binding = DwcUserDataThreadBinding::bind(0x12345_6789ab, 0x1020_3040)
            .expect("bind local offline Nitro-DWC identity");
        unsafe {
            Arkeon_Pokeplatinum_SeedRtcUnitGlobalsForTest(26, 12, 7, 2, 12, 34, 56);
            MTRNG_SetSeed(5489);
            Arkeon_Underground_Init_SetVBlankCounter(0x42);
        }

        let page_map = build_upstream_save_data_page_map().expect("mapa real da SaveTable");
        let body_capacity = unsafe { Arkeon_SaveData_ClearProbe_BodyCapacity() };
        assert_eq!(unsafe { Arkeon_SaveData_ClearProbe_SizeOf() }, save_size);
        assert!(
            page_map.total_size as usize <= body_capacity,
            "o mapa medido de páginas deve caber em SaveDataBody.data"
        );

        let mut page_values = Vec::with_capacity(page_map.pages.len() * 5);
        for page in &page_map.pages {
            page_values.extend_from_slice(&[
                page.page_id,
                page.size,
                page.location,
                u32::from(page.checksum),
                u32::from(page.block_id),
            ]);
        }
        let mut block_values = Vec::with_capacity(page_map.blocks.len() * 5);
        for block in &page_map.blocks {
            block_values.extend_from_slice(&[
                u32::from(block.block_id),
                u32::from(block.sector_start_pos),
                u32::from(block.sectors_in_use),
                block.offset,
                block.size,
            ]);
        }

        assert_eq!(
            unsafe {
                Arkeon_SaveData_ClearProbe_Run(
                    save_data.as_ptr(),
                    save_size,
                    page_values.as_ptr(),
                    block_values.as_ptr(),
                )
            },
            1,
            "SaveData_Clear e SaveTable_Clear originais devem executar todos os 38 initFuncs"
        );
        assert_eq!(
            unsafe { Arkeon_SaveData_ClearProbe_IsNewGameData(save_data.as_ptr()) },
            1,
            "SaveData_Clear deve marcar o save como novo"
        );
        assert_eq!(
            unsafe {
                Arkeon_SaveData_ClearProbe_IsFullSaveRequired(save_data.as_ptr())
            },
            1,
            "SaveData_Clear deve exigir gravação completa"
        );

        let mut first_page_address = None;
        for (entry, page_info) in save_table_entries.iter().zip(&page_map.pages) {
            let page_size = unsafe {
                Arkeon_SaveData_ClearProbe_GetPageSize(save_data.as_ptr(), entry.data_id)
            } as usize;
            assert_eq!(page_size, page_info.size as usize);
            let page_pointer = unsafe {
                Arkeon_SaveData_ClearProbe_GetPage(save_data.as_ptr(), entry.data_id)
            };
            assert!(!page_pointer.is_null(), "página {} precisa existir", entry.data_id);
            let address = page_pointer as usize;
            let base = *first_page_address.get_or_insert(address - page_info.location as usize);
            assert_eq!(
                address,
                base + page_info.location as usize,
                "página {} precisa respeitar o offset original",
                entry.data_id
            );
            assert!(
                (page_info.location + page_info.size) as usize <= body_capacity,
                "página {} ultrapassaria SaveDataBody.data",
                entry.data_id
            );

            let page = unsafe {
                std::slice::from_raw_parts(page_pointer.cast::<u8>(), page_size)
            };
            if entry.data_id == 29 {
                assert!(
                    arkeon_pokeplatinum::dwc_user_data::validate_user_data(&page[..64]),
                    "WiFiList_Init deve deixar CRC32 Nitro-DWC válido dentro de SaveTable_Clear"
                );
                assert!(
                    arkeon_pokeplatinum::dwc_user_data::user_data_matches_identity(
                        &page[..64], 0x12345_6789ab, 0x1020_3040
                    ),
                    "WiFiList_Init deve persistir a identidade pseudo vinculada"
                );
            } else if entry.data_id == 37 {
                assert_eq!(
                    unsafe {
                        Arkeon_PCBoxes_Init_Validate(
                            page_pointer,
                            expected_names.as_ptr(),
                        )
                    },
                    1,
                    "SaveTable_Clear deve executar PCBoxes_Init original dentro do bloco Boxes"
                );
            }

            if matches!(entry.data_id, 27 | 28 | 30 | 31 | 33 | 34 | 35) {
                let checksum_offset =
                    entry.raw_size as usize + 4 - (entry.raw_size as usize % 4);
                let expected_checksum = crc16_ccitt_for_test(&page[..checksum_offset]);
                let stored_checksum = u16::from_le_bytes(
                    page[checksum_offset..checksum_offset + 2]
                        .try_into()
                        .expect("checksum da página"),
                );
                assert_eq!(
                    stored_checksum, expected_checksum,
                    "SaveTable_Clear deve preservar CRC16 da página {}",
                    entry.data_id
                );
            }
        }
        let save_storage_bytes = unsafe {
            std::slice::from_raw_parts(
                save_storage.as_ptr().cast::<u8>(),
                save_storage.len() * core::mem::size_of::<u64>(),
            )
        };
        assert!(
            save_storage_bytes[save_size..save_size + 16]
                .iter()
                .all(|byte| *byte == 0xA5),
            "SaveData_Clear não pode escrever além de sizeof(SaveData)"
        );
    }

    assert_eq!(nitro_fs_api_thread_failure_count(), fs_failures_before);
    drop(nitro_fs_binding);
    assert_eq!(
        nitro_fs.files().open_file_count(),
        0,
        "MessageLoader_Free/NARC_dtor must close the message-bank file"
    );
    assert_eq!(
        HeapExp_FndGetTotalFreeSize(HEAP_ID_SYSTEM),
        free_before,
        "PCBoxes_Init must release the on-demand MessageLoader and its NARC"
    );

    // SAFETY: the scoped SaveData binding and NitroFS binding are gone; no
    // original Platinum routine is active before machine reset releases heaps.
    unsafe { crate::platinum_machine_reset::reset_platinum_machine_globals() };
    drop(guest_ram);
}
