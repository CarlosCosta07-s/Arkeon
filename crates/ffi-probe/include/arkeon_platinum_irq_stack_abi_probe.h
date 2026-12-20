#ifndef ARKEON_PLATINUM_IRQ_STACK_ABI_PROBE_H
#define ARKEON_PLATINUM_IRQ_STACK_ABI_PROBE_H

#include <stdint.h>

/* NitroSDK symbols exported by the host engine. */
void OS_SetIrqStackChecker(void);
void OS_SetIrqStackWarningOffset(uint32_t offset);
int32_t OS_GetIrqStackStatus(void);

/* C fixture entry points used by the Rust ABI tests. */
int32_t arkeon_irq_stack_probe_initialize(void);
void arkeon_irq_stack_probe_set_warning(uint32_t offset);
int32_t arkeon_irq_stack_probe_status(void);

#endif
