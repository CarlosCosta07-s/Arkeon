/*
 * Arkeon host declarations for the generic Nintendo DS fx16 angle table.
 * The table is generated from fixed-point math at build time; no ROM bytes
 * or game-specific data are included.
 */
#ifndef ARKEON_FX_TRIG_H
#define ARKEON_FX_TRIG_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef int16_t fx16;

#define ARKEON_FX_SINCOS_TABLE_LENGTH 8192

extern const fx16 FX_SinCosTable_[ARKEON_FX_SINCOS_TABLE_LENGTH];

fx16 FX_SinIdx(int angle);
fx16 FX_CosIdx(int angle);

#ifdef __cplusplus
}
#endif

#endif
