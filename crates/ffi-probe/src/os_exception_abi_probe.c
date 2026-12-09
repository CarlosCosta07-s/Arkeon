#include "arkeon_os_exception_abi_probe.h"

#include <stdint.h>

/* NitroSDK ABI: void (*)(u32, void *). */
typedef void (*OSExceptionHandler)(uint32_t exception_info, void *argument);

extern void OS_InitException(void);
extern void OS_SetUserExceptionHandler(OSExceptionHandler handler, void *argument);
extern void OS_EnableUserExceptionHandlerOnDebugger(void);

static void arkeon_probe_exception_handler(uint32_t exception_info, void *argument)
{
    (void)exception_info;
    (void)argument;
}

/* Register a handler first, then verify OS_InitException clears it. */
int32_t arkeon_os_exception_abi_probe_init(void)
{
    OS_SetUserExceptionHandler(
        arkeon_probe_exception_handler,
        (void *)(uintptr_t)0x1234u
    );
    OS_InitException();
    return 0;
}

/* Re-register and request the debugger hook through the C ABI. */
int32_t arkeon_os_exception_abi_probe_register_user_handler(void)
{
    OS_SetUserExceptionHandler(
        arkeon_probe_exception_handler,
        (void *)(uintptr_t)0x5678u
    );
    OS_EnableUserExceptionHandlerOnDebugger();
    return 0;
}
