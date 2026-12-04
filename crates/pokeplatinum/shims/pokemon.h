#ifndef ARKEON_POKEPLATINUM_POKEMON_SHIM_H
#define ARKEON_POKEPLATINUM_POKEMON_SHIM_H

#include "constants/pokemon.h"
#include "struct_defs/pokemon.h"

void Pokemon_Init(Pokemon *mon);
u32 Pokemon_GetValue(Pokemon *mon, enum PokemonDataParam param, void *destination);

#endif
