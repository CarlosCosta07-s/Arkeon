/*
 * Host compilation wrapper for the original Platinum narc.c.
 *
 * Upstream: https://github.com/pret/pokeplatinum
 * Pinned revision: 79f40c44924565dc1e88a498db9728f633dabe01
 *
 * The implementation stays in the pinned, ignored external/pokeplatinum
 * checkout. Archive member lookup uses only the NitroSDK FS_* file ABI, which
 * the engine binds to the session's cartridge NitroFsRuntime, and the Platinum
 * heap ABI owned by PlatinumHeapRuntime. No archive content is embedded here.
 */
#include <nitro.h>
#include <string.h>

#if defined(__clang__)
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wsign-compare"
#pragma clang diagnostic ignored "-Wunused-variable"
#pragma clang diagnostic ignored "-Wunused-but-set-variable"
#elif defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wsign-compare"
#pragma GCC diagnostic ignored "-Wunused-variable"
#pragma GCC diagnostic ignored "-Wunused-but-set-variable"
#endif

#include "narc.c"

#if defined(__clang__)
#pragma clang diagnostic pop
#elif defined(__GNUC__)
#pragma GCC diagnostic pop
#endif
