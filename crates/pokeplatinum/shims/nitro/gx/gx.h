#ifndef ARKEON_POKEPLATINUM_NITRO_GX_GX_H
#define ARKEON_POKEPLATINUM_NITRO_GX_GX_H

/*
 * Narrow host declaration surface for NitroGX window-mask contracts used by
 * Platinum headers. The actual register and rendering behavior is provided
 * by Arkeon's guest-memory and renderer services.
 */
#include <nitro/gx.h>

typedef enum GXWndMask {
    GX_WNDMASK_NONE = 0x00,
    GX_WNDMASK_W0 = 0x01,
    GX_WNDMASK_W1 = 0x02,
    GX_WNDMASK_OW = 0x04
} GXWndMask;

#endif
