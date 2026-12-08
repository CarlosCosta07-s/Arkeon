#include "arkeon_vram_exclusive_abi_probe.h"

int32_t arkeon_vram_exclusive_probe(void)
{
    OSi_InitVramExclusive();

    if (OSi_TryLockVram(0x0003, 7) == 0) return -1;
    if (OSi_TryLockVram(0x0002, 8) != 0) return -2;
    if (OSi_TryLockVram(0x0002, 7) == 0) return -3;

    OSi_UnlockVram(0x0001, 8);
    if (OSi_TryLockVram(0x0001, 8) != 0) return -4;

    OSi_UnlockVram(0x0001, 7);
    if (OSi_TryLockVram(0x0001, 8) == 0) return -5;

    OSi_UnlockVram(0x0003, 7);
    return 0;
}
