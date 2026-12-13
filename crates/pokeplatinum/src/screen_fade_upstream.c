/*
 * Original Pokémon Platinum screen transition implementation.
 *
 * Both source files share private declarations and the original callback
 * table, so they are compiled into one host translation unit. No fade
 * algorithm is rewritten here.
 */
#include <nitro.h>
#include <string.h>

#include "screen_fade.c"
#include "screen_fade_funcs.c"

/*
 * Nitro's crt0 clears the manager as part of a new machine image. The host
 * process survives session resets, so restore the complete BSS/data object
 * explicitly. ZeroScreenFadeManager alone intentionally preserves fields
 * outside its nested state, including savedColor.
 */
void Arkeon_Pokeplatinum_ResetScreenFadeUnitGlobals(void)
{
    memset(&sScreenFadeManager, 0, sizeof(sScreenFadeManager));
}

/* Narrow regression probes used by the engine's machine-reset test. */
void Arkeon_Pokeplatinum_ScreenFadeResetProbeSeed(void)
{
    sScreenFadeManager.active = TRUE;
    sScreenFadeManager.savedColor = 0x7FFF;
}

int Arkeon_Pokeplatinum_ScreenFadeResetProbeIsZero(void)
{
    const ScreenFadeManager powerOn = { 0 };
    return memcmp(&sScreenFadeManager, &powerOn, sizeof(powerOn)) == 0 ? 1 : 0;
}
