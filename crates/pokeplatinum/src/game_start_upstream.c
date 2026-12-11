/*
 * Compile the original Platinum game_start overlay translation unit.
 *
 * The LSF assigns this single-source overlay FSOverlayID 57. This places the
 * real save-start application templates and callbacks in the native archive,
 * but does not activate them: NitroMain and Overlay_LoadByID remain outside
 * the application's live call path until the full service/overlay closure is
 * available.
 *
 * Source: pret/pokeplatinum at the revision pinned by sync_pokeplatinum.sh.
 */
#include <nitro.h>

#if defined(__clang__)
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunused-parameter"
#elif defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wunused-parameter"
#endif

#include "game_start.c"

#if defined(__clang__)
#pragma clang diagnostic pop
#elif defined(__GNUC__)
#pragma GCC diagnostic pop
#endif
