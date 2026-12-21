#include "arkeon_os_thread_abi_probe.h"

#include <stddef.h>
#include <stdint.h>

typedef struct {
    uint32_t div_numer[2];
    uint32_t div_denom[2];
    uint32_t sqrt[2];
    uint16_t div_mode;
    uint16_t sqrt_mode;
} ArkeonNitroCpContextWire;

typedef struct {
    uint32_t cpsr;
    uint32_t r[13];
    uint32_t sp;
    uint32_t lr;
    uint32_t pc_plus4;
    uint32_t sp_svc;
    ArkeonNitroCpContextWire cp_context;
} ArkeonNitroOsContextWire;

typedef struct {
    uint32_t prev;
    uint32_t next;
} ArkeonNitroOsThreadLinkWire;

typedef struct {
    uint32_t head;
    uint32_t tail;
} ArkeonNitroOsThreadQueueWire;

typedef struct {
    uint32_t head;
    uint32_t tail;
} ArkeonNitroOsMutexQueueWire;

typedef struct {
    ArkeonNitroOsContextWire context;
    int32_t state;
    uint32_t next;
    uint32_t id;
    uint32_t priority;
    uint32_t profiler;
    uint32_t queue;
    ArkeonNitroOsThreadLinkWire link;
    uint32_t mutex;
    ArkeonNitroOsMutexQueueWire mutex_queue;
    uint32_t stack_top;
    uint32_t stack_bottom;
    uint32_t stack_warning_offset;
    ArkeonNitroOsThreadQueueWire join_queue;
    uint32_t specific[3];
    uint32_t alarm_for_sleep;
    uint32_t destructor;
    uint32_t user_parameter;
    int32_t system_errno;
} ArkeonNitroOsThreadWire;

typedef struct {
    uint16_t is_need_rescheduling;
    uint16_t irq_depth;
    uint32_t current;
    uint32_t list;
    uint32_t switch_callback;
} ArkeonNitroOsThreadInfoWire;

_Static_assert(sizeof(ArkeonNitroCpContextWire) == 28, "Nitro CPContext size");
_Static_assert(_Alignof(ArkeonNitroCpContextWire) == 4, "Nitro CPContext alignment");
_Static_assert(offsetof(ArkeonNitroCpContextWire, div_mode) == 24, "CPContext.div_mode");
_Static_assert(offsetof(ArkeonNitroCpContextWire, sqrt_mode) == 26, "CPContext.sqrt_mode");

_Static_assert(sizeof(ArkeonNitroOsContextWire) == 100, "Nitro ARM9 OSContext size");
_Static_assert(_Alignof(ArkeonNitroOsContextWire) == 4, "Nitro ARM9 OSContext alignment");
_Static_assert(offsetof(ArkeonNitroOsContextWire, r) == 4, "OSContext.r");
_Static_assert(offsetof(ArkeonNitroOsContextWire, sp) == 56, "OSContext.sp");
_Static_assert(offsetof(ArkeonNitroOsContextWire, sp_svc) == 68, "OSContext.sp_svc");
_Static_assert(offsetof(ArkeonNitroOsContextWire, cp_context) == 72, "OSContext.cp_context");

_Static_assert(sizeof(ArkeonNitroOsThreadLinkWire) == 8, "OSThreadLink size");
_Static_assert(_Alignof(ArkeonNitroOsThreadLinkWire) == 4, "OSThreadLink alignment");
_Static_assert(sizeof(ArkeonNitroOsThreadQueueWire) == 8, "OSThreadQueue size");
_Static_assert(_Alignof(ArkeonNitroOsThreadQueueWire) == 4, "OSThreadQueue alignment");
_Static_assert(sizeof(ArkeonNitroOsMutexQueueWire) == 8, "OSMutexQueue size");
_Static_assert(_Alignof(ArkeonNitroOsMutexQueueWire) == 4, "OSMutexQueue alignment");

_Static_assert(sizeof(ArkeonNitroOsThreadWire) == 192, "Nitro ARM9 OSThread size");
_Static_assert(_Alignof(ArkeonNitroOsThreadWire) == 4, "Nitro ARM9 OSThread alignment");
_Static_assert(offsetof(ArkeonNitroOsThreadWire, state) == 100, "OSThread.state");
_Static_assert(offsetof(ArkeonNitroOsThreadWire, next) == 104, "OSThread.next");
_Static_assert(offsetof(ArkeonNitroOsThreadWire, id) == 108, "OSThread.id");
_Static_assert(offsetof(ArkeonNitroOsThreadWire, priority) == 112, "OSThread.priority");
_Static_assert(offsetof(ArkeonNitroOsThreadWire, queue) == 120, "OSThread.queue");
_Static_assert(offsetof(ArkeonNitroOsThreadWire, link) == 124, "OSThread.link");
_Static_assert(offsetof(ArkeonNitroOsThreadWire, mutex_queue) == 136, "OSThread.mutexQueue");
_Static_assert(offsetof(ArkeonNitroOsThreadWire, stack_top) == 144, "OSThread.stackTop");
_Static_assert(offsetof(ArkeonNitroOsThreadWire, stack_bottom) == 148, "OSThread.stackBottom");
_Static_assert(offsetof(ArkeonNitroOsThreadWire, stack_warning_offset) == 152, "OSThread.stackWarningOffset");
_Static_assert(offsetof(ArkeonNitroOsThreadWire, join_queue) == 156, "OSThread.joinQueue");
_Static_assert(offsetof(ArkeonNitroOsThreadWire, specific) == 164, "OSThread.specific");
_Static_assert(offsetof(ArkeonNitroOsThreadWire, alarm_for_sleep) == 176, "OSThread.alarmForSleep");
_Static_assert(offsetof(ArkeonNitroOsThreadWire, destructor) == 180, "OSThread.destructor");
_Static_assert(offsetof(ArkeonNitroOsThreadWire, user_parameter) == 184, "OSThread.userParameter");
_Static_assert(offsetof(ArkeonNitroOsThreadWire, system_errno) == 188, "OSThread.systemErrno");

_Static_assert(sizeof(ArkeonNitroOsThreadInfoWire) == 16, "Nitro ARM9 OSThreadInfo size");
_Static_assert(_Alignof(ArkeonNitroOsThreadInfoWire) == 4, "Nitro ARM9 OSThreadInfo alignment");
_Static_assert(offsetof(ArkeonNitroOsThreadInfoWire, current) == 4, "OSThreadInfo.current");
_Static_assert(offsetof(ArkeonNitroOsThreadInfoWire, list) == 8, "OSThreadInfo.list");
_Static_assert(offsetof(ArkeonNitroOsThreadInfoWire, switch_callback) == 12, "OSThreadInfo.switchCallback");

int32_t arkeon_os_thread_abi_probe(void)
{
    if (OS_IsThreadAvailable() != 0) {
        return -1;
    }

    OS_InitThread();
    if (OS_IsThreadAvailable() != 1) {
        return -2;
    }

    /* The Nitro initializer is one-shot. */
    OS_InitThread();
    if (OS_IsThreadAvailable() != 1) {
        return -3;
    }

    return 0;
}

int32_t arkeon_os_thread_sleep_abi_probe(uint32_t milliseconds)
{
    if (OS_IsThreadAvailable() != 1) {
        return -1;
    }

    OS_InitTick();
    if (OS_IsTickAvailable() != 1) {
        return -2;
    }

    OS_InitAlarm();
    if (OS_IsAlarmAvailable() != 1) {
        return -3;
    }

    OS_Sleep(milliseconds);
    return 0;
}

int32_t arkeon_os_thread_scheduler_depth_abi_probe(void)
{
    if (OS_DisableScheduler() != 0) {
        return -1;
    }
    if (OS_DisableScheduler() != 1) {
        return -2;
    }
    if (OS_EnableScheduler() != 2) {
        return -3;
    }
    if (OS_EnableScheduler() != 1) {
        return -4;
    }
    /* Nitro's unmatched EnableScheduler underflows neither nor errors. */
    if (OS_EnableScheduler() != 0) {
        return -5;
    }
    /* No higher-priority thread is ready in this fixture; this is a no-op reschedule. */
    OS_RescheduleThread();
    return 0;
}

int32_t arkeon_os_thread_reschedule_abi_probe(void)
{
    OS_RescheduleThread();
    return 0;
}

void arkeon_os_thread_wire_layout(size_t *values)
{
    values[0] = sizeof(ArkeonNitroCpContextWire);
    values[1] = _Alignof(ArkeonNitroCpContextWire);
    values[2] = offsetof(ArkeonNitroCpContextWire, div_numer);
    values[3] = offsetof(ArkeonNitroCpContextWire, div_denom);
    values[4] = offsetof(ArkeonNitroCpContextWire, sqrt);
    values[5] = offsetof(ArkeonNitroCpContextWire, div_mode);
    values[6] = offsetof(ArkeonNitroCpContextWire, sqrt_mode);
    values[7] = sizeof(ArkeonNitroOsContextWire);
    values[8] = _Alignof(ArkeonNitroOsContextWire);
    values[9] = offsetof(ArkeonNitroOsContextWire, cp_context);
    values[10] = offsetof(ArkeonNitroOsContextWire, cpsr);
    values[11] = offsetof(ArkeonNitroOsContextWire, r);
    values[12] = offsetof(ArkeonNitroOsContextWire, sp);
    values[13] = offsetof(ArkeonNitroOsContextWire, lr);
    values[14] = offsetof(ArkeonNitroOsContextWire, pc_plus4);
    values[15] = offsetof(ArkeonNitroOsContextWire, sp_svc);
    values[16] = sizeof(ArkeonNitroOsThreadLinkWire);
    values[17] = _Alignof(ArkeonNitroOsThreadLinkWire);
    values[18] = offsetof(ArkeonNitroOsThreadLinkWire, prev);
    values[19] = offsetof(ArkeonNitroOsThreadLinkWire, next);
    values[20] = sizeof(ArkeonNitroOsThreadQueueWire);
    values[21] = _Alignof(ArkeonNitroOsThreadQueueWire);
    values[22] = offsetof(ArkeonNitroOsThreadQueueWire, head);
    values[23] = offsetof(ArkeonNitroOsThreadQueueWire, tail);
    values[24] = sizeof(ArkeonNitroOsMutexQueueWire);
    values[25] = _Alignof(ArkeonNitroOsMutexQueueWire);
    values[26] = offsetof(ArkeonNitroOsMutexQueueWire, head);
    values[27] = offsetof(ArkeonNitroOsMutexQueueWire, tail);
    values[28] = sizeof(ArkeonNitroOsThreadWire);
    values[29] = _Alignof(ArkeonNitroOsThreadWire);
    values[30] = offsetof(ArkeonNitroOsThreadWire, context);
    values[31] = offsetof(ArkeonNitroOsThreadWire, state);
    values[32] = offsetof(ArkeonNitroOsThreadWire, next);
    values[33] = offsetof(ArkeonNitroOsThreadWire, id);
    values[34] = offsetof(ArkeonNitroOsThreadWire, priority);
    values[35] = offsetof(ArkeonNitroOsThreadWire, profiler);
    values[36] = offsetof(ArkeonNitroOsThreadWire, queue);
    values[37] = offsetof(ArkeonNitroOsThreadWire, link);
    values[38] = offsetof(ArkeonNitroOsThreadWire, mutex);
    values[39] = offsetof(ArkeonNitroOsThreadWire, mutex_queue);
    values[40] = offsetof(ArkeonNitroOsThreadWire, stack_top);
    values[41] = offsetof(ArkeonNitroOsThreadWire, stack_bottom);
    values[42] = offsetof(ArkeonNitroOsThreadWire, stack_warning_offset);
    values[43] = offsetof(ArkeonNitroOsThreadWire, join_queue);
    values[44] = offsetof(ArkeonNitroOsThreadWire, specific);
    values[45] = offsetof(ArkeonNitroOsThreadWire, alarm_for_sleep);
    values[46] = offsetof(ArkeonNitroOsThreadWire, destructor);
    values[47] = offsetof(ArkeonNitroOsThreadWire, user_parameter);
    values[48] = offsetof(ArkeonNitroOsThreadWire, system_errno);
    values[49] = sizeof(ArkeonNitroOsThreadInfoWire);
    values[50] = _Alignof(ArkeonNitroOsThreadInfoWire);
    values[51] = offsetof(ArkeonNitroOsThreadInfoWire, is_need_rescheduling);
    values[52] = offsetof(ArkeonNitroOsThreadInfoWire, irq_depth);
    values[53] = offsetof(ArkeonNitroOsThreadInfoWire, current);
    values[54] = offsetof(ArkeonNitroOsThreadInfoWire, list);
    values[55] = offsetof(ArkeonNitroOsThreadInfoWire, switch_callback);
}
