#ifndef ARKEON_OS_THREAD_ABI_PROBE_H
#define ARKEON_OS_THREAD_ABI_PROBE_H

#include <stddef.h>
#include <stdint.h>

/* NitroSDK ARM9 thread initialization symbols exported by the host engine. */
void OS_InitThread(void);
int32_t OS_IsThreadAvailable(void);
void OS_InitTick(void);
int32_t OS_IsTickAvailable(void);
void OS_InitAlarm(void);
int32_t OS_IsAlarmAvailable(void);
void OS_Sleep(uint32_t milliseconds);

/* C fixture entry point used by the Rust ABI test. */
int32_t arkeon_os_thread_abi_probe(void);
int32_t arkeon_os_thread_sleep_abi_probe(uint32_t milliseconds);

/* Returns 56 sizeof/alignof/offsetof values for Nitro v4 ARM9 thread wire types. */
void arkeon_os_thread_wire_layout(size_t *values);

#endif
