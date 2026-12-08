#ifndef ARKEON_MI_INIT_ABI_PROBE_H
#define ARKEON_MI_INIT_ABI_PROBE_H

/* NitroSDK symbol exported by the Arkeon host engine. */
void MI_Init(void);

/* C fixture entry point used by the Rust ABI test. */
void arkeon_mi_init_abi_probe_run(void);

#endif
