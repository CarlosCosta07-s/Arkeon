/*
 * Native host wrapper for the original Platinum message.c.
 *
 * This compiles the upstream MessageBank and MessageLoader implementations
 * into the Arkeon C archive. They are not yet called by the active SaveData
 * bootstrap; the live NitroFS/session binding must be present before any
 * MessageLoader access is executed.
 *
 * Source: pret/pokeplatinum at the revision pinned by sync_pokeplatinum.sh.
 */
#include <nitro.h>

#if defined(__clang__)
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wsign-compare"
#pragma clang diagnostic ignored "-Wunused-parameter"
#pragma clang diagnostic ignored "-Wunused-variable"
#pragma clang diagnostic ignored "-Wunused-but-set-variable"
#elif defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wsign-compare"
#pragma GCC diagnostic ignored "-Wunused-parameter"
#pragma GCC diagnostic ignored "-Wunused-variable"
#pragma GCC diagnostic ignored "-Wunused-but-set-variable"
#endif

#include "message.c"

#if defined(__clang__)
#pragma clang diagnostic pop
#elif defined(__GNUC__)
#pragma GCC diagnostic pop
#endif
