#ifndef ARKEON_POKEPLATINUM_DWC_LAYOUT_SHIM_H
#define ARKEON_POKEPLATINUM_DWC_LAYOUT_SHIM_H

/*
 * Opaque NITRO-DWC storage contracts needed only to measure Platinum's
 * persisted WiFiList size. The probe does not compile DWC behavior or access
 * the inner record fields.
 *
 * Independently cross-checked sizes: DWCUserData=0x40, DWCFriendData=0x0C,
 * both word-aligned. Arkeon declares only opaque 32-bit words here; no
 * third-party implementation code or field definitions are copied.
 */
#include <stdint.h>

/* Public NitroDWC initialization result values used by Platinum's main.c. */
enum {
    DWC_INIT_RESULT_NOERROR = 0,
    DWC_INIT_RESULT_CREATE_USERID = 1,
    DWC_INIT_RESULT_DESTROY_USERID = 2,
    DWC_INIT_RESULT_DESTROY_OTHER_SETTING = 3,
    DWC_INIT_RESULT_LAST = 4
};

typedef struct DWCUserData {
    uint32_t opaque_words[16];
} DWCUserData;

typedef struct DWCFriendData {
    uint32_t opaque_words[3];
} DWCFriendData;

_Static_assert(sizeof(DWCUserData) == 0x40, "DWCUserData must be 64 bytes");
_Static_assert(_Alignof(DWCUserData) == 4, "DWCUserData must align to 4 bytes");
_Static_assert(sizeof(DWCFriendData) == 0x0C, "DWCFriendData must be 12 bytes");
_Static_assert(_Alignof(DWCFriendData) == 4, "DWCFriendData must align to 4 bytes");

#endif
