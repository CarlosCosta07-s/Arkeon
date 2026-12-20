/*
 * Native host wrapper around pret/pokeplatinum/src/overlay_manager.c.
 *
 * The ApplicationManager state machine and allocation calls remain the
 * original Platinum C implementation. Overlay loading is still a separate,
 * not-yet-complete native service; this file does not fake its implementation.
 */
#include <nitro.h>
#include <nitro/fs.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#include "constants/heap.h"

/*
 * Host ABI form of the pinned overlay_manager.h. The upstream header makes
 * overlayID a const struct member, although ApplicationManager_New assigns
 * the whole template struct. Removing only that member qualifier preserves
 * every field offset/size while allowing conforming host C compilers to build
 * the original function body. FS_OVERLAY_ID_NONE is typed to the unsigned
 * FSOverlayID alias used by the NitroFS shim.
 */
#ifndef POKEPLATINUM_OVERLAY_MANAGER_H
#define POKEPLATINUM_OVERLAY_MANAGER_H
#define FS_OVERLAY_ID_NONE ((FSOverlayID)UINT32_MAX)

typedef struct ApplicationManager ApplicationManager;
typedef BOOL (*OverlayFunc)(ApplicationManager *appMan, int *state);

typedef struct ApplicationManagerTemplate {
    OverlayFunc init;
    OverlayFunc main;
    OverlayFunc exit;
    FSOverlayID overlayID;
} ApplicationManagerTemplate;

struct ApplicationManager {
    ApplicationManagerTemplate template;
    int execState;
    int procState;
    void *args;
    void *data;
    ApplicationManager *parent;
    ApplicationManager *child;
};

ApplicationManager *ApplicationManager_New(
    const ApplicationManagerTemplate *template, void *args, const enum HeapID heapID
);
void ApplicationManager_Free(ApplicationManager *appMan);
void *ApplicationManager_NewData(ApplicationManager *appMan, u32 size, enum HeapID heapID);
void *ApplicationManager_Data(ApplicationManager *appMan);
void ApplicationManager_FreeData(ApplicationManager *appMan);
void *ApplicationManager_Args(ApplicationManager *appMan);
BOOL ApplicationManager_Exec(ApplicationManager *appMan);
#endif

#if defined(__clang__)
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wimplicit-fallthrough"
#elif defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wimplicit-fallthrough"
#endif

#include "overlay_manager.c"

#if defined(__clang__)
#pragma clang diagnostic pop
#elif defined(__GNUC__)
#pragma GCC diagnostic pop
#endif

/*
 * Test-only callbacks use the application argument as their counter block.
 * No mutable process-global state is added to the Platinum translation unit.
 */
static BOOL Arkeon_AppManagerProbeInit(ApplicationManager *appMan, int *state)
{
    u32 *calls = (u32 *)ApplicationManager_Args(appMan);
    if (calls != NULL) {
        calls[0]++;
    }
    if (*state == 0) {
        *state = 1;
        return FALSE;
    }
    return TRUE;
}

static BOOL Arkeon_AppManagerProbeMain(ApplicationManager *appMan, int *state)
{
    u32 *calls = (u32 *)ApplicationManager_Args(appMan);
    if (calls != NULL) {
        calls[1]++;
    }
    if (*state == 0) {
        *state = 1;
        return FALSE;
    }
    return TRUE;
}

static BOOL Arkeon_AppManagerProbeExit(ApplicationManager *appMan, int *state)
{
    u32 *calls = (u32 *)ApplicationManager_Args(appMan);
    (void)state;
    if (calls != NULL) {
        calls[2]++;
    }
    return TRUE;
}

/*
 * Results:
 *   [0..4] return values from five ApplicationManager_Exec calls;
 *   [5..7] callback counts for init/main/exit;
 *   [8]    argument identity check;
 *   [9]    NewData/Data/FreeData ownership check.
 */
int Arkeon_ApplicationManager_RunLifecycleProbe(void *expectedArgs, u32 *results)
{
    ApplicationManager *appMan;
    ApplicationManagerTemplate probeTemplate;
    u32 *callbackCalls = (u32 *)expectedArgs;
    void *data;
    int index;

    if (results == NULL) {
        return -1;
    }

    memset(results, 0, sizeof(u32) * 10);
    if (callbackCalls == NULL) {
        return -2;
    }
    callbackCalls[0] = 0;
    callbackCalls[1] = 0;
    callbackCalls[2] = 0;

    probeTemplate.init = Arkeon_AppManagerProbeInit;
    probeTemplate.main = Arkeon_AppManagerProbeMain;
    probeTemplate.exit = Arkeon_AppManagerProbeExit;
    probeTemplate.overlayID = FS_OVERLAY_ID_NONE;

    appMan = ApplicationManager_New(&probeTemplate, expectedArgs, HEAP_ID_SYSTEM);
    if (appMan == NULL) {
        return -3;
    }

    results[8] = ApplicationManager_Args(appMan) == expectedArgs;
    if (results[8] == 0) {
        ApplicationManager_Free(appMan);
        return -4;
    }

    data = ApplicationManager_NewData(appMan, 64, HEAP_ID_SYSTEM);
    if (data == NULL) {
        ApplicationManager_Free(appMan);
        return -5;
    }
    memset(data, 0x5A, 64);
    if (ApplicationManager_Data(appMan) != data
        || ((const u8 *)data)[0] != 0x5A
        || ((const u8 *)data)[63] != 0x5A) {
        ApplicationManager_FreeData(appMan);
        ApplicationManager_Free(appMan);
        return -6;
    }
    ApplicationManager_FreeData(appMan);
    results[9] = ApplicationManager_Data(appMan) == NULL;
    if (results[9] == 0) {
        ApplicationManager_Free(appMan);
        return -7;
    }

    for (index = 0; index < 5; index++) {
        results[index] = ApplicationManager_Exec(appMan) ? 1u : 0u;
    }

    results[5] = callbackCalls[0];
    results[6] = callbackCalls[1];
    results[7] = callbackCalls[2];

    ApplicationManager_Free(appMan);
    return 0;
}

/*
 * Overlay-backed lifecycle probe. The template names a real FSOverlayID, so
 * the original ApplicationManager_Exec takes its LOAD branch
 * (Overlay_LoadByID with OVERLAY_LOAD_ASYNC) and its EXIT branch
 * (Overlay_UnloadByID), both served by the original game_overlay.c over the
 * Arkeon NitroSDK overlay layer. The callbacks observe residency through the
 * argument block:
 *   observed[0] init calls, observed[1] main calls, observed[2] exit calls,
 *   observed[3] overlay resident in every init/main/exit call (1/0),
 *   observed[4] overlay ID passed by the probe.
 */
static void Arkeon_AppManagerOverlayProbeObserve(ApplicationManager *appMan, int slot)
{
    u32 *observed = (u32 *)ApplicationManager_Args(appMan);

    observed[slot]++;
    if (!Arkeon_NitroOverlay_IsResident(observed[4])) {
        observed[3] = 0;
    }
}

static BOOL Arkeon_AppManagerOverlayProbeInit(ApplicationManager *appMan, int *state)
{
    (void)state;
    Arkeon_AppManagerOverlayProbeObserve(appMan, 0);
    return TRUE;
}

static BOOL Arkeon_AppManagerOverlayProbeMain(ApplicationManager *appMan, int *state)
{
    (void)state;
    Arkeon_AppManagerOverlayProbeObserve(appMan, 1);
    return TRUE;
}

static BOOL Arkeon_AppManagerOverlayProbeExit(ApplicationManager *appMan, int *state)
{
    (void)state;
    Arkeon_AppManagerOverlayProbeObserve(appMan, 2);
    return TRUE;
}

/*
 * Runs ApplicationManager_Exec until it reports completion (at most 16
 * steps). Returns the step count that returned TRUE (1-based), or a negative
 * value on setup failure / no completion. resident_after receives the
 * overlay residency after ApplicationManager_Free.
 */
int Arkeon_ApplicationManager_RunOverlayProbe(u32 overlayID, u32 *observed, u32 *resident_after)
{
    ApplicationManagerTemplate probeTemplate;
    ApplicationManager *appMan;
    int step;
    int finishedAt = -2;

    if (observed == NULL || resident_after == NULL) {
        return -1;
    }
    memset(observed, 0, sizeof(u32) * 5);
    observed[3] = 1;
    observed[4] = overlayID;

    probeTemplate.init = Arkeon_AppManagerOverlayProbeInit;
    probeTemplate.main = Arkeon_AppManagerOverlayProbeMain;
    probeTemplate.exit = Arkeon_AppManagerOverlayProbeExit;
    probeTemplate.overlayID = overlayID;

    appMan = ApplicationManager_New(&probeTemplate, observed, HEAP_ID_SYSTEM);
    if (appMan == NULL) {
        return -3;
    }
    for (step = 1; step <= 16; step++) {
        if (ApplicationManager_Exec(appMan)) {
            finishedAt = step;
            break;
        }
    }
    ApplicationManager_Free(appMan);
    *resident_after = Arkeon_NitroOverlay_IsResident(overlayID) ? 1u : 0u;
    return finishedAt;
}
