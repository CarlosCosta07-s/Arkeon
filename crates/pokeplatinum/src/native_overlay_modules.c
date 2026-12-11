/*
 * Overlays of pret/pokeplatinum whose translation units are compiled into this
 * executable, by FSOverlayID (makelcf order; arkeon/platinum_overlay_ids.h).
 *
 * Copyright (c) 2026 Arkeon contributors. Arkeon's own code.
 *
 * Add an overlay here only when every unit of its main.lsf.in section is
 * compiled into the native archive. reset_globals must return each writable
 * global of those units to its image/BSS state, exactly like the DS loader
 * that copies the image and clears the BSS on every load.
 */
#include <nitro.h>
#include <nitro/fs.h>

const ArkeonNativeOverlayModule gArkeonNativeOverlayModules[] = {
    /*
     * game_start: single unit src/game_start.c. Its only file-scope objects
     * are the three const ApplicationManager templates: no writable data,
     * no BSS and no NitroStaticInit.
     */
    {
        .id = FS_OVERLAY_ID(game_start),
        .name = "game_start",
        .reset_globals = NULL,
        .static_inits = NULL,
        .static_init_count = 0,
    },
};

const u32 gArkeonNativeOverlayModuleCount =
    (u32)(sizeof(gArkeonNativeOverlayModules) / sizeof(gArkeonNativeOverlayModules[0]));
