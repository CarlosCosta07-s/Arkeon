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
static ArkeonGxObjDataCallback sGxObjDataCallback;
static ArkeonGxObjPaletteCallback sGxObjPaletteCallback;
static ArkeonGxOamCallback sGxOamCallback;

void Arkeon_NNS_G2dSetObjTransferCallbacks(
    ArkeonGxObjDataCallback copyData,
    ArkeonGxObjPaletteCallback copyPalette,
    ArkeonGxOamCallback copyOam)
{
    sGxObjDataCallback = copyData;
    sGxObjPaletteCallback = copyPalette;
    sGxOamCallback = copyOam;
}

/*
 * C-side ABI trampolines keep the standalone pokeplatinum unit-test target
 * linkable. The engine installs the session-bound Rust callbacks when an
 * ARM9 GuestMemorySession is bound; without one, requests fail closed.
 */
void Arkeon_GX_CopyOBJData(int engine, u32 offset, const void *source, u32 size)
{
    if (sGxObjDataCallback == NULL) {
        sRejected++;
        return;
    }
    sGxObjDataCallback(engine, offset, source, size);
}

void Arkeon_GX_CopyOBJPalette(int engine, const void *source, u32 offset, u32 size)
{
    if (sGxObjPaletteCallback == NULL) {
        sRejected++;
        return;
    }
    sGxObjPaletteCallback(engine, source, offset, size);
}

void Arkeon_GX_CopyOAM(int engine, const void *source, u32 offset, u32 size)
{
    if (sGxOamCallback == NULL) {
        sRejected++;
        return;
    }
    sGxOamCallback(engine, source, offset, size);
}

#define G2D_RENDERER_MATRIX_STACK_DEPTH 32u
#define G2D_OAM_ATTR0_Y_MASK 0x00FFu
#define G2D_OAM_ATTR0_AFFINE 0x0100u
#define G2D_OAM_ATTR0_DOUBLE 0x0200u
#define G2D_OAM_ATTR0_MODE_MASK 0x0C00u
#define G2D_OAM_ATTR0_MOSAIC 0x1000u
#define G2D_OAM_ATTR1_X_MASK 0x01FFu
#define G2D_OAM_ATTR1_FLIP_H 0x1000u
#define G2D_OAM_ATTR1_FLIP_V 0x2000u
#define G2D_OAM_ATTR2_PRIORITY_MASK 0x0C00u
#define G2D_OAM_ATTR2_PALETTE_MASK 0xF000u

static NNSG2dRendererInstance *sCurrentRenderer;
static MtxFx32 sRendererMatrixStack[G2D_RENDERER_MATRIX_STACK_DEPTH];
static u32 sRendererMatrixDepth;
static u32 sRendererDrawProbeOamCount;
static GXOamAttr sRendererDrawProbeLastOam;

static void g2d_renderer_core_before_cell(
    NNSG2dRndCoreInstance *core,
    const NNSG2dCellData *cell);
static void g2d_renderer_core_after_cell(
    NNSG2dRndCoreInstance *core,
    const NNSG2dCellData *cell);
static void g2d_renderer_core_before_oam(
    NNSG2dRndCoreInstance *core,
    const NNSG2dCellData *cell,
    u16 oam_index);
static void g2d_renderer_core_after_oam(
    NNSG2dRndCoreInstance *core,
    const NNSG2dCellData *cell,
    u16 oam_index);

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
    proxy->vramLocation.baseAddrOfVram[NNS_G2D_VRAM_TYPE_3DMAIN] = NNS_G2D_VRAM_ADDR_NONE;
    proxy->vramLocation.baseAddrOfVram[NNS_G2D_VRAM_TYPE_2DMAIN] = NNS_G2D_VRAM_ADDR_NONE;
    proxy->vramLocation.baseAddrOfVram[NNS_G2D_VRAM_TYPE_2DSUB] = NNS_G2D_VRAM_ADDR_NONE;
    proxy->attr.sizeS = 0u;
    proxy->attr.sizeT = 0u;
    proxy->attr.fmt = GX_TEXFMT_NONE;
    proxy->attr.bExtendedPlt = FALSE;
    proxy->attr.plttUse = 0u;
    proxy->attr.mappingType = GX_OBJVRAMMODE_CHAR_2D;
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
    proxy->attr.sizeS = (u32)data->W * 8u;
    proxy->attr.sizeT = (u32)data->H * 8u;
    proxy->attr.fmt = data->pixelFmt;
    proxy->attr.mappingType = data->mappingType;
    if (((u32)type) & NNS_G2D_VRAM_TYPE_2DMAIN) {
        proxy->vramLocation.baseAddrOfVram[NNS_G2D_VRAM_TYPE_2DMAIN] = baseAddr;
    }
    if (((u32)type) & NNS_G2D_VRAM_TYPE_2DSUB) {
        proxy->vramLocation.baseAddrOfVram[NNS_G2D_VRAM_TYPE_2DSUB] = baseAddr;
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
        return proxy->vramLocation.baseAddrOfVram[NNS_G2D_VRAM_TYPE_2DMAIN];
    }
    if (type == NNS_G2D_VRAM_TYPE_2DSUB) {
        return proxy->vramLocation.baseAddrOfVram[NNS_G2D_VRAM_TYPE_2DSUB];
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
    proxy->vramLocation.baseAddrOfVram[NNS_G2D_VRAM_TYPE_3DMAIN] = NNS_G2D_VRAM_ADDR_NONE;
    proxy->vramLocation.baseAddrOfVram[NNS_G2D_VRAM_TYPE_2DMAIN] = NNS_G2D_VRAM_ADDR_NONE;
    proxy->vramLocation.baseAddrOfVram[NNS_G2D_VRAM_TYPE_2DSUB] = NNS_G2D_VRAM_ADDR_NONE;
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
        proxy->vramLocation.baseAddrOfVram[NNS_G2D_VRAM_TYPE_2DMAIN] = baseAddr;
    }
    if (((u32)type) & NNS_G2D_VRAM_TYPE_2DSUB) {
        GXS_LoadOBJPltt(data->pRawData, baseAddr, data->szByte);
        proxy->vramLocation.baseAddrOfVram[NNS_G2D_VRAM_TYPE_2DSUB] = baseAddr;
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
        proxy->vramLocation.baseAddrOfVram[NNS_G2D_VRAM_TYPE_2DMAIN] = baseAddr;
    }
    if (((u32)type) & NNS_G2D_VRAM_TYPE_2DSUB) {
        proxy->vramLocation.baseAddrOfVram[NNS_G2D_VRAM_TYPE_2DSUB] = baseAddr;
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
        || proxy.vramLocation.baseAddrOfVram[NNS_G2D_VRAM_TYPE_2DMAIN] != 0u
        || proxy.vramLocation.baseAddrOfVram[NNS_G2D_VRAM_TYPE_2DSUB] != 0u) {
        return 1;
    }
    return 0;
}

u32 NNS_G2dGetImagePaletteLocation(const NNSG2dImagePaletteProxy *proxy, NNS_G2D_VRAM_TYPE type)
{
    if (type == NNS_G2D_VRAM_TYPE_2DMAIN) {
        return proxy->vramLocation.baseAddrOfVram[NNS_G2D_VRAM_TYPE_2DMAIN];
    }
    if (type == NNS_G2D_VRAM_TYPE_2DSUB) {
        return proxy->vramLocation.baseAddrOfVram[NNS_G2D_VRAM_TYPE_2DSUB];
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
    surface->pBeforeDrawCellBackFuncCore = g2d_renderer_core_before_cell;
    surface->pAfterDrawCellBackFuncCore = g2d_renderer_core_after_cell;
    surface->pBeforeDrawOamBackFuncCore = g2d_renderer_core_before_oam;
    surface->pAfterDrawOamBackFuncCore = g2d_renderer_core_after_oam;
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

void Arkeon_NNS_G2dResetRendererState(void)
{
    sCurrentRenderer = NULL;
    memset(sRendererMatrixStack, 0, sizeof(sRendererMatrixStack));
    sRendererMatrixDepth = 0u;
    sRendererDrawProbeOamCount = 0u;
    memset(&sRendererDrawProbeLastOam, 0, sizeof(sRendererDrawProbeLastOam));
    sGxObjDataCallback = NULL;
    sGxObjPaletteCallback = NULL;
    sGxOamCallback = NULL;
}

void NNS_G2dSetRendererOverwritePlttNoOffset(NNSG2dRendererInstance *renderer, u16 offset)
{
    if (renderer != NULL) {
        renderer->overwritePlttNoOffset = offset;
    }
}


/* ---- 2D cell draw path -------------------------------------------------- */

static MtxFx32 *g2d_renderer_current_matrix(void)
{
    return &sRendererMatrixStack[sRendererMatrixDepth];
}

static fx32 g2d_renderer_fx_mul(fx32 left, fx32 right)
{
    return (fx32)(((int64_t)left * (int64_t)right) >> FX32_SHIFT);
}

static void g2d_renderer_matrix_identity(MtxFx32 *matrix)
{
    memset(matrix, 0, sizeof(*matrix));
    matrix->_00 = FX32_ONE;
    matrix->_11 = FX32_ONE;
}

static void g2d_renderer_matrix_concat(
    const MtxFx32 *left,
    const MtxFx32 *right,
    MtxFx32 *output)
{
    MtxFx32 result;

    result._00 = g2d_renderer_fx_mul(left->_00, right->_00)
        + g2d_renderer_fx_mul(left->_01, right->_10);
    result._01 = g2d_renderer_fx_mul(left->_00, right->_01)
        + g2d_renderer_fx_mul(left->_01, right->_11);
    result._10 = g2d_renderer_fx_mul(left->_10, right->_00)
        + g2d_renderer_fx_mul(left->_11, right->_10);
    result._11 = g2d_renderer_fx_mul(left->_10, right->_01)
        + g2d_renderer_fx_mul(left->_11, right->_11);
    result._20 = g2d_renderer_fx_mul(left->_20, right->_00)
        + g2d_renderer_fx_mul(left->_21, right->_10) + right->_20;
    result._21 = g2d_renderer_fx_mul(left->_20, right->_01)
        + g2d_renderer_fx_mul(left->_21, right->_11) + right->_21;
    *output = result;
}

static BOOL g2d_renderer_matrix_has_affine(const MtxFx32 *matrix)
{
    return matrix->_00 != FX32_ONE
        || matrix->_01 != 0
        || matrix->_10 != 0
        || matrix->_11 != FX32_ONE;
}

static s32 g2d_renderer_sign_extend_x(u16 attr1)
{
    s32 value = (s32)(attr1 & G2D_OAM_ATTR1_X_MASK);
    return (value & 0x100) != 0 ? value - 0x200 : value;
}

static s32 g2d_renderer_sign_extend_y(u16 attr0)
{
    s32 value = (s32)(attr0 & G2D_OAM_ATTR0_Y_MASK);
    return (value & 0x80) != 0 ? value - 0x100 : value;
}

static void g2d_renderer_set_oam_position(
    GXOamAttr *oam,
    const MtxFx32 *matrix,
    const NNSG2dViewRect *view_rect)
{
    const s32 x = g2d_renderer_sign_extend_x(oam->attr1);
    const s32 y = g2d_renderer_sign_extend_y(oam->attr0);
    const fx32 x_fx = (fx32)(x * FX32_ONE);
    const fx32 y_fx = (fx32)(y * FX32_ONE);
    const fx32 transformed_x =
        g2d_renderer_fx_mul(matrix->_00, x_fx)
        + g2d_renderer_fx_mul(matrix->_01, y_fx) + matrix->_20
        - (view_rect != NULL ? view_rect->posTopLeft.x : 0);
    const fx32 transformed_y =
        g2d_renderer_fx_mul(matrix->_10, x_fx)
        + g2d_renderer_fx_mul(matrix->_11, y_fx) + matrix->_21
        - (view_rect != NULL ? view_rect->posTopLeft.y : 0);
    const s32 out_x = transformed_x / FX32_ONE;
    const s32 out_y = transformed_y / FX32_ONE;

    oam->attr1 = (u16)((oam->attr1 & (u16)~G2D_OAM_ATTR1_X_MASK)
        | ((u16)out_x & G2D_OAM_ATTR1_X_MASK));
    oam->attr0 = (u16)((oam->attr0 & (u16)~G2D_OAM_ATTR0_Y_MASK)
        | ((u16)out_y & G2D_OAM_ATTR0_Y_MASK));
}

static void g2d_renderer_apply_overwrite(
    NNSG2dRendererInstance *renderer,
    GXOamAttr *oam)
{
    if (renderer->pPaletteSwapTbl != NULL) {
        const u16 palette = (u16)((oam->attr2 & G2D_OAM_ATTR2_PALETTE_MASK) >> 12);
        oam->attr2 = (u16)((oam->attr2 & (u16)~G2D_OAM_ATTR2_PALETTE_MASK)
            | ((renderer->pPaletteSwapTbl->paletteIndex[palette] & 0xFu) << 12));
    }

    if ((renderer->overwriteEnableFlag & NNS_G2D_RND_OVERWRITE_PRIORITY) != 0u) {
        oam->attr2 = (u16)((oam->attr2 & (u16)~G2D_OAM_ATTR2_PRIORITY_MASK)
            | ((renderer->overwritePriority & 3u) << 10));
    }
    if ((renderer->overwriteEnableFlag & NNS_G2D_RND_OVERWRITE_PLTTNO) != 0u) {
        oam->attr2 = (u16)((oam->attr2 & (u16)~G2D_OAM_ATTR2_PALETTE_MASK)
            | ((renderer->overwritePlttNo & 0xFu) << 12));
    }
    if ((renderer->overwriteEnableFlag & NNS_G2D_RND_OVERWRITE_PLTTNO_OFFS) != 0u) {
        const u16 palette = (u16)(
            ((oam->attr2 & G2D_OAM_ATTR2_PALETTE_MASK) >> 12)
            + renderer->overwritePlttNoOffset);
        oam->attr2 = (u16)((oam->attr2 & (u16)~G2D_OAM_ATTR2_PALETTE_MASK)
            | ((palette & 0xFu) << 12));
    }
    if ((renderer->overwriteEnableFlag & NNS_G2D_RND_OVERWRITE_MOSAIC) != 0u) {
        if (renderer->overwriteMosaicFlag) {
            oam->attr0 |= G2D_OAM_ATTR0_MOSAIC;
        } else {
            oam->attr0 &= (u16)~G2D_OAM_ATTR0_MOSAIC;
        }
    }
    if ((renderer->overwriteEnableFlag & NNS_G2D_RND_OVERWRITE_OBJMODE) != 0u) {
        oam->attr0 = (u16)((oam->attr0 & (u16)~G2D_OAM_ATTR0_MODE_MASK)
            | (((u16)renderer->overwriteObjMode & 3u) << 10));
    }
}

static void g2d_renderer_core_before_cell(
    NNSG2dRndCoreInstance *core,
    const NNSG2dCellData *cell)
{
    NNSG2dRenderSurface *surface;

    if (core == NULL || sCurrentRenderer == NULL
        || sCurrentRenderer->pCurrentSurface == NULL) {
        if (core != NULL) {
            core->bDrawEnable = FALSE;
        }
        return;
    }
    surface = sCurrentRenderer->pCurrentSurface;
    core->bDrawEnable = TRUE;

    if (surface->pFuncVisibilityCulling != NULL
        && !surface->pFuncVisibilityCulling(
            cell, g2d_renderer_current_matrix(), &surface->viewRect)) {
        core->bDrawEnable = FALSE;
        return;
    }
    if (surface->pBeforeDrawCellBackFunc != NULL) {
        surface->pBeforeDrawCellBackFunc(
            sCurrentRenderer, surface, cell, g2d_renderer_current_matrix());
    }
}

static void g2d_renderer_core_after_cell(
    NNSG2dRndCoreInstance *core,
    const NNSG2dCellData *cell)
{
    NNSG2dRenderSurface *surface;

    (void)core;
    if (sCurrentRenderer == NULL || sCurrentRenderer->pCurrentSurface == NULL) {
        return;
    }
    surface = sCurrentRenderer->pCurrentSurface;
    if (surface->pAfterDrawCellBackFunc != NULL) {
        surface->pAfterDrawCellBackFunc(
            sCurrentRenderer, surface, cell, g2d_renderer_current_matrix());
    }
}

static void g2d_renderer_core_before_oam(
    NNSG2dRndCoreInstance *core,
    const NNSG2dCellData *cell,
    u16 oam_index)
{
    NNSG2dRenderSurface *surface;

    (void)core;
    if (sCurrentRenderer == NULL || sCurrentRenderer->pCurrentSurface == NULL) {
        return;
    }
    surface = sCurrentRenderer->pCurrentSurface;
    g2d_renderer_apply_overwrite(sCurrentRenderer, &sCurrentRenderer->rendererCore.currentOam);
    if (surface->pBeforeDrawOamBackFunc != NULL) {
        surface->pBeforeDrawOamBackFunc(
            sCurrentRenderer, surface, cell, oam_index, g2d_renderer_current_matrix());
    }
}

static void g2d_renderer_core_after_oam(
    NNSG2dRndCoreInstance *core,
    const NNSG2dCellData *cell,
    u16 oam_index)
{
    NNSG2dRenderSurface *surface;

    (void)core;
    if (sCurrentRenderer == NULL || sCurrentRenderer->pCurrentSurface == NULL) {
        return;
    }
    surface = sCurrentRenderer->pCurrentSurface;
    if (surface->pAfterDrawOamBackFunc != NULL) {
        surface->pAfterDrawOamBackFunc(
            sCurrentRenderer, surface, cell, oam_index, g2d_renderer_current_matrix());
    }
}

static void g2d_renderer_draw_cell_to_surface(
    NNSG2dRendererInstance *renderer,
    NNSG2dRenderSurface *surface,
    const NNSG2dCellData *cell,
    u32 transfer_handle)
{
    NNSG2dRndCoreInstance *core = &renderer->rendererCore;
    MtxFx32 *matrix = g2d_renderer_current_matrix();
    BOOL affine;
    u16 i;

    if (!surface->bActive || surface->pFuncOamRegister == NULL
        || (surface->type != NNS_G2D_SURFACETYPE_MAIN2D
            && surface->type != NNS_G2D_SURFACETYPE_SUB2D)) {
        return;
    }

    renderer->pCurrentSurface = surface;
    core->pCurrentTargetSurface = &surface->coreSurface;
    core->pFuncOamRegister = surface->pFuncOamRegister;
    core->pFuncOamAffineRegister = surface->pFuncOamAffineRegister;
    core->pCurrentMxt = matrix;
    core->bDrawEnable = TRUE;
    {
        const u32 mapping = renderer->rendererCore.pImgProxy != NULL
            ? renderer->rendererCore.pImgProxy->attr.mappingType
            : (u32)GX_OBJVRAMMODE_CHAR_2D;
        const u32 size_shift = ((mapping & REG_GX_DISPCNT_EXOBJ_MASK) >> REG_GX_DISPCNT_EXOBJ_SHIFT) + 5u;
        const NNS_G2D_VRAM_TYPE vram_type = (NNS_G2D_VRAM_TYPE)surface->type;
        const u32 image_addr = renderer->rendererCore.pImgProxy != NULL
            ? NNS_G2dGetImageLocation(renderer->rendererCore.pImgProxy, vram_type)
            : NNS_G2D_VRAM_ADDR_NONE;
        core->base2DCharOffset = image_addr == NNS_G2D_VRAM_ADDR_NONE
            ? 0u
            : (image_addr >> size_shift);
    }

    if (surface->pBeforeDrawCellBackFuncCore != NULL) {
        surface->pBeforeDrawCellBackFuncCore(core, cell);
    }
    if (!core->bDrawEnable) {
        if (surface->pAfterDrawCellBackFuncCore != NULL) {
            surface->pAfterDrawCellBackFuncCore(core, cell);
        }
        return;
    }

    /* Only 2D surfaces are dispatched here; a 3D surface must use the GX renderer. */
    if (transfer_handle != NNS_G2D_INVALID_CELL_TRANSFER_STATE_HANDLE) {
        (void)Arkeon_NNS_G2dMarkCellTransferStateDrawn(
            transfer_handle, (NNS_G2D_VRAM_TYPE)surface->type);
    }

    affine = g2d_renderer_matrix_has_affine(matrix)
        && core->affineOverwriteMode != NNS_G2D_RND_AFFINE_OVERWRITE_NONE;

    if (cell->numOAMAttrs != 0u && cell->pOamAttrArray == NULL) {
        sRejected++;
        core->bDrawEnable = FALSE;
    }

    for (i = 0u; i < cell->numOAMAttrs && core->bDrawEnable; i++) {
        GXOamAttr *oam = &core->currentOam;
        u16 affine_index = NNS_G2D_OAM_AFFINE_IDX_NONE;

        *oam = cell->pOamAttrArray[i];
        if (surface->pBeforeDrawOamBackFuncCore != NULL) {
            surface->pBeforeDrawOamBackFuncCore(core, cell, i);
        }
        if (!core->bDrawEnable) {
            continue;
        }

        g2d_renderer_set_oam_position(oam, matrix, &surface->viewRect);
        {
            const u32 char_mask = 0x03FFu;
            const u32 char_number = (u32)oam->attr2 & char_mask;
            const u32 base_offset = core->base2DCharOffset;
            oam->attr2 = (u16)((oam->attr2 & (u16)~char_mask)
                | ((char_number + base_offset) & char_mask));
        }
        if (affine) {
            MtxFx22 m22;
            if (surface->pFuncOamAffineRegister == NULL) {
                sRejected++;
                core->bDrawEnable = FALSE;
                break;
            }
            m22._00 = matrix->_00;
            m22._01 = matrix->_01;
            m22._10 = matrix->_10;
            m22._11 = matrix->_11;
            affine_index = surface->pFuncOamAffineRegister(&m22);
            if (affine_index == NNS_G2D_OAM_AFFINE_IDX_NONE) {
                core->bDrawEnable = FALSE;
                break;
            }
            oam->attr0 = (u16)((oam->attr0 & (u16)~(G2D_OAM_ATTR0_AFFINE | G2D_OAM_ATTR0_DOUBLE))
                | G2D_OAM_ATTR0_AFFINE);
            if (core->affineOverwriteMode == NNS_G2D_RND_AFFINE_OVERWRITE_DOUBLE) {
                oam->attr0 |= G2D_OAM_ATTR0_DOUBLE;
            }
        } else {
            if ((core->flipFlag & NNS_G2D_RENDERERFLIP_H) != 0u) {
                oam->attr1 ^= G2D_OAM_ATTR1_FLIP_H;
            }
            if ((core->flipFlag & NNS_G2D_RENDERERFLIP_V) != 0u) {
                oam->attr1 ^= G2D_OAM_ATTR1_FLIP_V;
            }
        }

        if (!surface->pFuncOamRegister(oam, affine_index,
                affine && core->affineOverwriteMode == NNS_G2D_RND_AFFINE_OVERWRITE_DOUBLE)) {
            core->bDrawEnable = FALSE;
            break;
        }
        if (surface->pAfterDrawOamBackFuncCore != NULL) {
            surface->pAfterDrawOamBackFuncCore(core, cell, i);
        }
    }

    if (surface->pAfterDrawCellBackFuncCore != NULL) {
        surface->pAfterDrawCellBackFuncCore(core, cell);
    }
}

static void g2d_renderer_draw_cell(
    const NNSG2dCellData *cell,
    u32 transfer_handle)
{
    NNSG2dRenderSurface *surface;

    if (sCurrentRenderer == NULL || cell == NULL) {
        sRejected++;
        return;
    }
    for (surface = sCurrentRenderer->pTargetSurfaceList;
         surface != NULL;
         surface = (NNSG2dRenderSurface *)surface->pNextSurface) {
        g2d_renderer_draw_cell_to_surface(
            sCurrentRenderer, surface, cell, transfer_handle);
    }
    sCurrentRenderer->pCurrentSurface = NULL;
    sCurrentRenderer->rendererCore.pCurrentTargetSurface = NULL;
    sCurrentRenderer->rendererCore.pCurrentMxt = NULL;
    sCurrentRenderer->rendererCore.pCurrentMtxCacheFor2D = NULL;
}

const NNSG2dPaletteSwapTable *NNS_G2dGetRendererPaletteTbl(
    NNSG2dRendererInstance *renderer)
{
    return renderer == NULL ? NULL : renderer->pPaletteSwapTbl;
}

void NNS_G2dSetRndCoreAffineOverwriteMode(
    NNSG2dRndCoreInstance *core,
    NNSG2dRendererAffineTypeOverwiteMode mode)
{
    if (core != NULL && (u32)mode <= (u32)NNS_G2D_RND_AFFINE_OVERWRITE_DOUBLE) {
        core->affineOverwriteMode = mode;
    }
}

void NNS_G2dSetRndCoreFlipMode(NNSG2dRndCoreInstance *core, BOOL flipH, BOOL flipV)
{
    if (core == NULL) {
        return;
    }
    if (flipH) {
        core->flipFlag |= NNS_G2D_RENDERERFLIP_H;
    } else {
        core->flipFlag &= ~NNS_G2D_RENDERERFLIP_H;
    }
    if (flipV) {
        core->flipFlag |= NNS_G2D_RENDERERFLIP_V;
    } else {
        core->flipFlag &= ~NNS_G2D_RENDERERFLIP_V;
    }
}

void NNS_G2dBeginRendering(NNSG2dRendererInstance *renderer)
{
    if (renderer == NULL || sCurrentRenderer != NULL) {
        sRejected++;
        return;
    }
    sCurrentRenderer = renderer;
    sRendererMatrixDepth = 0u;
    g2d_renderer_matrix_identity(&sRendererMatrixStack[0]);
    renderer->rendererCore.bDrawEnable = TRUE;
    renderer->rendererCore.pCurrentTargetSurface = NULL;
    renderer->rendererCore.pCurrentMxt = &sRendererMatrixStack[0];
    renderer->pCurrentSurface = NULL;
}

void NNS_G2dBeginRenderingEx(NNSG2dRendererInstance *renderer, u32 opzHint)
{
    if (renderer != NULL) {
        renderer->opzHint = opzHint;
    }
    NNS_G2dBeginRendering(renderer);
}

void NNS_G2dEndRendering(void)
{
    if (sCurrentRenderer == NULL) {
        sRejected++;
        return;
    }
    sCurrentRenderer->pCurrentSurface = NULL;
    sCurrentRenderer->rendererCore.pCurrentTargetSurface = NULL;
    sCurrentRenderer->rendererCore.pCurrentMxt = NULL;
    sCurrentRenderer = NULL;
    sRendererMatrixDepth = 0u;
}

void NNS_G2dPushMtx(void)
{
    if (sCurrentRenderer == NULL) {
        sRejected++;
        return;
    }
    if (sRendererMatrixDepth + 1u >= G2D_RENDERER_MATRIX_STACK_DEPTH) {
        sRejected++;
        return;
    }
    sRendererMatrixStack[sRendererMatrixDepth + 1u] =
        sRendererMatrixStack[sRendererMatrixDepth];
    sRendererMatrixDepth++;
    sCurrentRenderer->rendererCore.pCurrentMxt = g2d_renderer_current_matrix();
}

void NNS_G2dPopMtx(u16 num)
{
    if (sCurrentRenderer == NULL) {
        return;
    }
    while (num != 0u && sRendererMatrixDepth != 0u) {
        sRendererMatrixDepth--;
        num--;
    }
    sCurrentRenderer->rendererCore.pCurrentMxt = g2d_renderer_current_matrix();
}

void NNS_G2dTranslate(fx32 x, fx32 y, fx32 z)
{
    MtxFx32 translation;
    (void)z;
    if (sCurrentRenderer == NULL) {
        sRejected++;
        return;
    }
    g2d_renderer_matrix_identity(&translation);
    translation._20 = x;
    translation._21 = y;
    g2d_renderer_matrix_concat(&translation, g2d_renderer_current_matrix(),
        g2d_renderer_current_matrix());
}

void NNS_G2dScale(fx32 x, fx32 y, fx32 z)
{
    MtxFx32 scale;
    (void)z;
    if (sCurrentRenderer == NULL) {
        sRejected++;
        return;
    }
    g2d_renderer_matrix_identity(&scale);
    scale._00 = x;
    scale._11 = y;
    g2d_renderer_matrix_concat(&scale, g2d_renderer_current_matrix(),
        g2d_renderer_current_matrix());
}

void NNS_G2dRotZ(fx32 sinValue, fx32 cosValue)
{
    MtxFx32 rotation;
    if (sCurrentRenderer == NULL) {
        sRejected++;
        return;
    }
    g2d_renderer_matrix_identity(&rotation);
    rotation._00 = cosValue;
    rotation._01 = sinValue;
    rotation._10 = -sinValue;
    rotation._11 = cosValue;
    g2d_renderer_matrix_concat(&rotation, g2d_renderer_current_matrix(),
        g2d_renderer_current_matrix());
}

void NNS_G2dDrawCell(const NNSG2dCellData *cell)
{
    g2d_renderer_draw_cell(cell, NNS_G2D_INVALID_CELL_TRANSFER_STATE_HANDLE);
}

void NNS_G2dDrawCellAnimation(const NNSG2dCellAnimation *cellAnimation)
{
    if (cellAnimation == NULL || cellAnimation->pCurrentCell == NULL) {
        return;
    }

    if (cellAnimation->srtCtrl.srtData.SRT_EnableFlag != NNS_G2D_AFFINEENABLE_NONE) {
        const NNSG2dSRTData *srt = &cellAnimation->srtCtrl.srtData;
        NNS_G2dPushMtx();
        NNS_G2dTranslate(
            (srt->SRT_EnableFlag & NNS_G2D_AFFINEENABLE_TRANS) != 0u ? srt->trans.x : 0,
            (srt->SRT_EnableFlag & NNS_G2D_AFFINEENABLE_TRANS) != 0u ? srt->trans.y : 0,
            0);
        if ((srt->SRT_EnableFlag & NNS_G2D_AFFINEENABLE_SCALE) != 0u) {
            NNS_G2dScale(srt->scale.x, srt->scale.y, FX32_ONE);
        }
        if ((srt->SRT_EnableFlag & NNS_G2D_AFFINEENABLE_ROTATE) != 0u) {
            NNS_G2dRotZ(FX_SinIdx(srt->rotZ), FX_CosIdx(srt->rotZ));
        }
        g2d_renderer_draw_cell(
            cellAnimation->pCurrentCell, cellAnimation->cellTransferStateHandle);
        NNS_G2dPopMtx(1u);
    } else {
        g2d_renderer_draw_cell(
            cellAnimation->pCurrentCell, cellAnimation->cellTransferStateHandle);
    }
}



static BOOL g2d_renderer_draw_probe_oam_register(
    const GXOamAttr *oam,
    u16 affine_index,
    BOOL double_affine)
{
    if (oam == NULL || affine_index != NNS_G2D_OAM_AFFINE_IDX_NONE || double_affine) {
        return FALSE;
    }
    sRendererDrawProbeLastOam = *oam;
    sRendererDrawProbeOamCount++;
    return TRUE;
}

static BOOL g2d_renderer_draw_probe_cull(
    const NNSG2dCellData *cell,
    const MtxFx32 *matrix,
    const NNSG2dViewRect *view)
{
    (void)cell;
    (void)matrix;
    (void)view;
    return FALSE;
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

    {
        NNSG2dCellData cell;
        GXOamAttr cell_oam[2];
        NNSG2dRenderSurface draw_surface;

        memset(&cell, 0, sizeof(cell));
        memset(cell_oam, 0, sizeof(cell_oam));
        memset(&draw_surface, 0, sizeof(draw_surface));
        cell.numOAMAttrs = 2u;
        cell.pOamAttrArray = cell_oam;
        cell_oam[0].attr0 = 10u;
        cell_oam[0].attr1 = 20u;
        cell_oam[0].attr2 = 0x1234u;
        cell_oam[1].attr0 = 30u;
        cell_oam[1].attr1 = 40u;
        cell_oam[1].attr2 = 0x5678u;

        NNS_G2dInitRenderer(&renderer);
        NNS_G2dInitImageProxy(&image_proxy);
        image_proxy.vramLocation.baseAddrOfVram[NNS_G2D_VRAM_TYPE_2DMAIN] = 0x800u;
        image_proxy.attr.mappingType = 0x00200000u; /* EXOBJ field = 2 */
        NNS_G2dSetRendererImageProxy(&renderer, &image_proxy, NULL);
        NNS_G2dInitRenderSurface(&draw_surface);
        draw_surface.type = NNS_G2D_SURFACETYPE_MAIN2D;
        draw_surface.pFuncOamRegister = g2d_renderer_draw_probe_oam_register;
        sRendererDrawProbeOamCount = 0u;
        sRendererDrawProbeLastOam = cell_oam[0];
        NNS_G2dAddRendererTargetSurface(&renderer, &draw_surface);

        NNS_G2dBeginRendering(&renderer);
        NNS_G2dTranslate(8 * FX32_ONE, 16 * FX32_ONE, 0);
        NNS_G2dDrawCell(&cell);
        NNS_G2dPopMtx(1u);
        NNS_G2dEndRendering();

        if (sRendererDrawProbeOamCount != 2u
            || (sRendererDrawProbeLastOam.attr0 & G2D_OAM_ATTR0_Y_MASK) != 46u
            || (sRendererDrawProbeLastOam.attr1 & G2D_OAM_ATTR1_X_MASK) != 48u
            || sRendererDrawProbeLastOam.attr2 != 0x5688u) {
            return 6;
        }

        /* A culling callback must suppress OAM registration and transfer marking. */
        NNS_G2dInitRenderer(&renderer);
        NNS_G2dInitRenderSurface(&draw_surface);
        draw_surface.type = NNS_G2D_SURFACETYPE_MAIN2D;
        draw_surface.pFuncOamRegister = g2d_renderer_draw_probe_oam_register;
        draw_surface.pFuncVisibilityCulling = g2d_renderer_draw_probe_cull;
        NNS_G2dAddRendererTargetSurface(&renderer, &draw_surface);
        sRendererDrawProbeOamCount = 0u;
        NNS_G2dBeginRendering(&renderer);
        NNS_G2dDrawCell(&cell);
        NNS_G2dEndRendering();
        if (sRendererDrawProbeOamCount != 0u) {
            return 7;
        }

        /* PopMtx(2) must restore the root matrix, not only one stack level. */
        NNS_G2dInitRenderer(&renderer);
        NNS_G2dInitRenderSurface(&draw_surface);
        draw_surface.type = NNS_G2D_SURFACETYPE_MAIN2D;
        draw_surface.pFuncOamRegister = g2d_renderer_draw_probe_oam_register;
        NNS_G2dAddRendererTargetSurface(&renderer, &draw_surface);
        sRendererDrawProbeOamCount = 0u;
        NNS_G2dBeginRendering(&renderer);
        NNS_G2dPushMtx();
        NNS_G2dTranslate(8 * FX32_ONE, 16 * FX32_ONE, 0);
        NNS_G2dPushMtx();
        NNS_G2dScale(2 * FX32_ONE, 2 * FX32_ONE, FX32_ONE);
        NNS_G2dPopMtx(2u);
        NNS_G2dDrawCell(&cell);
        NNS_G2dEndRendering();
        if (sRendererDrawProbeOamCount != 2u
            || (sRendererDrawProbeLastOam.attr0 & G2D_OAM_ATTR0_Y_MASK) != 30u
            || (sRendererDrawProbeLastOam.attr1 & G2D_OAM_ATTR1_X_MASK) != 40u
            || sRendererDrawProbeLastOam.attr2 != 0x5678u) {
            return 8;
        }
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
