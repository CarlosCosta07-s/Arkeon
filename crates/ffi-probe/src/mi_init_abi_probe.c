#include "arkeon_mi_init_abi_probe.h"

/* Calls the exact zero-argument MI_Init C symbol expected by NitroSDK. */
void arkeon_mi_init_abi_probe_run(void)
{
    MI_Init();
}
