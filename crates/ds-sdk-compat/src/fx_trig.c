/*
 * Generic fixed-point trigonometric lookup operations based on the
 * Project-Holon/eidos algorithm in engine/g2d/affine.c.
 *
 * Copyright (c) 2026 Oukil Ilias. Used under the MIT License.
 * Full notice: LICENSES/EIDOS-MIT.txt
 *
 * The 4096-entry sine sequence is generated independently in build.rs using
 * a 2.30 fixed-point Taylor series; this file exposes the Nintendo DS symbol
 * and the SDK's 16-bit binary-angle lookup convention.
 */

#include "arkeon_fx_trig.h"

fx16 FX_SinIdx(int angle)
{
    if (angle < 0 || angle > 65535) {
        return 0;
    }
    return FX_SinCosTable_[((unsigned int)angle >> 4) * 2u];
}

fx16 FX_CosIdx(int angle)
{
    if (angle < 0 || angle > 65535) {
        return 0;
    }
    return FX_SinCosTable_[((unsigned int)angle >> 4) * 2u + 1u];
}
