#ifndef ARKEON_POKEPLATINUM_NITRO_GX_COMMON_SHIM_H
#define ARKEON_POKEPLATINUM_NITRO_GX_COMMON_SHIM_H

/*
 * Narrow GX common data contract used by the pinned Platinum SPL headers.
 * GXRgb and the DS color packing macro are owned by nitro/gx.h; this header
 * provides the channel positions/masks used by SPL's inline color helpers.
 * It does not implement the GX register interface.
 */
#include <nitro/gx.h>
#include <nitro/fx/fx.h>

#define GX_RGB_R_SHIFT 0
#define GX_RGB_R_MASK  0x001F
#define GX_RGB_G_SHIFT 5
#define GX_RGB_G_MASK  0x03E0
#define GX_RGB_B_SHIFT 10
#define GX_RGB_B_MASK  0x7C00

#endif
