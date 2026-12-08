#include <string.h>

#include "audio.h"
#include "frame.h"
#include "g3d.h"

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
