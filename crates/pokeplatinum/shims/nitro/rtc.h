#ifndef ARKEON_NITRO_RTC_TYPES_H
#define ARKEON_NITRO_RTC_TYPES_H

/*
 * Type-only compatibility declarations copied from the public NitroSDK
 * RTC ABI shape. No RTC device functions or clock behavior are implemented.
 *
 * NitroSDK source reference:
 * ntrtwl/NitroSDK include/nitro/rtc/ARM9/api.h
 */
#include <nitro.h>

typedef enum RTCWeek {
    RTC_WEEK_SUNDAY = 0,
    RTC_WEEK_MONDAY,
    RTC_WEEK_TUESDAY,
    RTC_WEEK_WEDNESDAY,
    RTC_WEEK_THURSDAY,
    RTC_WEEK_FRIDAY,
    RTC_WEEK_SATURDAY,
    RTC_WEEK_MAX
} RTCWeek;

typedef struct RTCDate {
    u32 year;
    u32 month;
    u32 day;
    RTCWeek week;
} RTCDate;

typedef struct RTCTime {
    u32 hour;
    u32 minute;
    u32 second;
} RTCTime;

_Static_assert(sizeof(RTCWeek) == 4, "Nitro RTCWeek must match enum ABI");
_Static_assert(sizeof(RTCDate) == 16, "Nitro RTCDate must be 16 bytes");
_Static_assert(sizeof(RTCTime) == 12, "Nitro RTCTime must be 12 bytes");

#endif
