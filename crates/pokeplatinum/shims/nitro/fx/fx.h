#ifndef ARKEON_POKEPLATINUM_NITRO_FX_SHIM_H
#define ARKEON_POKEPLATINUM_NITRO_FX_SHIM_H

/*
 * Minimal fixed-point vector declarations needed to parse sprite headers
 * transitively included by Platinum save structures. This is not an
 * implementation of the Nitro fixed-point math API.
 */
#include <stdint.h>

typedef float f32;
typedef int32_t fx32;

typedef struct VecFx32 {
    fx32 x;
    fx32 y;
    fx32 z;
} VecFx32;

#endif
