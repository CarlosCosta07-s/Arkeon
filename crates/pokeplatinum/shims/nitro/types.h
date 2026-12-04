#ifndef ARKEON_POKEPLATINUM_NITRO_TYPES_SHIM_H
#define ARKEON_POKEPLATINUM_NITRO_TYPES_SHIM_H

/*
 * Fixed-width scalar aliases used by the original Platinum headers.
 * The host ABI is measured with the host compiler; these aliases preserve the
 * NitroSDK widths without modelling hardware registers or behavior.
 */
#include <stdint.h>

typedef uint8_t u8;
typedef int8_t s8;
typedef uint16_t u16;
typedef int16_t s16;
typedef uint32_t u32;
typedef int32_t s32;
typedef uint64_t u64;
typedef int64_t s64;
typedef int BOOL;

#endif
