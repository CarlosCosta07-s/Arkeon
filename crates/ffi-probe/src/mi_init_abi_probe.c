#include "arkeon_mi_init_abi_probe.h"

/* Exercise the public WRAM API, then call the exact NitroSDK MI_Init symbol. */
int32_t arkeon_mi_init_abi_probe_run(void)
{
    int32_t mode;

    for (mode = 0; mode <= 3; ++mode)
    {
        MI_SetWramBank(mode);
        if (MI_GetWramBank() != mode) {
            return -1;
        }
    }

    MI_SetWramBank(1);
    MI_Init();
    if (MI_GetWramBank() != 3) {
        return -2;
    }

    return 0;
}
