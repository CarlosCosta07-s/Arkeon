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

/* GX/fixed-point types used by the narrow NNS G3D declarations below. */
#include <nitro/gx.h>
#include <nitro/gx/g3.h>
#include <nitro/fx/fx.h>
#include <nitro/gx_types.h>

typedef struct { uint32_t opaque[4]; } NNSG2dImageProxy;
typedef struct { uint32_t opaque[4]; } NNSG2dImagePaletteProxy;
typedef struct { uint32_t opaque[4]; } NNSG2dCharacterData;
/*
 * Palette resource view. Host-only layout owned by Arkeon: Platinum code reads
 * `pRawData` (the colour words) and nothing else; the loader that fills it is
 * Arkeon's own NNS g2d implementation, so the layout is not a DS ABI.
 */
typedef struct NNSG2dPaletteData {
    uint32_t fmt;
    uint32_t szByte;
    void *pRawData;
} NNSG2dPaletteData;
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

/* NitroSystem g2d value type returned by sprite query APIs. */
typedef struct NNSG2dSVec2 {
    int16_t x;
    int16_t y;
} NNSG2dSVec2;

/* Used only as a pointer in the sprite API declarations. */
typedef struct NNSG2dImageAttr NNSG2dImageAttr;

/* Opaque resource handles used by declarations in resource_collection.h.
 * Only the integer handles are complete values in this probe; 3D resources
 * are pointer-only declarations here. */
typedef uint32_t NNSGfdTexKey;
typedef uint32_t NNSGfdPlttKey;
typedef struct NNSG3dResTex NNSG3dResTex;
typedef struct NNSG3dResFileHeader NNSG3dResFileHeader;
typedef struct NNSG3dResMdl NNSG3dResMdl;
typedef struct NNSG3dResMdlSet NNSG3dResMdlSet;
/*
 * Exact NNSG3dAnmObj field prefix from the pinned NitroSystem kernel.h.
 * The host build uses host pointers because these objects are allocated and
 * consumed by host services; this is not an ARM9 persisted/wire structure.
 */
typedef struct NNSG3dAnmObj_ {
    fx32 frame;
    fx32 ratio;
    void *resAnm;
    void *funcAnm;
    struct NNSG3dAnmObj_ *next;
    const NNSG3dResTex *resTex;
    u8 priority;
    u8 numMapData;
    u16 mapData[1];
} NNSG3dAnmObj;
typedef struct NNSG2dScreenData NNSG2dScreenData;
typedef struct NNSG2dAnimBankData NNSG2dAnimBankData;

/*
 * Parse-only storage placeholder for an NNS render object embedded in the
 * transient Billboard type. No SaveTable persisted structure stores a
 * Billboard/NNS render object; this type must never be used in ABI/layout
 * measurements or runtime code.
 */
typedef struct NNSG3dRenderObj {
    uint32_t save_probe_placeholder;
} NNSG3dRenderObj;

/*
 * NitroSystem function signatures referenced by title_screen.c. These
 * declarations permit compiling the original translation unit only; the
 * host implementations/link closure are still required before overlay 77
 * can be registered or executed.
 */
NNSG3dAnmObj *NNS_G3dAllocAnmObj(
    NNSFndAllocator *allocator,
    const void *animation,
    const NNSG3dResMdl *model
);
void NNS_G3dFreeAnmObj(NNSFndAllocator *allocator, NNSG3dAnmObj *animation);
void *NNS_G3dGetAnmByIdx(const void *resource, u32 index);
NNSG3dResTex *NNS_G3dGetTex(const NNSG3dResFileHeader *header);
void NNS_G3dAnmObjInit(
    NNSG3dAnmObj *object,
    void *animation,
    const NNSG3dResMdl *model,
    const NNSG3dResTex *texture
);
void NNS_G3dRenderObjAddAnmObj(NNSG3dRenderObj *renderObject, NNSG3dAnmObj *animation);
fx32 NNS_G3dAnmObjGetNumFrame(const NNSG3dAnmObj *animation);
void NNS_G3dMdlUseMdlAlpha(NNSG3dResMdl *model);
void NNS_G3dMdlUseMdlPolygonID(NNSG3dResMdl *model);
void NNS_G3dGlbLightVector(GXLightId light, fx16 x, fx16 y, fx16 z);
void NNS_G3dGlbLightColor(GXLightId light, GXRgb color);
void NNS_G3dGePushMtx(void);
void NNS_G3dGePopMtx(int count);

typedef enum NNS_G2D_VRAM_TYPE {
    NNS_G2D_VRAM_TYPE_HOST_PLACEHOLDER = 0
} NNS_G2D_VRAM_TYPE;

typedef enum NNSG2dSurfaceType {
    NNS_G2D_SURFACE_TYPE_HOST_PLACEHOLDER = 0
} NNSG2dSurfaceType;

#endif
