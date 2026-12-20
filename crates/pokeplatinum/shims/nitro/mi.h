#ifndef ARKEON_POKEPLATINUM_NITRO_MI_H
#define ARKEON_POKEPLATINUM_NITRO_MI_H

#include <nitro/types.h>

#include <string.h>

/* Host-compatible NitroSDK MI primitives required by original save initializers. */
static inline void MI_CpuClear8(void *destination, u32 size)
{
    memset(destination, 0, size);
}

static inline void MI_CpuFill16(void *destination, u16 value, u32 size)
{
    u8 *bytes = (u8 *)destination;
    u8 low = (u8)(value & 0xFF);
    u8 high = (u8)(value >> 8);
    u32 offset;

    for (offset = 0; offset + 1 < size; offset += 2) {
        bytes[offset] = low;
        bytes[offset + 1] = high;
    }

    if ((size & 1) != 0) {
        bytes[size - 1] = low;
    }
}

void MI_Init(void);
void MI_StopDma(u32 dma_no);
void MI_WaitDma(u32 dma_no);
void MI_CpuCopy8(const void *source, void *destination, u32 size);
void MI_CpuCopy16(const void *source, void *destination, u32 size);
void MI_CpuCopy32(const void *source, void *destination, u32 size);
void MI_CpuClearFast(void *destination, u32 size);
void MI_CpuFillFast(void *destination, u32 value, u32 size);
u32 MI_GetUncompressedSize(const void *source);
void MI_UncompressLZ8(const void *source, void *destination);

#endif
