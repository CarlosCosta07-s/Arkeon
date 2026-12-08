#include "arkeon_v_alarm_abi_probe.h"

int32_t arkeon_v_alarm_abi_probe(void)
{
    const uint32_t previous_mask = OS_GetIrqMask();

    (void)OS_EnableIrqMask(ARKEON_OS_IE_V_COUNT);
    OS_InitVAlarm();
    if (OS_IsVAlarmAvailable() != 1) {
        (void)OS_SetIrqMask(previous_mask);
        return -1;
    }
    if ((OS_GetIrqMask() & ARKEON_OS_IE_V_COUNT) != 0) {
        (void)OS_SetIrqMask(previous_mask);
        return -2;
    }

    /* OS_InitVAlarm is one-shot: a second call must not alter IE again. */
    (void)OS_EnableIrqMask(ARKEON_OS_IE_V_COUNT);
    OS_InitVAlarm();
    if ((OS_GetIrqMask() & ARKEON_OS_IE_V_COUNT) == 0) {
        (void)OS_SetIrqMask(previous_mask);
        return -3;
    }

    (void)OS_SetIrqMask(previous_mask);
    return 0;
}
