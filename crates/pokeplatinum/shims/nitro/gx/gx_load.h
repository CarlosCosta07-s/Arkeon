#ifndef ARKEON_POKEPLATINUM_NITRO_GX_LOAD_SHIM_H
#define ARKEON_POKEPLATINUM_NITRO_GX_LOAD_SHIM_H

#include <nitro/types.h>

/*
 * BG transfer functions for Platinum's original bg_window.c.
 * The destination remains guest VRAM/palette memory and is resolved by the
 * active ARM9 session; no host pointer is fabricated for the guest aperture.
 */
void Arkeon_GX_CopyBGData(int engine, int bg, int kind,
                          u32 offset, const void *source, u32 size);
void Arkeon_GX_CopyBGPalette(int engine, const void *source,
                             u32 offset, u32 size);
u32 Arkeon_GX_GetBGCharAddress(int engine, int bg);

/*
 * OBJ character, OBJ palette and OAM transfers (engine 0 = main, 1 = sub).
 * Like the BG copies they write through the active ARM9 session.
 */
void Arkeon_GX_CopyOBJData(int engine, u32 offset, const void *source, u32 size);
void Arkeon_GX_CopyOBJPalette(int engine, const void *source, u32 offset, u32 size);
void Arkeon_GX_CopyOAM(int engine, const void *source, u32 offset, u32 size);

/*
 * Nitro BG pointer getters return guest VRAM addresses. They are intentionally
 * encoded as 32-bit pointer tokens on the host; MI_CpuCopy/Fill/Uncompress
 * resolve them through the active session and never dereference them directly.
 */
#define ARKEON_GX_BG_CHAR_PTR(engine, bg) \
    ((void *)(uintptr_t)Arkeon_GX_GetBGCharAddress((engine), (bg)))

static inline void *G2_GetBG0CharPtr(void) { return ARKEON_GX_BG_CHAR_PTR(0, 0); }
static inline void *G2_GetBG1CharPtr(void) { return ARKEON_GX_BG_CHAR_PTR(0, 1); }
static inline void *G2_GetBG2CharPtr(void) { return ARKEON_GX_BG_CHAR_PTR(0, 2); }
static inline void *G2_GetBG3CharPtr(void) { return ARKEON_GX_BG_CHAR_PTR(0, 3); }
static inline void *G2S_GetBG0CharPtr(void) { return ARKEON_GX_BG_CHAR_PTR(1, 0); }
static inline void *G2S_GetBG1CharPtr(void) { return ARKEON_GX_BG_CHAR_PTR(1, 1); }
static inline void *G2S_GetBG2CharPtr(void) { return ARKEON_GX_BG_CHAR_PTR(1, 2); }
static inline void *G2S_GetBG3CharPtr(void) { return ARKEON_GX_BG_CHAR_PTR(1, 3); }
void DC_FlushRange(const void *address, u32 size);

/*
 * Synchronous host implementation of the Nitro 3D texture upload API.
 * Begin/End remain explicit ABI boundaries; GX_LoadTex and GX_LoadTexPltt
 * copy into the active session's mapped texture/palette VRAM views.
 */
void GX_BeginLoadTex(void);
void GX_LoadTex(const void *source, u32 destSlotAddr, u32 szByte);
void GX_EndLoadTex(void);
void GX_BeginLoadTexPltt(void);
void GX_LoadTexPltt(const void *source, u32 destSlotAddr, u32 szByte);
void GX_EndLoadTexPltt(void);

#define ARKEON_GX_DEFINE_BG_LOADS(prefix, engine) \
    static inline void prefix##_LoadBG0Scr(const void *src, u32 offset, u32 size) { \
        Arkeon_GX_CopyBGData(engine, 0, 1, offset, src, size); \
    } \
    static inline void prefix##_LoadBG1Scr(const void *src, u32 offset, u32 size) { \
        Arkeon_GX_CopyBGData(engine, 1, 1, offset, src, size); \
    } \
    static inline void prefix##_LoadBG2Scr(const void *src, u32 offset, u32 size) { \
        Arkeon_GX_CopyBGData(engine, 2, 1, offset, src, size); \
    } \
    static inline void prefix##_LoadBG3Scr(const void *src, u32 offset, u32 size) { \
        Arkeon_GX_CopyBGData(engine, 3, 1, offset, src, size); \
    } \
    static inline void prefix##_LoadBG0Char(const void *src, u32 offset, u32 size) { \
        Arkeon_GX_CopyBGData(engine, 0, 0, offset, src, size); \
    } \
    static inline void prefix##_LoadBG1Char(const void *src, u32 offset, u32 size) { \
        Arkeon_GX_CopyBGData(engine, 1, 0, offset, src, size); \
    } \
    static inline void prefix##_LoadBG2Char(const void *src, u32 offset, u32 size) { \
        Arkeon_GX_CopyBGData(engine, 2, 0, offset, src, size); \
    } \
    static inline void prefix##_LoadBG3Char(const void *src, u32 offset, u32 size) { \
        Arkeon_GX_CopyBGData(engine, 3, 0, offset, src, size); \
    } \
    static inline void prefix##_LoadBGPltt(const void *src, u32 offset, u32 size) { \
        Arkeon_GX_CopyBGPalette(engine, src, offset, size); \
    }

ARKEON_GX_DEFINE_BG_LOADS(GX, 0)
ARKEON_GX_DEFINE_BG_LOADS(GXS, 1)

#undef ARKEON_GX_DEFINE_BG_LOADS

#define ARKEON_GX_DEFINE_OBJ_LOADS(prefix, engine) \
    static inline void prefix##_LoadOBJ(const void *src, u32 offset, u32 size) { \
        Arkeon_GX_CopyOBJData(engine, offset, src, size); \
    } \
    static inline void prefix##_LoadOBJPltt(const void *src, u32 offset, u32 size) { \
        Arkeon_GX_CopyOBJPalette(engine, src, offset, size); \
    } \
    static inline void prefix##_LoadOAM(const void *src, u32 offset, u32 size) { \
        Arkeon_GX_CopyOAM(engine, src, offset, size); \
    }

ARKEON_GX_DEFINE_OBJ_LOADS(GX, 0)
ARKEON_GX_DEFINE_OBJ_LOADS(GXS, 1)

#undef ARKEON_GX_DEFINE_OBJ_LOADS

#endif
