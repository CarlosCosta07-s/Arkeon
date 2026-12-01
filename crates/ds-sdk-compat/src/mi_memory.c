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
#include <string.h>

#include "arkeon_mi.h"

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
        memcpy(dst, src, bytes);
    }
}

void MI_CpuCopy32(const void *src, void *dst, u32 size)
{
    size_t bytes = (size_t)size & ~(size_t)3;
    if (bytes != 0) {
        memcpy(dst, src, bytes);
    }
}

void MI_CpuFill8(void *dstp, u8 data, u32 size)
{
    if (size != 0) {
        memset(dstp, (int)data, (size_t)size);
    }
}

void func_02082BCC(void *dstp, u8 data, u32 size)
{
    MI_CpuFill8(dstp, data, size);
}

void MI_CpuClear8(void *dst, u32 size)
{
    if (size != 0) {
        memset(dst, 0, (size_t)size);
    }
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
    u8 *bytes = (u8 *)dst;
    u32 offset;

    for (offset = 0; size - offset >= 4u; offset += 4u) {
        write_u32_le(bytes + offset, value);
    }
}

void MI_CpuClear32(void *dst, u32 size)
{
    MI_CpuFill32(dst, 0, size);
}
