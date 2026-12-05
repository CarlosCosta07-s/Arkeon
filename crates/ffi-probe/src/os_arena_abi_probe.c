#include "arkeon_os_arena_abi_probe.h"

#include <stddef.h>
#include <stdint.h>

int32_t arkeon_os_arena_abi_probe(void)
{
    uint8_t *main_lo;
    uint8_t *main_hi;
    uint8_t *main_ex_hi;
    uint8_t *first;
    uint8_t *second;
    uint8_t *reused;
    uint8_t *high;

    Arkeon_ResetHostArenas();

    /* C calls the Platinum-specific Rust validator before the SDK arena init. */
    if (!Arkeon_ConfigurePlatinumMainArena(0x02100000u, 0x023E0000u, 32u)) return -34;
    if (Arkeon_HostArenaCapacity(OS_ARENA_MAIN) != 0x002E0000u) return -35;
    OS_InitArena();
    if (Arkeon_HostArenaIsInitialized() != 1) return -36;
    if (OS_AllocFromMainArenaLo(32u, 4u) == NULL) return -37;
    Arkeon_ResetHostArenas();

    if (Arkeon_HostArenaIsInitialized() != 0) return -19;
    if (Arkeon_HostArenaIsConfigured(OS_ARENA_MAIN) != 0) return -20;

    /* OS_InitArena must expose a missing Main backing through diagnostics. */
    OS_InitArena();
    if (Arkeon_HostArenaIsInitialized() != 0) return -21;
    if (Arkeon_HostArenaInvalidCallCount() != 1u) return -22;

    if (!Arkeon_ConfigureHostArena(OS_ARENA_MAIN, 1024, 64)) return -1;
    if (!Arkeon_ConfigureHostArena(OS_ARENA_MAINEX, 512, 64)) return -2;

    if (Arkeon_HostArenaIsConfigured(OS_ARENA_MAIN) != 1) return -23;
    if (Arkeon_HostArenaIsConfigured(OS_ARENA_MAINEX) != 1) return -24;
    if (Arkeon_HostArenaCapacity(OS_ARENA_MAIN) != 1024u) return -25;
    if (Arkeon_HostArenaCapacity(OS_ARENA_MAINEX) != 512u) return -26;
    if (Arkeon_HostArenaCapacity(1u) != 0u) return -27;

    OS_InitArena();
    if (Arkeon_HostArenaIsInitialized() != 1) return -28;
    OS_InitArena(); /* Initialization is idempotent. */
    main_lo = (uint8_t *)OS_GetArenaLo(OS_ARENA_MAIN);
    main_hi = (uint8_t *)OS_GetArenaHi(OS_ARENA_MAIN);
    main_ex_hi = (uint8_t *)OS_GetArenaHi(OS_ARENA_MAINEX);

    if (main_lo == NULL || main_hi == NULL || main_ex_hi == NULL) return -3;
    if ((size_t)(main_hi - main_lo) != 1024u) return -4;
    if (Arkeon_ConfigureHostArena(OS_ARENA_MAIN, 2048, 64) != 0) return -5;
    if (OS_GetArenaLo(1u) != NULL) return -6;
    if (Arkeon_HostArenaInvalidCallCount() != 1u) return -29;

    first = (uint8_t *)OS_AllocFromArenaLo(OS_ARENA_MAIN, 33, 32);
    if (first != main_lo || ((uintptr_t)first & 31u) != 0) return -7;
    if (OS_GetArenaLo(OS_ARENA_MAIN) != first + 64) return -8;

    second = (uint8_t *)OS_AllocFromMainArenaLo(17, 16);
    if (second != first + 64 || ((uintptr_t)second & 15u) != 0) return -9;
    if (OS_GetArenaLo(OS_ARENA_MAIN) != second + 32) return -10;

    OS_SetArenaLo(OS_ARENA_MAIN, second);
    if (OS_GetArenaLo(OS_ARENA_MAIN) != second) return -11;
    reused = (uint8_t *)OS_AllocFromArenaLo(OS_ARENA_MAIN, 16, 16);
    if (reused != second) return -12;

    high = (uint8_t *)OS_AllocFromMainExArenaHi(33, 32);
    if (high != main_ex_hi - 64 || ((uintptr_t)high & 31u) != 0) return -13;
    if (OS_GetArenaHi(OS_ARENA_MAINEX) != high) return -14;
    OS_SetArenaHi(OS_ARENA_MAINEX, main_ex_hi);
    if (OS_GetArenaHi(OS_ARENA_MAINEX) != main_ex_hi) return -15;

    if (OS_AllocFromArenaLo(OS_ARENA_MAIN, 2048, 4) != NULL) return -16;
    if (OS_GetArenaLo(OS_ARENA_MAIN) != reused + 16) return -17;
    if (Arkeon_HostArenaInvalidCallCount() != 2u) return -30;

    Arkeon_ResetHostArenas();
    if (OS_GetArenaLo(OS_ARENA_MAIN) != NULL) return -18;
    if (Arkeon_HostArenaIsInitialized() != 0) return -31;
    if (Arkeon_HostArenaIsConfigured(OS_ARENA_MAIN) != 0) return -32;
    if (Arkeon_HostArenaInvalidCallCount() != 0u) return -33;
    return 0;
}
