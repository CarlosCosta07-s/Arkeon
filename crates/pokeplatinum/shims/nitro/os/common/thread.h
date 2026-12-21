#ifndef ARKEON_NITRO_OS_COMMON_THREAD_HOST_H
#define ARKEON_NITRO_OS_COMMON_THREAD_HOST_H

#include <stddef.h>
#include <nitro/types.h>
#include <nitro/os/common/context.h>

#ifdef __cplusplus
extern "C" {
#endif

/*
 * Host-native declarations adapted from NitroSDK v4.2
 * (ntrtwl/NitroSDK eaae40f199c0a8827947afbc33227b6ba2f9d45c).
 *
 * Pointer members are native process pointers by design. They must never be
 * serialized into the 32-bit DS guest wire structures.
 */
#define OS_THREAD_LAUNCHER_PRIORITY 16
#define OS_THREAD_PRIORITY_MIN 0
#define OS_THREAD_PRIORITY_MAX 31
#define OS_THREAD_SPECIFIC_MAX 3

typedef struct _OSThread OSThread;
typedef struct _OSThreadQueue OSThreadQueue;
typedef struct _OSThreadLink OSThreadLink;
typedef struct _OSMutexQueue OSMutexQueue;
typedef struct OSMutex OSMutex;
typedef struct OSiAlarm OSAlarm;

struct _OSThreadQueue {
    OSThread *head;
    OSThread *tail;
};

struct _OSThreadLink {
    OSThread *prev;
    OSThread *next;
};

struct _OSMutexQueue {
    OSMutex *head;
    OSMutex *tail;
};

typedef enum {
    OS_THREAD_STATE_WAITING = 0,
    OS_THREAD_STATE_READY = 1,
    OS_THREAD_STATE_TERMINATED = 2
} OSThreadState;

typedef void (*OSThreadDestructor)(void *);
typedef void (*OSSwitchThreadCallback)(OSThread *, OSThread *);

struct _OSThread {
    OSContext context;
    OSThreadState state;
    OSThread *next;
    u32 id;
    u32 priority;
    void *profiler;
    OSThreadQueue *queue;
    OSThreadLink link;
    OSMutex *mutex;
    OSMutexQueue mutexQueue;
    u32 stackTop;
    u32 stackBottom;
    u32 stackWarningOffset;
    OSThreadQueue joinQueue;
    void *specific[OS_THREAD_SPECIFIC_MAX];
    OSAlarm *alarmForSleep;
    OSThreadDestructor destructor;
    void *userParameter;
    int systemErrno;
};

typedef struct OSThreadInfo {
    u16 isNeedRescheduling;
    u16 irqDepth;
    OSThread *current;
    OSThread *list;
    void *switchCallback;
} OSThreadInfo;

/* NitroSDK thread globals and read-only accessors used by Platinum C. */
extern OSThreadInfo OSi_ThreadInfo;

static inline OSThreadInfo *OS_GetThreadInfo(void)
{
    return &OSi_ThreadInfo;
}

static inline OSThread *OS_GetCurrentThread(void)
{
    return OS_GetThreadInfo()->current;
}

static inline void OS_InitThreadQueue(OSThreadQueue *queue)
{
    queue->head = NULL;
    queue->tail = NULL;
}

#ifdef __cplusplus
}
#endif

#endif
