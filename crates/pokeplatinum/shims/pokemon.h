#ifndef ARKEON_POKEPLATINUM_POKEMON_SHIM_H
#define ARKEON_POKEPLATINUM_POKEMON_SHIM_H

#include "party.h"

void Pokemon_Init(Pokemon *mon);
u32 Pokemon_GetValue(Pokemon *mon, enum PokemonDataParam param, void *destination);

/* Original Platinum declaration; the concrete template is defined by pokemon_sprite.h. */
struct PokemonSpriteTemplate;
void BuildPokemonSpriteTemplate(
    struct PokemonSpriteTemplate *spriteTemplate,
    u16 species,
    u8 gender,
    u8 face,
    u8 shiny,
    u8 form,
    u32 personality
);

#endif
