#ifndef ARKEON_POKEPLATINUM_NITRO_FX_TRIG_SHIM_H
#define ARKEON_POKEPLATINUM_NITRO_FX_TRIG_SHIM_H

#include <nitro/fx/fx.h>

/*
 * NitroSDK FX_DEG_TO_IDX conversion, using the pinned SDK's 64-bit
 * 65536/360 scale and rounding bias. This is a numeric macro only.
 */
#define FX64C_65536_360 ((int64_t)781874935307LL)
#define FX_DEG_TO_IDX(deg) ((u16)((FX64C_65536_360 * (deg) + 0x80000000000LL) >> 44))

#endif
