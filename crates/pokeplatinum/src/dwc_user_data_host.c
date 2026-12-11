/*
 * Arkeon host adapter for the persisted Nitro-DWC user-data record.
 *
 * This implements only the offline account-record operations required by
 * Pokémon Platinum's original WiFiList_Init. It does not emulate DWC_Init,
 * console authentication, network login, matchmaking, or WFC services.
 *
 * Record layout and CRC coverage follow the public NitroDWC account ABI:
 * DWCUserData is 0x40 bytes and CRC32 covers bytes [0, 0x3c).
 */
#include <stddef.h>
#include <stdint.h>
#include <string.h>

typedef struct ArkeonDwcLoginId {
    uint32_t id_data;
    uint32_t user_id_lo32;
    uint32_t player_id;
} ArkeonDwcLoginId;

typedef struct DWCUserData {
    int32_t size;
    ArkeonDwcLoginId pseudo;
    ArkeonDwcLoginId authentic;
    int32_t gs_profile_id;
    int32_t flag;
    uint32_t gamecode;
    int32_t reserved[5];
    uint32_t crc32;
} DWCUserData;

typedef struct ArkeonDwcHostIdentity {
    uint64_t user_id;
    uint32_t player_id;
    uint32_t active;
} ArkeonDwcHostIdentity;

_Static_assert(sizeof(DWCUserData) == 0x40, "Nitro-DWC user data ABI must be 64 bytes");
_Static_assert(offsetof(DWCUserData, flag) == 0x20, "Nitro-DWC dirty flag offset");
_Static_assert(offsetof(DWCUserData, crc32) == 0x3c, "Nitro-DWC CRC offset");

#if defined(_MSC_VER)
#define ARKEON_DWC_THREAD_LOCAL __declspec(thread)
#else
#define ARKEON_DWC_THREAD_LOCAL _Thread_local
#endif

static ARKEON_DWC_THREAD_LOCAL ArkeonDwcHostIdentity sArkeonDwcHostIdentity;

static uint32_t Arkeon_Dwc_Crc32(const void *data, size_t length)
{
    const uint8_t *bytes = (const uint8_t *)data;
    uint32_t crc = UINT32_C(0xffffffff);
    size_t index;
    unsigned bit;

    for (index = 0; index < length; index++) {
        crc ^= bytes[index];
        for (bit = 0; bit < 8; bit++) {
            crc = (crc & 1u) != 0
                ? (crc >> 1) ^ UINT32_C(0xedb88320)
                : crc >> 1;
        }
    }

    return ~crc;
}

void Arkeon_Dwc_BindHostIdentity(
    const ArkeonDwcHostIdentity *identity,
    ArkeonDwcHostIdentity *previous)
{
    if (previous != NULL) {
        *previous = sArkeonDwcHostIdentity;
    }

    if (identity == NULL || identity->active == 0
        || identity->user_id == 0
        || (identity->user_id >> 43) != 0) {
        memset(&sArkeonDwcHostIdentity, 0, sizeof(sArkeonDwcHostIdentity));
        return;
    }

    sArkeonDwcHostIdentity = *identity;
}

void Arkeon_Dwc_RestoreHostIdentity(const ArkeonDwcHostIdentity *previous)
{
    if (previous == NULL) {
        memset(&sArkeonDwcHostIdentity, 0, sizeof(sArkeonDwcHostIdentity));
    } else {
        sArkeonDwcHostIdentity = *previous;
    }
}

void Arkeon_Dwc_ResetHostIdentity(void)
{
    memset(&sArkeonDwcHostIdentity, 0, sizeof(sArkeonDwcHostIdentity));
}

int Arkeon_Dwc_HasHostIdentity(void)
{
    return sArkeonDwcHostIdentity.active != 0
        && sArkeonDwcHostIdentity.user_id != 0
        && (sArkeonDwcHostIdentity.user_id >> 43) == 0;
}

int DWC_CheckUserData(const DWCUserData *user_data)
{
    if (user_data == NULL) {
        return 0;
    }
    return Arkeon_Dwc_Crc32(user_data, offsetof(DWCUserData, crc32)) == user_data->crc32;
}

void DWC_CreateUserData(DWCUserData *user_data, uint32_t gamecode)
{
    uint32_t user_id_high;

    if (user_data == NULL || !Arkeon_Dwc_HasHostIdentity()) {
        return;
    }

    memset(user_data, 0, sizeof(*user_data));
    user_data->size = (int32_t)sizeof(*user_data);
    user_data->gs_profile_id = 0;
    user_data->gamecode = gamecode;

    user_id_high = (uint32_t)(sArkeonDwcHostIdentity.user_id >> 32) & UINT32_C(0x7ff);
    user_data->pseudo.id_data = user_id_high | (UINT32_C(1) << 11);
    user_data->pseudo.user_id_lo32 = (uint32_t)sArkeonDwcHostIdentity.user_id;
    user_data->pseudo.player_id = sArkeonDwcHostIdentity.player_id;

    /* The authentic login ID remains the Nitro-DWC no-data record offline. */
    user_data->authentic.id_data = 0;
    user_data->flag = 1; /* DWC_ACC_USERDATA_DIRTY */
    user_data->crc32 = Arkeon_Dwc_Crc32(user_data, offsetof(DWCUserData, crc32));
}

void DWC_ClearDirtyFlag(DWCUserData *user_data)
{
    if (user_data == NULL) {
        return;
    }
    user_data->flag &= ~1; /* DWC_ACC_USERDATA_DIRTY */
    user_data->crc32 = Arkeon_Dwc_Crc32(user_data, offsetof(DWCUserData, crc32));
}

int Arkeon_DwcUserData_IsDirty(const DWCUserData *user_data)
{
    return user_data != NULL && (user_data->flag & 1) != 0;
}
