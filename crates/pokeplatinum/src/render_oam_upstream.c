/*
 * Host wrapper for the original Platinum src/render_oam.c, included unchanged from the
 * pinned pret checkout. Uses the host NNS g2d OAM manager and renderer core in nns_g2d_host.c. Its Utility_Clear2D* helpers live in sprite.c (not ported yet).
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

#include "render_oam.c"

#if defined(__clang__)
#pragma clang diagnostic pop
#elif defined(__GNUC__)
#pragma GCC diagnostic pop
#endif

/* A DS power-on reset zeroes BSS; the manager lives on the separately reset game heap. */
void Arkeon_Pokeplatinum_ResetRenderOamUnitGlobals(void)
{
    sOamManager = NULL;
}


int Arkeon_NNS_G2dRenderOamSurfaceProbe(void)
{
    NNSG2dRendererInstance renderer;
    NNSG2dRenderSurface mainSurface;
    NNSG2dRenderSurface subSurface;
    NNSG2dViewRect view;
    NNSG2dCellData cell;
    GXOamAttr oam;

    memset(&view, 0, sizeof(view));
    memset(&cell, 0, sizeof(cell));
    memset(&oam, 0, sizeof(oam));
    view.sizeView.x = 256 * FX32_ONE;
    view.sizeView.y = 192 * FX32_ONE;

    cell.numOAMAttrs = 1u;
    cell.cellAttr = NNS_G2D_CELLATTR_HAS_BR;
    cell.boundingRect.maxX = 8;
    cell.boundingRect.maxY = 8;
    cell.boundingRect.minX = -8;
    cell.boundingRect.minY = -8;
    cell.boundingSphereR = 8;
    oam.attr0 = 0u;
    oam.attr1 = 0u;
    oam.attr2 = 0x0030u;
    cell.pOamAttrArray = &oam;

    InitRenderer(&renderer, 5 * FX32_ONE);
    RenderOam_InitSurface(
        &mainSurface, &view, NNS_G2D_SURFACETYPE_MAIN2D, &renderer);
    RenderOam_InitSurface(
        &subSurface, &view, NNS_G2D_SURFACETYPE_SUB2D, &renderer);

    if (renderer.pTargetSurfaceList != &subSurface
        || subSurface.pNextSurface != &mainSurface
        || mainSurface.pNextSurface != NULL
        || mainSurface.pFuncOamRegister == NULL
        || mainSurface.pFuncOamAffineRegister == NULL
        || mainSurface.pFuncVisibilityCulling == NULL
        || subSurface.pFuncOamRegister == NULL
        || subSurface.pFuncOamAffineRegister == NULL
        || subSurface.pFuncVisibilityCulling == NULL) {
        return 1;
    }

    NNS_G2dBeginRendering(&renderer);
    NNS_G2dPushMtx();
    NNS_G2dScale(2 * FX32_ONE, FX32_ONE / 2, FX32_ONE);
    NNS_G2dDrawCell(&cell);
    NNS_G2dPopMtx(1u);
    NNS_G2dEndRendering();
    return 0;
}
