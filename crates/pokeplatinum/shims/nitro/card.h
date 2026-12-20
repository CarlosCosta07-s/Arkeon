#ifndef ARKEON_POKEPLATINUM_NITRO_CARD_H
#define ARKEON_POKEPLATINUM_NITRO_CARD_H

#include <nitro/types.h>

typedef void (*MIDmaCallback)(void *);
typedef u32 CARDBackupType;

#define CARD_BACKUP_TYPE_FLASH_2MBITS 0x00001202u
#define CARD_BACKUP_TYPE_FLASH_4MBITS 0x00001302u
#define CARD_BACKUP_TYPE_NOT_USE 0u

typedef enum {
    CARD_RESULT_SUCCESS = 0,
    CARD_RESULT_FAILURE = 1,
    CARD_RESULT_INVALID_PARAM = 2,
    CARD_RESULT_UNSUPPORTED = 3,
    CARD_RESULT_TIMEOUT = 4,
    CARD_RESULT_ERROR = 5,
    CARD_RESULT_NO_RESPONSE = 6,
    CARD_RESULT_CANCELED = 7
} CARDResult;

void CARD_Init(void);
void CARD_SetCacheFlushThreshold(u32 minimum_size, u32 maximum_size);

void CARD_LockBackup(u16 lock_id);
void CARD_UnlockBackup(u16 lock_id);
BOOL CARD_IdentifyBackup(CARDBackupType type);
CARDBackupType CARD_GetCurrentBackupType(void);
u32 CARD_GetBackupTotalSize(void);
u32 CARD_GetBackupSectorSize(void);
u32 CARD_GetBackupPageSize(void);
CARDResult CARD_GetResultCode(void);
BOOL CARD_WaitBackupAsync(void);
BOOL CARD_TryWaitBackupAsync(void);
void CARD_CancelBackupAsync(void);
BOOL CARD_ReadFlash(u32 src, void *dst, u32 len);
void CARD_ReadFlashAsync(u32 src, void *dst, u32 len, MIDmaCallback callback, void *arg);
BOOL CARD_WriteAndVerifyFlash(u32 dst, const void *src, u32 len);
void CARD_WriteAndVerifyFlashAsync(u32 dst, const void *src, u32 len, MIDmaCallback callback, void *arg);

#endif
