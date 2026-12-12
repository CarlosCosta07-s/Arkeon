#ifndef ARKEON_POKEPLATINUM_SOUND_SHIM_H
#define ARKEON_POKEPLATINUM_SOUND_SHIM_H

/*
 * Narrow declaration surface for the original Platinum title/opening units.
 * This file only lets the original C sources compile against explicit function
 * contracts. It does not provide audio behavior or linkable fake success.
 */
#include <nitro/types.h>

/*
 * The title-screen sequence occupies SSEQ index 1173 in the pinned
 * pret/pokeplatinum res/sound/pl_sound_data.json seqInfo table. This numeric
 * ID allows the original source to compile; it does not provide audio data
 * or an implementation of the sound service.
 */
#define SEQ_TITLE00_sseq 1172u
#define SEQ_TITLE01_sseq 1173u

enum SoundScene {
    SOUND_SCENE_NONE = 0,
    SOUND_SCENE_TITLE_SCREEN = 1
};

void Sound_SetScene(u8 scene);
BOOL Sound_SetSceneAndPlayBGM(u8 scene, u16 bgmID, int unused);
void Sound_FadeOutBGM(int targetVolume, int frames);
BOOL Sound_IsFadeActive(void);

#endif
