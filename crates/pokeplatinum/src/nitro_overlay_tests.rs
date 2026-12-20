//! Testes do carregador de overlays nativo: `src/game_overlay.c` original de
//! Platinum sobre a camada NitroSDK de `src/nitro_fs_overlay.c`.
//!
//! As tabelas y9 são sintéticas (nenhum dado de cartucho entra no teste); os
//! IDs de `game_start` (57) e `game_opening` (77) são os do makelcf fixado.

#![allow(unsafe_code)]

use core::ffi::{CStr, c_char, c_int};

use arkeon_cartridge::{NdsOverlayTable, OverlayProcessor};

use crate::application_manager_native_tests::TEST_LOCK;

const GAME_START: u32 = 57;
const GAME_OPENING: u32 = 77;
const OVERLAY_LOAD_NORMAL: c_int = 0;
const MI_PROCESSOR_ARM9: c_int = 0;
const MI_PROCESSOR_ARM7: c_int = 1;

const ERR_ID_MISMATCH: c_int = 3;
const ERR_RANGE: c_int = 4;
const ERR_NO_TABLE: c_int = 5;
const ERR_NO_SUCH: c_int = 6;
const ERR_NOT_IN_BUILD: c_int = 7;
const ERR_ARM7: c_int = 8;

/// `FSOverlayInfoHeader`: oito palavras; a última é compressed:24 | flag:8.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Y9Entry {
    id: u32,
    ram_address: u32,
    ram_size: u32,
    bss_size: u32,
    sinit_init: u32,
    sinit_init_end: u32,
    file_id: u32,
    compressed_and_flag: u32,
}

/// `FSOverlayInfo` do contrato host (header + target + FSFileID).
#[repr(C)]
#[derive(Debug, Default)]
struct OverlayInfo {
    header: Y9Entry,
    target: c_int,
    file_arc: u32,
    file_id: u32,
}

unsafe extern "C" {
    fn Arkeon_NitroOverlay_InstallTable(entries: *const Y9Entry, count: u32) -> c_int;
    fn Arkeon_NitroOverlay_Reset();
    fn Arkeon_NitroOverlay_IsResident(id: u32) -> c_int;
    fn Arkeon_NitroOverlay_IsCompiled(id: u32) -> c_int;
    fn Arkeon_NitroOverlay_LastError() -> c_int;
    fn Arkeon_NitroOverlay_LastDiagnosis() -> *const c_char;
    fn Arkeon_Pokeplatinum_ResetGameOverlayUnitGlobals();

    fn FS_LoadOverlayInfo(info: *mut OverlayInfo, target: c_int, id: u32) -> c_int;
    fn FS_LoadOverlay(target: c_int, id: u32) -> c_int;
    fn FS_UnloadOverlay(target: c_int, id: u32) -> c_int;
    fn FS_SetDefaultDMA(dma: u32) -> u32;

    fn Overlay_LoadByID(id: u32, load_type: c_int) -> c_int;
    fn Overlay_UnloadByID(id: u32);
    fn Overlay_GetLoadDestination(id: u32) -> c_int;

    fn Arkeon_ApplicationManager_RunOverlayProbe(
        overlay_id: u32,
        observed: *mut u32,
        resident_after: *mut u32,
    ) -> c_int;
}

/// Tabela sintética com `count` entradas em janelas Main RAM distintas.
fn synthetic_table(count: u32) -> Vec<Y9Entry> {
    (0..count)
        .map(|id| Y9Entry {
            id,
            ram_address: 0x021D_0000 + id * 0x1_0000,
            ram_size: 0x800,
            bss_size: 0x100,
            sinit_init: 0,
            sinit_init_end: 0,
            file_id: 200 + id,
            compressed_and_flag: 0,
        })
        .collect()
}

fn install(table: &[Y9Entry]) {
    unsafe {
        Arkeon_NitroOverlay_Reset();
        Arkeon_Pokeplatinum_ResetGameOverlayUnitGlobals();
    }
    let status = unsafe {
        Arkeon_NitroOverlay_InstallTable(table.as_ptr(), u32::try_from(table.len()).unwrap())
    };
    assert_eq!(status, 0, "a tabela sintética deve ser aceita");
}

fn parse_y9_table(entries: &[Y9Entry], processor: OverlayProcessor) -> NdsOverlayTable {
    let mut bytes = Vec::with_capacity(entries.len() * 32);
    for entry in entries {
        for word in [
            entry.id,
            entry.ram_address,
            entry.ram_size,
            entry.bss_size,
            entry.sinit_init,
            entry.sinit_init_end,
            entry.file_id,
            entry.compressed_and_flag,
        ] {
            bytes.extend_from_slice(&word.to_le_bytes());
        }
    }
    NdsOverlayTable::parse(processor, &bytes, 512)
        .expect("tabela y9 sintética estruturalmente válida")
}

fn last_diagnosis() -> String {
    unsafe { CStr::from_ptr(Arkeon_NitroOverlay_LastDiagnosis()) }
        .to_string_lossy()
        .into_owned()
}

fn resident(id: u32) -> bool {
    unsafe { Arkeon_NitroOverlay_IsResident(id) != 0 }
}

#[test]
fn build_registers_game_start_as_the_only_compiled_overlay() {
    let _guard = TEST_LOCK.lock().unwrap();
    assert_ne!(unsafe { Arkeon_NitroOverlay_IsCompiled(GAME_START) }, 0);
    assert_eq!(unsafe { Arkeon_NitroOverlay_IsCompiled(GAME_OPENING) }, 0);
    assert_eq!(unsafe { Arkeon_NitroOverlay_IsCompiled(0) }, 0);
}

#[test]
fn load_info_copies_the_cartridge_entry_and_file_id() {
    let _guard = TEST_LOCK.lock().unwrap();
    let mut table = synthetic_table(GAME_OPENING + 1);
    table[GAME_START as usize].compressed_and_flag = 0x0100_1234;
    install(&table);

    let mut info = OverlayInfo::default();
    assert_ne!(
        unsafe { FS_LoadOverlayInfo(&mut info, MI_PROCESSOR_ARM9, GAME_START) },
        0
    );
    assert_eq!(info.header, table[GAME_START as usize]);
    assert_eq!(info.target, MI_PROCESSOR_ARM9);
    assert_eq!((info.file_arc, info.file_id), (0, 200 + GAME_START));
}

#[test]
fn sdk_refuses_unknown_arm7_and_tableless_requests_with_diagnosis() {
    let _guard = TEST_LOCK.lock().unwrap();
    unsafe { Arkeon_NitroOverlay_Reset() };
    assert_eq!(unsafe { FS_LoadOverlay(MI_PROCESSOR_ARM9, GAME_START) }, 0);
    assert_eq!(unsafe { Arkeon_NitroOverlay_LastError() }, ERR_NO_TABLE);

    install(&synthetic_table(10));
    assert_eq!(unsafe { FS_LoadOverlay(MI_PROCESSOR_ARM9, 10) }, 0);
    assert_eq!(unsafe { Arkeon_NitroOverlay_LastError() }, ERR_NO_SUCH);
    assert!(last_diagnosis().contains("no such overlay"));

    assert_eq!(unsafe { FS_LoadOverlay(MI_PROCESSOR_ARM7, 0) }, 0);
    assert_eq!(unsafe { Arkeon_NitroOverlay_LastError() }, ERR_ARM7);
}

#[test]
fn overlay_missing_from_the_build_is_never_made_resident() {
    let _guard = TEST_LOCK.lock().unwrap();
    install(&synthetic_table(GAME_OPENING + 1));

    assert_eq!(
        unsafe { FS_LoadOverlay(MI_PROCESSOR_ARM9, GAME_OPENING) },
        0
    );
    assert_eq!(unsafe { Arkeon_NitroOverlay_LastError() }, ERR_NOT_IN_BUILD);
    assert!(last_diagnosis().contains("overlay 77"));
    assert!(last_diagnosis().contains("not compiled into this build"));
    assert!(!resident(GAME_OPENING));
}

#[test]
fn install_validates_id_order_and_address_range() {
    let _guard = TEST_LOCK.lock().unwrap();
    let mut table = synthetic_table(3);
    table[1].id = 2;
    assert_eq!(
        unsafe { Arkeon_NitroOverlay_InstallTable(table.as_ptr(), 3) },
        ERR_ID_MISMATCH
    );

    let mut table = synthetic_table(3);
    table[2].ram_address = 0xFFFF_FF00;
    assert_eq!(
        unsafe { Arkeon_NitroOverlay_InstallTable(table.as_ptr(), 3) },
        ERR_RANGE
    );
}

#[test]
fn typed_rust_bridge_installs_the_validated_y9_wire_fields() {
    let _guard = TEST_LOCK.lock().unwrap();
    let mut table = synthetic_table(3);
    table[1].compressed_and_flag = 0xAB00_1234;
    let parsed = parse_y9_table(&table, OverlayProcessor::Arm9);

    unsafe { Arkeon_NitroOverlay_Reset() };
    crate::nitro_overlay::install_arm9_overlay_table(&parsed)
        .expect("instalar a tabela ARM9 através da ponte Rust");

    let mut info = OverlayInfo::default();
    assert_ne!(
        unsafe { FS_LoadOverlayInfo(&mut info, MI_PROCESSOR_ARM9, 1) },
        0
    );
    assert_eq!(info.header, table[1]);
    assert_eq!((info.file_arc, info.file_id), (0, table[1].file_id));

    crate::nitro_overlay::reset_arm9_overlay_table();
    assert_eq!(unsafe { FS_LoadOverlay(MI_PROCESSOR_ARM9, 1) }, 0);
    assert_eq!(unsafe { Arkeon_NitroOverlay_LastError() }, ERR_NO_TABLE);
}

#[test]
fn typed_rust_bridge_rejects_wrong_processor_and_non_contiguous_ids() {
    let _guard = TEST_LOCK.lock().unwrap();
    let table = synthetic_table(3);

    let arm7 = parse_y9_table(&table, OverlayProcessor::Arm7);
    assert_eq!(
        crate::nitro_overlay::install_arm9_overlay_table(&arm7),
        Err(crate::nitro_overlay::OverlayTableInstallError::WrongProcessor(OverlayProcessor::Arm7))
    );

    let mut out_of_order = synthetic_table(3);
    out_of_order.swap(0, 1);
    let parsed = parse_y9_table(&out_of_order, OverlayProcessor::Arm9);
    unsafe { Arkeon_NitroOverlay_Reset() };
    assert_eq!(
        crate::nitro_overlay::install_arm9_overlay_table(&parsed),
        Err(
            crate::nitro_overlay::OverlayTableInstallError::NonContiguousId {
                index: 0,
                actual: 1,
            }
        )
    );
    assert_eq!(
        unsafe { FS_LoadOverlay(MI_PROCESSOR_ARM9, 1) },
        0,
        "a falha de validação Rust não pode deixar tabela parcialmente instalada"
    );
    assert_eq!(unsafe { Arkeon_NitroOverlay_LastError() }, ERR_NO_TABLE);
}

#[test]
fn original_game_overlay_loads_and_unloads_game_start() {
    let _guard = TEST_LOCK.lock().unwrap();
    install(&synthetic_table(GAME_OPENING + 1));

    let previous_dma = unsafe { FS_SetDefaultDMA(3) };
    assert_eq!(previous_dma, u32::MAX, "FS_DMA_NOT_USE no power-on");

    assert_eq!(unsafe { Overlay_GetLoadDestination(GAME_START) }, 0);
    assert_ne!(
        unsafe { Overlay_LoadByID(GAME_START, OVERLAY_LOAD_NORMAL) },
        0
    );
    assert!(resident(GAME_START));

    unsafe { Overlay_UnloadByID(GAME_START) };
    assert!(!resident(GAME_START));

    // Uma segunda carga reutiliza o slot liberado da região Main.
    assert_ne!(unsafe { Overlay_LoadByID(GAME_START, 1) }, 0);
    assert!(resident(GAME_START));
    assert_ne!(
        unsafe { FS_UnloadOverlay(MI_PROCESSOR_ARM9, GAME_START) },
        0
    );
    unsafe { Overlay_UnloadByID(GAME_START) };
    assert_eq!(unsafe { FS_SetDefaultDMA(previous_dma) }, 3);
}

#[test]
fn original_load_destination_classifies_itcm_dtcm_and_main_windows() {
    let _guard = TEST_LOCK.lock().unwrap();
    let mut table = synthetic_table(3);
    table[0].ram_address = 0x01FF_8000; // ITCM
    table[1].ram_address = 0x027E_0000; // DTCM de Platinum
    install(&table);

    assert_eq!(unsafe { Overlay_GetLoadDestination(0) }, 1);
    assert_eq!(unsafe { Overlay_GetLoadDestination(1) }, 2);
    assert_eq!(unsafe { Overlay_GetLoadDestination(2) }, 0);
}

#[test]
fn original_application_manager_keeps_game_start_resident_for_its_lifecycle() {
    let _guard = TEST_LOCK.lock().unwrap();
    install(&synthetic_table(GAME_OPENING + 1));

    let mut observed = [0_u32; 5];
    let mut resident_after = u32::MAX;
    let finished = unsafe {
        Arkeon_ApplicationManager_RunOverlayProbe(
            GAME_START,
            observed.as_mut_ptr(),
            &mut resident_after,
        )
    };

    assert!(finished > 0, "o manager deve concluir: {finished}");
    assert_eq!(&observed[..3], &[1, 1, 1], "INIT, MAIN e EXIT uma vez");
    assert_eq!(observed[3], 1, "overlay residente em INIT/MAIN/EXIT");
    assert_eq!(resident_after, 0, "EXIT descarrega o overlay");
}
