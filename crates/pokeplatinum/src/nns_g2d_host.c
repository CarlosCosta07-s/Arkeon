/*
 * Host implementation of the NNS g2d pieces Platinum's transfer and OAM
 * modules call: image and palette proxies, the OAM manager and the cell
 * VRAM-transfer state manager.
 *
 * Origin: Arkeon's own code. NitroSystem is closed source and is not present
 * in the pret checkout, so behavior is derived from how the pret modules use
 * these functions and from GBATEK hardware semantics. Nothing here is copied
 * from NitroSystem or from Eidos (which has no equivalent module).
 * Inferred behavior is documented in docs/NNS_G2D_HOST.md.
 *
 * Hardware writes go through the engine's session-memory OBJ/OAM FFI
 * (gx_obj_transfer_ffi.rs). Nothing is emulated on a CPU.
 */
#include <nitro.h>
#include <nnsys.h>
#include <stdlib.h>
#include <string.h>

#define OAM_ROWS        128u
#define OAM_AFFINE_MAX  32u
#define OAM_ROW_BYTES   8u
#define OAM_ATTR_BYTES  6u
#define OAM_HIDDEN_ATTR0 0x0200u
#define OAM_ATTR0_ROTSCALE 0x0100u
#define OAM_ATTR1_AFFINE_SHIFT 9
#define OAM_ATTR1_AFFINE_MASK  0x3E00u
#define OBJ_2D_ROW_STRIDE 0x400u

static u32 sRejected;

u32 Arkeon_NNS_G2dRejectedCount(void)
{
    return sRejected;
}

void Arkeon_NNS_G2dRecordRejected(void)
{
    sRejected++;
}


/* ---- images and palettes ------------------------------------------------ */

void NNS_G2dInitImageProxy(NNSG2dImageProxy *proxy)
{
    proxy->attr.fmt = GX_TEXFMT_NONE;
    proxy->attr.sizeS = 0;
    proxy->attr.sizeT = 0;
    proxy->attr.bExtendedPlt = FALSE;
    proxy->vramLocation[0] = NNS_G2D_VRAM_ADDR_NONE;
    proxy->vramLocation[1] = NNS_G2D_VRAM_ADDR_NONE;
}

static BOOL ImageTypeSupported(NNS_G2D_VRAM_TYPE type)
{
    /* A bitmask: 2DMAIN and 2DSUB. 3DMAIN (0) has no OBJ destination. */
    if ((((u32)type) & (NNS_G2D_VRAM_TYPE_2DMAIN | NNS_G2D_VRAM_TYPE_2DSUB)) == 0) {
        sRejected++;
        return FALSE;
    }
    return TRUE;
}

static void RecordImage(const NNSG2dCharacterData *data, u32 baseAddr, NNS_G2D_VRAM_TYPE type,
    NNSG2dImageProxy *proxy)
{
    proxy->attr.fmt = data->pixelFmt;
    proxy->attr.sizeS = (u16)(data->W * 8);
    proxy->attr.sizeT = (u16)(data->H * 8);
    if (((u32)type) & NNS_G2D_VRAM_TYPE_2DMAIN) {
        proxy->vramLocation[0] = baseAddr;
    }
    if (((u32)type) & NNS_G2D_VRAM_TYPE_2DSUB) {
        proxy->vramLocation[1] = baseAddr;
    }
}

void NNS_G2dLoadImage1DMapping(const NNSG2dCharacterData *data, u32 baseAddr,
    NNS_G2D_VRAM_TYPE type, NNSG2dImageProxy *proxy)
{
    if (!ImageTypeSupported(type)) {
        return;
    }
    if (((u32)type) & NNS_G2D_VRAM_TYPE_2DMAIN) {
        GX_LoadOBJ(data->pRawData, baseAddr, data->szByte);
    }
    if (((u32)type) & NNS_G2D_VRAM_TYPE_2DSUB) {
        GXS_LoadOBJ(data->pRawData, baseAddr, data->szByte);
    }
    RecordImage(data, baseAddr, type, proxy);
}

void NNS_G2dLoadImage2DMapping(const NNSG2dCharacterData *data, u32 baseAddr,
    NNS_G2D_VRAM_TYPE type, NNSG2dImageProxy *proxy)
{
    if (!ImageTypeSupported(type)) {
        return;
    }
    u32 tiles = (u32)data->W * (u32)data->H;
    if (data->W <= 0 || data->H <= 0 || tiles == 0 || data->szByte % tiles != 0) {
        sRejected++;
        return;
    }
    /* In 2D mapping the OBJ tile grid is 32 units wide: a row is 0x400 bytes. */
    u32 rowBytes = ((u32)data->W) * (data->szByte / tiles);
    const u8 *src = (const u8 *)data->pRawData;
    for (int row = 0; row < data->H; row++) {
        u32 dst = baseAddr + (u32)row * OBJ_2D_ROW_STRIDE;
        if (((u32)type) & NNS_G2D_VRAM_TYPE_2DMAIN) {
            GX_LoadOBJ(src + (u32)row * rowBytes, dst, rowBytes);
        }
        if (((u32)type) & NNS_G2D_VRAM_TYPE_2DSUB) {
            GXS_LoadOBJ(src + (u32)row * rowBytes, dst, rowBytes);
        }
    }
    RecordImage(data, baseAddr, type, proxy);
}

/*
 * The data is queued by the caller through the Gfd transfer manager; this only
 * records where it will land so sprite resources can be located.
 */
void NNS_G2dLoadImageVramTransfer(const NNSG2dCharacterData *data, u32 baseAddr,
    NNS_G2D_VRAM_TYPE type, NNSG2dImageProxy *proxy)
{
    if (!ImageTypeSupported(type)) {
        return;
    }
    RecordImage(data, baseAddr, type, proxy);
}

u32 NNS_G2dGetImageLocation(const NNSG2dImageProxy *proxy, NNS_G2D_VRAM_TYPE type)
{
    if (type == NNS_G2D_VRAM_TYPE_2DMAIN) {
        return proxy->vramLocation[0];
    }
    if (type == NNS_G2D_VRAM_TYPE_2DSUB) {
        return proxy->vramLocation[1];
    }
    return NNS_G2D_VRAM_ADDR_NONE;
}

void NNS_G2dSetImageExtPaletteFlag(NNSG2dImageProxy *proxy, BOOL extended)
{
    proxy->attr.bExtendedPlt = extended;
}

void NNS_G2dInitImagePaletteProxy(NNSG2dImagePaletteProxy *proxy)
{
    proxy->fmt = GX_TEXFMT_NONE;
    proxy->bExtendedPlt = FALSE;
    proxy->vramLocation[0] = NNS_G2D_VRAM_ADDR_NONE;
    proxy->vramLocation[1] = NNS_G2D_VRAM_ADDR_NONE;
}

void NNS_G2dLoadPalette(const NNSG2dPaletteData *data, u32 baseAddr, NNS_G2D_VRAM_TYPE type,
    NNSG2dImagePaletteProxy *proxy)
{
    if (!ImageTypeSupported(type) || data->bExtendedPlt) {
        /* Extended OBJ palettes live in VRAM banks F/G/I and are not written yet. */
        if (data->bExtendedPlt) {
            sRejected++;
        }
        return;
    }
    if (((u32)type) & NNS_G2D_VRAM_TYPE_2DMAIN) {
        GX_LoadOBJPltt(data->pRawData, baseAddr, data->szByte);
        proxy->vramLocation[0] = baseAddr;
    }
    if (((u32)type) & NNS_G2D_VRAM_TYPE_2DSUB) {
        GXS_LoadOBJPltt(data->pRawData, baseAddr, data->szByte);
        proxy->vramLocation[1] = baseAddr;
    }
    proxy->fmt = data->fmt;
    proxy->bExtendedPlt = FALSE;
}


/*
 * Loads each compressed palette into its indexed OBJ palette slot. Validate
 * the complete request before the first VRAM write so malformed metadata
 * cannot leave a partially updated palette bank.
 */
void NNS_G2dLoadPaletteEx(
    const NNSG2dPaletteData *data,
    const NNSG2dPaletteCompressInfo *compressInfo,
    u32 baseAddr,
    NNS_G2D_VRAM_TYPE type,
    NNSG2dImagePaletteProxy *proxy)
{
    const u16 *paletteIndices;
    u32 paletteBytes;
    u32 requiredBytes;
    u32 i;

    if (data == NULL || compressInfo == NULL || proxy == NULL) {
        sRejected++;
        return;
    }
    if (!ImageTypeSupported(type)) {
        return;
    }
    if (data->bExtendedPlt) {
        sRejected++;
        return;
    }

    if (data->fmt == GX_TEXFMT_PLTT16) {
        paletteBytes = 16u * sizeof(u16);
    } else if (data->fmt == GX_TEXFMT_PLTT256) {
        paletteBytes = 256u * sizeof(u16);
    } else {
        sRejected++;
        return;
    }

    if (compressInfo->numPalette > 16u
        || (compressInfo->numPalette != 0u
            && (compressInfo->pPlttIdxTbl == NULL || data->pRawData == NULL))) {
        sRejected++;
        return;
    }
    paletteIndices = (const u16 *)compressInfo->pPlttIdxTbl;
    requiredBytes = (u32)compressInfo->numPalette * paletteBytes;
    if (data->szByte < requiredBytes) {
        sRejected++;
        return;
    }

    for (i = 0u; i < (u32)compressInfo->numPalette; i++) {
        u32 destination;
        u32 end;

        if (paletteIndices[i] >= 16u) {
            sRejected++;
            return;
        }
        destination = (u32)paletteIndices[i] * paletteBytes;
        if (baseAddr > 0x0200u
            || destination > 0x0200u - baseAddr
            || paletteBytes > 0x0200u - baseAddr - destination) {
            sRejected++;
            return;
        }
        end = baseAddr + destination + paletteBytes;
        if (end > 0x0200u) {
            sRejected++;
            return;
        }
    }

    for (i = 0u; i < (u32)compressInfo->numPalette; i++) {
        u32 destination = baseAddr
            + (u32)paletteIndices[i] * paletteBytes;
        const u8 *source = (const u8 *)data->pRawData + i * paletteBytes;

        if (((u32)type) & NNS_G2D_VRAM_TYPE_2DMAIN) {
            GX_LoadOBJPltt(source, destination, paletteBytes);
        }
        if (((u32)type) & NNS_G2D_VRAM_TYPE_2DSUB) {
            GXS_LoadOBJPltt(source, destination, paletteBytes);
        }
    }

    proxy->fmt = data->fmt;
    proxy->bExtendedPlt = FALSE;
    if (((u32)type) & NNS_G2D_VRAM_TYPE_2DMAIN) {
        proxy->vramLocation[0] = baseAddr;
    }
    if (((u32)type) & NNS_G2D_VRAM_TYPE_2DSUB) {
        proxy->vramLocation[1] = baseAddr;
    }
}

/* Test vector for the Rust ARM9-session OBJ-palette transfer integration test. */
int Arkeon_NNS_G2dPaletteExProbe(void)
{
    u8 palette_bytes[64];
    u16 palette_indices[2] = { 3u, 7u };
    NNSG2dPaletteData data;
    NNSG2dPaletteCompressInfo compress_info;
    NNSG2dImagePaletteProxy proxy;
    u32 i;

    for (i = 0u; i < 32u; i++) {
        palette_bytes[i] = (u8)(0x10u + i);
        palette_bytes[32u + i] = (u8)(0x80u + i);
    }

    data.fmt = GX_TEXFMT_PLTT16;
    data.szByte = sizeof(palette_bytes);
    data.pRawData = palette_bytes;
    data.bExtendedPlt = FALSE;

    compress_info.numPalette = 2u;
    compress_info.pad16 = 0u;
    compress_info.pPlttIdxTbl = palette_indices;

    NNS_G2dInitImagePaletteProxy(&proxy);
    NNS_G2dLoadPaletteEx(
        &data,
        &compress_info,
        0u,
        NNS_G2D_VRAM_TYPE_2DBOTH,
        &proxy);

    if (proxy.fmt != GX_TEXFMT_PLTT16
        || proxy.bExtendedPlt != FALSE
        || proxy.vramLocation[0] != 0u
        || proxy.vramLocation[1] != 0u) {
        return 1;
    }
    return 0;
}

u32 NNS_G2dGetImagePaletteLocation(const NNSG2dImagePaletteProxy *proxy, NNS_G2D_VRAM_TYPE type)
{
    if (type == NNS_G2D_VRAM_TYPE_2DMAIN) {
        return proxy->vramLocation[0];
    }
    if (type == NNS_G2D_VRAM_TYPE_2DSUB) {
        return proxy->vramLocation[1];
    }
    return NNS_G2D_VRAM_ADDR_NONE;
}

/* ---- OAM manager --------------------------------------------------------- */

typedef struct OamShadow {
    BOOL active;
    u16 attr[OAM_ROWS][3];
    u16 affine[OAM_AFFINE_MAX][4];
} OamShadow;

static OamShadow sOamShadow[2];

void NNS_G2dInitOamManagerModule(void)
{
    sOamShadow[0].active = FALSE;
    sOamShadow[1].active = FALSE;
}

BOOL NNS_G2dGetNewOamManagerInstance(NNSG2dOamManagerInstance *manager, u16 fromOBJ, u16 numOBJ,
    u16 fromAffine, u16 numAffine, NNSG2dOamType type)
{
    if ((type != NNS_G2D_OAMTYPE_MAIN && type != NNS_G2D_OAMTYPE_SUB)
        || (u32)fromOBJ + numOBJ > OAM_ROWS || (u32)fromAffine + numAffine > OAM_AFFINE_MAX) {
        sRejected++;
        return FALSE;
    }
    manager->type = type;
    manager->managedAttrArea.fromIdx = fromOBJ;
    manager->managedAttrArea.toIdx = (u16)(fromOBJ + numOBJ);
    manager->managedAttrArea.currentIdx = fromOBJ;
    manager->managedAffineArea.fromIdx = fromAffine;
    manager->managedAffineArea.toIdx = (u16)(fromAffine + numAffine);
    manager->managedAffineArea.currentIdx = fromAffine;
    manager->GUID = 0;
    manager->pad16_ = 0;
    manager->bFastTransferEnable = FALSE;
    manager->spriteZoffsetStep = 0;
    sOamShadow[type].active = TRUE;
    return TRUE;
}

BOOL NNS_G2dEntryOamManagerOamWithAffineIdx(NNSG2dOamManagerInstance *manager,
    const GXOamAttr *oam, u16 affineIdx)
{
    if (manager->managedAttrArea.currentIdx >= manager->managedAttrArea.toIdx) {
        return FALSE;
    }
    u16 attr1 = oam->attr1;
    if (affineIdx != NNS_G2D_OAM_AFFINE_IDX_NONE) {
        attr1 = (u16)((attr1 & ~OAM_ATTR1_AFFINE_MASK)
            | ((affineIdx << OAM_ATTR1_AFFINE_SHIFT) & OAM_ATTR1_AFFINE_MASK));
    }
    u16 *row = sOamShadow[manager->type].attr[manager->managedAttrArea.currentIdx++];
    row[0] = oam->attr0;
    row[1] = attr1;
    row[2] = oam->attr2;
    return TRUE;
}

u16 NNS_G2dEntryOamManagerAffine(NNSG2dOamManagerInstance *manager, const MtxFx22 *affine)
{
    if (manager->managedAffineArea.currentIdx >= manager->managedAffineArea.toIdx) {
        return NNS_G2D_OAM_AFFINE_IDX_NONE;
    }
    u16 index = manager->managedAffineArea.currentIdx++;
    /* fx32 is 20.12; the hardware PA..PD are 8.8, same as the BG affine path. */
    u16 *group = sOamShadow[manager->type].affine[index];
    group[0] = (u16)(affine->_00 >> 4);
    group[1] = (u16)(affine->_01 >> 4);
    group[2] = (u16)(affine->_10 >> 4);
    group[3] = (u16)(affine->_11 >> 4);
    return index;
}

BOOL NNS_G2dApplyAndResetOamManagerBuffer(NNSG2dOamManagerInstance *manager)
{
    OamShadow *shadow = &sOamShadow[manager->type];
    int engine = manager->type == NNS_G2D_OAMTYPE_SUB ? 1 : 0;

    for (u32 row = manager->managedAttrArea.fromIdx; row < manager->managedAttrArea.toIdx; row++) {
        u16 hidden[3] = { OAM_HIDDEN_ATTR0, 0, 0 };
        const u16 *src = row < manager->managedAttrArea.currentIdx ? shadow->attr[row] : hidden;
        Arkeon_GX_CopyOAM(engine, src, row * OAM_ROW_BYTES, OAM_ATTR_BYTES);
    }
    /* Group n owns attr3 of rows 4n..4n+3, so each word is written on its own. */
    for (u32 group = manager->managedAffineArea.fromIdx; group < manager->managedAffineArea.currentIdx; group++) {
        for (u32 k = 0; k < 4; k++) {
            Arkeon_GX_CopyOAM(engine, &shadow->affine[group][k], (group * 4 + k) * OAM_ROW_BYTES + OAM_ATTR_BYTES, 2);
        }
    }
    manager->managedAttrArea.currentIdx = manager->managedAttrArea.fromIdx;
    manager->managedAffineArea.currentIdx = manager->managedAffineArea.fromIdx;
    return TRUE;
}

/*
 * Host equivalents of Platinum's Utility_Clear2DMainOAM/SubOAM. The original
 * routines allocate a temporary GXOamAttr[128], fill every halfword with
 * 0x02C0, flush the cache and upload the full 1 KiB OAM image. On the host
 * there is no DS data cache to flush, so the same image is written directly
 * through the active ARM9 session-bound OAM transfer service.
 */
static void clear_oam_engine(int engine)
{
    u16 clear[OAM_ROWS * OAM_ROW_BYTES / 2u];

    for (u32 index = 0; index < (OAM_ROWS * OAM_ROW_BYTES / 2u); index++) {
        clear[index] = 0x02C0u;
    }
    Arkeon_GX_CopyOAM(engine, clear, 0, (u32)sizeof(clear));
}

void Utility_Clear2DMainOAM(int heapID)
{
    (void)heapID;
    clear_oam_engine(0);
}

void Utility_Clear2DSubOAM(int heapID)
{
    (void)heapID;
    clear_oam_engine(1);
}

/* ---- renderer core ------------------------------------------------------ */

const NNSG2dCellBoundingRectS16 *NNS_G2dGetCellBoundingRect(const NNSG2dCellData *cell)
{
    return &cell->boundingRect;
}

fx32 NNS_G2dGetCellBoundingSphereR(const NNSG2dCellData *cell)
{
    return cell->boundingSphereR;
}

BOOL NNS_G2dCellHasBR(const NNSG2dCellData *cell)
{
    return (cell->cellAttr & NNS_G2D_CELLATTR_HAS_BR) != 0;
}

void NNS_G2dInitRenderer(NNSG2dRendererInstance *renderer)
{
    if (renderer == NULL) {
        sRejected++;
        return;
    }
    memset(renderer, 0, sizeof(*renderer));
    renderer->rendererCore.affineOverwriteMode = NNS_G2D_RND_AFFINE_OVERWRITE_DOUBLE;
    renderer->rendererCore.flipFlag = NNS_G2D_RENDERERFLIP_NONE;
    renderer->rendererCore.bDrawEnable = TRUE;
    renderer->opzHint = NNS_G2D_RDR_OPZHINT_NONE;
    renderer->spriteZoffsetStep = 0;
    renderer->overwriteEnableFlag = NNS_G2D_RND_OVERWRITE_NONE;
    renderer->overwritePriority = 0;
    renderer->overwritePlttNo = 0;
    renderer->overwriteObjMode = GX_OAM_MODE_NORMAL;
    renderer->overwriteMosaicFlag = FALSE;
    renderer->overwritePlttNoOffset = 0;
}

void NNS_G2dSetRendererSpriteZoffset(NNSG2dRendererInstance *renderer, fx32 zOffset)
{
    if (renderer != NULL) {
        renderer->spriteZoffsetStep = zOffset;
    }
}

void NNS_G2dInitRenderSurface(NNSG2dRenderSurface *surface)
{
    if (surface == NULL) {
        sRejected++;
        return;
    }
    memset(surface, 0, sizeof(*surface));
    surface->bActive = TRUE;
    surface->type = NNS_G2D_SURFACETYPE_MAX;
}

void NNS_G2dAddRendererTargetSurface(NNSG2dRendererInstance *renderer, NNSG2dRenderSurface *surface)
{
    NNSG2dRenderSurface *current;

    if (renderer == NULL || surface == NULL) {
        sRejected++;
        return;
    }
    for (current = renderer->pTargetSurfaceList; current != NULL; current = current->pNextSurface) {
        if (current == surface) {
            sRejected++;
            return;
        }
    }
    surface->pNextSurface = renderer->pTargetSurfaceList;
    renderer->pTargetSurfaceList = surface;
}

void NNS_G2dSetRendererImageProxy(
    NNSG2dRendererInstance *renderer,
    const NNSG2dImageProxy *imageProxy,
    const NNSG2dImagePaletteProxy *paletteProxy)
{
    if (renderer == NULL) {
        sRejected++;
        return;
    }
    renderer->rendererCore.pImgProxy = imageProxy;
    renderer->rendererCore.pPltProxy = paletteProxy;
}

void NNS_G2dSetRendererPaletteTbl(
    NNSG2dRendererInstance *renderer,
    const NNSG2dPaletteSwapTable *paletteSwapTable)
{
    if (renderer != NULL) {
        renderer->pPaletteSwapTbl = paletteSwapTable;
    }
}

void NNS_G2dSetRendererOverwriteEnable(
    NNSG2dRendererInstance *renderer,
    NNSG2dRendererOverwriteParam flag)
{
    if (renderer != NULL) {
        renderer->overwriteEnableFlag |= (u32)flag;
    }
}

void NNS_G2dSetRendererOverwriteDisable(
    NNSG2dRendererInstance *renderer,
    NNSG2dRendererOverwriteParam flag)
{
    if (renderer != NULL) {
        renderer->overwriteEnableFlag &= ~(u32)flag;
    }
}

void NNS_G2dSetRendererOverwritePriority(NNSG2dRendererInstance *renderer, u16 priority)
{
    if (renderer != NULL) {
        renderer->overwritePriority = priority;
    }
}

void NNS_G2dSetRendererOverwriteMosaicFlag(NNSG2dRendererInstance *renderer, BOOL enabled)
{
    if (renderer != NULL) {
        renderer->overwriteMosaicFlag = enabled;
    }
}

void NNS_G2dSetRendererOverwriteOBJMode(NNSG2dRendererInstance *renderer, GXOamMode mode)
{
    if (renderer != NULL) {
        renderer->overwriteObjMode = mode;
    }
}

void NNS_G2dSetRendererOverwritePlttNo(NNSG2dRendererInstance *renderer, u16 palette)
{
    if (renderer != NULL) {
        renderer->overwritePlttNo = palette;
    }
}

void NNS_G2dSetRendererOverwritePlttNoOffset(NNSG2dRendererInstance *renderer, u16 offset)
{
    if (renderer != NULL) {
        renderer->overwritePlttNoOffset = offset;
    }
}

int Arkeon_NNS_G2dRendererAbiProbe(void)
{
    NNSG2dRendererInstance renderer;
    NNSG2dRenderSurface main_surface;
    NNSG2dRenderSurface sub_surface;
    NNSG2dImageProxy image_proxy;
    NNSG2dImagePaletteProxy palette_proxy;
    NNSG2dPaletteSwapTable palette_table;
    const u32 before_rejected = Arkeon_NNS_G2dRejectedCount();

    memset(&image_proxy, 0, sizeof(image_proxy));
    memset(&palette_proxy, 0, sizeof(palette_proxy));
    memset(&palette_table, 0, sizeof(palette_table));

    NNS_G2dInitRenderer(&renderer);
    if (renderer.rendererCore.pCurrentTargetSurface != NULL
        || renderer.rendererCore.affineOverwriteMode != NNS_G2D_RND_AFFINE_OVERWRITE_DOUBLE
        || renderer.rendererCore.pImgProxy != NULL
        || renderer.rendererCore.pPltProxy != NULL
        || renderer.rendererCore.flipFlag != NNS_G2D_RENDERERFLIP_NONE
        || renderer.rendererCore.bDrawEnable != TRUE
        || renderer.pTargetSurfaceList != NULL
        || renderer.pCurrentSurface != NULL
        || renderer.pPaletteSwapTbl != NULL
        || renderer.opzHint != NNS_G2D_RDR_OPZHINT_NONE
        || renderer.spriteZoffsetStep != 0
        || renderer.overwriteEnableFlag != NNS_G2D_RND_OVERWRITE_NONE) {
        return 1;
    }

    NNS_G2dInitRenderSurface(&main_surface);
    NNS_G2dInitRenderSurface(&sub_surface);
    if (main_surface.bActive != TRUE
        || main_surface.type != NNS_G2D_SURFACETYPE_MAX
        || main_surface.pNextSurface != NULL
        || main_surface.viewRect.posTopLeft.x != 0
        || main_surface.viewRect.posTopLeft.y != 0
        || main_surface.viewRect.sizeView.x != 0
        || main_surface.viewRect.sizeView.y != 0) {
        return 2;
    }

    main_surface.type = NNS_G2D_SURFACETYPE_MAIN2D;
    sub_surface.type = NNS_G2D_SURFACETYPE_SUB2D;
    NNS_G2dAddRendererTargetSurface(&renderer, &main_surface);
    NNS_G2dAddRendererTargetSurface(&renderer, &sub_surface);
    if (renderer.pTargetSurfaceList != &sub_surface
        || sub_surface.pNextSurface != &main_surface
        || main_surface.pNextSurface != NULL) {
        return 3;
    }

    NNS_G2dSetRendererImageProxy(&renderer, &image_proxy, &palette_proxy);
    NNS_G2dSetRendererPaletteTbl(&renderer, &palette_table);
    NNS_G2dSetRendererSpriteZoffset(&renderer, FX32_ONE / 2);
    NNS_G2dSetRendererOverwriteEnable(
        &renderer,
        NNS_G2D_RND_OVERWRITE_PRIORITY | NNS_G2D_RND_OVERWRITE_MOSAIC);
    NNS_G2dSetRendererOverwriteDisable(&renderer, NNS_G2D_RND_OVERWRITE_MOSAIC);
    NNS_G2dSetRendererOverwritePriority(&renderer, 3u);
    NNS_G2dSetRendererOverwriteMosaicFlag(&renderer, TRUE);
    NNS_G2dSetRendererOverwriteOBJMode(&renderer, GX_OAM_MODE_NORMAL);
    NNS_G2dSetRendererOverwritePlttNo(&renderer, 5u);
    NNS_G2dSetRendererOverwritePlttNoOffset(&renderer, 2u);
    if (renderer.rendererCore.pImgProxy != &image_proxy
        || renderer.rendererCore.pPltProxy != &palette_proxy
        || renderer.pPaletteSwapTbl != &palette_table
        || renderer.spriteZoffsetStep != FX32_ONE / 2
        || renderer.overwriteEnableFlag != NNS_G2D_RND_OVERWRITE_PRIORITY
        || renderer.overwritePriority != 3u
        || renderer.overwriteMosaicFlag != TRUE
        || renderer.overwriteObjMode != GX_OAM_MODE_NORMAL
        || renderer.overwritePlttNo != 5u
        || renderer.overwritePlttNoOffset != 2u) {
        return 4;
    }

    /* Duplicate registration is rejected without corrupting the linked list. */
    NNS_G2dAddRendererTargetSurface(&renderer, &main_surface);
    if (renderer.pTargetSurfaceList != &sub_surface
        || sub_surface.pNextSurface != &main_surface
        || main_surface.pNextSurface != NULL
        || Arkeon_NNS_G2dRejectedCount() != before_rejected + 1u) {
        return 5;
    }

    return 0;
}

/* ---- cell transfer state manager ---------------------------------------- */

#define CELL_TRANSFER_ENGINE_COUNT 3u
#define CELL_TRANSFER_BIT(type) (1u << (u32)(type))

static NNSG2dCellTransferState *sCellStates;
static u32 sCellStateCount;
static NNSG2dCellTransferRegisterFunc sCellRegister;

/* Probe-only callback observations; no guest pointers escape the test call. */
static const u8 *sCellTransferProbeNCGR;
static const u8 *sCellTransferProbeNCBR;
static u32 sCellTransferProbeCallCount;
static u32 sCellTransferProbeSeenMask;
static u32 sCellTransferProbeReject3DOnce;

static void g2d_cell_transfer_state_reset(NNSG2dCellTransferState *state)
{
    for (u32 i = 0u; i < CELL_TRANSFER_ENGINE_COUNT; i++) {
        state->dstAddr[i] = NNS_G2D_VRAM_ADDR_NONE;
    }
    state->szDst = 0u;
    state->pSrcNCGR = NULL;
    state->pSrcNCBR = NULL;
    state->szSrcData = 0u;
    state->bActive = FALSE;
    state->bDrawn = 0u;
    state->bTransferRequested = 0u;
    state->srcOffset = 0u;
    state->szByte = 0u;
}

void NNS_G2dInitCellTransferStateManager(
    NNSG2dCellTransferState *states,
    u32 numStates,
    NNSG2dCellTransferRegisterFunc registerFunc)
{
    if (numStates != 0u && states == NULL) {
        sRejected++;
        sCellStates = NULL;
        sCellStateCount = 0u;
        sCellRegister = NULL;
        return;
    }
    for (u32 i = 0u; i < numStates; i++) {
        g2d_cell_transfer_state_reset(&states[i]);
    }
    sCellStates = states;
    sCellStateCount = numStates;
    sCellRegister = registerFunc;
}

u32 NNS_G2dGetNewCellTransferStateHandle(void)
{
    if (sCellStates == NULL) {
        return NNS_G2D_CELLTRANSFER_HANDLE_NONE;
    }
    for (u32 i = 0u; i < sCellStateCount; i++) {
        if (sCellStates[i].bActive == FALSE) {
            g2d_cell_transfer_state_reset(&sCellStates[i]);
            sCellStates[i].bActive = TRUE;
            return i;
        }
    }
    return NNS_G2D_CELLTRANSFER_HANDLE_NONE;
}

void NNS_G2dFreeCellTransferStateHandle(u32 handle)
{
    if (sCellStates != NULL && handle < sCellStateCount) {
        g2d_cell_transfer_state_reset(&sCellStates[handle]);
    }
}

NNSG2dCellTransferState *NNSi_G2dGetCellTransferState(u32 handle)
{
    if (sCellStates == NULL || handle >= sCellStateCount
        || sCellStates[handle].bActive == FALSE) {
        return NULL;
    }
    return &sCellStates[handle];
}

void NNSi_G2dInitCellTransferState(
    u32 handle,
    u32 dstAddr3D,
    u32 dstAddr2DMain,
    u32 dstAddr2DSub,
    u32 szDst,
    const void *pSrcNCGR,
    const void *pSrcNCBR,
    u32 szSrcData)
{
    NNSG2dCellTransferState *state = NNSi_G2dGetCellTransferState(handle);
    if (state == NULL || szDst == 0u || szSrcData == 0u
        || (dstAddr3D != NNS_G2D_VRAM_ADDR_NONE && pSrcNCBR == NULL)
        || ((dstAddr2DMain != NNS_G2D_VRAM_ADDR_NONE
                || dstAddr2DSub != NNS_G2D_VRAM_ADDR_NONE)
            && pSrcNCGR == NULL)) {
        sRejected++;
        return;
    }

    state->dstAddr[NNS_G2D_VRAM_TYPE_3DMAIN] = dstAddr3D;
    state->dstAddr[NNS_G2D_VRAM_TYPE_2DMAIN] = dstAddr2DMain;
    state->dstAddr[NNS_G2D_VRAM_TYPE_2DSUB] = dstAddr2DSub;
    state->szDst = szDst;
    state->pSrcNCGR = pSrcNCGR;
    state->pSrcNCBR = pSrcNCBR;
    state->szSrcData = szSrcData;
    state->bDrawn = 0u;
    state->bTransferRequested = 0u;
    state->srcOffset = 0u;
    state->szByte = 0u;
}

void NNS_G2dSetCellTransferStateRequested(
    u32 handle,
    u32 srcOffset,
    u32 szByte)
{
    NNSG2dCellTransferState *state = NNSi_G2dGetCellTransferState(handle);
    u32 requested = 0u;

    if (state == NULL || szByte == 0u
        || srcOffset > state->szSrcData
        || szByte > state->szSrcData - srcOffset
        || szByte > state->szDst) {
        sRejected++;
        return;
    }

    if (state->dstAddr[NNS_G2D_VRAM_TYPE_3DMAIN] != NNS_G2D_VRAM_ADDR_NONE) {
        if (state->pSrcNCBR == NULL) {
            sRejected++;
            return;
        }
        requested |= CELL_TRANSFER_BIT(NNS_G2D_VRAM_TYPE_3DMAIN);
    }
    if (state->dstAddr[NNS_G2D_VRAM_TYPE_2DMAIN] != NNS_G2D_VRAM_ADDR_NONE) {
        if (state->pSrcNCGR == NULL) {
            sRejected++;
            return;
        }
        requested |= CELL_TRANSFER_BIT(NNS_G2D_VRAM_TYPE_2DMAIN);
    }
    if (state->dstAddr[NNS_G2D_VRAM_TYPE_2DSUB] != NNS_G2D_VRAM_ADDR_NONE) {
        if (state->pSrcNCGR == NULL) {
            sRejected++;
            return;
        }
        requested |= CELL_TRANSFER_BIT(NNS_G2D_VRAM_TYPE_2DSUB);
    }
    if (requested == 0u) {
        sRejected++;
        return;
    }

    state->srcOffset = srcOffset;
    state->szByte = szByte;
    state->bTransferRequested |= requested;
}

BOOL Arkeon_NNS_G2dMarkCellTransferStateDrawn(
    u32 handle,
    NNS_G2D_VRAM_TYPE type)
{
    NNSG2dCellTransferState *state = NNSi_G2dGetCellTransferState(handle);
    if (state == NULL || (u32)type >= CELL_TRANSFER_ENGINE_COUNT) {
        sRejected++;
        return FALSE;
    }
    state->bDrawn |= CELL_TRANSFER_BIT(type);
    return TRUE;
}

/* A refused VramTransfer registration remains requested and is retried after
 * that engine renders the cell again on a later frame. */
void NNS_G2dUpdateCellTransferStateManager(void)
{
    if (sCellStates == NULL || sCellRegister == NULL) {
        return;
    }

    static const NNS_GFD_DST_TYPE destinationTypes[CELL_TRANSFER_ENGINE_COUNT] = {
        NNS_GFD_DST_3D_TEX_VRAM,
        NNS_GFD_DST_2D_OBJ_CHAR_MAIN,
        NNS_GFD_DST_2D_OBJ_CHAR_SUB
    };

    for (u32 i = 0u; i < sCellStateCount; i++) {
        NNSG2dCellTransferState *state = &sCellStates[i];
        if (state->bActive == FALSE) {
            continue;
        }

        for (u32 engine = 0u; engine < CELL_TRANSFER_ENGINE_COUNT; engine++) {
            const u32 bit = CELL_TRANSFER_BIT(engine);
            const u8 *source;

            if ((state->bTransferRequested & state->bDrawn & bit) == 0u) {
                continue;
            }
            source = engine == (u32)NNS_G2D_VRAM_TYPE_3DMAIN
                ? (const u8 *)state->pSrcNCBR
                : (const u8 *)state->pSrcNCGR;
            if (source == NULL || state->dstAddr[engine] == NNS_G2D_VRAM_ADDR_NONE
                || state->srcOffset > state->szSrcData
                || state->szByte > state->szSrcData - state->srcOffset
                || state->szByte > state->szDst) {
                sRejected++;
                continue;
            }
            if (sCellRegister(
                    destinationTypes[engine],
                    state->dstAddr[engine],
                    (void *)(source + state->srcOffset),
                    state->szByte)) {
                state->bTransferRequested &= ~bit;
            }
        }
        /* Nitro clears the drawn mask each update, even when queueing fails. */
        state->bDrawn = 0u;
    }
}

static BOOL g2d_cell_transfer_probe_register(
    NNS_GFD_DST_TYPE type,
    u32 dstAddr,
    void *source,
    u32 size)
{
    sCellTransferProbeCallCount++;
    if (type == NNS_GFD_DST_3D_TEX_VRAM) {
        if (dstAddr != 0x100u
            || source != (void *)(sCellTransferProbeNCBR + 8u)
            || size != 16u) {
            return FALSE;
        }
        sCellTransferProbeSeenMask |= 1u;
        if (sCellTransferProbeReject3DOnce != 0u) {
            sCellTransferProbeReject3DOnce--;
            return FALSE;
        }
        return TRUE;
    }
    if (type == NNS_GFD_DST_2D_OBJ_CHAR_MAIN) {
        if (dstAddr != 0x200u
            || source != (void *)(sCellTransferProbeNCGR + 8u)
            || size != 16u) {
            return FALSE;
        }
        sCellTransferProbeSeenMask |= 2u;
        return TRUE;
    }
    if (type == NNS_GFD_DST_2D_OBJ_CHAR_SUB) {
        if (dstAddr != 0x300u
            || source != (void *)(sCellTransferProbeNCGR + 8u)
            || size != 16u) {
            return FALSE;
        }
        sCellTransferProbeSeenMask |= 4u;
        return TRUE;
    }
    return FALSE;
}

int Arkeon_NNS_G2dCellTransferProbe(void)
{
    NNSG2dCellTransferState states[1];
    NNSG2dCellData cells[3];
    NNSG2dCellVramTransferData transfer_entries[3] = {
        { 0u, 8u }, { 4u, 8u }, { 8u, 16u }
    };
    NNSG2dVramTransferData transfer_data;
    NNSG2dCellDataBank cell_bank;
    NNSG2dAnimFrameData animation_frame;
    NNSG2dAnimSequence animation_sequence;
    NNSG2dCellAnimation cell_animation;
    u16 animation_cell_index = 2u;
    u8 ncgr[64] = { 0 };
    u8 ncbr[64] = { 0 };
    u32 handle;
    int result = 0;

#define CELL_TRANSFER_PROBE_FAIL(stage) do { result = (stage); goto cleanup; } while (0)

    sCellTransferProbeNCGR = ncgr;
    sCellTransferProbeNCBR = ncbr;
    sCellTransferProbeCallCount = 0u;
    sCellTransferProbeSeenMask = 0u;
    sCellTransferProbeReject3DOnce = 1u;

    NNS_G2dInitCellTransferStateManager(
        states, 1u, g2d_cell_transfer_probe_register);
    handle = NNS_G2dGetNewCellTransferStateHandle();
    if (handle != 0u) {
        CELL_TRANSFER_PROBE_FAIL(1);
    }

    memset(cells, 0, sizeof(cells));
    memset(&transfer_data, 0, sizeof(transfer_data));
    memset(&cell_bank, 0, sizeof(cell_bank));
    memset(&animation_frame, 0, sizeof(animation_frame));
    memset(&animation_sequence, 0, sizeof(animation_sequence));
    memset(&cell_animation, 0, sizeof(cell_animation));

    transfer_data.szByteMax = 32u;
    transfer_data.pCellTransferDataArray = transfer_entries;
    cell_bank.numCells = 3u;
    cell_bank.pCellDataArrayHead = cells;
    cell_bank.pVramTransferData = &transfer_data;

    animation_frame.pContent = &animation_cell_index;
    animation_frame.frames = 1u;
    animation_sequence.numFrames = 1u;
    animation_sequence.loopStartFrameIdx = 0u;
    animation_sequence.animType = NNS_G2D_ANIMELEMENT_INDEX;
    animation_sequence.playMode = NNS_G2D_ANIMATIONPLAYMODE_FORWARD_LOOP;
    animation_sequence.pAnmFrameArray = &animation_frame;

    NNS_G2dInitCellAnimationVramTransfered(
        &cell_animation,
        &animation_sequence,
        &cell_bank,
        handle,
        0x100u,
        0x200u,
        0x300u,
        ncgr,
        ncbr,
        sizeof(ncgr));
    if (states[0].bActive == FALSE
        || states[0].dstAddr[0] != 0x100u
        || states[0].dstAddr[1] != 0x200u
        || states[0].dstAddr[2] != 0x300u
        || cell_animation.cellTransferStateHandle != handle
        || cell_animation.pCurrentCell != &cells[2]
        || states[0].srcOffset != 8u
        || states[0].szByte != 16u
        || states[0].bTransferRequested != 7u) {
        CELL_TRANSFER_PROBE_FAIL(2);
    }

    if (states[0].bTransferRequested != 7u) {
        CELL_TRANSFER_PROBE_FAIL(3);
    }
    NNS_G2dUpdateCellTransferStateManager();
    if (sCellTransferProbeCallCount != 0u) {
        CELL_TRANSFER_PROBE_FAIL(4);
    }

    if (!Arkeon_NNS_G2dMarkCellTransferStateDrawn(handle, NNS_G2D_VRAM_TYPE_2DMAIN)) {
        CELL_TRANSFER_PROBE_FAIL(5);
    }
    NNS_G2dUpdateCellTransferStateManager();
    if (sCellTransferProbeCallCount != 1u
        || states[0].bTransferRequested != 5u) {
        CELL_TRANSFER_PROBE_FAIL(6);
    }

    if (!Arkeon_NNS_G2dMarkCellTransferStateDrawn(handle, NNS_G2D_VRAM_TYPE_2DSUB)) {
        CELL_TRANSFER_PROBE_FAIL(7);
    }
    NNS_G2dUpdateCellTransferStateManager();
    if (sCellTransferProbeCallCount != 2u
        || states[0].bTransferRequested != 1u) {
        CELL_TRANSFER_PROBE_FAIL(8);
    }

    if (!Arkeon_NNS_G2dMarkCellTransferStateDrawn(handle, NNS_G2D_VRAM_TYPE_3DMAIN)) {
        CELL_TRANSFER_PROBE_FAIL(9);
    }
    NNS_G2dUpdateCellTransferStateManager();
    if (sCellTransferProbeCallCount != 3u
        || states[0].bTransferRequested != 1u) {
        CELL_TRANSFER_PROBE_FAIL(10);
    }

    /* A queue refusal retries only after the cell is drawn again. */
    NNS_G2dUpdateCellTransferStateManager();
    if (sCellTransferProbeCallCount != 3u) {
        CELL_TRANSFER_PROBE_FAIL(11);
    }
    if (!Arkeon_NNS_G2dMarkCellTransferStateDrawn(handle, NNS_G2D_VRAM_TYPE_3DMAIN)) {
        CELL_TRANSFER_PROBE_FAIL(12);
    }
    NNS_G2dUpdateCellTransferStateManager();
    if (sCellTransferProbeCallCount != 4u
        || states[0].bTransferRequested != 0u
        || sCellTransferProbeSeenMask != 7u) {
        CELL_TRANSFER_PROBE_FAIL(13);
    }

    /* Invalid source ranges and engine IDs are refused without partial state. */
    NNS_G2dSetCellTransferStateRequested(handle, 60u, 8u);
    if (states[0].bTransferRequested != 0u
        || Arkeon_NNS_G2dMarkCellTransferStateDrawn(handle, (NNS_G2D_VRAM_TYPE)3)) {
        CELL_TRANSFER_PROBE_FAIL(14);
    }

    NNS_G2dFreeCellTransferStateHandle(handle);
    if (NNSi_G2dGetCellTransferState(handle) != NULL
        || Arkeon_NNS_G2dMarkCellTransferStateDrawn(handle, NNS_G2D_VRAM_TYPE_2DMAIN)) {
        CELL_TRANSFER_PROBE_FAIL(15);
    }

cleanup:
    sCellTransferProbeNCGR = NULL;
    sCellTransferProbeNCBR = NULL;
    sCellTransferProbeCallCount = 0u;
    sCellTransferProbeSeenMask = 0u;
    sCellTransferProbeReject3DOnce = 0u;
    NNS_G2dInitCellTransferStateManager(NULL, 0u, NULL);
#undef CELL_TRANSFER_PROBE_FAIL
    return result;
}

void Arkeon_NNS_G2dReset(void)
{
    sRejected = 0;
    NNS_G2dInitOamManagerModule();
    sCellStates = NULL;
    sCellStateCount = 0;
    sCellRegister = NULL;
}
