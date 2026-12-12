#ifndef ARKEON_POKEPLATINUM_NITRO_GX_VRAMCNT_SHIM_H
#define ARKEON_POKEPLATINUM_NITRO_GX_VRAMCNT_SHIM_H

/*
 * Nintendo DS VRAM bank-selection value contracts used by the pinned
 * pret/pokeplatinum gx_layers.c source. Values are A-I bank bitmasks from
 * NitroSDK's gx_vramcnt.h; actual register writes go through Arkeon's
 * per-session VRAM device, not raw host pointers.
 */
#include <nitro/gx.h>

typedef enum GXVRamBG {
    GX_VRAM_BG_NONE = 0x000,
    GX_VRAM_BG_16_F = 0x020,
    GX_VRAM_BG_16_G = 0x040,
    GX_VRAM_BG_32_FG = 0x060,
    GX_VRAM_BG_64_E = 0x010,
    GX_VRAM_BG_80_EF = 0x030,
    GX_VRAM_BG_96_EFG = 0x070,
    GX_VRAM_BG_128_A = 0x001,
    GX_VRAM_BG_128_B = 0x002,
    GX_VRAM_BG_128_C = 0x004,
    GX_VRAM_BG_128_D = 0x008,
    GX_VRAM_BG_256_AB = 0x003,
    GX_VRAM_BG_256_BC = 0x006,
    GX_VRAM_BG_256_CD = 0x00C,
    GX_VRAM_BG_384_ABC = 0x007,
    GX_VRAM_BG_384_BCD = 0x00E,
    GX_VRAM_BG_512_ABCD = 0x00F,
    GX_VRAM_BG_80_EG = 0x050,
    GX_VRAM_BG_256_AC = 0x005,
    GX_VRAM_BG_256_AD = 0x009,
    GX_VRAM_BG_256_BD = 0x00A,
    GX_VRAM_BG_384_ABD = 0x00B,
    GX_VRAM_BG_384_ACD = 0x00D
} GXVRamBG;

typedef enum GXVRamBGExtPltt {
    GX_VRAM_BGEXTPLTT_NONE = 0x000,
    GX_VRAM_BGEXTPLTT_01_F = 0x020,
    GX_VRAM_BGEXTPLTT_23_G = 0x040,
    GX_VRAM_BGEXTPLTT_0123_E = 0x010,
    GX_VRAM_BGEXTPLTT_0123_FG = 0x060
} GXVRamBGExtPltt;

typedef enum GXVRamSubBG {
    GX_VRAM_SUB_BG_NONE = 0x000,
    GX_VRAM_SUB_BG_128_C = 0x004,
    GX_VRAM_SUB_BG_32_H = 0x080,
    GX_VRAM_SUB_BG_48_HI = 0x180
} GXVRamSubBG;

typedef enum GXVRamSubBGExtPltt {
    GX_VRAM_SUB_BGEXTPLTT_NONE = 0x000,
    GX_VRAM_SUB_BGEXTPLTT_0123_H = 0x080
} GXVRamSubBGExtPltt;

typedef enum GXVRamOBJ {
    GX_VRAM_OBJ_NONE = 0x000,
    GX_VRAM_OBJ_16_F = 0x020,
    GX_VRAM_OBJ_16_G = 0x040,
    GX_VRAM_OBJ_32_FG = 0x060,
    GX_VRAM_OBJ_64_E = 0x010,
    GX_VRAM_OBJ_80_EF = 0x030,
    GX_VRAM_OBJ_80_EG = 0x050,
    GX_VRAM_OBJ_96_EFG = 0x070,
    GX_VRAM_OBJ_128_A = 0x001,
    GX_VRAM_OBJ_128_B = 0x002,
    GX_VRAM_OBJ_256_AB = 0x003
} GXVRamOBJ;

typedef enum GXVRamOBJExtPltt {
    GX_VRAM_OBJEXTPLTT_NONE = 0x000,
    GX_VRAM_OBJEXTPLTT_0_F = 0x020,
    GX_VRAM_OBJEXTPLTT_0_G = 0x040
} GXVRamOBJExtPltt;

typedef enum GXVRamSubOBJ {
    GX_VRAM_SUB_OBJ_NONE = 0x000,
    GX_VRAM_SUB_OBJ_128_D = 0x008,
    GX_VRAM_SUB_OBJ_16_I = 0x100
} GXVRamSubOBJ;

typedef enum GXVRamSubOBJExtPltt {
    GX_VRAM_SUB_OBJEXTPLTT_NONE = 0x000,
    GX_VRAM_SUB_OBJEXTPLTT_0_I = 0x100
} GXVRamSubOBJExtPltt;

typedef enum GXVRamTex {
    GX_VRAM_TEX_NONE = 0x000,
    GX_VRAM_TEX_0_A = 0x001,
    GX_VRAM_TEX_0_B = 0x002,
    GX_VRAM_TEX_0_C = 0x004,
    GX_VRAM_TEX_0_D = 0x008,
    GX_VRAM_TEX_01_AB = 0x003,
    GX_VRAM_TEX_01_BC = 0x006,
    GX_VRAM_TEX_01_CD = 0x00C,
    GX_VRAM_TEX_012_ABC = 0x007,
    GX_VRAM_TEX_012_BCD = 0x00E,
    GX_VRAM_TEX_0123_ABCD = 0x00F,
    GX_VRAM_TEX_01_AC = 0x005,
    GX_VRAM_TEX_01_AD = 0x009,
    GX_VRAM_TEX_01_BD = 0x00A,
    GX_VRAM_TEX_012_ABD = 0x00B,
    GX_VRAM_TEX_012_ACD = 0x00D
} GXVRamTex;

typedef enum GXVRamTexPltt {
    GX_VRAM_TEXPLTT_NONE = 0x000,
    GX_VRAM_TEXPLTT_0_F = 0x020,
    GX_VRAM_TEXPLTT_0_G = 0x040,
    GX_VRAM_TEXPLTT_01_FG = 0x060,
    GX_VRAM_TEXPLTT_0123_E = 0x010,
    GX_VRAM_TEXPLTT_01234_EF = 0x030,
    GX_VRAM_TEXPLTT_012345_EFG = 0x070
} GXVRamTexPltt;

/* The original NitroSDK ABI uses C enums with the host compiler's int width. */
_Static_assert(sizeof(GXVRamBG) == sizeof(int), "GXVRamBG ABI width");
_Static_assert(sizeof(GXVRamBGExtPltt) == sizeof(int), "GXVRamBGExtPltt ABI width");
_Static_assert(sizeof(GXVRamSubBG) == sizeof(int), "GXVRamSubBG ABI width");
_Static_assert(sizeof(GXVRamSubBGExtPltt) == sizeof(int), "GXVRamSubBGExtPltt ABI width");
_Static_assert(sizeof(GXVRamOBJ) == sizeof(int), "GXVRamOBJ ABI width");
_Static_assert(sizeof(GXVRamOBJExtPltt) == sizeof(int), "GXVRamOBJExtPltt ABI width");
_Static_assert(sizeof(GXVRamSubOBJ) == sizeof(int), "GXVRamSubOBJ ABI width");
_Static_assert(sizeof(GXVRamSubOBJExtPltt) == sizeof(int), "GXVRamSubOBJExtPltt ABI width");
_Static_assert(sizeof(GXVRamTex) == sizeof(int), "GXVRamTex ABI width");
_Static_assert(sizeof(GXVRamTexPltt) == sizeof(int), "GXVRamTexPltt ABI width");

/* Per-session GX VRAM bank assignment API implemented by Arkeon's DS service. */
void GX_SetBankForBG(GXVRamBG bg);
void GX_SetBankForBGExtPltt(GXVRamBGExtPltt bgExtPltt);
void GX_SetBankForSubBG(GXVRamSubBG subBg);
void GX_SetBankForSubBGExtPltt(GXVRamSubBGExtPltt subBgExtPltt);
void GX_SetBankForOBJ(GXVRamOBJ obj);
void GX_SetBankForOBJExtPltt(GXVRamOBJExtPltt objExtPltt);
void GX_SetBankForSubOBJ(GXVRamSubOBJ subObj);
void GX_SetBankForSubOBJExtPltt(GXVRamSubOBJExtPltt subObjExtPltt);
void GX_SetBankForTex(GXVRamTex tex);
void GX_SetBankForTexPltt(GXVRamTexPltt texPltt);

GXVRamBG GX_ResetBankForBG(void);
GXVRamBGExtPltt GX_ResetBankForBGExtPltt(void);
GXVRamSubBG GX_ResetBankForSubBG(void);
GXVRamSubBGExtPltt GX_ResetBankForSubBGExtPltt(void);
GXVRamOBJ GX_ResetBankForOBJ(void);
GXVRamOBJExtPltt GX_ResetBankForOBJExtPltt(void);
GXVRamSubOBJ GX_ResetBankForSubOBJ(void);
GXVRamSubOBJExtPltt GX_ResetBankForSubOBJExtPltt(void);
GXVRamTex GX_ResetBankForTex(void);
GXVRamTexPltt GX_ResetBankForTexPltt(void);

#endif
