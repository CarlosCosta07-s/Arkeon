#ifndef ARKEON_POKEPLATINUM_NITRO_FX_CONST_SHIM_H
#define ARKEON_POKEPLATINUM_NITRO_FX_CONST_SHIM_H

/*
 * Minimal fixed-point constants required to parse Platinum map headers.
 * NitroSDK fx32 uses 12 fractional bits: 1.0 is 0x1000.
 * This shim supplies constants only; it is not a fixed-point math runtime.
 */
#include <nitro/fx/fx.h>

#ifndef FX16_SHIFT
#define FX16_SHIFT 12
#endif
#ifndef FX32_SHIFT
#define FX32_SHIFT 12
#endif
#ifndef FX32_ONE
#define FX32_ONE ((fx32)0x00001000L)
#endif
#ifndef FX32_HALF
#define FX32_HALF ((fx32)0x00000800L)
#endif

#endif
