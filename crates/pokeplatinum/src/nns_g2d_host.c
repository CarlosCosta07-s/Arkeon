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
        destination = (u32)compressInfo->pPlttIdxTbl[i] * paletteBytes;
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
            + (u32)compressInfo->pPlttIdxTbl[i] * paletteBytes;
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
    renderer->spriteZoffset = 0;
    for (u32 i = 0; i < NNS_G2D_RENDERER_MAX_SURFACES; i++) {
        renderer->pTargetSurfaces[i] = NULL;
    }
    renderer->numTargetSurfaces = 0;
    renderer->pImageProxy = NULL;
    renderer->pPaletteProxy = NULL;
}

void NNS_G2dSetRendererSpriteZoffset(NNSG2dRendererInstance *renderer, fx32 zOffset)
{
    renderer->spriteZoffset = zOffset;
}

void NNS_G2dInitRenderSurface(NNSG2dRenderSurface *surface)
{
    surface->viewRect.posTopLeft = (VecFx32) { 0, 0, 0 };
    surface->viewRect.sizeView = (VecFx32) { 0, 0, 0 };
    surface->pFuncOamRegister = NULL;
    surface->pFuncOamAffineRegister = NULL;
    surface->pFuncVisibilityCulling = NULL;
    surface->type = NNS_G2D_SURFACETYPE_MAX;
    surface->pNext = NULL;
}

/* A full renderer (all slots used) refuses the surface and counts it. */
void NNS_G2dAddRendererTargetSurface(NNSG2dRendererInstance *renderer, NNSG2dRenderSurface *surface)
{
    if (renderer->numTargetSurfaces >= NNS_G2D_RENDERER_MAX_SURFACES) {
        sRejected++;
        return;
    }
    renderer->pTargetSurfaces[renderer->numTargetSurfaces++] = surface;
}

/* ---- cell transfer state manager ---------------------------------------- */

#define CELL_STATE_FREE      0u
#define CELL_STATE_ALLOCATED 1u
#define CELL_STATE_PENDING   2u

static NNSG2dCellTransferState *sCellStates;
static u32 sCellStateCount;
static NNSG2dCellTransferRegisterFunc sCellRegister;

void NNS_G2dInitCellTransferStateManager(NNSG2dCellTransferState *states, u32 numStates,
    NNSG2dCellTransferRegisterFunc registerFunc)
{
    for (u32 i = 0; i < numStates; i++) {
        states[i].state = CELL_STATE_FREE;
        states[i].type = 0;
        states[i].dstAddr = 0;
        states[i].pSrc = NULL;
        states[i].szByte = 0;
    }
    sCellStates = states;
    sCellStateCount = numStates;
    sCellRegister = registerFunc;
}

u32 NNS_G2dGetNewCellTransferStateHandle(void)
{
    for (u32 i = 0; i < sCellStateCount; i++) {
        if (sCellStates[i].state == CELL_STATE_FREE) {
            sCellStates[i].state = CELL_STATE_ALLOCATED;
            return i;
        }
    }
    return NNS_G2D_CELLTRANSFER_HANDLE_NONE;
}

void NNS_G2dFreeCellTransferStateHandle(u32 handle)
{
    if (handle < sCellStateCount) {
        sCellStates[handle].state = CELL_STATE_FREE;
        sCellStates[handle].pSrc = NULL;
    }
}

BOOL Arkeon_NNS_G2dRequestCellTransfer(u32 handle, NNS_GFD_DST_TYPE type, u32 dstAddr,
    void *src, u32 size)
{
    if (handle >= sCellStateCount || sCellStates[handle].state == CELL_STATE_FREE) {
        return FALSE;
    }
    NNSG2dCellTransferState *state = &sCellStates[handle];
    state->type = (u32)type;
    state->dstAddr = dstAddr;
    state->pSrc = src;
    state->szByte = size;
    state->state = CELL_STATE_PENDING;
    return TRUE;
}

/* A refused registration (full queue) stays pending and is retried next frame. */
void NNS_G2dUpdateCellTransferStateManager(void)
{
    if (sCellRegister == NULL) {
        return;
    }
    for (u32 i = 0; i < sCellStateCount; i++) {
        NNSG2dCellTransferState *state = &sCellStates[i];
        if (state->state == CELL_STATE_PENDING
            && sCellRegister((NNS_GFD_DST_TYPE)state->type, state->dstAddr, state->pSrc, state->szByte)) {
            state->state = CELL_STATE_ALLOCATED;
        }
    }
}

void Arkeon_NNS_G2dReset(void)
{
    sRejected = 0;
    NNS_G2dInitOamManagerModule();
    sCellStates = NULL;
    sCellStateCount = 0;
    sCellRegister = NULL;
}
