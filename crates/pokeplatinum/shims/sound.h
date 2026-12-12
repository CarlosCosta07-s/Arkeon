#ifndef ARKEON_POKEPLATINUM_SOUND_SHIM_H
#define ARKEON_POKEPLATINUM_SOUND_SHIM_H

/*
 * Narrow declaration surface for the original Platinum title/opening units.
 * This file only lets the original C sources compile against explicit function
 * contracts. It does not provide audio behavior or linkable fake success.
 */
#include <nitro/types.h>

enum SoundScene {
    SOUND_SCENE_NONE = 0,
    SOUND_SCENE_TITLE_SCREEN = 1
};

void Sound_SetScene(u8 scene);
BOOL Sound_SetSceneAndPlayBGM(u8 scene, u16 bgmID, int unused);
void Sound_FadeOutBGM(int targetVolume, int frames);
BOOL Sound_IsFadeActive(void);

#endif
