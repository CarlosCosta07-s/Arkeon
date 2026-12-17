/*
 * Arkeon host providers for the pure NitroSDK fx_vec operations used by
 * original Platinum camera code.
 *
 * This header defines only the public vector data layout and C ABI. The
 * implementations are Arkeon code; they do not emulate DS hardware state.
 */
#ifndef ARKEON_FX_VEC_H
#define ARKEON_FX_VEC_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct ArkeonVecFx32 {
    int32_t x;
    int32_t y;
    int32_t z;
} ArkeonVecFx32;

void VEC_Add(const ArkeonVecFx32 *a, const ArkeonVecFx32 *b, ArkeonVecFx32 *ab);
void VEC_Subtract(const ArkeonVecFx32 *a, const ArkeonVecFx32 *b, ArkeonVecFx32 *ab);
int32_t VEC_Mag(const ArkeonVecFx32 *vector);
void VEC_Normalize(const ArkeonVecFx32 *source, ArkeonVecFx32 *destination);
int32_t VEC_AngleBetween(const ArkeonVecFx32 *a, const ArkeonVecFx32 *b);

#ifdef __cplusplus
}
#endif

#endif
