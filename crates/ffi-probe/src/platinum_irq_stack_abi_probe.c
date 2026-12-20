#include "arkeon_platinum_irq_stack_abi_probe.h"

int32_t arkeon_irq_stack_probe_initialize(void)
{
    OS_SetIrqStackChecker();
    return OS_GetIrqStackStatus();
}

void arkeon_irq_stack_probe_set_warning(uint32_t offset)
{
    OS_SetIrqStackWarningOffset(offset);
}

int32_t arkeon_irq_stack_probe_status(void)
{
    return OS_GetIrqStackStatus();
}
