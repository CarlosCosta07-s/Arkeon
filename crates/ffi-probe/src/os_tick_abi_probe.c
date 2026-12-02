#include "arkeon_os_tick_abi_probe.h"

#include <stddef.h>

_Static_assert(sizeof(int32_t) == 4,
               "OS_IsTickAvailable BOOL bridge must be 32 bits");
_Static_assert(sizeof(uint64_t) == 8,
               "OSTick bridge must be 64 bits");
_Static_assert(offsetof(ArkeonOsTickProbeResult, first_tick) == 8,
               "tick result offset changed");
_Static_assert(offsetof(ArkeonOsTickProbeResult, low_tick) == 24,
               "low tick result offset changed");

int32_t arkeon_os_tick_probe_read(ArkeonOsTickProbeResult *result)
{
    if (result == NULL) {
        return -1;
    }

    result->available_before = OS_IsTickAvailable();
    OS_InitTick();
    result->available_after = OS_IsTickAvailable();
    if (result->available_after == 0) {
        return -2;
    }

    result->first_tick = OS_GetTick();
    result->second_tick = OS_GetTick();
    result->low_tick = OS_GetTickLo();
    if (result->second_tick < result->first_tick) {
        return -3;
    }

    return 0;
}
