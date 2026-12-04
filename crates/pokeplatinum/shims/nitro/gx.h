#ifndef ARKEON_POKEPLATINUM_NITRO_GX_SHIM_H
#define ARKEON_POKEPLATINUM_NITRO_GX_SHIM_H

/*
 * Minimal GX declarations needed to parse Platinum headers in the isolated
 * SaveTable size probe. No GX register behavior or graphics ABI is provided.
 */
#include <stdint.h>

/* Nintendo DS GX plane-mask values from the NitroSDK GX_g2.h contract. */
#define GX_BLEND_PLANEMASK_NONE 0x0000
#define GX_BLEND_PLANEMASK_BG0  0x0001
#define GX_BLEND_PLANEMASK_BG1  0x0002
#define GX_BLEND_PLANEMASK_BG2  0x0004
#define GX_BLEND_PLANEMASK_BG3  0x0008
#define GX_BLEND_PLANEMASK_OBJ  0x0010
#define GX_BLEND_PLANEMASK_BD   0x0020

#define GX_WND_PLANEMASK_NONE 0x0000
#define GX_WND_PLANEMASK_BG0  0x0001
#define GX_WND_PLANEMASK_BG1  0x0002
#define GX_WND_PLANEMASK_BG2  0x0004
#define GX_WND_PLANEMASK_BG3  0x0008
#define GX_WND_PLANEMASK_OBJ  0x0010

typedef enum GXOamMode {
    GX_OAM_MODE_HOST_PLACEHOLDER = 0
} GXOamMode;

typedef enum GXOBJVRamModeChar {
    GX_OBJ_VRAM_MODE_CHAR_HOST_PLACEHOLDER = 0
} GXOBJVRamModeChar;

#endif
