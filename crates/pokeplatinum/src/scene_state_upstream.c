/*
 * Original Platinum scene/swap state initializer, extracted from:
 * pret/pokeplatinum src/unk_0202419C.c
 *
 * Upstream revision: 79f40c44924565dc1e88a498db9728f633dabe01
 *
 * Nitro GXSortMode and GXBufferMode are 32-bit C enums on the target ABI.
 * The Arkeon shims expose those exact enum values and route G3X_Reset /
 * G3_SwapBuffers through the session's real GX MMIO device.
 */

#include <nitro.h>
#include <string.h>

typedef struct {
    BOOL pending;
    GXSortMode sort_mode;
    GXBufferMode buffer_mode;
} PlatinumSceneSwapState;

static PlatinumSceneSwapState sPlatinumSceneSwapState;

void sub_0202419C(void)
{
    memset(&sPlatinumSceneSwapState, 0, sizeof(PlatinumSceneSwapState));
    sPlatinumSceneSwapState.pending = FALSE;
}

void G3_ResetG3X(void)
{
    G3X_Reset();
}

void G3_RequestSwapBuffers(GXSortMode sort_mode, GXBufferMode buffer_mode)
{
    sPlatinumSceneSwapState.sort_mode = sort_mode;
    sPlatinumSceneSwapState.buffer_mode = buffer_mode;
    sPlatinumSceneSwapState.pending = TRUE;
}

void sub_020241CC(void)
{
    if (sPlatinumSceneSwapState.pending) {
        G3_SwapBuffers(sPlatinumSceneSwapState.sort_mode, sPlatinumSceneSwapState.buffer_mode);
        sPlatinumSceneSwapState.pending = FALSE;
    }
}

/* Narrow diagnostic probe: confirms that the original initializer cleared it. */
int Arkeon_PlatinumSceneSwapIsPending(void)
{
    return sPlatinumSceneSwapState.pending != FALSE;
}

/* Power-on (BSS) state of this unit; used only by the engine machine reset. */
void Arkeon_Pokeplatinum_ResetSceneStateUnitGlobals(void)
{
    memset(&sPlatinumSceneSwapState, 0, sizeof(sPlatinumSceneSwapState));
}
