//! Valida os IDs SDK gerados a partir da ordem LSF real de Platinum.

unsafe extern "C" {
    #[link_name = "SDK_OVERLAY_game_start_ID"]
    static SDK_GAME_START_ID: u32;
    #[link_name = "SDK_OVERLAY_game_opening_ID"]
    static SDK_GAME_OPENING_ID: u32;
}

#[test]
fn generated_sdk_overlay_ids_match_the_pinned_platinum_lsf_order() {
    // SAFETY: os dois objetos são definidos pelo overlay_id_symbols.c gerado
    // do catálogo LSF validado contra a revisão upstream fixada.
    let game_start = unsafe { SDK_GAME_START_ID };
    let game_opening = unsafe { SDK_GAME_OPENING_ID };

    assert_eq!(game_start, 57);
    assert_eq!(game_opening, 77);
}
