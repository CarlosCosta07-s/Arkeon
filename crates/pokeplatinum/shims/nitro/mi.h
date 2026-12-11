#ifndef ARKEON_POKEPLATINUM_NITRO_MI_H
#define ARKEON_POKEPLATINUM_NITRO_MI_H

#include <nitro/types.h>

void MI_Init(void);
void MI_CpuClear8(void *destination, u32 size);
void MI_StopDma(u32 dma_no);
void MI_WaitDma(u32 dma_no);
void MI_CpuClearFast(void *destination, u32 size);
void MI_CpuFillFast(void *destination, u32 value, u32 size);

#endif
