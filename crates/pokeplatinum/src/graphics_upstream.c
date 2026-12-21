/*
 * Host wrapper for the pinned Platinum graphics.c loader.
 *
 * build.rs generates graphics_host.c from the exact upstream source, applying
 * only the 64-bit palette-offset and input-bounds fixes documented there.
 */
#include <nitro.h>
#include <stdint.h>

#include "graphics_host.c"
