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

typedef enum GXVRamLCDC {
    GX_VRAM_LCDC_NONE = 0x0000,
    GX_VRAM_LCDC_A = 0x0001,
    GX_VRAM_LCDC_B = 0x0002,
    GX_VRAM_LCDC_C = 0x0004,
    GX_VRAM_LCDC_D = 0x0008,
    GX_VRAM_LCDC_E = 0x0010,
    GX_VRAM_LCDC_F = 0x0020,
    GX_VRAM_LCDC_G = 0x0040,
    GX_VRAM_LCDC_H = 0x0080,
    GX_VRAM_LCDC_I = 0x0100,
    GX_VRAM_LCDC_ALL = 0x01FF
} GXVRamLCDC;

/* Session-bound implementations of the Platinum Nitro GX LCDC API. */
void GX_SetBankForLCDC(int lcdc);
GXVRamLCDC GX_DisableBankForLCDC(void);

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
