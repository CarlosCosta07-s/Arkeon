#ifndef ARKEON_POKEPLATINUM_DWC_LAYOUT_SHIM_H
#define ARKEON_POKEPLATINUM_DWC_LAYOUT_SHIM_H

/*
 * Data-only NITRO-DWC account declarations required to measure Platinum's
 * persisted WiFiList structure. This file supplies storage layouts, not DWC
 * runtime functions or online services.
 *
 * Layout source: ntrtwl/NitroDWC, include/base/dwc_account.h
 * (DWCAccUserData and DWCAccFriendData). The pinned SDK definitions contain
 * three-word login/friend records, a 12-byte friend-data union and a
 * DWCAccUserData object with a 64-byte size. All fields are 32-bit aligned.
 */
#include <stdint.h>

typedef struct DWCstAccLoginId {
    uint32_t id_data;
    uint32_t userid_lo32;
    uint32_t playerid;
} DWCAccLoginId;

typedef struct DWCstAccFlag {
    uint32_t flags;
    uint32_t reserved;
    uint32_t reserved1;
} DWCAccFlag;

typedef struct DWCstAccFriendKey {
    uint32_t id_data;
    uint32_t friendkey_lo32;
    uint32_t friendkey_hi32;
} DWCAccFriendKey;

typedef struct DWCstAccGsProfileId {
    uint32_t id_data;
    int32_t id;
    uint32_t reserved;
} DWCAccGsProfileId;

typedef union DWCstAccFriendData {
    DWCAccFlag flags;
    DWCAccLoginId login_id;
    DWCAccFriendKey friend_key;
    DWCAccGsProfileId gs_profile_id;
} DWCAccFriendData;

typedef struct DWCstAccUserData {
    int32_t size;
    DWCAccLoginId pseudo;
    DWCAccLoginId authentic;
    int32_t gs_profile_id;
    int32_t flag;
    uint32_t gamecode;
    int32_t reserved[5];
    uint32_t crc32;
} DWCAccUserData;

typedef DWCAccUserData DWCUserData;
typedef DWCAccFriendData DWCFriendData;

_Static_assert(sizeof(DWCUserData) == 0x40, "NITRO-DWC DWCUserData must be 64 bytes");
_Static_assert(_Alignof(DWCUserData) == 4, "NITRO-DWC DWCUserData must align to 4 bytes");
_Static_assert(sizeof(DWCFriendData) == 0x0C, "NITRO-DWC DWCFriendData must be 12 bytes");
_Static_assert(_Alignof(DWCFriendData) == 4, "NITRO-DWC DWCFriendData must align to 4 bytes");

#endif
