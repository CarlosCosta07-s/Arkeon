/*
 * Compile the original Platinum play_time.c and play_time_manager.c unchanged.
 * The Timer 3 clock they read is provided by arkeon-engine.
 *
 * Source: pret/pokeplatinum at the revision pinned by sync_pokeplatinum.sh.
 */
#include <nitro.h>

#include "play_time.c"
#include "play_time_manager.c"

/* Power-on reset of the play time manager's BSS. */
void Arkeon_Pokeplatinum_ResetPlayTimeUnitGlobals(void)
{
    sStarted = FALSE;
    sDummy = 0;
    sLastTimestamp = 0;
    sCurrentTimestamp = 0;
    sPlayTime = NULL;
}
