/*
 * Narrow ABI bridge to the real Party implementation from the pinned
 * pret/pokeplatinum revision. No Party behavior is reimplemented here.
 */
#include <stddef.h>
#include <nitro.h>

#include "party.h"

typedef struct ArkeonPartyFunctionTable {
    int (*party_get_current_count)(const void *party);
    int (*party_get_capacity)(const void *party);
    void *(*party_get_pokemon_by_slot_index)(const void *party, int slot);
} ArkeonPartyFunctionTable;

static int Arkeon_Party_GetCurrentCount(const void *party)
{
    return Party_GetCurrentCount((const Party *)party);
}

static int Arkeon_Party_GetCapacity(const void *party)
{
    return Party_GetCapacity((const Party *)party);
}

static void *Arkeon_Party_GetPokemonBySlotIndex(const void *party, int slot)
{
    return Party_GetPokemonBySlotIndex((const Party *)party, slot);
}

void Arkeon_Pokeplatinum_PartyFunctions(ArkeonPartyFunctionTable *functions)
{
    functions->party_get_current_count = Arkeon_Party_GetCurrentCount;
    functions->party_get_capacity = Arkeon_Party_GetCapacity;
    functions->party_get_pokemon_by_slot_index = Arkeon_Party_GetPokemonBySlotIndex;
}

void Arkeon_Pokeplatinum_PartyLayout(size_t *values)
{
    values[0] = sizeof(Party);
    values[1] = _Alignof(Party);
    values[2] = offsetof(Party, capacity);
    values[3] = offsetof(Party, currentCount);
    values[4] = offsetof(Party, pokemon);
    values[5] = sizeof(Pokemon);
    values[6] = _Alignof(Pokemon);
}

/* Compile, do not copy, the actual upstream Party implementation. */
#include "party.c"
