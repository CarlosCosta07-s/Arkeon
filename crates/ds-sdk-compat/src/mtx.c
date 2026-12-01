/*
 * Matrix construction routines derived from Project-Holon/eidos:
 *   sdk/asm/MTX_Rot22_.c
 *   sdk/asm/MTX_RotX33_.c
 *   sdk/asm/MTX_RotY33_.c
 *   sdk/asm/MTX_RotZ33_.c
 *   sdk/asm/MTX_RotY43_.c
 *   sdk/asm/MTX_Scale43_.c
 *
 * Copyright (c) 2026 Oukil Ilias. Used under the MIT License.
 * Full notice: LICENSES/EIDOS-MIT.txt
 *
 * Arkeon adaptation:
 *   - use local C declarations for the SDK matrix layouts;
 *   - preserve raw fx32 bit patterns and wrapping negation via unsigned math;
 *   - keep generic MTX symbols isolated from the Platinum renderer.
 *
 * fx32 uses 20.12 fixed point; one is 0x1000.
 */

#include <stdint.h>

#include "arkeon_mtx.h"

#define FX32_ONE 0x1000u

void MTX_Rot22_(MtxFx22 *destination, int32_t sin_value, int32_t cos_value)
{
    uint32_t *matrix = (uint32_t *)destination->elements;

    matrix[0] = (uint32_t)cos_value;
    matrix[1] = (uint32_t)sin_value;
    matrix[2] = 0u - (uint32_t)sin_value;
    matrix[3] = (uint32_t)cos_value;
}

void MTX_RotX33_(MtxFx33 *destination, int32_t sin_value, int32_t cos_value)
{
    uint32_t *matrix = (uint32_t *)destination->elements;

    matrix[0] = FX32_ONE;
    matrix[1] = 0;
    matrix[2] = 0;
    matrix[3] = 0;
    matrix[4] = (uint32_t)cos_value;
    matrix[5] = (uint32_t)sin_value;
    matrix[6] = 0;
    matrix[7] = 0u - (uint32_t)sin_value;
    matrix[8] = (uint32_t)cos_value;
}

void MTX_RotY33_(MtxFx33 *destination, int32_t sin_value, int32_t cos_value)
{
    uint32_t *matrix = (uint32_t *)destination->elements;

    matrix[0] = (uint32_t)cos_value;
    matrix[1] = 0;
    matrix[2] = 0u - (uint32_t)sin_value;
    matrix[3] = 0;
    matrix[4] = FX32_ONE;
    matrix[5] = 0;
    matrix[6] = (uint32_t)sin_value;
    matrix[7] = 0;
    matrix[8] = (uint32_t)cos_value;
}

void MTX_RotZ33_(MtxFx33 *destination, int32_t sin_value, int32_t cos_value)
{
    uint32_t *matrix = (uint32_t *)destination->elements;

    matrix[0] = (uint32_t)cos_value;
    matrix[1] = (uint32_t)sin_value;
    matrix[2] = 0;
    matrix[3] = 0u - (uint32_t)sin_value;
    matrix[4] = (uint32_t)cos_value;
    matrix[5] = 0;
    matrix[6] = 0;
    matrix[7] = 0;
    matrix[8] = FX32_ONE;
}

void MTX_RotY43_(MtxFx43 *destination, int32_t sin_value, int32_t cos_value)
{
    uint32_t *matrix = (uint32_t *)destination->elements;

    matrix[0] = (uint32_t)cos_value;
    matrix[1] = 0;
    matrix[2] = 0u - (uint32_t)sin_value;
    matrix[3] = 0;
    matrix[4] = FX32_ONE;
    matrix[5] = 0;
    matrix[6] = (uint32_t)sin_value;
    matrix[7] = 0;
    matrix[8] = (uint32_t)cos_value;
    matrix[9] = 0;
    matrix[10] = 0;
    matrix[11] = 0;
}

void MTX_Scale43_(MtxFx43 *destination, int32_t x, int32_t y, int32_t z)
{
    uint32_t *matrix = (uint32_t *)destination->elements;
    uint32_t index;

    for (index = 0; index < 12u; index++) {
        matrix[index] = 0;
    }
    matrix[0] = (uint32_t)x;
    matrix[4] = (uint32_t)y;
    matrix[8] = (uint32_t)z;
}
