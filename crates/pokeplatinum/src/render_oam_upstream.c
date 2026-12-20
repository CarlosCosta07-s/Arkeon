/*
 * Host wrapper for the original Platinum src/render_oam.c, included unchanged from the
 * pinned pret checkout. Uses the host NNS g2d OAM manager and renderer core in nns_g2d_host.c. Its Utility_Clear2D* helpers live in sprite.c (not ported yet).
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

#include "render_oam.c"

#if defined(__clang__)
#pragma clang diagnostic pop
#elif defined(__GNUC__)
#pragma GCC diagnostic pop
#endif

/* A DS power-on reset zeroes BSS; the manager lives on the separately reset game heap. */
void Arkeon_Pokeplatinum_ResetRenderOamUnitGlobals(void)
{
    sOamManager = NULL;
}
