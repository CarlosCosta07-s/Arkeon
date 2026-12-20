#ifndef ARKEON_POKEPLATINUM_SOUND_PLAYBACK_SHIM_H
#define ARKEON_POKEPLATINUM_SOUND_PLAYBACK_SHIM_H

/*
 * Narrow declaration surface for the original title-screen sound calls.
 * No playback implementation is supplied by this compatibility header.
 */
#include <nitro/types.h>

void Sound_StopBGM(u16 bgmID, int fadeOutFrames);
BOOL Sound_PlayPokemonCry(u16 species, u8 form);
BOOL Sound_IsPokemonCryPlaying(void);

#endif
