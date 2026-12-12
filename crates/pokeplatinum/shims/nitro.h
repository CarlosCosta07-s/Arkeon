#ifndef ARKEON_POKEPLATINUM_NITRO_SHIM_H
#define ARKEON_POKEPLATINUM_NITRO_SHIM_H

/*
 * Minimal host contract for the audited Platinum units.
 * This is not a replacement implementation of the NitroSDK.
 */
#include <stdint.h>
#include <stdlib.h>
#include <nitro/types.h>
#include <nitro/hw/ARM9/mmap_global.h>
#include <arkeon/ds_address.h>

#include <nitro/gx.h>
#include <nitro/gx/g3.h>
#include <nitro/os.h>
#include <nitro/mi.h>
#include <nitro/card.h>
#include <nitro/ctrdg.h>
#include <nitro/pm.h>
#include <nitro/math.h>
#include <nitro/fx/fx_trig.h>
#include <nitro/fx/fx_vec.h>
#include <nnsys.h>
#include <nitro/pad/common/pad.h>

/*
 * The pinned NitroSDK uses the integer null-pointer constant in C APIs where
 * legacy call sites also pass NULL to integer sentinel parameters. The host
 * libc's ((void *)0) spelling is not compatible with those original calls.
 */
#ifdef NULL
#undef NULL
#endif
#define NULL 0

#ifndef MATH_MAX
#define MATH_MAX(value_a, value_b) ((value_a) > (value_b) ? (value_a) : (value_b))
#endif

/* Nitro cache primitive used by the original title-screen renderer. */
void DC_FlushAll(void);
#ifndef MATH_MIN
#define MATH_MIN(value_a, value_b) ((value_a) < (value_b) ? (value_a) : (value_b))
#endif
#ifndef NELEMS
#define NELEMS(array) (sizeof(array) / sizeof((array)[0]))
#endif

#ifndef TRUE
#define TRUE 1
#endif
#ifndef FALSE
#define FALSE 0
#endif

/* Nitro alignment helper used by data-only upstream structure headers. */
#ifndef ALIGN_4
#if defined(_MSC_VER)
#define ALIGN_4 __declspec(align(4))
#else
#define ALIGN_4 __attribute__((aligned(4)))
#endif
#endif

static inline void Arkeon_NitroAssertFail(void)
{
    abort();
}

#define GF_ASSERT(expression) ((expression) ? (void)0 : Arkeon_NitroAssertFail())

_Static_assert(sizeof(u8) == 1, "Nitro u8 must be 8 bits");
_Static_assert(sizeof(u16) == 2, "Nitro u16 must be 16 bits");
_Static_assert(sizeof(u32) == 4, "Nitro u32 must be 32 bits");
_Static_assert(sizeof(u64) == 8, "Nitro u64 must be 64 bits");
_Static_assert(sizeof(BOOL) == sizeof(int), "Nitro BOOL host ABI must match int");

/* Implementados pelo serviço MI do crate arkeon-ds-sdk-compat. */
void MI_CpuClear16(void *destination, u32 size);
void MI_CpuFill8(void *destination, u8 value, u32 size);
void MI_CpuClear32(void *destination, u32 size);
void MI_CpuFill32(void *destination, u32 value, u32 size);
void MI_CpuClearFast(void *destination, u32 size);
void MI_CpuFillFast(void *destination, u32 value, u32 size);

/* The upstream unit references this Nitro fixed-point initializer. */
void FX_Init(void);

#include <nitro/fx/fx.h>
#include <nitro/fs/file.h>
#include <nitro/fs/archive.h>

#endif
