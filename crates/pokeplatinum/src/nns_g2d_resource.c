/*
 * Bounded Nitro G2D binary-resource views (NCGR/NSCR/NCLR).
 *
 * Kept separate from nns_g2d_host.c so resource parsing and lifetime tests
 * do not pull in unrelated GX/OAM renderer bridges.
 */
#include <nitro.h>
#include <nnsys.h>
#include <stdlib.h>
#include <string.h>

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
    view->data.character.H = g2d_read_u16(payload);
    view->data.character.W = g2d_read_u16(payload + 2u);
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


void Arkeon_NNS_G2dResourceReset(void)
{
    ArkeonNnsG2dResourceView *view = sResourceViews;
    while (view != NULL) {
        ArkeonNnsG2dResourceView *next = view->next;
        free(view);
        view = next;
    }
    sResourceViews = NULL;
}
