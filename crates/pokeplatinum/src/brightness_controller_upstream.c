/*
 * Compile the original Platinum brightness_controller.c unchanged.
 * G2_SetBlendBrightness/G2S_SetBlendBrightness are provided by arkeon-engine
 * on the guest BLDCNT/BLDY registers.
 *
 * Source: pret/pokeplatinum at the revision pinned by sync_pokeplatinum.sh.
 */
#include <nitro.h>

#include "brightness_controller.c"

/* Power-on reset of this unit's BSS; both controllers are plain zero state. */
void Arkeon_Pokeplatinum_ResetBrightnessUnitGlobals(void)
{
    BrightnessController_ResetAllControllers();
}
