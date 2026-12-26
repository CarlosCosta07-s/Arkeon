/*
 * Host wrapper for the original Platinum src/render_view.c, included unchanged from the
 * pinned pret checkout. Uses the host NNS g2d renderer core in nns_g2d_host.c.
 */
#include <nitro.h>

#if defined(__clang__)
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wsign-compare"
#pragma clang diagnostic ignored "-Wunused-parameter"
#pragma clang diagnostic ignored "-Wunused-variable"
#pragma clang diagnostic ignored "-Wunused-but-set-variable"
#elif defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wsign-compare"
#pragma GCC diagnostic ignored "-Wunused-parameter"
#pragma GCC diagnostic ignored "-Wunused-variable"
#pragma GCC diagnostic ignored "-Wunused-but-set-variable"
#endif

#include "render_view.c"

#if defined(__clang__)
#pragma clang diagnostic pop
#elif defined(__GNUC__)
#pragma GCC diagnostic pop
#endif


static BOOL Arkeon_RenderViewProbeOam(
    const GXOamAttr *oam, u16 affineIndex, BOOL doubleAffine)
{
    return (BOOL)(oam != NULL && affineIndex == NNS_G2D_OAM_AFFINE_IDX_NONE
        && doubleAffine == FALSE);
}

static u16 Arkeon_RenderViewProbeAffine(const MtxFx22 *matrix)
{
    return matrix != NULL ? 0u : NNS_G2D_OAM_AFFINE_IDX_NONE;
}

static BOOL Arkeon_RenderViewProbeCull(
    const NNSG2dCellData *cell,
    const MtxFx32 *matrix,
    const NNSG2dViewRect *view)
{
    return (BOOL)(cell != NULL && matrix != NULL && view != NULL);
}

int Arkeon_NNS_G2dRenderViewProbe(void)
{
    NNSG2dRendererInstance renderer;
    NNSG2dRenderSurface surface;
    NNSG2dRenderSurface detachedSurface;
    NNSG2dViewRect view;
    NNSG2dCellData cell;
    MtxFx32 object;

    memset(&view, 0, sizeof(view));
    memset(&cell, 0, sizeof(cell));
    memset(&object, 0, sizeof(object));
    view.sizeView.x = 256 * FX32_ONE;
    view.sizeView.y = 192 * FX32_ONE;
    cell.cellAttr = NNS_G2D_CELLATTR_HAS_BR;
    cell.boundingRect.maxX = 8;
    cell.boundingRect.maxY = 8;
    cell.boundingRect.minX = -8;
    cell.boundingRect.minY = -8;
    cell.boundingSphereR = 8;
    object._00 = FX32_ONE;
    object._11 = FX32_ONE;

    InitRenderer(&renderer, 5 * FX32_ONE);
    if (renderer.spriteZoffsetStep != 5 * FX32_ONE
        || renderer.pTargetSurfaceList != NULL) {
        return 1;
    }

    InitRenderSurface(
        &surface,
        &view,
        Arkeon_RenderViewProbeOam,
        Arkeon_RenderViewProbeAffine,
        Arkeon_RenderViewProbeCull,
        NNS_G2D_SURFACETYPE_MAIN2D,
        &renderer);
    if (renderer.pTargetSurfaceList != &surface
        || surface.type != NNS_G2D_SURFACETYPE_MAIN2D
        || surface.pFuncOamRegister != Arkeon_RenderViewProbeOam
        || surface.pFuncOamAffineRegister != Arkeon_RenderViewProbeAffine
        || surface.pFuncVisibilityCulling != Arkeon_RenderViewProbeCull
        || surface.viewRect.sizeView.x != 256 * FX32_ONE
        || surface.viewRect.sizeView.y != 192 * FX32_ONE) {
        return 2;
    }

    InitRenderSurface(
        &detachedSurface,
        &view,
        NULL,
        NULL,
        NULL,
        NNS_G2D_SURFACETYPE_SUB2D,
        NULL);
    if (renderer.pTargetSurfaceList != &surface
        || detachedSurface.type != NNS_G2D_SURFACETYPE_SUB2D
        || detachedSurface.pNextSurface != NULL) {
        return 3;
    }

    if (!IsObjectInView(&cell, &object, &view)) {
        return 4;
    }
    object._20 = 300 * FX32_ONE;
    if (IsObjectInView(&cell, &object, &view)) {
        return 5;
    }
    object._20 = 128 * FX32_ONE;
    object._21 = -40 * FX32_ONE;
    if (IsObjectInView(&cell, &object, &view)) {
        return 6;
    }
    object._20 = 0;
    object._21 = 0;
    if (!IsObjectInView(&cell, &object, &view)) {
        return 7;
    }
    return 0;
}
