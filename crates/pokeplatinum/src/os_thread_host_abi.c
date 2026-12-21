#include <stddef.h>
#include <stdint.h>

#include <nitro/os/common/thread.h>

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
