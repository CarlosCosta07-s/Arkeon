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
