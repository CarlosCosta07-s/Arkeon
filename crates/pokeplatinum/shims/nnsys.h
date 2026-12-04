#ifndef ARKEON_POKEPLATINUM_NNSYS_SHIM_H
#define ARKEON_POKEPLATINUM_NNSYS_SHIM_H

/*
 * Narrow declaration shim for NNS types pulled in transitively by Platinum
 * save-structure headers. These placeholder layouts are only sufficient to
 * parse unrelated sprite/renderer declarations while compiling the original
 * SaveTable size functions. They are not NitroSystem ABI definitions and
 * must never be used to measure or access NNS objects.
 */
#include <stdint.h>

/* Nitro OS arena selector used by heap declarations; not a live OS API. */
typedef enum OSArenaId {
    OS_ARENA_MAIN = 0,
    OS_ARENA_SUB = 1
} OSArenaId;

/* FND allocator is passed by pointer in heap declarations only. */
typedef struct NNSFndAllocator NNSFndAllocator;

typedef struct { uint32_t opaque[4]; } NNSG2dImageProxy;
typedef struct { uint32_t opaque[4]; } NNSG2dImagePaletteProxy;
typedef struct { uint32_t opaque[4]; } NNSG2dCharacterData;
typedef struct { uint32_t opaque[4]; } NNSG2dPaletteData;
typedef struct { uint32_t opaque[4]; } NNSG2dCellTransferState;
typedef struct { uint32_t opaque[4]; } NNSG2dCellDataBank;
typedef struct { uint32_t opaque[4]; } NNSG2dCellAnimBankData;
typedef struct { uint32_t opaque[4]; } NNSG2dCellAnimation;
typedef struct { uint32_t opaque[4]; } NNSG2dMultiCellAnimation;
typedef struct { uint32_t opaque[4]; } NNSG2dMultiCellDataBank;
typedef struct { uint32_t opaque[4]; } NNSG2dMultiCellAnimBankData;
typedef struct { uint32_t opaque[4]; } NNSG2dNode;
typedef struct { uint32_t opaque[4]; } NNSG2dRendererInstance;
typedef struct { uint32_t opaque[4]; } NNSG2dRenderSurface;
typedef struct { uint32_t opaque[4]; } NNSG2dViewRect;
typedef struct { uint32_t opaque[4]; } NNSG2dOamManagerInstance;

/* Opaque resource handles used by declarations in resource_collection.h.
 * Only the integer handles are complete values in this probe; 3D resources
 * are pointer-only declarations here. */
typedef uint32_t NNSGfdTexKey;
typedef uint32_t NNSGfdPlttKey;
typedef struct NNSG3dResTex NNSG3dResTex;
typedef struct NNSG3dResFileHeader NNSG3dResFileHeader;

typedef enum NNS_G2D_VRAM_TYPE {
    NNS_G2D_VRAM_TYPE_HOST_PLACEHOLDER = 0
} NNS_G2D_VRAM_TYPE;

typedef enum NNSG2dSurfaceType {
    NNS_G2D_SURFACE_TYPE_HOST_PLACEHOLDER = 0
} NNSG2dSurfaceType;

#endif
