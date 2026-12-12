#ifndef ARKEON_POKEPLATINUM_NITRO_GX_VRAMCNT_SHIM_H
#define ARKEON_POKEPLATINUM_NITRO_GX_VRAMCNT_SHIM_H

/*
 * Narrow NitroSDK VRAM bank-type contract required by Platinum's GXBanks.
 * Enum names and values follow the pinned NitroSDK gx_vramcnt.h contract.
 * These are data values only; no bank mapping/register behavior is implemented.
 */
#include <nitro/gx.h>

typedef enum GXVRamBG {
    GX_VRAM_BG_NONE = 0x0000,
    GX_VRAM_BG_128_B = GX_VRAM_B,
    GX_VRAM_BG_256_AB = GX_VRAM_A | GX_VRAM_B
} GXVRamBG;

typedef enum GXVRamBGExtPltt {
    GX_VRAM_BGEXTPLTT_NONE = 0x0000
} GXVRamBGExtPltt;

typedef enum GXVRamSubBG {
    GX_VRAM_SUB_BG_NONE = 0x0000,
    GX_VRAM_SUB_BG_128_C = GX_VRAM_C
} GXVRamSubBG;

typedef enum GXVRamSubBGExtPltt {
    GX_VRAM_SUB_BGEXTPLTT_NONE = 0x0000,
    GX_VRAM_SUB_BGEXTPLTT_0123_H = GX_VRAM_H
} GXVRamSubBGExtPltt;

typedef enum GXVRamOBJ {
    GX_VRAM_OBJ_NONE = 0x0000,
    GX_VRAM_OBJ_32_FG = GX_VRAM_F | GX_VRAM_G,
    GX_VRAM_OBJ_80_EF = GX_VRAM_E | GX_VRAM_F
} GXVRamOBJ;

typedef enum GXVRamOBJExtPltt {
    GX_VRAM_OBJEXTPLTT_NONE = 0x0000
} GXVRamOBJExtPltt;

typedef enum GXVRamSubOBJ {
    GX_VRAM_SUB_OBJ_NONE = 0x0000,
    GX_VRAM_SUB_OBJ_16_I = GX_VRAM_I
} GXVRamSubOBJ;

typedef enum GXVRamSubOBJExtPltt {
    GX_VRAM_SUB_OBJEXTPLTT_NONE = 0x0000
} GXVRamSubOBJExtPltt;

typedef enum GXVRamTex {
    GX_VRAM_TEX_NONE = 0x0000,
    GX_VRAM_TEX_0_A = GX_VRAM_A
} GXVRamTex;

typedef enum GXVRamTexPltt {
    GX_VRAM_TEXPLTT_NONE = 0x0000,
    GX_VRAM_TEXPLTT_0_G = GX_VRAM_G,
    GX_VRAM_TEXPLTT_0123_E = GX_VRAM_E
} GXVRamTexPltt;

_Static_assert(sizeof(GXVRamBG) == sizeof(int), "GXVRamBG must preserve Nitro enum width");
_Static_assert(sizeof(GXVRamBGExtPltt) == sizeof(int), "GXVRamBGExtPltt must preserve Nitro enum width");
_Static_assert(sizeof(GXVRamSubBG) == sizeof(int), "GXVRamSubBG must preserve Nitro enum width");
_Static_assert(sizeof(GXVRamSubBGExtPltt) == sizeof(int), "GXVRamSubBGExtPltt must preserve Nitro enum width");
_Static_assert(sizeof(GXVRamOBJ) == sizeof(int), "GXVRamOBJ must preserve Nitro enum width");
_Static_assert(sizeof(GXVRamOBJExtPltt) == sizeof(int), "GXVRamOBJExtPltt must preserve Nitro enum width");
_Static_assert(sizeof(GXVRamSubOBJ) == sizeof(int), "GXVRamSubOBJ must preserve Nitro enum width");
_Static_assert(sizeof(GXVRamSubOBJExtPltt) == sizeof(int), "GXVRamSubOBJExtPltt must preserve Nitro enum width");
_Static_assert(sizeof(GXVRamTex) == sizeof(int), "GXVRamTex must preserve Nitro enum width");
_Static_assert(sizeof(GXVRamTexPltt) == sizeof(int), "GXVRamTexPltt must preserve Nitro enum width");

#endif
