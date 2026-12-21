/*
 * Host implementation of the one-model-per-resource NNS G3D path used by
 * Platinum's Easy3D helpers. Resource blocks remain in their original Nitro
 * heap allocation; Eidos owns a private decoded copy and the GX spans used by
 * SendDL. The sidecar is released by the shared Heap_Free observer.
 */
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include <nitro.h>
#include <nnsys.h>
#include <arkeon_eidos_model_api.h>

#define ARKEON_NNS_MODEL_MAGIC 0x4D334E41u
#define ARKEON_NNS_MODEL_FLAG_GLOBAL_DIFFUSE (1u << 0)
#define ARKEON_NNS_MODEL_FLAG_GLOBAL_AMBIENT (1u << 1)
#define ARKEON_NNS_MODEL_FLAG_GLOBAL_SPECULAR (1u << 2)
#define ARKEON_NNS_MODEL_FLAG_GLOBAL_EMISSION (1u << 3)
#define ARKEON_NNS_MODEL_FLAG_GLOBAL_LIGHT_ENABLE (1u << 4)
#define ARKEON_NNS_MODEL_FLAG_MODEL_ALPHA (1u << 5)
#define ARKEON_NNS_MODEL_FLAG_MODEL_POLYGON_ID (1u << 6)

static u16 read_nitro_u16(const u8 *bytes);
static u32 read_nitro_u32(const u8 *bytes);

typedef struct ArkeonNnsG3dResource {
    const NNSG3dResFileHeader *resource;
    const NNSG3dResMdlSet *model_set;
    const u8 *mdl0;
    void *eidos_model;
    u32 mdl0_size;
    u32 model_count;
    NNSG3dResMdl *model;
    struct ArkeonNnsG3dResource *next;
} ArkeonNnsG3dResource;

static int nns_send_material_state_by_index(
    ArkeonNnsG3dResource *resource,
    u32 material_index);
static int nns_modify_model_material_flag(
    NNSG3dResMdl *model,
    u32 flag,
    BOOL is_on);
static int nns_push_material_texture_matrix(
    NNSG3dRenderObj *render_object,
    ArkeonNnsG3dResource *resource,
    u32 material_index);
static void nns_pop_material_texture_matrix(void);
static int nns_modify_model_polygon_attr_mask(
    NNSG3dResMdl *model,
    u32 mask,
    BOOL is_on);

extern int Arkeon_NNS_G3dGlbGetLightingState(
    fx16 light_vectors[12],
    u16 light_colors[4],
    u16 material_colors[4],
    u32 material_flags[2],
    s32 polygon_state[6],
    u32 *generation);

extern int Arkeon_NNS_G3dGlbGetBaseState(
    fx32 base_rotation[9],
    fx32 base_translation[3],
    fx32 base_scale[3]);

extern int Arkeon_NNS_G3dGlbGetState(
    fx32 view_matrix[16],
    fx32 projection_matrix[16],
    fx32 camera_position[3],
    fx32 camera_up[3],
    fx32 camera_target[3],
    u32 *projection_kind,
    u32 *generation);

static ArkeonNnsG3dResource *sArkeonNnsG3dResources;
static u32 sArkeonNnsG3dModelFailures;
static u32 sArkeonNnsG3dTextureFailures;

extern void Arkeon_NNS_G3dApplyJointAnimations(NNSG3dRenderObj *renderObject);
extern void Arkeon_NNS_G3dRenderObjReset(NNSG3dRenderObj *renderObject);
extern void Arkeon_NNS_G3dAnimationsResourceFreed(void *memory);
extern void Arkeon_NNS_G3dAnimationsModelFreed(NNSG3dResMdl *model);
extern void Arkeon_NNS_G3dAnimationsReset(void);

typedef int (*ArkeonNnsG3dTextureRangeCallback)(u32 offset, u32 length);
typedef int (*ArkeonNnsG3dTextureWriteCallback)(
    u32 offset,
    const void *source,
    u32 length);

static ArkeonNnsG3dTextureRangeCallback sTextureRangeCallback;
static ArkeonNnsG3dTextureWriteCallback sTextureWriteCallback;
static ArkeonNnsG3dTextureRangeCallback sPaletteRangeCallback;
static ArkeonNnsG3dTextureWriteCallback sPaletteWriteCallback;

typedef u32 (*ArkeonNnsGfdAllocCallback)(u32 size, u32 mode, u32 options);
typedef int (*ArkeonNnsGfdFreeCallback)(u32 key);
typedef int (*ArkeonNnsGfdConfigureCallback)(u32 textureBytes, u32 paletteBytes);

static ArkeonNnsGfdAllocCallback sGfdAllocTextureCallback;
static ArkeonNnsGfdFreeCallback sGfdFreeTextureCallback;
static ArkeonNnsGfdAllocCallback sGfdAllocPaletteCallback;
static ArkeonNnsGfdFreeCallback sGfdFreePaletteCallback;
static ArkeonNnsGfdConfigureCallback sGfdConfigureVramLimitsCallback;

/*
 * The C model adapter is also linked by the standalone pokeplatinum test
 * crate. It must not depend directly on Rust symbols owned by engine, because
 * that would create an unresolved cross-crate edge on Windows. The engine
 * installs these stable callbacks when an ARM9 session binding is created.
 */
void Arkeon_NNS_G3dSetTextureVramCallbacks(
    ArkeonNnsG3dTextureRangeCallback textureRange,
    ArkeonNnsG3dTextureWriteCallback textureWrite,
    ArkeonNnsG3dTextureRangeCallback paletteRange,
    ArkeonNnsG3dTextureWriteCallback paletteWrite)
{
    sTextureRangeCallback = textureRange;
    sTextureWriteCallback = textureWrite;
    sPaletteRangeCallback = paletteRange;
    sPaletteWriteCallback = paletteWrite;
}

/*
 * The allocator callbacks are process-stable bridges. Their target allocator
 * state lives in the active GuestMemorySession, not in these C globals.
 */
void Arkeon_NNS_GfdSetCallbacks(
    ArkeonNnsGfdAllocCallback allocTexture,
    ArkeonNnsGfdFreeCallback freeTexture,
    ArkeonNnsGfdAllocCallback allocPalette,
    ArkeonNnsGfdFreeCallback freePalette,
    ArkeonNnsGfdConfigureCallback configureVramLimits)
{
    sGfdAllocTextureCallback = allocTexture;
    sGfdFreeTextureCallback = freeTexture;
    sGfdAllocPaletteCallback = allocPalette;
    sGfdFreePaletteCallback = freePalette;
    sGfdConfigureVramLimitsCallback = configureVramLimits;
}

int Arkeon_NNS_GfdConfigureVramLimits(u32 textureBytes, u32 paletteBytes)
{
    if (sGfdConfigureVramLimitsCallback == NULL) {
        return 0;
    }
    return sGfdConfigureVramLimitsCallback(textureBytes, paletteBytes);
}

NNSGfdTexKey NNS_GfdAllocTexVram(u32 sizeBytes, BOOL compressed4x4, u32 options)
{
    if (sGfdAllocTextureCallback == NULL) {
        return NNS_GFD_ALLOC_ERROR_TEXKEY;
    }
    return sGfdAllocTextureCallback(sizeBytes, compressed4x4 != FALSE, options);
}

u32 NNS_GfdFreeTexVram(NNSGfdTexKey key)
{
    if (key == NNS_GFD_ALLOC_ERROR_TEXKEY || sGfdFreeTextureCallback == NULL) {
        return 1u;
    }
    return sGfdFreeTextureCallback(key) != 0 ? 0u : 1u;
}

NNSGfdPlttKey NNS_GfdAllocPlttVram(u32 sizeBytes, BOOL fourColour, u32 options)
{
    if (sGfdAllocPaletteCallback == NULL) {
        return NNS_GFD_ALLOC_ERROR_PLTTKEY;
    }
    return sGfdAllocPaletteCallback(sizeBytes, fourColour != FALSE, options);
}

int NNS_GfdFreePlttVram(NNSGfdPlttKey key)
{
    if (key == NNS_GFD_ALLOC_ERROR_PLTTKEY || sGfdFreePaletteCallback == NULL) {
        return 1;
    }
    return sGfdFreePaletteCallback(key) != 0 ? 0 : 1;
}

u32 NNS_GfdGetTexKeyAddr(NNSGfdTexKey key)
{
    return (key << 16) >> 13;
}

u32 NNS_GfdGetPlttKeyAddr(NNSGfdPlttKey key)
{
    return (key & 0xFFFFu) << 3;
}

static void record_model_failure(void)
{
    if (sArkeonNnsG3dModelFailures != UINT32_MAX) {
        sArkeonNnsG3dModelFailures++;
    }
}

static ArkeonNnsG3dResource *find_resource_by_header(
    const NNSG3dResFileHeader *header)
{
    ArkeonNnsG3dResource *resource;
    for (resource = sArkeonNnsG3dResources; resource != NULL;
         resource = resource->next) {
        if (resource->resource == header) {
            return resource;
        }
    }
    return NULL;
}

static ArkeonNnsG3dResource *find_resource_by_model_set(
    const NNSG3dResMdlSet *model_set)
{
    ArkeonNnsG3dResource *resource;
    for (resource = sArkeonNnsG3dResources; resource != NULL;
         resource = resource->next) {
        if (resource->model_set == model_set) {
            return resource;
        }
    }
    return NULL;
}

/*
 * Model handles may already have been freed when a caller presents a stale
 * pointer. Compare addresses against the live registry before dereferencing.
 */
static ArkeonNnsG3dResource *find_resource_by_model(const NNSG3dResMdl *model)
{
    ArkeonNnsG3dResource *resource;
    for (resource = sArkeonNnsG3dResources; resource != NULL;
         resource = resource->next) {
        if (resource->model == model) {
            return resource;
        }
    }
    return NULL;
}

/* Borrowed model handle used by the Rust NSBCA adapter. */
void *Arkeon_NNS_G3dGetEidosModelHandle(NNSG3dResMdl *model)
{
    ArkeonNnsG3dResource *resource = find_resource_by_model(model);
    return resource != NULL ? resource->eidos_model : NULL;
}

static int ensure_heap_free_observer(void)
{
    extern int Arkeon_NNS_G3dEnsureHeapFreeObserver(void);
    if (Arkeon_NNS_G3dEnsureHeapFreeObserver() != 0) {
        record_model_failure();
        return -1;
    }
    return 0;
}

/*
 * NNS_G3dGetMdlSet returns the actual MDL0 block in the caller's resource.
 * This preserves the original dictionary fields read by game_opening.
 */
NNSG3dResMdlSet *NNS_G3dGetMdlSet(const NNSG3dResFileHeader *header)
{
    ArkeonNnsG3dResource *resource;
    u32 mdl0_offset = 0;
    u32 mdl0_size = 0;
    u32 model_count = 0;
    u32 file_size;

    if (header == NULL || ensure_heap_free_observer() != 0) {
        record_model_failure();
        return NULL;
    }
    resource = find_resource_by_header(header);
    if (resource != NULL) {
        return (NNSG3dResMdlSet *)resource->model_set;
    }

    file_size = header->fileSize;
    if (file_size <= sizeof(NNSG3dResFileHeader)
        || file_size > 64u * 1024u * 1024u) {
        record_model_failure();
        return NULL;
    }

    resource = (ArkeonNnsG3dResource *)calloc(1, sizeof(*resource));
    if (resource == NULL) {
        record_model_failure();
        return NULL;
    }
    resource->eidos_model =
        arkeon_eidos_model_open_bytes((const u8 *)header, file_size);
    if (resource->eidos_model == NULL
        || arkeon_eidos_model_resource_info(
            resource->eidos_model, &mdl0_offset, &mdl0_size, &model_count) != 0
        || model_count == 0u
        || mdl0_offset > file_size
        || mdl0_size > file_size - mdl0_offset
        || mdl0_size < sizeof(NNSG3dResDataBlockHeader) + sizeof(NNSG3dResDict)) {
        if (resource->eidos_model != NULL) {
            arkeon_eidos_model_close(resource->eidos_model);
        }
        free(resource);
        record_model_failure();
        return NULL;
    }

    resource->resource = header;
    resource->mdl0 = (const u8 *)header + mdl0_offset;
    resource->model_set = (const NNSG3dResMdlSet *)resource->mdl0;
    resource->mdl0_size = mdl0_size;
    resource->model_count = model_count;
    resource->next = sArkeonNnsG3dResources;
    sArkeonNnsG3dResources = resource;
    return (NNSG3dResMdlSet *)resource->model_set;
}

/*
 * The initial NNS adapter deliberately supports one model per resource.
 * Platinum's game_opening asserts this invariant before calling this function.
 */
NNSG3dResMdl *NNS_G3dGetMdlByIdx(const NNSG3dResMdlSet *modelSet, u32 index)
{
    ArkeonNnsG3dResource *resource = find_resource_by_model_set(modelSet);
    const u8 *record = NULL;
    u32 model_offset;

    /* The Eidos adapter parses model zero only. Keep unsupported indices closed. */
    if (resource == NULL || resource->model_count != 1u || index != 0u) {
        record_model_failure();
        return NULL;
    }
    {
        const NNSG3dResDictEntryHeader *entry_header;
        u32 dict_offset = (u32)offsetof(NNSG3dResMdlSet, dict);
        u16 size_unit;
        u16 names_offset_from_entry;
        u32 record_offset;
        u32 names_offset;

        if (dict_offset > resource->mdl0_size
            || sizeof(NNSG3dResDict) > resource->mdl0_size - dict_offset
            || modelSet->dict.revision != 0u
            || read_nitro_u16((const u8 *)&modelSet->dict + 4u) != 8u
            || modelSet->dict.sizeDictBlk < 8u
            || modelSet->dict.numEntry != 1u
            || modelSet->dict.ofsEntry
                != 8u + ((u32)modelSet->dict.numEntry + 1u) * 4u
            || modelSet->dict.ofsEntry > modelSet->dict.sizeDictBlk - 4u
            || dict_offset + modelSet->dict.sizeDictBlk > resource->mdl0_size) {
            record_model_failure();
            return NULL;
        }
        entry_header = (const NNSG3dResDictEntryHeader *)
            ((const u8 *)&modelSet->dict + modelSet->dict.ofsEntry);
        size_unit = read_nitro_u16((const u8 *)entry_header);
        names_offset_from_entry = read_nitro_u16((const u8 *)entry_header + 2u);
        record_offset = (u32)modelSet->dict.ofsEntry + 4u;
        names_offset = (u32)modelSet->dict.ofsEntry + names_offset_from_entry;
        if (size_unit < sizeof(u32)
            || names_offset_from_entry < 4u + size_unit
            || record_offset > modelSet->dict.sizeDictBlk
            || size_unit > modelSet->dict.sizeDictBlk - record_offset
            || names_offset > modelSet->dict.sizeDictBlk
            || 16u > modelSet->dict.sizeDictBlk - names_offset) {
            record_model_failure();
            return NULL;
        }
        record = (const u8 *)&modelSet->dict + record_offset;
    }
    model_offset = read_nitro_u32(record);
    if (model_offset > resource->mdl0_size
        || sizeof(NNSG3dResMdl) > resource->mdl0_size - model_offset) {
        record_model_failure();
        return NULL;
    }
    resource->model = (NNSG3dResMdl *)(resource->mdl0 + model_offset);
    if (resource->model->size < sizeof(NNSG3dResMdl)
        || resource->model->size > resource->mdl0_size - model_offset
        || resource->model->ofsMat >= resource->model->size
        || resource->model->info.numMat == 0u) {
        resource->model = NULL;
        record_model_failure();
        return NULL;
    }
    return resource->model;
}

/*
 * Host transient RenderObj adapter. The source is recompiled for the host,
 * and no persisted SaveTable or DS-addressed structure contains this object.
 */
void NNS_G3dRenderObjInit(NNSG3dRenderObj *renderObject, NNSG3dResMdl *model)
{
    if (renderObject == NULL) {
        record_model_failure();
        return;
    }
    Arkeon_NNS_G3dRenderObjReset(renderObject);
    if (find_resource_by_model(model) == NULL) {
        record_model_failure();
        renderObject->resMdl = NULL;
        renderObject->anmMat = NULL;
        renderObject->anmJnt = NULL;
        renderObject->anmVis = NULL;
        return;
    }
    renderObject->resMdl = model;
    renderObject->anmMat = NULL;
    renderObject->anmJnt = NULL;
    renderObject->anmVis = NULL;
}


/*
 * Billboard transforms are built in model-local coordinates. The active NNS
 * position matrix later applies global base S*R*T and view, so camera axes are
 * converted through the inverse base transform here. All math remains fx32.
 */
static uint64_t nns_model_isqrt_u64(uint64_t value)
{
    uint64_t remainder = value;
    uint64_t root = 0;
    uint64_t bit = UINT64_C(1) << 62;
    while (bit > remainder) bit >>= 2;
    while (bit != 0u) {
        if (remainder >= root + bit) {
            remainder -= root + bit;
            root = (root >> 1) + bit;
        } else {
            root >>= 1;
        }
        bit >>= 2;
    }
    return root;
}

static fx32 nns_model_clamp_i64(int64_t value)
{
    if (value > INT32_MAX) return INT32_MAX;
    if (value < INT32_MIN) return INT32_MIN;
    return (fx32)value;
}

static fx32 nns_model_fx_mul(fx32 left, fx32 right)
{
    return nns_model_clamp_i64(
        ((int64_t)left * (int64_t)right) >> FX32_SHIFT);
}

static int nns_model_normalize3(const fx32 input[3], fx32 output[3])
{
    const uint64_t x2 = (uint64_t)((int64_t)input[0] * input[0]);
    const uint64_t y2 = (uint64_t)((int64_t)input[1] * input[1]);
    const uint64_t z2 = (uint64_t)((int64_t)input[2] * input[2]);
    const uint64_t length = nns_model_isqrt_u64(x2 + y2 + z2);
    u32 index;
    if (length == 0u) return 0;
    for (index = 0; index < 3u; index++) {
        output[index] = nns_model_clamp_i64(
            ((int64_t)input[index] * FX32_ONE) / (int64_t)length);
    }
    return 1;
}

static void nns_model_cross3(
    const fx32 left[3], const fx32 right[3], fx32 output[3])
{
    output[0] = nns_model_clamp_i64(
        (int64_t)nns_model_fx_mul(left[1], right[2])
        - nns_model_fx_mul(left[2], right[1]));
    output[1] = nns_model_clamp_i64(
        (int64_t)nns_model_fx_mul(left[2], right[0])
        - nns_model_fx_mul(left[0], right[2]));
    output[2] = nns_model_clamp_i64(
        (int64_t)nns_model_fx_mul(left[0], right[1])
        - nns_model_fx_mul(left[1], right[0]));
}

static fx32 nns_model_row_length(const fx32 matrix[16], u32 row)
{
    const u32 offset = row * 4u;
    const uint64_t x2 = (uint64_t)((int64_t)matrix[offset] * matrix[offset]);
    const uint64_t y2 = (uint64_t)((int64_t)matrix[offset + 1u] * matrix[offset + 1u]);
    const uint64_t z2 = (uint64_t)((int64_t)matrix[offset + 2u] * matrix[offset + 2u]);
    const uint64_t length = nns_model_isqrt_u64(x2 + y2 + z2);
    return length > INT32_MAX ? INT32_MAX : (fx32)length;
}

/* Inverse of the global base S*R*T linear part for a direction vector. */
static int nns_model_inverse_base_direction(
    const fx32 world[3], const fx32 rotation[9],
    const fx32 scale[3], fx32 local[3])
{
    u32 column;
    for (column = 0; column < 3u; column++) {
        const int64_t accumulator =
            (int64_t)world[0] * rotation[column * 3u]
            + (int64_t)world[1] * rotation[column * 3u + 1u]
            + (int64_t)world[2] * rotation[column * 3u + 2u];
        if (scale[column] == 0) return 0;
        local[column] = nns_model_clamp_i64(
            ((accumulator >> FX32_SHIFT) * FX32_ONE) / scale[column]);
    }
    return 1;
}

static void nns_model_transform_base_position(
    const fx32 local[3], const fx32 rotation[9],
    const fx32 translation[3], const fx32 scale[3], fx32 world[3])
{
    fx32 scaled[3];
    u32 row;
    u32 column;
    for (row = 0; row < 3u; row++) {
        scaled[row] = nns_model_fx_mul(local[row], scale[row]);
    }
    for (column = 0; column < 3u; column++) {
        const int64_t accumulator =
            (int64_t)scaled[0] * rotation[column]
            + (int64_t)scaled[1] * rotation[3u + column]
            + (int64_t)scaled[2] * rotation[6u + column];
        world[column] = nns_model_clamp_i64(
            (accumulator >> FX32_SHIFT) + translation[column]);
    }
}

static void nns_model_transform_base_direction(
    const fx32 local[3], const fx32 rotation[9],
    const fx32 scale[3], fx32 world[3])
{
    fx32 scaled[3];
    u32 row;
    u32 column;
    for (row = 0; row < 3u; row++) {
        scaled[row] = nns_model_fx_mul(local[row], scale[row]);
    }
    for (column = 0; column < 3u; column++) {
        const int64_t accumulator =
            (int64_t)scaled[0] * rotation[column]
            + (int64_t)scaled[1] * rotation[3u + column]
            + (int64_t)scaled[2] * rotation[6u + column];
        world[column] = nns_model_clamp_i64(accumulator >> FX32_SHIFT);
    }
}

static int nns_model_build_billboard_matrix(
    const fx32 node_world[16], u32 billboard_mode,
    const fx32 view[16], const fx32 camera_position[3],
    const fx32 base_rotation[9], const fx32 base_translation[3],
    const fx32 base_scale[3], fx32 output[16])
{
    fx32 world_axes[3][3];
    fx32 local_axes[3][3];
    fx32 row_directions[3][3];
    fx32 normalized_rows[3][3];
    fx32 row_lengths[3];
    fx32 node_position[3];
    fx32 object_position[3];
    fx32 back[3];
    fx32 up[3] = {0, FX32_ONE, 0};
    fx32 right[3];
    fx32 cross[3];
    int64_t determinant;
    u32 row;
    u32 column;

    if ((billboard_mode != 1u && billboard_mode != 2u)
        || base_scale[0] == 0 || base_scale[1] == 0 || base_scale[2] == 0) {
        return 0;
    }

    if (billboard_mode == 1u) {
        /* The columns of the row-vector view matrix are camera world axes. */
        world_axes[0][0] = view[0]; world_axes[0][1] = view[4]; world_axes[0][2] = view[8];
        world_axes[1][0] = view[1]; world_axes[1][1] = view[5]; world_axes[1][2] = view[9];
        world_axes[2][0] = view[2]; world_axes[2][1] = view[6]; world_axes[2][2] = view[10];
    } else {
        node_position[0] = node_world[12];
        node_position[1] = node_world[13];
        node_position[2] = node_world[14];
        nns_model_transform_base_position(
            node_position, base_rotation, base_translation,
            base_scale, object_position);
        back[0] = nns_model_clamp_i64(
            (int64_t)camera_position[0] - object_position[0]);
        back[1] = 0;
        back[2] = nns_model_clamp_i64(
            (int64_t)camera_position[2] - object_position[2]);
        if (!nns_model_normalize3(back, back)) {
            /* A vertical camera ray has no horizontal heading: use camera back. */
            back[0] = view[2];
            back[1] = 0;
            back[2] = view[10];
            if (!nns_model_normalize3(back, back)) {
                back[0] = 0; back[1] = 0; back[2] = FX32_ONE;
            }
        }
        nns_model_cross3(up, back, right);
        if (!nns_model_normalize3(right, right)) return 0;
        memcpy(world_axes[0], right, sizeof(right));
        memcpy(world_axes[1], up, sizeof(up));
        memcpy(world_axes[2], back, sizeof(back));
    }

    for (row = 0; row < 3u; row++) {
        if (!nns_model_inverse_base_direction(
                world_axes[row], base_rotation, base_scale, local_axes[row])) {
            return 0;
        }
    }

    for (row = 0; row < 3u; row++) {
        row_directions[row][0] = node_world[row * 4u];
        row_directions[row][1] = node_world[row * 4u + 1u];
        row_directions[row][2] = node_world[row * 4u + 2u];
        row_lengths[row] = nns_model_row_length(node_world, row);
    }
    if (row_lengths[0] != 0 && row_lengths[1] != 0 && row_lengths[2] != 0
        && nns_model_normalize3(row_directions[0], normalized_rows[0])
        && nns_model_normalize3(row_directions[1], normalized_rows[1])
        && nns_model_normalize3(row_directions[2], normalized_rows[2])) {
        nns_model_cross3(normalized_rows[0], normalized_rows[1], cross);
        determinant =
            (int64_t)cross[0] * normalized_rows[2][0]
            + (int64_t)cross[1] * normalized_rows[2][1]
            + (int64_t)cross[2] * normalized_rows[2][2];
        if (determinant < 0) row_lengths[2] = -row_lengths[2];
    }

    memcpy(output, node_world, sizeof(fx32) * 16u);
    for (row = 0; row < 3u; row++) {
        for (column = 0; column < 3u; column++) {
            output[row * 4u + column] =
                nns_model_fx_mul(local_axes[row][column], row_lengths[row]);
        }
        output[row * 4u + 3u] = 0;
    }
    return 1;
}

static int nns_model_apply_current_billboard(fx32 node_world[16], u32 billboard_mode)
{
    fx32 view[16];
    fx32 projection[16];
    fx32 camera_position[3];
    fx32 camera_up[3];
    fx32 camera_target[3];
    fx32 base_rotation[9];
    fx32 base_translation[3];
    fx32 base_scale[3];
    fx32 output[16];
    u32 projection_kind = 0;
    u32 generation = 0;

    if (Arkeon_NNS_G3dGlbGetState(
            view, projection, camera_position, camera_up, camera_target,
            &projection_kind, &generation) != 0
        || Arkeon_NNS_G3dGlbGetBaseState(
            base_rotation, base_translation, base_scale) != 0
        || !nns_model_build_billboard_matrix(
            node_world, billboard_mode, view, camera_position,
            base_rotation, base_translation, base_scale, output)) {
        return 0;
    }
    memcpy(node_world, output, sizeof(output));
    return 1;
}

static void draw_model_shape(
    NNSG3dRenderObj *render_object,
    ArkeonNnsG3dResource *resource,
    u32 draw_index,
    int apply_node_matrix)
{
    const u8 *display_list = NULL;
    u32 display_list_size = 0;
    u32 shape = 0;
    u32 node = UINT32_MAX;
    u32 material = UINT32_MAX;
    u32 billboard_mode = 0u;
    u32 pos_scale_mode = 0u;
    s32 world[16];
    u32 parameters[12];
    u32 scale_parameters[3];
    u32 row;
    u32 column;
    u32 mode = 2u;
    int texture_matrix_pushed = 0;

    if (arkeon_eidos_model_draw_item_info(
            resource->eidos_model, draw_index, &shape, &node, world) != 0
        || arkeon_eidos_model_draw_material_info(
            resource->eidos_model, draw_index, &material) != 0
        || arkeon_eidos_model_draw_sbc_state(
            resource->eidos_model,
            draw_index,
            &billboard_mode,
            &pos_scale_mode) != 0
        || arkeon_eidos_model_shape_display_list(
            resource->eidos_model, shape,
            &display_list, &display_list_size) != 0
        || display_list == NULL || display_list_size == 0u) {
        record_model_failure();
        return;
    }
    {
        int material_state =
            nns_send_material_state_by_index(resource, material);
        if (material_state == 0) {
            record_model_failure();
            return;
        }
        if (material_state == 2) {
            return; /* Nitro marks alpha-zero material as hidden. */
        }
    }

    texture_matrix_pushed = nns_push_material_texture_matrix(
        render_object, resource, material);
    if (texture_matrix_pushed < 0) {
        record_model_failure();
        texture_matrix_pushed = 0;
    }

    NNS_G3dGeBufferOP_N(0x10, &mode, 1);
    NNS_G3dGePushMtx();
    if (apply_node_matrix != 0 && node != UINT32_MAX) {
        if (billboard_mode != 0u
            && !nns_model_apply_current_billboard(world, billboard_mode)) {
            record_model_failure();
            NNS_G3dGePopMtx(1);
            if (texture_matrix_pushed != 0) {
                nns_pop_material_texture_matrix();
            }
            return;
        }
        for (row = 0; row < 4; row++) {
            for (column = 0; column < 3; column++) {
                parameters[row * 3u + column] =
                    (u32)world[row * 4u + column];
            }
        }
        /* MTX_MULT_4x3: node world is composed ahead of global SRT/view. */
        NNS_G3dGeBufferOP_N(0x19, parameters, 12);
    }
    if (pos_scale_mode != 0u) {
        fx32 position_scale;
        if (pos_scale_mode == 1u) {
            position_scale = resource->model->info.posScale;
        } else {
            position_scale = resource->model->info.invPosScale;
        }
        scale_parameters[0] = (u32)position_scale;
        scale_parameters[1] = (u32)position_scale;
        scale_parameters[2] = (u32)position_scale;
        /* POSSCALE applies the model's position scale to the active matrix. */
        NNS_G3dGeBufferOP_N(0x1B, scale_parameters, 3u);
    }
    NNS_G3dGeSendDL(display_list, display_list_size);
    NNS_G3dGePopMtx(1);
    if (texture_matrix_pushed != 0) {
        nns_pop_material_texture_matrix();
    }
}

/*
 * Replay Eidos-validated shape streams in NSBMD render-command order.
 * Material and palette dictionaries have been resolved into the real MDL0
 * material records; each draw sends its material state before its DL.
 * Remaining parity work is global model flags, full SBC execution and
 * complete lighting/alpha/polygon-state composition.
 */
void NNS_G3dDraw(NNSG3dRenderObj *renderObject)
{
    ArkeonNnsG3dResource *resource;
    u32 draw_count;
    u32 draw_index;

    if (renderObject == NULL) {
        record_model_failure();
        return;
    }
    resource = find_resource_by_model(renderObject->resMdl);
    if (resource == NULL || NNS_G3dGeIsImmOK() == FALSE) {
        record_model_failure();
        return;
    }

    Arkeon_NNS_G3dApplyJointAnimations(renderObject);

    draw_count = arkeon_eidos_model_draw_count(resource->eidos_model);
    if (draw_count == 0u) {
        draw_count = arkeon_eidos_model_shape_count(resource->eidos_model);
    }
    if (draw_count == 0u) {
        record_model_failure();
        return;
    }
    for (draw_index = 0; draw_index < draw_count; draw_index++) {
        draw_model_shape(renderObject, resource, draw_index, 1);
    }
    NNS_G3dGeFlushBuffer();
}

/* The helper is used by a small number of upstream paths outside game_opening. */
void NNS_G3dDraw1Mat1Shp(
    NNSG3dResMdl *model,
    u32 materialIndex,
    u32 shapeIndex,
    BOOL sendMaterial)
{
    ArkeonNnsG3dResource *resource = find_resource_by_model(model);
    const u8 *display_list = NULL;
    u32 display_list_size = 0;
    u32 mode = 2u;

    if (resource == NULL || NNS_G3dGeIsImmOK() == FALSE
        || shapeIndex >= arkeon_eidos_model_shape_count(resource->eidos_model)
        || arkeon_eidos_model_shape_display_list(
            resource->eidos_model,
            shapeIndex,
            &display_list,
            &display_list_size) != 0
        || display_list == NULL || display_list_size == 0u) {
        record_model_failure();
        return;
    }

    if (sendMaterial != FALSE) {
        int material_state =
            nns_send_material_state_by_index(resource, materialIndex);
        if (material_state == 0) {
            record_model_failure();
            return;
        }
        if (material_state == 2) {
            return;
        }
    }

    NNS_G3dGeBufferOP_N(0x10, &mode, 1u);
    NNS_G3dGePushMtx();
    NNS_G3dGeSendDL(display_list, display_list_size);
    NNS_G3dGePopMtx(1);
}

/*
 * These entry points mirror NitroSystem's model_inline.h: global colour use
 * clears the local-component flag; model alpha/ID sets the corresponding
 * polygonAttrMask bits so the material retains those two local attributes.
 */
void NNSi_G3dModifyMatFlag(NNSG3dResMdl *model, BOOL is_on, u32 flag)
{
    ArkeonNnsG3dResource *resource = find_resource_by_model(model);
    if (resource == NULL || !nns_modify_model_material_flag(model, flag, is_on)) {
        record_model_failure();
        return;
    }
}

void NNSi_G3dModifyPolygonAttrMask(NNSG3dResMdl *model, BOOL is_on, u32 mask)
{
    ArkeonNnsG3dResource *resource = find_resource_by_model(model);
    if (resource == NULL || !nns_modify_model_polygon_attr_mask(model, mask, is_on)) {
        record_model_failure();
        return;
    }
}

void NNS_G3dMdlUseGlbDiff(NNSG3dResMdl *model)
{
    NNSi_G3dModifyMatFlag(model, FALSE, 0x0040u);
}

void NNS_G3dMdlUseGlbAmb(NNSG3dResMdl *model)
{
    NNSi_G3dModifyMatFlag(model, FALSE, 0x0080u);
}

void NNS_G3dMdlUseGlbSpec(NNSG3dResMdl *model)
{
    NNSi_G3dModifyMatFlag(model, FALSE, 0x0200u);
}

void NNS_G3dMdlUseGlbEmi(NNSG3dResMdl *model)
{
    NNSi_G3dModifyMatFlag(model, FALSE, 0x0400u);
}

void NNS_G3dMdlUseGlbLightEnableFlag(NNSG3dResMdl *model)
{
    NNSi_G3dModifyPolygonAttrMask(model, FALSE, 0x0000000Fu);
}

void NNS_G3dMdlUseMdlAlpha(NNSG3dResMdl *model)
{
    NNSi_G3dModifyPolygonAttrMask(model, TRUE, 0x001F0000u);
}

void NNS_G3dMdlUseMdlPolygonID(NNSG3dResMdl *model)
{
    NNSi_G3dModifyPolygonAttrMask(model, TRUE, 0x3F000000u);
}

/*
 * The returned resource pointer is borrowed from the Nitro heap allocation.
 * The corresponding sidecar is destroyed by the registered Heap_Free hook.
 */
void Arkeon_NNS_G3dResourceFreed(void *memory)
{
    ArkeonNnsG3dResource **link = &sArkeonNnsG3dResources;
    Arkeon_NNS_G3dAnimationsResourceFreed(memory);
    while (*link != NULL) {
        ArkeonNnsG3dResource *resource = *link;
        if ((void *)resource->resource == memory) {
            *link = resource->next;
            Arkeon_NNS_G3dAnimationsModelFreed(resource->model);
            arkeon_eidos_model_close(resource->eidos_model);
            free(resource);
            return;
        }
        link = &resource->next;
    }
}

void Arkeon_NNS_G3dModelReset(void)
{
    ArkeonNnsG3dResource *resource = sArkeonNnsG3dResources;
    Arkeon_NNS_G3dAnimationsReset();
    while (resource != NULL) {
        ArkeonNnsG3dResource *next = resource->next;
        arkeon_eidos_model_close(resource->eidos_model);
        free(resource);
        resource = next;
    }
    sArkeonNnsG3dResources = NULL;
    sArkeonNnsG3dModelFailures = 0;
    sArkeonNnsG3dTextureFailures = 0;
}

u32 Arkeon_NNS_G3dModelFailureCount(void)
{
    return sArkeonNnsG3dModelFailures;
}

static void record_texture_failure(void)
{
    if (sArkeonNnsG3dTextureFailures != UINT32_MAX) {
        sArkeonNnsG3dTextureFailures++;
    }
}

u32 Arkeon_NNS_G3dTextureFailureCount(void)
{
    return sArkeonNnsG3dTextureFailures;
}

u32 Arkeon_NNS_G3dLiveModelResourceCount(void)
{
    ArkeonNnsG3dResource *resource;
    u32 count = 0;
    for (resource = sArkeonNnsG3dResources; resource != NULL;
         resource = resource->next) {
        if (count != UINT32_MAX) {
            count++;
        }
    }
    return count;
}

static u16 read_nitro_u16(const u8 *bytes)
{
    return (u16)((u16)bytes[0] | ((u16)bytes[1] << 8));
}

static u32 read_nitro_u32(const u8 *bytes)
{
    return (u32)bytes[0]
        | ((u32)bytes[1] << 8)
        | ((u32)bytes[2] << 16)
        | ((u32)bytes[3] << 24);
}

typedef struct ArkeonNnsDictView {
    const u8 *records;
    const u8 *names;
    u32 count;
    u32 record_size;
    u32 block_size;
} ArkeonNnsDictView;

/* Validate the complete NNS resource dictionary before exposing any entry. */
static int nns_dict_view(
    const u8 *owner,
    u32 owner_size,
    const NNSG3dResDict *dictionary,
    u32 minimum_record_size,
    ArkeonNnsDictView *view)
{
    uintptr_t owner_address;
    uintptr_t dict_address;
    u32 dict_offset;
    u32 dict_size;
    u32 entry_offset;
    u32 record_size;
    u32 names_offset_from_entry;
    u32 records_size;
    u32 names_offset;
    u32 names_size;

    if (owner == NULL || dictionary == NULL || view == NULL) {
        return 0;
    }
    owner_address = (uintptr_t)owner;
    dict_address = (uintptr_t)dictionary;
    if (dict_address < owner_address
        || dict_address - owner_address > owner_size) {
        return 0;
    }
    dict_offset = (u32)(dict_address - owner_address);
    if (dict_offset > owner_size || 8u > owner_size - dict_offset) {
        return 0;
    }

    dict_size = read_nitro_u16((const u8 *)dictionary + 2u);
    entry_offset = read_nitro_u16((const u8 *)dictionary + 6u);
    if (dict_size < 8u || dict_size > owner_size - dict_offset
        || dictionary->revision != 0u
        || read_nitro_u16((const u8 *)dictionary + 4u) != 8u
        || entry_offset != 8u + ((u32)dictionary->numEntry + 1u) * 4u
        || entry_offset > dict_size - 4u) {
        return 0;
    }

    record_size = read_nitro_u16((const u8 *)dictionary + entry_offset);
    names_offset_from_entry =
        read_nitro_u16((const u8 *)dictionary + entry_offset + 2u);
    if (record_size < minimum_record_size
        || names_offset_from_entry < 4u
        || names_offset_from_entry < 4u + (u32)dictionary->numEntry * record_size) {
        return 0;
    }

    records_size = (u32)dictionary->numEntry * record_size;
    if (entry_offset + 4u > dict_size
        || records_size > dict_size - entry_offset - 4u
        || names_offset_from_entry > dict_size - entry_offset) {
        return 0;
    }
    names_offset = entry_offset + names_offset_from_entry;
    names_size = (u32)dictionary->numEntry * 16u;
    if (names_offset > dict_size || names_size > dict_size - names_offset) {
        return 0;
    }

    view->records = (const u8 *)dictionary + entry_offset + 4u;
    view->names = (const u8 *)dictionary + names_offset;
    view->count = dictionary->numEntry;
    view->record_size = record_size;
    view->block_size = dict_size;
    return 1;
}

static const u8 *nns_dict_record(const ArkeonNnsDictView *view, u32 index)
{
    if (view == NULL || index >= view->count) {
        return NULL;
    }
    return view->records + index * view->record_size;
}

static const u8 *nns_dict_name(const ArkeonNnsDictView *view, u32 index)
{
    if (view == NULL || index >= view->count) {
        return NULL;
    }
    return view->names + index * 16u;
}

static int nns_name_equals(const u8 *resource_name, const NNSG3dResName *name)
{
    u32 index;
    if (resource_name == NULL || name == NULL) {
        return 0;
    }
    for (index = 0; index < 16u; index++) {
        u8 expected = (u8)name->name[index];
        if (resource_name[index] != expected) {
            return 0;
        }
        if (expected == 0u) {
            return 1;
        }
    }
    return 1;
}

static int nns_dict_find_name(
    const ArkeonNnsDictView *view,
    const NNSG3dResName *name,
    u32 *index_out)
{
    u32 index;
    if (view == NULL || name == NULL || index_out == NULL) {
        return 0;
    }
    for (index = 0; index < view->count; index++) {
        if (nns_name_equals(nns_dict_name(view, index), name)) {
            *index_out = index;
            return 1;
        }
    }
    return 0;
}

static NNSG3dResMat *nns_model_material_block(
    const NNSG3dResMdl *model,
    u32 *material_block_size)
{
    u32 end_offset;
    if (model == NULL || material_block_size == NULL
        || model->size < sizeof(NNSG3dResMdl)
        || model->ofsMat == 0u
        || model->ofsMat > model->size - sizeof(NNSG3dResMat)) {
        return NULL;
    }
    end_offset = model->ofsShp;
    if (end_offset == 0u || end_offset > model->size || end_offset <= model->ofsMat) {
        end_offset = model->size;
    }
    *material_block_size = end_offset - model->ofsMat;
    if (*material_block_size < sizeof(NNSG3dResMat)) {
        return NULL;
    }
    return (NNSG3dResMat *)((u8 *)model + model->ofsMat);
}

static NNSG3dResMatData *nns_material_data_by_index(
    NNSG3dResMat *material,
    u32 material_size,
    const ArkeonNnsDictView *material_dictionary,
    u32 index)
{
    const u8 *record = nns_dict_record(material_dictionary, index);
    u32 material_offset;
    u16 item_size;
    if (record == NULL || material_dictionary->record_size < sizeof(u32)) {
        return NULL;
    }
    material_offset = read_nitro_u32(record);
    if (material_offset > material_size
        || offsetof(NNSG3dResMatData, effectData) > material_size - material_offset) {
        return NULL;
    }
    item_size = read_nitro_u16((const u8 *)material + material_offset + 2u);
    if (item_size < offsetof(NNSG3dResMatData, effectData)
        || item_size > material_size - material_offset) {
        return NULL;
    }
    return (NNSG3dResMatData *)((u8 *)material + material_offset);
}


/* Apply Nitro NNSi_G3dModifyMatFlag to each material in a model. */
static int nns_modify_model_material_flag(
    NNSG3dResMdl *model,
    u32 flag,
    BOOL is_on)
{
    NNSG3dResMat *material;
    ArkeonNnsDictView material_dictionary;
    u32 material_size;
    u32 index;

    if (model == NULL) {
        return 0;
    }
    material = nns_model_material_block(model, &material_size);
    if (material == NULL
        || !nns_dict_view(
            (const u8 *)material,
            material_size,
            &material->dict,
            sizeof(u32),
            &material_dictionary)
        || material_dictionary.count < model->info.numMat) {
        return 0;
    }
    for (index = 0; index < model->info.numMat; index++) {
        NNSG3dResMatData *material_data = nns_material_data_by_index(
            material, material_size, &material_dictionary, index);
        if (material_data == NULL) {
            return 0;
        }
        if (is_on != FALSE) {
            material_data->flag = (u16)(material_data->flag | flag);
        } else {
            material_data->flag = (u16)(material_data->flag & ~flag);
        }
    }
    return 1;
}

/* Apply Nitro NNSi_G3dModifyPolygonAttrMask to every material. */
static int nns_modify_model_polygon_attr_mask(
    NNSG3dResMdl *model,
    u32 mask,
    BOOL is_on)
{
    NNSG3dResMat *material;
    ArkeonNnsDictView material_dictionary;
    u32 material_size;
    u32 index;

    if (model == NULL) {
        return 0;
    }
    material = nns_model_material_block(model, &material_size);
    if (material == NULL
        || !nns_dict_view(
            (const u8 *)material,
            material_size,
            &material->dict,
            sizeof(u32),
            &material_dictionary)
        || material_dictionary.count < model->info.numMat) {
        return 0;
    }
    for (index = 0; index < model->info.numMat; index++) {
        NNSG3dResMatData *material_data = nns_material_data_by_index(
            material, material_size, &material_dictionary, index);
        if (material_data == NULL) {
            return 0;
        }
        if (is_on != FALSE) {
            material_data->polyAttrMask |= mask;
        } else {
            material_data->polyAttrMask &= ~mask;
        }
    }
    return 1;
}

static int nns_bind_texture_material(
    NNSG3dResMat *material,
    u32 material_size,
    const ArkeonNnsDictView *material_dictionary,
    const NNSG3dResTexToMatIdx *bind_data,
    const NNSG3dResDictTexData *texture_data,
    const NNSG3dResTex *texture)
{
    const u8 *material_indices;
    u32 texture_key;
    u32 texture_address;
    u32 width;
    u32 height;
    u32 item_index;

    if (material == NULL || material_dictionary == NULL || bind_data == NULL
        || texture_data == NULL || texture == NULL
        || bind_data->offset > material_size
        || bind_data->numIdx > material_size - bind_data->offset) {
        return 0;
    }

    if ((texture_data->texImageParam & 0x1C000000u) == 0x14000000u) {
        texture_key = texture->tex4x4Info.vramKey;
    } else {
        texture_key = texture->texInfo.vramKey;
    }
    if (texture_key == 0u) {
        return 0;
    }
    texture_address = NNS_GfdGetTexKeyAddr(texture_key) >> 3;
    width = texture_data->extraParam & 0x7FFu;
    height = (texture_data->extraParam >> 11) & 0x7FFu;
    if (width == 0u || height == 0u) {
        return 0;
    }

    material_indices = (const u8 *)material + bind_data->offset;
    for (item_index = 0; item_index < bind_data->numIdx; item_index++) {
        NNSG3dResMatData *material_data = nns_material_data_by_index(
            material, material_size, material_dictionary, material_indices[item_index]);
        if (material_data == NULL
            || material_data->origWidth == 0u
            || material_data->origHeight == 0u) {
            return 0;
        }
        material_data->texImageParam |= texture_data->texImageParam + texture_address;
        material_data->magW = (fx32)(((u64)width << 12) / material_data->origWidth);
        material_data->magH = (fx32)(((u64)height << 12) / material_data->origHeight);
    }
    return 1;
}

static int nns_bind_palette_material(
    NNSG3dResMat *material,
    u32 material_size,
    const ArkeonNnsDictView *material_dictionary,
    const NNSG3dResPlttToMatIdx *bind_data,
    const NNSG3dResDictPlttData *palette_data,
    const NNSG3dResTex *texture)
{
    const u8 *material_indices;
    u16 palette_base;
    u16 vram_offset;
    u32 item_index;

    if (material == NULL || material_dictionary == NULL || bind_data == NULL
        || palette_data == NULL || texture == NULL
        || bind_data->offset > material_size
        || bind_data->numIdx > material_size - bind_data->offset
        || texture->plttInfo.vramKey == 0u) {
        return 0;
    }

    palette_base = palette_data->offset;
    vram_offset = (u16)(NNS_GfdGetPlttKeyAddr(texture->plttInfo.vramKey) >> 3);
    if ((palette_data->flag & 1u) == 0u) {
        palette_base >>= 1;
        vram_offset >>= 1;
    }
    material_indices = (const u8 *)material + bind_data->offset;
    for (item_index = 0; item_index < bind_data->numIdx; item_index++) {
        NNSG3dResMatData *material_data = nns_material_data_by_index(
            material, material_size, material_dictionary, material_indices[item_index]);
        if (material_data == NULL) {
            return 0;
        }
        material_data->texPlttBase = (u16)(palette_base + vram_offset);
    }
    return 1;
}

static int nns_bind_model_texture_list(
    NNSG3dResMdl *model,
    const NNSG3dResTex *texture,
    int palette_list)
{
    NNSG3dResMat *material;
    u32 material_size;
    ArkeonNnsDictView material_dictionary;
    ArkeonNnsDictView bind_dictionary;
    ArkeonNnsDictView resource_dictionary;
    const NNSG3dResDict *resource_dict;
    u32 bind_offset;
    u32 index;
    int result = 1;

    if (model == NULL || texture == NULL) {
        return 0;
    }
    material = nns_model_material_block(model, &material_size);
    if (material == NULL
        || !nns_dict_view((const u8 *)material, material_size,
                          &material->dict, sizeof(u32), &material_dictionary)) {
        return 0;
    }

    bind_offset = palette_list
        ? read_nitro_u16((const u8 *)material + 2u)
        : read_nitro_u16((const u8 *)material);
    if (bind_offset == 0u) {
        return 1;
    }
    if (bind_offset > material_size
        || sizeof(NNSG3dResDict) > material_size - bind_offset) {
        return 0;
    }
    if (!nns_dict_view((const u8 *)material, material_size,
                       (const NNSG3dResDict *)((const u8 *)material + bind_offset),
                       sizeof(NNSG3dResTexToMatIdx), &bind_dictionary)) {
        return 0;
    }

    if (palette_list) {
        if (texture->plttInfo.ofsDict == 0u
            || texture->plttInfo.ofsDict > texture->header.size
            || sizeof(NNSG3dResDict) > texture->header.size - texture->plttInfo.ofsDict) {
            return 0;
        }
        resource_dict = (const NNSG3dResDict *)
            ((const u8 *)texture + texture->plttInfo.ofsDict);
        if (!nns_dict_view((const u8 *)texture, texture->header.size,
                           resource_dict, sizeof(NNSG3dResDictPlttData),
                           &resource_dictionary)) {
            return 0;
        }
    } else {
        if (texture->texInfo.ofsDict == 0u
            || texture->texInfo.ofsDict > texture->header.size
            || sizeof(NNSG3dResDict) > texture->header.size - texture->texInfo.ofsDict) {
            return 0;
        }
        resource_dict = (const NNSG3dResDict *)
            ((const u8 *)texture + texture->texInfo.ofsDict);
        if (!nns_dict_view((const u8 *)texture, texture->header.size,
                           resource_dict, sizeof(NNSG3dResDictTexData),
                           &resource_dictionary)) {
            return 0;
        }
    }

    for (index = 0; index < bind_dictionary.count; index++) {
        u8 *bind_record = (u8 *)nns_dict_record(&bind_dictionary, index);
        const u8 *name_bytes = nns_dict_name(&bind_dictionary, index);
        const u8 *resource_record;
        u32 resource_index;
        u32 bind_flag;
        NNSG3dResName name;

        if (bind_record == NULL || name_bytes == NULL
            || bind_dictionary.record_size < sizeof(NNSG3dResTexToMatIdx)) {
            return 0;
        }
        memcpy(name.name, name_bytes, sizeof(name.name));
        if (!nns_dict_find_name(&resource_dictionary, &name, &resource_index)) {
            result = 0;
            continue;
        }
        resource_record = nns_dict_record(&resource_dictionary, resource_index);
        if (resource_record == NULL) {
            return 0;
        }
        bind_flag = bind_record[3];
        if ((bind_flag & 1u) != 0u) {
            continue;
        }
        if (palette_list) {
            if (!nns_bind_palette_material(
                    material,
                    material_size,
                    &material_dictionary,
                    (const NNSG3dResPlttToMatIdx *)bind_record,
                    (const NNSG3dResDictPlttData *)resource_record,
                    texture)) {
                return 0;
            }
        } else if (!nns_bind_texture_material(
                       material,
                       material_size,
                       &material_dictionary,
                       (const NNSG3dResTexToMatIdx *)bind_record,
                       (const NNSG3dResDictTexData *)resource_record,
                       texture)) {
            return 0;
        }
        bind_record[3] = (u8)(bind_flag | 1u);
    }
    return result;
}

/* NNS G3D binds each texture/palette dictionary entry to its named materials. */
BOOL NNS_G3dBindMdlTex(NNSG3dResMdl *model, const NNSG3dResTex *texture)
{
    ArkeonNnsG3dResource *resource = find_resource_by_model(model);
    if (resource == NULL || !nns_bind_model_texture_list(model, texture, 0)) {
        return FALSE;
    }
    return TRUE;
}

BOOL NNS_G3dBindMdlPltt(NNSG3dResMdl *model, const NNSG3dResTex *texture)
{
    ArkeonNnsG3dResource *resource = find_resource_by_model(model);
    if (resource == NULL || !nns_bind_model_texture_list(model, texture, 1)) {
        return FALSE;
    }
    return TRUE;
}

BOOL NNS_G3dBindMdlSet(const NNSG3dResMdlSet *model_set, const NNSG3dResTex *texture)
{
    ArkeonNnsG3dResource *resource = find_resource_by_model_set(model_set);
    NNSG3dResMdl *model;

    if (resource == NULL || texture == NULL) {
        record_model_failure();
        return FALSE;
    }
    model = resource->model;
    if (model == NULL) {
        model = NNS_G3dGetMdlByIdx(model_set, 0u);
    }
    if (model == NULL) {
        record_model_failure();
        return FALSE;
    }
    {
        BOOL texture_bound = NNS_G3dBindMdlTex(model, texture);
        BOOL palette_bound = NNS_G3dBindMdlPltt(model, texture);
        return texture_bound && palette_bound;
    }
}

/*
 * Send the resolved material's hardware state before its shape display list.
 * The packed command words match NitroSystem's SBC MAT default handler:
 * DIF_AMB, SPE_EMI, POLYGON_ATTR, followed by TEXIMAGE_PARAM and PLTT_BASE.
 */
/*
 * Pure equivalent of Nitro CalcMatAnmResult's local/global material merge.
 * output[0..2] are DIF_AMB, SPE_EMI and POLYGON_ATTR register values.
 */
static int nns_compose_material_registers(
    const NNSG3dResMatData *material_data,
    const u16 global_material_colors[4],
    const u32 global_material_flags[2],
    const s32 global_polygon_state[6],
    u32 output[3])
{
    u32 material_flag;
    u32 color0_mask;
    u32 color1_mask;
    u32 global_color0;
    u32 global_color1;
    u32 global_polygon_attr;

    if (material_data == NULL || global_material_colors == NULL
        || global_material_flags == NULL || global_polygon_state == NULL
        || output == NULL) {
        return 0;
    }

    material_flag = material_data->flag;
    color0_mask =
        ((material_flag & 0x0040u) != 0u ? 0x00007FFFu : 0u)
        | ((material_flag & 0x0080u) != 0u ? 0x7FFF0000u : 0u)
        | ((material_flag & 0x0100u) != 0u ? 0x00008000u : 0u);
    color1_mask =
        ((material_flag & 0x0200u) != 0u ? 0x00007FFFu : 0u)
        | ((material_flag & 0x0400u) != 0u ? 0x7FFF0000u : 0u)
        | ((material_flag & 0x0800u) != 0u ? 0x00008000u : 0u);

    global_color0 = (u32)(global_material_colors[0] & 0x7FFFu)
        | ((global_material_flags[0] != 0u) ? 0x00008000u : 0u)
        | ((u32)(global_material_colors[1] & 0x7FFFu) << 16);
    global_color1 = (u32)(global_material_colors[2] & 0x7FFFu)
        | ((global_material_flags[1] != 0u) ? 0x00008000u : 0u)
        | ((u32)(global_material_colors[3] & 0x7FFFu) << 16);

    global_polygon_attr =
        ((u32)global_polygon_state[0] & 0x0Fu)
        | (((u32)global_polygon_state[1] & 0x03u) << 4)
        | (((u32)global_polygon_state[2] & 0x03u) << 6)
        | ((u32)global_polygon_state[5] & 0xF800u)
        | (((u32)global_polygon_state[4] & 0x1Fu) << 16)
        | (((u32)global_polygon_state[3] & 0x3Fu) << 24);

    output[0] = (global_color0 & ~color0_mask)
        | (material_data->diffAmb & color0_mask);
    output[1] = (global_color1 & ~color1_mask)
        | (material_data->specEmi & color1_mask);
    output[2] = (global_polygon_attr & ~material_data->polyAttrMask)
        | (material_data->polyAttr & material_data->polyAttrMask);
    return 1;
}

#define ARKEON_NNS_FX32_ONE 4096
#define ARKEON_NNS_FX32_HALF 2048

static int nns_fx_add_checked(fx32 left, fx32 right, fx32 *output)
{
    int64_t value = (int64_t)left + right;
    if (output == NULL || value > INT32_MAX || value < INT32_MIN) {
        return 0;
    }
    *output = (fx32)value;
    return 1;
}

static int nns_fx_sub_checked(fx32 left, fx32 right, fx32 *output)
{
    int64_t value = (int64_t)left - right;
    if (output == NULL || value > INT32_MAX || value < INT32_MIN) {
        return 0;
    }
    *output = (fx32)value;
    return 1;
}

static int nns_fx_mul_checked(fx32 left, fx32 right, fx32 *output)
{
    int64_t product = (int64_t)left * right;
    int64_t value;

    if (output == NULL) {
        return 0;
    }
    /* Explicit arithmetic-shift rounding, independent of C division rules. */
    if (product >= 0) {
        value = product / ARKEON_NNS_FX32_ONE;
    } else {
        value = -(((-product) + ARKEON_NNS_FX32_ONE - 1)
            / ARKEON_NNS_FX32_ONE);
    }
    if (value > INT32_MAX || value < INT32_MIN) {
        return 0;
    }
    *output = (fx32)value;
    return 1;
}

#define ARKEON_NNS_BTA_SAMPLE_SCALE_ONE (1u << 0)
#define ARKEON_NNS_BTA_SAMPLE_ROTATION_ZERO (1u << 1)
#define ARKEON_NNS_BTA_SAMPLE_TRANSLATION_ZERO (1u << 2)
#define ARKEON_NNS_MATFLAG_SCALE_ONE 0x0002u
#define ARKEON_NNS_MATFLAG_ROTATION_ZERO 0x0004u
#define ARKEON_NNS_MATFLAG_TRANSLATION_ZERO 0x0008u

/*
 * Nitro's BTA evaluator preserves the NSBMD material SRT component when the
 * corresponding animated channel is identity. effectData stores only the
 * non-identity components in scale, rotation, translation order.
 */
static int nns_merge_bta_material_srt(
    const NNSG3dResMatData *material,
    ArkeonNnsBtaTexSrtSample *sample)
{
    const u8 *effect_data;
    u32 offset = 0u;
    u32 required_size = (u32)offsetof(NNSG3dResMatData, effectData);

    if (material == NULL || sample == NULL || material->size < required_size) {
        return 0;
    }

    if ((material->flag & ARKEON_NNS_MATFLAG_SCALE_ONE) == 0u) {
        if (required_size > UINT32_MAX - 8u) return 0;
        required_size += 8u;
    }
    if ((material->flag & ARKEON_NNS_MATFLAG_ROTATION_ZERO) == 0u) {
        if (required_size > UINT32_MAX - 8u) return 0;
        required_size += 8u;
    }
    if ((material->flag & ARKEON_NNS_MATFLAG_TRANSLATION_ZERO) == 0u) {
        if (required_size > UINT32_MAX - 8u) return 0;
        required_size += 8u;
    }
    if (required_size > material->size) {
        return 0;
    }

    effect_data = (const u8 *)material + offsetof(NNSG3dResMatData, effectData);

    if ((material->flag & ARKEON_NNS_MATFLAG_SCALE_ONE) == 0u) {
        if ((sample->flags & ARKEON_NNS_BTA_SAMPLE_SCALE_ONE) != 0u) {
            sample->scale_s = (s32)read_nitro_u32(effect_data + offset);
            sample->scale_t = (s32)read_nitro_u32(effect_data + offset + 4u);
        }
        offset += 8u;
    }

    if ((material->flag & ARKEON_NNS_MATFLAG_ROTATION_ZERO) == 0u) {
        if ((sample->flags & ARKEON_NNS_BTA_SAMPLE_ROTATION_ZERO) != 0u) {
            sample->sin_r = (s32)read_nitro_u32(effect_data + offset);
            sample->cos_r = (s32)read_nitro_u32(effect_data + offset + 4u);
        }
        offset += 8u;
    }

    if ((material->flag & ARKEON_NNS_MATFLAG_TRANSLATION_ZERO) == 0u
        && (sample->flags & ARKEON_NNS_BTA_SAMPLE_TRANSLATION_ZERO) != 0u) {
        sample->trans_s = (s32)read_nitro_u32(effect_data + offset);
        sample->trans_t = (s32)read_nitro_u32(effect_data + offset + 4u);
    }

    return 1;
}

static int nns_bta_material_srt_merge_probe(void)
{
    union {
        u32 alignment[32];
        u8 bytes[128];
    } storage = { { 0 } };
    NNSG3dResMatData *material = (NNSG3dResMatData *)storage.bytes;
    ArkeonNnsBtaTexSrtSample sample = {
        ARKEON_NNS_FX32_ONE, ARKEON_NNS_FX32_ONE,
        0, ARKEON_NNS_FX32_ONE, 0, 0,
        ARKEON_NNS_BTA_SAMPLE_SCALE_ONE
            | ARKEON_NNS_BTA_SAMPLE_ROTATION_ZERO
            | ARKEON_NNS_BTA_SAMPLE_TRANSLATION_ZERO
    };
    u32 *effect_data = (u32 *)(storage.bytes
        + offsetof(NNSG3dResMatData, effectData));

    material->size = (u16)(offsetof(NNSG3dResMatData, effectData) + 24u);
    material->flag = 0u;
    effect_data[0] = 8192u;
    effect_data[1] = 2048u;
    effect_data[2] = 1024u;
    effect_data[3] = 3072u;
    effect_data[4] = 1536u;
    effect_data[5] = (u32)-512;

    if (!nns_merge_bta_material_srt(material, &sample)
        || sample.scale_s != 8192 || sample.scale_t != 2048
        || sample.sin_r != 1024 || sample.cos_r != 3072
        || sample.trans_s != 1536 || sample.trans_t != -512) {
        return 1;
    }

    material->flag = ARKEON_NNS_MATFLAG_SCALE_ONE
        | ARKEON_NNS_MATFLAG_ROTATION_ZERO
        | ARKEON_NNS_MATFLAG_TRANSLATION_ZERO;
    material->size = (u16)offsetof(NNSG3dResMatData, effectData);
    sample.scale_s = ARKEON_NNS_FX32_ONE;
    sample.scale_t = ARKEON_NNS_FX32_ONE;
    sample.sin_r = 0;
    sample.cos_r = ARKEON_NNS_FX32_ONE;
    sample.trans_s = 0;
    sample.trans_t = 0;
    if (!nns_merge_bta_material_srt(material, &sample)) {
        return 2;
    }

    material->flag = ARKEON_NNS_MATFLAG_SCALE_ONE
        | ARKEON_NNS_MATFLAG_TRANSLATION_ZERO;
    sample.scale_s = ARKEON_NNS_FX32_ONE;
    sample.scale_t = ARKEON_NNS_FX32_ONE;
    sample.sin_r = 0;
    sample.cos_r = ARKEON_NNS_FX32_ONE;
    sample.trans_s = 0;
    sample.trans_t = 0;
    if (nns_merge_bta_material_srt(material, &sample)) {
        return 3;
    }
    return 0;
}

/*
 * Builds the 2D SRT matrix expected by the DS texture-matrix unit.
 * MAYA and MAX are the two exporter conventions currently covered by the
 * independent NNS material parser. SI3D/XSI are rejected rather than guessed.
 */
static int nns_build_bta_texture_matrix(
    u8 texture_matrix_mode,
    const NNSG3dResMatData *material,
    const ArkeonNnsBtaTexSrtSample *sample,
    u32 output[16])
{
    fx32 tex_scale_s;
    fx32 tex_scale_t;
    fx32 matrix_a;
    fx32 matrix_b;
    fx32 matrix_c;
    fx32 matrix_d;
    fx32 translation_s;
    fx32 translation_t;
    fx32 temporary_a;
    fx32 temporary_b;
    fx32 temporary_c;
    fx32 temporary_d;

    if (material == NULL || sample == NULL || output == NULL
        || material->origWidth == 0u || material->origHeight == 0u
        || (texture_matrix_mode != 0u && texture_matrix_mode != 2u)) {
        return 0;
    }

    tex_scale_s = ARKEON_NNS_FX32_ONE / (fx32)material->origWidth;
    tex_scale_t = ARKEON_NNS_FX32_ONE / (fx32)material->origHeight;

    if (!nns_fx_mul_checked(tex_scale_s, sample->scale_s, &temporary_a)
        || !nns_fx_mul_checked(temporary_a, sample->cos_r, &matrix_a)
        || !nns_fx_mul_checked(tex_scale_s, sample->scale_t, &temporary_a)
        || !nns_fx_mul_checked(temporary_a, sample->sin_r, &matrix_b)
        || !nns_fx_sub_checked(0, matrix_b, &matrix_b)
        || !nns_fx_mul_checked(tex_scale_t, sample->scale_s, &temporary_a)
        || !nns_fx_mul_checked(temporary_a, sample->sin_r, &matrix_c)
        || !nns_fx_mul_checked(tex_scale_t, sample->scale_t, &temporary_a)
        || !nns_fx_mul_checked(temporary_a, sample->cos_r, &matrix_d)) {
        return 0;
    }

    if (texture_matrix_mode == 0u) {
        /* Maya: rotate/scale about the center, then apply UV translation. */
        if (!nns_fx_mul_checked(ARKEON_NNS_FX32_HALF, sample->cos_r, &temporary_a)
            || !nns_fx_mul_checked(ARKEON_NNS_FX32_HALF, sample->sin_r, &temporary_b)
            || !nns_fx_sub_checked(temporary_b, ARKEON_NNS_FX32_HALF, &temporary_c)
            || !nns_fx_sub_checked(0, temporary_a, &temporary_d)
            || !nns_fx_sub_checked(temporary_d, temporary_c, &temporary_d)
            || !nns_fx_sub_checked(temporary_d, sample->trans_s, &translation_s)
            || !nns_fx_mul_checked(sample->scale_s, translation_s, &translation_s)) {
            return 0;
        }

        if (!nns_fx_sub_checked(0, temporary_a, &temporary_d)
            || !nns_fx_add_checked(temporary_d, temporary_c, &temporary_d)
            || !nns_fx_add_checked(temporary_d, sample->trans_t, &temporary_d)
            || !nns_fx_mul_checked(sample->scale_t, temporary_d, &translation_t)
            || !nns_fx_add_checked(translation_t, ARKEON_NNS_FX32_ONE, &translation_t)) {
            return 0;
        }
    } else {
        /* 3D Studio Max: translate around the half-texel origin. */
        fx32 negative_cos;
        fx32 trans_s_half;
        fx32 trans_t_half;

        if (!nns_fx_sub_checked(0, sample->cos_r, &negative_cos)
            || !nns_fx_add_checked(sample->trans_s, ARKEON_NNS_FX32_HALF, &trans_s_half)
            || !nns_fx_sub_checked(sample->trans_t, ARKEON_NNS_FX32_HALF, &trans_t_half)
            || !nns_fx_mul_checked(sample->scale_s, negative_cos, &temporary_a)
            || !nns_fx_mul_checked(temporary_a, trans_s_half, &temporary_a)
            || !nns_fx_mul_checked(sample->scale_s, sample->sin_r, &temporary_b)
            || !nns_fx_mul_checked(temporary_b, trans_t_half, &temporary_b)
            || !nns_fx_add_checked(temporary_a, temporary_b, &translation_s)
            || !nns_fx_add_checked(translation_s, ARKEON_NNS_FX32_HALF, &translation_s)
            || !nns_fx_mul_checked(sample->scale_t, sample->sin_r, &temporary_a)
            || !nns_fx_mul_checked(temporary_a, trans_s_half, &temporary_a)
            || !nns_fx_mul_checked(sample->scale_t, sample->cos_r, &temporary_b)
            || !nns_fx_mul_checked(temporary_b, trans_t_half, &temporary_b)
            || !nns_fx_add_checked(temporary_a, temporary_b, &translation_t)
            || !nns_fx_add_checked(translation_t, ARKEON_NNS_FX32_HALF, &translation_t)) {
            return 0;
        }
    }

    memset(output, 0, sizeof(u32) * 16u);
    output[0] = (u32)matrix_a;
    output[1] = (u32)matrix_b;
    output[4] = (u32)matrix_c;
    output[5] = (u32)matrix_d;
    output[10] = ARKEON_NNS_FX32_ONE;
    output[12] = (u32)translation_s;
    output[13] = (u32)translation_t;
    output[15] = ARKEON_NNS_FX32_ONE;
    return 1;
}

/* Return 1 when a material texture matrix was installed, 0 when untextured. */
static int nns_push_material_texture_matrix(
    NNSG3dRenderObj *render_object,
    ArkeonNnsG3dResource *resource,
    u32 material_index)
{
    NNSG3dResMat *material;
    NNSG3dResMatData *material_data;
    ArkeonNnsDictView material_dictionary;
    ArkeonNnsBtaTexSrtSample sample = {
        ARKEON_NNS_FX32_ONE,
        ARKEON_NNS_FX32_ONE,
        0,
        ARKEON_NNS_FX32_ONE,
        0,
        0,
        ARKEON_NNS_BTA_SAMPLE_SCALE_ONE
            | ARKEON_NNS_BTA_SAMPLE_ROTATION_ZERO
            | ARKEON_NNS_BTA_SAMPLE_TRANSLATION_ZERO
    };
    u32 material_size;
    u32 texture_mode = 3u;
    u32 position_mode = 2u;
    u32 matrix[16];
    const u8 *material_name;
    int sampled;

    if (render_object == NULL || resource == NULL || resource->model == NULL) {
        return -1;
    }
    material = nns_model_material_block(resource->model, &material_size);
    if (material == NULL
        || !nns_dict_view(
            (const u8 *)material,
            material_size,
            &material->dict,
            sizeof(u32),
            &material_dictionary)) {
        return -1;
    }
    material_name = nns_dict_name(&material_dictionary, material_index);
    material_data = nns_material_data_by_index(
        material, material_size, &material_dictionary, material_index);
    if (material_name == NULL || material_data == NULL) {
        return -1;
    }
    if (material_data->origWidth == 0u || material_data->origHeight == 0u) {
        return 0;
    }

    sampled = Arkeon_NNS_G3dBtaSampleForMaterial(
        render_object, material_name, &sample);
    if (sampled < 0) {
        return -1;
    }
    /* No matching animation means the identity sample resolves to NSBMD SRT. */
    if (!nns_merge_bta_material_srt(material_data, &sample)) {
        return -1;
    }
    if (!nns_build_bta_texture_matrix(
            resource->model->info.texMtxMode, material_data, &sample, matrix)) {
        return -1;
    }

    /* Save the previous texture matrix, install SRT for this draw, then
     * return to position mode before the NSBMD shape display list is sent. */
    NNS_G3dGeBufferOP_N(0x10, &texture_mode, 1u);
    NNS_G3dGePushMtx();
    NNS_G3dGeBufferOP_N(0x16, matrix, 16u);
    NNS_G3dGeBufferOP_N(0x10, &position_mode, 1u);
    return 1;
}

static void nns_pop_material_texture_matrix(void)
{
    u32 texture_mode = 3u;
    u32 position_mode = 2u;
    NNS_G3dGeBufferOP_N(0x10, &texture_mode, 1u);
    NNS_G3dGePopMtx(1);
    NNS_G3dGeBufferOP_N(0x10, &position_mode, 1u);
}

/* Internal deterministic check for the fixed-point BTA-to-GX matrix bridge. */
int Arkeon_NNS_G3dMaterialTextureMatrixProbe(void)
{
    NNSG3dResMatData material = { 0 };
    ArkeonNnsBtaTexSrtSample sample = { 0 };
    u32 matrix[16];

    material.origWidth = 64u;
    material.origHeight = 32u;
    sample.scale_s = ARKEON_NNS_FX32_ONE;
    sample.scale_t = ARKEON_NNS_FX32_ONE;
    sample.sin_r = ARKEON_NNS_FX32_ONE;
    sample.cos_r = 0;
    sample.trans_s = 1024;
    sample.trans_t = -2048;

    if (!nns_build_bta_texture_matrix(0u, &material, &sample, matrix)
        || (s32)matrix[0] != 0
        || (s32)matrix[1] != -64
        || (s32)matrix[4] != 128
        || (s32)matrix[5] != 0
        || (s32)matrix[12] != -1024
        || (s32)matrix[13] != 2048
        || (s32)matrix[10] != ARKEON_NNS_FX32_ONE
        || (s32)matrix[15] != ARKEON_NNS_FX32_ONE) {
        return 1;
    }

    if (!nns_build_bta_texture_matrix(2u, &material, &sample, matrix)
        || (s32)matrix[0] != 0
        || (s32)matrix[1] != -64
        || (s32)matrix[4] != 128
        || (s32)matrix[5] != 0
        || (s32)matrix[12] != -2048
        || (s32)matrix[13] != 5120) {
        return 2;
    }

    if (nns_build_bta_texture_matrix(1u, &material, &sample, matrix)
        || nns_build_bta_texture_matrix(3u, &material, &sample, matrix)) {
        return 3;
    }
    if (nns_bta_material_srt_merge_probe() != 0) {
        return 4;
    }
    return 0;
}

static int nns_send_material_state_by_index(
    ArkeonNnsG3dResource *resource,
    u32 material_index)
{
    NNSG3dResMat *material;
    NNSG3dResMatData *material_data;
    ArkeonNnsDictView material_dictionary;
    u16 material_colors[4];
    u32 material_flags[2];
    s32 polygon_state[6];
    u32 material_size;
    u32 polygon_attr;
    u32 parameters[6];

    if (resource == NULL || resource->model == NULL) {
        return 0;
    }
    material = nns_model_material_block(resource->model, &material_size);
    if (material == NULL
        || !nns_dict_view(
            (const u8 *)material,
            material_size,
            &material->dict,
            sizeof(u32),
            &material_dictionary)) {
        return 0;
    }
    material_data = nns_material_data_by_index(
        material,
        material_size,
        &material_dictionary,
        material_index);
    if (material_data == NULL
        || Arkeon_NNS_G3dGlbGetLightingState(
            NULL,
            NULL,
            material_colors,
            material_flags,
            polygon_state,
            NULL) != 0) {
        return 0;
    }

    /*
     * Nitro CalcMatAnmResult merges local material colours with global
     * G3D registers according to NNS_G3D_MATFLAG_*: set means retain the
     * material's component; clear means inherit the current global component.
     */
    if (!nns_compose_material_registers(
            material_data,
            material_colors,
            material_flags,
            polygon_state,
            parameters)) {
        return 0;
    }
    polygon_attr = parameters[2];

    if ((polygon_attr & 0x001F0000u) == 0u) {
        return 2; /* Nitro's MAT handler marks alpha-zero materials hidden. */
    }

    parameters[3] = 0x00002B2Au;
    parameters[4] = material_data->texImageParam;
    parameters[5] = material_data->texPlttBase;
    NNS_G3dGeBufferOP_N(0x00293130u, parameters, 6u);
    return 1;
}

int Arkeon_NNS_G3dMaterialStateMergeProbe(void)
{
    NNSG3dResMatData material_data = { 0 };
    const u16 global_colors[4] = {
        0x0111u, 0x0222u, 0x0333u, 0x0444u
    };
    const u32 global_flags[2] = { 1u, 0u };
    const s32 global_polygon[6] = { 5, 2, 1, 0x2A, 0x15, 0x0800 };
    u32 output[3];

    material_data.flag =
        (u16)(0x0040u | 0x0100u | 0x0200u | 0x0800u);
    material_data.diffAmb = 0x01234567u;
    material_data.specEmi = 0x07655432u;
    material_data.polyAttr = 0x09070000u;
    material_data.polyAttrMask = 0x3F1F0000u;

    if (!nns_compose_material_registers(
            &material_data, global_colors, global_flags, global_polygon, output)) {
        return 1;
    }
    if (output[0] != 0x02224567u) {
        return 2;
    }
    if (output[1] != 0x04445432u) {
        return 3;
    }
    if (output[2] != 0x09070865u) {
        return 4;
    }
    return 0;
}

static void write_nitro_u16(u8 *bytes, u16 value)
{
    bytes[0] = (u8)value;
    bytes[1] = (u8)(value >> 8);
}

static void write_nitro_u32(u8 *bytes, u32 value)
{
    bytes[0] = (u8)value;
    bytes[1] = (u8)(value >> 8);
    bytes[2] = (u8)(value >> 16);
    bytes[3] = (u8)(value >> 24);
}

/* One-entry Nitro resource dictionary for the material-binding ABI probe. */
static int initialize_probe_dictionary(
    u8 *owner,
    u32 owner_size,
    u32 dict_offset,
    u16 record_size,
    const void *record,
    const char *name)
{
    u32 entry_offset = 16u;
    u32 total = 4u + record_size;
    u32 names_offset = entry_offset + total;
    u32 dictionary_size = names_offset + 16u;
    size_t name_length = 0;
    NNSG3dResDict *dictionary;

    if (owner == NULL || record == NULL || name == NULL
        || dict_offset > owner_size
        || dictionary_size > owner_size - dict_offset) {
        return 0;
    }
    while (name_length < 16u && name[name_length] != '\0') {
        name_length++;
    }
    if (name_length == 0u || (name_length == 16u && name[16] != '\0')) {
        return 0;
    }

    memset(owner + dict_offset, 0, dictionary_size);
    dictionary = (NNSG3dResDict *)(owner + dict_offset);
    dictionary->revision = 0u;
    dictionary->numEntry = 1u;
    dictionary->sizeDictBlk = (u16)dictionary_size;
    dictionary->dummy_ = 8u;
    dictionary->ofsEntry = (u16)entry_offset;
    write_nitro_u16(owner + dict_offset + entry_offset, record_size);
    write_nitro_u16(owner + dict_offset + entry_offset + 2u, (u16)total);
    memcpy(owner + dict_offset + entry_offset + 4u, record, record_size);
    memcpy(owner + dict_offset + names_offset, name, name_length);
    return 1;
}

/*
 * A compact synthetic model/texture pair exercises the same material lists
 * read by NNS_G3dBindMdlTex and NNS_G3dBindMdlPltt. It validates key addition,
 * four-by-four material UV scaling and the half-sized palette-base rule.
 */
int Arkeon_NNS_G3dMaterialBindProbe(void)
{
    union {
        u32 alignment[256];
        u8 bytes[1024];
    } model_storage = { { 0 } };
    union {
        u32 alignment[64];
        u8 bytes[256];
    } texture_storage = { { 0 } };
    NNSG3dResMdl *model = (NNSG3dResMdl *)model_storage.bytes;
    NNSG3dResMat *material = (NNSG3dResMat *)(model_storage.bytes + 0x80u);
    NNSG3dResMatData *material_data =
        (NNSG3dResMatData *)((u8 *)material + 0x50u);
    NNSG3dResTex *texture = (NNSG3dResTex *)texture_storage.bytes;
    NNSG3dResDictTexData texture_data;
    NNSG3dResDictPlttData palette_data;
    NNSG3dResTexToMatIdx texture_bind;
    NNSG3dResPlttToMatIdx palette_bind;
    u32 material_offset = 0x50u;
    u8 material_offset_bytes[4];
    int stage = 0;

    model->size = 0x400u;
    model->ofsMat = 0x80u;
    model->ofsShp = 0x300u;
    model->info.numMat = 1u;

    material->ofsDictTexToMatList = 0x100u;
    material->ofsDictPlttToMatList = 0x180u;
    write_nitro_u32(material_offset_bytes, material_offset);
    if (!initialize_probe_dictionary(
            (u8 *)material,
            0x280u,
            (u32)offsetof(NNSG3dResMat, dict),
            sizeof(material_offset_bytes),
            material_offset_bytes,
            "probe_mat")) {
        return 1;
    }

    texture_bind.offset = 0x140u;
    texture_bind.numIdx = 1u;
    texture_bind.flag = 0u;
    if (!initialize_probe_dictionary(
            (u8 *)material,
            0x280u,
            material->ofsDictTexToMatList,
            sizeof(texture_bind),
            &texture_bind,
            "probe_tex")) {
        return 2;
    }
    palette_bind.offset = 0x1C0u;
    palette_bind.numIdx = 1u;
    palette_bind.flag = 0u;
    if (!initialize_probe_dictionary(
            (u8 *)material,
            0x280u,
            material->ofsDictPlttToMatList,
            sizeof(palette_bind),
            &palette_bind,
            "probe_pal")) {
        return 3;
    }
    material_data->size = (u16)offsetof(NNSG3dResMatData, effectData);
    material_data->origWidth = 16u;
    material_data->origHeight = 64u;
    model_storage.bytes[0x80u + 0x140u] = 0u;
    model_storage.bytes[0x80u + 0x1C0u] = 0u;

    texture->header.size = sizeof(texture_storage.bytes);
    texture->texInfo.vramKey = 0x00020008u;
    texture->texInfo.ofsDict = 0x3Cu;
    texture->plttInfo.vramKey = 0x00010010u;
    texture->plttInfo.ofsDict = 0x90u;
    texture_data.texImageParam = 0x05200040u;
    texture_data.extraParam = 0x80010020u;
    palette_data.offset = 4u;
    palette_data.flag = 0u;
    if (!initialize_probe_dictionary(
            texture_storage.bytes,
            sizeof(texture_storage.bytes),
            texture->texInfo.ofsDict,
            sizeof(texture_data),
            &texture_data,
            "probe_tex")) {
        return 4;
    }
    if (!initialize_probe_dictionary(
            texture_storage.bytes,
            sizeof(texture_storage.bytes),
            texture->plttInfo.ofsDict,
            sizeof(palette_data),
            &palette_data,
            "probe_pal")) {
        return 5;
    }

    if (!nns_bind_model_texture_list(model, texture, 0)) {
        stage = 6;
        goto done;
    }
    if (!nns_bind_model_texture_list(model, texture, 1)) {
        stage = 7;
        goto done;
    }
    if (material_data->texImageParam != 0x05200048u) {
        stage = 8;
        goto done;
    }
    if (material_data->texPlttBase != 10u) {
        stage = 9;
        goto done;
    }
    if (material_data->magW != 0x2000 || material_data->magH != 0x0800) {
        stage = 10;
        goto done;
    }
    if (((NNSG3dResTexToMatIdx *)(void *)((u8 *)material + 0x100u
            + 16u + 4u))->flag != 1u) {
        stage = 11;
        goto done;
    }
    if (((NNSG3dResPlttToMatIdx *)(void *)((u8 *)material + 0x180u
            + 16u + 4u))->flag != 1u) {
        stage = 12;
        goto done;
    }
    if (!nns_modify_model_material_flag(model, 0x0040u, FALSE)) {
        stage = 13;
        goto done;
    }
    if ((material_data->flag & 0x0040u) != 0u) {
        stage = 14;
        goto done;
    }
    if (!nns_modify_model_polygon_attr_mask(model, 0x001F0000u, TRUE)) {
        stage = 15;
        goto done;
    }
    if ((material_data->polyAttrMask & 0x001F0000u) == 0u) {
        stage = 16;
        goto done;
    }

    {
        const u16 global_colors[4] = { 0x0111u, 0x0222u, 0x0333u, 0x0444u };
        const u32 global_flags[2] = { 1u, 0u };
        const s32 global_polygon[6] = { 5, 2, 1, 0x2A, 0x15, 0x0800 };
        u32 composed[3];

        material_data->flag =
            (u16)(0x0040u | 0x0100u | 0x0200u | 0x0800u);
        material_data->diffAmb = 0x01234567u;
        material_data->specEmi = 0x07655432u;
        material_data->polyAttr = 0x09070000u;
        material_data->polyAttrMask = 0x3F1F0000u;

        if (!nns_compose_material_registers(
                material_data, global_colors, global_flags,
                global_polygon, composed)) {
            stage = 17;
            goto done;
        }
        if (composed[0] != 0x02224567u) {
            stage = 18;
            goto done;
        }
        if (composed[1] != 0x04445432u) {
            stage = 19;
            goto done;
        }
        if (composed[2] != 0x09070865u) {
            stage = 20;
            goto done;
        }
    }

done:
    return stage;
}

NNSG3dResTex *NNS_G3dGetTex(const NNSG3dResFileHeader *header)
{
    const u8 *bytes = (const u8 *)header;
    u32 file_size;
    u32 header_size;
    u32 block_count;
    u32 block_table_size;
    u32 table_end;
    u32 index;

    /*
     * Texture-only BTX0 members are valid inputs too; unlike GetMdlSet, this
     * API must not require an NSBMD sidecar in the model registry.
     *
     * Resolve TEX0 only through the outer Nitro file's block-offset table.
     * Scanning arbitrary payload bytes for the four-character tag can mistake
     * embedded strings or texture data for a real resource block.
     */
    if (header == NULL
        || (memcmp(bytes, "BMD0", 4u) != 0
            && memcmp(bytes, "BTX0", 4u) != 0)) {
        return NULL;
    }

    file_size = read_nitro_u32(bytes + 8u);
    header_size = read_nitro_u16(bytes + 12u);
    block_count = read_nitro_u16(bytes + 14u);
    if (file_size < sizeof(NNSG3dResFileHeader)
        || file_size > 64u * 1024u * 1024u
        || header_size < sizeof(NNSG3dResFileHeader)
        || header_size > file_size
        || block_count == 0u
        || block_count > 8u) {
        return NULL;
    }

    block_table_size = block_count * sizeof(u32);
    if (block_table_size > file_size - header_size) {
        return NULL;
    }
    table_end = header_size + block_table_size;

    for (index = 0; index < block_count; index++) {
        u32 block_offset = read_nitro_u32(
            bytes + header_size + index * sizeof(u32));
        u32 block_size;

        if ((block_offset & 3u) != 0u
            || block_offset < table_end
            || block_offset > file_size
            || sizeof(NNSG3dResDataBlockHeader) > file_size - block_offset) {
            continue;
        }
        if (memcmp(bytes + block_offset, "TEX0", 4u) != 0) {
            continue;
        }

        block_size = read_nitro_u32(bytes + block_offset + 4u);
        if (block_size >= sizeof(NNSG3dResTex)
            && block_size <= file_size - block_offset) {
            return (NNSG3dResTex *)(bytes + block_offset);
        }
    }
    return NULL;
}

/*
 * Nitro's TEX0 size fields count 8-byte units. The required byte count is
 * therefore exactly the stored u16 multiplied by eight.
 */
u32 NNS_G3dTexGetRequiredSize(const NNSG3dResTex *texture)
{
    return texture != NULL ? (u32)texture->texInfo.sizeTex << 3 : 0u;
}

u32 NNS_G3dTex4x4GetRequiredSize(const NNSG3dResTex *texture)
{
    return texture != NULL ? (u32)texture->tex4x4Info.sizeTex << 3 : 0u;
}

u32 NNS_G3dPlttGetRequiredSize(const NNSG3dResTex *texture)
{
    return texture != NULL ? (u32)texture->plttInfo.sizePltt << 3 : 0u;
}

/*
 * The original Nitro implementation writes these keys only when non-zero.
 * The key bit layout is owned by the GFD allocator; these APIs only publish
 * allocator-produced values into their TEX0 fields.
 */
void NNS_G3dTexSetTexKey(
    NNSG3dResTex *texture,
    NNSGfdTexKey textureKey,
    NNSGfdTexKey texture4x4Key)
{
    if (texture == NULL) {
        return;
    }
    if (textureKey != 0u) {
        texture->texInfo.vramKey = textureKey;
    }
    if (texture4x4Key != 0u) {
        texture->tex4x4Info.vramKey = texture4x4Key;
    }
}

void NNS_G3dPlttSetPlttKey(NNSG3dResTex *texture, NNSGfdPlttKey paletteKey)
{
    if (texture != NULL && paletteKey != 0u) {
        texture->plttInfo.vramKey = paletteKey;
    }
}

/*
 * Return the allocator-owned keys embedded in TEX0 and clear their live state.
 * Easy3DModel_Release owns the corresponding GFD free calls; the resource
 * adapter only detaches the keys and resets Nitro's loaded flags.
 */
void NNS_G3dTexReleaseTexKey(
    NNSG3dResTex *texture,
    NNSG3dTexKey *textureKey,
    NNSG3dTexKey *texture4x4Key)
{
    if (textureKey != NULL) {
        *textureKey = 0u;
    }
    if (texture4x4Key != NULL) {
        *texture4x4Key = 0u;
    }
    if (texture == NULL) {
        return;
    }

    if (textureKey != NULL) {
        *textureKey = texture->texInfo.vramKey;
    }
    if (texture4x4Key != NULL) {
        *texture4x4Key = texture->tex4x4Info.vramKey;
    }
    texture->texInfo.vramKey = 0u;
    texture->tex4x4Info.vramKey = 0u;
    texture->texInfo.flag = (u16)(texture->texInfo.flag & ~1u);
    texture->tex4x4Info.flag = (u16)(texture->tex4x4Info.flag & ~1u);
}

NNSG3dPlttKey NNS_G3dPlttReleasePlttKey(NNSG3dResTex *texture)
{
    NNSG3dPlttKey key;
    if (texture == NULL) {
        return 0u;
    }
    key = texture->plttInfo.vramKey;
    texture->plttInfo.vramKey = 0u;
    texture->plttInfo.flag = (u16)(texture->plttInfo.flag & ~1u);
    return key;
}

/* Unit-test probe for the full Easy3D texture/palette key release contract. */
int Arkeon_NNS_G3dTextureKeyReleaseProbe(void)
{
    NNSG3dResTex texture;
    NNSG3dTexKey texture_key = 0u;
    NNSG3dTexKey texture4x4_key = 0u;
    NNSG3dPlttKey palette_key;

    memset(&texture, 0, sizeof(texture));
    texture.texInfo.vramKey = 0x00010004u;
    texture.tex4x4Info.vramKey = 0x80020008u;
    texture.plttInfo.vramKey = 0x00030010u;
    texture.texInfo.flag = 0x0005u;
    texture.tex4x4Info.flag = 0x0009u;
    texture.plttInfo.flag = 0x0011u;

    NNS_G3dTexReleaseTexKey(&texture, &texture_key, &texture4x4_key);
    if (texture_key != 0x00010004u || texture4x4_key != 0x80020008u) {
        return 1;
    }
    if (texture.texInfo.vramKey != 0u || texture.tex4x4Info.vramKey != 0u
        || texture.texInfo.flag != 0x0004u || texture.tex4x4Info.flag != 0x0008u) {
        return 2;
    }

    palette_key = NNS_G3dPlttReleasePlttKey(&texture);
    if (palette_key != 0x00030010u || texture.plttInfo.vramKey != 0u
        || texture.plttInfo.flag != 0x0010u) {
        return 3;
    }

    texture_key = 99u;
    texture4x4_key = 101u;
    NNS_G3dTexReleaseTexKey(NULL, &texture_key, &texture4x4_key);
    if (texture_key != 0u || texture4x4_key != 0u) {
        return 4;
    }
    return 0;
}


/*
 * Host-side validation keeps the original Nitro offsets and flags, but refuses
 * malformed TEX0 spans and VRAM destinations that are not fully mapped in the
 * active ARM9 session. The upload itself stays synchronous like the DS API.
 */
static int texture_resource_span_is_valid(
    const NNSG3dResTex *texture,
    u32 offset,
    u32 length)
{
    u32 block_size;

    if (texture == NULL) {
        return 0;
    }
    block_size = texture->header.size;
    if (block_size < sizeof(NNSG3dResTex)
        || block_size > 64u * 1024u * 1024u
        || offset > block_size
        || length > block_size - offset) {
        return 0;
    }
    return 1;
}

static int texture_vram_span_is_mapped(u32 offset, u32 length)
{
    return sTextureRangeCallback != NULL
        && sTextureRangeCallback(offset, length) != 0;
}

static int texture_palette_vram_span_is_mapped(u32 offset, u32 length)
{
    return sPaletteRangeCallback != NULL
        && sPaletteRangeCallback(offset, length) != 0;
}

static int texture_vram_write(u32 offset, const void *source, u32 length)
{
    return sTextureWriteCallback != NULL
        && sTextureWriteCallback(offset, source, length) != 0;
}

static int texture_palette_vram_write(
    u32 offset,
    const void *source,
    u32 length)
{
    return sPaletteWriteCallback != NULL
        && sPaletteWriteCallback(offset, source, length) != 0;
}

/*
 * Upload both normal and 4x4-compressed texture payloads. The compressed path
 * includes the auxiliary palette-index bytes in the second hardware bank;
 * its target address is the Nitro 4x4 remap, not a contiguous append.
 */
void NNS_G3dTexLoad(NNSG3dResTex *texture, u32 execute)
{
    u32 texture_size;
    u32 texture_offset;
    u32 compressed_size;
    u32 compressed_offset;
    u32 compressed_palette_offset;
    u32 compressed_palette_size;
    u32 compressed_palette_destination;
    u32 compressed_key_high;
    u32 compressed_destination;
    int normal_ready = 0;
    int compressed_ready = 0;

    if (texture == NULL
        || texture->header.size < sizeof(NNSG3dResTex)
        || texture->header.size > 64u * 1024u * 1024u) {
        record_texture_failure();
        return;
    }
    texture_size = (u32)texture->texInfo.sizeTex << 3;
    texture_offset = (texture->texInfo.vramKey << 16) >> 13;
    if (texture_size == 0u) {
        normal_ready = 1;
    } else if (texture_resource_span_is_valid(
                   texture, texture->texInfo.ofsTex, texture_size)
        && texture_vram_span_is_mapped(texture_offset, texture_size)) {
        normal_ready = 1;
    } else {
        record_texture_failure();
    }

    compressed_size = (u32)texture->tex4x4Info.sizeTex << 3;
    compressed_offset = texture->tex4x4Info.ofsTex;
    compressed_palette_offset = texture->tex4x4Info.ofsTexPlttIdx;
    compressed_palette_size = compressed_size >> 1;
    compressed_key_high = texture->tex4x4Info.vramKey << 16;
    compressed_destination = compressed_key_high >> 13;
    compressed_palette_destination =
        (((compressed_key_high >> 13) & 0x1FFFFu) >> 1)
        + 0x20000u
        + ((compressed_destination & 0x40000u) >> 2);
    if (compressed_size == 0u) {
        compressed_ready = 1;
    } else if (texture_resource_span_is_valid(
                   texture, compressed_offset, compressed_size)
        && texture_resource_span_is_valid(
            texture, compressed_palette_offset, compressed_palette_size)
        && texture_vram_span_is_mapped(compressed_destination, compressed_size)
        && texture_vram_span_is_mapped(
            compressed_palette_destination, compressed_palette_size)) {
        compressed_ready = 1;
    } else {
        record_texture_failure();
    }

    (void)execute; /* Begin/End are a synchronous no-op on the host. */

    if (texture_size != 0u && normal_ready != 0) {
        if (texture_vram_write(
                texture_offset,
                (const u8 *)texture + texture->texInfo.ofsTex,
                texture_size)) {
            texture->texInfo.flag = (u16)(texture->texInfo.flag | 1u);
        } else {
            record_texture_failure();
        }
    }

    if (compressed_size != 0u && compressed_ready != 0) {
        int compressed_written = texture_vram_write(
            compressed_destination,
            (const u8 *)texture + compressed_offset,
            compressed_size);
        if (compressed_written != 0) {
            compressed_written = texture_vram_write(
                compressed_palette_destination,
                (const u8 *)texture + compressed_palette_offset,
                compressed_palette_size);
        }
        if (compressed_written != 0) {
            texture->tex4x4Info.flag =
                (u16)(texture->tex4x4Info.flag | 1u);
        } else {
            record_texture_failure();
        }
    }

}

/* Upload the palette block at ofsPlttData and preserve Nitro's loaded flag. */
void NNS_G3dPlttLoad(NNSG3dResTex *texture, BOOL execute)
{
    u32 palette_size;
    u32 palette_offset;

    if (texture == NULL
        || texture->header.size < sizeof(NNSG3dResTex)
        || texture->header.size > 64u * 1024u * 1024u) {
        record_texture_failure();
        return;
    }

    palette_size = (u32)texture->plttInfo.sizePltt << 3;
    palette_offset = (texture->plttInfo.vramKey & 0xFFFFu) << 3;

    (void)execute; /* Palette upload is synchronous on the host. */

    if (palette_size != 0u) {
        if (texture_resource_span_is_valid(
                texture, texture->plttInfo.ofsPlttData, palette_size)
            && texture_palette_vram_span_is_mapped(
                palette_offset, palette_size)
            && texture_palette_vram_write(
                palette_offset,
                (const u8 *)texture + texture->plttInfo.ofsPlttData,
                palette_size)) {
            texture->plttInfo.flag =
                (u16)(texture->plttInfo.flag | 1u);
        } else {
            record_texture_failure();
        }
    } else {
        texture->plttInfo.flag = (u16)(texture->plttInfo.flag | 1u);
    }
}

#define ARKEON_NNS_G3D_RESPLTT_USEPLTT4 0x8000u

static void release_default_setup_keys(
    NNSG3dResTex *texture,
    NNSGfdTexKey texture_key,
    NNSGfdTexKey texture4x4_key,
    NNSGfdPlttKey palette_key)
{
    if (texture_key != 0u) {
        (void)NNS_GfdFreeTexVram(texture_key);
    }
    if (texture4x4_key != 0u) {
        (void)NNS_GfdFreeTexVram(texture4x4_key);
    }
    if (palette_key != 0u) {
        (void)NNS_GfdFreePlttVram(palette_key);
    }
    if (texture != NULL) {
        texture->texInfo.vramKey = 0u;
        texture->tex4x4Info.vramKey = 0u;
        texture->plttInfo.vramKey = 0u;
        texture->texInfo.flag = (u16)(texture->texInfo.flag & ~1u);
        texture->tex4x4Info.flag =
            (u16)(texture->tex4x4Info.flag & ~1u);
        texture->plttInfo.flag = (u16)(texture->plttInfo.flag & ~1u);
    }
}

/*
 * Nitro's default resource setup: recognize supported G3D resource signatures,
 * allocate normal/compressed texture and palette keys, upload all TEX0 spans,
 * and bind a BMD0 model set to the TEX0 dictionaries. Each allocation remains
 * owned by the active guest session; failures release every key acquired in
 * this call and leave the resource's keys/loaded bits cleared.
 */
BOOL NNS_G3dResDefaultSetup(void *resource_data)
{
    NNSG3dResFileHeader *header = (NNSG3dResFileHeader *)resource_data;
    NNSG3dResTex *texture;
    NNSGfdTexKey texture_key = 0u;
    NNSGfdTexKey texture4x4_key = 0u;
    NNSGfdPlttKey palette_key = 0u;
    u32 texture_size;
    u32 texture4x4_size;
    u32 palette_size;

    if (header == NULL) {
        return FALSE;
    }

    if (memcmp(header->signature, "BVA0", 4u) == 0
        || memcmp(header->signature, "BMA0", 4u) == 0
        || memcmp(header->signature, "BCA0", 4u) == 0
        || memcmp(header->signature, "BTA0", 4u) == 0
        || memcmp(header->signature, "BTP0", 4u) == 0) {
        return TRUE;
    }
    if (memcmp(header->signature, "BMD0", 4u) != 0
        && memcmp(header->signature, "BTX0", 4u) != 0) {
        return FALSE;
    }
    if (header->fileSize < sizeof(NNSG3dResFileHeader)
        || header->fileSize > 64u * 1024u * 1024u) {
        record_model_failure();
        return FALSE;
    }

    texture = NNS_G3dGetTex(header);
    if (texture == NULL) {
        /* A valid model-only BMD0 may not contain a TEX0 block. */
        if (memcmp(header->signature, "BMD0", 4u) == 0) {
            (void)NNS_G3dGetMdlSet(header);
            return TRUE;
        }
        return TRUE;
    }

    texture_size = NNS_G3dTexGetRequiredSize(texture);
    texture4x4_size = NNS_G3dTex4x4GetRequiredSize(texture);
    palette_size = NNS_G3dPlttGetRequiredSize(texture);

    /* Already uploaded: keep the existing keys and only finish model binding. */
    if ((texture_size == 0u || (texture->texInfo.flag & 1u) != 0u)
        && (texture4x4_size == 0u || (texture->tex4x4Info.flag & 1u) != 0u)
        && (palette_size == 0u || (texture->plttInfo.flag & 1u) != 0u)) {
        if (memcmp(header->signature, "BMD0", 4u) == 0) {
            NNSG3dResMdlSet *model_set = NNS_G3dGetMdlSet(header);
            return model_set != NULL
                && NNS_G3dBindMdlSet(model_set, texture);
        }
        return TRUE;
    }

    /* A partial upload from outside this setup path must not allocate again. */
    if ((texture->texInfo.flag & 1u) != 0u
        || (texture->tex4x4Info.flag & 1u) != 0u
        || (texture->plttInfo.flag & 1u) != 0u) {
        record_texture_failure();
        return FALSE;
    }

    texture->texInfo.vramKey = 0u;
    texture->tex4x4Info.vramKey = 0u;
    texture->plttInfo.vramKey = 0u;
    texture->texInfo.flag = (u16)(texture->texInfo.flag & ~1u);
    texture->tex4x4Info.flag = (u16)(texture->tex4x4Info.flag & ~1u);
    texture->plttInfo.flag = (u16)(texture->plttInfo.flag & ~1u);

    if (texture_size != 0u) {
        texture_key = NNS_GfdAllocTexVram(texture_size, FALSE, 0u);
        if (texture_key == NNS_GFD_ALLOC_ERROR_TEXKEY) {
            release_default_setup_keys(texture, texture_key, texture4x4_key, palette_key);
            return FALSE;
        }
    }
    if (texture4x4_size != 0u) {
        texture4x4_key = NNS_GfdAllocTexVram(texture4x4_size, TRUE, 0u);
        if (texture4x4_key == NNS_GFD_ALLOC_ERROR_TEXKEY) {
            release_default_setup_keys(texture, texture_key, texture4x4_key, palette_key);
            return FALSE;
        }
    }
    if (palette_size != 0u) {
        palette_key = NNS_GfdAllocPlttVram(
            palette_size,
            (texture->tex4x4Info.flag & ARKEON_NNS_G3D_RESPLTT_USEPLTT4) != 0u,
            0u);
        if (palette_key == NNS_GFD_ALLOC_ERROR_PLTTKEY) {
            release_default_setup_keys(texture, texture_key, texture4x4_key, palette_key);
            return FALSE;
        }
    }

    NNS_G3dTexSetTexKey(texture, texture_key, texture4x4_key);
    NNS_G3dPlttSetPlttKey(texture, palette_key);

    NNS_G3dTexLoad(texture, TRUE);
    NNS_G3dPlttLoad(texture, TRUE);
    if ((texture_size != 0u && (texture->texInfo.flag & 1u) == 0u)
        || (texture4x4_size != 0u
            && (texture->tex4x4Info.flag & 1u) == 0u)
        || (palette_size != 0u && (texture->plttInfo.flag & 1u) == 0u)) {
        release_default_setup_keys(texture, texture_key, texture4x4_key, palette_key);
        return FALSE;
    }

    if (memcmp(header->signature, "BMD0", 4u) == 0) {
        NNSG3dResMdlSet *model_set = NNS_G3dGetMdlSet(header);
        if (model_set == NULL || !NNS_G3dBindMdlSet(model_set, texture)) {
            release_default_setup_keys(texture, texture_key, texture4x4_key, palette_key);
            return FALSE;
        }
    }
    return TRUE;
}


/* Deterministic fixed-point probes for camera-facing NNS billboards. */
static int nns_model_probe_near(fx32 actual, fx32 expected, fx32 tolerance)
{
    int64_t difference = (int64_t)actual - expected;
    if (difference < 0) difference = -difference;
    return difference <= tolerance;
}

static int nns_model_probe_transformed_row(
    const fx32 matrix[16], u32 row,
    const fx32 rotation[9], const fx32 scale[3],
    const fx32 expected[3])
{
    fx32 local[3] = {
        matrix[row * 4u], matrix[row * 4u + 1u], matrix[row * 4u + 2u]
    };
    fx32 transformed[3];
    u32 axis;
    nns_model_transform_base_direction(local, rotation, scale, transformed);
    for (axis = 0; axis < 3u; axis++) {
        if (!nns_model_probe_near(transformed[axis], expected[axis], 4)) return 0;
    }
    return 1;
}

int Arkeon_Pokeplatinum_NnsG3dBillboardProbe(void)
{
    fx32 view[16] = {
        FX32_ONE, 0, 0, 0, 0, FX32_ONE, 0, 0,
        0, 0, FX32_ONE, 0, 0, 0, 0, FX32_ONE
    };
    fx32 camera[3] = {0, 0, 10 * FX32_ONE};
    fx32 rotation[9] = {
        FX32_ONE, 0, 0, 0, FX32_ONE, 0, 0, 0, FX32_ONE
    };
    fx32 translation[3] = {0, 0, 0};
    fx32 scale[3] = {FX32_ONE, FX32_ONE, FX32_ONE};
    fx32 node[16] = {
        0, 0, -2 * FX32_ONE, 0,
        0, 3 * FX32_ONE, 0, 0,
        4 * FX32_ONE, 0, 0, 0,
        5 * FX32_ONE, 6 * FX32_ONE, 7 * FX32_ONE, FX32_ONE
    };
    fx32 output[16];
    fx32 expected[3];
    u32 index;

    if (!nns_model_build_billboard_matrix(
            node, 1u, view, camera, rotation, translation, scale, output)) return 1;
    if (output[0] != 2 * FX32_ONE || output[1] != 0 || output[2] != 0
        || output[4] != 0 || output[5] != 3 * FX32_ONE || output[6] != 0
        || output[8] != 0 || output[9] != 0 || output[10] != 4 * FX32_ONE
        || output[12] != 5 * FX32_ONE
        || output[13] != 6 * FX32_ONE
        || output[14] != 7 * FX32_ONE) return 2;

    /* A quarter-turn camera yaw must rotate BB axes in world space. */
    view[0] = 0; view[1] = 0; view[2] = -FX32_ONE;
    view[4] = 0; view[5] = FX32_ONE; view[6] = 0;
    view[8] = FX32_ONE; view[9] = 0; view[10] = 0;
    if (!nns_model_build_billboard_matrix(
            node, 1u, view, camera, rotation, translation, scale, output)) return 15;
    if (output[0] != 0 || output[1] != 0 || output[2] != 2 * FX32_ONE
        || output[4] != 0 || output[5] != 3 * FX32_ONE || output[6] != 0
        || output[8] != -4 * FX32_ONE || output[9] != 0 || output[10] != 0) return 16;

    /* Restore identity view before exercising the BBY world-up path. */
    view[0] = FX32_ONE; view[1] = 0; view[2] = 0;
    view[4] = 0; view[5] = FX32_ONE; view[6] = 0;
    view[8] = 0; view[9] = 0; view[10] = FX32_ONE;

    /* BBY faces the camera on XZ while keeping the world-up axis vertical. */
    node[12] = 0; node[13] = 0; node[14] = 0;
    camera[0] = 3 * FX32_ONE; camera[1] = 5 * FX32_ONE; camera[2] = 4 * FX32_ONE;
    if (!nns_model_build_billboard_matrix(
            node, 2u, view, camera, rotation, translation, scale, output)) return 3;
    expected[0] = 2 * 3276; expected[1] = 0; expected[2] = -2 * 2457;
    if (!nns_model_probe_near(output[0], expected[0], 2)
        || !nns_model_probe_near(output[1], expected[1], 2)
        || !nns_model_probe_near(output[2], expected[2], 2)
        || output[5] != 3 * FX32_ONE
        || !nns_model_probe_near(output[8], 4 * 2457, 2)
        || !nns_model_probe_near(output[9], 0, 2)
        || !nns_model_probe_near(output[10], 4 * 3276, 2)) return 4;

    /* A rotated, non-uniform global base SRT must preserve camera axes. */
    rotation[0] = 0; rotation[1] = 0; rotation[2] = -FX32_ONE;
    rotation[3] = 0; rotation[4] = FX32_ONE; rotation[5] = 0;
    rotation[6] = FX32_ONE; rotation[7] = 0; rotation[8] = 0;
    translation[0] = 10 * FX32_ONE;
    translation[1] = 20 * FX32_ONE;
    translation[2] = 30 * FX32_ONE;
    scale[0] = 2 * FX32_ONE; scale[1] = FX32_ONE; scale[2] = FX32_ONE / 2;
    camera[0] = 13 * FX32_ONE; camera[1] = 25 * FX32_ONE; camera[2] = 34 * FX32_ONE;
    node[0] = 2 * FX32_ONE; node[1] = 0; node[2] = 0;
    node[4] = 0; node[5] = 3 * FX32_ONE; node[6] = 0;
    node[8] = 0; node[9] = 0; node[10] = 4 * FX32_ONE;
    if (!nns_model_build_billboard_matrix(
            node, 1u, view, camera, rotation, translation, scale, output)) return 5;
    expected[0] = 2 * FX32_ONE; expected[1] = 0; expected[2] = 0;
    if (!nns_model_probe_transformed_row(output, 0u, rotation, scale, expected)) return 6;
    expected[0] = 0; expected[1] = 3 * FX32_ONE; expected[2] = 0;
    if (!nns_model_probe_transformed_row(output, 1u, rotation, scale, expected)) return 7;
    expected[0] = 0; expected[1] = 0; expected[2] = 4 * FX32_ONE;
    if (!nns_model_probe_transformed_row(output, 2u, rotation, scale, expected)) return 8;

    if (!nns_model_build_billboard_matrix(
            node, 2u, view, camera, rotation, translation, scale, output)) return 9;
    expected[0] = 2 * 3276; expected[1] = 0; expected[2] = -2 * 2457;
    if (!nns_model_probe_transformed_row(output, 0u, rotation, scale, expected)) return 10;
    expected[0] = 0; expected[1] = 3 * FX32_ONE; expected[2] = 0;
    if (!nns_model_probe_transformed_row(output, 1u, rotation, scale, expected)) return 11;
    expected[0] = 4 * 2457; expected[1] = 0; expected[2] = 4 * 3276;
    if (!nns_model_probe_transformed_row(output, 2u, rotation, scale, expected)) return 12;

    for (index = 0; index < 16u; index++) output[index] = INT32_MIN;
    scale[1] = 0;
    if (nns_model_build_billboard_matrix(
            node, 1u, view, camera, rotation, translation, scale, output)) return 13;
    for (index = 0; index < 16u; index++) {
        if (output[index] != INT32_MIN) return 14;
    }
    return 0;
}
