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

typedef int16_t fx16;

typedef struct VecFx16 {
    fx16 x;
    fx16 y;
    fx16 z;
} VecFx16;

/* NitroSDK MtxFx33: a row-major 3x3 matrix of fx32 elements. */
/* NitroSDK MtxFx22: four signed 20.12 matrix elements. */
typedef struct MtxFx22 {
    fx32 _00;
    fx32 _01;
    fx32 _10;
    fx32 _11;
} MtxFx22;

typedef struct MtxFx33 {
    fx32 _00;
    fx32 _01;
    fx32 _02;
    fx32 _10;
    fx32 _11;
    fx32 _12;
    fx32 _20;
    fx32 _21;
    fx32 _22;
} MtxFx33;

/* NitroSDK MtxFx43 data layout (4 rows x 3 columns, signed 20.12). */
typedef union MtxFx43 {
    struct {
        fx32 _00, _01, _02;
        fx32 _10, _11, _12;
        fx32 _20, _21, _22;
        fx32 _30, _31, _32;
    };
    fx32 m[4][3];
    fx32 a[12];
} MtxFx43;

#endif
