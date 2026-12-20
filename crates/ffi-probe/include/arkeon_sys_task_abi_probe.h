#ifndef ARKEON_SYS_TASK_ABI_PROBE_H
#define ARKEON_SYS_TASK_ABI_PROBE_H

#include <stddef.h>
#include <stdint.h>

typedef int32_t BOOL;
typedef struct SysTask SysTask;
typedef struct SysTaskManager SysTaskManager;
typedef void (*SysTaskFunc)(SysTask *, void *);

enum TaskState {
    TASK_STATE_ACTIVE = 0,
    TASK_STATE_INACTIVE = 1
};

struct SysTask {
    SysTaskManager *manager;
    SysTask *prevTask;
    SysTask *nextTask;
    uint32_t priority;
    void *param;
    SysTaskFunc callback;
    enum TaskState state;
};

struct SysTaskManager {
    uint16_t maxTasks;
    uint16_t stackPointer;
    SysTask sentinelTask;
    SysTask **taskStack;
    SysTask *tasks;
    BOOL locked;
    SysTask *currentTask;
    SysTask *nextTask;
};

/* Exact System prefix through the four task-manager pointers in Platinum. */
typedef void (*ArkeonSystemCallback)(void *);
typedef void (*ArkeonSystemUnknownCallback)(void);
typedef struct ArkeonSystemPrefix {
    ArkeonSystemCallback vblankCallback;
    void *vblankCallbackData;
    ArkeonSystemCallback hblankCallback;
    void *hblankCallbackData;
    ArkeonSystemUnknownCallback dummyCallback_10;
    ArkeonSystemUnknownCallback dummyCallback_14;
    SysTaskManager *mainTaskMgr;
    SysTaskManager *vBlankTaskMgr;
    SysTaskManager *postVBlankTaskMgr;
    SysTaskManager *printTaskMgr;
} ArkeonSystemPrefix;

int32_t Arkeon_BindPlatinumSystemTaskManagers(void *system);
int32_t Arkeon_InstallPlatinumSystemTaskManagers(void *system,
                                                 SysTaskManager *main,
                                                 SysTaskManager *vblank,
                                                 SysTaskManager *postVBlank,
                                                 SysTaskManager *print);
int32_t Arkeon_BindSysTaskManagers(SysTaskManager *main,
                                   SysTaskManager *vblank,
                                   SysTaskManager *postVBlank,
                                   SysTaskManager *print);
void Arkeon_UnbindSysTaskManagers(void);
SysTask *SysTask_Start(SysTaskFunc callback, void *param, uint32_t priority);
SysTask *SysTask_ExecuteOnVBlank(SysTaskFunc callback, void *param, uint32_t priority);
SysTask *SysTask_CreateOnPrintQueue(SysTaskFunc callback, void *param, uint32_t priority);
SysTask *SysTask_ExecuteAfterVBlank(SysTaskFunc callback, void *param, uint32_t priority);

uint32_t SysTaskManager_GetRequiredSize(uint32_t maxTasks);
SysTaskManager *SysTaskManager_Init(uint32_t maxTasks, void *memory);
void SysTaskManager_InternalInit(SysTaskManager *manager);
void SysTaskManager_ExecuteTasks(SysTaskManager *manager);
SysTask *SysTaskManager_AddTask(SysTaskManager *manager, SysTaskFunc callback,
                                void *param, uint32_t priority);
void SysTask_Delete(SysTask *task);
void SysTask_SetCallback(SysTask *task, SysTaskFunc callback);
void *SysTask_GetParam(SysTask *task);
uint32_t SysTask_GetPriority(SysTask *task);
void SysTask_Done(SysTask *task);

int32_t arkeon_sys_task_abi_probe_layout(size_t *values, size_t capacity);
int32_t arkeon_sys_task_abi_probe_behavior(void);

#endif
