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


/* ---- Nitro G2D binary-resource views ------------------------------------ */

/*
 * NCGR/NCLR store 32-bit relative offsets in their binary blocks. The host
 * uses 64-bit pointers, so the decoded views live in small sidecars keyed by
 * the original allocation. Heap_Free notifies this module before releasing
 * that allocation; the rawData pointers therefore never outlive their source.
 */
typedef struct ArkeonNnsG2dResourceView {
    const void *source;
    u32 kind;
    union {
        NNSG2dCharacterData character;
        NNSG2dPaletteData palette;
    } data;
    struct ArkeonNnsG2dResourceView *next;
} ArkeonNnsG2dResourceView;

typedef struct ArkeonNitroBlockView {
    const u8 *payload;
    size_t payload_size;
} ArkeonNitroBlockView;

enum {
    ARKEON_G2D_VIEW_CHARACTER = 1u,
    ARKEON_G2D_VIEW_PALETTE = 2u,
};

static ArkeonNnsG2dResourceView *sResourceViews;

static u16 g2d_read_u16(const u8 *bytes)
{
    return (u16)((u16)bytes[0] | ((u16)bytes[1] << 8));
}

static u32 g2d_read_u32(const u8 *bytes)
{
    return (u32)bytes[0]
        | ((u32)bytes[1] << 8)
        | ((u32)bytes[2] << 16)
        | ((u32)bytes[3] << 24);
}

static u64 g2d_read_u64(const u8 *bytes)
{
    return (u64)g2d_read_u32(bytes)
        | ((u64)g2d_read_u32(bytes + 4) << 32);
}

/*
 * Validates the common Nitro header and walks its bounded section table.
 * Signatures are compared as stored little-endian bytes ("RAHC", "NRCS",
 * "TTLP"), never as host-endian multi-character integer constants.
 */
static BOOL g2d_find_nitro_block(
    const void *resource,
    const char file_signature[4],
    const char block_signature[4],
    ArkeonNitroBlockView *output)
{
    const u8 *bytes = (const u8 *)resource;
    u32 file_size;
    u16 header_size;
    u16 block_count;
    size_t cursor;
    u32 index;

    if (resource == NULL || output == NULL
        || memcmp(bytes, file_signature, 4u) != 0
        || bytes[4] != 0xFFu || bytes[5] != 0xFEu) {
        return FALSE;
    }

    file_size = g2d_read_u32(bytes + 8u);
    header_size = g2d_read_u16(bytes + 12u);
    block_count = g2d_read_u16(bytes + 14u);
    if (file_size < 16u || file_size > 64u * 1024u * 1024u
        || header_size < 16u || header_size > file_size
        || block_count > 64u) {
        return FALSE;
    }

    cursor = header_size;
    for (index = 0; index < (u32)block_count; index++) {
        u32 block_size;
        size_t end;

        if (cursor > (size_t)file_size
            || (size_t)file_size - cursor < 8u) {
            return FALSE;
        }
        block_size = g2d_read_u32(bytes + cursor + 4u);
        if (block_size < 8u || (size_t)block_size > (size_t)file_size - cursor) {
            return FALSE;
        }
        end = cursor + (size_t)block_size;
        if (memcmp(bytes + cursor, block_signature, 4u) == 0) {
            output->payload = bytes + cursor + 8u;
            output->payload_size = (size_t)block_size - 8u;
            return TRUE;
        }
        cursor = end;
    }
    return FALSE;
}

static int g2d_ensure_heap_free_observer(void)
{
    extern int Arkeon_NNS_G3dEnsureHeapFreeObserver(void);
    return Arkeon_NNS_G3dEnsureHeapFreeObserver();
}

static ArkeonNnsG2dResourceView *g2d_new_resource_view(
    const void *source,
    u32 kind)
{
    ArkeonNnsG2dResourceView *view;

    if (source == NULL || g2d_ensure_heap_free_observer() != 0) {
        return NULL;
    }
    view = (ArkeonNnsG2dResourceView *)calloc(1u, sizeof(*view));
    if (view == NULL) {
        return NULL;
    }
    view->source = source;
    view->kind = kind;
    view->next = sResourceViews;
    sResourceViews = view;
    return view;
}

/*
 * Called by the shared Platinum heap observer. The source allocation remains
 * live until this callback returns, so sidecar pointers can be discarded
 * before the backing resource is released.
 */
void Arkeon_NNS_G2dResourceFreed(void *memory)
{
    ArkeonNnsG2dResourceView **link = &sResourceViews;

    while (*link != NULL) {
        ArkeonNnsG2dResourceView *view = *link;
        if (view->source == memory) {
            *link = view->next;
            free(view);
        } else {
            link = &view->next;
        }
    }
}

BOOL NNS_G2dGetUnpackedBGCharacterData(
    void *resource,
    NNSG2dCharacterData **output)
{
    ArkeonNitroBlockView block;
    ArkeonNnsG2dResourceView *view;
    const u8 *payload;
    u32 data_size;
    u32 data_offset;

    if (output == NULL) {
        return FALSE;
    }
    *output = NULL;
    if (!g2d_find_nitro_block(resource, "RGCN", "RAHC", &block)
        || block.payload_size < 24u) {
        return FALSE;
    }

    payload = block.payload;
    data_size = g2d_read_u32(payload + 16u);
    data_offset = g2d_read_u32(payload + 20u);
    if (data_offset < 24u
        || (size_t)data_offset > block.payload_size
        || (size_t)data_size > block.payload_size - (size_t)data_offset) {
        return FALSE;
    }

    view = g2d_new_resource_view(resource, ARKEON_G2D_VIEW_CHARACTER);
    if (view == NULL) {
        return FALSE;
    }
    view->data.character.pixelFmt = g2d_read_u32(payload + 4u);
    view->data.character.H = (s16)g2d_read_u16(payload);
    view->data.character.W = (s16)g2d_read_u16(payload + 2u);
    view->data.character.mappingType = g2d_read_u32(payload + 8u);
    view->data.character.characterFmt = g2d_read_u32(payload + 12u);
    view->data.character.szByte = data_size;
    view->data.character.pRawData = (void *)(payload + data_offset);
    *output = &view->data.character;
    return TRUE;
}

BOOL NNS_G2dGetUnpackedCharacterData(
    void *resource,
    NNSG2dCharacterData **output)
{
    return NNS_G2dGetUnpackedBGCharacterData(resource, output);
}

BOOL NNS_G2dGetUnpackedScreenData(
    void *resource,
    NNSG2dScreenData **output)
{
    ArkeonNitroBlockView block;
    NNSG2dScreenData *screen;
    u32 data_size;

    if (output == NULL) {
        return FALSE;
    }
    *output = NULL;
    if (!g2d_find_nitro_block(resource, "RCSN", "NRCS", &block)
        || block.payload_size < 12u) {
        return FALSE;
    }

    screen = (NNSG2dScreenData *)(void *)block.payload;
    data_size = g2d_read_u32(block.payload + 8u);
    if (data_size > block.payload_size - 12u) {
        return FALSE;
    }
    screen->screenWidth = g2d_read_u16(block.payload);
    screen->screenHeight = g2d_read_u16(block.payload + 2u);
    screen->colorMode = g2d_read_u16(block.payload + 4u);
    screen->screenFormat = g2d_read_u16(block.payload + 6u);
    screen->szByte = data_size;
    *output = screen;
    return TRUE;
}

BOOL NNS_G2dGetUnpackedPaletteData(
    void *resource,
    NNSG2dPaletteData **output)
{
    ArkeonNitroBlockView block;
    ArkeonNnsG2dResourceView *view;
    const u8 *payload;
    u64 layout;
    u32 declared_size;
    u32 data_offset;
    u32 color_format;
    size_t maximum_palettes;
    size_t colors_per_palette;
    size_t physical_size;
    size_t capacity;
    size_t palette_bytes;

    if (output == NULL) {
        return FALSE;
    }
    *output = NULL;
    if (!g2d_find_nitro_block(resource, "RLCN", "TTLP", &block)
        || block.payload_size < 16u) {
        return FALSE;
    }

    payload = block.payload;
    layout = g2d_read_u64(payload);
    declared_size = g2d_read_u32(payload + 8u);
    data_offset = g2d_read_u32(payload + 12u);
    switch (layout) {
    case UINT64_C(0x000A0004):
        color_format = GX_TEXFMT_PLTT16;
        maximum_palettes = 1u;
        colors_per_palette = 16u;
        break;
    case UINT64_C(0x00000003):
        color_format = GX_TEXFMT_PLTT16;
        maximum_palettes = 16u;
        colors_per_palette = 16u;
        break;
    case UINT64_C(0x00000004):
        color_format = GX_TEXFMT_PLTT256;
        maximum_palettes = 1u;
        colors_per_palette = 256u;
        break;
    case UINT64_C(0x000100000004):
        color_format = GX_TEXFMT_PLTT256;
        maximum_palettes = 16u;
        colors_per_palette = 256u;
        break;
    default:
        return FALSE;
    }

    if (data_offset < 16u || (size_t)data_offset > block.payload_size) {
        return FALSE;
    }
    physical_size = block.payload_size - (size_t)data_offset;
    palette_bytes = colors_per_palette * 2u;
    if (physical_size == 0u || physical_size % palette_bytes != 0u
        || physical_size / palette_bytes > maximum_palettes) {
        return FALSE;
    }
    capacity = maximum_palettes * palette_bytes;
    if ((size_t)declared_size != physical_size
        && (size_t)declared_size != capacity - physical_size) {
        return FALSE;
    }

    view = g2d_new_resource_view(resource, ARKEON_G2D_VIEW_PALETTE);
    if (view == NULL) {
        return FALSE;
    }
    view->data.palette.fmt = color_format;
    view->data.palette.szByte = (u32)physical_size;
    view->data.palette.pRawData = (void *)(payload + data_offset);
    view->data.palette.bExtendedPlt = FALSE;
    *output = &view->data.palette;
    return TRUE;
}

/* Synthetic format probe: validates bounds and pointer relocation for NCGR,
 * NSCR and NCLR without storing game assets in the repository. */
int Arkeon_NNS_G2dUnpackedResourceProbe(void)
{
    u8 ncgr[52] = { 0 };
    u8 nscr[40] = { 0 };
    u8 nclr[72] = { 0 };
    NNSG2dCharacterData *character = NULL;
    NNSG2dScreenData *screen = NULL;
    NNSG2dPaletteData *palette = NULL;

    memcpy(ncgr, "RGCN", 4u);
    ncgr[4] = 0xFFu; ncgr[5] = 0xFEu;
    ncgr[6] = 0x00u; ncgr[7] = 0x01u;
    ncgr[8] = sizeof(ncgr);
    ncgr[12] = 16u; ncgr[14] = 1u;
    memcpy(ncgr + 16u, "RAHC", 4u);
    ncgr[20] = 36u;
    ncgr[24] = 2u; ncgr[26] = 3u;
    ncgr[28] = 3u;
    ncgr[32] = 2u; ncgr[34] = 4u;
    ncgr[40] = 4u; ncgr[44] = 24u;
    ncgr[48] = 0x12u; ncgr[49] = 0x34u;
    ncgr[50] = 0x56u; ncgr[51] = 0x78u;

    memcpy(nscr, "RCSN", 4u);
    nscr[4] = 0xFFu; nscr[5] = 0xFEu;
    nscr[6] = 0x00u; nscr[7] = 0x01u;
    nscr[8] = sizeof(nscr);
    nscr[12] = 16u; nscr[14] = 1u;
    memcpy(nscr + 16u, "NRCS", 4u);
    nscr[20] = 24u;
    nscr[24] = 32u; nscr[26] = 24u;
    nscr[32] = 4u;
    nscr[36] = 0xAAu; nscr[37] = 0xBBu;
    nscr[38] = 0xCCu; nscr[39] = 0xDDu;

    memcpy(nclr, "RLCN", 4u);
    nclr[4] = 0xFFu; nclr[5] = 0xFEu;
    nclr[6] = 0x00u; nclr[7] = 0x01u;
    nclr[8] = sizeof(nclr);
    nclr[12] = 16u; nclr[14] = 1u;
    memcpy(nclr + 16u, "TTLP", 4u);
    nclr[20] = 56u;
    nclr[24] = 4u; nclr[26] = 0x0Au;
    nclr[32] = 32u; nclr[36] = 16u;
    nclr[40] = 0x12u; nclr[41] = 0x34u;

    if (!NNS_G2dGetUnpackedBGCharacterData(ncgr, &character)
        || character == NULL
        || character->H != 2 || character->W != 3
        || character->pixelFmt != GX_TEXFMT_PLTT16
        || character->szByte != 4u
        || memcmp(character->pRawData, ncgr + 48u, 4u) != 0) {
        Arkeon_NNS_G2dResourceFreed(ncgr);
        return 1;
    }
    Arkeon_NNS_G2dResourceFreed(ncgr);

    if (!NNS_G2dGetUnpackedScreenData(nscr, &screen)
        || screen == NULL
        || screen->screenWidth != 32u || screen->screenHeight != 24u
        || screen->szByte != 4u
        || memcmp(screen->rawData, nscr + 36u, 4u) != 0) {
        return 2;
    }

    if (!NNS_G2dGetUnpackedPaletteData(nclr, &palette)
        || palette == NULL
        || palette->fmt != GX_TEXFMT_PLTT16
        || palette->szByte != 32u
        || palette->pRawData != (void *)(nclr + 40u)) {
        Arkeon_NNS_G2dResourceFreed(nclr);
        return 3;
    }
    Arkeon_NNS_G2dResourceFreed(nclr);

    /* Every decoder rejects a truncated block header. */
    ncgr[20] = 7u;
    nscr[20] = 7u;
    nclr[20] = 7u;
    if (NNS_G2dGetUnpackedBGCharacterData(ncgr, &character)
        || NNS_G2dGetUnpackedScreenData(nscr, &screen)
        || NNS_G2dGetUnpackedPaletteData(nclr, &palette)) {
        return 4;
    }
    return 0;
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
    ArkeonNnsG2dResourceView *view = sResourceViews;
    while (view != NULL) {
        ArkeonNnsG2dResourceView *next = view->next;
        free(view);
        view = next;
    }
    sResourceViews = NULL;
    sRejected = 0;
    NNS_G2dInitOamManagerModule();
    sCellStates = NULL;
    sCellStateCount = 0;
    sCellRegister = NULL;
}
