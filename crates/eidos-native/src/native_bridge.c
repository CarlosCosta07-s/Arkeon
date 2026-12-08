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
