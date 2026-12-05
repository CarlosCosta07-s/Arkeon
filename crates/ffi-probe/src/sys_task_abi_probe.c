#include "arkeon_sys_task_abi_probe.h"

#include <stdlib.h>

_Static_assert(sizeof(BOOL) == 4, "Nitro BOOL host ABI must remain 32-bit");
_Static_assert(sizeof(enum TaskState) == 4, "TaskState C enum must remain 32-bit");
_Static_assert(offsetof(ArkeonSystemPrefix, mainTaskMgr) == 6 * sizeof(void *),
               "Platinum System mainTaskMgr prefix offset changed");
_Static_assert(offsetof(ArkeonSystemPrefix, vBlankTaskMgr) == 7 * sizeof(void *),
               "Platinum System vBlankTaskMgr prefix offset changed");
_Static_assert(offsetof(ArkeonSystemPrefix, postVBlankTaskMgr) == 8 * sizeof(void *),
               "Platinum System postVBlankTaskMgr prefix offset changed");
_Static_assert(offsetof(ArkeonSystemPrefix, printTaskMgr) == 9 * sizeof(void *),
               "Platinum System printTaskMgr prefix offset changed");
_Static_assert(sizeof(ArkeonSystemPrefix) == 10 * sizeof(void *),
               "Platinum System prefix size changed");

#define LAYOUT_VALUE(values, index, expression) do { \
    if ((index) < capacity) { (values)[(index)] = (expression); } \
} while (0)

int32_t arkeon_sys_task_abi_probe_layout(size_t *values, size_t capacity)
{
    if (values == NULL || capacity < 19) {
        return -1;
    }

    LAYOUT_VALUE(values, 0, sizeof(SysTask));
    LAYOUT_VALUE(values, 1, _Alignof(SysTask));
    LAYOUT_VALUE(values, 2, sizeof(SysTaskManager));
    LAYOUT_VALUE(values, 3, _Alignof(SysTaskManager));
    LAYOUT_VALUE(values, 4, offsetof(SysTask, manager));
    LAYOUT_VALUE(values, 5, offsetof(SysTask, prevTask));
    LAYOUT_VALUE(values, 6, offsetof(SysTask, nextTask));
    LAYOUT_VALUE(values, 7, offsetof(SysTask, priority));
    LAYOUT_VALUE(values, 8, offsetof(SysTask, param));
    LAYOUT_VALUE(values, 9, offsetof(SysTask, callback));
    LAYOUT_VALUE(values, 10, offsetof(SysTask, state));
    LAYOUT_VALUE(values, 11, offsetof(SysTaskManager, maxTasks));
    LAYOUT_VALUE(values, 12, offsetof(SysTaskManager, stackPointer));
    LAYOUT_VALUE(values, 13, offsetof(SysTaskManager, sentinelTask));
    LAYOUT_VALUE(values, 14, offsetof(SysTaskManager, taskStack));
    LAYOUT_VALUE(values, 15, offsetof(SysTaskManager, tasks));
    LAYOUT_VALUE(values, 16, offsetof(SysTaskManager, locked));
    LAYOUT_VALUE(values, 17, offsetof(SysTaskManager, currentTask));
    LAYOUT_VALUE(values, 18, offsetof(SysTaskManager, nextTask));
    return 0;
}

static int32_t g_events[32];
static size_t g_event_count;
static SysTask *g_delete_target;

typedef struct AddContext {
    SysTaskManager *manager;
    int32_t inserted;
} AddContext;

static void log_value(int32_t value)
{
    if (g_event_count < sizeof(g_events) / sizeof(g_events[0])) {
        g_events[g_event_count++] = value;
    }
}

static void log_parameter(SysTask *task, void *param)
{
    (void)task;
    log_value((int32_t)(intptr_t)param);
}

static void create_task_once(SysTask *task, void *param)
{
    AddContext *context = (AddContext *)param;
    log_value(10);
    if (!context->inserted) {
        context->inserted = 1;
        (void)SysTaskManager_AddTask(context->manager, log_parameter,
                                     (void *)(intptr_t)20, 11);
    }
    (void)task;
}

static void delete_next_task(SysTask *task, void *param)
{
    (void)task;
    (void)param;
    log_value(1);
    SysTask_Done(g_delete_target);
    g_delete_target = NULL;
}

static int32_t g_global_events[8];
static size_t g_global_event_count;

static void log_global(SysTask *task, void *param)
{
    (void)task;
    if (g_global_event_count < sizeof(g_global_events) / sizeof(g_global_events[0])) {
        g_global_events[g_global_event_count++] = (int32_t)(intptr_t)param;
    }
}

static void keep_system_callback(void *data)
{
    (void)data;
}

static void keep_system_unknown_callback(void)
{
}

static int32_t probe_platinum_system_task_binding(void)
{
    const uint32_t capacities[4] = { 160, 32, 32, 4 };
    void *blocks[4] = { NULL, NULL, NULL, NULL };
    SysTaskManager *managers[4] = { NULL, NULL, NULL, NULL };
    SysTask *tasks[4] = { NULL, NULL, NULL, NULL };
    ArkeonSystemPrefix system = { 0 };
    int marker = 17;
    int32_t result = 0;
    int bound = 0;

    system.vblankCallback = keep_system_callback;
    system.vblankCallbackData = &marker;
    system.hblankCallback = keep_system_callback;
    system.hblankCallbackData = &marker;
    system.dummyCallback_10 = keep_system_unknown_callback;
    system.dummyCallback_14 = keep_system_unknown_callback;

    for (size_t i = 0; i < 4; i++) {
        uint32_t required = SysTaskManager_GetRequiredSize(capacities[i]);
        if (required == 0) {
            result = -30;
            goto cleanup;
        }
        blocks[i] = malloc(required);
        if (blocks[i] == NULL) {
            result = -31;
            goto cleanup;
        }
        managers[i] = SysTaskManager_Init(capacities[i], blocks[i]);
        if (managers[i] == NULL) {
            result = -32;
            goto cleanup;
        }
    }

    /* These are the fields that InitSystem writes on the original System. */
    system.mainTaskMgr = managers[0];
    system.vBlankTaskMgr = managers[1];
    system.postVBlankTaskMgr = managers[2];
    system.printTaskMgr = managers[3];

    /* A malformed capacity must fail without publishing a partial binding. */
    managers[1]->maxTasks = 31;
    if (Arkeon_BindPlatinumSystemTaskManagers(&system) != 0) {
        managers[1]->maxTasks = 32;
        result = -33;
        goto cleanup;
    }
    managers[1]->maxTasks = 32;

    if (Arkeon_BindPlatinumSystemTaskManagers(&system) == 0) {
        result = -34;
        goto cleanup;
    }
    bound = 1;

    if (system.mainTaskMgr != managers[0] ||
        system.vBlankTaskMgr != managers[1] ||
        system.postVBlankTaskMgr != managers[2] ||
        system.printTaskMgr != managers[3] ||
        system.vblankCallback != keep_system_callback ||
        system.vblankCallbackData != &marker ||
        system.hblankCallback != keep_system_callback ||
        system.hblankCallbackData != &marker ||
        system.dummyCallback_10 != keep_system_unknown_callback ||
        system.dummyCallback_14 != keep_system_unknown_callback) {
        result = -35;
        goto cleanup;
    }

    tasks[0] = SysTask_Start(log_global, (void *)(intptr_t)1, 1);
    tasks[1] = SysTask_ExecuteOnVBlank(log_global, (void *)(intptr_t)2, 1);
    tasks[2] = SysTask_ExecuteAfterVBlank(log_global, (void *)(intptr_t)3, 1);
    tasks[3] = SysTask_CreateOnPrintQueue(log_global, (void *)(intptr_t)4, 1);
    for (size_t i = 0; i < 4; i++) {
        if (tasks[i] == NULL || tasks[i]->manager != managers[i]) {
            result = -36;
            goto cleanup;
        }
    }

    g_global_event_count = 0;
    for (size_t i = 0; i < 4; i++) {
        SysTaskManager_ExecuteTasks(managers[i]);
    }
    if (g_global_event_count != 4 ||
        g_global_events[0] != 1 || g_global_events[1] != 2 ||
        g_global_events[2] != 3 || g_global_events[3] != 4) {
        result = -37;
        goto cleanup;
    }

cleanup:
    for (size_t i = 0; i < 4; i++) {
        if (tasks[i] != NULL) {
            SysTask_Done(tasks[i]);
        }
    }
    if (bound) {
        Arkeon_UnbindSysTaskManagers();
        if (system.mainTaskMgr != NULL || system.vBlankTaskMgr != NULL ||
            system.postVBlankTaskMgr != NULL || system.printTaskMgr != NULL ||
            system.vblankCallback != keep_system_callback ||
            system.vblankCallbackData != &marker ||
            system.hblankCallback != keep_system_callback ||
            system.hblankCallbackData != &marker ||
            system.dummyCallback_10 != keep_system_unknown_callback ||
            system.dummyCallback_14 != keep_system_unknown_callback ||
            SysTask_Start(log_global, NULL, 1) != NULL) {
            if (result == 0) {
                result = -38;
            }
        }
    }
    if (result == 0) {
        ArkeonSystemPrefix installed = { 0 };
        if (Arkeon_InstallPlatinumSystemTaskManagers(
                &installed, managers[0], managers[1], managers[2], managers[3]) == 0) {
            result = -39;
        } else {
            if (installed.mainTaskMgr != managers[0] ||
                installed.vBlankTaskMgr != managers[1] ||
                installed.postVBlankTaskMgr != managers[2] ||
                installed.printTaskMgr != managers[3]) {
                result = -40;
            }
            if (Arkeon_InstallPlatinumSystemTaskManagers(
                    &installed, managers[0], managers[1], managers[2], managers[3]) != 0) {
                result = -41;
            }
            Arkeon_UnbindSysTaskManagers();
            if (installed.mainTaskMgr != NULL || installed.vBlankTaskMgr != NULL ||
                installed.postVBlankTaskMgr != NULL || installed.printTaskMgr != NULL) {
                result = -42;
            }
        }
    }

    for (size_t i = 0; i < 4; i++) {
        free(blocks[i]);
    }
    return result;
}

static int32_t probe_global_task_wrappers(void)
{
    const uint32_t capacities[4] = { 4, 4, 4, 4 };
    void *blocks[4] = { NULL, NULL, NULL, NULL };
    SysTaskManager *managers[4] = { NULL, NULL, NULL, NULL };
    for (size_t i = 0; i < 4; i++) {
        uint32_t required = SysTaskManager_GetRequiredSize(capacities[i]);
        blocks[i] = malloc(required);
        if (blocks[i] == NULL || required == 0) {
            for (size_t j = 0; j < 4; j++) free(blocks[j]);
            return -20;
        }
        managers[i] = SysTaskManager_Init(capacities[i], blocks[i]);
        if (managers[i] == NULL) {
            for (size_t j = 0; j < 4; j++) free(blocks[j]);
            return -21;
        }
    }

    if (!Arkeon_BindSysTaskManagers(managers[0], managers[1],
                                   managers[2], managers[3])) {
        for (size_t i = 0; i < 4; i++) free(blocks[i]);
        return -22;
    }

    SysTask *main_task = SysTask_Start(log_global, (void *)(intptr_t)1, 1);
    SysTask *vblank_task = SysTask_ExecuteOnVBlank(log_global, (void *)(intptr_t)2, 1);
    SysTask *post_task = SysTask_ExecuteAfterVBlank(log_global, (void *)(intptr_t)3, 1);
    SysTask *print_task = SysTask_CreateOnPrintQueue(log_global, (void *)(intptr_t)4, 1);

    if (main_task == NULL || vblank_task == NULL || post_task == NULL ||
        print_task == NULL ||
        main_task->manager != managers[0] ||
        vblank_task->manager != managers[1] ||
        post_task->manager != managers[2] ||
        print_task->manager != managers[3]) {
        Arkeon_UnbindSysTaskManagers();
        for (size_t i = 0; i < 4; i++) free(blocks[i]);
        return -23;
    }

    g_global_event_count = 0;
    SysTaskManager_ExecuteTasks(managers[0]);
    SysTaskManager_ExecuteTasks(managers[1]);
    SysTaskManager_ExecuteTasks(managers[2]);
    SysTaskManager_ExecuteTasks(managers[3]);

    if (g_global_event_count != 4 || g_global_events[0] != 1 ||
        g_global_events[1] != 2 || g_global_events[2] != 3 ||
        g_global_events[3] != 4) {
        Arkeon_UnbindSysTaskManagers();
        for (size_t i = 0; i < 4; i++) free(blocks[i]);
        return -24;
    }

    SysTask_Done(main_task);
    SysTask_Done(vblank_task);
    SysTask_Done(post_task);
    SysTask_Done(print_task);
    Arkeon_UnbindSysTaskManagers();
    for (size_t i = 0; i < 4; i++) free(blocks[i]);
    return 0;
}

int32_t arkeon_sys_task_abi_probe_behavior(void)
{
    const uint32_t capacity = 4;
    const uint32_t required = SysTaskManager_GetRequiredSize(capacity);
    void *memory = malloc(required);
    if (memory == NULL || required == 0) {
        free(memory);
        return -2;
    }

    SysTaskManager *manager = SysTaskManager_Init(capacity, memory);
    if (manager != memory || manager->maxTasks != capacity) {
        free(memory);
        return -3;
    }

    g_event_count = 0;
    SysTask *late = SysTaskManager_AddTask(manager, log_parameter,
                                           (void *)(intptr_t)1, 20);
    SysTask *first = SysTaskManager_AddTask(manager, log_parameter,
                                            (void *)(intptr_t)2, 5);
    SysTask *second = SysTaskManager_AddTask(manager, log_parameter,
                                             (void *)(intptr_t)3, 5);
    if (late == NULL || first == NULL || second == NULL ||
        SysTask_GetPriority(first) != 5 ||
        SysTask_GetParam(second) != (void *)(intptr_t)3) {
        free(memory);
        return -4;
    }
    SysTaskManager_ExecuteTasks(manager);
    if (g_event_count != 3 || g_events[0] != 2 ||
        g_events[1] != 3 || g_events[2] != 1) {
        free(memory);
        return -5;
    }

    SysTaskManager_InternalInit(manager);
    g_event_count = 0;
    AddContext context = { manager, 0 };
    if (SysTaskManager_AddTask(manager, create_task_once, &context, 10) == NULL) {
        free(memory);
        return -6;
    }
    SysTaskManager_ExecuteTasks(manager);
    if (g_event_count != 1 || g_events[0] != 10) {
        free(memory);
        return -7;
    }
    SysTaskManager_ExecuteTasks(manager);
    if (g_event_count != 3 || g_events[1] != 10 || g_events[2] != 20) {
        free(memory);
        return -8;
    }

    SysTaskManager_InternalInit(manager);
    g_event_count = 0;
    SysTask *deleter = SysTaskManager_AddTask(manager, delete_next_task,
                                               NULL, 1);
    g_delete_target = SysTaskManager_AddTask(manager, log_parameter,
                                              (void *)(intptr_t)99, 2);
    SysTask *survivor = SysTaskManager_AddTask(manager, log_parameter,
                                                (void *)(intptr_t)2, 3);
    if (deleter == NULL || g_delete_target == NULL || survivor == NULL) {
        free(memory);
        return -9;
    }
    SysTaskManager_ExecuteTasks(manager);
    if (g_event_count != 2 || g_events[0] != 1 || g_events[1] != 2 ||
        g_delete_target != NULL) {
        free(memory);
        return -10;
    }

    SysTaskManager_InternalInit(manager);
    SysTask *replace = SysTaskManager_AddTask(manager, log_parameter,
                                               (void *)(intptr_t)7, 4);
    if (replace == NULL) {
        free(memory);
        return -11;
    }
    SysTask_SetCallback(replace, log_parameter);
    SysTask_Done(replace);
    SysTask *reused = SysTaskManager_AddTask(manager, log_parameter,
                                              (void *)(intptr_t)8, 5);
    if (reused != replace || SysTask_GetParam(reused) != (void *)(intptr_t)8) {
        free(memory);
        return -12;
    }

    free(memory);
    int32_t global_result = probe_global_task_wrappers();
    if (global_result != 0) {
        return global_result;
    }
    return probe_platinum_system_task_binding();
}
