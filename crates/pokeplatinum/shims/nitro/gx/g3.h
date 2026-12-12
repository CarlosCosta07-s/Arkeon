#ifndef ARKEON_POKEPLATINUM_NITRO_GX_G3_SHIM_H
#define ARKEON_POKEPLATINUM_NITRO_GX_G3_SHIM_H

/*
 * Narrow NitroSDK GX3 type shim for parsing the original Platinum SPL headers.
 * It supplies data declarations and numeric contracts only, not GX hardware
 * behavior or rendering implementations.
 */
#include <nitro/gx.h>
#include <nitro/fx/fx.h>

typedef enum GXPolygonMode {
    GX_POLYGONMODE_MODULATE = 0,
    GX_POLYGONMODE_DECAL = 1,
    GX_POLYGONMODE_TOON = 2,
    GX_POLYGONMODE_SHADOW = 3
} GXPolygonMode;

typedef enum GXCull {
    GX_CULL_ALL = 0,
    GX_CULL_FRONT = 1,
    GX_CULL_BACK = 2,
    GX_CULL_NONE = 3
} GXCull;

typedef enum GXPolygonAttrMisc {
    GX_POLYGON_ATTR_MISC_NONE = 0,
    GX_POLYGON_ATTR_MISC_XLU_DEPTH_UPDATE = 1 << 11,
    GX_POLYGON_ATTR_MISC_FAR_CLIPPING = 1 << 12,
    GX_POLYGON_ATTR_MISC_DISP_1DOT = 1 << 13,
    GX_POLYGON_ATTR_MISC_DEPTHTEST_DECAL = 1 << 14,
    GX_POLYGON_ATTR_MISC_FOG = 1 << 15
} GXPolygonAttrMisc;

#endif
