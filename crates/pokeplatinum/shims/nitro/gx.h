#ifndef ARKEON_POKEPLATINUM_NITRO_GX_SHIM_H
#define ARKEON_POKEPLATINUM_NITRO_GX_SHIM_H

/*
 * Minimal GX declarations needed to parse Platinum headers in the isolated
 * SaveTable size probe. No GX register behavior or graphics ABI is provided.
 */
#include <stdint.h>

/* NitroSDK GXcommon.h defines GXRgb as u16. */
typedef uint16_t GXRgb;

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

typedef enum GXBGMode {
    GX_BGMODE_0 = 0,
    GX_BGMODE_1 = 1,
    GX_BGMODE_2 = 2,
    GX_BGMODE_3 = 3,
    GX_BGMODE_4 = 4,
    GX_BGMODE_5 = 5,
    GX_BGMODE_6 = 6
} GXBGMode;

typedef enum GXBG0As {
    GX_BG0_AS_2D = 0,
    GX_BG0_AS_3D = 1
} GXBG0As;

typedef enum GXDispMode {
    GX_DISPMODE_GRAPHICS = 0x01,
    GX_DISPMODE_VRAM_A = 0x02,
    GX_DISPMODE_VRAM_B = 0x06,
    GX_DISPMODE_VRAM_C = 0x0A,
    GX_DISPMODE_VRAM_D = 0x0E,
    GX_DISPMODE_MMEM = 0x03
} GXDispMode;

typedef enum GXOBJVRamModeChar {
    GX_OBJ_VRAM_MODE_CHAR_HOST_PLACEHOLDER = 0
} GXOBJVRamModeChar;

#endif
