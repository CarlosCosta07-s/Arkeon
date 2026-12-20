#ifndef ARKEON_VRAM_EXCLUSIVE_ABI_PROBE_H
#define ARKEON_VRAM_EXCLUSIVE_ABI_PROBE_H

#include <stdint.h>

/* NitroSDK ARM9 symbols exported by the Arkeon host engine. */
void OSi_InitVramExclusive(void);
int32_t OSi_TryLockVram(uint16_t bank, uint16_t lock_id);
void OSi_UnlockVram(uint16_t bank, uint16_t lock_id);

/* C fixture entry point used by the Rust ABI test. */
int32_t arkeon_vram_exclusive_probe(void);

#endif
