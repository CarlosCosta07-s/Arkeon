#ifndef ARKEON_POKEPLATINUM_NITRO_MATH_H
#define ARKEON_POKEPLATINUM_NITRO_MATH_H

#include <nitro/types.h>

/* The Platinum callsite carries this Nitro context by pointer only. */
typedef struct MATHRandContext32 MATHRandContext32;

#define MATH_MD5_DIGEST_SIZE 16u

void MATH_CalcMD5(u8 *digest, const void *data, u32 size);

#endif
