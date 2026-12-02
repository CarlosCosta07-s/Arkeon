#include "arkeon_timer3_abi_probe.h"
#include "arkeon_os_tick_abi_probe.h"

#include <stddef.h>

#define ARKEON_OS_IE_TIMER3 (UINT32_C(1) << 6)

_Static_assert(sizeof(uint64_t) == 8,
               "Timer 3 ABI probe requires a 64-bit uint64_t");
_Static_assert(sizeof(uint16_t) == 2,
               "Timer 3 ABI probe requires a 16-bit uint16_t");

uint64_t arkeon_timer3_probe_compose_timestamp(
    uint64_t overflow_count,
    uint16_t counter_low
)
{
    const uint64_t high_mask = UINT64_C(0x0000FFFFFFFFFFFF);
    return ((overflow_count & high_mask) << 16) | (uint64_t)counter_low;
}

uint64_t arkeon_timer3_probe_compose_timestamp_with_pending_irq(
    uint64_t overflow_count,
    uint16_t counter_low,
    uint32_t irq_pending
)
{
    const uint64_t high_mask = UINT64_C(0x0000FFFFFFFFFFFF);
    uint64_t high = overflow_count & high_mask;

    if (irq_pending != 0U && (counter_low & UINT16_C(0x8000)) == 0U) {
        high = (high + UINT64_C(1)) & high_mask;
    }

    return (high << 16) | (uint64_t)counter_low;
}

uint64_t arkeon_timer3_probe_overflow_count(uint64_t timestamp)
{
    return timestamp >> 16;
}

uint16_t arkeon_timer3_probe_counter_low(uint64_t timestamp)
{
    return (uint16_t)(timestamp & UINT64_C(0xFFFF));
}


int32_t arkeon_timer3_probe_start_timer(void)
{
    OSIrqFunction previous = OS_GetIrqFunction(ARKEON_OS_IE_TIMER3);
    Timer_Start();
    return OS_GetIrqFunction(ARKEON_OS_IE_TIMER3) != previous;
}

uint64_t arkeon_timer3_probe_get_timestamp(void)
{
    return Timer_GetCurrentTimestamp();
}

uint64_t arkeon_timer3_probe_ticks_to_seconds(uint64_t ticks)
{
    return Timer_TicksToSeconds(ticks);
}

uint64_t arkeon_timer3_probe_ticks_to_milliseconds(uint64_t ticks)
{
    return Timer_TicksToMilliSeconds(ticks);
}

uint32_t arkeon_timer3_probe_get_irq_mask(void)
{
    return OS_GetIrqMask();
}

uint32_t arkeon_timer3_probe_restore_irq_mask(uint32_t mask)
{
    return OS_SetIrqMask(mask);
}


void arkeon_timer3_probe_cleanup_irq_state(void)
{
    OS_ClearIrqCheckFlag(ARKEON_OS_IE_TIMER3);
    OS_InitIrqTable();
}
