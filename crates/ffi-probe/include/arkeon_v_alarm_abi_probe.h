#ifndef ARKEON_V_ALARM_ABI_PROBE_H
#define ARKEON_V_ALARM_ABI_PROBE_H

#include <stdint.h>

/* NitroSDK ARM9 symbols exported by the Arkeon host engine. */
void OS_InitVAlarm(void);
int32_t OS_IsVAlarmAvailable(void);
uint32_t OS_GetIrqMask(void);
uint32_t OS_SetIrqMask(uint32_t mask);
uint32_t OS_EnableIrqMask(uint32_t mask);
uint32_t OS_DisableIrqMask(uint32_t mask);

#define ARKEON_OS_IE_V_COUNT (1u << 2)

/* C fixture entry point used by the Rust ABI test. */
int32_t arkeon_v_alarm_abi_probe(void);

#endif
