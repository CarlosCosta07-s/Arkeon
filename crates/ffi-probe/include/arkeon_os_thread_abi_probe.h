#ifndef ARKEON_OS_THREAD_ABI_PROBE_H
#define ARKEON_OS_THREAD_ABI_PROBE_H

#include <stdint.h>

/* NitroSDK ARM9 thread initialization symbols exported by the host engine. */
void OS_InitThread(void);
int32_t OS_IsThreadAvailable(void);

/* C fixture entry point used by the Rust ABI test. */
int32_t arkeon_os_thread_abi_probe(void);

#endif
