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

/*
 * Public NitroSDK-compatible entry points. FX_Mul keeps the documented
 * 20.12 rounding behaviour; FX_Div computes (numerator << 12) / denominator
 * with signed truncation toward zero and defined low-word wrapping.
 */
int32_t FX_Mul(int32_t left, int32_t right)
{
    return FX_MulFunc(left, right);
}

int32_t FX_Div(int32_t numerator, int32_t denominator)
{
    int64_t quotient;
    uint32_t result_bits;
    int32_t result;

    if (denominator == 0) {
        return numerator < 0 ? INT32_MIN : INT32_MAX;
    }

    quotient = ((int64_t)numerator * 4096LL) / (int64_t)denominator;
    result_bits = (uint32_t)quotient;
    memcpy(&result, &result_bits, sizeof(result));
    return result;
}

/*
 * NitroSDK FX_Sqrt contract for 20.12 values:
 *   - non-positive input returns zero;
 *   - the coprocessor receives (u64)value << 32;
 *   - FX_GetSqrtResult rounds the integer square root by 0x200 before >> 10.
 *
 * A host integer square root reproduces that contract without touching DS MMIO.
 */
static uint64_t fx_integer_sqrt_u64(uint64_t value)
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

int32_t FX_Sqrt(int32_t value)
{
    uint64_t hardware_result;
    uint64_t rounded;

    if (value <= 0) {
        return 0;
    }

    hardware_result = fx_integer_sqrt_u64((uint64_t)(uint32_t)value << 32);
    rounded = (hardware_result + UINT64_C(0x200)) >> 10;
    return (int32_t)rounded;
}

