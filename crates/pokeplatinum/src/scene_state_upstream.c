/*
 * Original Platinum scene/swap state initializer, extracted from:
 * pret/pokeplatinum src/unk_0202419C.c
 *
 * Upstream revision: 79f40c44924565dc1e88a498db9728f633dabe01
 *
 * Nitro GXSortMode and GXBufferMode are 32-bit C enums on the target ABI.
 * The host translation uses int for the two stored enum fields, preserving
 * the exact field width and layout needed by sub_0202419C.
 *
 * G3X_Reset and G3_SwapBuffers remain separate GX services and are not
 * implemented by this unit. This file includes only the original state reset.
 */

#include <nitro.h>
#include <string.h>

typedef struct {
    BOOL pending;
    int sort_mode;
    int buffer_mode;
} PlatinumSceneSwapState;

static PlatinumSceneSwapState sPlatinumSceneSwapState;

void sub_0202419C(void)
{
    memset(&sPlatinumSceneSwapState, 0, sizeof(PlatinumSceneSwapState));
    sPlatinumSceneSwapState.pending = FALSE;
}

/* Narrow diagnostic probe: confirms that the original initializer cleared it. */
int Arkeon_PlatinumSceneSwapIsPending(void)
{
    return sPlatinumSceneSwapState.pending != FALSE;
}
