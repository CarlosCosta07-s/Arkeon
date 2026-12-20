#ifndef ARKEON_POKEPLATINUM_NITRO_GX_TYPES_H
#define ARKEON_POKEPLATINUM_NITRO_GX_TYPES_H

/*
 * GX 3D value types and the NNS Fnd allocator layout that Platinum headers
 * embed by value (struct fields), so they cannot stay opaque.
 *
 * Copyright (c) 2026 Arkeon contributors. Arkeon's own definitions of
 * hardware facts documented for the DS 3D engine (POLYGON_ATTR cull and mode
 * fields, FOG_CNT blend and slope fields, the 4x3 fixed-point matrix) and the
 * allocator object layout used by pret/pokeplatinum headers. No Nintendo SDK
 * source or header was copied; values are the ones the hardware registers
 * define and the ones Platinum's own code relies on.
 */
#include <stdint.h>

/* POLYGON_ATTR bits 4-5. */
typedef enum GXPolygonMode {
    GX_POLYGONMODE_MODULATE = 0,
    GX_POLYGONMODE_DECAL = 1,
    GX_POLYGONMODE_TOON = 2,
    GX_POLYGONMODE_SHADOW = 3
} GXPolygonMode;

/* POLYGON_ATTR bits 6-7 (which faces are culled). */
typedef enum GXCull {
    GX_CULL_ALL = 0,
    GX_CULL_FRONT = 1,
    GX_CULL_BACK = 2,
    GX_CULL_NONE = 3
} GXCull;

/* DISP3DCNT bit 6: fog applies to color and alpha, or to alpha only. */
typedef enum GXFogBlend {
    GX_FOGBLEND_COLOR_ALPHA = 0,
    GX_FOGBLEND_ALPHA = 1
} GXFogBlend;

/* FOG_CNT bits 8-11: depth shift of the fog density table steps. */
typedef enum GXFogSlope {
    GX_FOGSLOPE_0x8000 = 1,
    GX_FOGSLOPE_0x4000 = 2,
    GX_FOGSLOPE_0x2000 = 3,
    GX_FOGSLOPE_0x1000 = 4,
    GX_FOGSLOPE_0x0800 = 5,
    GX_FOGSLOPE_0x0400 = 6,
    GX_FOGSLOPE_0x0200 = 7,
    GX_FOGSLOPE_0x0100 = 8,
    GX_FOGSLOPE_0x0080 = 9,
    GX_FOGSLOPE_0x0040 = 10,
    GX_FOGSLOPE_0x0020 = 11
} GXFogSlope;

/* 4x3 matrix of 20.12 fixed-point values (geometry engine layout). */
typedef struct MtxFx43 {
    int32_t _00, _01, _02;
    int32_t _10, _11, _12;
    int32_t _20, _21, _22;
    int32_t _30, _31, _32;
} MtxFx43;

/*
 * NNS Fnd allocator: function table, heap handle and two parameters. Four
 * words on the 32-bit DS; the host uses explicit-width members for the two
 * u32 parameters and pointer-sized members for the pointers, because the
 * object is created and consumed only by host code.
 */
typedef struct NNSFndAllocator {
    const void *pFunc;
    void *pHeap;
    uint32_t heapParam1;
    uint32_t heapParam2;
} NNSFndAllocator;

#endif
