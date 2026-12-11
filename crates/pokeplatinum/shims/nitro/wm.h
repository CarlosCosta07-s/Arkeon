#ifndef ARKEON_POKEPLATINUM_NITRO_WM_H
#define ARKEON_POKEPLATINUM_NITRO_WM_H

/*
 * Platinum headers name the wireless beacon descriptor only through pointers
 * (UnionRoomManager.bssDesc, scan callbacks). The port has no DS wireless
 * stack, so the type stays opaque and incomplete on purpose: nothing may
 * allocate or dereference it. Arkeon's own declaration.
 */
typedef struct WMBssDesc WMBssDesc;
typedef struct WMBssDesc WMbssDesc;

#endif
