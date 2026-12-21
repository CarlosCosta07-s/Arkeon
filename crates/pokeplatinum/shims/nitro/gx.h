#ifndef ARKEON_POKEPLATINUM_NITRO_GX_SHIM_H
#define ARKEON_POKEPLATINUM_NITRO_GX_SHIM_H

/*
 * GX declarations used by Platinum host units. Register behavior is supplied
 * by Arkeon's renderer and guest-memory services, not by this header.
 */
#include <stdint.h>
#include <nitro/types.h>
#include <nitro/fx/fx.h>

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

typedef enum GXDispSelect {
    GX_DISP_SELECT_MAIN_SUB = 0,
    GX_DISP_SELECT_SUB_MAIN = 1
} GXDispSelect;

/* NitroSDK GX_g3.h values used by the original scene swap controller. */
typedef enum GXSortMode {
    GX_SORTMODE_AUTO = 0,
    GX_SORTMODE_MANUAL = 1
} GXSortMode;

typedef enum GXBufferMode {
    GX_BUFFERMODE_Z = 0,
    GX_BUFFERMODE_W = 1
} GXBufferMode;


#define GX_DEFAULT_DMAID 0u
#define GX_POWER_ALL 0x000Fu

/* DS address constants used by the original Platinum InitVRAM routine. */
#define HW_LCDC_VRAM      0x06800000u
#define HW_LCDC_VRAM_SIZE 0x000A4000u
#define HW_OAM            0x07000000u
#define HW_OAM_SIZE       0x00000400u
#define HW_DB_OAM         0x07000400u
#define HW_DB_OAM_SIZE    0x00000400u
#define HW_PLTT           0x05000000u
#define HW_PLTT_SIZE      0x00000400u
#define HW_DB_PLTT        0x05000400u
#define HW_DB_PLTT_SIZE   0x00000400u

/* Session-bound LCDC services already implemented by Arkeon. */
void GX_SetBankForLCDC(int lcdc);
GXVRamLCDC GX_DisableBankForLCDC(void);

/* Host-side implementations must be wired before these are called at runtime. */
void GX_SetPower(u32 power);
void GX_Init(void);
void GX_DispOff(void);
void GXS_DispOff(void);
void GX_SetDispSelect(GXDispSelect select);
s32 GX_VBlankIntr(BOOL enable);
s32 GX_HBlankIntr(BOOL enable);
void G3X_InitMtxStack(void);
void G3X_Reset(void);
void G3_SwapBuffers(GXSortMode sort_mode, GXBufferMode buffer_mode);

typedef enum GXDispMode {
    GX_DISPMODE_GRAPHICS = 0x01,
    GX_DISPMODE_VRAM_A = 0x02,
    GX_DISPMODE_VRAM_B = 0x06,
    GX_DISPMODE_VRAM_C = 0x0A,
    GX_DISPMODE_VRAM_D = 0x0E,
    GX_DISPMODE_MMEM = 0x03
} GXDispMode;

/*
 * Data-only Nintendo DS GX values used by the original game_opening overlay.
 * Numeric values follow the pinned NitroSDK contract; implementations remain
 * in Arkeon's platform/renderer services and are not supplied by this header.
 */
#define GX_RGB(r, g, b) ((GXRgb)(((u16)(r) & 0x1Fu) | (((u16)(g) & 0x1Fu) << 5) | (((u16)(b) & 0x1Fu) << 10)))
#define GX_RGB_R_MASK 0x001F
#define GX_RGB_G_MASK 0x03E0
#define GX_RGB_B_MASK 0x7C00


#define GX_PLANEMASK_BG0 0x01
#define GX_PLANEMASK_BG1 0x02
#define GX_PLANEMASK_BG2 0x04
#define GX_PLANEMASK_BG3 0x08
#define GX_PLANEMASK_OBJ 0x10

#define GX_VRAM_A 0x0001
#define GX_VRAM_B 0x0002
#define GX_VRAM_C 0x0004
#define GX_VRAM_D 0x0008
#define GX_VRAM_E 0x0010
#define GX_VRAM_F 0x0020
#define GX_VRAM_G 0x0040
#define GX_VRAM_H 0x0080
#define GX_VRAM_I 0x0100
#define GX_VRAM_ALL 0x01FF

#include <nitro/gx/gx_bgcnt.h>

/* Typed bank enums used by Platinum's GXBanks structure. */
#include <nitro/gx/gx_vramcnt.h>


#define GX_SHADING_TOON               0

typedef enum GXOBJVRamModeChar {
    GX_OBJVRAMMODE_CHAR_2D      = 0,
    GX_OBJVRAMMODE_CHAR_1D_32K  = (1 << 4) | (0 << 20),
    GX_OBJVRAMMODE_CHAR_1D_64K  = (1 << 4) | (1 << 20),
    GX_OBJVRAMMODE_CHAR_1D_128K = (1 << 4) | (2 << 20),
    GX_OBJVRAMMODE_CHAR_1D_256K = (1 << 4) | (3 << 20)
} GXOBJVRamModeChar;

/*
 * External host ABI declarations for the original SDK inline helpers used by
 * the opening overlay. These declarations do not claim the functions are
 * implemented; the native overlay must remain disabled until services exist.
 */
void GX_SetVisibleWnd(int window);
void GXS_SetVisibleWnd(int window);
void GX_SetOBJVRamModeChar(GXOBJVRamModeChar mode);
void GXS_SetOBJVRamModeChar(GXOBJVRamModeChar mode);
GXOBJVRamModeChar GX_GetOBJVRamModeChar(void);
GXOBJVRamModeChar GXS_GetOBJVRamModeChar(void);

/* Hardware OAM entry: three attribute halfwords and one affine halfword. */
typedef struct GXOamAttr {
    u16 attr0;
    u16 attr1;
    u16 attr2;
    u16 affineParam;
} GXOamAttr;

/* Texture/character formats. Values follow the DS TEXIMAGE_PARAM encoding. */
typedef enum GXTexFmt {
    GX_TEXFMT_NONE = 0,
    GX_TEXFMT_A3I5 = 1,
    GX_TEXFMT_PLTT4 = 2,
    GX_TEXFMT_PLTT16 = 3,
    GX_TEXFMT_PLTT256 = 4,
    GX_TEXFMT_COMP4x4 = 5,
    GX_TEXFMT_A5I3 = 6,
    GX_TEXFMT_DIRECT = 7
} GXTexFmt;

/* Banks currently assigned to each group through VRAMCNT (0 when none). */
GXVRamOBJ GX_GetBankForOBJ(void);
GXVRamOBJExtPltt GX_GetBankForOBJExtPltt(void);
GXVRamSubOBJ GX_GetBankForSubOBJ(void);
GXVRamSubOBJExtPltt GX_GetBankForSubOBJExtPltt(void);

void G2_SetBG0Priority(int priority);
void G2_BlendNone(void);
void G2_SetBlendAlpha(int plane1, int plane2, int ev1, int ev2);
void G2_SetWnd0InsidePlane(int wnd, BOOL effect);
void G2_SetWnd0Position(int x1, int y1, int x2, int y2);
void G2_SetWnd1InsidePlane(int wnd, BOOL effect);
void G2_SetWnd1Position(int x1, int y1, int x2, int y2);
void G2_SetWndOutsidePlane(int wnd, BOOL effect);

void G2S_BlendNone(void);
void G2_SetBlendBrightness(int plane, int brightness);
void G2S_SetBlendBrightness(int plane, int brightness);
void G2S_SetBlendAlpha(int plane1, int plane2, int ev1, int ev2);

void Arkeon_GX_SetBG_Affine(
    int engine, int bg, const MtxFx22 *matrix,
    int center_x, int center_y, int x1, int y1
);
static inline void G2_SetBG2Affine(const MtxFx22 *mtx, int cx, int cy, int x1, int y1) {
    Arkeon_GX_SetBG_Affine(0, 2, mtx, cx, cy, x1, y1);
}
static inline void G2_SetBG3Affine(const MtxFx22 *mtx, int cx, int cy, int x1, int y1) {
    Arkeon_GX_SetBG_Affine(0, 3, mtx, cx, cy, x1, y1);
}
static inline void G2S_SetBG2Affine(const MtxFx22 *mtx, int cx, int cy, int x1, int y1) {
    Arkeon_GX_SetBG_Affine(1, 2, mtx, cx, cy, x1, y1);
}
static inline void G2S_SetBG3Affine(const MtxFx22 *mtx, int cx, int cy, int x1, int y1) {
    Arkeon_GX_SetBG_Affine(1, 3, mtx, cx, cy, x1, y1);
}
void G2S_SetWnd0InsidePlane(int wnd, BOOL effect);
void G2S_SetWnd1InsidePlane(int wnd, BOOL effect);
void G2S_SetWnd0Position(int x1, int y1, int x2, int y2);
void G2S_SetWnd1Position(int x1, int y1, int x2, int y2);
void G2S_SetWndOutsidePlane(int wnd, BOOL effect);

/*
 * NitroSDK display-state APIs needed by the isolated screen-fade archive.
 * These declarations are ABI contracts only; runtime providers are still
 * required before screen_fade can be linked into an active session.
 */
void GX_SetMasterBrightness(int brightness);
void GXS_SetMasterBrightness(int brightness);
s32 GX_IsHBlank(void);
s32 GX_GetVCount(void);

void G3_ViewPort(int x1, int y1, int x2, int y2);

/* Nitro GX palette/OBJ transfer APIs used by the original graphics loader. */
void GX_LoadOBJ(const void *source, u32 offset, u32 size);
void GXS_LoadOBJ(const void *source, u32 offset, u32 size);
void GX_LoadBGPltt(const void *source, u32 offset, u32 size);
void GX_LoadOBJPltt(const void *source, u32 offset, u32 size);
void GXS_LoadBGPltt(const void *source, u32 offset, u32 size);
void GXS_LoadOBJPltt(const void *source, u32 offset, u32 size);
void GX_BeginLoadBGExtPltt(void);
void GX_EndLoadBGExtPltt(void);
void GX_BeginLoadOBJExtPltt(void);
void GX_EndLoadOBJExtPltt(void);
void GXS_BeginLoadBGExtPltt(void);
void GXS_EndLoadBGExtPltt(void);
void GXS_BeginLoadOBJExtPltt(void);
void GXS_EndLoadOBJExtPltt(void);
void GX_LoadBGExtPltt(const void *source, u32 offset, u32 size);
void GX_LoadOBJExtPltt(const void *source, u32 offset, u32 size);
void GXS_LoadBGExtPltt(const void *source, u32 offset, u32 size);
void GXS_LoadOBJExtPltt(const void *source, u32 offset, u32 size);
void G3X_SetShading(int shading);
void G3X_AlphaTest(BOOL enable, int ref);
void G3X_AlphaBlend(BOOL enable);
void G3X_AntiAlias(BOOL enable);
void G3X_EdgeMarking(BOOL enable);
void G3X_SetFog(BOOL enable, int fogMode, int fogSlope, int fogOffset);
void G3X_SetEdgeColorTable(const GXRgb *rgb_8);
void G3X_SetFogTable(const u32 *fogTable);
void G3X_SetClearColor(GXRgb rgb, int alpha, int depth, int polygonID, BOOL fog);
void G3X_SetFogColor(GXRgb rgb, int alpha);


/* Declarations for original Nitro GX inline entry points used by title_screen. */
void GX_DispOn(void);
void GXS_DispOn(void);
void GX_SetVisiblePlane(int plane);
void GXS_SetVisiblePlane(int plane);
void G2S_SetBG0Priority(int priority);
void G2S_SetBG1Priority(int priority);
void G2S_SetBG2Priority(int priority);
void G2S_SetBG3Priority(int priority);


/* NitroSDK DISPCNT offset fields (3-bit selector units). */
typedef enum GXBGCharOffset {
    GX_BGCHAROFFSET_0x00000 = 0,
    GX_BGCHAROFFSET_0x10000 = 1,
    GX_BGCHAROFFSET_0x20000 = 2,
    GX_BGCHAROFFSET_0x30000 = 3,
    GX_BGCHAROFFSET_0x40000 = 4,
    GX_BGCHAROFFSET_0x50000 = 5,
    GX_BGCHAROFFSET_0x60000 = 6,
    GX_BGCHAROFFSET_0x70000 = 7
} GXBGCharOffset;

typedef enum GXBGScrOffset {
    GX_BGSCROFFSET_0x00000 = 0,
    GX_BGSCROFFSET_0x10000 = 1,
    GX_BGSCROFFSET_0x20000 = 2,
    GX_BGSCROFFSET_0x30000 = 3,
    GX_BGSCROFFSET_0x40000 = 4,
    GX_BGSCROFFSET_0x50000 = 5,
    GX_BGSCROFFSET_0x60000 = 6,
    GX_BGSCROFFSET_0x70000 = 7
} GXBGScrOffset;

/* Session-backed display control APIs used by Platinum's original GX code. */
void GX_SetGraphicsMode(GXDispMode displayMode, GXBGMode bgMode, GXBG0As bg0Mode);
void GXS_SetGraphicsMode(GXBGMode bgMode);
void GX_SetBGCharOffset(GXBGCharOffset offset);
void GX_SetBGScrOffset(GXBGScrOffset offset);

#endif
