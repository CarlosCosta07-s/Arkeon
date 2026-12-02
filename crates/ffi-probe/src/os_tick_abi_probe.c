#include "arkeon_os_tick_abi_probe.h"

#include <stddef.h>

_Static_assert(sizeof(int32_t) == 4,
               "BOOL bridge must be 32 bits");
_Static_assert(sizeof(uint32_t) == 4,
               "OSIrqMask bridge must be 32 bits");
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


/*
 * These wrappers deliberately call the exported symbols from C. The mask is
 * an opaque test value; it does not assign a NitroSDK OS_IE_* numeric value.
 */
void arkeon_os_irq_probe_signal(uint32_t mask)
{
    OS_SetIrqCheckFlag(mask);
}

void arkeon_os_irq_probe_wait(int32_t clear, uint32_t mask)
{
    OS_WaitIrq(clear, mask);
}


uint32_t arkeon_os_irq_probe_get(void)
{
    return OS_GetIrqCheckFlag();
}

void arkeon_os_irq_probe_clear(uint32_t mask)
{
    OS_ClearIrqCheckFlag(mask);
}


void arkeon_os_irq_probe_wait_vblank(void)
{
    OS_WaitVBlankIntr();
}


uint32_t arkeon_os_irq_probe_get_vblank_count(void)
{
    return OS_GetVBlankCount();
}
