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
