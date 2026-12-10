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

#include "main.c"

#if defined(__clang__)
#pragma clang diagnostic pop
#elif defined(__GNUC__)
#pragma GCC diagnostic pop
#endif
