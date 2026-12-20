#ifndef ARKEON_POKEPLATINUM_NITRO_GX_G3_SHIM_H
#define ARKEON_POKEPLATINUM_NITRO_GX_G3_SHIM_H

/*
 * Narrow NitroSDK GX3 compatibility declarations for the original Platinum
 * SPL headers. Existing GXPolygonMode/GXCull/MtxFx43 definitions remain owned
 * by nitro/gx_types.h; this file adds only the POLYGON_ATTR misc flags needed
 * by SPLManager. It does not implement GX hardware behavior.
 */
#include <nitro/gx_types.h>

typedef enum GXPolygonAttrMisc {
    GX_POLYGON_ATTR_MISC_NONE = 0,
    GX_POLYGON_ATTR_MISC_XLU_DEPTH_UPDATE = 1 << 11,
    GX_POLYGON_ATTR_MISC_FAR_CLIPPING = 1 << 12,
    GX_POLYGON_ATTR_MISC_DISP_1DOT = 1 << 13,
    GX_POLYGON_ATTR_MISC_DEPTHTEST_DECAL = 1 << 14,
    GX_POLYGON_ATTR_MISC_FOG = 1 << 15
} GXPolygonAttrMisc;

typedef enum GXLightId {
    GX_LIGHTID_0 = 0,
    GX_LIGHTID_1 = 1,
    GX_LIGHTID_2 = 2,
    GX_LIGHTID_3 = 3
} GXLightId;

#endif
