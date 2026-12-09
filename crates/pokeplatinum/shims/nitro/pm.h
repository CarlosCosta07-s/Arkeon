#ifndef ARKEON_POKEPLATINUM_NITRO_PM_H
#define ARKEON_POKEPLATINUM_NITRO_PM_H

#include <nitro/types.h>

typedef enum PMBackLightSwitch {
    PM_BACKLIGHT_OFF = 0,
    PM_BACKLIGHT_ON = 1
} PMBackLightSwitch;

void PM_Init(void);
void PM_GetBackLight(PMBackLightSwitch *top, PMBackLightSwitch *bottom);

#endif
