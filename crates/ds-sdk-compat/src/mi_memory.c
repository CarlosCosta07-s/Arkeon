/*
 * Selected memory routines derived from Project-Holon/eidos:
 *   sdk/asm/MI_CpuCopy8.c
 *   sdk/asm/MI_CpuFill8.c
 *   sdk/mi.c
 *
 * Copyright (c) 2026 Oukil Ilias. Used under the MIT License.
 * Full notice: LICENSES/EIDOS-MIT.txt
 *
 * Arkeon adaptation:
 *   - combined the selected routines in one translation unit;
 *   - replaced Eidos' bw_wr32 helper with an explicit little-endian store;
 *   - retained the exported SDK symbol names for future C game units.
 *
 * This file contains generic memory compatibility functions only. It does
 * not contain Pokémon Black/White gameplay code, assets, or ARM7 services.
 */

#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#if defined(_MSC_VER)
#include <intrin.h>
#else
#include <stdatomic.h>
#endif
#include <string.h>

#include "arkeon_mi.h"


/*
 * Arkeon host adaptation: original Platinum MI routines sometimes receive a
 * 32-bit DS guest address cast as a pointer. Those values must be translated
 * through the currently bound GuestMemorySession before this generic engine
 * touches memory. Native host pointers remain unchanged.
 */
#if defined(_MSC_VER)
#define ARKEON_THREAD_LOCAL __declspec(thread)
#else
#define ARKEON_THREAD_LOCAL _Thread_local
#endif

static ARKEON_THREAD_LOCAL ArkeonDsAddressTranslator g_ds_address_translator;
static ARKEON_THREAD_LOCAL uint64_t g_mi_address_translation_failures;

ArkeonDsAddressTranslator Arkeon_ExchangeDsAddressTranslator(
    ArkeonDsAddressTranslator translator
)
{
    ArkeonDsAddressTranslator previous = g_ds_address_translator;
    g_ds_address_translator = translator;
    return previous;
}

uint64_t Arkeon_MiAddressTranslationFailureCount(void)
{
    return g_mi_address_translation_failures;
}

static int is_guest_address_range(u32 address, u32 size)
{
    uint64_t end = (uint64_t)address + (uint64_t)size;

    /* ARM9/ARM7 RAM, shared WRAM, MMIO, palette/OAM and VRAM windows. */
    return address >= 0x02000000u
        && address < 0x08000000u
        && end <= 0x08000000ull;
}

static void *resolve_mi_pointer(
    const void *pointer,
    u32 size,
    u32 required_alignment
)
{
    uintptr_t raw = (uintptr_t)pointer;
    void *resolved;

    if (pointer == NULL || size == 0u || raw > UINT32_MAX
        || !is_guest_address_range((u32)raw, size)) {
        return (void *)pointer;
    }

    if (g_ds_address_translator == NULL) {
        g_mi_address_translation_failures++;
        return NULL;
    }

    resolved = g_ds_address_translator((u32)raw, size, required_alignment);
    if (resolved == NULL) {
        g_mi_address_translation_failures++;
    }
    return resolved;
}

static void copy_unit(const u8 *source, u8 *destination, u32 width)
{
    u8 temporary[4];
    u32 index;

    for (index = 0; index < width; index++) {
        temporary[index] = source[index];
    }
    for (index = 0; index < width; index++) {
        destination[index] = temporary[index];
    }
}

void MI_CpuCopy8(const void *srcp, void *dstp, u32 size)
{
    const u8 *source = (const u8 *)srcp;
    u8 *destination = (u8 *)dstp;
    u32 remaining = size;
    u32 chunk;

    if (remaining == 0) {
        return;
    }
    source = (const u8 *)resolve_mi_pointer(source, size, 1u);
    destination = (u8 *)resolve_mi_pointer(destination, size, 1u);
    if (source == NULL || destination == NULL) {
        return;
    }
    if (((uintptr_t)destination & 1u) != 0) {
        destination[0] = source[0];
        source++;
        destination++;
        if (--remaining == 0) {
            return;
        }
    }

    if ((((uintptr_t)source ^ (uintptr_t)destination) & 1u) != 0) {
        u8 carry = source[0];

        source++;
        while (remaining >= 2) {
            u8 low = source[0];
            u8 high = (remaining > 2) ? source[1] : 0;

            destination[0] = carry;
            destination[1] = low;
            carry = high;
            source += 2;
            destination += 2;
            remaining -= 2;
        }
        if ((remaining & 1u) != 0) {
            destination[0] = carry;
        }
        return;
    }

    if ((((uintptr_t)source ^ (uintptr_t)destination) & 2u) != 0) {
        chunk = remaining & ~1u;
        remaining -= chunk;
        for (; chunk != 0; chunk -= 2) {
            copy_unit(source, destination, 2);
            source += 2;
            destination += 2;
        }
    } else if (remaining >= 2) {
        if (((uintptr_t)destination & 2u) != 0) {
            copy_unit(source, destination, 2);
            source += 2;
            destination += 2;
            remaining -= 2;
            if (remaining == 0) {
                return;
            }
        }
        chunk = remaining & ~3u;
        remaining -= chunk;
        for (; chunk != 0; chunk -= 4) {
            copy_unit(source, destination, 4);
            source += 4;
            destination += 4;
        }
        if ((remaining & 2u) != 0) {
            copy_unit(source, destination, 2);
            source += 2;
            destination += 2;
        }
    }

    if ((remaining & 1u) != 0) {
        destination[0] = source[0];
    }
}

void func_02082D44(const void *srcp, void *dstp, u32 size)
{
    MI_CpuCopy8(srcp, dstp, size);
}

void sub_02082D44(const void *srcp, void *dstp, u32 size)
{
    MI_CpuCopy8(srcp, dstp, size);
}

void MI_CpuCopy16(const void *src, void *dst, u32 size)
{
    size_t bytes = (size_t)size & ~(size_t)1;
    if (bytes != 0) {
        src = resolve_mi_pointer(src, (u32)bytes, 2u);
        dst = resolve_mi_pointer(dst, (u32)bytes, 2u);
        if (src != NULL && dst != NULL) {
            memcpy(dst, src, bytes);
        }
    }
}

void MI_CpuCopy32(const void *src, void *dst, u32 size)
{
    size_t bytes = (size_t)size & ~(size_t)3;
    if (bytes != 0) {
        src = resolve_mi_pointer(src, (u32)bytes, 4u);
        dst = resolve_mi_pointer(dst, (u32)bytes, 4u);
        if (src != NULL && dst != NULL) {
            memcpy(dst, src, bytes);
        }
    }
}

void MI_CpuFill8(void *dstp, u8 data, u32 size)
{
    if (size != 0) {
        dstp = resolve_mi_pointer(dstp, size, 1u);
        if (dstp != NULL) {
            memset(dstp, (int)data, (size_t)size);
        }
    }
}

void func_02082BCC(void *dstp, u8 data, u32 size)
{
    MI_CpuFill8(dstp, data, size);
}

void MI_CpuClear8(void *dst, u32 size)
{
    if (size != 0) {
        dst = resolve_mi_pointer(dst, size, 1u);
        if (dst != NULL) {
            memset(dst, 0, (size_t)size);
        }
    }
}

static u16 read_u16_le(const u8 *source)
{
    return (u16)((u16)source[0] | ((u16)source[1] << 8));
}

static void write_u16_le(u8 *destination, u16 value)
{
    destination[0] = (u8)value;
    destination[1] = (u8)(value >> 8);
}

static u32 read_u32_le(const u8 *source)
{
    return (u32)source[0] | ((u32)source[1] << 8)
         | ((u32)source[2] << 16) | ((u32)source[3] << 24);
}

#if defined(_MSC_VER)
static volatile long long g_mi_decompression_failures;

static void record_mi_decompression_failure(void)
{
    (void)_InterlockedIncrement64(&g_mi_decompression_failures);
}

static uint64_t read_mi_decompression_failures(void)
{
    return (uint64_t)_InterlockedCompareExchange64(&g_mi_decompression_failures, 0, 0);
}
#else
static _Atomic uint64_t g_mi_decompression_failures;

static void record_mi_decompression_failure(void)
{
    (void)atomic_fetch_add_explicit(&g_mi_decompression_failures, 1u, memory_order_relaxed);
}

static uint64_t read_mi_decompression_failures(void)
{
    return atomic_load_explicit(&g_mi_decompression_failures, memory_order_relaxed);
}
#endif

uint64_t Arkeon_MiDecompressionFailureCount(void)
{
    return read_mi_decompression_failures();
}

static int read_mi_stream_byte(
    const void *source,
    u32 offset,
    u8 *value
)
{
    uintptr_t raw = (uintptr_t)source;
    const void *address;
    const u8 *resolved;

    if (source == NULL || raw > UINTPTR_MAX - (uintptr_t)offset) {
        return 0;
    }
    address = (const void *)(raw + (uintptr_t)offset);
    resolved = (const u8 *)resolve_mi_pointer(address, 1u, 1u);
    if (resolved == NULL) {
        return 0;
    }
    *value = resolved[0];
    return 1;
}

u32 MI_GetUncompressedSize(const void *srcp)
{
    const u8 *header;

    header = (const u8 *)resolve_mi_pointer(srcp, 4u, 1u);
    if (header == NULL) {
        return 0;
    }
    return read_u32_le(header) >> 8;
}

/*
 * Bounded Nintendo DS LZ77/LZ10 decompressor.
 *
 * The Nitro ABI has no compressed-size argument, so the implementation reads
 * the 24-bit output length from the format header and caps the maximum input
 * consumption at the literal-only LZ10 upper bound. Every guest byte is
 * resolved separately through the active session. Output is staged first so
 * malformed/truncated streams never leave a partially written destination.
 */
void MI_UncompressLZ8(const void *srcp, void *destp)
{
    enum { MAX_MI_LZ8_OUTPUT = 8 * 1024 * 1024 };
    const u8 *header;
    u32 output_size;
    u32 input_limit;
    u32 input_offset = 4u;
    u32 output_offset = 0u;
    u8 *staging;

    header = (const u8 *)resolve_mi_pointer(srcp, 4u, 1u);
    if (header == NULL || header[0] != 0x10u || destp == NULL) {
        record_mi_decompression_failure();
        return;
    }

    output_size = read_u32_le(header) >> 8;
    if (output_size == 0u || output_size > MAX_MI_LZ8_OUTPUT) {
        record_mi_decompression_failure();
        return;
    }

    input_limit = 4u + output_size + ((output_size + 7u) / 8u);
    staging = (u8 *)malloc((size_t)output_size);
    if (staging == NULL) {
        record_mi_decompression_failure();
        return;
    }

    while (output_offset < output_size) {
        u8 flags;
        int bit;

        if (input_offset >= input_limit
            || !read_mi_stream_byte(srcp, input_offset++, &flags)) {
            free(staging);
            record_mi_decompression_failure();
            return;
        }

        for (bit = 7; bit >= 0 && output_offset < output_size; bit--) {
            if ((flags & (u8)(1u << bit)) == 0u) {
                u8 literal;

                if (input_offset >= input_limit
                    || !read_mi_stream_byte(srcp, input_offset++, &literal)) {
                    free(staging);
                    record_mi_decompression_failure();
                    return;
                }
                staging[output_offset++] = literal;
            } else {
                u8 first;
                u8 second;
                u32 length;
                u32 displacement;
                u32 index;

                if (input_offset + 2u > input_limit
                    || !read_mi_stream_byte(srcp, input_offset++, &first)
                    || !read_mi_stream_byte(srcp, input_offset++, &second)) {
                    free(staging);
                    record_mi_decompression_failure();
                    return;
                }

                length = (u32)(first >> 4) + 3u;
                displacement = (((u32)first & 0x0Fu) << 8) | (u32)second;
                displacement += 1u;

                if (displacement > output_offset
                    || length > output_size - output_offset) {
                    free(staging);
                    record_mi_decompression_failure();
                    return;
                }

                for (index = 0; index < length; index++) {
                    staging[output_offset] = staging[output_offset - displacement];
                    output_offset++;
                }
            }
        }
    }

    destp = resolve_mi_pointer(destp, output_size, 1u);
    if (destp == NULL) {
        free(staging);
        record_mi_decompression_failure();
        return;
    }

    memcpy(destp, staging, (size_t)output_size);
    free(staging);
}


static void write_u32_le(u8 *destination, u32 value)
{
    destination[0] = (u8)value;
    destination[1] = (u8)(value >> 8);
    destination[2] = (u8)(value >> 16);
    destination[3] = (u8)(value >> 24);
}

void MI_CpuFill32(void *dst, u32 value, u32 size)
{
    u8 *bytes;
    u32 offset;

    if (size == 0u) {
        return;
    }
    dst = resolve_mi_pointer(dst, size & ~(u32)3u, 4u);
    if (dst == NULL) {
        return;
    }
    bytes = (u8 *)dst;
    for (offset = 0; size - offset >= 4u; offset += 4u) {
        write_u32_le(bytes + offset, value);
    }
}

void MI_CpuClear32(void *dst, u32 size)
{
    MI_CpuFill32(dst, 0, size);
}


/*
 * Additional NitroSDK MIi primitives derived from Project-Holon/eidos:
 *   sdk/asm/MIi_CpuClear16.c
 *   sdk/asm/MIi_CpuCopy16.c
 *   sdk/asm/MIi_CpuClear32.c
 *   sdk/asm/MIi_CpuCopy32.c
 *
 * Copyright (c) 2026 Oukil Ilias. Used under the MIT License.
 * Full notice: LICENSES/EIDOS-MIT.txt
 *
 * The routines below preserve the DS SDK's forward, unit-at-a-time behavior.
 * The little-endian helpers above replace Eidos' bw_rd16/bw_wr16 and bw_rd32/bw_wr32 port helpers.
 */

void MIi_CpuClear16(u16 data, void *destp, u32 size)
{
    u8 *destination = (u8 *)destp;
    uint64_t offset;

    if ((size & 0x80000000u) != 0u || size == 0u) {
        return;
    }
    destp = resolve_mi_pointer(destp, size & ~(u32)1u, 2u);
    if (destp == NULL) {
        return;
    }
    destination = (u8 *)destp;
    for (offset = 0; offset < (uint64_t)size; offset += 2u) {
        write_u16_le(destination + (size_t)offset, data);
    }
}

void MIi_CpuCopy16(const void *srcp, void *destp, u32 size)
{
    const u8 *source = (const u8 *)srcp;
    u8 *destination = (u8 *)destp;
    uint64_t offset;

    if ((size & 0x80000000u) != 0u || size == 0u) {
        return;
    }
    srcp = resolve_mi_pointer(srcp, size & ~(u32)1u, 2u);
    destp = resolve_mi_pointer(destp, size & ~(u32)1u, 2u);
    if (srcp == NULL || destp == NULL) {
        return;
    }
    source = (const u8 *)srcp;
    destination = (u8 *)destp;
    for (offset = 0; offset < (uint64_t)size; offset += 2u) {
        u16 value = read_u16_le(source + (size_t)offset);
        write_u16_le(destination + (size_t)offset, value);
    }
}

void MIi_CpuClear32(u32 data, void *destp, u32 size)
{
    u8 *destination = (u8 *)destp;
    uint64_t offset;

    if ((size & 0x80000000u) != 0u || size == 0u) {
        return;
    }
    destp = resolve_mi_pointer(destp, size & ~(u32)3u, 4u);
    if (destp == NULL) {
        return;
    }
    destination = (u8 *)destp;
    for (offset = 0; offset < (uint64_t)size; offset += 4u) {
        write_u32_le(destination + (size_t)offset, data);
    }
}

void MIi_CpuCopy32(const void *srcp, void *destp, u32 size)
{
    const u8 *source = (const u8 *)srcp;
    u8 *destination = (u8 *)destp;
    uint64_t offset;

    if ((size & 0x80000000u) != 0u || size == 0u) {
        return;
    }
    srcp = resolve_mi_pointer(srcp, size & ~(u32)3u, 4u);
    destp = resolve_mi_pointer(destp, size & ~(u32)3u, 4u);
    if (srcp == NULL || destp == NULL) {
        return;
    }
    source = (const u8 *)srcp;
    destination = (u8 *)destp;
    for (offset = 0; offset < (uint64_t)size; offset += 4u) {
        u32 value = read_u32_le(source + (size_t)offset);
        write_u32_le(destination + (size_t)offset, value);
    }
}

void func_02082A60(const void *srcp, void *destp, u32 size)
{
    MIi_CpuCopy16(srcp, destp, size);
}

void func_02082A7C(u32 data, void *destp, u32 size)
{
    MIi_CpuClear32(data, destp, size);
}

/*
 * Independently implemented fast variants. The public SDK contract requires
 * four-byte alignment and a transfer size divisible by four. Large chunks
 * are processed in 32-byte batches; the remainder uses complete words.
 */

void MIi_CpuClearFast(u32 data, void *destp, u32 size)
{
    u8 *destination = (u8 *)destp;
    uint64_t offset = 0;

    if ((size & 0x80000000u) != 0u || size == 0u) {
        return;
    }
    destp = resolve_mi_pointer(destp, size & ~(u32)3u, 4u);
    if (destp == NULL) {
        return;
    }
    destination = (u8 *)destp;
    while (offset + 32u <= (uint64_t)size) {
        u32 index;
        for (index = 0; index < 8u; index++) {
            write_u32_le(destination + (size_t)offset + (size_t)index * 4u, data);
        }
        offset += 32u;
    }
    while (offset < (uint64_t)size) {
        write_u32_le(destination + (size_t)offset, data);
        offset += 4u;
    }
}

void MIi_CpuCopyFast(const void *srcp, void *destp, u32 size)
{
    const u8 *source = (const u8 *)srcp;
    u8 *destination = (u8 *)destp;
    uint64_t offset = 0;

    if ((size & 0x80000000u) != 0u || size == 0u) {
        return;
    }
    srcp = resolve_mi_pointer(srcp, size & ~(u32)3u, 4u);
    destp = resolve_mi_pointer(destp, size & ~(u32)3u, 4u);
    if (srcp == NULL || destp == NULL) {
        return;
    }
    source = (const u8 *)srcp;
    destination = (u8 *)destp;
    while (offset + 32u <= (uint64_t)size) {
        u32 words[8];
        u32 index;

        for (index = 0; index < 8u; index++) {
            words[index] = read_u32_le(source + (size_t)offset + (size_t)index * 4u);
        }
        for (index = 0; index < 8u; index++) {
            write_u32_le(destination + (size_t)offset + (size_t)index * 4u, words[index]);
        }
        offset += 32u;
    }
    while (offset < (uint64_t)size) {
        u32 value = read_u32_le(source + (size_t)offset);
        write_u32_le(destination + (size_t)offset, value);
        offset += 4u;
    }
}

/* Public wrappers mirror the SDK's inline MI interface. */

void MI_CpuFill16(void *dest, u16 data, u32 size)
{
    MIi_CpuClear16(data, dest, size);
}

void MI_CpuClear16(void *dest, u32 size)
{
    MIi_CpuClear16(0, dest, size);
}

void MI_CpuFillFast(void *dest, u32 data, u32 size)
{
    MIi_CpuClearFast(data, dest, size);
}

void MI_CpuClearFast(void *dest, u32 size)
{
    MIi_CpuClearFast(0, dest, size);
}

void MI_CpuCopyFast(const void *src, void *dest, u32 size)
{
    MIi_CpuCopyFast(src, dest, size);
}
