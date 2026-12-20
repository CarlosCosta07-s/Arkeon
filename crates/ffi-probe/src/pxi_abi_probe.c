#include "arkeon_pxi_abi_probe.h"

extern void PXI_Init(void);
extern void PXI_InitFifo(void);
extern void PXI_SetFifoRecvCallback(int fifotag, ArkeonPxiRecvCallback callback);
extern int PXI_IsCallbackReady(int fifotag, int processor);
extern int PXI_SendWordByFifo(int fifotag, uint32_t data, int error);

void arkeon_pxi_abi_probe_init(void) {
    PXI_Init();
}

void arkeon_pxi_abi_probe_init_fifo(void) {
    PXI_InitFifo();
}

void arkeon_pxi_abi_probe_set_callback(int tag, ArkeonPxiRecvCallback callback) {
    PXI_SetFifoRecvCallback(tag, callback);
}

int arkeon_pxi_abi_probe_is_callback_ready(int tag, int processor) {
    return PXI_IsCallbackReady(tag, processor);
}

int arkeon_pxi_abi_probe_send_word(int tag, uint32_t data, int error) {
    return PXI_SendWordByFifo(tag, data, error);
}
