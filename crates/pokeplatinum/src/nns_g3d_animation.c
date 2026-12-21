#include <nitro.h>
#include <nnsys.h>

#include <limits.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define ARKEON_NNS_ANIM_MAX_FILE_SIZE (64u * 1024u * 1024u)
#define ARKEON_NNS_ANMOBJ_MAPDATA_MAX 255u
#define ARKEON_NNS_ANMOBJ_MAPDATA_EXIST 0x0100u

typedef struct ArkeonNnsAllocatorFunctions {
    void *(*allocate)(NNSFndAllocator *allocator, u32 size);
    void (*release)(NNSFndAllocator *allocator, void *memory);
} ArkeonNnsAllocatorFunctions;

typedef struct ArkeonNnsAllocatorLayout {
    const ArkeonNnsAllocatorFunctions *functions;
    void *heap;
    u32 heap_parameter_1;
    u32 heap_parameter_2;
} ArkeonNnsAllocatorLayout;

typedef struct ArkeonNnsAnimationResource {
    const u8 *file;
    const u8 *animation;
    u32 file_size;
    u32 animation_index;
    u8 category;
    struct ArkeonNnsAnimationResource *next;
} ArkeonNnsAnimationResource;

typedef struct ArkeonNnsAnimationSidecar {
    NNSG3dAnmObj *object;
    NNSG3dResMdl *model;
    NNSG3dRenderObj *owner;
    const u8 *resource_file;
    void *bca_handle;
    void *bta_handle;
    struct ArkeonNnsAnimationSidecar *next;
} ArkeonNnsAnimationSidecar;

static ArkeonNnsAnimationResource *sAnimationResources;
static ArkeonNnsAnimationSidecar *sAnimationSidecars;
static u32 sAnimationFailures;

extern u32 arkeon_eidos_model_node_count(const void *handle);
extern void *Arkeon_NNS_G3dGetEidosModelHandle(NNSG3dResMdl *model);
extern void *Arkeon_NNS_G3dBcaCreate(
    void *model,
    const u8 *bytes,
    size_t length,
    u32 animation_index
);
extern int32_t Arkeon_NNS_G3dBcaCopyMapData(
    const void *handle,
    u16 *output,
    u32 capacity
);
extern int32_t Arkeon_NNS_G3dBcaGetNumFrame(const void *handle);
extern int32_t Arkeon_NNS_G3dBcaApplyFrame(void *handle, fx32 frame);
extern int32_t Arkeon_NNS_G3dBcaRestore(void *handle);
extern void Arkeon_NNS_G3dBcaDestroy(void *handle);
extern void *Arkeon_NNS_G3dBtaCreate(
    const u8 *bytes,
    size_t length,
    u32 animation_index
);
extern u32 Arkeon_NNS_G3dBtaMaterialCount(const void *handle);
extern int32_t Arkeon_NNS_G3dBtaGetNumFrame(const void *handle);
extern int32_t Arkeon_NNS_G3dBtaCopyMaterialName(
    const void *handle,
    u32 material_index,
    u8 output[16]
);
extern int32_t Arkeon_NNS_G3dBtaSampleMaterial(
    const void *handle,
    u32 material_index,
    u16 frame,
    ArkeonNnsBtaTexSrtSample *output
);
extern void Arkeon_NNS_G3dBtaDestroy(void *handle);

static void record_animation_failure(void)
{
    if (sAnimationFailures != UINT32_MAX) {
        sAnimationFailures++;
    }
}

static u16 read_u16(const u8 *bytes)
{
    return (u16)((u16)bytes[0] | ((u16)bytes[1] << 8));
}

static u32 read_u32(const u8 *bytes)
{
    return (u32)bytes[0]
        | ((u32)bytes[1] << 8)
        | ((u32)bytes[2] << 16)
        | ((u32)bytes[3] << 24);
}

static int range_is_valid(u32 total, u32 offset, u32 length)
{
    return offset <= total && length <= total - offset;
}

static ArkeonNnsAnimationResource *find_animation_resource(const void *animation)
{
    ArkeonNnsAnimationResource *resource;
    for (resource = sAnimationResources; resource != NULL; resource = resource->next) {
        if (resource->animation == (const u8 *)animation) {
            return resource;
        }
    }
    return NULL;
}

static ArkeonNnsAnimationSidecar *find_animation_sidecar(const NNSG3dAnmObj *object)
{
    ArkeonNnsAnimationSidecar *sidecar;
    for (sidecar = sAnimationSidecars; sidecar != NULL; sidecar = sidecar->next) {
        if (sidecar->object == object) {
            return sidecar;
        }
    }
    return NULL;
}

static void unlink_from_render_object(ArkeonNnsAnimationSidecar *sidecar)
{
    NNSG3dAnmObj **lists[3];
    u32 list_index;
    if (sidecar == NULL || sidecar->owner == NULL || sidecar->object == NULL) {
        return;
    }

    lists[0] = &sidecar->owner->anmMat;
    lists[1] = &sidecar->owner->anmJnt;
    lists[2] = &sidecar->owner->anmVis;
    for (list_index = 0; list_index < 3u; list_index++) {
        NNSG3dAnmObj **link = lists[list_index];
        while (*link != NULL) {
            if (*link == sidecar->object) {
                *link = sidecar->object->next;
                sidecar->object->next = NULL;
                break;
            }
            link = &(*link)->next;
        }
    }
    sidecar->owner = NULL;
}

static void destroy_animation_sidecar(
    ArkeonNnsAnimationSidecar *sidecar,
    int restore_pose)
{
    if (sidecar == NULL) {
        return;
    }
    unlink_from_render_object(sidecar);
    if (sidecar->bca_handle != NULL) {
        if (restore_pose != 0 && Arkeon_NNS_G3dBcaRestore(sidecar->bca_handle) != 0) {
            record_animation_failure();
        }
        Arkeon_NNS_G3dBcaDestroy(sidecar->bca_handle);
        sidecar->bca_handle = NULL;
    }
    if (sidecar->bta_handle != NULL) {
        Arkeon_NNS_G3dBtaDestroy(sidecar->bta_handle);
        sidecar->bta_handle = NULL;
    }
    free(sidecar);
}

static u32 animation_object_allocation_size(
    const void *animation,
    const NNSG3dResMdl *model)
{
    const u8 *bytes = (const u8 *)animation;
    u32 map_count;
    u32 size;
    if (bytes == NULL || model == NULL) {
        return 0;
    }
    if (bytes[0] == (u8)'J' || bytes[0] == (u8)'V') {
        map_count = model->info.numNode;
    } else if (bytes[0] == (u8)'M') {
        map_count = model->info.numMat;
    } else {
        return 0;
    }
    size = (u32)sizeof(NNSG3dAnmObj);
    if (map_count > (UINT32_MAX - size) / sizeof(u16)) {
        return 0;
    }
    size += map_count * (u32)sizeof(u16);
    return size & ~3u;
}

/*
 * Lookup in a Nitro BCA0/JNT0 or BTA0/SRT0 resource set. The data records in
 * the dictionary contain offsets relative to the matching animation block.
 * The full file pointer is kept so the bounded Rust parser can read the
 * complete container when NNS_G3dAnmObjInit is called.
 */
void *NNS_G3dGetAnmByIdx(const void *resource_pointer, u32 index)
{
    const u8 *file = (const u8 *)resource_pointer;
    u32 file_size;
    u32 header_size;
    u32 block_count;
    u32 expected_block;
    u8 category;
    u32 block_index;
    const u8 *selected_block = NULL;
    u32 selected_block_size = 0;
    const u8 *dict;
    u32 dict_entries;
    u32 dict_size;
    u32 dict_entry_offset;
    const u8 *entry;
    u32 record_size;
    u32 record_offset;
    u32 animation_offset;
    const u8 *animation;

    if (file == NULL) {
        return NULL;
    }
    if (memcmp(file, "BCA0", 4) == 0) {
        expected_block = 0x30544E4Au; /* Nitro constant '0TNJ'; bytes JNT0. */
        category = (u8)'J';
    } else if (memcmp(file, "BTA0", 4) == 0) {
        expected_block = 0x30545253u; /* Nitro constant '0TRS'; bytes SRT0. */
        category = (u8)'M';
    } else {
        return NULL;
    }

    if (read_u16(file + 4u) != 0xFEFFu) {
        record_animation_failure();
        return NULL;
    }
    file_size = read_u32(file + 8u);
    header_size = read_u16(file + 12u);
    block_count = read_u16(file + 14u);
    if (file_size < 16u || file_size > ARKEON_NNS_ANIM_MAX_FILE_SIZE
        || header_size < 16u || header_size > file_size
        || block_count == 0u || block_count > 64u
        || !range_is_valid(file_size, header_size, block_count * 4u)) {
        record_animation_failure();
        return NULL;
    }

    for (block_index = 0; block_index < block_count; block_index++) {
        u32 block_offset = read_u32(file + header_size + block_index * 4u);
        u32 block_size;
        if ((block_offset & 3u) != 0u
            || block_offset < header_size + block_count * 4u
            || !range_is_valid(file_size, block_offset, 8u)) {
            record_animation_failure();
            return NULL;
        }
        block_size = read_u32(file + block_offset + 4u);
        if (!range_is_valid(file_size, block_offset, block_size) || block_size < 16u) {
            record_animation_failure();
            return NULL;
        }
        if (read_u32(file + block_offset) == expected_block) {
            selected_block = file + block_offset;
            selected_block_size = block_size;
            break;
        }
    }
    if (selected_block == NULL) {
        record_animation_failure();
        return NULL;
    }

    dict = selected_block + 8u;
    if (!range_is_valid(selected_block_size, 8u, 8u)) {
        record_animation_failure();
        return NULL;
    }
    dict_entries = dict[1];
    dict_size = read_u16(dict + 2u);
    dict_entry_offset = read_u16(dict + 6u);
    if (dict_entries == 0u || index >= dict_entries
        || dict_size < 12u || dict_size > selected_block_size - 8u
        || read_u16(dict + 4u) != 8u
        || dict_entry_offset != 8u + (dict_entries + 1u) * 4u
        || dict_entry_offset > dict_size - 4u) {
        record_animation_failure();
        return NULL;
    }

    entry = dict + dict_entry_offset;
    record_size = read_u16(entry);
    if (record_size < 4u) {
        record_animation_failure();
        return NULL;
    }
    record_offset = 4u + record_size * index;
    if (!range_is_valid(dict_size, dict_entry_offset + record_offset, 4u)) {
        record_animation_failure();
        return NULL;
    }
    animation_offset = read_u32(entry + record_offset);
    if (animation_offset < 8u + dict_size
        || !range_is_valid(selected_block_size, animation_offset, 8u)) {
        record_animation_failure();
        return NULL;
    }
    animation = selected_block + animation_offset;
    if (animation[0] != category || animation[1] != 0u
        || (category == (u8)'J'
            && (animation[2] != (u8)'C' || animation[3] != (u8)'A'))
        || (category == (u8)'M'
            && (animation[2] != (u8)'T' || animation[3] != (u8)'A'))) {
        record_animation_failure();
        return NULL;
    }

    {
        ArkeonNnsAnimationResource *existing = find_animation_resource(animation);
        if (existing != NULL) {
            if (existing->file == file && existing->animation_index == index) {
                return (void *)animation;
            }
            record_animation_failure();
            return NULL;
        }
    }

    {
        ArkeonNnsAnimationResource *resource =
            (ArkeonNnsAnimationResource *)calloc(1, sizeof(*resource));
        if (resource == NULL) {
            record_animation_failure();
            return NULL;
        }
        resource->file = file;
        resource->animation = animation;
        resource->file_size = file_size;
        resource->animation_index = index;
        resource->category = category;
        resource->next = sAnimationResources;
        sAnimationResources = resource;
    }
    return (void *)animation;
}

NNSG3dAnmObj *NNS_G3dAllocAnmObj(
    NNSFndAllocator *allocator,
    const void *animation,
    const NNSG3dResMdl *model)
{
    ArkeonNnsAllocatorLayout *layout = (ArkeonNnsAllocatorLayout *)allocator;
    u32 size = animation_object_allocation_size(animation, model);
    if (layout == NULL || layout->functions == NULL
        || layout->functions->allocate == NULL || size == 0u) {
        record_animation_failure();
        return NULL;
    }
    return (NNSG3dAnmObj *)layout->functions->allocate(allocator, size);
}

void NNS_G3dFreeAnmObj(NNSFndAllocator *allocator, NNSG3dAnmObj *animation)
{
    ArkeonNnsAllocatorLayout *layout = (ArkeonNnsAllocatorLayout *)allocator;
    ArkeonNnsAnimationSidecar **link = &sAnimationSidecars;
    if (animation == NULL) {
        return;
    }
    while (*link != NULL) {
        if ((*link)->object == animation) {
            ArkeonNnsAnimationSidecar *sidecar = *link;
            *link = sidecar->next;
            destroy_animation_sidecar(sidecar, 1);
            break;
        }
        link = &(*link)->next;
    }
    if (layout == NULL || layout->functions == NULL || layout->functions->release == NULL) {
        record_animation_failure();
        return;
    }
    layout->functions->release(allocator, animation);
}

void NNS_G3dAnmObjInit(
    NNSG3dAnmObj *object,
    void *animation,
    const NNSG3dResMdl *model,
    const NNSG3dResTex *texture)
{
    const u8 *bytes = (const u8 *)animation;
    ArkeonNnsAnimationResource *resource = find_animation_resource(animation);
    ArkeonNnsAnimationSidecar *old;
    ArkeonNnsAnimationSidecar *sidecar = NULL;
    void *model_handle = NULL;
    u32 map_count;
    u32 allocation_size;

    if (object == NULL || bytes == NULL || model == NULL || resource == NULL) {
        record_animation_failure();
        return;
    }

    old = find_animation_sidecar(object);
    if (old != NULL) {
        ArkeonNnsAnimationSidecar **link = &sAnimationSidecars;
        while (*link != NULL && *link != old) {
            link = &(*link)->next;
        }
        if (*link == old) {
            *link = old->next;
        }
        destroy_animation_sidecar(old, 1);
    }

    if (resource->category == (u8)'J') {
        map_count = model->info.numNode;
    } else {
        map_count = model->info.numMat;
    }
    if (map_count > ARKEON_NNS_ANMOBJ_MAPDATA_MAX) {
        record_animation_failure();
        return;
    }
    allocation_size = animation_object_allocation_size(animation, model);
    if (allocation_size == 0u) {
        record_animation_failure();
        return;
    }
    memset(object, 0, allocation_size);
    object->frame = 0;
    object->ratio = FX32_ONE;
    object->resAnm = animation;
    object->resTex = texture;
    object->priority = 127;
    object->numMapData = (u8)map_count;

    if (resource->category == (u8)'J') {
        model_handle = Arkeon_NNS_G3dGetEidosModelHandle((NNSG3dResMdl *)model);
        if (model_handle == NULL
            || arkeon_eidos_model_node_count(model_handle) != model->info.numNode) {
            record_animation_failure();
            object->resAnm = NULL;
            return;
        }
        sidecar = (ArkeonNnsAnimationSidecar *)calloc(1, sizeof(*sidecar));
        if (sidecar != NULL) {
            sidecar->bca_handle = Arkeon_NNS_G3dBcaCreate(
                model_handle,
                resource->file,
                resource->file_size,
                resource->animation_index);
        }
        if (sidecar == NULL || sidecar->bca_handle == NULL
            || Arkeon_NNS_G3dBcaCopyMapData(
                sidecar->bca_handle,
                object->mapData,
                map_count) != (int32_t)map_count) {
            if (sidecar != NULL) {
                if (sidecar->bca_handle != NULL) {
                    Arkeon_NNS_G3dBcaDestroy(sidecar->bca_handle);
                }
                free(sidecar);
            }
            record_animation_failure();
            object->resAnm = NULL;
            return;
        }
        /* This host draw path evaluates BCA through the sidecar, not funcAnm. */
        object->funcAnm = NULL;
        sidecar->object = object;
        sidecar->model = (NNSG3dResMdl *)model;
        sidecar->resource_file = resource->file;
        sidecar->next = sAnimationSidecars;
        sAnimationSidecars = sidecar;
    } else if (resource->category == (u8)'M') {
        u32 material_count;
        sidecar = (ArkeonNnsAnimationSidecar *)calloc(1, sizeof(*sidecar));
        if (sidecar != NULL) {
            sidecar->bta_handle = Arkeon_NNS_G3dBtaCreate(
                resource->file,
                resource->file_size,
                resource->animation_index);
        }
        material_count = sidecar != NULL
            ? Arkeon_NNS_G3dBtaMaterialCount(sidecar->bta_handle)
            : 0u;
        if (sidecar == NULL || sidecar->bta_handle == NULL
            || material_count == 0u
            || material_count > 256u
            || Arkeon_NNS_G3dBtaGetNumFrame(sidecar->bta_handle) <= 0) {
            if (sidecar != NULL) {
                if (sidecar->bta_handle != NULL) {
                    Arkeon_NNS_G3dBtaDestroy(sidecar->bta_handle);
                }
                free(sidecar);
            }
            record_animation_failure();
            object->resAnm = NULL;
            return;
        }
        /* BTA is evaluated by material name at draw time; no resource bytes
         * are modified and the Rust parser owns a validated copy of its curves. */
        object->funcAnm = NULL;
        sidecar->object = object;
        sidecar->model = (NNSG3dResMdl *)model;
        sidecar->resource_file = resource->file;
        sidecar->next = sAnimationSidecars;
        sAnimationSidecars = sidecar;
    } else {
        record_animation_failure();
        object->resAnm = NULL;
    }
}

fx32 NNS_G3dAnmObjGetNumFrame(const NNSG3dAnmObj *animation)
{
    ArkeonNnsAnimationResource *resource;
    u16 frames;
    if (animation == NULL || animation->resAnm == NULL) {
        return 0;
    }
    resource = find_animation_resource(animation->resAnm);
    if (resource == NULL) {
        return 0;
    }
    frames = read_u16((const u8 *)animation->resAnm + 4u);
    return (fx32)((u32)frames << FX32_SHIFT);
}

void NNS_G3dAnmObjSetFrame(NNSG3dAnmObj *animation, fx32 frame)
{
    if (animation != NULL) {
        animation->frame = frame;
    }
}

static void add_link_by_priority(NNSG3dAnmObj **list, NNSG3dAnmObj *item)
{
    NNSG3dAnmObj **link = list;
    while (*link != NULL && (*link)->priority <= item->priority) {
        link = &(*link)->next;
    }
    item->next = *link;
    *link = item;
}

void NNS_G3dRenderObjAddAnmObj(
    NNSG3dRenderObj *render_object,
    NNSG3dAnmObj *animation)
{
    ArkeonNnsAnimationSidecar *sidecar;
    NNSG3dAnmObj **list;
    NNSG3dAnmObj *cursor;
    u8 category;
    if (render_object == NULL || animation == NULL || animation->resAnm == NULL) {
        record_animation_failure();
        return;
    }
    category = ((const u8 *)animation->resAnm)[0];
    if (category == (u8)'J') {
        list = &render_object->anmJnt;
    } else if (category == (u8)'M') {
        list = &render_object->anmMat;
    } else if (category == (u8)'V') {
        list = &render_object->anmVis;
    } else {
        record_animation_failure();
        return;
    }
    for (cursor = *list; cursor != NULL; cursor = cursor->next) {
        if (cursor == animation) {
            return;
        }
    }
    add_link_by_priority(list, animation);
    sidecar = find_animation_sidecar(animation);
    if (sidecar != NULL) {
        sidecar->owner = render_object;
    }
}

void NNS_G3dRenderObjRemoveAnmObj(
    NNSG3dRenderObj *render_object,
    NNSG3dAnmObj *animation)
{
    NNSG3dAnmObj **lists[3];
    ArkeonNnsAnimationSidecar *sidecar;
    u32 index;
    if (render_object == NULL || animation == NULL) {
        return;
    }
    lists[0] = &render_object->anmMat;
    lists[1] = &render_object->anmJnt;
    lists[2] = &render_object->anmVis;
    for (index = 0; index < 3u; index++) {
        NNSG3dAnmObj **link = lists[index];
        while (*link != NULL) {
            if (*link == animation) {
                *link = animation->next;
                animation->next = NULL;
                break;
            }
            link = &(*link)->next;
        }
    }
    sidecar = find_animation_sidecar(animation);
    if (sidecar != NULL && sidecar->owner == render_object) {
        if (sidecar->bca_handle != NULL
            && Arkeon_NNS_G3dBcaRestore(sidecar->bca_handle) != 0) {
            record_animation_failure();
        }
        sidecar->owner = NULL;
    }
}

/*
 * Samples the material track attached to each NNS material animation object.
 * NNSG3dRenderObj keeps the list sorted by priority; later matching entries
 * intentionally replace earlier samples, matching the existing list order.
 */
int Arkeon_NNS_G3dBtaSampleForMaterial(
    const NNSG3dRenderObj *render_object,
    const u8 *material_name,
    ArkeonNnsBtaTexSrtSample *output)
{
    NNSG3dAnmObj *animation;
    int found = 0;

    if (render_object == NULL || material_name == NULL || output == NULL) {
        record_animation_failure();
        return -1;
    }

    for (animation = render_object->anmMat;
         animation != NULL;
         animation = animation->next) {
        ArkeonNnsAnimationSidecar *sidecar = find_animation_sidecar(animation);
        u32 material_index;
        u32 material_count;

        if (animation->resAnm == NULL
            || ((const u8 *)animation->resAnm)[0] != (u8)'M'
            || sidecar == NULL || sidecar->bta_handle == NULL) {
            continue;
        }

        material_count = Arkeon_NNS_G3dBtaMaterialCount(sidecar->bta_handle);
        for (material_index = 0; material_index < material_count; material_index++) {
            u8 candidate_name[16] = { 0 };
            int32_t name_length = Arkeon_NNS_G3dBtaCopyMaterialName(
                sidecar->bta_handle, material_index, candidate_name);
            int64_t scaled_frame;
            u16 frame;
            ArkeonNnsBtaTexSrtSample sample;

            if (name_length < 0) {
                record_animation_failure();
                return -1;
            }
            if (memcmp(candidate_name, material_name, sizeof(candidate_name)) != 0) {
                continue;
            }

            /* NNS applies the object's FX32 ratio before sampling whole frames. */
            scaled_frame = ((int64_t)animation->frame * animation->ratio) / 4096;
            if (scaled_frame < 0) {
                frame = 0;
            } else if ((scaled_frame >> 12) > UINT16_MAX) {
                frame = UINT16_MAX;
            } else {
                frame = (u16)(scaled_frame >> 12);
            }
            if (Arkeon_NNS_G3dBtaSampleMaterial(
                    sidecar->bta_handle, material_index, frame, &sample) != 0) {
                record_animation_failure();
                return -1;
            }
            *output = sample;
            found = 1;
            break;
        }
    }

    return found;
}

static void bta_probe_write_u16(u8 *bytes, u16 value)
{
    bytes[0] = (u8)value;
    bytes[1] = (u8)(value >> 8);
}

static void bta_probe_write_u32(u8 *bytes, u32 value)
{
    bytes[0] = (u8)value;
    bytes[1] = (u8)(value >> 8);
    bytes[2] = (u8)(value >> 16);
    bytes[3] = (u8)(value >> 24);
}

/*
 * End-to-end C-side probe: parse a synthetic BTA0, attach its handle to a
 * transient NNSG3dAnmObj, and resolve the SRT sample by material name.
 */
int Arkeon_NNS_G3dBtaMaterialSampleProbe(void)
{
    u8 bytes[152] = { 0 };
    const u8 material_name[16] = {
        'L', 'a', 'y', 'e', 'r', 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
    };
    const u32 constant = 0x20000000u;
    const u32 identity_rotation = 4096u << 16;
    NNSG3dAnmObj animation_object;
    NNSG3dRenderObj render_object;
    ArkeonNnsAnimationSidecar sidecar;
    ArkeonNnsAnimationSidecar *old_sidecars;
    ArkeonNnsBtaTexSrtSample sample;
    void *handle;
    int result = 0;

    memcpy(bytes, "BTA0", 4u);
    bta_probe_write_u16(bytes + 4u, 0xFEFFu);
    bta_probe_write_u16(bytes + 6u, 0x0100u);
    bta_probe_write_u32(bytes + 8u, (u32)sizeof(bytes));
    bta_probe_write_u16(bytes + 12u, 16u);
    bta_probe_write_u16(bytes + 14u, 1u);
    bta_probe_write_u32(bytes + 16u, 20u);

    memcpy(bytes + 20u, "SRT0", 4u);
    bta_probe_write_u32(bytes + 24u, 132u);

    /* SRT0 animation-set dictionary: one entry named Intro at offset 48. */
    bytes[29] = 1u;
    bta_probe_write_u16(bytes + 30u, 40u);
    bta_probe_write_u16(bytes + 32u, 8u);
    bta_probe_write_u16(bytes + 34u, 16u);
    bta_probe_write_u16(bytes + 44u, 4u);
    bta_probe_write_u16(bytes + 46u, 8u);
    bta_probe_write_u32(bytes + 48u, 48u);
    memcpy(bytes + 52u, "Intro", 5u);

    /* SRT0 animation header, four frames, Maya texture-matrix convention. */
    memcpy(bytes + 68u, "M\0TA", 4u);
    bta_probe_write_u16(bytes + 72u, 4u);
    bytes[75] = 0u;

    /* One 40-byte material record with constant identity SRT channels. */
    bytes[77] = 1u;
    bta_probe_write_u16(bytes + 78u, 76u);
    bta_probe_write_u16(bytes + 80u, 8u);
    bta_probe_write_u16(bytes + 82u, 16u);
    bta_probe_write_u16(bytes + 92u, 40u);
    bta_probe_write_u16(bytes + 94u, 44u);
    bta_probe_write_u32(bytes + 96u, constant);
    bta_probe_write_u32(bytes + 100u, 4096u);
    bta_probe_write_u32(bytes + 104u, constant);
    bta_probe_write_u32(bytes + 108u, 4096u);
    bta_probe_write_u32(bytes + 112u, constant);
    bta_probe_write_u32(bytes + 116u, identity_rotation);
    bta_probe_write_u32(bytes + 120u, constant);
    bta_probe_write_u32(bytes + 124u, 0u);
    bta_probe_write_u32(bytes + 128u, constant);
    bta_probe_write_u32(bytes + 132u, 0u);
    memcpy(bytes + 136u, "Layer", 5u);

    handle = Arkeon_NNS_G3dBtaCreate(bytes, sizeof(bytes), 0u);
    if (handle == NULL) {
        return 1;
    }
    if (Arkeon_NNS_G3dBtaMaterialCount(handle) != 1u
        || Arkeon_NNS_G3dBtaGetNumFrame(handle) != (4 << 12)) {
        result = 2;
        goto done;
    }

    memset(&animation_object, 0, sizeof(animation_object));
    memset(&render_object, 0, sizeof(render_object));
    memset(&sidecar, 0, sizeof(sidecar));
    memset(&sample, 0, sizeof(sample));
    animation_object.frame = 2 << 12;
    animation_object.ratio = 4096;
    animation_object.resAnm = bytes + 68u;
    sidecar.object = &animation_object;
    sidecar.bta_handle = handle;
    sidecar.resource_file = bytes;
    old_sidecars = sAnimationSidecars;
    sidecar.next = old_sidecars;
    sAnimationSidecars = &sidecar;
    render_object.anmMat = &animation_object;

    if (Arkeon_NNS_G3dBtaSampleForMaterial(
            &render_object, material_name, &sample) != 1
        || sample.scale_s != 4096
        || sample.scale_t != 4096
        || sample.sin_r != 0
        || sample.cos_r != 4096
        || sample.trans_s != 0
        || sample.trans_t != 0
        || sample.flags != 7u) {
        result = 3;
    }

    sAnimationSidecars = old_sidecars;
done:
    Arkeon_NNS_G3dBtaDestroy(handle);
    return result;
}

void Arkeon_NNS_G3dApplyJointAnimations(NNSG3dRenderObj *render_object)
{
    NNSG3dAnmObj *animation;
    if (render_object == NULL) {
        return;
    }
    for (animation = render_object->anmJnt; animation != NULL; animation = animation->next) {
        ArkeonNnsAnimationSidecar *sidecar = find_animation_sidecar(animation);
        if (sidecar != NULL && sidecar->bca_handle != NULL
            && Arkeon_NNS_G3dBcaApplyFrame(
                sidecar->bca_handle, animation->frame) < 0) {
            record_animation_failure();
        }
    }
}

void Arkeon_NNS_G3dRenderObjReset(NNSG3dRenderObj *render_object)
{
    ArkeonNnsAnimationSidecar *sidecar;
    if (render_object == NULL) {
        return;
    }
    sidecar = sAnimationSidecars;
    while (sidecar != NULL) {
        ArkeonNnsAnimationSidecar *next = sidecar->next;
        if (sidecar->owner == render_object) {
            if (sidecar->bca_handle != NULL
                && Arkeon_NNS_G3dBcaRestore(sidecar->bca_handle) != 0) {
                record_animation_failure();
            }
            unlink_from_render_object(sidecar);
        }
        sidecar = next;
    }
}

void Arkeon_NNS_G3dAnimationsResourceFreed(void *memory)
{
    ArkeonNnsAnimationResource **resource_link = &sAnimationResources;
    ArkeonNnsAnimationSidecar **sidecar_link = &sAnimationSidecars;
    while (*resource_link != NULL) {
        ArkeonNnsAnimationResource *resource = *resource_link;
        if ((void *)resource->file == memory) {
            *resource_link = resource->next;
            free(resource);
        } else {
            resource_link = &resource->next;
        }
    }
    while (*sidecar_link != NULL) {
        ArkeonNnsAnimationSidecar *sidecar = *sidecar_link;
        if ((void *)sidecar->resource_file == memory) {
            *sidecar_link = sidecar->next;
            destroy_animation_sidecar(sidecar, 1);
        } else {
            sidecar_link = &sidecar->next;
        }
    }
}

void Arkeon_NNS_G3dAnimationsModelFreed(NNSG3dResMdl *model)
{
    ArkeonNnsAnimationSidecar **link = &sAnimationSidecars;
    while (*link != NULL) {
        ArkeonNnsAnimationSidecar *sidecar = *link;
        if (sidecar->model == model) {
            *link = sidecar->next;
            destroy_animation_sidecar(sidecar, 0);
        } else {
            link = &sidecar->next;
        }
    }
}

void Arkeon_NNS_G3dAnimationsReset(void)
{
    ArkeonNnsAnimationSidecar *sidecar = sAnimationSidecars;
    ArkeonNnsAnimationResource *resource = sAnimationResources;
    while (sidecar != NULL) {
        ArkeonNnsAnimationSidecar *next = sidecar->next;
        /* Session reset may outlive the transient owner allocation. */
        sidecar->owner = NULL;
        destroy_animation_sidecar(sidecar, 0);
        sidecar = next;
    }
    while (resource != NULL) {
        ArkeonNnsAnimationResource *next = resource->next;
        free(resource);
        resource = next;
    }
    sAnimationSidecars = NULL;
    sAnimationResources = NULL;
    sAnimationFailures = 0;
}

u32 Arkeon_NNS_G3dAnimationFailureCount(void)
{
    return sAnimationFailures;
}
