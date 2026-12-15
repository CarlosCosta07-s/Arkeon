/*
 * Host-side fail-closed handlers for NitroMain error paths that are not
 * reachable in a supported PC session:
 *
 * - sub_02039A64 is the DS network-settings recovery screen. The Arkeon
 *   offline DWC adapter returns DWC_INIT_RESULT_NOERROR and creates no DWC
 *   session, so this screen must never be entered.
 * - sub_0209A74C is the DS no-backup-chip screen/power-off path. Arkeon
 *   attaches a virtual backup flash device before SaveData initialization.
 *
 * If either invariant is violated, terminate the process instead of silently
 * pretending that the unsupported hardware-specific recovery succeeded.
 */
#include <stdlib.h>

#include "constants/heap.h"
#include "unk_02039814.h"
#include "unk_02039A64.h"
#include "unk_0209A74C.h"

void NetworkError_DisplayNetworkError(enum HeapID heapID, int networkErrorId, int errorCode)
{
    (void)heapID;
    (void)networkErrorId;
    (void)errorCode;
    abort();
}

void sub_02039A64(enum HeapID heapID, int unused)
{
    (void)heapID;
    (void)unused;
    abort();
}

void sub_0209A74C(enum HeapID heapID)
{
    (void)heapID;
    abort();
}
