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
void DC_FlushRange(const void *address, u32 size);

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

#endif
