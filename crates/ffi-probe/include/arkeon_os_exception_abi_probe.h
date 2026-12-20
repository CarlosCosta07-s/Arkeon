#ifndef ARKEON_OS_EXCEPTION_ABI_PROBE_H
#define ARKEON_OS_EXCEPTION_ABI_PROBE_H

#include <stdint.h>

int32_t arkeon_os_exception_abi_probe_init(void);
int32_t arkeon_os_exception_abi_probe_register_user_handler(void);

#endif
