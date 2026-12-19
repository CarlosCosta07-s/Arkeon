/*
 * Host wrapper for the original Platinum src/vram_transfer.c translation unit.
 * The source body is included unchanged from the pinned pret checkout; it
 * drives the host NNS Gfd transfer queue in nns_gfd_vram_transfer.c.
 */
#include <nitro.h>

#include "vram_transfer.c"

/*
 * A DS power-on reset zeroes BSS, so the module pointer starts NULL. The
 * manager and its task array live on the (separately reset) game heap, so only
 * the pointers are dropped here.
 */
void Arkeon_Pokeplatinum_ResetVramTransferUnitGlobals(void)
{
    sTransferTaskManager = NULL;
    Arkeon_NNS_GfdVramTransferReset();
}
