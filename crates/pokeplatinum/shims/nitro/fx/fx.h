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

#define FX32_SHIFT 12
#define FX32_ONE ((fx32)0x1000)
#define FX32_HALF ((fx32)0x0800)
#define FX32_ZERO ((fx32)0)
#define FX_F32_TO_FX32(x) ((fx32)(((x) > 0) ? ((x) * (1 << FX32_SHIFT) + 0.5f) : ((x) * (1 << FX32_SHIFT) - 0.5f)))
#define FX32_CONST(x) FX_F32_TO_FX32(x)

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
/* NitroSDK MtxFx32: 3x2 affine matrix (2x2 linear part plus translation in _20/_21). */
typedef struct MtxFx32 {
    fx32 _00;
    fx32 _01;
    fx32 _10;
    fx32 _11;
    fx32 _20;
    fx32 _21;
} MtxFx32;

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

/* NitroSDK 3x3 matrix helpers supplied by Arkeon's audited fixed-point layer. */
void MTX_Identity33_(MtxFx33 *destination);
void MTX_RotX33_(MtxFx33 *destination, fx32 sinValue, fx32 cosValue);
void MTX_RotY33_(MtxFx33 *destination, fx32 sinValue, fx32 cosValue);
void MTX_RotZ33_(MtxFx33 *destination, fx32 sinValue, fx32 cosValue);
void MTX_Concat33_(const MtxFx33 *left, const MtxFx33 *right, MtxFx33 *result);
#define MTX_Identity33 MTX_Identity33_
#define MTX_RotX33 MTX_RotX33_
#define MTX_RotY33 MTX_RotY33_
#define MTX_RotZ33 MTX_RotZ33_
#define MTX_Concat33 MTX_Concat33_


/* NitroSDK fixed-point functions used by screen_fade_funcs.c. */
fx32 FX_Mul(fx32 left, fx32 right);
fx32 FX_Div(fx32 numerator, fx32 denominator);
fx32 FX_Sqrt(fx32 value);
fx16 FX_SinIdx(int angle);
fx16 FX_CosIdx(int angle);

#endif
