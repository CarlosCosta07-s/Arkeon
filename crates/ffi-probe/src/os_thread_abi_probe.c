#include "arkeon_os_thread_abi_probe.h"

int32_t arkeon_os_thread_abi_probe(void)
{
    if (OS_IsThreadAvailable() != 0) {
        return -1;
    }

    OS_InitThread();
    if (OS_IsThreadAvailable() != 1) {
        return -2;
    }

    /* The Nitro initializer is one-shot. */
    OS_InitThread();
    if (OS_IsThreadAvailable() != 1) {
        return -3;
    }

    return 0;
}

int32_t arkeon_os_thread_sleep_abi_probe(uint32_t milliseconds)
{
    if (OS_IsThreadAvailable() != 1) {
        return -1;
    }

    OS_InitTick();
    if (OS_IsTickAvailable() != 1) {
        return -2;
    }

    OS_InitAlarm();
    if (OS_IsAlarmAvailable() != 1) {
        return -3;
    }

    OS_Sleep(milliseconds);
    return 0;
}
