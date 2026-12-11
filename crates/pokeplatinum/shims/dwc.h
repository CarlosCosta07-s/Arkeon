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

typedef struct DWCAccLoginId {
    uint32_t id_data;
    uint32_t user_id_lo32;
    uint32_t player_id;
} DWCAccLoginId;

/* Nitro-DWC persisted record layout (0x40 bytes). */
typedef struct DWCUserData {
    int32_t size;
    DWCAccLoginId pseudo;
    DWCAccLoginId authentic;
    int32_t gs_profile_id;
    int32_t flag;
    uint32_t gamecode;
    int32_t reserved[5];
    uint32_t crc32;
} DWCUserData;

int DWC_CheckUserData(const DWCUserData *user_data);
void DWC_CreateUserData(DWCUserData *user_data, uint32_t gamecode);
void DWC_ClearDirtyFlag(DWCUserData *user_data);
int Arkeon_Dwc_HasHostIdentity(void);
int Arkeon_DwcUserData_IsDirty(const DWCUserData *user_data);

typedef struct DWCFriendData {
    uint32_t opaque_words[3];
} DWCFriendData;

#define DWC_ACC_FRIENDDATA_LOGIN_ID UINT32_C(1)
#define DWC_ACC_USERDATA_DIRTY INT32_C(1)

_Static_assert(sizeof(DWCUserData) == 0x40, "DWCUserData must be 64 bytes");
_Static_assert(offsetof(DWCUserData, flag) == 0x20, "DWCUserData dirty flag offset");
_Static_assert(offsetof(DWCUserData, crc32) == 0x3c, "DWCUserData CRC offset");
_Static_assert(_Alignof(DWCUserData) == 4, "DWCUserData must align to 4 bytes");
_Static_assert(sizeof(DWCFriendData) == 0x0C, "DWCFriendData must be 12 bytes");
_Static_assert(_Alignof(DWCFriendData) == 4, "DWCFriendData must align to 4 bytes");

#endif
