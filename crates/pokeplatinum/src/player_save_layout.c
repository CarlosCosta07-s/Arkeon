/*
 * ABI measurement probe for the upstream PlayerSave declaration.
 * The structure itself comes from pret/pokeplatinum; this file does not
 * duplicate its fields or infer offsets.
 */
#include <nitro.h>
#include <stddef.h>

#include "save_player.h"

_Static_assert(sizeof(((PlayerSave *)0)->coins) == sizeof(u16),
               "PlayerSave.coins must remain a 16-bit value");

size_t Arkeon_PlayerSave_Size(void)
{
    return sizeof(PlayerSave);
}

size_t Arkeon_PlayerSave_Alignment(void)
{
    return _Alignof(PlayerSave);
}

size_t Arkeon_PlayerSave_Options_Offset(void)
{
    return offsetof(PlayerSave, options);
}

size_t Arkeon_PlayerSave_TrainerInfo_Offset(void)
{
    return offsetof(PlayerSave, info);
}

size_t Arkeon_PlayerSave_Coins_Offset(void)
{
    return offsetof(PlayerSave, coins);
}

size_t Arkeon_PlayerSave_PlayTime_Offset(void)
{
    return offsetof(PlayerSave, playTime);
}

size_t Arkeon_PlayerSave_TrailingPadding_Offset(void)
{
    return offsetof(PlayerSave, padding_2A);
}
