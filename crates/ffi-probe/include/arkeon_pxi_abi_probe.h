#ifndef ARKEON_PXI_ABI_PROBE_H
#define ARKEON_PXI_ABI_PROBE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef void (*ArkeonPxiRecvCallback)(int tag, uint32_t data, int error);

void arkeon_pxi_abi_probe_init(void);
void arkeon_pxi_abi_probe_init_fifo(void);
void arkeon_pxi_abi_probe_set_callback(int tag, ArkeonPxiRecvCallback callback);
int arkeon_pxi_abi_probe_is_callback_ready(int tag, int processor);
int arkeon_pxi_abi_probe_send_word(int tag, uint32_t data, int error);

#ifdef __cplusplus
}
#endif

#endif
