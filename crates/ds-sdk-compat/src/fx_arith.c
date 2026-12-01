/*
 * Host fallback for Nintendo DS FX_Mul.
 *
 * The public SDK contract computes ((s64)left * right + 0x800) >> 12.
 * This Arkeon implementation is independent of NitroSDK source: it preserves
 * the 20.12 fixed-point rounding rule and defines arithmetic right shift
 * explicitly for negative values.
 */

#include <stdint.h>
#include <string.h>

#include "arkeon_fx_arith.h"

static int64_t arithmetic_shift_12(int64_t value)
{
    if (value >= 0) {
        return value / 4096;
    }
    return -(((-value) + 4095) / 4096);
}

int32_t FX_MulFunc(int32_t left, int32_t right)
{
    const int64_t product = (int64_t)left * (int64_t)right;
    const int64_t rounded = arithmetic_shift_12(product + 0x800LL);
    const uint32_t result_bits = (uint32_t)rounded;
    int32_t result;

    /* Preserve the low 32 bits of FX32_CAST without signed overflow. */
    memcpy(&result, &result_bits, sizeof(result));
    return result;
}
