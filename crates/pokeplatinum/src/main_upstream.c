/*
 * Host compilation wrapper for the original Pokémon Platinum main.c.
 *
 * NitroMain is archived as a native host object, but no active runtime symbol
 * references it yet. This deliberately keeps its unresolved service closure
 * out of application links until the real implementations are connected.
 *
 * Source: pret/pokeplatinum, pinned by scripts/sync_pokeplatinum.sh.
 * Do not add gameplay substitutes or success-only SDK stubs here.
 */
#include <nitro.h>
#include "main_upstream_abi.h"

#if defined(__clang__)
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunused-variable"
#pragma clang diagnostic ignored "-Wsign-compare"
#elif defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wunused-variable"
#pragma GCC diagnostic ignored "-Wsign-compare"
#endif

/*
 * Nitro's crt0 clears BSS before entering NitroMain. The host process does not
 * reload its static data section between game sessions, so reproduce the
 * zero-valued BSS state of this one flag before any upstream call can observe
 * it (the no-backup branch can call HandleConsoleFold before the later
 * assignment inside the original NitroMain body).
 */
#define NitroMain Arkeon_Pokeplatinum_NitroMainOriginal
#include "main.c"
#undef NitroMain

#if defined(__clang__)
#pragma clang diagnostic pop
#elif defined(__GNUC__)
#pragma GCC diagnostic pop
#endif

/*
 * Export the original entry name expected by the host. This wrapper performs
 * only the crt0 BSS initialization that the DS would have done before entry;
 * the actual game startup and loop remain the unmodified upstream NitroMain.
 */
void NitroMain(void)
{
    gIgnoreCartridgeForWake = FALSE;
    Arkeon_Pokeplatinum_NitroMainOriginal();
}
