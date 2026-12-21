/*
 * Matrix construction routines derived from Project-Holon/eidos:
 *   sdk/asm/MTX_Rot22_.c
 *   sdk/asm/MTX_RotX33_.c
 *   sdk/asm/MTX_RotY33_.c
 *   sdk/asm/MTX_RotZ33_.c
 *   sdk/asm/MTX_RotY43_.c
 *   sdk/asm/MTX_Scale43_.c
 *
 * Copyright (c) 2026 Oukil Ilias. Used under the MIT License.
 * Full notice: LICENSES/EIDOS-MIT.txt
 *
 * Arkeon adaptation:
 *   - use local C declarations for the SDK matrix layouts;
 *   - preserve raw fx32 bit patterns and wrapping negation via unsigned math;
 *   - keep generic MTX symbols isolated from the Platinum renderer.
 *
 * fx32 uses 20.12 fixed point; one is 0x1000.
 */

#include <stdint.h>
#include <string.h>

#include "arkeon_mtx.h"
#include "arkeon_fx_arith.h"
#include "arkeon_fx_trig.h"

#define FX32_ONE 0x1000u

void MTX_Rot22_(MtxFx22 *destination, int32_t sin_value, int32_t cos_value)
{
    uint32_t *matrix = (uint32_t *)destination->elements;

    matrix[0] = (uint32_t)cos_value;
    matrix[1] = (uint32_t)sin_value;
    matrix[2] = 0u - (uint32_t)sin_value;
    matrix[3] = (uint32_t)cos_value;
}

void MTX_RotX33_(MtxFx33 *destination, int32_t sin_value, int32_t cos_value)
{
    uint32_t *matrix = (uint32_t *)destination->elements;

    matrix[0] = FX32_ONE;
    matrix[1] = 0;
    matrix[2] = 0;
    matrix[3] = 0;
    matrix[4] = (uint32_t)cos_value;
    matrix[5] = (uint32_t)sin_value;
    matrix[6] = 0;
    matrix[7] = 0u - (uint32_t)sin_value;
    matrix[8] = (uint32_t)cos_value;
}

void MTX_RotY33_(MtxFx33 *destination, int32_t sin_value, int32_t cos_value)
{
    uint32_t *matrix = (uint32_t *)destination->elements;

    matrix[0] = (uint32_t)cos_value;
    matrix[1] = 0;
    matrix[2] = 0u - (uint32_t)sin_value;
    matrix[3] = 0;
    matrix[4] = FX32_ONE;
    matrix[5] = 0;
    matrix[6] = (uint32_t)sin_value;
    matrix[7] = 0;
    matrix[8] = (uint32_t)cos_value;
}

void MTX_RotZ33_(MtxFx33 *destination, int32_t sin_value, int32_t cos_value)
{
    uint32_t *matrix = (uint32_t *)destination->elements;

    matrix[0] = (uint32_t)cos_value;
    matrix[1] = (uint32_t)sin_value;
    matrix[2] = 0;
    matrix[3] = 0u - (uint32_t)sin_value;
    matrix[4] = (uint32_t)cos_value;
    matrix[5] = 0;
    matrix[6] = 0;
    matrix[7] = 0;
    matrix[8] = FX32_ONE;
}

/*
 * NitroSDK-compatible 3x3 fixed-point matrix concatenation. The operation
 * computes left * right, uses the SDK 20.12 multiply rounding per product,
 * wraps additions to the low 32 bits, and is safe when result aliases either
 * input matrix.
 */
void MTX_Concat33_(const MtxFx33 *left, const MtxFx33 *right, MtxFx33 *result)
{
    const uint32_t *a;
    const uint32_t *b;
    uint32_t output[9];
    uint32_t row;
    uint32_t column;

    if (left == NULL || right == NULL || result == NULL) {
        return;
    }
    a = (const uint32_t *)left->elements;
    b = (const uint32_t *)right->elements;

    for (row = 0; row < 3u; row++) {
        for (column = 0; column < 3u; column++) {
            const int32_t p0 = FX_MulFunc((int32_t)a[row * 3u], (int32_t)b[column]);
            const int32_t p1 = FX_MulFunc((int32_t)a[row * 3u + 1u], (int32_t)b[3u + column]);
            const int32_t p2 = FX_MulFunc((int32_t)a[row * 3u + 2u], (int32_t)b[6u + column]);
            output[row * 3u + column] = (uint32_t)p0 + (uint32_t)p1 + (uint32_t)p2;
        }
    }
    memcpy(result->elements, output, sizeof(output));
}

void MTX_Rot33Vec(MtxFx33 *outRot, const ArkeonVecFx32 *angles)
{
    MtxFx33 temporary;

    if (outRot == NULL || angles == NULL) {
        return;
    }

    MTX_RotX33_(
        outRot,
        FX_SinIdx((uint16_t)angles->x),
        FX_CosIdx((uint16_t)angles->x));
    MTX_RotY33_(
        &temporary,
        FX_SinIdx((uint16_t)angles->y),
        FX_CosIdx((uint16_t)angles->y));
    MTX_Concat33_(outRot, &temporary, outRot);
    MTX_RotZ33_(
        &temporary,
        FX_SinIdx((uint16_t)angles->z),
        FX_CosIdx((uint16_t)angles->z));
    MTX_Concat33_(outRot, &temporary, outRot);
}

void MTX_RotY43_(MtxFx43 *destination, int32_t sin_value, int32_t cos_value)
{
    uint32_t *matrix = (uint32_t *)destination->elements;

    matrix[0] = (uint32_t)cos_value;
    matrix[1] = 0;
    matrix[2] = 0u - (uint32_t)sin_value;
    matrix[3] = 0;
    matrix[4] = FX32_ONE;
    matrix[5] = 0;
    matrix[6] = (uint32_t)sin_value;
    matrix[7] = 0;
    matrix[8] = (uint32_t)cos_value;
    matrix[9] = 0;
    matrix[10] = 0;
    matrix[11] = 0;
}

void MTX_Scale43_(MtxFx43 *destination, int32_t x, int32_t y, int32_t z)
{
    uint32_t *matrix = (uint32_t *)destination->elements;
    uint32_t index;

    for (index = 0; index < 12u; index++) {
        matrix[index] = 0;
    }
    matrix[0] = (uint32_t)x;
    matrix[4] = (uint32_t)y;
    matrix[8] = (uint32_t)z;
}


/*
 * Additional generic matrix operations derived from Project-Holon/eidos:
 *   sdk/asm/func_0207ADC4.c (MTX_Identity33_)
 *   sdk/asm/func_0207B598.c (MTX_Identity43_)
 *   sdk/asm/func_0207BDB4.c (MTX_Identity44_)
 *   sdk/asm/func_0207BDE0.c (MTX_Copy44To43_)
 *
 * Copyright (c) 2026 Oukil Ilias. Used under the MIT License.
 * Full notice: LICENSES/EIDOS-MIT.txt
 *
 * Arkeon-only additions: Identity22 and RotX43 are implemented independently
 * from the generic matrix layouts and the corresponding SDK axis convention.
 */

void MTX_Identity22_(MtxFx22 *destination)
{
    uint32_t *matrix = (uint32_t *)destination->elements;

    matrix[0] = FX32_ONE;
    matrix[1] = 0;
    matrix[2] = 0;
    matrix[3] = FX32_ONE;
}

void MTX_Identity33_(MtxFx33 *destination)
{
    uint32_t *matrix = (uint32_t *)destination->elements;
    uint32_t index;

    for (index = 0; index < 9u; index++) {
        matrix[index] = (index % 4u == 0u) ? FX32_ONE : 0u;
    }
}

void MTX_Identity43_(MtxFx43 *destination)
{
    uint32_t *matrix = (uint32_t *)destination->elements;
    uint32_t index;

    for (index = 0; index < 12u; index++) {
        matrix[index] = (index == 0u || index == 4u || index == 8u)
            ? FX32_ONE : 0u;
    }
}

void MTX_Identity44_(MtxFx44 *destination)
{
    uint32_t *matrix = (uint32_t *)destination->elements;
    uint32_t index;

    for (index = 0; index < 16u; index++) {
        matrix[index] = (index % 5u == 0u) ? FX32_ONE : 0u;
    }
}

void MTX_RotX43_(MtxFx43 *destination, int32_t sin_value, int32_t cos_value)
{
    uint32_t *matrix = (uint32_t *)destination->elements;

    matrix[0] = FX32_ONE;
    matrix[1] = 0;
    matrix[2] = 0;
    matrix[3] = 0;
    matrix[4] = (uint32_t)cos_value;
    matrix[5] = (uint32_t)sin_value;
    matrix[6] = 0;
    matrix[7] = 0u - (uint32_t)sin_value;
    matrix[8] = (uint32_t)cos_value;
    matrix[9] = 0;
    matrix[10] = 0;
    matrix[11] = 0;
}

void MTX_Copy44To43_(const MtxFx44 *source, MtxFx43 *destination)
{
    const uint32_t *input = (const uint32_t *)source->elements;
    uint32_t *output = (uint32_t *)destination->elements;
    uint32_t row;
    uint32_t column;

    for (row = 0; row < 4u; row++) {
        for (column = 0; column < 3u; column++) {
            output[row * 3u + column] = input[row * 4u + column];
        }
    }
}

void func_0207ADC4(void *destination)
{
    MTX_Identity33_((MtxFx33 *)destination);
}

void func_0207B598(void *destination)
{
    MTX_Identity43_((MtxFx43 *)destination);
}

void func_0207BDB4(void *destination)
{
    MTX_Identity44_((MtxFx44 *)destination);
}

void func_0207BDE0(const void *source, void *destination)
{
    MTX_Copy44To43_((const MtxFx44 *)source, (MtxFx43 *)destination);
}
