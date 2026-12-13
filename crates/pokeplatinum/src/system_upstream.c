/*
 * Host compilation wrapper for the original Platinum system.c.
 *
 * The implementation remains in the pinned, ignored external/pokeplatinum
 * checkout. This wrapper supplies only the audited SDK declaration surface.
 */
#include <nitro.h>
#include <stdlib.h>
#include <string.h>

/* Engine-owned callback dispatcher; no dependency on runtime service crates. */
extern int Arkeon_Pokeplatinum_InvokeSystemTaskManagerBinding(void *system);
void Arkeon_Pokeplatinum_RequireSysTaskManagerBinding(void);

#if defined(__clang__)
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunused-variable"
#pragma clang diagnostic ignored "-Wsign-compare"
#elif defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wunused-variable"
#pragma GCC diagnostic ignored "-Wsign-compare"
#endif

#include "system_without_global.c"

/*
 * InitSystem calls this immediately after creating all four managers and
 * before it enables the VBlank interrupt. A failed host ABI binding must stop
 * boot: continuing would let task APIs dereference unbound global pointers.
 */
void Arkeon_Pokeplatinum_RequireSysTaskManagerBinding(void)
{
    if (Arkeon_Pokeplatinum_InvokeSystemTaskManagerBinding(&gSystem) != 1) {
        abort();
    }
}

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

/* Keep the host C shims byte-compatible with the NitroSDK touch structures
 * called by the original Platinum system.c. */
_Static_assert(sizeof(TPData) == 12, "Nitro TPData must remain six u16 fields");
_Static_assert(_Alignof(TPData) == 2, "Nitro TPData alignment must be 2");
_Static_assert(offsetof(TPData, x) == 0, "Nitro TPData.x offset");
_Static_assert(offsetof(TPData, y) == 2, "Nitro TPData.y offset");
_Static_assert(offsetof(TPData, z1) == 4, "Nitro TPData.z1 offset");
_Static_assert(offsetof(TPData, z2) == 6, "Nitro TPData.z2 offset");
_Static_assert(offsetof(TPData, touch) == 8, "Nitro TPData.touch offset");
_Static_assert(offsetof(TPData, validity) == 10, "Nitro TPData.validity offset");

_Static_assert(sizeof(TPCalibrateParam) == 8, "Nitro TPCalibrateParam must remain four u16 fields");
_Static_assert(_Alignof(TPCalibrateParam) == 2, "Nitro TPCalibrateParam alignment must be 2");
_Static_assert(offsetof(TPCalibrateParam, x0) == 0, "Nitro TPCalibrateParam.x0 offset");
_Static_assert(offsetof(TPCalibrateParam, y0) == 2, "Nitro TPCalibrateParam.y0 offset");
_Static_assert(offsetof(TPCalibrateParam, xDotSize) == 4, "Nitro TPCalibrateParam.xDotSize offset");
_Static_assert(offsetof(TPCalibrateParam, yDotSize) == 6, "Nitro TPCalibrateParam.yDotSize offset");

uintptr_t Arkeon_Pokeplatinum_InitSystemEntryAddress(void)
{
    return (uintptr_t)&InitSystem;
}

uintptr_t Arkeon_Pokeplatinum_InitVramEntryAddress(void)
{
    return (uintptr_t)&InitVRAM;
}

uintptr_t Arkeon_Pokeplatinum_InitKeypadAndTouchpadEntryAddress(void)
{
    return (uintptr_t)&InitKeypadAndTouchpad;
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

/*
 * Power-on state for the writable globals defined by the original system.c.
 *
 * On the DS, a reset reloads main RAM and the crt0 clears BSS before
 * NitroMain. Here these objects live in host memory, so a machine reset must
 * clear them explicitly. Called only by the engine after every game thread,
 * callback and worker has stopped (GameRuntime in Stopped).
 */
void Arkeon_Pokeplatinum_ResetSystemUnitGlobals(void)
{
    memset(&gSystem, 0, sizeof(gSystem));
    memset(sCache, 0, sizeof(sCache));
}
