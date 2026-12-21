/*
 * Arkeon host declarations for Nintendo DS fixed-point matrix primitives.
 * The C symbols are implemented in mtx.c; see THIRD_PARTY_NOTICES.md.
 */
#ifndef ARKEON_MTX_H
#define ARKEON_MTX_H

#include <stdint.h>
#include "arkeon_fx_vec.h"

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

typedef struct {
    int32_t elements[16];
} MtxFx44;

void MTX_Rot22_(MtxFx22 *destination, int32_t sin_value, int32_t cos_value);
void MTX_RotX33_(MtxFx33 *destination, int32_t sin_value, int32_t cos_value);
void MTX_RotY33_(MtxFx33 *destination, int32_t sin_value, int32_t cos_value);
void MTX_RotZ33_(MtxFx33 *destination, int32_t sin_value, int32_t cos_value);
void MTX_Rot33Vec(MtxFx33 *outRot, const ArkeonVecFx32 *angles);
void MTX_RotY43_(MtxFx43 *destination, int32_t sin_value, int32_t cos_value);
void MTX_Scale43_(MtxFx43 *destination, int32_t x, int32_t y, int32_t z);
void MTX_Identity22_(MtxFx22 *destination);
void MTX_Identity33_(MtxFx33 *destination);
void MTX_Concat33_(const MtxFx33 *left, const MtxFx33 *right, MtxFx33 *result);
void MTX_Identity43_(MtxFx43 *destination);
void MTX_Identity44_(MtxFx44 *destination);
void MTX_RotX43_(MtxFx43 *destination, int32_t sin_value, int32_t cos_value);
void MTX_Copy44To43_(const MtxFx44 *source, MtxFx43 *destination);

void func_0207ADC4(void *destination);
void func_0207B598(void *destination);
void func_0207BDB4(void *destination);
void func_0207BDE0(const void *source, void *destination);

#ifdef __cplusplus
}
#endif

#endif
