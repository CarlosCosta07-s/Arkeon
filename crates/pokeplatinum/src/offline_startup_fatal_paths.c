/*
 * Host-side fail-closed handlers for NitroMain error paths that are not
 * reachable in a supported PC session:
 *
 * - NetworkError_DisplayNetworkError and sub_02039A64 display DS-specific
 *   network/recovery UI. The PC offline backend does not have these overlays;
 *   the DWC adapter returns NOERROR and does not create a DWC session.
 * - sub_0209A74C is the DS no-backup-chip screen/power-off path. Arkeon
 *   attaches a virtual backup flash device before SaveData initialization.
 *
 * If one of these host invariants is violated, terminate the process instead
 * of silently pretending that unsupported hardware-specific recovery worked.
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
