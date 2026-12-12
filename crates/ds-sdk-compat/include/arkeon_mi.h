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

/* Optional host bridge for DS guest addresses used by original Nitro C code.
 * Host pointers are passed through unchanged; only recognized guest ranges are
 * sent to the active session translator. */
typedef void *(*ArkeonDsAddressTranslator)(u32 address, u32 access_size, u32 required_alignment);
ArkeonDsAddressTranslator Arkeon_ExchangeDsAddressTranslator(ArkeonDsAddressTranslator translator);
uint64_t Arkeon_MiAddressTranslationFailureCount(void);

void MI_CpuCopy8(const void *srcp, void *dstp, u32 size);
void func_02082D44(const void *srcp, void *dstp, u32 size);
void sub_02082D44(const void *srcp, void *dstp, u32 size);
void MI_CpuCopy16(const void *src, void *dst, u32 size);
void MI_CpuCopy32(const void *src, void *dst, u32 size);
u32 MI_GetUncompressedSize(const void *srcp);
void MI_UncompressLZ8(const void *srcp, void *destp);
uint64_t Arkeon_MiDecompressionFailureCount(void);
void MI_CpuCopyFast(const void *src, void *dst, u32 size);

void MIi_CpuClear16(u16 data, void *dst, u32 size);
void MIi_CpuCopy16(const void *src, void *dst, u32 size);
void MIi_CpuClear32(u32 data, void *dst, u32 size);
void MIi_CpuCopy32(const void *src, void *dst, u32 size);
void MIi_CpuClearFast(u32 data, void *dst, u32 size);
void MIi_CpuCopyFast(const void *src, void *dst, u32 size);

void func_02082A60(const void *src, void *dst, u32 size);
void func_02082A7C(u32 data, void *dst, u32 size);
void MI_CpuFill8(void *dstp, u8 data, u32 size);
void MI_CpuFill16(void *dst, u16 data, u32 size);
void MI_CpuClear16(void *dst, u32 size);
void MI_CpuFillFast(void *dst, u32 data, u32 size);
void MI_CpuClearFast(void *dst, u32 size);
void func_02082BCC(void *dstp, u8 data, u32 size);
void MI_CpuClear8(void *dst, u32 size);
void MI_CpuFill32(void *dst, u32 value, u32 size);
void MI_CpuClear32(void *dst, u32 size);

#ifdef __cplusplus
}
#endif

#endif
