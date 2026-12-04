#ifndef ARKEON_POKEPLATINUM_NITRO_SHIM_H
#define ARKEON_POKEPLATINUM_NITRO_SHIM_H

/*
 * Minimal host contract for the audited Platinum units.
 * This is not a replacement implementation of the NitroSDK.
 */
#include <stdint.h>
#include <stdlib.h>

typedef uint8_t u8;
typedef int8_t s8;
typedef uint16_t u16;
typedef int16_t s16;
typedef uint32_t u32;
typedef int32_t s32;
typedef uint64_t u64;
typedef int64_t s64;
typedef int BOOL;

#include <nitro/gx.h>

#ifndef MATH_MAX
#define MATH_MAX(value_a, value_b) ((value_a) > (value_b) ? (value_a) : (value_b))
#endif
#ifndef MATH_MIN
#define MATH_MIN(value_a, value_b) ((value_a) < (value_b) ? (value_a) : (value_b))
#endif

#define TRUE 1
#define FALSE 0

/* Nitro alignment helper used by data-only upstream structure headers. */
#ifndef ALIGN_4
#if defined(_MSC_VER)
#define ALIGN_4 __declspec(align(4))
#else
#define ALIGN_4 __attribute__((aligned(4)))
#endif
#endif

static inline void Arkeon_NitroAssertFail(void)
{
    abort();
}

#define GF_ASSERT(expression) ((expression) ? (void)0 : Arkeon_NitroAssertFail())

_Static_assert(sizeof(u8) == 1, "Nitro u8 must be 8 bits");
_Static_assert(sizeof(u16) == 2, "Nitro u16 must be 16 bits");
_Static_assert(sizeof(u32) == 4, "Nitro u32 must be 32 bits");
_Static_assert(sizeof(u64) == 8, "Nitro u64 must be 64 bits");
_Static_assert(sizeof(BOOL) == sizeof(int), "Nitro BOOL host ABI must match int");

#include <nitro/fs/file.h>
#include <nitro/fs/archive.h>

#endif
