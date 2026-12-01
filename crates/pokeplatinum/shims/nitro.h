#ifndef ARKEON_POKEPLATINUM_NITRO_SHIM_H
#define ARKEON_POKEPLATINUM_NITRO_SHIM_H

/*
 * Minimal host contract for pret/pokeplatinum/src/coins.c.
 * This is not a replacement implementation of the NitroSDK.
 */
#include <stdint.h>
#include <stdlib.h>

typedef uint16_t u16;
typedef uint32_t u32;
typedef int BOOL;

#define TRUE 1
#define FALSE 0

static inline void Arkeon_NitroAssertFail(void)
{
    abort();
}

#define GF_ASSERT(expression) ((expression) ? (void)0 : Arkeon_NitroAssertFail())

_Static_assert(sizeof(u16) == 2, "Nitro u16 must be 16 bits");
_Static_assert(sizeof(u32) == 4, "Nitro u32 must be 32 bits");
_Static_assert(sizeof(BOOL) == sizeof(int), "Nitro BOOL host ABI must match int");

#endif
