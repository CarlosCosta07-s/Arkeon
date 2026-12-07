#include <stdint.h>

#include "arkeon_ds_address_abi_probe.h"

int32_t arkeon_gx_vram_probe_lcdc_write(uint32_t address, uint32_t value)
{
    GX_SetBankForLCDC(0x01FF);

    uint32_t *slot = (uint32_t *)Arkeon_DsPtr(
        address,
        (uint32_t)sizeof(*slot),
        (uint32_t)_Alignof(uint32_t)
    );
    if (slot == 0) {
        return -1;
    }

    *slot = value;
    return GX_DisableBankForLCDC() == 0x01FF ? 0 : 1;
}

int32_t arkeon_ds_address_probe_write_u32(uint32_t address, uint32_t value)
{
    uint32_t *slot = (uint32_t *)Arkeon_DsPtr(
        address,
        (uint32_t)sizeof(*slot),
        (uint32_t)_Alignof(uint32_t)
    );

    if (slot == 0) {
        return -1;
    }

    *slot = value;
    return *slot == value ? 0 : 1;
}
