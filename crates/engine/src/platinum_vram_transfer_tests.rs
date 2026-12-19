//! `src/vram_transfer.c` original de Platinum (pret, revisão fixada) sobre o
//! heap Platinum real e a fila NNS Gfd do host, escrevendo na memória ARM9 da
//! sessão: `VramTransfer_New`, `VramTransfer_Request`, `VramTransfer_Process`
//! e `VramTransfer_Free`.
//!
//! Todos os dados são sintéticos; nenhum dado do jogo é usado.
//!
//! O estouro da fila não é testado porque o original usa `GF_ASSERT(FALSE)`,
//! que aborta o processo no host.

#![allow(unsafe_code)]

use core::ffi::c_void;

use crate::ds_address_ffi::{bind_ds_address_api, with_active_session_mut};
use crate::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};
use crate::gx_obj_transfer_ffi::gx_obj_transfer_failure_count;

// include/constants/heap.h na revisão fixada.
const HEAP_ID_APPLICATION: u32 = 3;

// NNS_GFD_DST_TYPE em crates/pokeplatinum/shims/nnsys.h (ordem do SDK).
const NNS_GFD_DST_3D_CLRIMG_COLOR: u32 = 2;
const NNS_GFD_DST_2D_OBJ_PLTT_MAIN: u32 = 14;
const NNS_GFD_DST_2D_OBJ_OAM_MAIN: u32 = 18;
const NNS_GFD_DST_2D_OBJ_CHAR_MAIN: u32 = 19;
const NNS_GFD_DST_2D_OBJ_CHAR_SUB: u32 = 35;

unsafe extern "C" {
    fn VramTransfer_New(capacity: u32, heap_id: u32);
    fn VramTransfer_Free();
    fn VramTransfer_Request(kind: u32, dest_addr: u32, buf: *mut c_void, size: u32) -> i32;
    fn VramTransfer_Process();
}

fn read_guest(address: u32, output: &mut [u8]) {
    with_active_session_mut(|session, domain| {
        assert_eq!(domain, GuestMemoryDomain::Arm9);
        session
            .read(GuestMemoryDomain::Arm9, GuestAddress::new(address), output)
            .unwrap();
    })
    .expect("sessão ARM9 ativa");
}

fn map_bank(session: &mut GuestMemorySession, vramcnt_address: u32, value: u8) {
    session
        .write(
            GuestMemoryDomain::Arm9,
            GuestAddress::new(vramcnt_address),
            &[value],
        )
        .unwrap();
}

#[test]
fn original_vram_transfer_queues_per_frame_and_writes_session_memory() {
    use arkeon_ds_services::os_arena_ffi::{
        Arkeon_ConfigurePlatinumMainArena, OS_InitArena, bind_platinum_main_arena_backing,
    };
    use arkeon_ds_services::platinum_arm9_memory::PLATINUM_ARM9_MAIN_ARENA_HI;
    use arkeon_ds_services::platinum_heap_ffi::{
        Arkeon_InitializePlatinumHeapSystem, HeapExp_FndGetTotalFreeSize,
    };
    use arkeon_ds_services::shared_memory::SharedMemoryBacking;

    let _guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // SAFETY: o lock serializa todo estado global do boot; nenhum código C de
    // Platinum está em execução.
    unsafe { crate::platinum_machine_reset::reset_platinum_machine_globals() };

    let main_low = 0x0210_0000;
    let capacity = (PLATINUM_ARM9_MAIN_ARENA_HI - main_low) as usize;
    assert_eq!(
        Arkeon_ConfigurePlatinumMainArena(main_low, PLATINUM_ARM9_MAIN_ARENA_HI, 32),
        1
    );
    let guest_ram =
        SharedMemoryBacking::try_new(capacity + 0x1000, 64).expect("Main RAM guest sintética");
    assert!(bind_platinum_main_arena_backing(
        guest_ram.subrange(0x1000, capacity).expect("Main Arena")
    ));
    OS_InitArena();
    assert_eq!(Arkeon_InitializePlatinumHeapSystem(0), 1);

    let mut session = GuestMemorySession::new(4096, 4096);
    map_bank(&mut session, 0x0400_0240, 0x82); // VRAM A: OBJ principal.
    map_bank(&mut session, 0x0400_0243, 0x84); // VRAM D: OBJ da sub.
    let binding = bind_ds_address_api(&mut session, GuestMemoryDomain::Arm9);
    let failures = gx_obj_transfer_failure_count();
    let free_before = HeapExp_FndGetTotalFreeSize(HEAP_ID_APPLICATION);

    let mut tiles = [0x11_u8, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88];
    let mut colors = [0x1F_u8, 0x7C, 0xE0, 0x03];
    let mut oam = [0xA0_u8, 0xA1, 0xA2, 0xA3];
    let mut sub_tiles = [0xC1_u8, 0xC2, 0xC3, 0xC4];
    let mut second_frame = [0xEE_u8, 0xEF, 0xF0, 0xF1];

    // SAFETY: o gerenciador original usa o heap vinculado acima; os buffers de
    // origem vivem até VramTransfer_Process, como o contrato exige.
    unsafe {
        // Capacidade 4: o original aceita até capacidade-1 pedidos por quadro.
        VramTransfer_New(4, HEAP_ID_APPLICATION);
        assert!(
            HeapExp_FndGetTotalFreeSize(HEAP_ID_APPLICATION) < free_before,
            "o gerenciador e o array de tarefas ficam no heap informado"
        );

        assert_eq!(
            VramTransfer_Request(
                NNS_GFD_DST_2D_OBJ_CHAR_MAIN,
                0x20,
                tiles.as_mut_ptr().cast(),
                8
            ),
            1
        );
        assert_eq!(
            VramTransfer_Request(
                NNS_GFD_DST_2D_OBJ_PLTT_MAIN,
                0x40,
                colors.as_mut_ptr().cast(),
                4
            ),
            1
        );
        assert_eq!(
            VramTransfer_Request(
                NNS_GFD_DST_2D_OBJ_OAM_MAIN,
                0x08,
                oam.as_mut_ptr().cast(),
                4
            ),
            1
        );

        // Nada é escrito antes do Process (ponto de V-blank).
        let mut before = [0xFF_u8; 8];
        read_guest(0x0640_0020, &mut before);
        assert_eq!(before, [0; 8]);

        VramTransfer_Process();
        let mut chars = [0_u8; 8];
        let mut pal = [0_u8; 4];
        let mut oam_out = [0_u8; 4];
        read_guest(0x0640_0020, &mut chars);
        read_guest(0x0500_0240, &mut pal);
        read_guest(0x0700_0008, &mut oam_out);
        assert_eq!(chars, tiles);
        assert_eq!(pal, colors);
        assert_eq!(oam_out, oam);

        // Process zera o contador: um segundo quadro aceita pedidos de novo,
        // inclusive para a sub, e um tipo sem caminho real é recusado.
        assert_eq!(
            VramTransfer_Request(
                NNS_GFD_DST_2D_OBJ_CHAR_SUB,
                0,
                sub_tiles.as_mut_ptr().cast(),
                4
            ),
            1
        );
        assert_eq!(
            VramTransfer_Request(
                NNS_GFD_DST_3D_CLRIMG_COLOR,
                0,
                second_frame.as_mut_ptr().cast(),
                4
            ),
            0,
            "destino sem suporte real é recusado, não ignorado"
        );
        assert_eq!(
            VramTransfer_Request(
                NNS_GFD_DST_2D_OBJ_CHAR_MAIN,
                0x20,
                second_frame.as_mut_ptr().cast(),
                4
            ),
            1
        );
        VramTransfer_Process();

        let mut sub_out = [0_u8; 4];
        let mut overwritten = [0_u8; 8];
        read_guest(0x0660_0000, &mut sub_out);
        read_guest(0x0640_0020, &mut overwritten);
        assert_eq!(sub_out, sub_tiles);
        assert_eq!(
            overwritten,
            [0xEE, 0xEF, 0xF0, 0xF1, 0x55, 0x66, 0x77, 0x88],
            "o segundo quadro sobrescreve só os 4 primeiros bytes, em ordem"
        );

        VramTransfer_Free();
    }

    assert_eq!(
        HeapExp_FndGetTotalFreeSize(HEAP_ID_APPLICATION),
        free_before,
        "VramTransfer_Free devolve o gerenciador e o array de tarefas"
    );
    assert_eq!(
        gx_obj_transfer_failure_count(),
        failures,
        "nenhuma transferência OBJ/OAM falhou"
    );
    drop(binding);

    // SAFETY: nenhuma rotina C está em execução; a Main RAM ainda está viva.
    unsafe { crate::platinum_machine_reset::reset_platinum_machine_globals() };
    drop(guest_ram);
}
