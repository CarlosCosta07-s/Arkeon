#ifndef ARKEON_POKEPLATINUM_NITRO_FX_VEC_SHIM_H
#define ARKEON_POKEPLATINUM_NITRO_FX_VEC_SHIM_H

/*
 * Platinum SPL uses this SDK header for the vector data types. The vector
 * structures are declared in the narrow fx.h compatibility contract.
 */
#include <nitro/fx/fx.h>

void VEC_Subtract(const VecFx32 *a, const VecFx32 *b, VecFx32 *ab);
void VEC_Normalize(const VecFx32 *source, VecFx32 *destination);

#endif
