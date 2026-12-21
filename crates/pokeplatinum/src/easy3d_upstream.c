/*
 * Host wrapper for the original Easy3D helper translation unit.
 *
 * The original helper body is included from the pinned pret/pokeplatinum
 * checkout. The wrappers below preserve its behavior while making init and
 * shutdown idempotent: the upstream shutdown frees the pipeline allocation
 * but leaves its static pointer dangling.
 */
#include <nitro.h>
#include <nnsys.h>
#include "easy3d.h"

#define Easy3D_Init Arkeon_Easy3D_InitUpstream
#define Easy3D_Shutdown Arkeon_Easy3D_ShutdownUpstream
#include "easy3d_host.c"
#undef Easy3D_Init
#undef Easy3D_Shutdown

void Easy3D_Init(const u8 heapID)
{
    if (sPipelineBuffers == NULL) {
        Arkeon_Easy3D_InitUpstream(heapID);
    }
}

void Easy3D_Shutdown(void)
{
    if (sPipelineBuffers != NULL) {
        Arkeon_Easy3D_ShutdownUpstream();
        sPipelineBuffers = NULL;
    }
}

/* Exercises the real setup callback and verifies repeated lifecycle calls. */
int Arkeon_Easy3D_PipelineLifecycleProbe(void)
{
    Easy3D_Init(HEAP_ID_SYSTEM);
    if (sPipelineBuffers == NULL) {
        return 1;
    }

    Easy3D_Init(HEAP_ID_SYSTEM);
    if (sPipelineBuffers == NULL) {
        return 2;
    }

    Easy3D_Shutdown();
    if (sPipelineBuffers != NULL) {
        return 3;
    }

    Easy3D_Shutdown();
    return 0;
}
