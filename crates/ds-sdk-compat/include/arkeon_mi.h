/*
 * Arkeon: declarações host das primitivas de memória MI usadas por Platinum.
 * As implementações estão em mi_memory.c; ver LICENSES/EIDOS-MIT.txt.
 */
#ifndef ARKEON_MI_H
#define ARKEON_MI_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef uint8_t u8;
typedef uint16_t u16;
typedef uint32_t u32;

void MI_CpuCopy8(const void *srcp, void *dstp, u32 size);
void func_02082D44(const void *srcp, void *dstp, u32 size);
void sub_02082D44(const void *srcp, void *dstp, u32 size);
void MI_CpuCopy16(const void *src, void *dst, u32 size);
void MI_CpuCopy32(const void *src, void *dst, u32 size);
void MI_CpuFill8(void *dstp, u8 data, u32 size);
void func_02082BCC(void *dstp, u8 data, u32 size);
void MI_CpuClear8(void *dst, u32 size);
void MI_CpuFill32(void *dst, u32 value, u32 size);
void MI_CpuClear32(void *dst, u32 size);

#ifdef __cplusplus
}
#endif

#endif
