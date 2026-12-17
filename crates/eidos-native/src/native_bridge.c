#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "audio.h"
#include "g2d.h"
#include "frame.h"
#include "g3d.h"
#include "hw3d.h"
#include "arkeon_eidos_model_api.h"
#include "dsmem.h"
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



/* The Eidos hardware 3D module expects the port's DSMem API. Arkeon binds
 * that API to the active GuestMemorySession snapshot for the duration of a
 * drain call; no second emulated address space is retained. */
typedef struct ArkeonEidosHardware3dInput {
    uint8_t *io;
    size_t io_size;
    const uint8_t *texture_data;
    size_t texture_data_size;
    const uint8_t *texture_palette;
    size_t texture_palette_size;
} ArkeonEidosHardware3dInput;

static uint8_t *arkeon_eidos_g3d_io;
static size_t arkeon_eidos_g3d_io_size;
static const uint8_t *arkeon_eidos_g3d_vram_slots[BW_VSLOT_KINDS];
static size_t arkeon_eidos_g3d_vram_sizes[BW_VSLOT_KINDS];

volatile u8 *bw_io(u32 addr)
{
    if (arkeon_eidos_g3d_io == NULL || addr < BW_DS_IO_BASE
        || (size_t)(addr - BW_DS_IO_BASE) >= arkeon_eidos_g3d_io_size) {
        return NULL;
    }
    return (volatile u8 *)(arkeon_eidos_g3d_io + (size_t)(addr - BW_DS_IO_BASE));
}

u16 bw_io_read16(u32 addr)
{
    volatile u8 *p = bw_io(addr);
    if (p == NULL || (size_t)(addr - BW_DS_IO_BASE) + 2u > arkeon_eidos_g3d_io_size) {
        return 0;
    }
    return (u16)((u16)p[0] | ((u16)p[1] << 8));
}

u32 bw_io_read32(u32 addr)
{
    volatile u8 *p = bw_io(addr);
    if (p == NULL || (size_t)(addr - BW_DS_IO_BASE) + 4u > arkeon_eidos_g3d_io_size) {
        return 0;
    }
    return (u32)p[0] | ((u32)p[1] << 8) | ((u32)p[2] << 16) | ((u32)p[3] << 24);
}

void bw_io_write16(u32 addr, u16 value)
{
    volatile u8 *p = bw_io(addr);
    if (p == NULL || (size_t)(addr - BW_DS_IO_BASE) + 2u > arkeon_eidos_g3d_io_size) {
        return;
    }
    p[0] = (u8)value;
    p[1] = (u8)(value >> 8);
}

void bw_io_write32(u32 addr, u32 value)
{
    volatile u8 *p = bw_io(addr);
    if (p == NULL || (size_t)(addr - BW_DS_IO_BASE) + 4u > arkeon_eidos_g3d_io_size) {
        return;
    }
    p[0] = (u8)value;
    p[1] = (u8)(value >> 8);
    p[2] = (u8)(value >> 16);
    p[3] = (u8)(value >> 24);
}

void bw_io_access_hook(u32 lo, u32 hi, BwIoAccessHook hook)
{
    /* Guest FIFO and direct command-port writes are dispatched by Arkeon's
     * MMIO device, then passed to g3d_hw_port_write explicitly. */
    (void)lo;
    (void)hi;
    (void)hook;
}

u32 bw_ds_addr_of(const void *host)
{
    (void)host;
    return 0;
}

u8 *bw_vram_slot(int kind, u32 offset, u32 *contig_out)
{
    if (kind < 0 || kind >= BW_VSLOT_KINDS
        || arkeon_eidos_g3d_vram_slots[kind] == NULL
        || (size_t)offset >= arkeon_eidos_g3d_vram_sizes[kind]) {
        if (contig_out != NULL) {
            *contig_out = 0;
        }
        return NULL;
    }
    if (contig_out != NULL) {
        size_t remaining = arkeon_eidos_g3d_vram_sizes[kind] - (size_t)offset;
        *contig_out = remaining > UINT32_MAX ? UINT32_MAX : (u32)remaining;
    }
    return (u8 *)(uintptr_t)(arkeon_eidos_g3d_vram_slots[kind] + (size_t)offset);
}

int32_t arkeon_eidos_g3d_begin(
    const ArkeonEidosHardware3dInput *input,
    int32_t reset_engine)
{
    if (input == NULL || input->io == NULL || input->io_size < BW_DS_IO_SIZE
        || input->texture_data == NULL || input->texture_data_size < 0x80000u
        || input->texture_palette == NULL || input->texture_palette_size < 0x18000u) {
        return -1;
    }

    arkeon_eidos_g3d_io = input->io;
    arkeon_eidos_g3d_io_size = input->io_size;
    arkeon_eidos_g3d_vram_slots[BW_VSLOT_TEX] = input->texture_data;
    arkeon_eidos_g3d_vram_sizes[BW_VSLOT_TEX] = input->texture_data_size;
    arkeon_eidos_g3d_vram_slots[BW_VSLOT_TEXPAL] = input->texture_palette;
    arkeon_eidos_g3d_vram_sizes[BW_VSLOT_TEXPAL] = input->texture_palette_size;

    if (reset_engine != 0) {
        g3d_hw_reset();
    } else {
        g3d_hw_refresh();
    }
    return 0;
}

int32_t arkeon_eidos_g3d_command(
    uint32_t opcode,
    const uint32_t *parameters,
    uint32_t parameter_count)
{
    uint32_t expected;
    uint32_t port;
    uint32_t index;

    if (arkeon_eidos_g3d_io == NULL || opcode < 0x10u || opcode >= 0x80u
        || (parameter_count != 0u && parameters == NULL)) {
        return -1;
    }
    expected = g3d_gx_param_count(opcode);
    if (expected == 0xFFu || expected != parameter_count) {
        return -2;
    }
    port = G3D_HW_PORTS + (opcode - 0x10u) * 4u;
    if (parameter_count == 0u) {
        /* A zero-parameter direct port command executes on one store. */
        g3d_hw_port_write(port, 0u);
    } else {
        for (index = 0; index < parameter_count; index++) {
            g3d_hw_port_write(port, parameters[index]);
        }
    }
    return 0;
}

int32_t arkeon_eidos_g3d_acknowledge_stack_reset(uint32_t irq_mode)
{
    if (arkeon_eidos_g3d_io == NULL) {
        return -1;
    }
    g3d_hw_write_gxstat(0x00008000u | ((irq_mode & 3u) << 30));
    return 0;
}

typedef struct ArkeonEidosHardware3dOutput {
    uint32_t frame_count;
    uint32_t frame_available;
    uint32_t unsupported;
    uint32_t gxstat;
    uint32_t ram_count;
    uint32_t position_test[4];
    uint16_t vector_test[3];
    uint32_t clip_matrix[16];
    uint32_t vector_matrix[9];
    uint32_t diagnostics[G3D_HW_FRAME_DIAGNOSTIC_WORDS];
} ArkeonEidosHardware3dOutput;

int32_t arkeon_eidos_g3d_finish(
    uint32_t previous_frame_count,
    uint8_t *rgba,
    size_t rgba_capacity,
    ArkeonEidosHardware3dOutput *output)
{
    const size_t frame_bytes = (size_t)G3D_SCREEN_W * (size_t)G3D_SCREEN_H * 4u;
    const u8 *frame;
    uint32_t current;
    uint32_t i;

    if (arkeon_eidos_g3d_io == NULL || rgba == NULL || rgba_capacity < frame_bytes
        || output == NULL) {
        return -1;
    }

    g3d_hw_flush();
    g3d_hw_refresh();
    current = g3d_hw_frame_count();
    memset(output, 0, sizeof(*output));
    output->frame_count = current;
    output->unsupported = g3d_hw_unsupported();
    output->gxstat = g3d_hw_gxstat();
    g3d_hw_frame_diagnostics(output->diagnostics);
    output->ram_count = bw_io_read32(G3D_HW_RAM_COUNT);
    for (i = 0; i < 4u; i++) {
        output->position_test[i] = bw_io_read32(G3D_HW_POS_RESULT + i * 4u);
    }
    for (i = 0; i < 3u; i++) {
        output->vector_test[i] = bw_io_read16(G3D_HW_VEC_RESULT + i * 2u);
    }
    for (i = 0; i < 16u; i++) {
        output->clip_matrix[i] = bw_io_read32(G3D_HW_CLIPMTX_RESULT + i * 4u);
    }
    for (i = 0; i < 9u; i++) {
        output->vector_matrix[i] = bw_io_read32(G3D_HW_VECMTX_RESULT + i * 4u);
    }

    if (current != previous_frame_count) {
        frame = g3d_hw_frame();
        if (frame == NULL) {
            return -2;
        }
        memcpy(rgba, frame, frame_bytes);
        output->frame_available = 1u;
    }
    return 0;
}

void arkeon_eidos_g3d_unbind(void)
{
    arkeon_eidos_g3d_io = NULL;
    arkeon_eidos_g3d_io_size = 0;
    memset(arkeon_eidos_g3d_vram_slots, 0, sizeof(arkeon_eidos_g3d_vram_slots));
    memset(arkeon_eidos_g3d_vram_sizes, 0, sizeof(arkeon_eidos_g3d_vram_sizes));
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

static const u8 *arkeon_eidos_find_bmd0(const u8 *data, u32 size)
{
    u32 offset;
    if (data == NULL || size < 4u) {
        return NULL;
    }
    for (offset = 0; offset <= size - 4u; offset++) {
        if (memcmp(data + offset, "BMD0", 4u) == 0) {
            return data + offset;
        }
    }
    return NULL;
}

int32_t arkeon_eidos_model_resource_info(
    const void *opaque,
    uint32_t *mdl0_offset,
    uint32_t *mdl0_size,
    uint32_t *model_count)
{
    const ArkeonEidosModel *handle = (const ArkeonEidosModel *)opaque;
    const u8 *bmd0;
    const u8 *mdl0;
    G3dResDict dictionary;
    u32 block_size = 0;
    size_t offset;

    if (handle == NULL || mdl0_offset == NULL
        || mdl0_size == NULL || model_count == NULL
        || handle->model.raw == NULL) {
        return -1;
    }
    bmd0 = arkeon_eidos_find_bmd0(handle->model.raw, handle->model.raw_size);
    if (bmd0 == NULL) {
        return -1;
    }
    mdl0 = g3d_container_block(
        bmd0,
        handle->model.raw_size - (u32)(bmd0 - handle->model.raw),
        "MDL0",
        &block_size
    );
    if (mdl0 == NULL || block_size < 16u
        || g3d_dict_parse(&dictionary, mdl0, block_size, 8u) != 0
        || dictionary.entry_size != 4u || dictionary.count == 0u) {
        return -1;
    }
    offset = (size_t)(mdl0 - handle->model.raw);
    if (offset > UINT32_MAX) {
        return -1;
    }
    *mdl0_offset = (uint32_t)offset;
    *mdl0_size = block_size;
    *model_count = dictionary.count;
    return 0;
}

int32_t arkeon_eidos_model_draw_item_info(
    const void *opaque,
    uint32_t index,
    uint32_t *shape,
    uint32_t *node,
    int32_t world_matrix[16])
{
    const ArkeonEidosModel *handle = (const ArkeonEidosModel *)opaque;
    uint32_t shape_index;
    uint32_t node_index;
    const G3dModelNode *model_node;
    u32 matrix_index;

    if (handle == NULL || shape == NULL || node == NULL || world_matrix == NULL) {
        return -1;
    }

    if (handle->model.n_draws != 0u) {
        const G3dModelDraw *draw = g3d_model_draw(&handle->model, index);
        if (draw == NULL) {
            return -1;
        }
        shape_index = draw->shape;
        node_index = draw->node;
    } else {
        if (index >= handle->model.n_shapes) {
            return -1;
        }
        shape_index = index;
        node_index = handle->model.shapes[index].node;
    }
    if (shape_index >= handle->model.n_shapes) {
        return -1;
    }

    for (matrix_index = 0; matrix_index < 16u; matrix_index++) {
        world_matrix[matrix_index] =
            (matrix_index % 5u == 0u) ? (1 << 12) : 0;
    }
    if (node_index != UINT32_MAX) {
        model_node = g3d_model_node(&handle->model, node_index);
        if (model_node == NULL) {
            return -1;
        }
        memcpy(world_matrix, model_node->world.m, sizeof(model_node->world.m));
    }
    *shape = shape_index;
    *node = node_index;
    return 0;
}

int32_t arkeon_eidos_model_shape_display_list(
    const void *opaque,
    uint32_t shape,
    const uint8_t **bytes,
    uint32_t *size)
{
    const ArkeonEidosModel *handle = (const ArkeonEidosModel *)opaque;
    if (handle == NULL) {
        return -1;
    }
    return g3d_model_shape_display_list(&handle->model, shape, bytes, size);
}

static const u8 *arkeon_find_bmd0(const u8 *data, u32 size)
{
    u32 offset;
    if (data == NULL || size < 4u) {
        return NULL;
    }
    for (offset = 0; offset <= size - 4u; offset++) {
        if (memcmp(data + offset, "BMD0", 4u) == 0) {
            return data + offset;
        }
    }
    return NULL;
}

int32_t arkeon_eidos_model_resource_info(
    const void *opaque,
    uint32_t *mdl0_offset,
    uint32_t *mdl0_size,
    uint32_t *model_count)
{
    const ArkeonEidosModel *handle = (const ArkeonEidosModel *)opaque;
    const u8 *bmd0;
    const u8 *mdl0;
    G3dResDict dictionary;
    u32 block_size = 0;
    size_t offset;

    if (handle == NULL || mdl0_offset == NULL
        || mdl0_size == NULL || model_count == NULL
        || handle->model.raw == NULL) {
        return -1;
    }
    bmd0 = arkeon_find_bmd0(handle->model.raw, handle->model.raw_size);
    if (bmd0 == NULL) {
        return -1;
    }
    mdl0 = g3d_container_block(
        bmd0,
        handle->model.raw_size - (u32)(bmd0 - handle->model.raw),
        "MDL0",
        &block_size
    );
    if (mdl0 == NULL || block_size < 16u
        || g3d_dict_parse(&dictionary, mdl0, block_size, 8u) != 0
        || dictionary.entry_size != 4u || dictionary.count == 0u) {
        return -1;
    }
    offset = (size_t)(mdl0 - handle->model.raw);
    if (offset > UINT32_MAX || block_size > UINT32_MAX) {
        return -1;
    }
    *mdl0_offset = (uint32_t)offset;
    *mdl0_size = block_size;
    *model_count = dictionary.count;
    return 0;
}

int32_t arkeon_eidos_model_draw_item_info(
    const void *opaque,
    uint32_t index,
    uint32_t *shape,
    uint32_t *node,
    int32_t world_matrix[16])
{
    const ArkeonEidosModel *handle = (const ArkeonEidosModel *)opaque;
    uint32_t shape_index;
    uint32_t node_index;
    const G3dModelNode *model_node;
    u32 matrix_index;

    if (handle == NULL || shape == NULL || node == NULL
        || world_matrix == NULL) {
        return -1;
    }

    if (handle->model.n_draws != 0u) {
        const G3dModelDraw *draw = g3d_model_draw(&handle->model, index);
        if (draw == NULL) {
            return -1;
        }
        shape_index = draw->shape;
        node_index = draw->node;
    } else {
        if (index >= handle->model.n_shapes) {
            return -1;
        }
        shape_index = index;
        node_index = handle->model.shapes[index].node;
    }
    if (shape_index >= handle->model.n_shapes) {
        return -1;
    }

    for (matrix_index = 0; matrix_index < 16u; matrix_index++) {
        world_matrix[matrix_index] = (matrix_index % 5u == 0u) ? (1 << 12) : 0;
    }
    if (node_index != UINT32_MAX) {
        model_node = g3d_model_node(&handle->model, node_index);
        if (model_node == NULL) {
            return -1;
        }
        memcpy(world_matrix, model_node->world.m, sizeof(model_node->world.m));
    }
    *shape = shape_index;
    *node = node_index;
    return 0;
}

int32_t arkeon_eidos_model_shape_display_list(
    const void *opaque,
    uint32_t shape,
    const uint8_t **bytes,
    uint32_t *size)
{
    const ArkeonEidosModel *handle = (const ArkeonEidosModel *)opaque;
    if (handle == NULL) {
        return -1;
    }
    return g3d_model_shape_display_list(&handle->model, shape, bytes, size);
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


