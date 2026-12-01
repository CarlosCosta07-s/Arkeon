/*
 * Arkeon host declarations for Nintendo DS fixed-point matrix primitives.
 * The C symbols are implemented in mtx.c; see THIRD_PARTY_NOTICES.md.
 */
#ifndef ARKEON_MTX_H
#define ARKEON_MTX_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    int32_t elements[4];
} MtxFx22;

typedef struct {
    int32_t elements[9];
} MtxFx33;

typedef struct {
    int32_t elements[12];
} MtxFx43;

void MTX_Rot22_(MtxFx22 *destination, int32_t sin_value, int32_t cos_value);
void MTX_RotX33_(MtxFx33 *destination, int32_t sin_value, int32_t cos_value);
void MTX_RotY33_(MtxFx33 *destination, int32_t sin_value, int32_t cos_value);
void MTX_RotZ33_(MtxFx33 *destination, int32_t sin_value, int32_t cos_value);
void MTX_RotY43_(MtxFx43 *destination, int32_t sin_value, int32_t cos_value);
void MTX_Scale43_(MtxFx43 *destination, int32_t x, int32_t y, int32_t z);

#ifdef __cplusplus
}
#endif

#endif
