#ifndef ARKEON_DS_ADDRESS_ABI_PROBE_H
#define ARKEON_DS_ADDRESS_ABI_PROBE_H

#include <stdint.h>

void *Arkeon_DsPtr(uint32_t address, uint32_t access_size, uint32_t required_alignment);
void GX_SetBankForLCDC(int lcdc);
uint32_t GX_DisableBankForLCDC(void);
int32_t arkeon_gx_vram_probe_lcdc_write(uint32_t address, uint32_t value);
int32_t arkeon_ds_address_probe_write_u32(uint32_t address, uint32_t value);

#endif
