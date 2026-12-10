/*
 * Host compilation wrapper for the original Platinum font_manager.c.
 *
 * Upstream: https://github.com/pret/pokeplatinum
 * Pinned revision: 79f40c44924565dc1e88a498db9728f633dabe01
 *
 * The implementation stays in the pinned, ignored external/pokeplatinum
 * checkout and is compiled unmodified. Warnings below are diagnostics of the
 * original code (const-discarding casts, unused parameters, switch coverage);
 * they are silenced only for this unit.
 */
#include <nitro.h>
#include <string.h>

#if defined(__clang__)
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wsign-compare"
#pragma clang diagnostic ignored "-Wunused-parameter"
#pragma clang diagnostic ignored "-Wswitch"
#pragma clang diagnostic ignored "-Wincompatible-pointer-types-discards-qualifiers"
#elif defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wsign-compare"
#pragma GCC diagnostic ignored "-Wunused-parameter"
#pragma GCC diagnostic ignored "-Wswitch"
#pragma GCC diagnostic ignored "-Wdiscarded-qualifiers"
#endif

#include "font_manager.c"

#if defined(__clang__)
#pragma clang diagnostic pop
#elif defined(__GNUC__)
#pragma GCC diagnostic pop
#endif
