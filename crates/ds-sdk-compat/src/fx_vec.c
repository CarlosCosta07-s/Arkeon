/*
 * Deterministic host implementations of the pure NitroSDK fx_vec helpers.
 *
 * These are Arkeon implementations of the fixed-point vector contracts. The
 * angle lookup uses the same 4096-step sine/cosine grid exported by the
 * project's audited fx_trig provider; it avoids host-libm differences.
 */
#include <limits.h>
#include <stdint.h>
#include <string.h>

#include "arkeon_fx_vec.h"
#include "arkeon_fx_arith.h"
#include "arkeon_fx_trig.h"

#define FX32_ONE 4096

static int32_t wrap_i32(uint32_t bits)
{
    int32_t result;
    memcpy(&result, &bits, sizeof(result));
    return result;
}

static uint64_t magnitude_i32(int32_t value)
{
    const int64_t wide = value;
    return (uint64_t)(wide < 0 ? -wide : wide);
}

static uint64_t square_i32(int32_t value)
{
    const uint64_t magnitude = magnitude_i32(value);
    return magnitude * magnitude;
}

/* Floor square root with no floating-point or host-specific rounding. */
static uint64_t integer_sqrt_u64(uint64_t value)
{
    uint64_t remainder = value;
    uint64_t root = 0;
    uint64_t bit = UINT64_C(1) << 62;

    while (bit > remainder) {
        bit >>= 2;
    }
    while (bit != 0) {
        if (remainder >= root + bit) {
            remainder -= root + bit;
            root = (root >> 1) + bit;
        } else {
            root >>= 1;
        }
        bit >>= 2;
    }
    return root;
}

static uint64_t vector_magnitude_u64(const ArkeonVecFx32 *vector)
{
    const uint64_t squared = square_i32(vector->x)
        + square_i32(vector->y)
        + square_i32(vector->z);
    return integer_sqrt_u64(squared);
}

void VEC_Add(const ArkeonVecFx32 *a, const ArkeonVecFx32 *b, ArkeonVecFx32 *ab)
{
    const ArkeonVecFx32 left = *a;
    const ArkeonVecFx32 right = *b;
    ArkeonVecFx32 result;

    result.x = wrap_i32((uint32_t)left.x + (uint32_t)right.x);
    result.y = wrap_i32((uint32_t)left.y + (uint32_t)right.y);
    result.z = wrap_i32((uint32_t)left.z + (uint32_t)right.z);
    *ab = result;
}

void VEC_Subtract(const ArkeonVecFx32 *a, const ArkeonVecFx32 *b, ArkeonVecFx32 *ab)
{
    const ArkeonVecFx32 left = *a;
    const ArkeonVecFx32 right = *b;
    ArkeonVecFx32 result;

    result.x = wrap_i32((uint32_t)left.x - (uint32_t)right.x);
    result.y = wrap_i32((uint32_t)left.y - (uint32_t)right.y);
    result.z = wrap_i32((uint32_t)left.z - (uint32_t)right.z);
    *ab = result;
}

int32_t VEC_Mag(const ArkeonVecFx32 *vector)
{
    const uint64_t magnitude = vector_magnitude_u64(vector);
    return magnitude > (uint64_t)INT32_MAX ? INT32_MAX : (int32_t)magnitude;
}

static int32_t normalize_component(int32_t component, uint64_t magnitude)
{
    const int64_t scaled = (int64_t)component * FX32_ONE;
    const int64_t divisor = (int64_t)magnitude;
    return (int32_t)(scaled / divisor);
}

void VEC_Normalize(const ArkeonVecFx32 *source, ArkeonVecFx32 *destination)
{
    const ArkeonVecFx32 input = *source;
    const uint64_t magnitude = vector_magnitude_u64(&input);
    ArkeonVecFx32 result;

    if (magnitude == 0) {
        result.x = 0;
        result.y = 0;
        result.z = 0;
    } else {
        result.x = normalize_component(input.x, magnitude);
        result.y = normalize_component(input.y, magnitude);
        result.z = normalize_component(input.z, magnitude);
    }
    *destination = result;
}

int32_t VEC_AngleBetween(const ArkeonVecFx32 *a, const ArkeonVecFx32 *b)
{
    ArkeonVecFx32 a_normalized;
    ArkeonVecFx32 b_normalized;
    int32_t cosine;
    int32_t sine;
    int64_t best_dot = INT64_MIN;
    int32_t best_angle = 0;
    uint32_t index;

    VEC_Normalize(a, &a_normalized);
    VEC_Normalize(b, &b_normalized);

    cosine = FX_MulFunc(a_normalized.z, b_normalized.z)
        + FX_MulFunc(a_normalized.x, b_normalized.x);
    sine = FX_MulFunc(a_normalized.z, b_normalized.x)
        - FX_MulFunc(a_normalized.x, b_normalized.z);

    /*
     * FX_Atan2Idx returns exact binary-angle values on the axes. Preserve
     * those values explicitly instead of letting the quantized table search
     * choose a neighbouring angle when one component is exactly zero.
     */
    if (cosine == 0) {
        return sine > 0 ? 0x4000 : (int32_t)0xC000;
    }
    if (sine == 0) {
        return cosine < 0 ? (int32_t)0x8000 : 0;
    }

    /*
     * For non-axis vectors, select the nearest entry from
     * the exact 4096-point table already used by FX_SinIdx/FX_CosIdx.
     */
    for (index = 0; index < 4096; index++) {
        const int32_t angle = (int32_t)(index << 4);
        const int64_t dot = (int64_t)FX_CosIdx(angle) * cosine
            + (int64_t)FX_SinIdx(angle) * sine;
        if (dot > best_dot) {
            best_dot = dot;
            best_angle = angle;
        }
    }
    return best_angle;
}
