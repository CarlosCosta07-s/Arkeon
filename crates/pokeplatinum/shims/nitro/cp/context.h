#ifndef ARKEON_NITRO_CP_CONTEXT_HOST_H
#define ARKEON_NITRO_CP_CONTEXT_HOST_H

#include <nitro/types.h>

/*
 * Host-native ARM9 coprocessor context shape from NitroSDK v4.
 * u64 fields retain the host C compiler's natural alignment (8 on x64/arm64).
 * The separate Rust wire type uses packed guest u32 words and is not this type.
 */
typedef struct CPContext {
    u64 div_numer;
    u64 div_denom;
    u64 sqrt;
    u16 div_mode;
    u16 sqrt_mode;
} CPContext;

#endif
