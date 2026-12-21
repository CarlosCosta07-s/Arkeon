/*
 * Host adaptation of Platinum's G3D pipeline lifecycle.
 *
 * GFD texture/palette allocations are not backed by NitroSystem's process-global
 * linked-list manager here. They are routed through the active GuestMemorySession
 * and its physical VRAM allocator, which keeps multiple Arkeon instances isolated.
 */
#include <nitro.h>
#include <nnsys.h>

#include "g3d_pipeline.h"
#include "gx_layers.h"
#include "heap.h"

#define ARKEON_TEXTURE_VRAM_BLOCK_SIZE 0x20000u
#define ARKEON_PALETTE_VRAM_BLOCK_SIZE 0x2000u

static BOOL IsSupportedPipelineConfiguration(
    enum VramManagerType tex_manager,
    enum TextureVramSize tex_size,
    enum VramManagerType pltt_manager,
    enum PaletteVramSize pltt_size)
{
    if (tex_manager != VRAM_MANAGER_TYPE_LINKED_LIST
        || pltt_manager != VRAM_MANAGER_TYPE_LINKED_LIST) {
        return FALSE;
    }

    if (tex_size < TEXTURE_VRAM_SIZE_128K
        || tex_size > TEXTURE_VRAM_SIZE_512K) {
        return FALSE;
    }

    if (pltt_size < PALETTE_VRAM_SIZE_16K
        || pltt_size > PALETTE_VRAM_SIZE_96K) {
        return FALSE;
    }

    return TRUE;
}

static void SetupDefaultPipelineState(void)
{
    GXLayers_EngineASetLayers(GX_PLANEMASK_BG0);
    G2_SetBG0Priority(0);
    G3X_SetShading(1);
    G3X_AntiAlias(FALSE);
    G3X_AlphaTest(FALSE, 0);
    G3X_AlphaBlend(FALSE);
    G3X_EdgeMarking(FALSE);
    G3X_SetFog(FALSE, 0, 0, 0);
    G3X_SetClearColor(0, 0, 0x7FFF, 63, FALSE);
    G3_ViewPort(0, 0, 255, 191);
}

G3DPipelineBuffers *G3DPipeline_InitEx(
    enum HeapID heapID,
    enum VramManagerType texVramManagerType,
    enum TextureVramSize texVramSize,
    enum VramManagerType plttVramManagerType,
    enum PaletteVramSize plttVramSize,
    G3DPipelineSetupCallback cb)
{
    G3DPipelineBuffers *buffers;
    u32 textureBytes;
    u32 paletteBytes;

    if (!IsSupportedPipelineConfiguration(
            texVramManagerType,
            texVramSize,
            plttVramManagerType,
            plttVramSize)) {
        return NULL;
    }

    textureBytes = (u32)texVramSize * ARKEON_TEXTURE_VRAM_BLOCK_SIZE;
    /* Keep the pinned Platinum block-size calculation for palette VRAM. */
    paletteBytes = (u32)plttVramSize * ARKEON_PALETTE_VRAM_BLOCK_SIZE;

    buffers = Heap_Alloc(heapID, sizeof(*buffers));
    if (buffers == NULL) {
        return NULL;
    }

    if (!Arkeon_NNS_GfdConfigureVramLimits(textureBytes, paletteBytes)) {
        Heap_Free(buffers);
        return NULL;
    }

    buffers->heapID = heapID;
    buffers->paletteBuffer = NULL;
    buffers->textureBuffer = NULL;

    NNS_G3dInit();
    G3X_InitMtxStack();
    G3_SwapBuffers(GX_SORTMODE_AUTO, GX_BUFFERMODE_W);

    if (cb != NULL) {
        cb();
    } else {
        SetupDefaultPipelineState();
    }

    return buffers;
}

void G3DPipelineBuffers_Free(G3DPipelineBuffers *state)
{
    if (state == NULL) {
        return;
    }

    if (state->paletteBuffer != NULL) {
        Heap_Free(state->paletteBuffer);
    }
    if (state->textureBuffer != NULL) {
        Heap_Free(state->textureBuffer);
    }
    Heap_Free(state);
}
