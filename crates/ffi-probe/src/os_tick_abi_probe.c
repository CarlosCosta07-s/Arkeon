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


uint32_t arkeon_os_irq_probe_get_mask(void)
{
    return OS_GetIrqMask();
}

uint32_t arkeon_os_irq_probe_set_mask(uint32_t mask)
{
    return OS_SetIrqMask(mask);
}

uint32_t arkeon_os_irq_probe_enable_mask(uint32_t mask)
{
    return OS_EnableIrqMask(mask);
}

uint32_t arkeon_os_irq_probe_disable_mask(uint32_t mask)
{
    return OS_DisableIrqMask(mask);
}

int32_t arkeon_os_irq_probe_enable_master(void)
{
    return OS_EnableIrq();
}

int32_t arkeon_os_irq_probe_disable_master(void)
{
    return OS_DisableIrq();
}

int32_t arkeon_os_irq_probe_restore_master(int32_t enable)
{
    return OS_RestoreIrq(enable);
}

uint32_t arkeon_os_irq_probe_restore_interrupts(uint32_t state)
{
    return OS_RestoreInterrupts(state);
}


static void arkeon_os_irq_probe_user_handler(void)
{
}

static void arkeon_os_irq_probe_vblank_handler(void)
{
    OS_SetIrqCheckFlag(1u);
}

int32_t arkeon_os_irq_probe_handler_roundtrip(uint32_t mask)
{
    OS_SetIrqFunction(mask, arkeon_os_irq_probe_user_handler);
    return OS_GetIrqFunction(mask) == arkeon_os_irq_probe_user_handler;
}

int32_t arkeon_os_irq_probe_init_table(uint32_t mask)
{
    uint32_t vblank_before = OS_GetVBlankCount();

    OS_InitIrqTable();
    if (OS_GetIrqFunction(mask) == NULL || OS_GetVBlankCount() != vblank_before) {
        return 0;
    }

    OS_SetIrqFunction(1u, arkeon_os_irq_probe_vblank_handler);
    return OS_GetIrqFunction(1u) == arkeon_os_irq_probe_vblank_handler;
}
