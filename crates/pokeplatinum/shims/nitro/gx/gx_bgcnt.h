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

typedef union GXBg01Control {
    u16 raw;
    struct {
        u16 priority : 2;
        u16 charBase : 4;
        u16 mosaic : 1;
        u16 colorMode : 1;
        u16 screenBase : 5;
        u16 bgExtPltt : 1;
        u16 screenSize : 2;
    };
} GXBg01Control;

typedef union GXBg23ControlText {
    u16 raw;
    struct {
        u16 priority : 2;
        u16 charBase : 4;
        u16 mosaic : 1;
        u16 colorMode : 1;
        u16 screenBase : 5;
        u16 _reserve : 1;
        u16 screenSize : 2;
    };
} GXBg23ControlText;

typedef union GXBg23ControlAffine {
    u16 raw;
    struct {
        u16 priority : 2;
        u16 charBase : 4;
        u16 mosaic : 1;
        u16 _reserve : 1;
        u16 screenBase : 5;
        u16 areaOver : 1;
        u16 screenSize : 2;
    };
} GXBg23ControlAffine;

typedef union GXBg23Control256x16Pltt {
    u16 raw;
    struct {
        u16 priority : 2;
        u16 _reserve1 : 1;
        u16 charBase : 3;
        u16 mosaic : 1;
        u16 _reserve2 : 1;
        u16 screenBase : 5;
        u16 areaOver : 1;
        u16 screenSize : 2;
    };
} GXBg23Control256x16Pltt;

_Static_assert(sizeof(GXBg01Control) == 2, "Nitro GXBg01Control ABI size");
_Static_assert(sizeof(GXBg23ControlText) == 2, "Nitro GXBg23ControlText ABI size");
_Static_assert(sizeof(GXBg23ControlAffine) == 2, "Nitro GXBg23ControlAffine ABI size");
_Static_assert(sizeof(GXBg23Control256x16Pltt) == 2, "Nitro GXBg23Control256x16Pltt ABI size");

u32 Arkeon_GX_ReadBGControl(int engine, int bg);

#define ARKEON_GX_BG_CONTROL(engine, bg, type) \
    ((type){ .raw = (u16)Arkeon_GX_ReadBGControl((engine), (bg)) })

static inline GXBg01Control G2_GetBG0Control(void) { return ARKEON_GX_BG_CONTROL(0, 0, GXBg01Control); }
static inline GXBg01Control G2_GetBG1Control(void) { return ARKEON_GX_BG_CONTROL(0, 1, GXBg01Control); }
static inline GXBg23ControlText G2_GetBG2ControlText(void) { return ARKEON_GX_BG_CONTROL(0, 2, GXBg23ControlText); }
static inline GXBg23ControlAffine G2_GetBG2ControlAffine(void) { return ARKEON_GX_BG_CONTROL(0, 2, GXBg23ControlAffine); }
static inline GXBg23Control256x16Pltt G2_GetBG2Control256x16Pltt(void) { return ARKEON_GX_BG_CONTROL(0, 2, GXBg23Control256x16Pltt); }
static inline GXBg23ControlText G2_GetBG3ControlText(void) { return ARKEON_GX_BG_CONTROL(0, 3, GXBg23ControlText); }
static inline GXBg23ControlAffine G2_GetBG3ControlAffine(void) { return ARKEON_GX_BG_CONTROL(0, 3, GXBg23ControlAffine); }
static inline GXBg23Control256x16Pltt G2_GetBG3Control256x16Pltt(void) { return ARKEON_GX_BG_CONTROL(0, 3, GXBg23Control256x16Pltt); }

static inline GXBg01Control G2S_GetBG0Control(void) { return ARKEON_GX_BG_CONTROL(1, 0, GXBg01Control); }
static inline GXBg01Control G2S_GetBG1Control(void) { return ARKEON_GX_BG_CONTROL(1, 1, GXBg01Control); }
static inline GXBg23ControlText G2S_GetBG2ControlText(void) { return ARKEON_GX_BG_CONTROL(1, 2, GXBg23ControlText); }
static inline GXBg23ControlAffine G2S_GetBG2ControlAffine(void) { return ARKEON_GX_BG_CONTROL(1, 2, GXBg23ControlAffine); }
static inline GXBg23Control256x16Pltt G2S_GetBG2Control256x16Pltt(void) { return ARKEON_GX_BG_CONTROL(1, 2, GXBg23Control256x16Pltt); }
static inline GXBg23ControlText G2S_GetBG3ControlText(void) { return ARKEON_GX_BG_CONTROL(1, 3, GXBg23ControlText); }
static inline GXBg23ControlAffine G2S_GetBG3ControlAffine(void) { return ARKEON_GX_BG_CONTROL(1, 3, GXBg23ControlAffine); }
static inline GXBg23Control256x16Pltt G2S_GetBG3Control256x16Pltt(void) { return ARKEON_GX_BG_CONTROL(1, 3, GXBg23Control256x16Pltt); }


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
