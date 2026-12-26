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
        NNSG2dPaletteCompressInfo palette_compress;
        NNSG2dCellDataBank cell_bank;
        NNSG2dAnimBankData animation;
    } data;
    u16 *palette_indices;
    NNSG2dCellData *cell_data;
    GXOamAttr *cell_oam_attrs;
    NNSG2dVramTransferData *cell_vram_transfer;
    NNSG2dCellVramTransferData *cell_transfer_entries;
    NNSG2dAnimSequenceData *animation_sequences;
    NNSG2dAnimFrameData *animation_frames;
    struct ArkeonNnsG2dResourceView *next;
} ArkeonNnsG2dResourceView;

typedef struct ArkeonNitroBlockView {
    const u8 *payload;
    size_t payload_size;
} ArkeonNitroBlockView;

enum {
    ARKEON_G2D_VIEW_CHARACTER = 1u,
    ARKEON_G2D_VIEW_PALETTE = 2u,
    ARKEON_G2D_VIEW_ANIMATION = 3u,
    ARKEON_G2D_VIEW_PALETTE_COMPRESS = 4u,
    ARKEON_G2D_VIEW_CELL_BANK = 5u,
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

static void g2d_write_u16(u8 *bytes, u16 value)
{
    bytes[0] = (u8)(value & 0xFFu);
    bytes[1] = (u8)(value >> 8);
}

static void g2d_write_u32(u8 *bytes, u32 value)
{
    bytes[0] = (u8)(value & 0xFFu);
    bytes[1] = (u8)((value >> 8) & 0xFFu);
    bytes[2] = (u8)((value >> 16) & 0xFFu);
    bytes[3] = (u8)((value >> 24) & 0xFFu);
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
            free(view->palette_indices);
            free(view->cell_data);
            free(view->cell_oam_attrs);
            free(view->cell_vram_transfer);
            free(view->cell_transfer_entries);
            free(view->animation_sequences);
            free(view->animation_frames);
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




/*
 * CEBK cell records are followed by a contiguous OAM-attribute array. Their
 * 32-bit offsets are relative to the bank header or to that OAM array; expose
 * host-native arrays instead of relocating pointers in the original file.
 */
/*
 * NitroSystem's NNS_G2dGetAnimSequenceByIdx. Keep invalid indices and
 * incomplete banks fail-closed; callers may then choose a fallback sequence.
 */
const NNSG2dAnimSequence *NNS_G2dGetAnimSequenceByIdx(
    const NNSG2dAnimBankData *bank,
    u16 index)
{
    if (bank == NULL || bank->pSequenceArrayHead == NULL
        || index >= bank->numSequences) {
        return NULL;
    }
    return &bank->pSequenceArrayHead[index];
}

BOOL NNS_G2dGetUnpackedCellBank(
    void *resource,
    NNSG2dCellDataBank **output)
{
    ArkeonNitroBlockView block;
    ArkeonNnsG2dResourceView *view;
    const u8 *payload;
    u16 num_cells;
    u16 cell_bank_attr;
    u32 cells_offset;
    u32 mapping_mode;
    u32 transfer_offset;
    u32 string_offset;
    u32 extended_offset;
    size_t cell_record_size;
    size_t cell_records_bytes;
    size_t oam_array_offset;
    size_t maximum_oam_end = 0u;
    size_t oam_entry_count = 0u;
    NNSG2dCellData *cells = NULL;
    GXOamAttr *oam_attrs = NULL;
    NNSG2dVramTransferData *transfer = NULL;
    NNSG2dCellVramTransferData *transfer_entries = NULL;
    u32 i;

    if (output == NULL) {
        return FALSE;
    }
    *output = NULL;
    if (!g2d_find_nitro_block(resource, "RECN", "KBEC", &block)
        || block.payload_size < 24u) {
        return FALSE;
    }

    payload = block.payload;
    num_cells = g2d_read_u16(payload);
    cell_bank_attr = g2d_read_u16(payload + 2u);
    cells_offset = g2d_read_u32(payload + 4u);
    mapping_mode = g2d_read_u32(payload + 8u);
    transfer_offset = g2d_read_u32(payload + 12u);
    string_offset = g2d_read_u32(payload + 16u);
    extended_offset = g2d_read_u32(payload + 20u);

    if ((cell_bank_attr & (u16)~NNS_G2D_CELLBK_ATTR_CELLWITHBR) != 0u
        || mapping_mode >= (u32)NNS_G2D_CHARACTERMAPPING_MAX
        || cells_offset < 24u || (cells_offset & 3u) != 0u
        || (size_t)cells_offset > block.payload_size
        || (string_offset != 0u
            && (string_offset < 24u || (size_t)string_offset >= block.payload_size))
        || extended_offset != 0u) {
        /* User extended cell attributes need a separate relocated view. */
        return FALSE;
    }

    cell_record_size = (cell_bank_attr & NNS_G2D_CELLBK_ATTR_CELLWITHBR) != 0u
        ? 16u
        : 8u;
    if ((size_t)num_cells
        > (block.payload_size - (size_t)cells_offset) / cell_record_size) {
        return FALSE;
    }
    cell_records_bytes = (size_t)num_cells * cell_record_size;
    oam_array_offset = (size_t)cells_offset + cell_records_bytes;
    if (oam_array_offset > block.payload_size) {
        return FALSE;
    }

    /*
     * First pass validates each relative OAM range and finds the furthest
     * referenced entry, preserving shared OAM slices without duplicating them.
     */
    for (i = 0u; i < (u32)num_cells; i++) {
        const u8 *cell = payload + cells_offset + (size_t)i * cell_record_size;
        u16 attr_count = g2d_read_u16(cell);
        u32 attr_offset = g2d_read_u32(cell + 4u);
        size_t attr_bytes = (size_t)attr_count
            * sizeof(NNSG2dCellOAMAttrData);
        size_t attr_end;

        if (attr_count != 0u) {
            if ((size_t)attr_offset % sizeof(NNSG2dCellOAMAttrData) != 0u
                || (size_t)attr_offset > block.payload_size - oam_array_offset
                || attr_bytes > block.payload_size - oam_array_offset - (size_t)attr_offset) {
                return FALSE;
            }
            attr_end = (size_t)attr_offset + attr_bytes;
            if (attr_end > maximum_oam_end) {
                maximum_oam_end = attr_end;
            }
        } else if (attr_offset != 0u
            && ((size_t)attr_offset % sizeof(NNSG2dCellOAMAttrData) != 0u
                || (size_t)attr_offset > block.payload_size - oam_array_offset)) {
            return FALSE;
        }
    }
    if (maximum_oam_end % sizeof(NNSG2dCellOAMAttrData) != 0u) {
        return FALSE;
    }
    oam_entry_count = maximum_oam_end / sizeof(NNSG2dCellOAMAttrData);

    if (transfer_offset != 0u) {
        u32 entries_offset;
        size_t entries_absolute;

        if (transfer_offset < 24u
            || (transfer_offset & 3u) != 0u
            || (size_t)transfer_offset > block.payload_size
            || block.payload_size - (size_t)transfer_offset < 8u) {
            return FALSE;
        }
        entries_offset = g2d_read_u32(payload + transfer_offset + 4u);
        if (num_cells != 0u) {
            if (entries_offset < 8u || (entries_offset & 3u) != 0u
                || (size_t)entries_offset > block.payload_size - (size_t)transfer_offset) {
                return FALSE;
            }
            entries_absolute = (size_t)transfer_offset + (size_t)entries_offset;
            if ((size_t)num_cells
                > (block.payload_size - entries_absolute)
                    / sizeof(NNSG2dCellVramTransferData)) {
                return FALSE;
            }
        } else {
            entries_absolute = 0u;
            if (entries_offset != 0u
                && ((size_t)entries_offset > block.payload_size - (size_t)transfer_offset)) {
                return FALSE;
            }
        }
    }

    if (num_cells != 0u) {
        cells = (NNSG2dCellData *)calloc((size_t)num_cells, sizeof(*cells));
        if (cells == NULL) {
            return FALSE;
        }
    }
    if (oam_entry_count != 0u) {
        oam_attrs = (GXOamAttr *)calloc(
            oam_entry_count, sizeof(*oam_attrs));
        if (oam_attrs == NULL) {
            free(cells);
            return FALSE;
        }
    }

    if (transfer_offset != 0u) {
        u32 entries_offset = g2d_read_u32(payload + transfer_offset + 4u);
        transfer = (NNSG2dVramTransferData *)calloc(1u, sizeof(*transfer));
        if (transfer == NULL) {
            free(cells);
            free(oam_attrs);
            return FALSE;
        }
        transfer->szByteMax = g2d_read_u32(payload + transfer_offset);
        if (num_cells != 0u) {
            transfer_entries = (NNSG2dCellVramTransferData *)calloc(
                (size_t)num_cells, sizeof(*transfer_entries));
            if (transfer_entries == NULL) {
                free(cells);
                free(oam_attrs);
                free(transfer);
                return FALSE;
            }
            for (i = 0u; i < (u32)num_cells; i++) {
                const u8 *entry = payload + transfer_offset
                    + entries_offset
                    + (size_t)i * sizeof(NNSG2dCellVramTransferData);
                transfer_entries[i].srcDataOffset = g2d_read_u32(entry);
                transfer_entries[i].szByte = g2d_read_u32(entry + 4u);
            }
        }
        transfer->pCellTransferDataArray = transfer_entries;
    }

    {
        for (i = 0u; i < (u32)num_cells; i++) {
            const u8 *cell = payload + cells_offset + (size_t)i * cell_record_size;
            NNSG2dCellData *host_cell = &cells[i];
            u16 attr_count = g2d_read_u16(cell);
            u16 source_cell_attr = g2d_read_u16(cell + 2u);
            u32 attr_offset = g2d_read_u32(cell + 4u);
            size_t j;

            host_cell->numOAMAttrs = attr_count;
            host_cell->cellAttr =
                (u16)(source_cell_attr & (u16)~NNS_G2D_CELLATTR_HAS_BR);
            if ((cell_bank_attr & NNS_G2D_CELLBK_ATTR_CELLWITHBR) != 0u) {
                host_cell->cellAttr |= NNS_G2D_CELLATTR_HAS_BR;
                host_cell->boundingRect.maxX = (s16)g2d_read_u16(cell + 8u);
                host_cell->boundingRect.maxY = (s16)g2d_read_u16(cell + 10u);
                host_cell->boundingRect.minX = (s16)g2d_read_u16(cell + 12u);
                host_cell->boundingRect.minY = (s16)g2d_read_u16(cell + 14u);
            }
            host_cell->boundingSphereR =
                (s16)((source_cell_attr & 0x3Fu) << 2);
            host_cell->pad16_ = 0;
            host_cell->pOamAttrArray = attr_count == 0u
                ? NULL
                : oam_attrs + (size_t)attr_offset / sizeof(NNSG2dCellOAMAttrData);

            for (j = 0u; j < (size_t)attr_count; j++) {
                const u8 *source_attr = payload + oam_array_offset
                    + (size_t)attr_offset
                    + j * sizeof(NNSG2dCellOAMAttrData);
                GXOamAttr *destination_attr = &oam_attrs[
                    (size_t)attr_offset / sizeof(NNSG2dCellOAMAttrData) + j];
                memset(destination_attr, 0, sizeof(*destination_attr));
                memcpy(destination_attr, source_attr, sizeof(NNSG2dCellOAMAttrData));
            }
        }
    }

    view = g2d_new_resource_view(resource, ARKEON_G2D_VIEW_CELL_BANK);
    if (view == NULL) {
        free(cells);
        free(oam_attrs);
        free(transfer);
        free(transfer_entries);
        return FALSE;
    }

    view->cell_data = cells;
    view->cell_oam_attrs = oam_attrs;
    view->cell_vram_transfer = transfer;
    view->cell_transfer_entries = transfer_entries;
    view->data.cell_bank.numCells = num_cells;
    view->data.cell_bank.cellBankAttr = cell_bank_attr;
    view->data.cell_bank.pCellDataArrayHead = cells;
    view->data.cell_bank.mappingMode = (NNSG2dCharacterDataMappingType)mapping_mode;
    view->data.cell_bank.pVramTransferData = transfer;
    view->data.cell_bank.pStringBank =
        string_offset == 0u ? NULL : (void *)(payload + string_offset);
    view->data.cell_bank.pExtendedData = NULL;
    *output = &view->data.cell_bank;
    return TRUE;
}

/*
 * PCMP is a compact NCLR block: count, reserved word, then a body-relative
 * u32 offset to a u16 destination-palette index table. Keep the table in a
 * host-owned sidecar so callers never interpret the 32-bit file offset as a
 * native pointer.
 */
/*
 * NitroSystem's cell-bank index accessor; host arrays are dense and already
 * relocated by NNS_G2dGetUnpackedCellBank.
 */
const NNSG2dCellData *NNS_G2dGetCellDataByIdx(
    const NNSG2dCellDataBank *bank,
    u16 index)
{
    if (bank == NULL || bank->pCellDataArrayHead == NULL
        || index >= bank->numCells) {
        return NULL;
    }
    return &bank->pCellDataArrayHead[index];
}

BOOL NNS_G2dGetUnpackedPaletteCompressInfo(
    void *resource,
    NNSG2dPaletteCompressInfo **output)
{
    ArkeonNitroBlockView block;
    ArkeonNnsG2dResourceView *view;
    const u8 *payload;
    u16 palette_count;
    u16 pad16;
    u32 table_offset;
    u16 *indices = NULL;
    u32 i;

    if (output == NULL) {
        return FALSE;
    }
    *output = NULL;
    if (!g2d_find_nitro_block(resource, "RLCN", "PMCP", &block)
        || block.payload_size < 8u) {
        return FALSE;
    }

    payload = block.payload;
    palette_count = g2d_read_u16(payload);
    pad16 = g2d_read_u16(payload + 2u);
    table_offset = g2d_read_u32(payload + 4u);
    if (palette_count > 16u) {
        return FALSE;
    }
    if (palette_count != 0u) {
        if (table_offset < 8u || (table_offset & 1u) != 0u
            || (size_t)table_offset > block.payload_size
            || (size_t)palette_count
                > (block.payload_size - (size_t)table_offset) / sizeof(u16)) {
            return FALSE;
        }
        indices = (u16 *)calloc((size_t)palette_count, sizeof(*indices));
        if (indices == NULL) {
            return FALSE;
        }
        for (i = 0u; i < (u32)palette_count; i++) {
            const u16 index = g2d_read_u16(
                payload + table_offset + (size_t)i * sizeof(u16));
            if (index >= 16u) {
                free(indices);
                return FALSE;
            }
            indices[i] = index;
        }
    } else if (table_offset != 0u
        && (table_offset < 8u || (size_t)table_offset > block.payload_size)) {
        return FALSE;
    }

    view = g2d_new_resource_view(resource, ARKEON_G2D_VIEW_PALETTE_COMPRESS);
    if (view == NULL) {
        free(indices);
        return FALSE;
    }
    view->palette_indices = indices;
    view->data.palette_compress.numPalette = palette_count;
    view->data.palette_compress.pad16 = pad16;
    view->data.palette_compress.pPlttIdxTbl = indices;
    *output = &view->data.palette_compress;
    return TRUE;
}

/*
 * NANR/ABNK holds 32-bit offsets into three arrays. The game's C code expects
 * host pointers, so this view owns relocated sequence/frame arrays while
 * borrowing only the frame-property bytes from the loaded resource.
 */
static BOOL g2d_anim_array_valid(
    size_t payload_size,
    u32 offset,
    u32 count,
    size_t stride)
{
    if (count == 0u) {
        return TRUE;
    }
    if (offset < 24u || (offset & 3u) != 0u
        || (size_t)offset > payload_size) {
        return FALSE;
    }
    return (size_t)count <= (payload_size - (size_t)offset) / stride;
}

static BOOL g2d_anim_optional_offset_valid(size_t payload_size, u32 offset)
{
    return offset == 0u
        || (offset >= 24u && (size_t)offset < payload_size);
}

static size_t g2d_anim_element_size(u32 anim_type)
{
    switch (anim_type & 0xFFu) {
    case 0u: return 2u;  /* cell index */
    case 1u: return 16u; /* index + SRT */
    case 2u: return 8u;  /* index + translation */
    default: return 0u;
    }
}

BOOL NNS_G2dGetUnpackedAnimBank(
    void *resource,
    NNSG2dAnimBankData **output)
{
    ArkeonNitroBlockView block;
    ArkeonNnsG2dResourceView *view;
    const u8 *payload;
    u16 sequence_count;
    u16 frame_count;
    u32 sequence_offset;
    u32 frame_offset;
    u32 contents_offset;
    u32 string_offset;
    u32 extended_offset;
    NNSG2dAnimSequenceData *sequences = NULL;
    NNSG2dAnimFrameData *frames = NULL;
    size_t frame_array_bytes;
    u32 i;

    if (output == NULL) {
        return FALSE;
    }
    *output = NULL;
    if (!g2d_find_nitro_block(resource, "RNAN", "KNBA", &block)
        || block.payload_size < 24u) {
        return FALSE;
    }

    payload = block.payload;
    sequence_count = g2d_read_u16(payload);
    frame_count = g2d_read_u16(payload + 2u);
    sequence_offset = g2d_read_u32(payload + 4u);
    frame_offset = g2d_read_u32(payload + 8u);
    contents_offset = g2d_read_u32(payload + 12u);
    string_offset = g2d_read_u32(payload + 16u);
    extended_offset = g2d_read_u32(payload + 20u);

    if (!g2d_anim_array_valid(
            block.payload_size, sequence_offset, sequence_count, 16u)
        || !g2d_anim_array_valid(
            block.payload_size, frame_offset, frame_count, 8u)
        || !g2d_anim_optional_offset_valid(block.payload_size, string_offset)
        || !g2d_anim_optional_offset_valid(block.payload_size, extended_offset)) {
        return FALSE;
    }

    frame_array_bytes = (size_t)frame_count * 8u;
    if (frame_count != 0u
        && (contents_offset < 24u
            || (size_t)contents_offset >= block.payload_size)) {
        return FALSE;
    }
    if (frame_count == 0u && contents_offset != 0u
        && ((size_t)contents_offset > block.payload_size)) {
        return FALSE;
    }

    /*
     * Validate every sequence and every referenced content range before
     * allocating/publishing the host sidecar. The frame array is global;
     * each sequence's frame offset is a byte offset into that array.
     */
    for (i = 0u; i < (u32)sequence_count; i++) {
        const u8 *sequence = payload + sequence_offset + (size_t)i * 16u;
        u16 num_frames = g2d_read_u16(sequence);
        u16 loop_start = g2d_read_u16(sequence + 2u);
        u32 anim_type = g2d_read_u32(sequence + 4u);
        u32 play_mode = g2d_read_u32(sequence + 8u);
        u32 sequence_frames_offset = g2d_read_u32(sequence + 12u);
        size_t element_size = g2d_anim_element_size(anim_type);
        u32 frame_index;

        if (play_mode >= (u32)NNS_G2D_ANIMATIONPLAYMODE_MAX
            || (num_frames == 0u && loop_start != 0u)
            || (num_frames != 0u && loop_start >= num_frames)
            || (num_frames != 0u && element_size == 0u)
            || (sequence_frames_offset & 7u) != 0u) {
            return FALSE;
        }
        if ((size_t)sequence_frames_offset > frame_array_bytes
            || (size_t)num_frames
                > (frame_array_bytes - (size_t)sequence_frames_offset) / 8u) {
            return FALSE;
        }

        for (frame_index = 0u; frame_index < (u32)num_frames; frame_index++) {
            const u8 *frame_entry = payload + frame_offset
                + sequence_frames_offset + (size_t)frame_index * 8u;
            u32 property_offset = g2d_read_u32(frame_entry);
            size_t available;

            if (contents_offset == 0u
                || (size_t)contents_offset > block.payload_size
                || (size_t)property_offset
                    > block.payload_size - (size_t)contents_offset) {
                return FALSE;
            }
            available = block.payload_size
                - (size_t)contents_offset - (size_t)property_offset;
            if (element_size > available
                || ((anim_type & 0xFFu) != 0u && (property_offset & 3u) != 0u)) {
                return FALSE;
            }
        }
    }

    if (sequence_count != 0u) {
        sequences = (NNSG2dAnimSequenceData *)calloc(
            (size_t)sequence_count, sizeof(*sequences));
        if (sequences == NULL) {
            return FALSE;
        }
    }
    if (frame_count != 0u) {
        frames = (NNSG2dAnimFrameData *)calloc(
            (size_t)frame_count, sizeof(*frames));
        if (frames == NULL) {
            free(sequences);
            return FALSE;
        }
    }

    for (i = 0u; i < (u32)frame_count; i++) {
        const u8 *frame_entry = payload + frame_offset + (size_t)i * 8u;
        u32 property_offset = g2d_read_u32(frame_entry);

        frames[i].pContent = (void *)(payload + contents_offset + property_offset);
        frames[i].frames = g2d_read_u16(frame_entry + 4u);
        frames[i].pad16 = g2d_read_u16(frame_entry + 6u);
    }

    for (i = 0u; i < (u32)sequence_count; i++) {
        const u8 *sequence = payload + sequence_offset + (size_t)i * 16u;
        u32 sequence_frames_offset = g2d_read_u32(sequence + 12u);

        sequences[i].numFrames = g2d_read_u16(sequence);
        sequences[i].loopStartFrameIdx = g2d_read_u16(sequence + 2u);
        sequences[i].animType = g2d_read_u32(sequence + 4u);
        sequences[i].playMode =
            (NNSG2dAnimationPlayMode)g2d_read_u32(sequence + 8u);
        sequences[i].pAnmFrameArray = sequences[i].numFrames == 0u
            ? NULL
            : frames + sequence_frames_offset / 8u;
    }

    view = g2d_new_resource_view(resource, ARKEON_G2D_VIEW_ANIMATION);
    if (view == NULL) {
        free(sequences);
        free(frames);
        return FALSE;
    }

    view->animation_sequences = sequences;
    view->animation_frames = frames;
    view->data.animation.numSequences = sequence_count;
    view->data.animation.numTotalFrames = frame_count;
    view->data.animation.pSequenceArrayHead = sequences;
    view->data.animation.pFrameArrayHead = frames;
    view->data.animation.pAnimContents = contents_offset == 0u
        ? NULL
        : (void *)(payload + contents_offset);
    view->data.animation.pStringBank = string_offset == 0u
        ? NULL
        : (void *)(payload + string_offset);
    view->data.animation.pExtendedData = extended_offset == 0u
        ? NULL
        : (void *)(payload + extended_offset);
    *output = &view->data.animation;
    return TRUE;
}


/* ---- Nitro G2D animation controller ------------------------------------ */

static BOOL g2d_anim_sequence_is_valid(const NNSG2dAnimSequence *sequence)
{
    return sequence != NULL
        && sequence->numFrames != 0u
        && sequence->pAnmFrameArray != NULL
        && sequence->loopStartFrameIdx < sequence->numFrames
        && sequence->playMode > NNS_G2D_ANIMATIONPLAYMODE_INVALID
        && sequence->playMode < NNS_G2D_ANIMATIONPLAYMODE_MAX;
}

static u32 g2d_anim_current_index(const NNSG2dAnimController *controller)
{
    u32 i;
    const NNSG2dAnimSequence *sequence;

    if (controller == NULL
        || !g2d_anim_sequence_is_valid(controller->pAnimSequence)
        || controller->pCurrent == NULL) {
        return UINT32_MAX;
    }
    sequence = controller->pAnimSequence;
    for (i = 0u; i < (u32)sequence->numFrames; i++) {
        if (controller->pCurrent == &sequence->pAnmFrameArray[i]) {
            return i;
        }
    }
    return UINT32_MAX;
}

static u32 g2d_anim_play_mode(const NNSG2dAnimController *controller)
{
    if (controller == NULL || controller->pAnimSequence == NULL) {
        return (u32)NNS_G2D_ANIMATIONPLAYMODE_INVALID;
    }
    if (controller->overriddenPlayMode != NNS_G2D_ANIMATIONPLAYMODE_INVALID) {
        return (u32)controller->overriddenPlayMode;
    }
    return (u32)controller->pAnimSequence->playMode;
}

static BOOL g2d_anim_is_looping(const NNSG2dAnimController *controller)
{
    const u32 mode = g2d_anim_play_mode(controller);
    return mode == (u32)NNS_G2D_ANIMATIONPLAYMODE_FORWARD_LOOP
        || mode == (u32)NNS_G2D_ANIMATIONPLAYMODE_REVERSE_LOOP;
}

static BOOL g2d_anim_is_ping_pong(const NNSG2dAnimController *controller)
{
    const u32 mode = g2d_anim_play_mode(controller);
    return mode == (u32)NNS_G2D_ANIMATIONPLAYMODE_REVERSE
        || mode == (u32)NNS_G2D_ANIMATIONPLAYMODE_REVERSE_LOOP;
}

static BOOL g2d_anim_moves_forward(const NNSG2dAnimController *controller)
{
    return ((controller->bReverse != FALSE) != (controller->speed > 0));
}

static fx32 g2d_anim_abs_mul(fx32 left, fx32 right)
{
    int64_t product = (int64_t)left * (int64_t)right;
    int64_t scaled = product >= 0
        ? product / (int64_t)FX32_ONE
        : -((-product + (int64_t)FX32_ONE - 1) / (int64_t)FX32_ONE);

    if (scaled < 0) {
        scaled = -scaled;
    }
    if (scaled > INT32_MAX) {
        return INT32_MAX;
    }
    return (fx32)scaled;
}

static void g2d_anim_reset_position(NNSG2dAnimController *controller)
{
    const NNSG2dAnimSequence *sequence = controller->pAnimSequence;
    const u32 index = g2d_anim_moves_forward(controller)
        ? (u32)sequence->loopStartFrameIdx
        : (u32)sequence->numFrames - 1u;

    controller->pCurrent = &sequence->pAnmFrameArray[index];
    controller->pActiveCurrent = controller->pCurrent;
    controller->currentTime = 0;
}

static void g2d_anim_sequence_edge(NNSG2dAnimController *controller)
{
    const NNSG2dAnimSequence *sequence = controller->pAnimSequence;

    if (controller->callbackFunctor.type == NNS_G2D_ANMCALLBACKTYPE_LAST_FRM
        && controller->callbackFunctor.pFunc != NULL) {
        controller->callbackFunctor.pFunc(
            controller->callbackFunctor.param,
            controller->currentTime);
    }

    if (!g2d_anim_is_looping(controller)) {
        controller->bActive = FALSE;
    } else {
        g2d_anim_reset_position(controller);
    }

    if (controller->pCurrent == NULL) {
        controller->pCurrent = &sequence->pAnmFrameArray[0];
        controller->pActiveCurrent = controller->pCurrent;
    }
}

void NNS_G2dInitAnimCallBackFunctor(NNSG2dAnimCallBackFunctor *functor)
{
    if (functor == NULL) {
        return;
    }
    functor->type = NNS_G2D_ANMCALLBACKTYPE_NONE;
    functor->param = 0u;
    functor->pFunc = NULL;
    functor->frameIdx = 0u;
    functor->pad16_ = 0u;
}

void NNS_G2dInitAnimCtrl(NNSG2dAnimController *controller)
{
    if (controller == NULL) {
        return;
    }
    controller->pCurrent = NULL;
    controller->pActiveCurrent = NULL;
    controller->bReverse = FALSE;
    controller->bActive = TRUE;
    controller->currentTime = 0;
    controller->speed = FX32_ONE;
    controller->overriddenPlayMode = NNS_G2D_ANIMATIONPLAYMODE_INVALID;
    controller->pAnimSequence = NULL;
    NNS_G2dInitAnimCallBackFunctor(&controller->callbackFunctor);
}

void NNS_G2dResetAnimCtrlState(NNSG2dAnimController *controller)
{
    if (controller == NULL || !g2d_anim_sequence_is_valid(controller->pAnimSequence)) {
        if (controller != NULL) {
            controller->pCurrent = NULL;
            controller->pActiveCurrent = NULL;
            controller->currentTime = 0;
            controller->bActive = FALSE;
        }
        return;
    }

    g2d_anim_reset_position(controller);
    /* Zero-duration frames are skipped by TickAnimCtrl without a time step. */
    (void)NNS_G2dTickAnimCtrl(controller, 0);
}

void NNS_G2dBindAnimCtrl(
    NNSG2dAnimController *controller,
    const NNSG2dAnimSequence *sequence)
{
    if (controller == NULL) {
        return;
    }
    if (!g2d_anim_sequence_is_valid(sequence)) {
        controller->pAnimSequence = NULL;
        controller->pCurrent = NULL;
        controller->pActiveCurrent = NULL;
        controller->currentTime = 0;
        controller->bActive = FALSE;
        return;
    }
    controller->pAnimSequence = sequence;
    controller->bActive = TRUE;
    NNS_G2dResetAnimCtrlState(controller);
}

void *NNS_G2dGetAnimCtrlCurrentElement(NNSG2dAnimController *controller)
{
    if (controller == NULL || controller->pActiveCurrent == NULL) {
        return NULL;
    }
    return controller->pActiveCurrent->pContent;
}

u16 NNS_G2dGetAnimCtrlCurrentFrame(const NNSG2dAnimController *controller)
{
    const u32 index = g2d_anim_current_index(controller);
    return index == UINT32_MAX ? 0u : (u16)index;
}

BOOL NNS_G2dSetAnimCtrlCurrentFrame(
    NNSG2dAnimController *controller,
    u16 frame_index)
{
    if (controller == NULL
        || !g2d_anim_sequence_is_valid(controller->pAnimSequence)
        || frame_index >= controller->pAnimSequence->numFrames) {
        return FALSE;
    }

    controller->pCurrent =
        &controller->pAnimSequence->pAnmFrameArray[frame_index];
    if (controller->pCurrent->frames != 0u) {
        controller->pActiveCurrent = controller->pCurrent;
    }
    controller->currentTime = 0;
    return TRUE;
}

BOOL NNSi_G2dIsAnimCtrlLoopAnim(const NNSG2dAnimController *controller)
{
    return g2d_anim_sequence_is_valid(
        controller != NULL ? controller->pAnimSequence : NULL)
        && g2d_anim_is_looping(controller);
}

void NNS_G2dSetAnimCtrlCallBackFunctor(
    NNSG2dAnimController *controller,
    NNSG2dAnmCallbackType type,
    u32 param,
    NNSG2dAnmCallBackPtr callback)
{
    if (controller == NULL) {
        return;
    }
    if (type < NNS_G2D_ANMCALLBACKTYPE_NONE
        || type >= NNS_G2D_ANMCALLBACKTYPE_MAX
        || (type != NNS_G2D_ANMCALLBACKTYPE_NONE && callback == NULL)) {
        NNS_G2dInitAnimCallBackFunctor(&controller->callbackFunctor);
        return;
    }
    controller->callbackFunctor.type = type;
    controller->callbackFunctor.param = param;
    controller->callbackFunctor.pFunc = callback;
    controller->callbackFunctor.frameIdx = 0u;
    controller->callbackFunctor.pad16_ = 0u;
}

void NNS_G2dSetAnimCtrlCallBackFunctorAtAnimFrame(
    NNSG2dAnimController *controller,
    u32 param,
    NNSG2dAnmCallBackPtr callback,
    u16 frame_index)
{
    NNS_G2dSetAnimCtrlCallBackFunctor(
        controller,
        NNS_G2D_ANMCALLBACKTYPE_SPEC_FRM,
        param,
        callback);
    if (controller != NULL && controller->callbackFunctor.pFunc != NULL) {
        controller->callbackFunctor.frameIdx = frame_index;
    }
}

BOOL NNS_G2dTickAnimCtrl(NNSG2dAnimController *controller, fx32 frames)
{
    BOOL changed = FALSE;
    u32 transitions = 0u;
    u32 zero_duration_steps = 0u;
    fx32 delta;

    if (controller == NULL || controller->bActive == FALSE
        || !g2d_anim_sequence_is_valid(controller->pAnimSequence)
        || g2d_anim_current_index(controller) == UINT32_MAX) {
        return FALSE;
    }

    delta = g2d_anim_abs_mul(controller->speed, frames);
    if (delta > INT32_MAX - controller->currentTime) {
        controller->currentTime = INT32_MAX;
    } else {
        controller->currentTime += delta;
    }

    while (controller->bActive != FALSE) {
        const u32 current_index = g2d_anim_current_index(controller);
        const NNSG2dAnimSequence *sequence = controller->pAnimSequence;
        const u32 duration =
            (u32)controller->pCurrent->frames << FX32_SHIFT;
        u32 next_index;

        if (current_index == UINT32_MAX) {
            controller->bActive = FALSE;
            return changed;
        }
        if ((u32)controller->currentTime < duration) {
            break;
        }

        if (duration == 0u) {
            zero_duration_steps++;
            if (zero_duration_steps > (u32)sequence->numFrames * 2u + 2u) {
                /* A fully zero-duration loop has no meaningful time position. */
                controller->bActive = FALSE;
                controller->currentTime = 0;
                return changed;
            }
        } else {
            zero_duration_steps = 0u;
            controller->currentTime -= (fx32)duration;
        }

        changed = TRUE;
        if (g2d_anim_moves_forward(controller)) {
            if (current_index + 1u < (u32)sequence->numFrames) {
                next_index = current_index + 1u;
            } else if (g2d_anim_is_ping_pong(controller)) {
                controller->bReverse = controller->bReverse == FALSE;
                next_index = current_index;
            } else {
                g2d_anim_sequence_edge(controller);
                if (controller->bActive == FALSE) {
                    controller->pCurrent =
                        &sequence->pAnmFrameArray[sequence->numFrames - 1u];
                    controller->pActiveCurrent = controller->pCurrent;
                    return changed;
                }
                next_index = g2d_anim_current_index(controller);
            }
        } else {
            if (current_index > (u32)sequence->loopStartFrameIdx) {
                next_index = current_index - 1u;
            } else if (g2d_anim_is_ping_pong(controller)) {
                controller->bReverse = controller->bReverse == FALSE;
                g2d_anim_sequence_edge(controller);
                if (controller->bActive == FALSE) {
                    controller->pCurrent =
                        &sequence->pAnmFrameArray[sequence->loopStartFrameIdx];
                    controller->pActiveCurrent = controller->pCurrent;
                    return changed;
                }
                next_index = g2d_anim_current_index(controller);
            } else {
                g2d_anim_sequence_edge(controller);
                if (controller->bActive == FALSE) {
                    controller->pCurrent =
                        &sequence->pAnmFrameArray[sequence->loopStartFrameIdx];
                    controller->pActiveCurrent = controller->pCurrent;
                    return changed;
                }
                next_index = g2d_anim_current_index(controller);
            }
        }

        if (next_index == UINT32_MAX || next_index >= (u32)sequence->numFrames) {
            controller->bActive = FALSE;
            return changed;
        }
        controller->pCurrent = &sequence->pAnmFrameArray[next_index];
        if (controller->pCurrent->frames != 0u) {
            controller->pActiveCurrent = controller->pCurrent;
        }

        if (controller->callbackFunctor.type == NNS_G2D_ANMCALLBACKTYPE_EVER_FRM
            || (controller->callbackFunctor.type == NNS_G2D_ANMCALLBACKTYPE_SPEC_FRM
                && controller->callbackFunctor.frameIdx == (u16)next_index)) {
            if (controller->callbackFunctor.pFunc != NULL) {
                controller->callbackFunctor.pFunc(
                    controller->callbackFunctor.param,
                    (fx32)next_index);
            }
        }

        transitions++;
        if (transitions > 65536u) {
            /* Bound pathological host calls with enormous frame deltas. */
            controller->currentTime = 0;
            break;
        }
    }

    return changed;
}

static u32 sAnimCtrlProbeCallbackCount;
static fx32 sAnimCtrlProbeCallbackFrame;

static void g2d_anim_probe_callback(u32 param, fx32 current_frame)
{
    sAnimCtrlProbeCallbackCount += param;
    sAnimCtrlProbeCallbackFrame = current_frame;
}

int Arkeon_NNS_G2dAnimControllerProbe(void)
{
    NNSG2dAnimFrameData frames[3];
    NNSG2dAnimSequence sequence;
    NNSG2dAnimController controller;

    memset(frames, 0, sizeof(frames));
    frames[0].pContent = (void *)(uintptr_t)0x10u;
    frames[1].pContent = (void *)(uintptr_t)0x20u;
    frames[2].pContent = (void *)(uintptr_t)0x30u;
    frames[0].frames = 2u;
    frames[1].frames = 2u;
    frames[2].frames = 2u;

    sequence.numFrames = 3u;
    sequence.loopStartFrameIdx = 1u;
    sequence.animType = 0u;
    sequence.playMode = NNS_G2D_ANIMATIONPLAYMODE_FORWARD_LOOP;
    sequence.pAnmFrameArray = frames;

    NNS_G2dInitAnimCtrl(&controller);
    NNS_G2dBindAnimCtrl(&controller, &sequence);
    if (!controller.bActive || NNS_G2dGetAnimCtrlCurrentFrame(&controller) != 1u
        || NNS_G2dGetAnimCtrlCurrentElement(&controller) != frames[1].pContent) {
        return 1;
    }

    if (NNS_G2dTickAnimCtrl(&controller, FX32_ONE) != FALSE
        || NNS_G2dTickAnimCtrl(&controller, FX32_ONE) != TRUE
        || NNS_G2dGetAnimCtrlCurrentFrame(&controller) != 2u) {
        return 2;
    }

    if (!NNS_G2dSetAnimCtrlCurrentFrame(&controller, 0u)
        || NNS_G2dGetAnimCtrlCurrentFrame(&controller) != 0u
        || NNS_G2dTickAnimCtrl(&controller, 2 * FX32_ONE) != TRUE
        || NNS_G2dGetAnimCtrlCurrentFrame(&controller) != 1u) {
        return 3;
    }

    sequence.playMode = NNS_G2D_ANIMATIONPLAYMODE_REVERSE_LOOP;
    NNS_G2dBindAnimCtrl(&controller, &sequence);
    if (NNS_G2dGetAnimCtrlCurrentFrame(&controller) != 1u) {
        return 4;
    }
    if (!NNS_G2dTickAnimCtrl(&controller, 2 * FX32_ONE)
        || NNS_G2dGetAnimCtrlCurrentFrame(&controller) != 2u
        || !NNS_G2dTickAnimCtrl(&controller, 2 * FX32_ONE)
        || NNS_G2dGetAnimCtrlCurrentFrame(&controller) != 2u
        || !NNS_G2dTickAnimCtrl(&controller, 2 * FX32_ONE)
        || NNS_G2dGetAnimCtrlCurrentFrame(&controller) != 1u) {
        return 5;
    }

    /*
     * Nitro preserves bReverse when binding a new sequence. Reset it here so
     * this case explicitly tests forward one-shot playback after the
     * preceding reverse-loop case, rather than inheriting reverse direction.
     */
    controller.bReverse = FALSE;
    sequence.playMode = NNS_G2D_ANIMATIONPLAYMODE_FORWARD;
    NNS_G2dBindAnimCtrl(&controller, &sequence);
    if (!NNS_G2dSetAnimCtrlCurrentFrame(&controller, 2u)
        || !NNS_G2dTickAnimCtrl(&controller, 2 * FX32_ONE)
        || controller.bActive != FALSE
        || NNS_G2dGetAnimCtrlCurrentFrame(&controller) != 2u) {
        return 6;
    }

    /* Callback and negative-speed paths use the same bounded frame cursor. */
    sequence.playMode = NNS_G2D_ANIMATIONPLAYMODE_FORWARD_LOOP;
    NNS_G2dBindAnimCtrl(&controller, &sequence);
    sAnimCtrlProbeCallbackCount = 0u;
    sAnimCtrlProbeCallbackFrame = -1;
    NNS_G2dSetAnimCtrlCallBackFunctor(
        &controller,
        NNS_G2D_ANMCALLBACKTYPE_EVER_FRM,
        1u,
        g2d_anim_probe_callback);
    if (!NNS_G2dSetAnimCtrlCurrentFrame(&controller, 0u)
        || !NNS_G2dTickAnimCtrl(&controller, 2 * FX32_ONE)
        || sAnimCtrlProbeCallbackCount != 1u
        || sAnimCtrlProbeCallbackFrame != 1) {
        return 7;
    }

    NNS_G2dInitAnimCallBackFunctor(&controller.callbackFunctor);
    controller.speed = -FX32_ONE;
    if (!NNS_G2dSetAnimCtrlCurrentFrame(&controller, 2u)
        || !NNS_G2dTickAnimCtrl(&controller, 2 * FX32_ONE)
        || NNS_G2dGetAnimCtrlCurrentFrame(&controller) != 1u) {
        return 8;
    }

    /* Zero-length frames are skipped without dividing by zero or hanging. */
    controller.speed = FX32_ONE;
    frames[0].frames = 0u;
    if (!NNS_G2dSetAnimCtrlCurrentFrame(&controller, 0u)
        || !NNS_G2dTickAnimCtrl(&controller, 0)
        || NNS_G2dGetAnimCtrlCurrentFrame(&controller) != 1u) {
        return 9;
    }

    sequence.pAnmFrameArray = NULL;
    NNS_G2dBindAnimCtrl(&controller, &sequence);
    if (controller.bActive != FALSE || controller.pCurrent != NULL
        || NNS_G2dTickAnimCtrl(&controller, FX32_ONE) != FALSE) {
        return 10;
    }
    return 0;
}


/* ---- Nitro G2D cell animation bridge ----------------------------------- */

static void g2d_cell_animation_init_srt(NNSG2dCellAnimation *cell_animation)
{
    memset(&cell_animation->srtCtrl.srtData, 0,
        sizeof(cell_animation->srtCtrl.srtData));
    cell_animation->srtCtrl.type = NNS_G2D_SRTCONTROLTYPE_SRT;
    cell_animation->srtCtrl.srtData.scale.x = FX32_ONE;
    cell_animation->srtCtrl.srtData.scale.y = FX32_ONE;
}

static void g2d_cell_animation_apply_current_result(
    NNSG2dCellAnimation *cell_animation)
{
    const NNSG2dAnimSequence *sequence;
    const NNSG2dAnimFrameData *active_frame;
    const void *content;
    u32 element_type;
    u16 cell_index = 0u;

    if (cell_animation == NULL) {
        return;
    }
    g2d_cell_animation_init_srt(cell_animation);

    sequence = cell_animation->animCtrl.pAnimSequence;
    active_frame = cell_animation->animCtrl.pActiveCurrent;
    if (!g2d_anim_sequence_is_valid(sequence)
        || active_frame == NULL
        || active_frame->frames == 0u
        || active_frame->pContent == NULL) {
        cell_animation->pCurrentCell = NULL;
        return;
    }

    content = active_frame->pContent;
    element_type = sequence->animType & 0xFFu;
    if (element_type == 0u) {
        memcpy(&cell_index, content, sizeof(cell_index));
    } else if (element_type == 1u) {
        NNSG2dAnimDataSRT result;
        memcpy(&result, content, sizeof(result));
        cell_index = result.index;
        cell_animation->srtCtrl.srtData.scale.x = result.sx;
        cell_animation->srtCtrl.srtData.scale.y = result.sy;
        cell_animation->srtCtrl.srtData.rotZ = result.rotZ;
        cell_animation->srtCtrl.srtData.trans.x = result.px;
        cell_animation->srtCtrl.srtData.trans.y = result.py;
        cell_animation->srtCtrl.srtData.SRT_EnableFlag =
            NNS_G2D_AFFINEENABLE_SCALE
            | NNS_G2D_AFFINEENABLE_ROTATE
            | NNS_G2D_AFFINEENABLE_TRANS;
    } else if (element_type == 2u) {
        NNSG2dAnimDataT result;
        memcpy(&result, content, sizeof(result));
        cell_index = result.index;
        cell_animation->srtCtrl.srtData.trans.x = result.px;
        cell_animation->srtCtrl.srtData.trans.y = result.py;
        cell_animation->srtCtrl.srtData.SRT_EnableFlag =
            NNS_G2D_AFFINEENABLE_TRANS;
    } else {
        cell_animation->pCurrentCell = NULL;
        return;
    }

    cell_animation->pCurrentCell =
        NNS_G2dGetCellDataByIdx(cell_animation->pCellDataBank, cell_index);

    if (cell_animation->pCurrentCell != NULL
        && cell_animation->cellTransferStateHandle
            != NNS_G2D_INVALID_CELL_TRANSFER_STATE_HANDLE
        && cell_animation->pCellDataBank != NULL
        && cell_animation->pCellDataBank->pVramTransferData != NULL
        && cell_animation->pCellDataBank->pVramTransferData->pCellTransferDataArray != NULL
        && cell_index < cell_animation->pCellDataBank->numCells) {
        const NNSG2dCellVramTransferData *transfer =
            &cell_animation->pCellDataBank->pVramTransferData->pCellTransferDataArray[cell_index];
        NNS_G2dSetCellTransferStateRequested(
            cell_animation->cellTransferStateHandle,
            transfer->srcDataOffset,
            transfer->szByte);
    }
}

void NNS_G2dInitCellAnimation(
    NNSG2dCellAnimation *cell_animation,
    const NNSG2dAnimSequence *sequence,
    const NNSG2dCellDataBank *cell_bank)
{
    if (cell_animation == NULL) {
        return;
    }
    cell_animation->pCellDataBank = cell_bank;
    cell_animation->cellTransferStateHandle =
        NNS_G2D_INVALID_CELL_TRANSFER_STATE_HANDLE;
    cell_animation->pCurrentCell = NULL;
    g2d_cell_animation_init_srt(cell_animation);
    NNS_G2dInitAnimCtrl(&cell_animation->animCtrl);
    NNS_G2dSetCellAnimationSequence(cell_animation, sequence);
}

void NNS_G2dInitCellAnimationVramTransfered(
    NNSG2dCellAnimation *cell_animation,
    const NNSG2dAnimSequence *sequence,
    const NNSG2dCellDataBank *cell_bank,
    u32 transfer_handle,
    u32 dst_addr_3d,
    u32 dst_addr_2d_main,
    u32 dst_addr_2d_sub,
    const void *src_ncgr,
    const void *src_ncbr,
    u32 src_size)
{
    NNSG2dCellTransferState *state;

    if (cell_animation == NULL) {
        return;
    }
    NNS_G2dInitCellAnimation(cell_animation, sequence, cell_bank);
    state = NNSi_G2dGetCellTransferState(transfer_handle);
    if (state == NULL || cell_bank == NULL
        || cell_bank->pVramTransferData == NULL
        || cell_bank->pVramTransferData->pCellTransferDataArray == NULL
        || cell_bank->pVramTransferData->szByteMax == 0u
        || src_size == 0u
        || (dst_addr_3d == NNS_G2D_VRAM_ADDR_NONE
            && dst_addr_2d_main == NNS_G2D_VRAM_ADDR_NONE
            && dst_addr_2d_sub == NNS_G2D_VRAM_ADDR_NONE)
        || (dst_addr_3d != NNS_G2D_VRAM_ADDR_NONE && src_ncbr == NULL)
        || ((dst_addr_2d_main != NNS_G2D_VRAM_ADDR_NONE
                || dst_addr_2d_sub != NNS_G2D_VRAM_ADDR_NONE)
            && src_ncgr == NULL)) {
        Arkeon_NNS_G2dRecordRejected();
        return;
    }

    NNSi_G2dInitCellTransferState(
        transfer_handle,
        dst_addr_3d,
        dst_addr_2d_main,
        dst_addr_2d_sub,
        cell_bank->pVramTransferData->szByteMax,
        src_ncgr,
        src_ncbr,
        src_size);
    cell_animation->cellTransferStateHandle = transfer_handle;
    g2d_cell_animation_apply_current_result(cell_animation);
}

void NNS_G2dSetCellAnimationSequence(
    NNSG2dCellAnimation *cell_animation,
    const NNSG2dAnimSequence *sequence)
{
    if (cell_animation == NULL) {
        return;
    }
    g2d_cell_animation_init_srt(cell_animation);
    cell_animation->pCurrentCell = NULL;
    NNS_G2dBindAnimCtrl(&cell_animation->animCtrl, sequence);
    g2d_cell_animation_apply_current_result(cell_animation);
}

void NNS_G2dTickCellAnimation(NNSG2dCellAnimation *cell_animation, fx32 frames)
{
    if (cell_animation != NULL
        && NNS_G2dTickAnimCtrl(&cell_animation->animCtrl, frames)) {
        g2d_cell_animation_apply_current_result(cell_animation);
    }
}

void NNS_G2dSetCellAnimationCurrentFrame(
    NNSG2dCellAnimation *cell_animation,
    u16 frame_index)
{
    if (cell_animation != NULL
        && NNS_G2dSetAnimCtrlCurrentFrame(&cell_animation->animCtrl, frame_index)) {
        g2d_cell_animation_apply_current_result(cell_animation);
    }
}

void NNS_G2dRestartCellAnimation(NNSG2dCellAnimation *cell_animation)
{
    if (cell_animation == NULL) {
        return;
    }
    NNS_G2dResetAnimCtrlState(&cell_animation->animCtrl);
    if (g2d_anim_sequence_is_valid(cell_animation->animCtrl.pAnimSequence)) {
        cell_animation->animCtrl.bActive = TRUE;
    }
    g2d_cell_animation_apply_current_result(cell_animation);
}

void NNS_G2dSetCellAnimationSpeed(
    NNSG2dCellAnimation *cell_animation,
    fx32 speed)
{
    if (cell_animation != NULL) {
        cell_animation->animCtrl.speed = speed;
    }
}

int Arkeon_NNS_G2dCellAnimationProbe(void)
{
    NNSG2dCellData cells[3];
    NNSG2dCellDataBank bank;
    NNSG2dAnimFrameData index_frames[2];
    NNSG2dAnimSequence index_sequence;
    NNSG2dAnimFrameData srt_frame;
    NNSG2dAnimSequence srt_sequence;
    NNSG2dAnimFrameData translation_frame;
    NNSG2dAnimSequence translation_sequence;
    NNSG2dCellAnimation cell_animation;
    u16 index_values[2] = { 2u, 0u };
    NNSG2dAnimDataSRT srt_value;
    NNSG2dAnimDataT translation_value;

    memset(cells, 0, sizeof(cells));
    memset(&bank, 0, sizeof(bank));
    memset(index_frames, 0, sizeof(index_frames));
    memset(&index_sequence, 0, sizeof(index_sequence));
    memset(&srt_frame, 0, sizeof(srt_frame));
    memset(&srt_sequence, 0, sizeof(srt_sequence));
    memset(&translation_frame, 0, sizeof(translation_frame));
    memset(&translation_sequence, 0, sizeof(translation_sequence));
    memset(&cell_animation, 0, sizeof(cell_animation));

    bank.numCells = 3u;
    bank.pCellDataArrayHead = cells;

    index_frames[0].pContent = index_values;
    index_frames[0].frames = 1u;
    index_frames[1].pContent = index_values + 1;
    index_frames[1].frames = 1u;
    index_sequence.numFrames = 2u;
    index_sequence.loopStartFrameIdx = 0u;
    index_sequence.animType = 0u;
    index_sequence.playMode = NNS_G2D_ANIMATIONPLAYMODE_FORWARD_LOOP;
    index_sequence.pAnmFrameArray = index_frames;

    NNS_G2dInitCellAnimation(&cell_animation, &index_sequence, &bank);
    if (cell_animation.pCurrentCell != &cells[2]
        || cell_animation.cellTransferStateHandle
            != NNS_G2D_INVALID_CELL_TRANSFER_STATE_HANDLE
        || cell_animation.srtCtrl.srtData.scale.x != FX32_ONE
        || cell_animation.srtCtrl.srtData.scale.y != FX32_ONE
        || cell_animation.srtCtrl.srtData.SRT_EnableFlag != NNS_G2D_AFFINEENABLE_NONE) {
        return 1;
    }

    NNS_G2dTickCellAnimation(&cell_animation, FX32_ONE);
    if (cell_animation.pCurrentCell != &cells[0]
        || NNS_G2dGetAnimCtrlCurrentFrame(&cell_animation.animCtrl) != 1u) {
        return 2;
    }

    NNS_G2dSetCellAnimationCurrentFrame(&cell_animation, 0u);
    if (cell_animation.pCurrentCell != &cells[2]) {
        return 3;
    }
    NNS_G2dRestartCellAnimation(&cell_animation);
    if (cell_animation.pCurrentCell != &cells[2]
        || NNS_G2dGetAnimCtrlCurrentFrame(&cell_animation.animCtrl) != 0u) {
        return 4;
    }

    srt_value.index = 1u;
    srt_value.rotZ = 0x1234u;
    srt_value.sx = 2 * FX32_ONE;
    srt_value.sy = FX32_ONE / 2;
    srt_value.px = -12;
    srt_value.py = 34;
    srt_frame.pContent = &srt_value;
    srt_frame.frames = 1u;
    srt_sequence.numFrames = 1u;
    srt_sequence.loopStartFrameIdx = 0u;
    srt_sequence.animType = 1u;
    srt_sequence.playMode = NNS_G2D_ANIMATIONPLAYMODE_FORWARD_LOOP;
    srt_sequence.pAnmFrameArray = &srt_frame;
    NNS_G2dInitCellAnimation(&cell_animation, &srt_sequence, &bank);
    if (cell_animation.pCurrentCell != &cells[1]
        || cell_animation.srtCtrl.srtData.scale.x != 2 * FX32_ONE
        || cell_animation.srtCtrl.srtData.scale.y != FX32_ONE / 2
        || cell_animation.srtCtrl.srtData.rotZ != 0x1234u
        || cell_animation.srtCtrl.srtData.trans.x != -12
        || cell_animation.srtCtrl.srtData.trans.y != 34
        || cell_animation.srtCtrl.srtData.SRT_EnableFlag
            != (NNS_G2D_AFFINEENABLE_SCALE
                | NNS_G2D_AFFINEENABLE_ROTATE
                | NNS_G2D_AFFINEENABLE_TRANS)) {
        return 5;
    }

    translation_value.index = 0u;
    translation_value.pad_ = 0u;
    translation_value.px = -7;
    translation_value.py = 19;
    translation_frame.pContent = &translation_value;
    translation_frame.frames = 1u;
    translation_sequence.numFrames = 1u;
    translation_sequence.loopStartFrameIdx = 0u;
    translation_sequence.animType = 2u;
    translation_sequence.playMode = NNS_G2D_ANIMATIONPLAYMODE_FORWARD_LOOP;
    translation_sequence.pAnmFrameArray = &translation_frame;
    NNS_G2dInitCellAnimation(&cell_animation, &translation_sequence, &bank);
    if (cell_animation.pCurrentCell != &cells[0]
        || cell_animation.srtCtrl.srtData.trans.x != -7
        || cell_animation.srtCtrl.srtData.trans.y != 19
        || cell_animation.srtCtrl.srtData.scale.x != FX32_ONE
        || cell_animation.srtCtrl.srtData.scale.y != FX32_ONE
        || cell_animation.srtCtrl.srtData.SRT_EnableFlag != NNS_G2D_AFFINEENABLE_TRANS) {
        return 6;
    }

    translation_value.index = 0xFFFFu;
    NNS_G2dSetCellAnimationSequence(&cell_animation, &translation_sequence);
    if (cell_animation.pCurrentCell != NULL) {
        return 7;
    }

    NNS_G2dSetCellAnimationSequence(&cell_animation, NULL);
    if (cell_animation.pCurrentCell != NULL
        || cell_animation.animCtrl.bActive != FALSE
        || cell_animation.animCtrl.pCurrent != NULL) {
        return 8;
    }
    NNS_G2dSetCellAnimationSpeed(&cell_animation, -FX32_ONE);
    if (cell_animation.animCtrl.speed != -FX32_ONE) {
        return 9;
    }
    return 0;
}

/* Synthetic format probe: validates bounds and pointer relocation for NCGR,
 * NSCR and NCLR without storing game assets in the repository. */
int Arkeon_NNS_G2dUnpackedResourceProbe(void)
{
    u8 ncgr[52] = { 0 };
    u8 nscr[40] = { 0 };
    u8 nclr[72] = { 0 };
    u8 pcmp[40] = { 0 };
    u8 ncer[124] = { 0 };
    u8 nanr[148] = { 0 };
    NNSG2dCharacterData *character = NULL;
    NNSG2dScreenData *screen = NULL;
    NNSG2dPaletteData *palette = NULL;
    NNSG2dPaletteCompressInfo *compress_info = NULL;
    NNSG2dCellDataBank *cell_bank = NULL;
    NNSG2dAnimBankData *animation = NULL;
    u8 *cell_payload = ncer + 24u;
    u8 *animation_payload = nanr + 24u;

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

    memcpy(pcmp, "RLCN", 4u);
    pcmp[4] = 0xFFu; pcmp[5] = 0xFEu;
    pcmp[6] = 0x00u; pcmp[7] = 0x01u;
    pcmp[8] = (u8)sizeof(pcmp);
    pcmp[12] = 16u; pcmp[14] = 1u;
    memcpy(pcmp + 16u, "PMCP", 4u);
    pcmp[20] = 24u;
    pcmp[24] = 3u;
    pcmp[28] = 8u;
    pcmp[32] = 2u; pcmp[34] = 5u; pcmp[36] = 7u;
    if (!NNS_G2dGetUnpackedPaletteCompressInfo(pcmp, &compress_info)
        || compress_info == NULL
        || compress_info->numPalette != 3u
        || compress_info->pPlttIdxTbl == NULL
        || ((u16 *)compress_info->pPlttIdxTbl)[0] != 2u
        || ((u16 *)compress_info->pPlttIdxTbl)[1] != 5u
        || ((u16 *)compress_info->pPlttIdxTbl)[2] != 7u) {
        Arkeon_NNS_G2dResourceFreed(pcmp);
        return 9;
    }
    Arkeon_NNS_G2dResourceFreed(pcmp);

    /* A palette index offset outside the PCMP block must be rejected. */
    pcmp[28] = 0xF8u;
    pcmp[29] = 0xFFu;
    pcmp[30] = 0xFFu;
    pcmp[31] = 0xFFu;
    if (NNS_G2dGetUnpackedPaletteCompressInfo(pcmp, &compress_info)
        || compress_info != NULL) {
        Arkeon_NNS_G2dResourceFreed(pcmp);
        return 10;
    }
    pcmp[28] = 8u; pcmp[29] = 0u; pcmp[30] = 0u; pcmp[31] = 0u;
    pcmp[20] = 7u;
    if (NNS_G2dGetUnpackedPaletteCompressInfo(pcmp, &compress_info)
        || compress_info != NULL) {
        Arkeon_NNS_G2dResourceFreed(pcmp);
        return 11;
    }

    /* Synthetic NCER: two cells with bounding rectangles and OAM data. */
    memcpy(ncer, "RECN", 4u);
    ncer[4] = 0xFFu; ncer[5] = 0xFEu;
    ncer[6] = 0x00u; ncer[7] = 0x01u;
    g2d_write_u32(ncer + 8u, (u32)sizeof(ncer));
    g2d_write_u16(ncer + 12u, 16u);
    g2d_write_u16(ncer + 14u, 1u);
    memcpy(ncer + 16u, "KBEC", 4u);
    g2d_write_u32(ncer + 20u, (u32)sizeof(ncer) - 16u);

    g2d_write_u16(cell_payload, 2u);
    g2d_write_u16(cell_payload + 2u, NNS_G2D_CELLBK_ATTR_CELLWITHBR);
    g2d_write_u32(cell_payload + 4u, 24u); /* cell records */
    g2d_write_u32(cell_payload + 8u, NNS_G2D_CHARACTERMAPPING_1D_32);
    g2d_write_u32(cell_payload + 12u, 76u); /* VRAM transfer descriptor */
    g2d_write_u32(cell_payload + 16u, 0u); /* no string bank */
    g2d_write_u32(cell_payload + 20u, 0u); /* no extended attributes */

    /* Cell 0 has two OAM entries and a signed bounding rectangle. */
    g2d_write_u16(cell_payload + 24u, 2u);
    g2d_write_u16(cell_payload + 26u, 0x1234u);
    g2d_write_u32(cell_payload + 28u, 0u); /* OAM offset relative to OAM array */
    g2d_write_u16(cell_payload + 32u, 100u);
    g2d_write_u16(cell_payload + 34u, 120u);
    g2d_write_u16(cell_payload + 36u, (u16)-100);
    g2d_write_u16(cell_payload + 38u, (u16)-120);

    /* Cell 1 has one OAM entry. Its OAM offset is 12 bytes. */
    g2d_write_u16(cell_payload + 40u, 1u);
    g2d_write_u16(cell_payload + 42u, 0x5678u);
    g2d_write_u32(cell_payload + 44u, 12u);
    g2d_write_u16(cell_payload + 48u, 20u);
    g2d_write_u16(cell_payload + 50u, 30u);
    g2d_write_u16(cell_payload + 52u, (u16)-20);
    g2d_write_u16(cell_payload + 54u, (u16)-30);

    /* OAM array begins immediately after the two 16-byte cell records. */
    g2d_write_u16(cell_payload + 56u, 0x0101u);
    g2d_write_u16(cell_payload + 58u, 0x0202u);
    g2d_write_u16(cell_payload + 60u, 0x0303u);
    g2d_write_u16(cell_payload + 62u, 0x0404u);
    g2d_write_u16(cell_payload + 64u, 0x0505u);
    g2d_write_u16(cell_payload + 66u, 0x0606u);
    g2d_write_u16(cell_payload + 68u, 0x0707u);
    g2d_write_u16(cell_payload + 70u, 0x0808u);
    g2d_write_u16(cell_payload + 72u, 0x0909u);

    /* The transfer array is relative to its descriptor, with one item/cell. */
    g2d_write_u32(cell_payload + 76u, 64u);
    g2d_write_u32(cell_payload + 80u, 8u);
    g2d_write_u32(cell_payload + 84u, 0x10u);
    g2d_write_u32(cell_payload + 88u, 0x20u);
    g2d_write_u32(cell_payload + 92u, 0x30u);
    g2d_write_u32(cell_payload + 96u, 0x10u);

    if (!NNS_G2dGetUnpackedCellBank(ncer, &cell_bank)
        || cell_bank == NULL
        || cell_bank->numCells != 2u
        || cell_bank->cellBankAttr != NNS_G2D_CELLBK_ATTR_CELLWITHBR
        || cell_bank->mappingMode != NNS_G2D_CHARACTERMAPPING_1D_32
        || cell_bank->pCellDataArrayHead == NULL
        || NNS_G2dGetCellDataByIdx(cell_bank, 0u)
            != &cell_bank->pCellDataArrayHead[0]
        || NNS_G2dGetCellDataByIdx(cell_bank, 1u)
            != &cell_bank->pCellDataArrayHead[1]
        || NNS_G2dGetCellDataByIdx(cell_bank, 2u) != NULL
        || NNS_G2dGetCellDataByIdx(cell_bank, 0xFFFFu) != NULL
        || cell_bank->pVramTransferData == NULL) {
        Arkeon_NNS_G2dResourceFreed(ncer);
        return 12;
    }
    {
        NNSG2dCellData *cells = cell_bank->pCellDataArrayHead;
        NNSG2dCellVramTransferData *transfers =
            cell_bank->pVramTransferData->pCellTransferDataArray;
        if ((cells[0].cellAttr & NNS_G2D_CELLATTR_HAS_BR) == 0u
            || cells[0].numOAMAttrs != 2u
            || cells[0].pOamAttrArray == NULL
            || cells[0].pOamAttrArray[0].attr0 != 0x0101u
            || cells[0].pOamAttrArray[1].attr2 != 0x0606u
            || cells[0].boundingRect.maxX != 100
            || cells[0].boundingRect.minX != -100
            || cells[1].numOAMAttrs != 1u
            || cells[1].pOamAttrArray == NULL
            || cells[1].pOamAttrArray[0].attr1 != 0x0808u
            || cells[1].boundingRect.maxY != 30
            || cells[1].boundingRect.minY != -30
            || cell_bank->pVramTransferData->szByteMax != 64u
            || transfers == NULL
            || transfers[0].srcDataOffset != 0x10u
            || transfers[0].szByte != 0x20u
            || transfers[1].srcDataOffset != 0x30u
            || transfers[1].szByte != 0x10u) {
            Arkeon_NNS_G2dResourceFreed(ncer);
            return 13;
        }
    }
    Arkeon_NNS_G2dResourceFreed(ncer);

    /* Also verify the compact cell layout without bounding rectangles. */
    g2d_write_u16(cell_payload + 2u, 0u);
    g2d_write_u32(cell_payload + 8u, NNS_G2D_CHARACTERMAPPING_2D);
    g2d_write_u32(cell_payload + 12u, 0u);
    g2d_write_u16(cell_payload + 24u, 1u);
    g2d_write_u16(cell_payload + 26u, 0x1111u);
    g2d_write_u32(cell_payload + 28u, 0u);
    g2d_write_u16(cell_payload + 32u, 2u);
    g2d_write_u16(cell_payload + 34u, 0x2222u);
    g2d_write_u32(cell_payload + 36u, 6u);
    g2d_write_u16(cell_payload + 40u, 0x0A0Au);
    g2d_write_u16(cell_payload + 42u, 0x0B0Bu);
    g2d_write_u16(cell_payload + 44u, 0x0C0Cu);
    g2d_write_u16(cell_payload + 46u, 0x0D0Du);
    g2d_write_u16(cell_payload + 48u, 0x0E0Eu);
    g2d_write_u16(cell_payload + 50u, 0x0F0Fu);
    g2d_write_u16(cell_payload + 52u, 0x1010u);
    g2d_write_u16(cell_payload + 54u, 0x1112u);
    g2d_write_u16(cell_payload + 56u, 0x1314u);
    if (!NNS_G2dGetUnpackedCellBank(ncer, &cell_bank)
        || cell_bank == NULL
        || cell_bank->cellBankAttr != 0u
        || cell_bank->mappingMode != NNS_G2D_CHARACTERMAPPING_2D
        || cell_bank->pVramTransferData != NULL
        || (cell_bank->pCellDataArrayHead[0].cellAttr & NNS_G2D_CELLATTR_HAS_BR) != 0u
        || cell_bank->pCellDataArrayHead[0].numOAMAttrs != 1u
        || cell_bank->pCellDataArrayHead[0].cellAttr != 0x1110u
        || cell_bank->pCellDataArrayHead[0].pOamAttrArray[0].attr2 != 0x0C0Cu
        || cell_bank->pCellDataArrayHead[1].numOAMAttrs != 2u
        || cell_bank->pCellDataArrayHead[1].cellAttr != 0x2222u
        || cell_bank->pCellDataArrayHead[1].pOamAttrArray[0].attr0 != 0x0D0Du
        || cell_bank->pCellDataArrayHead[1].pOamAttrArray[1].attr2 != 0x1314u) {
        Arkeon_NNS_G2dResourceFreed(ncer);
        return 17;
    }
    Arkeon_NNS_G2dResourceFreed(ncer);

    /* A cell-array offset outside CEBK must not produce a partial view. */
    g2d_write_u32(cell_payload + 4u, 0xFFFFFFFCu);
    if (NNS_G2dGetUnpackedCellBank(ncer, &cell_bank) || cell_bank != NULL) {
        Arkeon_NNS_G2dResourceFreed(ncer);
        return 14;
    }
    g2d_write_u32(cell_payload + 4u, 24u);
    /* A malformed OAM-relative offset is rejected before sidecar allocation. */
    g2d_write_u32(cell_payload + 28u, 0xFFFFFFFCu);
    if (NNS_G2dGetUnpackedCellBank(ncer, &cell_bank) || cell_bank != NULL) {
        Arkeon_NNS_G2dResourceFreed(ncer);
        return 15;
    }
    g2d_write_u32(cell_payload + 28u, 0u);
    /* Block truncation is rejected even though the outer file header is intact. */
    g2d_write_u32(ncer + 20u, 7u);
    if (NNS_G2dGetUnpackedCellBank(ncer, &cell_bank) || cell_bank != NULL) {
        Arkeon_NNS_G2dResourceFreed(ncer);
        return 16;
    }

    /* Every decoder rejects a truncated block header. */
    ncgr[20] = 7u;
    nscr[20] = 7u;
    nclr[20] = 7u;
    if (NNS_G2dGetUnpackedBGCharacterData(ncgr, &character)
        || NNS_G2dGetUnpackedScreenData(nscr, &screen)
        || NNS_G2dGetUnpackedPaletteData(nclr, &palette)) {
        return 4;
    }

    /* Three sequences exercise index, SRT and translation payload pointers. */
    memcpy(nanr, "RNAN", 4u);
    nanr[4] = 0xFFu; nanr[5] = 0xFEu;
    nanr[6] = 0x00u; nanr[7] = 0x01u;
    nanr[8] = (u8)sizeof(nanr);
    nanr[12] = 16u; nanr[14] = 1u;
    memcpy(nanr + 16u, "KNBA", 4u);
    nanr[20] = (u8)(sizeof(nanr) - 16u);
    animation_payload[0] = 3u;  /* sequences */
    animation_payload[2] = 3u;  /* global frame entries */
    animation_payload[4] = 24u; /* sequence array */
    animation_payload[8] = 72u; /* frame array */
    animation_payload[12] = 96u;/* animation contents */

    /* sequence 0: one index frame at frame-array byte offset 0 */
    animation_payload[24] = 1u;
    animation_payload[28] = 0u;
    animation_payload[32] = 1u;
    animation_payload[36] = 0u;
    /* sequence 1: one SRT frame at frame-array byte offset 8 */
    animation_payload[40] = 1u;
    animation_payload[44] = 1u;
    animation_payload[48] = 1u;
    animation_payload[52] = 8u;
    /* sequence 2: one translation frame at frame-array byte offset 16 */
    animation_payload[56] = 1u;
    animation_payload[60] = 2u;
    animation_payload[64] = 1u;
    animation_payload[68] = 16u;

    /* Global frame records: data offset, duration, sentinel/padding. */
    animation_payload[72] = 0u;
    animation_payload[76] = 3u;
    animation_payload[80] = 4u;
    animation_payload[84] = 5u;
    animation_payload[88] = 20u;
    animation_payload[92] = 7u;

    /* Contents: INDEX(2), alignment pad(2), SRT(16), T(8). */
    animation_payload[96] = 0x2Au;
    animation_payload[100] = 0x05u;
    animation_payload[102] = 0x34u;
    animation_payload[103] = 0x12u;
    animation_payload[116] = 0x07u;
    animation_payload[120] = 0xFCu;
    animation_payload[121] = 0xFFu;
    animation_payload[122] = 0x05u;

    if (!NNS_G2dGetUnpackedAnimBank(nanr, &animation)
        || animation == NULL
        || animation->numSequences != 3u
        || animation->numTotalFrames != 3u
        || animation->pSequenceArrayHead == NULL
        || animation->pFrameArrayHead == NULL
        || animation->pAnimContents != (void *)(animation_payload + 96u)
        || animation->pSequenceArrayHead[0].animType != 0u
        || animation->pSequenceArrayHead[1].animType != 1u
        || animation->pSequenceArrayHead[2].animType != 2u
        || NNS_G2dGetAnimSequenceByIdx(animation, 0u)
            != &animation->pSequenceArrayHead[0]
        || NNS_G2dGetAnimSequenceByIdx(animation, 2u)
            != &animation->pSequenceArrayHead[2]
        || NNS_G2dGetAnimSequenceByIdx(animation, 3u) != NULL
        || NNS_G2dGetAnimSequenceByIdx(animation, 0xFFFFu) != NULL
        || animation->pSequenceArrayHead[1].pAnmFrameArray
            != &animation->pFrameArrayHead[1]
        || animation->pSequenceArrayHead[2].pAnmFrameArray
            != &animation->pFrameArrayHead[2]
        || animation->pFrameArrayHead[0].frames != 3u
        || animation->pFrameArrayHead[1].frames != 5u
        || animation->pFrameArrayHead[2].frames != 7u
        || animation->pFrameArrayHead[0].pContent != (void *)(animation_payload + 96u)
        || animation->pFrameArrayHead[1].pContent != (void *)(animation_payload + 100u)
        || animation->pFrameArrayHead[2].pContent != (void *)(animation_payload + 116u)) {
        Arkeon_NNS_G2dResourceFreed(nanr);
        return 5;
    }
    Arkeon_NNS_G2dResourceFreed(nanr);

    /* Bad sequence offsets and truncated blocks must fail without sidecars. */
    animation_payload[4] = 0xF0u;
    animation_payload[5] = 0xFFu;
    animation_payload[6] = 0xFFu;
    animation_payload[7] = 0xFFu;
    if (NNS_G2dGetUnpackedAnimBank(nanr, &animation) || animation != NULL) {
        Arkeon_NNS_G2dResourceFreed(nanr);
        return 6;
    }
    animation_payload[4] = 24u;
    animation_payload[5] = 0u;
    animation_payload[6] = 0u;
    animation_payload[7] = 0u;
    nanr[20] = 7u;
    if (NNS_G2dGetUnpackedAnimBank(nanr, &animation) || animation != NULL) {
        Arkeon_NNS_G2dResourceFreed(nanr);
        return 7;
    }
    animation_payload[4] = 24u;
    animation_payload[5] = 0u;
    animation_payload[6] = 0u;
    animation_payload[7] = 0u;
    animation_payload[72] = 0xFCu;
    animation_payload[73] = 0xFFu;
    animation_payload[74] = 0xFFu;
    animation_payload[75] = 0xFFu;
    nanr[20] = (u8)(sizeof(nanr) - 16u);
    if (NNS_G2dGetUnpackedAnimBank(nanr, &animation) || animation != NULL) {
        Arkeon_NNS_G2dResourceFreed(nanr);
        return 8;
    }
    return 0;
}


void Arkeon_NNS_G2dResourceReset(void)
{
    ArkeonNnsG2dResourceView *view = sResourceViews;
    while (view != NULL) {
        ArkeonNnsG2dResourceView *next = view->next;
        free(view->palette_indices);
        free(view->cell_data);
        free(view->cell_oam_attrs);
        free(view->cell_vram_transfer);
        free(view->cell_transfer_entries);
        free(view->animation_sequences);
        free(view->animation_frames);
        free(view);
        view = next;
    }
    sResourceViews = NULL;
}
