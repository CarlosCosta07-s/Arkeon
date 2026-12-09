#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "audio.h"
#include "g2d.h"
#include "frame.h"
#include "g3d.h"
#include "arkeon_eidos_arc_compat.h"

/* Disable Eidos' platform profiler while preserving its call contract. */
unsigned long long eidos_prof_begin(void)
{
    return 0ULL;
}

void eidos_prof_end(int phase, unsigned long long start)
{
    (void)phase;
    (void)start;
}

typedef struct ArkeonEidosHardware2dInput {
    uint8_t *io;
    size_t io_size;
    const uint8_t *palette;
    size_t palette_size;
    const uint8_t *oam;
    size_t oam_size;
    const uint8_t *main_bg;
    size_t main_bg_size;
    const uint8_t *sub_bg;
    size_t sub_bg_size;
    const uint8_t *main_obj;
    size_t main_obj_size;
    const uint8_t *sub_obj;
    size_t sub_obj_size;
    const uint8_t *main_bg_extpal;
    size_t main_bg_extpal_size;
    const uint8_t *main_obj_extpal;
    size_t main_obj_extpal_size;
    const uint8_t *sub_bg_extpal;
    size_t sub_bg_extpal_size;
    const uint8_t *sub_obj_extpal;
    size_t sub_obj_extpal_size;
    uint8_t *physical_vram;
    size_t physical_vram_size;
    uint8_t vram_controls[9];
    const uint8_t *rgba3d;
    size_t rgba3d_size;
} ArkeonEidosHardware2dInput;

int32_t arkeon_eidos_hw2d_render(
    const ArkeonEidosHardware2dInput *input,
    uint8_t *top,
    uint8_t *bottom,
    size_t output_capacity,
    uint32_t unsupported[2])
{
    G2dHwState state = {0};
    const size_t screen_bytes =
        (size_t)G2D_SCREEN_WIDTH * (size_t)G2D_SCREEN_HEIGHT * 4u;
    uint32_t i;
    int result;

    if (input == NULL || input->io == NULL || input->io_size < 0x1070u
        || input->palette == NULL || input->palette_size < 0x800u
        || input->oam == NULL || input->oam_size < 0x800u
        || input->main_bg == NULL || input->main_bg_size < 0x80000u
        || input->sub_bg == NULL || input->sub_bg_size < 0x20000u
        || input->main_obj == NULL || input->main_obj_size < 0x40000u
        || input->sub_obj == NULL || input->sub_obj_size < 0x20000u
        || input->main_bg_extpal == NULL || input->main_bg_extpal_size < 0x8000u
        || input->main_obj_extpal == NULL || input->main_obj_extpal_size < 0x2000u
        || input->sub_bg_extpal == NULL || input->sub_bg_extpal_size < 0x8000u
        || input->sub_obj_extpal == NULL || input->sub_obj_extpal_size < 0x2000u
        || input->physical_vram == NULL || input->physical_vram_size < 0xA4000u
        || top == NULL || bottom == NULL || output_capacity < screen_bytes
        || unsupported == NULL
        || (input->rgba3d != NULL && input->rgba3d_size != screen_bytes)
        || (input->rgba3d == NULL && input->rgba3d_size != 0u)) {
        return -1;
    }

    state.io = input->io;
    state.pal = input->palette;
    state.oam = input->oam;

    for (i = 0; i < 32u; i++) {
        state.bg_page[0][i] = input->main_bg + (size_t)i * G2D_HW_PAGE_SIZE;
    }
    for (i = 0; i < 8u; i++) {
        state.bg_page[1][i] = input->sub_bg + (size_t)i * G2D_HW_PAGE_SIZE;
    }
    for (i = 0; i < 16u; i++) {
        state.obj_page[0][i] = input->main_obj + (size_t)i * G2D_HW_PAGE_SIZE;
    }
    for (i = 0; i < 8u; i++) {
        state.obj_page[1][i] = input->sub_obj + (size_t)i * G2D_HW_PAGE_SIZE;
    }

    for (i = 0; i < 4u; i++) {
        state.bg_extpal[0][i] = input->main_bg_extpal + (size_t)i * G2D_HW_EXTPAL_SLOT_SIZE;
        state.bg_extpal[1][i] = input->sub_bg_extpal + (size_t)i * G2D_HW_EXTPAL_SLOT_SIZE;
    }
    state.obj_extpal[0] = input->main_obj_extpal;
    state.obj_extpal[1] = input->sub_obj_extpal;

    /* LCDC display/capture can access only enabled A-D banks in MST=0. */
    for (i = 0; i < 4u; i++) {
        if ((input->vram_controls[i] & 0x80u) != 0u
            && (input->vram_controls[i] & 7u) == 0u) {
            uint8_t *bank = input->physical_vram + (size_t)i * 0x20000u;
            state.lcdc_bank[i] = bank;
            state.capture_bank[i] = bank;
        }
    }

    g2d_tables_init();
    result = g2d_hw_render(&state, input->rgba3d, top, bottom, unsupported);
    if (result == 0) {
        uint32_t capture = (uint32_t)input->io[0x64]
            | ((uint32_t)input->io[0x65] << 8)
            | ((uint32_t)input->io[0x66] << 16)
            | ((uint32_t)input->io[0x67] << 24);
        if ((capture & 0x80000000u) != 0u) {
            input->io[0x67] &= 0x7Fu;
        }
    }
    return result;
}

void arkeon_eidos_matrix_identity(int32_t output[16])
{
    G3dMtx matrix;
    g3d_mtx_identity(&matrix);
    memcpy(output, matrix.m, sizeof(matrix.m));
}

uint32_t arkeon_eidos_texture_byte_size(uint32_t format, uint32_t width, uint32_t height)
{
    return g3d_texture_byte_size(format, width, height);
}

double arkeon_eidos_note_frequency_hz(int played_note)
{
    return bw_audio_note_freq_hz(played_note);
}

uint64_t arkeon_eidos_ticks_to_ms(uint64_t ticks)
{
    return eidos_ticks_to_ms(ticks);
}

int32_t arkeon_eidos_raster_solid_triangle(
    uint32_t width,
    uint32_t height,
    const int32_t clip_positions[12],
    const uint8_t colors[9],
    uint8_t *output,
    size_t output_capacity)
{
    G3dTarget target;
    G3dVertex vertices[3] = {{0}};
    size_t required;
    u32 i;
    const u32 attributes = (31u << 16) | (3u << 6);

    if (clip_positions == NULL || colors == NULL || output == NULL
        || width == 0 || height == 0 || width > 4096u || height > 4096u) {
        return -1;
    }

    required = (size_t)width * (size_t)height * 4u;
    if (output_capacity < required) {
        return -2;
    }
    if (g3d_target_init(&target, width, height) != 0) {
        return -3;
    }

    for (i = 0; i < 3; i++) {
        vertices[i].x = clip_positions[i * 4u + 0u];
        vertices[i].y = clip_positions[i * 4u + 1u];
        vertices[i].z = clip_positions[i * 4u + 2u];
        vertices[i].w = clip_positions[i * 4u + 3u];
        vertices[i].ox = vertices[i].x;
        vertices[i].oy = vertices[i].y;
        vertices[i].oz = vertices[i].z;
        vertices[i].r = colors[i * 3u + 0u];
        vertices[i].g = colors[i * 3u + 1u];
        vertices[i].b = colors[i * 3u + 2u];
    }

    g3d_raster_polygon(&target, vertices, 3u, attributes, 0u, NULL);
    memcpy(output, target.rgba, required);
    g3d_target_free(&target);
    return 0;
}

typedef struct ArkeonEidosAudioSession {
    u8 *owned_sdat;
    BwSdat sdat;
    BwAudioPlayer *player;
} ArkeonEidosAudioSession;

void *arkeon_eidos_audio_open(
    const void *sdat_data,
    size_t sdat_size,
    u32 sequence_index,
    double max_seconds,
    int loop)
{
    ArkeonEidosAudioSession *session;

    if (sdat_data == NULL || sdat_size == 0 || max_seconds <= 0.0) {
        return NULL;
    }
    session = (ArkeonEidosAudioSession *)calloc(1, sizeof(*session));
    if (session == NULL) {
        return NULL;
    }
    session->owned_sdat = (u8 *)malloc(sdat_size);
    if (session->owned_sdat == NULL) {
        free(session);
        return NULL;
    }
    memcpy(session->owned_sdat, sdat_data, sdat_size);
    if (bw_sdat_open(&session->sdat, session->owned_sdat, sdat_size) != 0) {
        bw_sdat_close(&session->sdat);
        free(session->owned_sdat);
        free(session);
        return NULL;
    }
    session->player = bw_audio_player_create(
        &session->sdat, sequence_index, max_seconds, loop != 0);
    if (session->player == NULL) {
        bw_sdat_close(&session->sdat);
        free(session->owned_sdat);
        free(session);
        return NULL;
    }
    return session;
}

void arkeon_eidos_audio_mix(void *opaque, int16_t *output, uint32_t frames)
{
    ArkeonEidosAudioSession *session = (ArkeonEidosAudioSession *)opaque;
    if (session != NULL && output != NULL) {
        bw_audio_player_mix(session->player, (s16 *)output, frames);
    }
}

uint64_t arkeon_eidos_audio_frames(const void *opaque)
{
    const ArkeonEidosAudioSession *session = (const ArkeonEidosAudioSession *)opaque;
    return session != NULL ? bw_audio_player_frames(session->player) : 0;
}

uint64_t arkeon_eidos_audio_tick(const void *opaque)
{
    const ArkeonEidosAudioSession *session = (const ArkeonEidosAudioSession *)opaque;
    return session != NULL ? bw_audio_player_tick(session->player) : 0;
}

uint32_t arkeon_eidos_audio_voice_overflows(const void *opaque)
{
    const ArkeonEidosAudioSession *session = (const ArkeonEidosAudioSession *)opaque;
    return session != NULL ? bw_audio_player_voice_overflows(session->player) : 0u;
}

uint32_t arkeon_eidos_audio_track_mask(const void *opaque)
{
    const ArkeonEidosAudioSession *session = (const ArkeonEidosAudioSession *)opaque;
    return session != NULL ? bw_audio_player_track_mask(session->player) : 0u;
}

uint32_t arkeon_eidos_audio_voice_mask(const void *opaque)
{
    const ArkeonEidosAudioSession *session = (const ArkeonEidosAudioSession *)opaque;
    return session != NULL ? bw_audio_player_voice_mask(session->player) : 0u;
}

int32_t arkeon_eidos_audio_sequence_loops(const void *opaque)
{
    const ArkeonEidosAudioSession *session = (const ArkeonEidosAudioSession *)opaque;
    return session != NULL && bw_audio_player_seq_loops(session->player);
}

int32_t arkeon_eidos_audio_set_loop(void *opaque, int32_t enabled)
{
    ArkeonEidosAudioSession *session = (ArkeonEidosAudioSession *)opaque;
    if (session == NULL) {
        return -1;
    }
    bw_audio_player_set_loop(session->player, enabled != 0);
    return 0;
}

int32_t arkeon_eidos_audio_set_track_gain(void *opaque, int32_t track_no, double gain)
{
    ArkeonEidosAudioSession *session = (ArkeonEidosAudioSession *)opaque;
    if (session == NULL || track_no < 0 || track_no >= 16) {
        return -1;
    }
    bw_audio_player_set_track_gain(session->player, track_no, gain);
    return 0;
}

int32_t arkeon_eidos_audio_finished(const void *opaque)
{
    const ArkeonEidosAudioSession *session = (const ArkeonEidosAudioSession *)opaque;
    return session == NULL || bw_audio_player_finished(session->player);
}

void arkeon_eidos_audio_close(void *opaque)
{
    ArkeonEidosAudioSession *session = (ArkeonEidosAudioSession *)opaque;
    if (session == NULL) {
        return;
    }
    bw_audio_player_free(session->player);
    bw_sdat_close(&session->sdat);
    free(session->owned_sdat);
    free(session);
}


/* The Eidos rasterizer only needs this scheduler contract. Arkeon's first
 * native integration deliberately runs it serially; the host may supply a
 * worker pool later without changing the engine API. */
unsigned g2d_par_workers(void)
{
    return 0;
}

void g2d_par_run(unsigned count, void (*fn)(void *ctx, unsigned index), void *ctx)
{
    unsigned index;
    if (fn == NULL) {
        return;
    }
    for (index = 0; index < count; index++) {
        fn(ctx, index);
    }
}

int32_t arkeon_eidos_texture_decode(
    uint32_t format,
    uint32_t width,
    uint32_t height,
    const uint8_t *texel,
    uint32_t texel_bytes,
    const uint8_t *palette,
    uint32_t palette_bytes,
    int32_t color0_transparent,
    uint8_t *output,
    size_t output_capacity)
{
    G3dTexture texture = {0};
    size_t required;
    int result;

    if (output == NULL || width == 0 || height == 0
        || width > 4096u || height > 4096u
        || (texel == NULL && texel_bytes != 0u)
        || (palette == NULL && palette_bytes != 0u)) {
        return -1;
    }

    required = (size_t)width * (size_t)height * 4u;
    if (output_capacity < required) {
        return -2;
    }

    result = g3d_texture_decode(
        &texture, format, width, height, texel, texel_bytes,
        palette, palette_bytes, color0_transparent);
    if (result != 0 || texture.rgba == NULL
        || texture.width != width || texture.height != height) {
        g3d_texture_free(&texture);
        return -3;
    }

    memcpy(output, texture.rgba, required);
    g3d_texture_free(&texture);
    return 0;
}

typedef struct ArkeonEidosTextureArchive {
    u8 *owned_data;
    G3dTex0 tex0;
} ArkeonEidosTextureArchive;

/* The NARC/VFS layer supplies one NSBTX member. The archive owns a copy so
 * TEX0's parsed pointers remain valid for the lifetime of the handle. */
void *arkeon_eidos_texture_archive_open_bytes(const u8 *data, size_t size)
{
    ArkeonEidosTextureArchive *archive;
    const u8 *block;
    u32 block_size;

    if (data == NULL || size < 16u || size > 64u * 1024u * 1024u
        || size > UINT32_MAX) {
        return NULL;
    }
    archive = (ArkeonEidosTextureArchive *)calloc(1, sizeof(*archive));
    if (archive == NULL) {
        return NULL;
    }
    archive->owned_data = (u8 *)malloc(size);
    if (archive->owned_data == NULL) {
        free(archive);
        return NULL;
    }
    memcpy(archive->owned_data, data, size);
    block = g3d_container_block(archive->owned_data, (u32)size, "TEX0", &block_size);
    if (block == NULL || g3d_tex0_parse(&archive->tex0, block, block_size) != 0
        || archive->tex0.tex_dict.count > 4096u
        || (archive->tex0.tex_dict.count != 0u
            && archive->tex0.tex_dict.records == NULL)) {
        free(archive->owned_data);
        free(archive);
        return NULL;
    }
    return archive;
}

void arkeon_eidos_texture_archive_close(void *opaque)
{
    ArkeonEidosTextureArchive *archive = (ArkeonEidosTextureArchive *)opaque;
    if (archive == NULL) {
        return;
    }
    free(archive->owned_data);
    free(archive);
}

uint32_t arkeon_eidos_texture_archive_count(const void *opaque)
{
    const ArkeonEidosTextureArchive *archive =
        (const ArkeonEidosTextureArchive *)opaque;
    return archive != NULL ? archive->tex0.tex_dict.count : 0u;
}

int32_t arkeon_eidos_texture_archive_info(
    const void *opaque,
    uint32_t index,
    char name[17],
    uint32_t *width,
    uint32_t *height,
    uint32_t *format)
{
    const ArkeonEidosTextureArchive *archive =
        (const ArkeonEidosTextureArchive *)opaque;
    G3dTexRecord record;
    if (archive == NULL || name == NULL || index >= archive->tex0.tex_dict.count
        || g3d_tex0_texture(&archive->tex0, index, &record) != 0
        || record.width == 0u || record.height == 0u
        || record.width > 4096u || record.height > 4096u) {
        return -1;
    }
    memcpy(name, record.name, 17u);
    name[16] = '\0';
    if (width != NULL) *width = record.width;
    if (height != NULL) *height = record.height;
    if (format != NULL) *format = record.format;
    return 0;
}

int32_t arkeon_eidos_texture_archive_decode(
    const void *opaque,
    uint32_t index,
    uint8_t *output,
    size_t output_capacity)
{
    const ArkeonEidosTextureArchive *archive =
        (const ArkeonEidosTextureArchive *)opaque;
    G3dTexture texture = {0};
    size_t required;
    int result;

    if (archive == NULL || output == NULL || index >= archive->tex0.tex_dict.count) {
        return -1;
    }
    result = g3d_tex0_decode(&archive->tex0, index, &texture);
    if (result != 0 || texture.rgba == NULL || texture.width == 0u
        || texture.height == 0u || texture.width > 4096u || texture.height > 4096u) {
        g3d_texture_free(&texture);
        return -2;
    }
    required = (size_t)texture.width * (size_t)texture.height * 4u;
    if (output_capacity < required) {
        g3d_texture_free(&texture);
        return -3;
    }
    memcpy(output, texture.rgba, required);
    g3d_texture_free(&texture);
    return 0;
}

int32_t arkeon_eidos_gx_render_display_list(
    const uint8_t *stream,
    uint32_t stream_size,
    uint32_t width,
    uint32_t height,
    uint8_t *output,
    size_t output_capacity,
    uint32_t *commands,
    uint32_t *vertices,
    uint32_t *polygons,
    uint32_t *consumed)
{
    G3dGeom geometry;
    G3dGx gx;
    G3dTarget target;
    size_t required;
    int target_ready = 0;
    int result = -1;
    u32 stop;

    if (stream == NULL || stream_size == 0u || output == NULL
        || width == 0u || height == 0u || width > 4096u || height > 4096u) {
        return -1;
    }

    required = (size_t)width * (size_t)height * 4u;
    if (output_capacity < required) {
        return -2;
    }

    g3d_geom_init(&geometry);
    g3d_gx_init(&gx, &geometry);
    stop = g3d_gx_run(&gx, stream, stream_size, 0u, stream_size, stream_size);

    if (commands != NULL) {
        *commands = gx.commands;
    }
    if (vertices != NULL) {
        *vertices = geometry.n_verts;
    }
    if (polygons != NULL) {
        *polygons = geometry.n_polys;
    }
    if (consumed != NULL) {
        *consumed = stop;
    }

    if (geometry.n_polys == 0u || geometry.n_verts < 3u) {
        result = -3;
        goto cleanup;
    }
    if (g3d_target_init(&target, width, height) != 0) {
        result = -4;
        goto cleanup;
    }
    target_ready = 1;

    g3d_geom_sort(&geometry, 0);
    g3d_raster_geom(&target, &geometry, NULL, NULL);
    memcpy(output, target.rgba, required);
    result = 0;

cleanup:
    if (target_ready) {
        g3d_target_free(&target);
    }
    g3d_geom_free(&geometry);
    return result;
}

/* Fail-closed path helpers: Arkeon's own VFS supplies archive member bytes. */
int arkeon_eidos_arc_open(BwArcFile *arc, const char *rel_path)
{ (void)arc; (void)rel_path; return -1; }
void arkeon_eidos_arc_close(BwArcFile *arc) { (void)arc; }
long arkeon_eidos_arc_read_member(BwArcFile *arc, u32 member, void *dst, u32 dst_size)
{ (void)arc; (void)member; (void)dst; (void)dst_size; return -1; }
long arkeon_eidos_arc_member_size(BwArcFile *arc, u32 member)
{ (void)arc; (void)member; return -1; }

typedef struct ArkeonEidosModel {
    G3dModel model;
} ArkeonEidosModel;

void *arkeon_eidos_model_open_bytes(const uint8_t *data, size_t size)
{
    ArkeonEidosModel *handle;
    if (data == NULL || size <= 32u || size > 64u * 1024u * 1024u) {
        return NULL;
    }
    handle = (ArkeonEidosModel *)calloc(1, sizeof(*handle));
    if (handle == NULL) {
        return NULL;
    }
    if (g3d_model_load_bytes(&handle->model, data, (u32)size, NULL) != 0) {
        free(handle);
        return NULL;
    }
    return handle;
}

void arkeon_eidos_model_close(void *opaque)
{
    ArkeonEidosModel *handle = (ArkeonEidosModel *)opaque;
    if (handle == NULL) {
        return;
    }
    g3d_model_free(&handle->model);
    free(handle);
}

uint32_t arkeon_eidos_model_shape_count(const void *opaque)
{
    const ArkeonEidosModel *handle = (const ArkeonEidosModel *)opaque;
    return handle != NULL ? handle->model.n_shapes : 0u;
}

uint32_t arkeon_eidos_model_vertex_count(const void *opaque)
{
    const ArkeonEidosModel *handle = (const ArkeonEidosModel *)opaque;
    return handle != NULL ? handle->model.geom.n_verts : 0u;
}

uint32_t arkeon_eidos_model_polygon_count(const void *opaque)
{
    const ArkeonEidosModel *handle = (const ArkeonEidosModel *)opaque;
    return handle != NULL ? handle->model.geom.n_polys : 0u;
}

uint32_t arkeon_eidos_model_node_count(const void *opaque)
{
    const ArkeonEidosModel *handle = (const ArkeonEidosModel *)opaque;
    return handle != NULL ? handle->model.n_nodes : 0u;
}

int32_t arkeon_eidos_model_shape_info(
    const void *opaque,
    uint32_t index,
    char texture_name[17],
    uint32_t *material,
    uint32_t *vertices,
    uint32_t *polygons,
    uint32_t *node)
{
    const ArkeonEidosModel *handle = (const ArkeonEidosModel *)opaque;
    const G3dShape *shape;
    if (handle == NULL || index >= handle->model.n_shapes || texture_name == NULL) {
        return -1;
    }
    shape = &handle->model.shapes[index];
    memcpy(texture_name, shape->texture, 17u);
    texture_name[16] = '\0';
    if (material != NULL) *material = shape->material;
    if (vertices != NULL) *vertices = shape->n_verts;
    if (polygons != NULL) *polygons = shape->n_polys;
    if (node != NULL) *node = shape->node;
    return 0;
}

uint32_t arkeon_eidos_model_draw_count(const void *opaque)
{
    const ArkeonEidosModel *handle = (const ArkeonEidosModel *)opaque;
    return handle != NULL ? g3d_model_draw_count(&handle->model) : 0u;
}

int32_t arkeon_eidos_model_draw_info(
    const void *opaque,
    uint32_t index,
    uint32_t *shape,
    uint32_t *node)
{
    const ArkeonEidosModel *handle = (const ArkeonEidosModel *)opaque;
    const G3dModelDraw *draw;
    if (handle == NULL || shape == NULL || node == NULL
        || index >= g3d_model_draw_count(&handle->model)) {
        return -1;
    }
    draw = g3d_model_draw(&handle->model, index);
    if (draw == NULL) {
        return -1;
    }
    *shape = draw->shape;
    *node = draw->node;
    return 0;
}

int32_t arkeon_eidos_model_node_info(
    const void *opaque,
    uint32_t index,
    char name[17],
    uint8_t *flags,
    uint8_t *has_translation,
    uint8_t *has_rotation,
    uint8_t *has_scale,
    uint8_t *rotation_full,
    int32_t *parent,
    uint16_t *pivot,
    int32_t translation[3],
    int32_t scale[3],
    int32_t rotation[16],
    int32_t local[16],
    int32_t world[16])
{
    const ArkeonEidosModel *handle = (const ArkeonEidosModel *)opaque;
    const G3dModelNode *node;
    if (handle == NULL || name == NULL || flags == NULL
        || has_translation == NULL || has_rotation == NULL || has_scale == NULL
        || rotation_full == NULL || parent == NULL || pivot == NULL
        || translation == NULL || scale == NULL || rotation == NULL
        || local == NULL || world == NULL) {
        return -1;
    }
    node = g3d_model_node(&handle->model, index);
    if (node == NULL) {
        return -1;
    }
    memcpy(name, node->name, 17u);
    name[16] = '\0';
    *flags = node->flags;
    *has_translation = node->has_translation;
    *has_rotation = node->has_rotation;
    *has_scale = node->has_scale;
    *rotation_full = node->rotation_full;
    *parent = node->parent;
    *pivot = node->pivot;
    translation[0] = node->translation.x;
    translation[1] = node->translation.y;
    translation[2] = node->translation.z;
    scale[0] = node->scale.x;
    scale[1] = node->scale.y;
    scale[2] = node->scale.z;
    memcpy(rotation, node->rotation.m, sizeof(node->rotation.m));
    memcpy(local, node->local.m, sizeof(node->local.m));
    memcpy(world, node->world.m, sizeof(node->world.m));
    return 0;
}

/* Replacing a node's local pose keeps the parsed parent graph intact. */
int32_t arkeon_eidos_model_set_node_local(
    void *opaque,
    uint32_t index,
    const int32_t local_matrix[16])
{
    ArkeonEidosModel *handle = (ArkeonEidosModel *)opaque;
    G3dMtx local;
    if (handle == NULL || local_matrix == NULL
        || index >= g3d_model_node_count(&handle->model)) {
        return -1;
    }
    memcpy(local.m, local_matrix, sizeof(local.m));
    g3d_model_set_node_local(&handle->model, index, &local);
    g3d_model_update_nodes(&handle->model);
    return 0;
}

typedef struct ArkeonEidosTextureInput {
    const char *name;
    uint32_t width;
    uint32_t height;
    const uint8_t *rgba;
    size_t rgba_size;
} ArkeonEidosTextureInput;

typedef struct ArkeonEidosTextureEntry {
    char name[17];
    G3dTexture texture;
} ArkeonEidosTextureEntry;

typedef struct ArkeonEidosTextureResolver {
    const ArkeonEidosTextureEntry *entries;
    uint32_t count;
} ArkeonEidosTextureResolver;

static const G3dTexture *arkeon_eidos_find_model_texture(void *opaque, const char *name)
{
    const ArkeonEidosTextureResolver *resolver =
        (const ArkeonEidosTextureResolver *)opaque;
    uint32_t i;
    if (resolver == NULL || name == NULL) {
        return NULL;
    }
    for (i = 0; i < resolver->count; i++) {
        if (strncmp(resolver->entries[i].name, name, 17u) == 0) {
            return &resolver->entries[i].texture;
        }
    }
    return NULL;
}

int32_t arkeon_eidos_model_render_with_textures(
    const void *opaque,
    uint32_t width,
    uint32_t height,
    const int32_t view_matrix[16],
    const int32_t projection_matrix[16],
    const ArkeonEidosTextureInput *textures,
    uint32_t texture_count,
    uint8_t *output,
    size_t output_capacity)
{
    const ArkeonEidosModel *handle = (const ArkeonEidosModel *)opaque;
    ArkeonEidosTextureEntry *entries = NULL;
    ArkeonEidosTextureResolver resolver;
    G3dTarget target;
    G3dMtx view;
    G3dMtx projection;
    size_t required;
    uint32_t i;
    int32_t result = -1;

    if (handle == NULL || view_matrix == NULL || projection_matrix == NULL
        || output == NULL || width == 0u || height == 0u
        || width > 4096u || height > 4096u || texture_count > 4096u
        || (texture_count != 0u && textures == NULL)) {
        return -1;
    }
    required = (size_t)width * (size_t)height * 4u;
    if (output_capacity < required) {
        return -2;
    }

    if (texture_count != 0u) {
        entries = (ArkeonEidosTextureEntry *)calloc(texture_count, sizeof(*entries));
        if (entries == NULL) {
            return -3;
        }
    }
    for (i = 0; i < texture_count; i++) {
        size_t name_length;
        size_t expected;
        if (textures[i].name == NULL || textures[i].rgba == NULL
            || textures[i].width == 0u || textures[i].height == 0u
            || textures[i].width > 4096u || textures[i].height > 4096u) {
            result = -4;
            goto cleanup;
        }
        name_length = strlen(textures[i].name);
        expected = (size_t)textures[i].width * (size_t)textures[i].height * 4u;
        if (name_length == 0u || name_length > 16u
            || textures[i].rgba_size != expected) {
            result = -4;
            goto cleanup;
        }
        memcpy(entries[i].name, textures[i].name, name_length);
        entries[i].name[name_length] = '\0';
        entries[i].texture.width = textures[i].width;
        entries[i].texture.height = textures[i].height;
        entries[i].texture.format = 7u;
        entries[i].texture.rgba = (u8 *)textures[i].rgba;
    }

    memcpy(view.m, view_matrix, sizeof(view.m));
    memcpy(projection.m, projection_matrix, sizeof(projection.m));
    if (g3d_target_init(&target, width, height) != 0) {
        result = -5;
        goto cleanup;
    }
    resolver.entries = entries;
    resolver.count = texture_count;
    g3d_render_model_with_lookup(
        &target, &handle->model, &view, &projection,
        arkeon_eidos_find_model_texture, &resolver);
    memcpy(output, target.rgba, required);
    g3d_target_free(&target);
    result = 0;

cleanup:
    free(entries);
    return result;
}


