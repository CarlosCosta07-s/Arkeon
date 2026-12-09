#ifndef ARKEON_POKEPLATINUM_NITRO_PAD_COMMON_PAD_H
#define ARKEON_POKEPLATINUM_NITRO_PAD_COMMON_PAD_H

#include <nitro/types.h>

/* Nintendo DS keypad bit assignments used by the original Platinum code. */
#define PAD_BUTTON_A      0x0001u
#define PAD_BUTTON_B      0x0002u
#define PAD_BUTTON_SELECT 0x0004u
#define PAD_BUTTON_START  0x0008u
#define PAD_KEY_RIGHT     0x0010u
#define PAD_KEY_LEFT      0x0020u
#define PAD_KEY_UP        0x0040u
#define PAD_KEY_DOWN      0x0080u
#define PAD_BUTTON_R      0x0100u
#define PAD_BUTTON_L      0x0200u
#define PAD_BUTTON_X      0x0400u
#define PAD_BUTTON_Y      0x0800u
#define PAD_KEY           (PAD_KEY_RIGHT | PAD_KEY_LEFT | PAD_KEY_UP | PAD_KEY_DOWN)

typedef enum TPValidity {
    TP_VALIDITY_VALID = 0,
    TP_VALIDITY_INVALID_X = 1,
    TP_VALIDITY_INVALID_Y = 2,
    TP_VALIDITY_INVALID_XY = 3
} TPValidity;

/*
 * Field-only declarations required to compile the original system.c.
 * Their final NitroSDK ABI must be checked against the pinned SDK before
 * runtime calls are enabled; this header supplies no touch-panel behavior.
 */
typedef struct TPData {
    u16 x;
    u16 y;
    u16 z1;
    u16 z2;
    u16 touch;
    u16 validity;
} TPData;

typedef struct TPCalibrateParam {
    u16 x0;
    u16 y0;
    u16 xDotSize;
    u16 yDotSize;
} TPCalibrateParam;

BOOL PAD_DetectFold(void);
u32 PAD_Read(void);

void TP_Init(void);
BOOL TP_GetUserInfo(TPCalibrateParam *parameter);
void TP_SetCalibrateParam(const TPCalibrateParam *parameter);
BOOL TP_RequestRawSampling(TPData *data);
void TP_GetLatestRawPointInAuto(TPData *data);
void TP_GetCalibratedPoint(TPData *destination, const TPData *source);

#endif
