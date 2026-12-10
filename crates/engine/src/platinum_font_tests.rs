//! Fontes originais de Platinum (font.c/font_manager.c/charcode.c e rotinas
//! de glifo de text.c do pret) sobre heaps Platinum reais e o NitroFS do
//! cartucho, na mesma sequência de `NitroMain`:
//! `Fonts_Init` e `Font_InitManager` para FONT_SYSTEM, FONT_MESSAGE e
//! FONT_UNOWN em HEAP_ID_APPLICATION, com acesso preguiçoso a glifos.
//!
//! As fontes são sintéticas (glifos e larguras inventados); nenhum dado do
//! jogo é usado.

#![allow(unsafe_code)]

use std::io::Cursor;

use crate::nitro_fs_ffi::tests::{synthetic_narc, synthetic_rom_with_graphic_narcs};
use crate::nitro_fs_ffi::{bind_nitro_fs_api, fs_init, nitro_fs_api_thread_failure_count};
use crate::nitro_fs_runtime::NitroFsRuntime;

// include/constants/heap.h, include/font.h e include/constants/charcode.h
// na revisão fixada.
const HEAP_ID_APPLICATION: u32 = 3;
const FONT_SYSTEM: u32 = 0;
const FONT_MESSAGE: u32 = 1;
const FONT_UNOWN: u32 = 3;
const FONTATTR_MAX_LETTER_HEIGHT: u8 = 1;
const FONTATTR_FG_COLOR: u8 = 5;
const FONTATTR_BG_COLOR: u8 = 6;
const FONTATTR_SHADOW_COLOR: u8 = 7;
const CHAR_FORMAT_ARG: u16 = 0xFFFE;
const CHAR_EOS: u16 = 0xFFFF;

/// Glifo 8x16 em 2bpp: 2 tiles de 16 bytes.
const GLYPH_SIZE: usize = 32;
const FONT_HEADER_SIZE: usize = 16;

#[repr(C)]
struct TextGlyph {
    gfx: [u8; 128],
    width: u8,
    height: u8,
}

unsafe extern "C" {
    fn Fonts_Init();
    fn Font_InitManager(font: u32, heap_id: u32);
    fn Font_UseImmediateGlyphAccess(font: u32, heap_id: u32);
    fn Font_UseLazyGlyphAccess(font: u32);
    fn Font_Free(font: u32);
    fn Font_TryLoadGlyph(font: u32, c: u16) -> *const TextGlyph;
    fn Font_CalcCharArrayWidth(font: u32, str: *const u16, letter_spacing: u32) -> u32;
    fn Font_GetAttribute(font: u8, attribute: u8) -> u8;
    fn Text_GenerateFontHalfRowLookupTable(fg: u8, bg: u8, shadow: u8);
}

/// Arquivo de fonte no layout lido por FontManager_Init: FontHeader, glifos
/// 2bpp a partir de `header.size` e tabela de larguras em `widthTableOffset`.
fn synthetic_font(seed: u8, widths: &[u8]) -> Vec<u8> {
    let glyphs = widths.len();
    let width_table = FONT_HEADER_SIZE + glyphs * GLYPH_SIZE;
    let mut font = Vec::with_capacity(width_table + glyphs);
    font.extend_from_slice(&(FONT_HEADER_SIZE as u32).to_le_bytes());
    font.extend_from_slice(&(width_table as u32).to_le_bytes());
    font.extend_from_slice(&(glyphs as u32).to_le_bytes());
    font.extend_from_slice(&[8, 16, 1, 2]);
    for glyph in 0..glyphs {
        for byte in 0..GLYPH_SIZE {
            font.push(
                seed.wrapping_mul(31)
                    .wrapping_add((glyph * 57 + byte * 13) as u8),
            );
        }
    }
    font.extend_from_slice(widths);
    font
}

/// Expansão 2bpp -> 4bpp de um tile 8x8, pelo formato documentado em
/// Text_GenerateFontHalfRowLookupTable/Text_DecompressGlyph.
fn expected_tile(tile: &[u8], fg: u16, bg: u16, shadow: u16) -> Vec<u8> {
    let colors = [0, fg, shadow, bg];
    let expand = |byte: u8| -> u16 {
        let i = usize::from(byte >> 6);
        let j = usize::from((byte >> 4) & 3);
        let k = usize::from((byte >> 2) & 3);
        let l = usize::from(byte & 3);
        (colors[l] << 12) | (colors[k] << 8) | (colors[j] << 4) | colors[i]
    };
    let mut out = Vec::with_capacity(32);
    let (rows, remainder) = tile.as_chunks::<2>();
    assert!(remainder.is_empty());
    for row in rows {
        let half_row = u16::from_le_bytes([row[0], row[1]]);
        out.extend_from_slice(&expand((half_row >> 8) as u8).to_le_bytes());
        out.extend_from_slice(&expand((half_row & 0xFF) as u8).to_le_bytes());
    }
    out
}

fn assert_glyph(glyph: &TextGlyph, font: &[u8], charcode: u16, width: u8) {
    let start = FONT_HEADER_SIZE + usize::from(charcode - 1) * GLYPH_SIZE;
    let tiles = &font[start..start + GLYPH_SIZE];
    assert_eq!(
        &glyph.gfx[0x00..0x20],
        &expected_tile(&tiles[..16], 1, 15, 2)[..]
    );
    assert_eq!(
        &glyph.gfx[0x40..0x60],
        &expected_tile(&tiles[16..], 1, 15, 2)[..]
    );
    assert_eq!(glyph.width, width);
    assert_eq!(glyph.height, 16);
}

#[test]
fn original_fonts_init_like_nitro_main_and_render_glyphs_from_the_cartridge() {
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

    let system = synthetic_font(1, &[5, 7, 3]);
    let message = synthetic_font(2, &[6, 4]);
    let subscreen = synthetic_font(3, &[2]);
    let unown = synthetic_font(4, &[8, 8, 8, 8]);
    let pl_font = synthetic_narc(&[&system, &message, &subscreen, &unown]);
    let poketch = synthetic_narc(&[b"unused"]);
    let mut reader = Cursor::new(synthetic_rom_with_graphic_narcs(&pl_font, &poketch));
    let mut runtime = NitroFsRuntime::new(&mut reader).expect("NitroFS sintético");
    let binding = bind_nitro_fs_api(&mut runtime);
    fs_init(1);
    let failures = nitro_fs_api_thread_failure_count();
    let free_before = HeapExp_FndGetTotalFreeSize(HEAP_ID_APPLICATION);

    // SAFETY: as rotinas originais usam o heap e o NitroFS vinculados acima;
    // os ponteiros retornados apontam para FontWork, válida até Font_Free.
    unsafe {
        // Sequência de NitroMain (src/main.c).
        Fonts_Init();
        Font_InitManager(FONT_SYSTEM, HEAP_ID_APPLICATION);
        Font_InitManager(FONT_MESSAGE, HEAP_ID_APPLICATION);
        Font_InitManager(FONT_UNOWN, HEAP_ID_APPLICATION);
        assert!(
            HeapExp_FndGetTotalFreeSize(HEAP_ID_APPLICATION) < free_before,
            "FontManager, larguras e NARC ficam no heap de aplicação"
        );

        // sFontAttributes original, registrado por Text_SetFontAttributesPtr.
        assert_eq!(Font_GetAttribute(FONT_SYSTEM as u8, FONTATTR_FG_COLOR), 1);
        assert_eq!(Font_GetAttribute(FONT_SYSTEM as u8, FONTATTR_BG_COLOR), 15);
        assert_eq!(
            Font_GetAttribute(FONT_SYSTEM as u8, FONTATTR_SHADOW_COLOR),
            2
        );
        assert_eq!(
            Font_GetAttribute(FONT_UNOWN as u8, FONTATTR_MAX_LETTER_HEIGHT),
            16
        );

        Text_GenerateFontHalfRowLookupTable(1, 15, 2);

        // Acesso preguiçoso (padrão do boot): o glifo é lido do NARC aberto.
        assert_glyph(&*Font_TryLoadGlyph(FONT_SYSTEM, 2), &system, 2, 7);
        assert_glyph(&*Font_TryLoadGlyph(FONT_MESSAGE, 1), &message, 1, 6);
        assert_glyph(&*Font_TryLoadGlyph(FONT_UNOWN, 4), &unown, 4, 8);

        // Acesso imediato: todos os glifos em RAM, mesmo resultado.
        Font_UseImmediateGlyphAccess(FONT_SYSTEM, HEAP_ID_APPLICATION);
        assert_glyph(&*Font_TryLoadGlyph(FONT_SYSTEM, 3), &system, 3, 3);
        assert_glyph(&*Font_TryLoadGlyph(FONT_SYSTEM, 1), &system, 1, 5);
        Font_UseLazyGlyphAccess(FONT_SYSTEM);
        assert_glyph(&*Font_TryLoadGlyph(FONT_SYSTEM, 1), &system, 1, 5);

        // Larguras variáveis, com argumento de formatação ignorado por charcode.c.
        let text = [1, 2, 3, CHAR_EOS];
        assert_eq!(
            Font_CalcCharArrayWidth(FONT_SYSTEM, text.as_ptr(), 1),
            5 + 7 + 3 + 2
        );
        let formatted = [1, CHAR_FORMAT_ARG, 0x0100, 1, 0, 2, CHAR_EOS];
        assert_eq!(
            Font_CalcCharArrayWidth(FONT_SYSTEM, formatted.as_ptr(), 1),
            5 + 7 + 1
        );

        Font_Free(FONT_SYSTEM);
        Font_Free(FONT_MESSAGE);
        Font_Free(FONT_UNOWN);
    }
    assert_eq!(
        HeapExp_FndGetTotalFreeSize(HEAP_ID_APPLICATION),
        free_before,
        "Font_Free devolve FontManager, larguras, buffer imediato e NARC"
    );
    assert_eq!(
        nitro_fs_api_thread_failure_count(),
        failures,
        "nenhuma chamada FS_* falhou"
    );
    drop(binding);
    assert_eq!(
        runtime.files().open_file_count(),
        0,
        "NARC_dtor fechou os arquivos das três fontes"
    );

    // SAFETY: nenhuma rotina C está em execução; a Main RAM ainda está viva.
    unsafe { crate::platinum_machine_reset::reset_platinum_machine_globals() };
    drop(guest_ram);
}
