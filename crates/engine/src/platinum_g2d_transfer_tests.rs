//! `char_transfer.c`, `pltt_transfer.c` e `cell_transfer.c` originais de
//! Platinum (pret, revisão fixada) sobre o heap Platinum real e a camada NNS
//! g2d do host (`nns_g2d_host.c`), escrevendo na memória ARM9 da sessão. O
//! gerenciador de OAM do host é exercitado diretamente.
//!
//! Todos os dados são sintéticos; nenhum dado do jogo é usado.
//!
//! O esgotamento de intervalos/tarefas não é testado porque o original usa
//! `GF_ASSERT(FALSE)`, que aborta o processo no host.

#![allow(unsafe_code)]

use core::ffi::c_void;

use crate::ds_address_ffi::{bind_ds_address_api, with_active_session_mut};
use crate::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};
use crate::gx_obj_transfer_ffi::gx_obj_transfer_failure_count;
use crate::platinum_boot_ffi::bind_platinum_boot_api;

const HEAP_ID_APPLICATION: u32 = 3;
const VRAM_2D_MAIN: u32 = 1;
const VRAM_2D_SUB: u32 = 2;
const VRAM_3D_MAIN: u32 = 0;
const ADDR_NONE: u32 = 0xFFFF_FFFF;
const GX_OBJVRAMMODE_CHAR_1D_32K: u32 = 1 << 4;

#[repr(C)]
struct CharacterData {
    pixel_fmt: u32,
    h: i16,
    w: i16,
    mapping_type: u32,
    character_fmt: u32,
    sz_byte: u32,
    raw: *mut c_void,
}

#[repr(C)]
struct PaletteData {
    fmt: u32,
    sz_byte: u32,
    raw: *mut c_void,
    extended: i32,
}

#[repr(C)]
struct ImageProxy {
    attr: [u32; 3],
    location: [u32; 2],
}

#[repr(C)]
struct CharTemplate {
    max_tasks: i32,
    size_main: i32,
    size_sub: i32,
    heap: u32,
}

#[repr(C)]
struct CharTaskTemplate {
    data: *mut CharacterData,
    vram_type: u32,
    resource_id: u32,
    at_end: i32,
}

#[repr(C)]
struct PlttTaskTemplate {
    data: *mut PaletteData,
    vram_type: u32,
    pltt_index: u32,
    resource_id: u32,
}

#[repr(C)]
#[derive(Default)]
struct OamArea {
    from: u16,
    to: u16,
    current: u16,
}

#[repr(C)]
#[derive(Default)]
struct OamManager {
    kind: u32,
    attr_area: OamArea,
    affine_area: OamArea,
    guid: u16,
    pad: u16,
    fast: i32,
    z_step: i32,
}

#[repr(C)]
struct OamAttr {
    attr0: u16,
    attr1: u16,
    attr2: u16,
    affine: u16,
}

#[repr(C)]
struct Mtx22 {
    m00: i32,
    m01: i32,
    m10: i32,
    m11: i32,
}

unsafe extern "C" {
    fn CharTransfer_InitWithVramModes(t: *const CharTemplate, main: u32, sub: u32);
    fn CharTransfer_Free();
    fn CharTransfer_ClearBuffers();
    fn CharTransfer_Request(t: *const CharTaskTemplate) -> i32;
    fn CharTransfer_GetImageProxy(id: i32) -> *mut ImageProxy;
    fn PlttTransfer_Init(capacity: i32, heap: u32);
    fn PlttTransfer_Free();
    fn PlttTransfer_RequestWholeRange(t: *const PlttTaskTemplate) -> i32;
    fn PlttTransfer_GetPaletteProxy(id: i32) -> *const [u32; 4];
    fn VramTransfer_New(capacity: u32, heap: u32);
    fn VramTransfer_Free();
    fn VramTransfer_Process();
    fn CellTransfer_New(capacity: i32, heap: u32) -> *mut c_void;
    fn CellTransfer_Update();
    fn CellTransfer_Free(states: *mut c_void);
    fn NNS_G2dGetImageLocation(proxy: *const ImageProxy, kind: u32) -> u32;
    fn NNS_G2dInitImageProxy(proxy: *mut ImageProxy);
    fn NNS_G2dLoadImage2DMapping(
        data: *const CharacterData,
        base: u32,
        kind: u32,
        proxy: *mut ImageProxy,
    );
    fn NNS_G2dGetNewCellTransferStateHandle() -> u32;
    fn Arkeon_NNS_G2dCellTransferProbe() -> i32;
    fn NNS_G2dFreeCellTransferStateHandle(handle: u32);
    fn NNSi_G2dInitCellTransferState(
        handle: u32,
        dst_3d: u32,
        dst_main: u32,
        dst_sub: u32,
        dst_size: u32,
        src_ncgr: *const c_void,
        src_ncbr: *const c_void,
        src_size: u32,
    );
    fn NNS_G2dSetCellTransferStateRequested(handle: u32, src_offset: u32, size: u32);
    fn Arkeon_NNS_G2dMarkCellTransferStateDrawn(handle: u32, engine: u32) -> i32;
    fn Arkeon_NNS_G2dRejectedCount() -> u32;
    fn NNS_G2dGetNewOamManagerInstance(
        m: *mut OamManager,
        from_obj: u16,
        num_obj: u16,
        from_affine: u16,
        num_affine: u16,
        kind: u32,
    ) -> i32;
    fn NNS_G2dEntryOamManagerOamWithAffineIdx(
        m: *mut OamManager,
        oam: *const OamAttr,
        affine_idx: u16,
    ) -> i32;
    fn NNS_G2dEntryOamManagerAffine(m: *mut OamManager, mtx: *const Mtx22) -> u16;
    fn NNS_G2dApplyAndResetOamManagerBuffer(m: *mut OamManager) -> i32;
    fn Arkeon_GX_CopyOAM(engine: i32, source: *const c_void, offset: u32, size: u32);
    fn RenderOam_Init(
        main_oam_start: i32,
        main_oam_count: i32,
        main_affine_start: i32,
        main_affine_count: i32,
        sub_oam_start: i32,
        sub_oam_count: i32,
        sub_affine_start: i32,
        sub_affine_count: i32,
        heap_id: i32,
    );
    fn RenderOam_Transfer();
    fn RenderOam_InitSurface(
        surface: *mut Surface,
        view: *mut ViewRect,
        surface_type: u32,
        renderer: *mut Renderer,
    );
    fn RenderOam_Free();
}

fn read_guest(address: u32, output: &mut [u8]) {
    with_active_session_mut(|session, _| {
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
fn original_transfer_managers_write_obj_vram_palette_and_oam_through_g2d_host() {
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
    // SAFETY: o lock serializa o estado global; nenhum código C está em execução.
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
    let session_ptr: *mut GuestMemorySession = &mut session;
    // SAFETY: as duas vinculações apontam para a mesma sessão, que vive até o
    // fim do teste; os acessos são sequenciais na mesma thread. Variáveis
    // separadas garantem a liberação em ordem inversa (pilha de vinculações).
    let _ds_binding = unsafe { bind_ds_address_api(&mut *session_ptr, GuestMemoryDomain::Arm9) };
    let _boot_binding = unsafe { bind_platinum_boot_api(&mut *session_ptr) };
    let failures = gx_obj_transfer_failure_count();
    let rejected = unsafe { Arkeon_NNS_G2dRejectedCount() };
    let free_before = HeapExp_FndGetTotalFreeSize(HEAP_ID_APPLICATION);

    let mut tiles: Vec<u8> = (0..64_u8)
        .map(|v| v.wrapping_mul(3).wrapping_add(1))
        .collect();
    let mut char_data = CharacterData {
        pixel_fmt: 3,
        h: 1,
        w: 2,
        mapping_type: 0,
        character_fmt: 0,
        sz_byte: 64,
        raw: tiles.as_mut_ptr().cast(),
    };
    // PlttTransfer_RequestWholeRange recebe duas paletas de 16 cores u16: 64 bytes.
    let mut colors: Vec<u8> = (0..64_u8).map(|v| 0xA0 ^ v).collect();
    let mut palette = PaletteData {
        fmt: 3,
        sz_byte: 64,
        raw: colors.as_mut_ptr().cast(),
        extended: 0,
    };

    // SAFETY: os módulos originais usam o heap vinculado; os buffers de origem
    // vivem até VramTransfer_Process / o fim do teste.
    unsafe {
        let template = CharTemplate {
            max_tasks: 4,
            size_main: 0x8000,
            size_sub: 0x4000,
            heap: HEAP_ID_APPLICATION,
        };
        CharTransfer_InitWithVramModes(
            &template,
            GX_OBJVRAMMODE_CHAR_1D_32K,
            GX_OBJVRAMMODE_CHAR_1D_32K,
        );
        assert_eq!(
            crate::platinum_gx_ffi::gx_get_obj_vram_mode_char(),
            GX_OBJVRAMMODE_CHAR_1D_32K,
            "CharTransfer_Init programa o modo 1D no DISPCNT"
        );

        // O jogo chama ClearBuffers após Init: é aqui que as capacidades de VRAM
        // vêm dos bancos OBJ mapeados (GX_GetBankForOBJ / GX_GetBankForSubOBJ).
        CharTransfer_ClearBuffers();

        let task = CharTaskTemplate {
            data: &mut char_data,
            vram_type: VRAM_2D_MAIN,
            resource_id: 7,
            at_end: 0,
        };
        assert_eq!(CharTransfer_Request(&task), 1);
        let proxy = CharTransfer_GetImageProxy(7);
        assert!(!proxy.is_null());
        let location = NNS_G2dGetImageLocation(proxy, VRAM_2D_MAIN);
        assert_ne!(location, ADDR_NONE);
        assert_eq!(NNS_G2dGetImageLocation(proxy, VRAM_2D_SUB), ADDR_NONE);
        let mut chars = [0_u8; 64];
        read_guest(0x0640_0000 + location, &mut chars);
        assert_eq!(&chars[..], &tiles[..], "tiles 1D gravados no OBJ principal");

        PlttTransfer_Init(4, HEAP_ID_APPLICATION);
        let ptask = PlttTaskTemplate {
            data: &mut palette,
            vram_type: VRAM_2D_MAIN,
            pltt_index: 2,
            resource_id: 9,
        };
        assert_eq!(PlttTransfer_RequestWholeRange(&ptask), 1);
        let pproxy = PlttTransfer_GetPaletteProxy(9);
        assert!(!pproxy.is_null());
        let pal_location = (*pproxy)[2]; // vramLocation[0]
        assert_ne!(pal_location, ADDR_NONE);
        let mut pal = [0_u8; 64];
        read_guest(0x0500_0200 + pal_location, &mut pal);
        assert_eq!(
            &pal[..],
            &colors[..],
            "paleta gravada na paleta OBJ principal"
        );

        // Mapeamento 2D: linhas de tiles com passo de 0x400 bytes.
        let mut proxy2d = ImageProxy {
            attr: [0; 3],
            location: [0; 2],
        };
        NNS_G2dInitImageProxy(&mut proxy2d);
        let char2d = CharacterData {
            h: 2,
            w: 1,
            sz_byte: 64,
            ..char_data_copy(&mut tiles)
        };
        NNS_G2dLoadImage2DMapping(&char2d, 0x2000, VRAM_2D_SUB, &mut proxy2d);
        assert_eq!(NNS_G2dGetImageLocation(&proxy2d, VRAM_2D_SUB), 0x2000);
        let mut row0 = [0_u8; 32];
        let mut row1 = [0_u8; 32];
        read_guest(0x0660_2000, &mut row0);
        read_guest(0x0660_2400, &mut row1);
        assert_eq!(&row0[..], &tiles[..32]);
        assert_eq!(&row1[..], &tiles[32..]);

        // Destino sem OBJ (3D) é recusado e contado, não ignorado.
        NNS_G2dLoadImage2DMapping(&char_data, 0, VRAM_3D_MAIN, &mut proxy2d);
        assert_eq!(Arkeon_NNS_G2dRejectedCount(), rejected + 1);

        // Gerenciador de estados de célula -> fila de VramTransfer -> VRAM.
        VramTransfer_New(4, HEAP_ID_APPLICATION);
        let states = CellTransfer_New(4, HEAP_ID_APPLICATION);
        let handle = NNS_G2dGetNewCellTransferStateHandle();
        assert_ne!(handle, 0xFFFF_FFFF);
        let cell = [0xC0_u8, 0xC1, 0xC2, 0xC3];
        NNSi_G2dInitCellTransferState(
            handle,
            ADDR_NONE,
            0x1000,
            ADDR_NONE,
            4,
            cell.as_ptr().cast(),
            core::ptr::null(),
            cell.len() as u32,
        );
        NNS_G2dSetCellTransferStateRequested(handle, 0, cell.len() as u32);
        assert_eq!(
            Arkeon_NNS_G2dMarkCellTransferStateDrawn(handle, VRAM_2D_MAIN),
            1,
            "the main OBJ engine must mark the cell as drawn before transfer"
        );
        CellTransfer_Update();
        let mut before = [0xFF_u8; 4];
        read_guest(0x0640_1000, &mut before);
        assert_eq!(before, [0; 4], "nada é escrito antes do V-blank");
        VramTransfer_Process();
        let mut after = [0_u8; 4];
        read_guest(0x0640_1000, &mut after);
        assert_eq!(after, cell);
        NNS_G2dFreeCellTransferStateHandle(handle);
        CellTransfer_Free(states);
        VramTransfer_Free();

        // SAFETY: o probe também usa o gerenciador C global; ele roda dentro
        // deste teste, que mantém IRQ_CONTROL_TEST_LOCK, e após liberar a
        // tabela heap-backed usada pelo teste de integração acima.
        let cell_transfer_probe = unsafe { Arkeon_NNS_G2dCellTransferProbe() };
        assert_eq!(
            cell_transfer_probe, 0,
            "NNS G2D cell transfer probe stage {cell_transfer_probe}"
        );

        PlttTransfer_Free();
        CharTransfer_Free();
    }

    assert_eq!(
        HeapExp_FndGetTotalFreeSize(HEAP_ID_APPLICATION),
        free_before,
        "os módulos devolvem tudo que alocaram no heap"
    );
    assert_eq!(gx_obj_transfer_failure_count(), failures);

    // Gerenciador de OAM: atributos, grupo afim e linhas não usadas ocultas.
    // SAFETY: estruturas repr(C) que espelham o layout do shim nnsys.h.
    unsafe {
        let mut manager = OamManager::default();
        assert_eq!(
            NNS_G2dGetNewOamManagerInstance(&mut manager, 0, 4, 0, 2, 0),
            1
        );
        let mtx = Mtx22 {
            m00: 0x1000,
            m01: 0x0800,
            m10: -0x0800,
            m11: 0x2000,
        };
        let first = NNS_G2dEntryOamManagerAffine(&mut manager, &mtx);
        let second = NNS_G2dEntryOamManagerAffine(&mut manager, &mtx);
        assert_eq!((first, second), (0, 1));
        let oam = OamAttr {
            attr0: 0x0100 | 10,
            attr1: 0x0005,
            attr2: 0x0030,
            affine: 0,
        };
        assert_eq!(
            NNS_G2dEntryOamManagerOamWithAffineIdx(&mut manager, &oam, second),
            1
        );
        assert_eq!(NNS_G2dApplyAndResetOamManagerBuffer(&mut manager), 1);
        assert_eq!(manager.attr_area.current, 0);
        assert_eq!(manager.affine_area.current, 0);
    }
    let mut row0 = [0_u8; 6];
    let mut row1 = [0_u8; 2];
    read_guest(0x0700_0000, &mut row0);
    read_guest(0x0700_0008, &mut row1);
    assert_eq!(u16::from_le_bytes([row0[0], row0[1]]), 0x010A);
    assert_eq!(
        u16::from_le_bytes([row0[2], row0[3]]),
        0x0005 | (1 << 9),
        "o índice afim entra nos bits 9-13 de attr1"
    );
    assert_eq!(u16::from_le_bytes([row0[4], row0[5]]), 0x0030);
    assert_eq!(
        u16::from_le_bytes(row1),
        0x0200,
        "linha sem uso fica oculta"
    );
    let mut affine = [0_u8; 2];
    for (k, expected) in [0x0100_u16, 0x0080, 0xFF80, 0x0200].into_iter().enumerate() {
        read_guest(0x0700_0000 + (k as u32) * 8 + 6, &mut affine);
        assert_eq!(
            u16::from_le_bytes(affine),
            expected,
            "PA/PB/PC/PD do grupo 0"
        );
        read_guest(0x0700_0000 + (4 + k as u32) * 8 + 6, &mut affine);
        assert_eq!(
            u16::from_le_bytes(affine),
            expected,
            "PA/PB/PC/PD do grupo 1"
        );
    }
    assert_eq!(gx_obj_transfer_failure_count(), failures);

    // SAFETY: nenhuma rotina C está em execução; a Main RAM ainda está viva.
    unsafe { crate::platinum_machine_reset::reset_platinum_machine_globals() };
    drop(guest_ram);
}

fn char_data_copy(tiles: &mut [u8]) -> CharacterData {
    CharacterData {
        pixel_fmt: 3,
        h: 1,
        w: 1,
        mapping_type: 0,
        character_fmt: 0,
        sz_byte: 32,
        raw: tiles.as_mut_ptr().cast(),
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Vec3 {
    x: i32,
    y: i32,
    z: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ViewRect {
    top_left: Vec3,
    size: Vec3,
}

#[repr(C)]
struct CellData {
    num_oam: u16,
    attr: u16,
    oam: *mut c_void,
    rect: [i16; 4], // maxX, maxY, minX, minY
    sphere: i16,
    pad: i16,
}

#[repr(C)]
struct Mtx32 {
    m: [i32; 6], // _00 _01 _10 _11 _20 _21
}

#[repr(C)]
struct Surface {
    view: ViewRect,
    oam_register: *const c_void,
    affine_register: *const c_void,
    culling: *const c_void,
    kind: u32,
    next: *mut Surface,
}

#[repr(C)]
struct Renderer {
    z_offset: i32,
    targets: [*mut Surface; 4],
    num_targets: u32,
    image: *mut c_void,
    palette: *mut c_void,
}

unsafe extern "C" {
    fn InitRenderer(renderer: *mut Renderer, z_offset: i32);
    fn InitRenderSurface(
        surface: *mut Surface,
        view: *mut ViewRect,
        oam: *const c_void,
        affine: *const c_void,
        culling: *const c_void,
        kind: u32,
        renderer: *mut Renderer,
    );
    fn SetRenderSurfaceViewRect(surface: *mut Surface, view: *mut ViewRect);
    fn IsObjectInView(cell: *const CellData, coords: *const Mtx32, view: *const ViewRect) -> i32;
}

#[test]
fn original_render_view_registers_surfaces_and_culls_by_bounding_rect() {
    const ONE: i32 = 0x1000;
    // SAFETY: estruturas repr(C) espelham o shim nnsys.h; todas vivem no teste.
    unsafe {
        let mut renderer: Renderer = core::mem::zeroed();
        InitRenderer(&mut renderer, 5 * ONE);
        assert_eq!(renderer.z_offset, 5 * ONE);
        assert_eq!(renderer.num_targets, 0);

        let mut view = ViewRect {
            top_left: Vec3::default(),
            size: Vec3 {
                x: 256 * ONE,
                y: 192 * ONE,
                z: 0,
            },
        };
        let mut surface: Surface = core::mem::zeroed();
        let oam_marker = 1_u8;
        let affine_marker = 2_u8;
        let culling_marker = 3_u8;
        let oam_marker_ptr = (&oam_marker as *const u8).cast::<c_void>();
        let affine_marker_ptr = (&affine_marker as *const u8).cast::<c_void>();
        let culling_marker_ptr = (&culling_marker as *const u8).cast::<c_void>();
        InitRenderSurface(
            &mut surface,
            &mut view,
            oam_marker_ptr,
            affine_marker_ptr,
            culling_marker_ptr,
            1,
            &mut renderer,
        );
        assert_eq!(renderer.num_targets, 1);
        assert_eq!(renderer.targets[0], &mut surface as *mut _);
        assert_eq!(
            (
                surface.kind,
                surface.oam_register,
                surface.affine_register,
                surface.culling
            ),
            (1, oam_marker_ptr, affine_marker_ptr, culling_marker_ptr)
        );

        // Sem renderer, a superfície só é preenchida.
        let mut lone: Surface = core::mem::zeroed();
        InitRenderSurface(
            &mut lone,
            &mut view,
            core::ptr::null(),
            core::ptr::null(),
            core::ptr::null(),
            2,
            core::ptr::null_mut(),
        );
        assert_eq!(renderer.num_targets, 1);
        view.top_left.x = 100 * ONE;
        SetRenderSurfaceViewRect(&mut lone, &mut view);
        assert_eq!(lone.view.top_left.x, 100 * ONE);

        // Célula com retângulo 16x16 em torno da origem, identidade 2x2.
        let cell = CellData {
            num_oam: 1,
            attr: 1,
            oam: core::ptr::null_mut(),
            rect: [8, 8, -8, -8],
            sphere: 0,
            pad: 0,
        };
        let at = |x: i32, y: i32| Mtx32 {
            m: [ONE, 0, 0, ONE, x * ONE, y * ONE],
        };
        let screen = ViewRect {
            top_left: Vec3::default(),
            size: Vec3 {
                x: 256 * ONE,
                y: 192 * ONE,
                z: 0,
            },
        };
        assert_eq!(IsObjectInView(&cell, &at(128, 96), &screen), 1);
        assert_eq!(
            IsObjectInView(&cell, &at(300, 96), &screen),
            0,
            "à direita da tela"
        );
        assert_eq!(
            IsObjectInView(&cell, &at(128, -40), &screen),
            0,
            "acima da tela"
        );
        assert_eq!(
            IsObjectInView(&cell, &at(0, 0), &screen),
            1,
            "sobrepõe o canto"
        );
    }
}

#[test]
fn original_render_oam_lifecycle_transfers_and_clears_both_engines() {
    use arkeon_ds_services::os_arena_ffi::{
        Arkeon_ConfigurePlatinumMainArena, OS_InitArena, bind_platinum_main_arena_backing,
    };
    use arkeon_ds_services::platinum_arm9_memory::PLATINUM_ARM9_MAIN_ARENA_HI;
    use arkeon_ds_services::platinum_heap_ffi::{
        Arkeon_InitializePlatinumHeapSystem, HeapExp_FndGetTotalFreeSize,
    };
    use arkeon_ds_services::shared_memory::SharedMemoryBacking;

    const OAM_BYTES: usize = 128 * 8;
    const MAIN_OAM: u32 = 0x0700_0000;
    const SUB_OAM: u32 = 0x0700_0400;

    let _guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // SAFETY: o lock serializa os estados globais C/Rust antes da nova sessão.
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
    let session_ptr: *mut GuestMemorySession = &mut session;
    // SAFETY: ambas as vinculações apontam para a mesma sessão viva até o fim.
    let _ds_binding = unsafe { bind_ds_address_api(&mut *session_ptr, GuestMemoryDomain::Arm9) };
    let _boot_binding = unsafe { bind_platinum_boot_api(&mut *session_ptr) };

    let free_before = HeapExp_FndGetTotalFreeSize(HEAP_ID_APPLICATION);
    let failures_before = gx_obj_transfer_failure_count();
    let dirty_oam = [0xA5_u8; OAM_BYTES];

    // SAFETY: os buffers vivem durante as cópias síncronas e a sessão ARM9 está ligada.
    unsafe {
        Arkeon_GX_CopyOAM(0, dirty_oam.as_ptr().cast(), 0, OAM_BYTES as u32);
        Arkeon_GX_CopyOAM(1, dirty_oam.as_ptr().cast(), 0, OAM_BYTES as u32);

        // Usa os managers originais do jogo: main e sub com intervalos independentes.
        RenderOam_Init(0, 4, 1, 4, 0, 4, 0, 4, HEAP_ID_APPLICATION as i32);
        RenderOam_Transfer();
    }

    let mut attr0 = [0_u8; 2];
    read_guest(MAIN_OAM + 4 * 8, &mut attr0);
    assert_eq!(
        u16::from_le_bytes(attr0),
        0x0200,
        "a primeira linha gerenciada da tela principal deve ficar oculta"
    );
    read_guest(SUB_OAM, &mut attr0);
    assert_eq!(
        u16::from_le_bytes(attr0),
        0x0200,
        "a primeira linha gerenciada da tela secundária deve ficar oculta"
    );
    read_guest(MAIN_OAM, &mut attr0);
    assert_eq!(
        attr0, [0xA5; 2],
        "linhas fora do intervalo mantêm o conteúdo"
    );

    // Conecta as superfícies de renderer às callbacks dos managers OAM originais.
    // As duas superfícies usam a mesma viewport DS e cada engine grava na sua
    // própria área OAM/affine, por meio dos callbacks instalados por render_oam.c.
    let mut renderer: Renderer = unsafe { core::mem::zeroed() };
    let mut main_surface: Surface = unsafe { core::mem::zeroed() };
    let mut sub_surface: Surface = unsafe { core::mem::zeroed() };
    let mut view = ViewRect {
        top_left: Vec3::default(),
        size: Vec3 {
            x: 256 * 0x1000,
            y: 192 * 0x1000,
            z: 0,
        },
    };
    unsafe {
        InitRenderer(&mut renderer, 5 * 0x1000);
        RenderOam_InitSurface(&mut main_surface, &mut view, 1, &mut renderer);
        RenderOam_InitSurface(&mut sub_surface, &mut view, 2, &mut renderer);
    }
    assert_eq!(renderer.num_targets, 2, "main e sub devem ser registradas");
    assert_eq!(renderer.targets[0], &mut main_surface as *mut _);
    assert_eq!(renderer.targets[1], &mut sub_surface as *mut _);
    assert_eq!(main_surface.kind, 1);
    assert_eq!(sub_surface.kind, 2);
    assert!(!main_surface.oam_register.is_null());
    assert!(!main_surface.affine_register.is_null());
    assert!(!main_surface.culling.is_null());
    assert!(!sub_surface.oam_register.is_null());
    assert!(!sub_surface.affine_register.is_null());
    assert!(!sub_surface.culling.is_null());

    // Assinaturas correspondem a NNSG2dOamRegisterFunction e
    // NNSG2dAffineRegisterFunction no shim NNS, com BOOL host de 32 bits.
    type OamRegister = unsafe extern "C" fn(*const OamAttr, u16, i32) -> i32;
    type AffineRegister = unsafe extern "C" fn(*const Mtx22) -> u16;
    let main_oam_register: OamRegister = unsafe { core::mem::transmute(main_surface.oam_register) };
    let sub_oam_register: OamRegister = unsafe { core::mem::transmute(sub_surface.oam_register) };
    let main_affine_register: AffineRegister =
        unsafe { core::mem::transmute(main_surface.affine_register) };
    let sub_affine_register: AffineRegister =
        unsafe { core::mem::transmute(sub_surface.affine_register) };

    let matrix = Mtx22 {
        m00: 0x1000,
        m01: 0x0800,
        m10: -0x0800,
        m11: 0x2000,
    };
    let main_affine_index = unsafe { main_affine_register(&matrix) };
    let sub_affine_index = unsafe { sub_affine_register(&matrix) };
    assert_eq!((main_affine_index, sub_affine_index), (1, 0));

    let main_oam = OamAttr {
        attr0: 0x0100 | 10,
        attr1: 0x0005,
        attr2: 0x0030,
        affine: 0,
    };
    let sub_oam = OamAttr {
        attr0: 0x0100 | 20,
        attr1: 0x0007,
        attr2: 0x0040,
        affine: 0,
    };
    assert_eq!(
        unsafe { main_oam_register(&main_oam, main_affine_index, 0) },
        1
    );
    assert_eq!(
        unsafe { sub_oam_register(&sub_oam, sub_affine_index, 0) },
        1
    );
    unsafe { RenderOam_Transfer() };

    let mut main_row = [0_u8; 6];
    let mut sub_row = [0_u8; 6];
    read_guest(MAIN_OAM + 4 * 8, &mut main_row);
    read_guest(SUB_OAM, &mut sub_row);
    assert_eq!(u16::from_le_bytes([main_row[0], main_row[1]]), 0x010A);
    assert_eq!(
        u16::from_le_bytes([main_row[2], main_row[3]]),
        0x0005 | (1 << 9),
        "a callback da superfície principal deve usar o affine reservado no main"
    );
    assert_eq!(u16::from_le_bytes([main_row[4], main_row[5]]), 0x0030);
    assert_eq!(u16::from_le_bytes([sub_row[0], sub_row[1]]), 0x0114);
    assert_eq!(
        u16::from_le_bytes([sub_row[2], sub_row[3]]),
        0x0007,
        "a callback da superfície secundária deve usar o affine reservado no sub"
    );
    assert_eq!(u16::from_le_bytes([sub_row[4], sub_row[5]]), 0x0040);

    let mut affine_word = [0_u8; 2];
    for (index, expected) in [0x0100_u16, 0x0080, 0xFF80, 0x0200].into_iter().enumerate() {
        read_guest(MAIN_OAM + (4 + index as u32) * 8 + 6, &mut affine_word);
        assert_eq!(u16::from_le_bytes(affine_word), expected, "main affine");
        read_guest(SUB_OAM + (index as u32) * 8 + 6, &mut affine_word);
        assert_eq!(u16::from_le_bytes(affine_word), expected, "sub affine");
    }

    // RenderOam_Free chama os providers Utility_Clear2D* por ABI; cada um limpa 1 KiB.
    unsafe { RenderOam_Free() };

    let mut main_image = [0_u8; OAM_BYTES];
    let mut sub_image = [0_u8; OAM_BYTES];
    read_guest(MAIN_OAM, &mut main_image);
    read_guest(SUB_OAM, &mut sub_image);
    for (engine, image) in [("main", &main_image), ("sub", &sub_image)] {
        let (words, remainder) = image.as_chunks::<2>();
        assert!(
            remainder.is_empty(),
            "{engine} OAM image must be halfword aligned"
        );
        for (index, word) in words.iter().enumerate() {
            assert_eq!(
                u16::from_le_bytes(*word),
                0x02C0,
                "{engine} OAM halfword {index} não recebeu o padrão de limpeza"
            );
        }
    }
    assert_eq!(
        HeapExp_FndGetTotalFreeSize(HEAP_ID_APPLICATION),
        free_before,
        "RenderOam_Init/Free devolvem a alocação do manager ao heap"
    );
    assert_eq!(
        gx_obj_transfer_failure_count(),
        failures_before,
        "o ciclo OAM não deve perder nenhuma escrita na sessão"
    );

    // SAFETY: nenhuma rotina C está em execução e os backings ainda estão vivos.
    unsafe { crate::platinum_machine_reset::reset_platinum_machine_globals() };
    drop(guest_ram);
}
