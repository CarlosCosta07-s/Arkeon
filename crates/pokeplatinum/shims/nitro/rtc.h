#ifndef ARKEON_NITRO_RTC_TYPES_H
#define ARKEON_NITRO_RTC_TYPES_H

/*
 * Compatibility declarations for the public NitroSDK RTC ABI.
 * RTC_Init, RTC_GetDateTimeAsync and RTC_ConvertDateTimeToSecond are
 * implemented by the Arkeon session bridge; the RTC device itself is served
 * through the per-session ARM7 PXI responder.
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

typedef enum RTCResult {
    RTC_RESULT_SUCCESS = 0,
    RTC_RESULT_BUSY,
    RTC_RESULT_ILLEGAL_PARAMETER,
    RTC_RESULT_SEND_ERROR,
    RTC_RESULT_INVALID_COMMAND,
    RTC_RESULT_ILLEGAL_STATUS,
    RTC_RESULT_FATAL_ERROR,
    RTC_RESULT_MAX
} RTCResult;

typedef void (*RTCCallback)(RTCResult result, void *argument);

void RTC_Init(void);
RTCResult RTC_GetDateTimeAsync(
    RTCDate *date,
    RTCTime *time,
    RTCCallback callback,
    void *argument
);
s32 RTC_ConvertDateToDay(const RTCDate *date);
s64 RTC_ConvertDateTimeToSecond(const RTCDate *date, const RTCTime *time);

_Static_assert(sizeof(RTCWeek) == 4, "Nitro RTCWeek must match enum ABI");
_Static_assert(sizeof(RTCDate) == 16, "Nitro RTCDate must be 16 bytes");
_Static_assert(sizeof(RTCTime) == 12, "Nitro RTCTime must be 12 bytes");

#endif
