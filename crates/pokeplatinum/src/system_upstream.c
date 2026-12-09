/*
 * Host compilation wrapper for the original Platinum system.c.
 *
 * The implementation remains in the pinned, ignored external/pokeplatinum
 * checkout. This wrapper supplies only the audited SDK declaration surface.
 */
#include <nitro.h>

#if defined(__clang__)
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunused-variable"
#pragma clang diagnostic ignored "-Wsign-compare"
#elif defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wunused-variable"
#pragma GCC diagnostic ignored "-Wsign-compare"
#endif

#include "system.c"

#if defined(__clang__)
#pragma clang diagnostic pop
#elif defined(__GNUC__)
#pragma GCC diagnostic pop
#endif

/*
 * Link-time and ABI probes for the actual Platinum System global.
 *
 * These functions expose addresses/layout only; they never execute InitSystem.
 */
#include <stddef.h>
#include <stdint.h>

uintptr_t Arkeon_Pokeplatinum_InitSystemEntryAddress(void)
{
    return (uintptr_t)&InitSystem;
}

uintptr_t Arkeon_Pokeplatinum_SystemAddress(void)
{
    return (uintptr_t)&gSystem;
}

void Arkeon_Pokeplatinum_SystemPrefixLayout(size_t *values)
{
    values[0] = sizeof(System);
    values[1] = _Alignof(System);
    values[2] = offsetof(System, vblankCallback);
    values[3] = offsetof(System, vblankCallbackData);
    values[4] = offsetof(System, hblankCallback);
    values[5] = offsetof(System, hblankCallbackData);
    values[6] = offsetof(System, dummyCallback_10);
    values[7] = offsetof(System, dummyCallback_14);
    values[8] = offsetof(System, mainTaskMgr);
    values[9] = offsetof(System, vBlankTaskMgr);
    values[10] = offsetof(System, postVBlankTaskMgr);
    values[11] = offsetof(System, printTaskMgr);
}

void Arkeon_Pokeplatinum_SystemTaskManagerAddresses(uintptr_t *values)
{
    values[0] = (uintptr_t)gSystem.mainTaskMgr;
    values[1] = (uintptr_t)gSystem.vBlankTaskMgr;
    values[2] = (uintptr_t)gSystem.postVBlankTaskMgr;
    values[3] = (uintptr_t)gSystem.printTaskMgr;
}
