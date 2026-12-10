#ifndef ARKEON_POKEPLATINUM_NITRO_PM_H
#define ARKEON_POKEPLATINUM_NITRO_PM_H

#include <nitro/types.h>

typedef enum PMBackLightSwitch {
    PM_BACKLIGHT_OFF = 0,
    PM_BACKLIGHT_ON = 1
} PMBackLightSwitch;

typedef enum PMLCDTarget {
    PM_LCD_TOP = 0,
    PM_LCD_BOTTOM = 1,
    PM_LCD_ALL = 2
} PMLCDTarget;

typedef u32 PMWakeUpTrigger;
typedef u32 PMLogic;

#define PM_TRIGGER_POWER_BUTTON (1u << 0)
#define PM_TRIGGER_HOME_BUTTON  (1u << 1)
#define PM_TRIGGER_COVER_OPEN   (1u << 2)
#define PM_TRIGGER_CARD         (1u << 3)
#define PM_TRIGGER_CARTRIDGE    (1u << 4)

void PM_Init(void);
u32 PM_GetBackLight(PMBackLightSwitch *top, PMBackLightSwitch *bottom);
u32 PM_SetBackLight(PMLCDTarget target, PMBackLightSwitch state);
void PM_GoSleepMode(PMWakeUpTrigger trigger, PMLogic logic, u16 key_pattern);
u32 PM_ForceToPowerOff(void);

#endif
