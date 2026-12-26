#include <stddef.h>
#include <stdint.h>
#include <string.h>

#include <nitro/os/common/thread.h>

/*
 * One native Nitro thread-info domain is exposed per active Platinum process.
 * The scheduler remains owned by GuestMemorySession; these C records are the
 * host ABI objects that original C readers expect from OSi_ThreadInfo.
 */
OSThreadInfo OSi_ThreadInfo;

static OSThread arkeon_launcher_thread;
static OSThread arkeon_idle_thread;

void Arkeon_Pokeplatinum_ResetOsThreadHostState(void)
{
    memset(&OSi_ThreadInfo, 0, sizeof(OSi_ThreadInfo));
    memset(&arkeon_launcher_thread, 0, sizeof(arkeon_launcher_thread));
    memset(&arkeon_idle_thread, 0, sizeof(arkeon_idle_thread));
}

int Arkeon_Pokeplatinum_InitializeOsThreadHostState(void)
{
    memset(&OSi_ThreadInfo, 0, sizeof(OSi_ThreadInfo));
    memset(&arkeon_launcher_thread, 0, sizeof(arkeon_launcher_thread));
    memset(&arkeon_idle_thread, 0, sizeof(arkeon_idle_thread));

    arkeon_launcher_thread.state = OS_THREAD_STATE_READY;
    arkeon_launcher_thread.id = 0;
    arkeon_launcher_thread.priority = OS_THREAD_LAUNCHER_PRIORITY;
    arkeon_launcher_thread.next = &arkeon_idle_thread;

    arkeon_idle_thread.state = OS_THREAD_STATE_READY;
    arkeon_idle_thread.id = 1;
    arkeon_idle_thread.priority = OS_THREAD_PRIORITY_MAX + 1u;

    OSi_ThreadInfo.current = &arkeon_launcher_thread;
    OSi_ThreadInfo.list = &arkeon_launcher_thread;
    return OS_GetCurrentThread() == &arkeon_launcher_thread ? 1 : 0;
}

uint64_t Arkeon_Pokeplatinum_OsThreadHostCurrentId(void)
{
    if (OSi_ThreadInfo.current == &arkeon_launcher_thread) {
        return 0;
    }
    if (OSi_ThreadInfo.current == &arkeon_idle_thread) {
        return 1;
    }
    return UINT64_MAX;
}

int Arkeon_Pokeplatinum_PublishOsThreadHostCurrent(
    uint64_t thread_id,
    int previous_waiting,
    int previous_terminated)
{
    OSThread *previous = OSi_ThreadInfo.current;
    OSThread *next;

    if (OSi_ThreadInfo.list != &arkeon_launcher_thread) {
        return 0;
    }

    if (thread_id == 0) {
        next = &arkeon_launcher_thread;
    } else if (thread_id == 1) {
        next = &arkeon_idle_thread;
    } else {
        return 0;
    }

    if (previous == &arkeon_launcher_thread || previous == &arkeon_idle_thread) {
        if (previous_terminated) {
            previous->state = OS_THREAD_STATE_TERMINATED;
        } else if (previous_waiting) {
            previous->state = OS_THREAD_STATE_WAITING;
        } else {
            previous->state = OS_THREAD_STATE_READY;
        }
    }

    next->state = OS_THREAD_STATE_READY;
    OSi_ThreadInfo.current = next;
    return 1;
}

void Arkeon_Pokeplatinum_OsThreadHostState(size_t *values)
{
    values[0] = OS_GetThreadInfo() == &OSi_ThreadInfo;
    values[1] = OS_GetCurrentThread() == &arkeon_launcher_thread;
    values[2] = OSi_ThreadInfo.list == &arkeon_launcher_thread;
    values[3] = arkeon_launcher_thread.state;
    values[4] = arkeon_launcher_thread.id;
    values[5] = arkeon_launcher_thread.priority;
    values[6] = arkeon_launcher_thread.next == &arkeon_idle_thread;
    values[7] = arkeon_idle_thread.state;
    values[8] = arkeon_idle_thread.id;
    values[9] = arkeon_idle_thread.priority;
    values[10] = sizeof(OSThread);
    values[11] = sizeof(OSThreadInfo);
    values[12] = OSi_ThreadInfo.current == &arkeon_launcher_thread;
    values[13] = OSi_ThreadInfo.current == &arkeon_idle_thread;
    values[14] = arkeon_launcher_thread.state == OS_THREAD_STATE_WAITING;
    values[15] = arkeon_idle_thread.state == OS_THREAD_STATE_READY;
}

/*
 * This probe measures the C type seen by native Platinum translation units.
 * It is intentionally not the DS guest wire layout: host pointers are native
 * pointers and may be 64-bit. Rust must keep the two contracts separate.
 */
void Arkeon_Pokeplatinum_OsThreadHostAbiLayout(size_t *values)
{
    values[0] = sizeof(void *);
    values[1] = _Alignof(void *);
    values[2] = sizeof(OSContext);
    values[3] = _Alignof(OSContext);
    values[4] = sizeof(OSThread);
    values[5] = _Alignof(OSThread);
    values[6] = offsetof(OSThread, context);
    values[7] = offsetof(OSThread, state);
    values[8] = offsetof(OSThread, next);
    values[9] = offsetof(OSThread, id);
    values[10] = offsetof(OSThread, priority);
    values[11] = offsetof(OSThread, profiler);
    values[12] = offsetof(OSThread, queue);
    values[13] = offsetof(OSThread, link);
    values[14] = offsetof(OSThread, mutex);
    values[15] = offsetof(OSThread, mutexQueue);
    values[16] = offsetof(OSThread, stackTop);
    values[17] = offsetof(OSThread, stackBottom);
    values[18] = offsetof(OSThread, stackWarningOffset);
    values[19] = offsetof(OSThread, joinQueue);
    values[20] = offsetof(OSThread, specific);
    values[21] = offsetof(OSThread, alarmForSleep);
    values[22] = offsetof(OSThread, destructor);
    values[23] = offsetof(OSThread, userParameter);
    values[24] = offsetof(OSThread, systemErrno);
    values[25] = sizeof(OSThreadInfo);
    values[26] = _Alignof(OSThreadInfo);
    values[27] = offsetof(OSThreadInfo, isNeedRescheduling);
    values[28] = offsetof(OSThreadInfo, irqDepth);
    values[29] = offsetof(OSThreadInfo, current);
    values[30] = offsetof(OSThreadInfo, list);
    values[31] = offsetof(OSThreadInfo, switchCallback);
    values[32] = sizeof(OSThreadQueue);
    values[33] = _Alignof(OSThreadQueue);
    values[34] = sizeof(OSThreadLink);
    values[35] = sizeof(OSMutexQueue);
    values[36] = offsetof(OSContext, cp_context);
    values[37] = sizeof(CPContext);
    values[38] = _Alignof(CPContext);
}
