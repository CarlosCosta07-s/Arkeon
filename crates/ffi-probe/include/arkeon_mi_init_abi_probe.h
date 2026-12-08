#ifndef ARKEON_MI_INIT_ABI_PROBE_H
#define ARKEON_MI_INIT_ABI_PROBE_H

#include <stdint.h>

/* NitroSDK MI service symbols exported by the Arkeon host engine. */
void MI_Init(void);
void MI_SetWramBank(int32_t mode);
int32_t MI_GetWramBank(void);

/* C fixture entry point used by the Rust ABI test. */
int32_t arkeon_mi_init_abi_probe_run(void);

#endif
