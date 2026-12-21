/*
 * Host translation-unit wrapper for the pinned Platinum Easy3D object helper.
 * Nitro's aggregate header must precede easy3d_object.h because that upstream
 * header embeds the FSFile member of NARC without including nitro.h itself.
 * The upstream implementation is otherwise compiled unchanged.
 */
#include <nitro.h>

#include "easy3d_object.c"
