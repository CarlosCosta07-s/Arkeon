#ifndef ARKEON_POKEPLATINUM_NITRO_OS_H
#define ARKEON_POKEPLATINUM_NITRO_OS_H

#include <nitro/types.h>
#include <nitro/os/common/thread.h>

typedef u32 OSIrqMask;
typedef void (*OSIrqFunction)(void);

#define OS_IE_V_BLANK   (1u << 0)
#define OS_IE_H_BLANK   (1u << 1)
#define OS_IE_V_COUNT   (1u << 2)
#define OS_IE_TIMER0    (1u << 3)
#define OS_IE_TIMER1    (1u << 4)
#define OS_IE_TIMER2    (1u << 5)
#define OS_IE_TIMER3    (1u << 6)
#define OS_IE_DMA0      (1u << 8)
#define OS_IE_KEY       (1u << 12)
#define OS_IE_FIFO_RECV (1u << 18)

#define OS_LOCK_ID_ERROR (-3)

void OS_Init(void);
s32 OS_GetLockID(void);
void OS_ReleaseLockID(u16 lockID);
void OS_InitTick(void);
void OS_InitArena(void);
void OS_InitArenaEx(void);
void OS_InitIrqTable(void);
void OS_InitException(void);
void OS_InitVAlarm(void);
void OS_InitThread(void);
void OS_YieldThread(void);
void OS_RescheduleThread(void);
u32 OS_DisableScheduler(void);
u32 OS_EnableScheduler(void);
void OS_InitReset(void);
void OSi_WaitVCount0(void);
void OS_GetLowEntropyData(u32 data[8]);

u32 OS_EnableIrqMask(OSIrqMask mask);
u32 OS_DisableIrqMask(OSIrqMask mask);
u32 OS_GetIrqMask(void);
u32 OS_EnableIrq(void);
u32 OS_DisableIrq(void);
void OS_SetIrqFunction(OSIrqMask mask, OSIrqFunction function);
void OS_SetIrqCheckFlag(OSIrqMask mask);
void *OS_AllocFromMainArenaLo(u32 size, u32 alignment);

/* Nitro OS reset/wait contract shared by main.c and the game_start overlay. */
void OS_WaitIrq(BOOL clear, OSIrqMask mask);
s32 OS_GetResetParameter(void);
void OS_ResetSystem(s32 parameter);

#endif
