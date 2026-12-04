#ifndef ARKEON_POKEPLATINUM_NITRO_GX_SHIM_H
#define ARKEON_POKEPLATINUM_NITRO_GX_SHIM_H

/*
 * Minimal GX declarations needed to parse Platinum headers in the isolated
 * SaveTable size probe. No GX register behavior or graphics ABI is provided.
 */
#include <stdint.h>

typedef enum GXOamMode {
    GX_OAM_MODE_HOST_PLACEHOLDER = 0
} GXOamMode;

typedef enum GXOBJVRamModeChar {
    GX_OBJ_VRAM_MODE_CHAR_HOST_PLACEHOLDER = 0
} GXOBJVRamModeChar;

#endif
