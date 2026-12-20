/*
 * RTC state/cache subset from pret/pokeplatinum src/rtc.c.
 *
 * Upstream: https://github.com/pret/pokeplatinum
 * Pinned revision: 79f40c44924565dc1e88a498db9728f633dabe01
 *
 * This host translation unit intentionally includes only the original RTC
 * cache lifecycle used by NitroMain. The complete upstream rtc.c includes
 * inlines.h, which transitively imports field/overlay graphics declarations
 * outside the audited host bootstrap boundary. RTC device access itself is
 * supplied by the Nitro ABI bridge and the session's PXI ARM7 RTC responder.
 */

#include <nitro.h>
#include <nitro/rtc.h>
#include <string.h>

typedef struct {
    BOOL valid;
    BOOL readInProgress;
    int framesSinceRead;
    RTCResult status;
    RTCDate date;
    RTCTime time;
    RTCDate tempDate;
    RTCTime tempTime;
} RTCState;

static void GetTimeCallback(RTCResult result, void *data);
static void StartRTCRead(RTCState *state);

static RTCState sRTCState;

void InitRTC(void)
{
    RTC_Init();
    memset(&sRTCState, 0, sizeof(sRTCState));
    sRTCState.valid = FALSE;
    sRTCState.readInProgress = FALSE;
    sRTCState.framesSinceRead = 0;
    StartRTCRead(&sRTCState);
}

void UpdateRTC(void)
{
    if (sRTCState.readInProgress) {
        return;
    }

    sRTCState.framesSinceRead++;

    if (sRTCState.framesSinceRead > 10) {
        sRTCState.framesSinceRead = 0;
        StartRTCRead(&sRTCState);
    }
}

static void GetTimeCallback(RTCResult result, void *data)
{
    RTCState *state = data;

    state->status = result;
    GF_ASSERT(result == RTC_RESULT_SUCCESS);

    state->valid = TRUE;
    state->date = state->tempDate;
    state->time = state->tempTime;
    state->readInProgress = FALSE;
}

static void StartRTCRead(RTCState *state)
{
    state->readInProgress = TRUE;
    state->status = RTC_GetDateTimeAsync(
        &state->tempDate,
        &state->tempTime,
        GetTimeCallback,
        state
    );
    GF_ASSERT(state->status == RTC_RESULT_SUCCESS);
}

void GetCurrentDateTime(RTCDate *date, RTCTime *time)
{
    GF_ASSERT(sRTCState.valid == TRUE);

    *date = sRTCState.date;
    *time = sRTCState.time;
}

s64 GetTimestamp(void)
{
    return RTC_ConvertDateTimeToSecond(&sRTCState.date, &sRTCState.time);
}

/* Deterministic RTC state for native SaveData initialization fixtures. */
void Arkeon_Pokeplatinum_SeedRtcUnitGlobalsForTest(
    u32 year,
    u32 month,
    u32 day,
    u32 week,
    u32 hour,
    u32 minute,
    u32 second)
{
    memset(&sRTCState, 0, sizeof(sRTCState));
    sRTCState.valid = TRUE;
    sRTCState.date.year = (u8)year;
    sRTCState.date.month = (u8)month;
    sRTCState.date.day = (u8)day;
    sRTCState.date.week = (u8)week;
    sRTCState.time.hour = (u8)hour;
    sRTCState.time.minute = (u8)minute;
    sRTCState.time.second = (u8)second;
}

/* Power-on (BSS) state of this unit; used only by the engine machine reset. */
void Arkeon_Pokeplatinum_ResetRtcUnitGlobals(void)
{
    memset(&sRTCState, 0, sizeof(sRTCState));
}
