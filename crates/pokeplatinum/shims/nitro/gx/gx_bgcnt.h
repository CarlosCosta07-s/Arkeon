#ifndef ARKEON_POKEPLATINUM_NITRO_GX_BG_CNT_SHIM_H
#define ARKEON_POKEPLATINUM_NITRO_GX_BG_CNT_SHIM_H

/* Numeric GX BG tile-base fields from the pinned NitroSDK contract. */
typedef enum GXBGCharBase {
    GX_BG_CHARBASE_0x00000 = 0,
    GX_BG_CHARBASE_0x04000 = 1,
    GX_BG_CHARBASE_0x08000 = 2,
    GX_BG_CHARBASE_0x0c000 = 3,
    GX_BG_CHARBASE_0x10000 = 4,
    GX_BG_CHARBASE_0x14000 = 5,
    GX_BG_CHARBASE_0x18000 = 6,
    GX_BG_CHARBASE_0x1c000 = 7,
    GX_BG_CHARBASE_0x20000 = 8,
    GX_BG_CHARBASE_0x24000 = 9,
    GX_BG_CHARBASE_0x28000 = 10,
    GX_BG_CHARBASE_0x2c000 = 11,
    GX_BG_CHARBASE_0x30000 = 12,
    GX_BG_CHARBASE_0x34000 = 13,
    GX_BG_CHARBASE_0x38000 = 14,
    GX_BG_CHARBASE_0x3c000 = 15
} GXBGCharBase;

typedef enum GXBGScrBase {
    GX_BG_SCRBASE_0x0000 = 0,
    GX_BG_SCRBASE_0x0800 = 1,
    GX_BG_SCRBASE_0x1000 = 2,
    GX_BG_SCRBASE_0x1800 = 3,
    GX_BG_SCRBASE_0x2000 = 4,
    GX_BG_SCRBASE_0x2800 = 5,
    GX_BG_SCRBASE_0x3000 = 6,
    GX_BG_SCRBASE_0x3800 = 7,
    GX_BG_SCRBASE_0x4000 = 8,
    GX_BG_SCRBASE_0x4800 = 9,
    GX_BG_SCRBASE_0x5000 = 10,
    GX_BG_SCRBASE_0x5800 = 11,
    GX_BG_SCRBASE_0x6000 = 12,
    GX_BG_SCRBASE_0x6800 = 13,
    GX_BG_SCRBASE_0x7000 = 14,
    GX_BG_SCRBASE_0x7800 = 15,
    GX_BG_SCRBASE_0x8000 = 16,
    GX_BG_SCRBASE_0x8800 = 17,
    GX_BG_SCRBASE_0x9000 = 18,
    GX_BG_SCRBASE_0x9800 = 19,
    GX_BG_SCRBASE_0xa000 = 20,
    GX_BG_SCRBASE_0xa800 = 21,
    GX_BG_SCRBASE_0xb000 = 22,
    GX_BG_SCRBASE_0xb800 = 23,
    GX_BG_SCRBASE_0xc000 = 24,
    GX_BG_SCRBASE_0xc800 = 25,
    GX_BG_SCRBASE_0xd000 = 26,
    GX_BG_SCRBASE_0xd800 = 27,
    GX_BG_SCRBASE_0xe000 = 28,
    GX_BG_SCRBASE_0xe800 = 29,
    GX_BG_SCRBASE_0xf000 = 30,
    GX_BG_SCRBASE_0xf800 = 31
} GXBGScrBase;


/* NitroSDK BG control enums used by the native Platinum BG/window layer. */
typedef enum GXBGScrSizeText {
    GX_BG_SCRSIZE_TEXT_256x256 = 0,
    GX_BG_SCRSIZE_TEXT_512x256 = 1,
    GX_BG_SCRSIZE_TEXT_256x512 = 2,
    GX_BG_SCRSIZE_TEXT_512x512 = 3
} GXBGScrSizeText;

typedef enum GXBGScrSizeAffine {
    GX_BG_SCRSIZE_AFFINE_128x128 = 0,
    GX_BG_SCRSIZE_AFFINE_256x256 = 1,
    GX_BG_SCRSIZE_AFFINE_512x512 = 2,
    GX_BG_SCRSIZE_AFFINE_1024x1024 = 3
} GXBGScrSizeAffine;

typedef enum GXBGScrSize256x16Pltt {
    GX_BG_SCRSIZE_256x16PLTT_128x128 = 0,
    GX_BG_SCRSIZE_256x16PLTT_256x256 = 1,
    GX_BG_SCRSIZE_256x16PLTT_512x512 = 2,
    GX_BG_SCRSIZE_256x16PLTT_1024x1024 = 3
} GXBGScrSize256x16Pltt;

typedef enum GXBGColorMode {
    GX_BG_COLORMODE_16 = 0,
    GX_BG_COLORMODE_256 = 1
} GXBGColorMode;

typedef enum GXBGAreaOver {
    GX_BG_AREAOVER_XLU = 0,
    GX_BG_AREAOVER_REPEAT = 1
} GXBGAreaOver;

typedef enum GXBGExtPltt {
    GX_BG_EXTPLTT_01 = 0,
    GX_BG_EXTPLTT_23 = 1
} GXBGExtPltt;

/* Register-backed BG control functions exported by Arkeon's session FFI. */
void G2_SetBG0Control(GXBGScrSizeText size, GXBGColorMode color,
                      GXBGScrBase screenBase, GXBGCharBase charBase,
                      GXBGExtPltt extPalette);
void G2_SetBG1Control(GXBGScrSizeText size, GXBGColorMode color,
                      GXBGScrBase screenBase, GXBGCharBase charBase,
                      GXBGExtPltt extPalette);
void G2_SetBG2ControlText(GXBGScrSizeText size, GXBGColorMode color,
                          GXBGScrBase screenBase, GXBGCharBase charBase);
void G2_SetBG2ControlAffine(GXBGScrSizeAffine size, GXBGAreaOver areaOver,
                            GXBGScrBase screenBase, GXBGCharBase charBase);
void G2_SetBG2Control256x16Pltt(GXBGScrSize256x16Pltt size, GXBGAreaOver areaOver,
                                GXBGScrBase screenBase, GXBGCharBase charBase);
void G2_SetBG3ControlText(GXBGScrSizeText size, GXBGColorMode color,
                          GXBGScrBase screenBase, GXBGCharBase charBase);
void G2_SetBG3ControlAffine(GXBGScrSizeAffine size, GXBGAreaOver areaOver,
                            GXBGScrBase screenBase, GXBGCharBase charBase);
void G2_SetBG3Control256x16Pltt(GXBGScrSize256x16Pltt size, GXBGAreaOver areaOver,
                                GXBGScrBase screenBase, GXBGCharBase charBase);

void G2S_SetBG0Control(GXBGScrSizeText size, GXBGColorMode color,
                       GXBGScrBase screenBase, GXBGCharBase charBase,
                       GXBGExtPltt extPalette);
void G2S_SetBG1Control(GXBGScrSizeText size, GXBGColorMode color,
                       GXBGScrBase screenBase, GXBGCharBase charBase,
                       GXBGExtPltt extPalette);
void G2S_SetBG2ControlText(GXBGScrSizeText size, GXBGColorMode color,
                           GXBGScrBase screenBase, GXBGCharBase charBase);
void G2S_SetBG2ControlAffine(GXBGScrSizeAffine size, GXBGAreaOver areaOver,
                             GXBGScrBase screenBase, GXBGCharBase charBase);
void G2S_SetBG2Control256x16Pltt(GXBGScrSize256x16Pltt size, GXBGAreaOver areaOver,
                                 GXBGScrBase screenBase, GXBGCharBase charBase);
void G2S_SetBG3ControlText(GXBGScrSizeText size, GXBGColorMode color,
                           GXBGScrBase screenBase, GXBGCharBase charBase);
void G2S_SetBG3ControlAffine(GXBGScrSizeAffine size, GXBGAreaOver areaOver,
                             GXBGScrBase screenBase, GXBGCharBase charBase);
void G2S_SetBG3Control256x16Pltt(GXBGScrSize256x16Pltt size, GXBGAreaOver areaOver,
                                 GXBGScrBase screenBase, GXBGCharBase charBase);

void G2_SetBG0Priority(int priority);
void G2_SetBG1Priority(int priority);
void G2_SetBG2Priority(int priority);
void G2_SetBG3Priority(int priority);
void G2S_SetBG0Priority(int priority);
void G2S_SetBG1Priority(int priority);
void G2S_SetBG2Priority(int priority);
void G2S_SetBG3Priority(int priority);

void G2_BG0Mosaic(BOOL enable);
void G2_BG1Mosaic(BOOL enable);
void G2_BG2Mosaic(BOOL enable);
void G2_BG3Mosaic(BOOL enable);
void G2S_BG0Mosaic(BOOL enable);
void G2S_BG1Mosaic(BOOL enable);
void G2S_BG2Mosaic(BOOL enable);
void G2S_BG3Mosaic(BOOL enable);

void G2_SetBG0Offset(int hOffset, int vOffset);
void G2_SetBG1Offset(int hOffset, int vOffset);
void G2_SetBG2Offset(int hOffset, int vOffset);
void G2_SetBG3Offset(int hOffset, int vOffset);
void G2S_SetBG0Offset(int hOffset, int vOffset);
void G2S_SetBG1Offset(int hOffset, int vOffset);
void G2S_SetBG2Offset(int hOffset, int vOffset);
void G2S_SetBG3Offset(int hOffset, int vOffset);

#endif
