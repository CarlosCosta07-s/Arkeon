/*
 * Arkeon host declarations for Nintendo DS fixed-point arithmetic helpers.
 * FX_MulFunc is the host fallback target selected by the SDK FX_Mul macro.
 */
#ifndef ARKEON_FX_ARITH_H
#define ARKEON_FX_ARITH_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

int32_t FX_MulFunc(int32_t left, int32_t right);

#ifdef __cplusplus
}
#endif

#endif
