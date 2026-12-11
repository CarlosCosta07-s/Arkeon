#ifndef ARKEON_POKEPLATINUM_NITRO_MATH_H
#define ARKEON_POKEPLATINUM_NITRO_MATH_H

#include <nitro/types.h>

/* 64-bit linear congruential state (x, multiplier, increment), by value in
 * Platinum structs such as UnionRoomManager. */
typedef struct MATHRandContext32 {
    uint64_t x;
    uint64_t mul;
    uint64_t add;
} MATHRandContext32;

#define MATH_MD5_DIGEST_SIZE 16u

void MATH_CalcMD5(u8 *digest, const void *data, u32 size);

#endif
