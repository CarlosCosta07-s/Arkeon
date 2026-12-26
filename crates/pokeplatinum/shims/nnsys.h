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
#include <stddef.h>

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

/*
 * NNS g2d image, palette and character data. These layouts are host-only and
 * owned by Arkeon: NitroSystem is closed source, so Platinum code is given the
 * fields it actually reads (named as in the original) and every other access
 * goes through the Arkeon g2d implementation. They are not DS ABI structures.
 *
 * Image attributes follow the NitroSystem names: size in pixels, texture
 * format and whether the sprite uses the extended palette.
 */
/*
 * Host-side NitroSystem image proxy layouts. VRAM address slots follow
 * NNS_G2D_VRAM_TYPE (3D main, 2D main, 2D sub); pointers are process-local.
 */
typedef struct NNSG2dVRamLocation {
    uint32_t baseAddrOfVram[3];
} NNSG2dVRamLocation;

typedef struct NNSG2dImageAttr {
    uint32_t sizeS;
    uint32_t sizeT;
    uint32_t fmt;
    int bExtendedPlt;
    uint32_t plttUse;
    uint32_t mappingType;
} NNSG2dImageAttr;

typedef struct NNSG2dImageProxy {
    NNSG2dVRamLocation vramLocation;
    NNSG2dImageAttr attr;
} NNSG2dImageProxy;

typedef struct NNSG2dImagePaletteProxy {
    uint32_t fmt;
    int bExtendedPlt;
    NNSG2dVRamLocation vramLocation;
} NNSG2dImagePaletteProxy;

/* Character (tile) data. W and H are in tiles; mappingType is a GXOBJVRamModeChar. */
typedef struct NNSG2dCharacterData {
    uint32_t pixelFmt;
    uint16_t H;
    uint16_t W;
    uint32_t mappingType;
    uint32_t characterFmt;
    uint32_t szByte;
    void *pRawData;
} NNSG2dCharacterData;

/* NSCR view; rawData is an in-place variable-length tilemap payload. */
typedef struct NNSG2dScreenData {
    uint16_t screenWidth;
    uint16_t screenHeight;
    uint16_t colorMode;
    uint16_t screenFormat;
    uint32_t szByte;
    uint32_t rawData[1];
} NNSG2dScreenData;

#define NNS_G2D_VRAM_ADDR_NONE ((uint32_t)0xFFFFFFFFu)
/*
 * Palette resource view. Host-only layout owned by Arkeon: Platinum code reads
 * `pRawData` (the colour words) and nothing else; the loader that fills it is
 * Arkeon's own NNS g2d implementation, so the layout is not a DS ABI.
 */
typedef struct NNSG2dPaletteCompressInfo {
    uint16_t numPalette;
    uint16_t pad16;
    void *pPlttIdxTbl;
} NNSG2dPaletteCompressInfo;

typedef struct NNSG2dPaletteData {
    uint32_t fmt;
    uint32_t szByte;
    void *pRawData;
    int bExtendedPlt;
} NNSG2dPaletteData;

/*
 * Host-native cell-transfer slot, owned by the caller's array
 * (CellTransfer_New). Fields mirror NitroSystem's per-engine state but use
 * explicit destination addresses instead of the SDK VRAM-location union.
 */
typedef struct NNSG2dCellTransferState {
    uint32_t dstAddr[3];       /* 3D main, 2D main OBJ, 2D sub OBJ */
    uint32_t szDst;
    const void *pSrcNCGR;      /* 2D OBJ character source */
    const void *pSrcNCBR;      /* 3D bitmap source */
    uint32_t szSrcData;
    uint32_t bActive;
    uint32_t bDrawn;           /* bit per NNS_G2D_VRAM_TYPE */
    uint32_t bTransferRequested;
    uint32_t srcOffset;
    uint32_t szByte;
} NNSG2dCellTransferState;
/*
 * Host-native NCER/CEBK view. Cell records use the renderer's NNSG2dCellData
 * layout declared below; file offsets are relocated into owned sidecars.
 */
typedef struct NNSG2dCellData NNSG2dCellData;

typedef struct NNSG2dCellOAMAttrData {
    uint16_t attr0;
    uint16_t attr1;
    uint16_t attr2;
} NNSG2dCellOAMAttrData;

typedef struct NNSG2dCellVramTransferData {
    uint32_t srcDataOffset;
    uint32_t szByte;
} NNSG2dCellVramTransferData;

typedef struct NNSG2dVramTransferData {
    uint32_t szByteMax;
    NNSG2dCellVramTransferData *pCellTransferDataArray;
} NNSG2dVramTransferData;

typedef enum NNSG2dCharacterDataMappingType {
    NNS_G2D_CHARACTERMAPPING_1D_32 = 0,
    NNS_G2D_CHARACTERMAPPING_1D_64 = 1,
    NNS_G2D_CHARACTERMAPPING_1D_128 = 2,
    NNS_G2D_CHARACTERMAPPING_1D_256 = 3,
    NNS_G2D_CHARACTERMAPPING_2D = 4,
    NNS_G2D_CHARACTERMAPPING_MAX = 5
} NNSG2dCharacterDataMappingType;

#define NNS_G2D_CELLBK_ATTR_CELLWITHBR 0x1u

typedef struct NNSG2dCellDataBank {
    uint16_t numCells;
    uint16_t cellBankAttr;
    NNSG2dCellData *pCellDataArrayHead;
    NNSG2dCharacterDataMappingType mappingMode;
    NNSG2dVramTransferData *pVramTransferData;
    void *pStringBank;
    void *pExtendedData;
} NNSG2dCellDataBank;

/*
 * Host-native view of the NNS G2D animation bank. File offsets are relocated
 * into these pointer fields by NNS_G2dGetUnpackedAnimBank; the structs never
 * alias Nitro's 32-bit on-disk records and are not persisted in SaveTable.
 */
typedef struct NNSG2dAnimFrameData {
    void *pContent;
    uint16_t frames;
    uint16_t pad16;
} NNSG2dAnimFrameData;

enum {
    NNS_G2D_ANIMELEMENT_INDEX = 0,
    NNS_G2D_ANIMELEMENT_INDEX_SRT = 1,
    NNS_G2D_ANIMELEMENT_INDEX_T = 2
};

typedef struct NNSG2dAnimDataSRT {
    u16 index;
    u16 rotZ;
    fx32 sx;
    fx32 sy;
    s16 px;
    s16 py;
} NNSG2dAnimDataSRT;

typedef struct NNSG2dAnimDataT {
    u16 index;
    u16 pad_;
    s16 px;
    s16 py;
} NNSG2dAnimDataT;

typedef enum NNSG2dAnimationPlayMode {
    NNS_G2D_ANIMATIONPLAYMODE_INVALID = 0,
    NNS_G2D_ANIMATIONPLAYMODE_FORWARD = 1,
    NNS_G2D_ANIMATIONPLAYMODE_FORWARD_LOOP = 2,
    NNS_G2D_ANIMATIONPLAYMODE_REVERSE = 3,
    NNS_G2D_ANIMATIONPLAYMODE_REVERSE_LOOP = 4,
    NNS_G2D_ANIMATIONPLAYMODE_MAX = 5
} NNSG2dAnimationPlayMode;

typedef struct NNSG2dAnimSequenceData {
    uint16_t numFrames;
    uint16_t loopStartFrameIdx;
    uint32_t animType;
    NNSG2dAnimationPlayMode playMode;
    NNSG2dAnimFrameData *pAnmFrameArray;
} NNSG2dAnimSequenceData;

typedef struct NNSG2dAnimBankData {
    uint16_t numSequences;
    uint16_t numTotalFrames;
    NNSG2dAnimSequenceData *pSequenceArrayHead;
    NNSG2dAnimFrameData *pFrameArrayHead;
    void *pAnimContents;
    void *pStringBank;
    void *pExtendedData;
} NNSG2dAnimBankData;
typedef NNSG2dAnimSequenceData NNSG2dAnimSequence;
typedef NNSG2dAnimFrameData NNSG2dAnimFrame;

typedef NNSG2dAnimBankData NNSG2dCellAnimBankData;

typedef struct NNSG2dCellAnimation NNSG2dCellAnimation;
typedef struct { uint32_t opaque[4]; } NNSG2dMultiCellAnimation;
typedef struct { uint32_t opaque[4]; } NNSG2dMultiCellDataBank;
typedef struct { uint32_t opaque[4]; } NNSG2dMultiCellAnimBankData;
typedef struct { uint32_t opaque[4]; } NNSG2dNode;
typedef struct NNSG2dRendererInstance NNSG2dRendererInstance;
typedef struct NNSG2dRenderSurface NNSG2dRenderSurface;
typedef struct NNSG2dViewRect NNSG2dViewRect;
/* Full NitroSystem NNSG2dOamManagerInstance layout is declared below. */

/* NitroSystem g2d value type returned by sprite query APIs. */
typedef struct NNSG2dSVec2 {
    int16_t x;
    int16_t y;
} NNSG2dSVec2;

typedef struct NNSG2dFVec2 {
    fx32 x;
    fx32 y;
} NNSG2dFVec2;

/* Host renderer cell layout consumed by the original sprite/draw code. */
typedef struct NNSG2dCellBoundingRectS16 {
    s16 maxX;
    s16 maxY;
    s16 minX;
    s16 minY;
} NNSG2dCellBoundingRectS16;

#define NNS_G2D_CELLATTR_HAS_BR 0x0001u

struct NNSG2dCellData {
    u16 numOAMAttrs;
    u16 cellAttr;
    GXOamAttr *pOamAttrArray;
    NNSG2dCellBoundingRectS16 boundingRect;
    s16 boundingSphereR;
    s16 pad16_;
};
const NNSG2dCellBoundingRectS16 *NNS_G2dGetCellBoundingRect(
    const NNSG2dCellData *cell);
fx32 NNS_G2dGetCellBoundingSphereR(const NNSG2dCellData *cell);
BOOL NNS_G2dCellHasBR(const NNSG2dCellData *cell);
int Arkeon_NNS_G2dRenderViewProbe(void);
int Arkeon_NNS_G2dRenderOamSurfaceProbe(void);

typedef enum NNSG2dAnimCallbackType {
    NNS_G2D_ANMCALLBACKTYPE_NONE = 0,
    NNS_G2D_ANMCALLBACKTYPE_LAST_FRM = 1,
    NNS_G2D_ANMCALLBACKTYPE_SPEC_FRM = 2,
    NNS_G2D_ANMCALLBACKTYPE_EVER_FRM = 3,
    NNS_G2D_ANMCALLBACKTYPE_MAX = 4
} NNSG2dAnmCallbackType;

typedef void (*NNSG2dAnmCallBackPtr)(u32 param, fx32 currentFrame);

typedef struct NNSG2dCallBackFunctor {
    NNSG2dAnmCallbackType type;
    u32 param;
    NNSG2dAnmCallBackPtr pFunc;
    u16 frameIdx;
    u16 pad16_;
} NNSG2dCallBackFunctor, NNSG2dAnimCallBackFunctor;

typedef struct NNSG2dAnimController {
    const NNSG2dAnimFrameData *pCurrent;
    const NNSG2dAnimFrameData *pActiveCurrent;
    BOOL bReverse;
    BOOL bActive;
    fx32 currentTime;
    fx32 speed;
    NNSG2dAnimationPlayMode overriddenPlayMode;
    const NNSG2dAnimSequence *pAnimSequence;
    NNSG2dAnimCallBackFunctor callbackFunctor;
} NNSG2dAnimController;

typedef enum NNSG2dSRTControlType {
    NNS_G2D_SRTCONTROLTYPE_INVALID = 0,
    NNS_G2D_SRTCONTROLTYPE_SRT = 1,
    NNS_G2D_SRTCONTROLTYPE_MTX2D = 2,
    NNS_G2D_SRTCONTROLTYPE_MTX3D = 3,
    NNS_G2D_SRTCONTROLTYPE_MAX = 4
} NNSG2dSRTControlType;

enum {
    NNS_G2D_AFFINEENABLE_NONE = 0,
    NNS_G2D_AFFINEENABLE_SCALE = 1 << 1,
    NNS_G2D_AFFINEENABLE_ROTATE = 1 << 2,
    NNS_G2D_AFFINEENABLE_TRANS = 1 << 3
};

typedef union NNSG2dSRTData {
    struct {
        NNSG2dFVec2 scale;
        NNSG2dSVec2 trans;
        u16 rotZ;
        u16 SRT_EnableFlag;
    };
    MtxFx32 mtx;
} NNSG2dSRTData;

typedef struct NNSG2dSRTControl {
    NNSG2dSRTControlType type;
    NNSG2dSRTData srtData;
} NNSG2dSRTControl;

#define NNS_G2D_INVALID_CELL_TRANSFER_STATE_HANDLE 0xFFFFFFFFu

struct NNSG2dCellAnimation {
    NNSG2dAnimController animCtrl;
    const NNSG2dCellData *pCurrentCell;
    const NNSG2dCellDataBank *pCellDataBank;
    u32 cellTransferStateHandle;
    NNSG2dSRTControl srtCtrl;
};

/* NNSG2dImageAttr is defined with the image proxy above. */

/* Opaque resource handles used by declarations in resource_collection.h.
 * Only the integer handles are complete values in this probe; 3D resources
 * are pointer-only declarations here. */
typedef u32 NNSGfdTexKey;
typedef u32 NNSGfdPlttKey;
typedef NNSGfdTexKey NNSG3dTexKey;
typedef NNSGfdPlttKey NNSG3dPlttKey;

#define NNS_GFD_ALLOC_ERROR_TEXKEY ((u32)0x00000000)
#define NNS_GFD_ALLOC_ERROR_PLTTKEY ((u32)0x00000000)

/* NitroSystem G3D resource flags from the pinned SDK contract. */
#define NNS_G3D_RESTEX_LOADED 0x0001u
#define NNS_G3D_RESTEX4x4_LOADED 0x0001u
#define NNS_G3D_RESPLTT_USEPLTT4 0x8000u

/* The upstream NNS null assertion maps to the host's fail-fast assertion. */
#ifndef NNS_G3D_NULL_ASSERT
#define NNS_G3D_NULL_ASSERT(pointer) GF_ASSERT((pointer) != NULL)
#endif

/* NitroSystem G3D binary resource headers/containers used by title_screen. */
typedef struct NNSG3dResFileHeader_ {
    union { char signature[4]; u32 sigVal; };
    u16 byteOrder;
    u16 version;
    u32 fileSize;
    u16 headerSize;
    u16 dataBlocks;
} NNSG3dResFileHeader;

typedef struct NNSG3dResDataBlockHeader_ {
    union { u32 kind; char chr[4]; };
    u32 size;
} NNSG3dResDataBlockHeader;

typedef struct NNSG3dResDictTreeNode_ {
    u8 refBit;
    u8 idxLeft;
    u8 idxRight;
    u8 idxEntry;
} NNSG3dResDictTreeNode;

typedef struct NNSG3dResDict_ {
    u8 revision;
    u8 numEntry;
    u16 sizeDictBlk;
    u16 dummy_;
    u16 ofsEntry;
    NNSG3dResDictTreeNode node[1];
} NNSG3dResDict;

typedef struct NNSG3dResTexInfo_ {
    NNSGfdTexKey vramKey;
    u16 sizeTex;
    u16 ofsDict;
    u16 flag;
    u16 dummy_;
    u32 ofsTex;
} NNSG3dResTexInfo;

typedef struct NNSG3dResTex4x4Info_ {
    NNSGfdTexKey vramKey;
    u16 sizeTex;
    u16 ofsDict;
    u16 flag;
    u16 dummy_;
    u32 ofsTex;
    u32 ofsTexPlttIdx;
} NNSG3dResTex4x4Info;

typedef struct NNSG3dResPlttInfo_ {
    NNSGfdTexKey vramKey;
    u16 sizePltt;
    u16 flag;
    u16 ofsDict;
    u16 dummy_;
    u32 ofsPlttData;
} NNSG3dResPlttInfo;

typedef struct NNSG3dResTex_ {
    NNSG3dResDataBlockHeader header;
    NNSG3dResTexInfo texInfo;
    NNSG3dResTex4x4Info tex4x4Info;
    NNSG3dResPlttInfo plttInfo;
    NNSG3dResDict dict;
} NNSG3dResTex;

/* NitroSystem resource dictionary entry header and fixed-width name. */
typedef struct NNSG3dResDictEntryHeader_ {
    u16 sizeUnit;
    u16 ofsName;
    u8 data[4];
} NNSG3dResDictEntryHeader;

typedef struct NNSG3dResName_ {
    char name[16];
} NNSG3dResName;

/* Texture and palette dictionary records used by NNS_G3dBindMdlTex/Pltt. */
typedef struct NNSG3dResDictTexData_ {
    u32 texImageParam;
    u32 extraParam;
} NNSG3dResDictTexData;

typedef struct NNSG3dResDictPlttData_ {
    u16 offset;
    u16 flag;
} NNSG3dResDictPlttData;

typedef struct NNSG3dResTexToMatIdx_ {
    u16 offset;
    u8 numIdx;
    u8 flag;
} NNSG3dResTexToMatIdx;

typedef struct NNSG3dResPlttToMatIdx_ {
    u16 offset;
    u8 numIdx;
    u8 flag;
} NNSG3dResPlttToMatIdx;

/* NitroSystem material block and its per-material hardware state. */
typedef struct NNSG3dResMat_ {
    u16 ofsDictTexToMatList;
    u16 ofsDictPlttToMatList;
    NNSG3dResDict dict;
} NNSG3dResMat;

typedef struct NNSG3dResMatData_ {
    u16 itemTag;
    u16 size;
    u32 diffAmb;
    u32 specEmi;
    u32 polyAttr;
    u32 polyAttrMask;
    u32 texImageParam;
    u32 texImageParamMask;
    u16 texPlttBase;
    u16 flag;
    u16 origWidth;
    u16 origHeight;
    fx32 magW;
    fx32 magH;
    u32 effectData[1];
} NNSG3dResMatData;

/* NitroSystem model header. ofsMat/ofsShp are relative to this model block. */
typedef struct NNSG3dResMdlInfo_ {
    u8 sbcType;
    u8 scalingRule;
    u8 texMtxMode;
    u8 numNode;
    u8 numMat;
    u8 numShp;
    u8 firstUnusedMtxStackId;
    u8 dummy_;
    fx32 posScale;
    fx32 invPosScale;
    u16 numVertex;
    u16 numPolygon;
    u16 numTriangle;
    u16 numQuad;
    fx16 boxX;
    fx16 boxY;
    fx16 boxZ;
    fx16 boxW;
    fx16 boxH;
    fx16 boxD;
    fx32 boxPosScale;
    fx32 boxInvPosScale;
} NNSG3dResMdlInfo;

typedef struct NNSG3dResMdl_ {
    u32 size;
    u32 ofsSbc;
    u32 ofsMat;
    u32 ofsShp;
    u32 ofsEvpMtx;
    NNSG3dResMdlInfo info;
    NNSG3dResDict nodeInfo;
} NNSG3dResMdl;

typedef struct NNSG3dResMdlSet_ {
    NNSG3dResDataBlockHeader header;
    NNSG3dResDict dict;
} NNSG3dResMdlSet;

_Static_assert(sizeof(NNSG3dResFileHeader) == 16, "NNS G3D file header layout");
_Static_assert(sizeof(NNSG3dResDataBlockHeader) == 8, "NNS G3D block header layout");
_Static_assert(sizeof(NNSG3dResTex) == 72, "NNS G3D texture block layout");
_Static_assert(sizeof(NNSG3dResMdlSet) == 20, "NNS G3D model set layout");
_Static_assert(offsetof(NNSG3dResMdl, info) == 0x14, "NNS G3D model info offset");
_Static_assert(offsetof(NNSG3dResMdlInfo, numMat) == 0x04, "NNS G3D model numMat offset");
_Static_assert(offsetof(NNSG3dResMdlInfo, numShp) == 0x05, "NNS G3D model numShp offset");
_Static_assert(offsetof(NNSG3dResMdl, nodeInfo) == 0x40, "NNS G3D model node dictionary offset");
_Static_assert(offsetof(NNSG3dResMat, dict) == 0x04, "NNS G3D material dictionary offset");
_Static_assert(offsetof(NNSG3dResMatData, polyAttr) == 0x0C, "NNS G3D material polygon attribute offset");
_Static_assert(offsetof(NNSG3dResMatData, texImageParam) == 0x14, "NNS G3D material texture parameter offset");
_Static_assert(offsetof(NNSG3dResMatData, texPlttBase) == 0x1C, "NNS G3D material palette base offset");
_Static_assert(offsetof(NNSG3dResMatData, magW) == 0x24, "NNS G3D material UV magnification offset");

/* NitroSystem frame-based VRAM manager state records. */
typedef struct NNSGfdFrmTexVramState { u32 address[10]; } NNSGfdFrmTexVramState;
typedef struct NNSGfdFrmPlttVramState { u32 address[2]; } NNSGfdFrmPlttVramState;

typedef enum NNS_GFD_DST_TYPE {
    NNS_GFD_DST_3D_TEX_VRAM = 0,
    NNS_GFD_DST_3D_TEX_PLTT,
    NNS_GFD_DST_3D_CLRIMG_COLOR,
    NNS_GFD_DST_3D_CLRIMG_DEPTH,
    NNS_GFD_DST_2D_BG0_CHAR_MAIN,
    NNS_GFD_DST_2D_BG1_CHAR_MAIN,
    NNS_GFD_DST_2D_BG2_CHAR_MAIN,
    NNS_GFD_DST_2D_BG3_CHAR_MAIN,
    NNS_GFD_DST_2D_BG0_SCR_MAIN,
    NNS_GFD_DST_2D_BG1_SCR_MAIN,
    NNS_GFD_DST_2D_BG2_SCR_MAIN,
    NNS_GFD_DST_2D_BG3_SCR_MAIN,
    NNS_GFD_DST_2D_BG2_BMP_MAIN,
    NNS_GFD_DST_2D_BG3_BMP_MAIN,
    NNS_GFD_DST_2D_OBJ_PLTT_MAIN,
    NNS_GFD_DST_2D_BG_PLTT_MAIN,
    NNS_GFD_DST_2D_OBJ_EXTPLTT_MAIN,
    NNS_GFD_DST_2D_BG_EXTPLTT_MAIN,
    NNS_GFD_DST_2D_OBJ_OAM_MAIN,
    NNS_GFD_DST_2D_OBJ_CHAR_MAIN,
    NNS_GFD_DST_2D_BG0_CHAR_SUB,
    NNS_GFD_DST_2D_BG1_CHAR_SUB,
    NNS_GFD_DST_2D_BG2_CHAR_SUB,
    NNS_GFD_DST_2D_BG3_CHAR_SUB,
    NNS_GFD_DST_2D_BG0_SCR_SUB,
    NNS_GFD_DST_2D_BG1_SCR_SUB,
    NNS_GFD_DST_2D_BG2_SCR_SUB,
    NNS_GFD_DST_2D_BG3_SCR_SUB,
    NNS_GFD_DST_2D_BG2_BMP_SUB,
    NNS_GFD_DST_2D_BG3_BMP_SUB,
    NNS_GFD_DST_2D_OBJ_PLTT_SUB,
    NNS_GFD_DST_2D_BG_PLTT_SUB,
    NNS_GFD_DST_2D_OBJ_EXTPLTT_SUB,
    NNS_GFD_DST_2D_BG_EXTPLTT_SUB,
    NNS_GFD_DST_2D_OBJ_OAM_SUB,
    NNS_GFD_DST_2D_OBJ_CHAR_SUB,
    NNS_GFD_DST_MAX
} NNS_GFD_DST_TYPE;

/*
 * One queued VRAM transfer. The caller owns the task array and the source
 * buffers; the buffers must stay valid until NNS_GfdDoVramTransfer runs.
 */
typedef struct NNSGfdVramTransferTask {
    u32 type;
    u32 dstAddr;
    void *pSrc;
    u32 szByte;
} NNSGfdVramTransferTask;

void NNS_GfdInitVramTransferManager(NNSGfdVramTransferTask *pTaskArray, u32 numTasks);
BOOL NNS_GfdRegisterNewVramTransferTask(NNS_GFD_DST_TYPE type, u32 dstAddr, void *pSrc, u32 szByte);
void NNS_GfdDoVramTransfer(void);

/* Arkeon diagnostics: registrations refused because the type has no real path. */
u32 Arkeon_NNS_GfdVramTransferRejectedCount(void);
void Arkeon_NNS_GfdVramTransferReset(void);

enum { NNS_GFD_ALLOC_FROM_HIGH = 0, NNS_GFD_ALLOC_FROM_LOW = 1 };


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

typedef struct NNSFndAllocator NNSFndAllocator;

typedef struct NNSG3dResAnmHeader_ {
    u8 category0;
    u8 revision;
    u16 category1;
} NNSG3dResAnmHeader;
/* NNSG2dAnimBankData is defined with the host-native NNS G2D views above. */

/*
 * Host-side transient adapter for the original NNS render-object callsites.
 * This is deliberately not advertised as the Nintendo DS NitroSystem wire
 * layout: the host recompiles the original C sources. The model pointer and
 * three transient animation lists are the only fields used by this adapter.
 * It is never persisted in SaveTable data.
 */
typedef struct NNSG3dRenderObj {
    NNSG3dResMdl *resMdl;
    NNSG3dAnmObj *anmMat;
    NNSG3dAnmObj *anmJnt;
    NNSG3dAnmObj *anmVis;
} NNSG3dRenderObj;

/* Output of the host-side BTA material SRT sampler. */
typedef struct ArkeonNnsBtaTexSrtSample {
    s32 scale_s;
    s32 scale_t;
    s32 sin_r;
    s32 cos_r;
    s32 trans_s;
    s32 trans_t;
    u32 flags;
} ArkeonNnsBtaTexSrtSample;

/*
 * NitroSystem NNSG3dAnmObj lifecycle APIs used by the title screen. The host
 * implements BCA skeleton animation and BTA material SRT sampling.
 */
int Arkeon_NNS_G3dBtaSampleForMaterial(
    const NNSG3dRenderObj *renderObject,
    const u8 *materialName,
    ArkeonNnsBtaTexSrtSample *output
);
NNSG3dAnmObj *NNS_G3dAllocAnmObj(
    NNSFndAllocator *allocator,
    const void *animation,
    const NNSG3dResMdl *model
);
void NNS_G3dFreeAnmObj(NNSFndAllocator *allocator, NNSG3dAnmObj *animation);
void *NNS_G3dGetAnmByIdx(const void *resource, u32 index);
NNSG3dResTex *NNS_G3dGetTex(const NNSG3dResFileHeader *header);
u32 NNS_G3dTexGetRequiredSize(const NNSG3dResTex *texture);
u32 NNS_G3dTex4x4GetRequiredSize(const NNSG3dResTex *texture);
u32 NNS_G3dPlttGetRequiredSize(const NNSG3dResTex *texture);
void NNS_G3dTexSetTexKey(
    NNSG3dResTex *texture,
    NNSGfdTexKey textureKey,
    NNSGfdTexKey texture4x4Key
);
void NNS_G3dPlttSetPlttKey(NNSG3dResTex *texture, NNSGfdPlttKey paletteKey);
void NNS_G3dTexReleaseTexKey(
    NNSG3dResTex *texture,
    NNSG3dTexKey *textureKey,
    NNSG3dTexKey *texture4x4Key
);
NNSG3dPlttKey NNS_G3dPlttReleasePlttKey(NNSG3dResTex *texture);
int Arkeon_NNS_G3dTextureKeyReleaseProbe(void);
void NNS_G3dAnmObjInit(
    NNSG3dAnmObj *object,
    void *animation,
    const NNSG3dResMdl *model,
    const NNSG3dResTex *texture
);
void NNS_G3dRenderObjAddAnmObj(NNSG3dRenderObj *renderObject, NNSG3dAnmObj *animation);
void NNS_G3dRenderObjRemoveAnmObj(NNSG3dRenderObj *renderObject, NNSG3dAnmObj *animation);
void NNS_G3dAnmObjSetFrame(NNSG3dAnmObj *animation, fx32 frame);
fx32 NNS_G3dAnmObjGetNumFrame(const NNSG3dAnmObj *animation);
void NNS_G3dMdlUseMdlAlpha(NNSG3dResMdl *model);
void NNS_G3dMdlUseMdlPolygonID(NNSG3dResMdl *model);
void NNS_G3dGlbLightVector(GXLightId light, fx16 x, fx16 y, fx16 z);
void NNS_G3dGlbLightColor(GXLightId light, GXRgb color);
typedef int (*ArkeonNnsG3dGeometryCommandSink)(
    u8 opcode, const u32 *parameters, u32 parameterCount
);
ArkeonNnsG3dGeometryCommandSink Arkeon_NNS_G3dGeExchangeCommandSink(
    ArkeonNnsG3dGeometryCommandSink sink
);
void NNS_G3dGeBufferOP_N(u32 opcode, const u32 *parameters, u32 parameterCount);
void NNS_G3dGeSendDL(const void *source, u32 size);
BOOL NNS_G3dGeIsSendDLBusy(void);
void NNS_G3dGeWaitSendDL(void);
BOOL NNS_G3dGeIsImmOK(void);
void NNS_G3dGePushMtx(void);
void NNS_G3dGePopMtx(int count);
void NNS_G3dGeFlushBuffer(void);
void NNS_G3dGlbFlush(void);
void NNS_G3dGlbFlushP(void);
void NNS_G3dGlbFlushVP(void);
void NNS_G3dGlbFlushWVP(void);
void NNS_G3dGlbSetViewPort(int x1, int y1, int x2, int y2);
void NNS_G3dGlbSetBaseRot(const MtxFx33 *rotation);
void NNS_G3dGlbSetBaseTrans(const VecFx32 *translation);
void NNS_G3dGlbSetBaseScale(const VecFx32 *scale);
u32 Arkeon_NNS_G3dGeFailureCount(void);
int Arkeon_NNS_G3dGeInstallCommandSink(
    int (*sink)(u8 opcode, const u32 *parameters, u32 parameterCount));
void NNS_G3dGlbLookAt(
    const VecFx32 *cameraPosition,
    const VecFx32 *cameraUp,
    const VecFx32 *cameraTarget
);
void NNS_G3dGlbPerspective(
    fx32 sinFovY,
    fx32 cosFovY,
    fx32 aspectRatio,
    fx32 nearClip,
    fx32 farClip
);
void NNS_G3dGlbOrtho(
    fx32 top,
    fx32 bottom,
    fx32 left,
    fx32 right,
    fx32 nearClip,
    fx32 farClip
);

/* NitroSystem G3D library/global-state initialization. */
void NNS_G3dInit(void);
void NNS_G3dGlbInit(void);
int Arkeon_NNS_G3dInitProbe(void);

/* Arkeon-owned snapshot/reset bridge for the host NNS G3D global state. */
void Arkeon_NNS_G3dGlbReset(void);
int Arkeon_NNS_G3dGlbGetLightingState(
    fx16 lightVectors[12],
    u16 lightColors[4],
    u16 materialColors[4],
    u32 materialFlags[2],
    s32 polygonState[6],
    u32 *generation
);
int Arkeon_NNS_G3dGlbGetBaseState(
    fx32 baseRotation[9],
    fx32 baseTranslation[3],
    fx32 baseScale[3]
);
int Arkeon_NNS_G3dGlbGetState(
    fx32 viewMatrix[16],
    fx32 projectionMatrix[16],
    fx32 cameraPosition[3],
    fx32 cameraUp[3],
    fx32 cameraTarget[3],
    u32 *projectionKind,
    u32 *generation
);
BOOL NNS_G3dResDefaultSetup(void *resourceData);
NNSG3dResMdlSet *NNS_G3dGetMdlSet(const NNSG3dResFileHeader *header);
NNSG3dResMdl *NNS_G3dGetMdlByIdx(const NNSG3dResMdlSet *modelSet, u32 index);
void NNS_G3dRenderObjInit(NNSG3dRenderObj *renderObject, NNSG3dResMdl *model);
BOOL NNS_G3dBindMdlTex(NNSG3dResMdl *model, const NNSG3dResTex *texture);
BOOL NNS_G3dBindMdlPltt(NNSG3dResMdl *model, const NNSG3dResTex *texture);
BOOL NNS_G3dBindMdlSet(const NNSG3dResMdlSet *modelSet, const NNSG3dResTex *texture);
void NNS_G3dDraw(NNSG3dRenderObj *renderObject);
void NNS_G3dDraw1Mat1Shp(NNSG3dResMdl *model, u32 materialIndex, u32 shapeIndex, BOOL sendMaterial);
int Arkeon_NNS_G3dMaterialTextureMatrixProbe(void);
int Arkeon_NNS_G3dBtaMaterialSampleProbe(void);
void NNSi_G3dModifyMatFlag(NNSG3dResMdl *model, BOOL isOn, u32 flag);
void NNSi_G3dModifyPolygonAttrMask(NNSG3dResMdl *model, BOOL isOn, u32 mask);
void NNS_G3dMdlUseGlbDiff(NNSG3dResMdl *model);
void NNS_G3dMdlUseGlbAmb(NNSG3dResMdl *model);
void NNS_G3dMdlUseGlbSpec(NNSG3dResMdl *model);
void NNS_G3dMdlUseGlbEmi(NNSG3dResMdl *model);
void NNS_G3dMdlUseGlbLightEnableFlag(NNSG3dResMdl *model);
void NNS_G3dGlbMaterialColorDiffAmb(GXRgb diffuse, GXRgb ambient, BOOL useVertexColor);
void NNS_G3dGlbMaterialColorSpecEmi(GXRgb specular, GXRgb emission, BOOL useShininess);
void NNS_G3dGlbPolygonAttr(int light, GXPolygonMode polygonMode, GXCull cullMode, int polygonID, int alpha, int misc);
BOOL NNS_G3dResDefaultSetup(void *resourceData);
void NNS_G3dTexLoad(NNSG3dResTex *texture, u32 execute);
void NNS_G3dPlttLoad(NNSG3dResTex *texture, BOOL execute);
u32 Arkeon_NNS_G3dTextureFailureCount(void);

/* Host-backed synchronous GX texture/palette transfers used by NNS G3D. */
void GX_BeginLoadTex(void);
void GX_LoadTex(const void *source, u32 destSlotAddr, u32 sizeBytes);
void GX_EndLoadTex(void);
void GX_BeginLoadTexPltt(void);
void GX_LoadTexPltt(const void *source, u32 destSlotAddr, u32 sizeBytes);
void GX_EndLoadTexPltt(void);

void Arkeon_NNS_GfdSetCallbacks(
    u32 (*allocTexture)(u32 size, u32 mode, u32 options),
    int (*freeTexture)(u32 key),
    u32 (*allocPalette)(u32 size, u32 mode, u32 options),
    int (*freePalette)(u32 key),
    int (*configureVramLimits)(u32 textureBytes, u32 paletteBytes)
);
int Arkeon_NNS_GfdConfigureVramLimits(u32 textureBytes, u32 paletteBytes);
NNSGfdTexKey NNS_GfdAllocTexVram(u32 sizeBytes, BOOL is4x4Compressed, u32 options);
u32 NNS_GfdFreeTexVram(NNSGfdTexKey key);
NNSGfdPlttKey NNS_GfdAllocPlttVram(u32 sizeBytes, BOOL is4Palette, u32 options);
int NNS_GfdFreePlttVram(NNSGfdPlttKey key);
u32 NNS_GfdGetTexKeyAddr(NNSGfdTexKey key);
u32 NNS_GfdGetPlttKeyAddr(NNSGfdPlttKey key);

typedef enum NNS_G2D_VRAM_TYPE {
    NNS_G2D_VRAM_TYPE_3DMAIN = 0,
    NNS_G2D_VRAM_TYPE_2DMAIN = 1,
    NNS_G2D_VRAM_TYPE_2DSUB = 2,
    NNS_G2D_VRAM_TYPE_2DBOTH = 3,
    NNS_G2D_VRAM_TYPE_MAX = 3
} NNS_G2D_VRAM_TYPE;

typedef enum NNSG2dOamType {
    NNS_G2D_OAMTYPE_MAIN = 0,
    NNS_G2D_OAMTYPE_SUB,
    NNS_G2D_OAMTYPE_SOFTWAREEMULATION,
    NNS_G2D_OAMTYPE_INVALID,
    NNS_G2D_OAMTYPE_MAX
} NNSG2dOamType;

typedef struct NNSG2dOAMManageArea {
    u16 fromIdx;
    u16 toIdx;
    u16 currentIdx;
} NNSG2dOAMManageArea;

typedef struct NNSG2dOamManagerInstance {
    NNSG2dOamType type;
    NNSG2dOAMManageArea managedAttrArea;
    NNSG2dOAMManageArea managedAffineArea;
    u16 GUID;
    u16 pad16_;
    BOOL bFastTransferEnable;
    fx32 spriteZoffsetStep;
} NNSG2dOamManagerInstance;

void NNS_G2dInitOamManagerModule(void);
void NNS_G2dSetupSoftwareSpriteCamera(void);

/*
 * OAM manager. Each hardware OAM (main, sub) has one manager slot: asking for
 * an instance of the same type again re-initializes that slot. Indices are
 * absolute hardware indices: OBJ rows 0..127 and affine groups 0..31. The
 * managed ranges are [from, from + num). Software emulation is not supported
 * and is refused. Affine groups may extend past the OBJ range because
 * group n owns the attr3 word of OAM rows 4n..4n+3.
 */
#define NNS_G2D_OAM_AFFINE_IDX_NONE ((u16)0xFFFF)

BOOL NNS_G2dGetNewOamManagerInstance(NNSG2dOamManagerInstance *manager, u16 fromOBJ, u16 numOBJ,
    u16 fromAffine, u16 numAffine, NNSG2dOamType type);
BOOL NNS_G2dEntryOamManagerOamWithAffineIdx(NNSG2dOamManagerInstance *manager,
    const GXOamAttr *oam, u16 affineIdx);
u16 NNS_G2dEntryOamManagerAffine(NNSG2dOamManagerInstance *manager, const MtxFx22 *affine);
BOOL NNS_G2dApplyAndResetOamManagerBuffer(NNSG2dOamManagerInstance *manager);

/*
 * Image and palette loads. Only the 2D main and 2D sub OBJ destinations are
 * implemented; any other destination, and extended palettes, are refused and
 * counted by Arkeon_NNS_G2dRejectedCount, never silently ignored.
 */
BOOL NNS_G2dGetUnpackedBGCharacterData(void *resource, NNSG2dCharacterData **output);
BOOL NNS_G2dGetUnpackedCharacterData(void *resource, NNSG2dCharacterData **output);
BOOL NNS_G2dGetUnpackedScreenData(void *resource, NNSG2dScreenData **output);
BOOL NNS_G2dGetUnpackedPaletteData(void *resource, NNSG2dPaletteData **output);
BOOL NNS_G2dGetUnpackedCellBank(void *resource, NNSG2dCellDataBank **output);
const NNSG2dCellData *NNS_G2dGetCellDataByIdx(const NNSG2dCellDataBank *bank, uint16_t index);
BOOL NNS_G2dGetUnpackedAnimBank(void *resource, NNSG2dAnimBankData **output);
const NNSG2dAnimSequence *NNS_G2dGetAnimSequenceByIdx(const NNSG2dAnimBankData *bank, uint16_t index);
void *NNS_G2dGetAnimCtrlCurrentElement(NNSG2dAnimController *animCtrl);
BOOL NNS_G2dTickAnimCtrl(NNSG2dAnimController *animCtrl, fx32 frames);
BOOL NNS_G2dSetAnimCtrlCurrentFrame(NNSG2dAnimController *animCtrl, u16 frameIdx);
u16 NNS_G2dGetAnimCtrlCurrentFrame(const NNSG2dAnimController *animCtrl);
void NNS_G2dInitAnimCtrl(NNSG2dAnimController *animCtrl);
void NNS_G2dInitAnimCallBackFunctor(NNSG2dAnimCallBackFunctor *functor);
void NNS_G2dResetAnimCtrlState(NNSG2dAnimController *animCtrl);
void NNS_G2dBindAnimCtrl(NNSG2dAnimController *animCtrl, const NNSG2dAnimSequence *seq);
void NNS_G2dSetAnimCtrlCallBackFunctor(NNSG2dAnimController *animCtrl,
    NNSG2dAnmCallbackType type, u32 param, NNSG2dAnmCallBackPtr callback);
void NNS_G2dSetAnimCtrlCallBackFunctorAtAnimFrame(NNSG2dAnimController *animCtrl,
    u32 param, NNSG2dAnmCallBackPtr callback, u16 frameIdx);
BOOL NNSi_G2dIsAnimCtrlLoopAnim(const NNSG2dAnimController *animCtrl);
int Arkeon_NNS_G2dAnimControllerProbe(void);
void NNS_G2dInitCellAnimation(
    NNSG2dCellAnimation *cellAnimation,
    const NNSG2dAnimSequence *sequence,
    const NNSG2dCellDataBank *cellBank);
void NNS_G2dInitCellAnimationVramTransfered(
    NNSG2dCellAnimation *cellAnimation,
    const NNSG2dAnimSequence *sequence,
    const NNSG2dCellDataBank *cellBank,
    u32 transferHandle,
    u32 dstAddr3D,
    u32 dstAddr2DMain,
    u32 dstAddr2DSub,
    const void *pSrcNCGR,
    const void *pSrcNCBR,
    u32 szSrcData);
void NNS_G2dSetCellAnimationSequence(
    NNSG2dCellAnimation *cellAnimation,
    const NNSG2dAnimSequence *sequence);
void NNS_G2dTickCellAnimation(NNSG2dCellAnimation *cellAnimation, fx32 frames);
void NNS_G2dSetCellAnimationCurrentFrame(NNSG2dCellAnimation *cellAnimation, u16 frameIndex);
void NNS_G2dRestartCellAnimation(NNSG2dCellAnimation *cellAnimation);
void NNS_G2dSetCellAnimationSpeed(NNSG2dCellAnimation *cellAnimation, fx32 speed);
int Arkeon_NNS_G2dCellAnimationProbe(void);
BOOL NNS_G2dGetUnpackedPaletteCompressInfo(void *resource, NNSG2dPaletteCompressInfo **output);
void NNS_G2dLoadPaletteEx(const NNSG2dPaletteData *data,
    const NNSG2dPaletteCompressInfo *compressInfo, u32 baseAddr,
    NNS_G2D_VRAM_TYPE type, NNSG2dImagePaletteProxy *proxy);
void Arkeon_NNS_G2dResourceFreed(void *memory);
void Arkeon_NNS_G2dResourceReset(void);
int Arkeon_NNS_G2dUnpackedResourceProbe(void);

void NNS_G2dInitImageProxy(NNSG2dImageProxy *proxy);
void NNS_G2dLoadImage1DMapping(const NNSG2dCharacterData *data, u32 baseAddr,
    NNS_G2D_VRAM_TYPE type, NNSG2dImageProxy *proxy);
void NNS_G2dLoadImage2DMapping(const NNSG2dCharacterData *data, u32 baseAddr,
    NNS_G2D_VRAM_TYPE type, NNSG2dImageProxy *proxy);
void NNS_G2dLoadImageVramTransfer(const NNSG2dCharacterData *data, u32 baseAddr,
    NNS_G2D_VRAM_TYPE type, NNSG2dImageProxy *proxy);
u32 NNS_G2dGetImageLocation(const NNSG2dImageProxy *proxy, NNS_G2D_VRAM_TYPE type);
void NNS_G2dSetImageExtPaletteFlag(NNSG2dImageProxy *proxy, BOOL extended);
void NNS_G2dInitImagePaletteProxy(NNSG2dImagePaletteProxy *proxy);
void NNS_G2dLoadPalette(const NNSG2dPaletteData *data, u32 baseAddr, NNS_G2D_VRAM_TYPE type,
    NNSG2dImagePaletteProxy *proxy);
u32 NNS_G2dGetImagePaletteLocation(const NNSG2dImagePaletteProxy *proxy, NNS_G2D_VRAM_TYPE type);

/*
 * Cell VRAM-transfer state manager. Handles index the caller-owned array.
 * Requests are tracked per engine and are dispatched only after that engine
 * has marked the cell as drawn. Queue refusals remain pending for a later draw.
 */
#define NNS_G2D_CELLTRANSFER_HANDLE_NONE ((u32)0xFFFFFFFFu)
typedef BOOL (*NNSG2dCellTransferRegisterFunc)(NNS_GFD_DST_TYPE type, u32 dstAddr, void *src, u32 size);

void NNS_G2dInitCellTransferStateManager(NNSG2dCellTransferState *states, u32 numStates,
    NNSG2dCellTransferRegisterFunc registerFunc);
void NNS_G2dUpdateCellTransferStateManager(void);
u32 NNS_G2dGetNewCellTransferStateHandle(void);
void NNS_G2dFreeCellTransferStateHandle(u32 handle);
NNSG2dCellTransferState *NNSi_G2dGetCellTransferState(u32 handle);
void NNSi_G2dInitCellTransferState(
    u32 handle, u32 dstAddr3D, u32 dstAddr2DMain, u32 dstAddr2DSub,
    u32 szDst, const void *pSrcNCGR, const void *pSrcNCBR, u32 szSrcData);
void NNS_G2dSetCellTransferStateRequested(u32 handle, u32 srcOffset, u32 szByte);
BOOL Arkeon_NNS_G2dMarkCellTransferStateDrawn(u32 handle, NNS_G2D_VRAM_TYPE type);
int Arkeon_NNS_G2dCellTransferProbe(void);

/* Diagnostics and session reset for the g2d implementation. */
u32 Arkeon_NNS_G2dRejectedCount(void);
void Arkeon_NNS_G2dRecordRejected(void);
typedef void (*ArkeonGxObjDataCallback)(int engine, u32 offset, const void *source, u32 size);
typedef void (*ArkeonGxObjPaletteCallback)(int engine, const void *source, u32 offset, u32 size);
typedef void (*ArkeonGxOamCallback)(int engine, const void *source, u32 offset, u32 size);
void Arkeon_NNS_G2dSetObjTransferCallbacks(
    ArkeonGxObjDataCallback copyData,
    ArkeonGxObjPaletteCallback copyPalette,
    ArkeonGxOamCallback copyOam);
void Arkeon_NNS_G2dReset(void);

typedef enum NNSG2dSurfaceType {
    NNS_G2D_SURFACETYPE_MAIN3D = 0,
    NNS_G2D_SURFACETYPE_MAIN2D = 1,
    NNS_G2D_SURFACETYPE_SUB2D = 2,
    NNS_G2D_SURFACETYPE_MAX = 3
} NNSG2dSurfaceType;

/*
 * NitroSystem NNS G2D renderer ABI. Keep these transient host structs in the
 * same field order as g2d.h; all pointers are process-local, never DS wire
 * addresses or persisted SaveTable values.
 */
typedef enum NNSG2dRendererAffineTypeOverwiteMode {
    NNS_G2D_RND_AFFINE_OVERWRITE_NONE = 0,
    NNS_G2D_RND_AFFINE_OVERWRITE_NORMAL = 1,
    NNS_G2D_RND_AFFINE_OVERWRITE_DOUBLE = 2
} NNSG2dRendererAffineTypeOverwiteMode;

#define NNS_G2D_RENDERERFLIP_NONE 0u
#define NNS_G2D_RENDERERFLIP_H 0x1u
#define NNS_G2D_RENDERERFLIP_V 0x2u
#define NNS_G2D_RENDERER_MAX_SURFACES 4u
#define MtxCache_NOT_AVAILABLE 0xFFFFu

typedef struct NNSG2dRndCore2DMtxCache {
    MtxFx22 m22;
    u16 affineIndex[4][NNS_G2D_SURFACETYPE_MAX - NNS_G2D_SURFACETYPE_MAIN2D];
} NNSG2dRndCore2DMtxCache;

struct NNSG2dRndCoreInstance;
struct NNSG2dRenderSurface;

typedef void (*NNSG2dRndCoreDrawCellCallBack)(
    struct NNSG2dRndCoreInstance *core,
    const NNSG2dCellData *cell);
typedef void (*NNSG2dRndCoreDrawOamCallBack)(
    struct NNSG2dRndCoreInstance *core,
    const NNSG2dCellData *cell,
    u16 oamIdx);
typedef void (*NNSG2dRndDrawCellCallBack)(
    struct NNSG2dRendererInstance *renderer,
    struct NNSG2dRenderSurface *surface,
    const NNSG2dCellData *cell,
    const MtxFx32 *matrix);
typedef void (*NNSG2dRndDrawOamCallBack)(
    struct NNSG2dRendererInstance *renderer,
    struct NNSG2dRenderSurface *surface,
    const NNSG2dCellData *cell,
    u16 oamIdx,
    const MtxFx32 *matrix);

struct NNSG2dViewRect {
    NNSG2dFVec2 posTopLeft;
    NNSG2dFVec2 sizeView;
};

typedef BOOL (*NNSG2dOamRegisterFunction)(
    const GXOamAttr *oam, u16 affineIdx, BOOL doubleAffine);
typedef u16 (*NNSG2dAffineRegisterFunction)(const MtxFx22 *affine);
typedef BOOL (*NNSG2dRndCellCullingFunction)(
    const NNSG2dCellData *cell,
    const MtxFx32 *matrix,
    const NNSG2dViewRect *viewRect);

typedef struct NNSG2dRndCoreSurface {
    NNSG2dViewRect viewRect;
    BOOL bActive;
    NNSG2dSurfaceType type;
    NNSG2dRndCoreDrawCellCallBack pBeforeDrawCellBackFunc;
    NNSG2dRndCoreDrawCellCallBack pAfterDrawCellBackFunc;
    NNSG2dRndCoreDrawOamCallBack pBeforeDrawOamBackFunc;
    NNSG2dRndCoreDrawOamCallBack pAfterDrawOamBackFunc;
} NNSG2dRndCoreSurface;

typedef struct NNSG2dRndCoreInstance {
    NNSG2dRndCoreSurface *pCurrentTargetSurface;
    NNSG2dRendererAffineTypeOverwiteMode affineOverwriteMode;
    const NNSG2dImageProxy *pImgProxy;
    const NNSG2dImagePaletteProxy *pPltProxy;
    u32 base2DCharOffset;
    u32 baseTexAddr3D;
    u32 basePltAddr3D;
    NNSG2dOamRegisterFunction pFuncOamRegister;
    NNSG2dAffineRegisterFunction pFuncOamAffineRegister;
    u32 flipFlag;
    NNSG2dRndCore2DMtxCache *pCurrentMtxCacheFor2D;
    const MtxFx32 *pCurrentMxt;
    BOOL bDrawEnable;
    fx32 zFor3DSoftwareSprite;
    GXOamAttr currentOam;
    MtxFx43 mtxFor3DGE;
} NNSG2dRndCoreInstance;

struct NNSG2dRenderSurface {
    union {
        NNSG2dRndCoreSurface coreSurface;
        struct {
            NNSG2dViewRect viewRect;
            BOOL bActive;
            NNSG2dSurfaceType type;
            NNSG2dRndCoreDrawCellCallBack pBeforeDrawCellBackFuncCore;
            NNSG2dRndCoreDrawCellCallBack pAfterDrawCellBackFuncCore;
            NNSG2dRndCoreDrawOamCallBack pBeforeDrawOamBackFuncCore;
            NNSG2dRndCoreDrawOamCallBack pAfterDrawOamBackFuncCore;
        };
    };
    NNSG2dOamRegisterFunction pFuncOamRegister;
    NNSG2dAffineRegisterFunction pFuncOamAffineRegister;
    void *pNextSurface;
    NNSG2dRndCellCullingFunction pFuncVisibilityCulling;
    NNSG2dRndDrawCellCallBack pBeforeDrawCellBackFunc;
    NNSG2dRndDrawCellCallBack pAfterDrawCellBackFunc;
    NNSG2dRndDrawOamCallBack pBeforeDrawOamBackFunc;
    NNSG2dRndDrawOamCallBack pAfterDrawOamBackFunc;
};

typedef struct NNSG2dPaletteSwapTable {
    u16 paletteIndex[16];
} NNSG2dPaletteSwapTable;

enum {
    NNS_G2D_RDR_OPZHINT_NONE = 0,
    NNS_G2D_RDR_OPZHINT_NOT_SR = 1u << 0,
    NNS_G2D_RDR_OPZHINT_LOCK_PARAMS = 1u << 1
};

typedef enum NNSG2dRendererOverwriteParam {
    NNS_G2D_RND_OVERWRITE_NONE = 0,
    NNS_G2D_RND_OVERWRITE_PRIORITY = 1u << 0,
    NNS_G2D_RND_OVERWRITE_PLTTNO = 1u << 1,
    NNS_G2D_RND_OVERWRITE_MOSAIC = 1u << 2,
    NNS_G2D_RND_OVERWRITE_OBJMODE = 1u << 3,
    NNS_G2D_RND_OVERWRITE_PLTTNO_OFFS = 1u << 4
} NNSG2dRendererOverwriteParam;

typedef struct NNSG2dRendererInstance {
    NNSG2dRndCoreInstance rendererCore;
    NNSG2dRenderSurface *pTargetSurfaceList;
    NNSG2dRenderSurface *pCurrentSurface;
    const NNSG2dPaletteSwapTable *pPaletteSwapTbl;
    u32 opzHint;
    fx32 spriteZoffsetStep;
    u32 overwriteEnableFlag;
    u16 overwritePriority;
    u16 overwritePlttNo;
    GXOamMode overwriteObjMode;
    BOOL overwriteMosaicFlag;
    u16 overwritePlttNoOffset;
    u16 pad16_;
} NNSG2dRendererInstance;

void NNS_G2dInitRenderer(NNSG2dRendererInstance *renderer);
void NNS_G2dSetRendererSpriteZoffset(NNSG2dRendererInstance *renderer, fx32 zOffset);
void NNS_G2dInitRenderSurface(NNSG2dRenderSurface *surface);
void NNS_G2dAddRendererTargetSurface(NNSG2dRendererInstance *renderer, NNSG2dRenderSurface *surface);
int Arkeon_NNS_G2dRendererAbiProbe(void);
void NNS_G2dSetRendererImageProxy(
    NNSG2dRendererInstance *renderer,
    const NNSG2dImageProxy *imageProxy,
    const NNSG2dImagePaletteProxy *paletteProxy);
void NNS_G2dSetRendererPaletteTbl(
    NNSG2dRendererInstance *renderer,
    const NNSG2dPaletteSwapTable *paletteSwapTable);
void NNS_G2dSetRendererOverwriteEnable(
    NNSG2dRendererInstance *renderer,
    NNSG2dRendererOverwriteParam flag);
void NNS_G2dSetRendererOverwriteDisable(
    NNSG2dRendererInstance *renderer,
    NNSG2dRendererOverwriteParam flag);
void NNS_G2dSetRendererOverwritePriority(NNSG2dRendererInstance *renderer, u16 priority);
void NNS_G2dSetRendererOverwriteMosaicFlag(NNSG2dRendererInstance *renderer, BOOL enabled);
void NNS_G2dSetRendererOverwriteOBJMode(NNSG2dRendererInstance *renderer, GXOamMode mode);
void NNS_G2dSetRendererOverwritePlttNo(NNSG2dRendererInstance *renderer, u16 palette);
void NNS_G2dSetRendererOverwritePlttNoOffset(NNSG2dRendererInstance *renderer, u16 offset);
void Arkeon_NNS_G2dResetRendererState(void);
const NNSG2dPaletteSwapTable *NNS_G2dGetRendererPaletteTbl(NNSG2dRendererInstance *renderer);
void NNS_G2dSetRndCoreAffineOverwriteMode(
    NNSG2dRndCoreInstance *core,
    NNSG2dRendererAffineTypeOverwiteMode mode);
void NNS_G2dSetRndCoreFlipMode(NNSG2dRndCoreInstance *core, BOOL flipH, BOOL flipV);
void NNS_G2dBeginRendering(NNSG2dRendererInstance *renderer);
void NNS_G2dBeginRenderingEx(NNSG2dRendererInstance *renderer, u32 opzHint);
void NNS_G2dEndRendering(void);
void NNS_G2dDrawCell(const NNSG2dCellData *cell);
void NNS_G2dDrawCellAnimation(const NNSG2dCellAnimation *cellAnimation);
void NNS_G2dPushMtx(void);
void NNS_G2dPopMtx(u16 num);
void NNS_G2dTranslate(fx32 x, fx32 y, fx32 z);
void NNS_G2dScale(fx32 x, fx32 y, fx32 z);
void NNS_G2dRotZ(fx32 sinValue, fx32 cosValue);


#endif
