#ifndef ARKEON_POKEPPLATINUM_MAIN_UPSTREAM_ABI_H
#define ARKEON_POKEPPLATINUM_MAIN_UPSTREAM_ABI_H

/*
 * Additional declaration surface needed to compile pret/pokeplatinum's
 * original src/main.c as an isolated host object.
 *
 * These declarations do not implement SDK services and do not make
 * NitroMain runnable. Their definitions must be provided by the real
 * per-session Arkeon services before the symbol is linked into an executable.
 */
#include <nitro/types.h>
#include <nitro/os.h>
#include <nitro/pm.h>
#include <nitro/card.h>
#include <nitro/ctrdg.h>
#include <nitro/pad/common/pad.h>
#include <nnsys.h>

/*
 * NitroSystem's sound structures referenced by Platinum's SoundSystem header.
 * Handles remain 32-bit guest-width tokens in this parse-only entry object.
 * The archive storage extent is the NitroSystem ABI extent (0x98 bytes).
 * No NNS audio object is initialized or accessed by this translation unit.
 */
typedef u32 NNSSndHeapHandle;
typedef u32 NNSSndHandle;
typedef u32 NNSSndWaveOutHandle;
typedef struct NNSSndArc {
    u8 opaque_guest_storage[0x98];
} NNSSndArc;
typedef struct NNSSndArcBankInfo {
    u32 fileId;
    u16 waveArcNo[4];
} NNSSndArcBankInfo;
typedef struct SNDWaveData SNDWaveData;

_Static_assert(sizeof(NNSSndArc) == 0x98, "NNSSndArc host declaration extent");
_Static_assert(sizeof(NNSSndArcBankInfo) == 0x0C, "NNSSndArcBankInfo ABI");

#ifndef ATTRIBUTE_ALIGN
#if defined(_MSC_VER)
/* This SoundSystem declaration is parse-only in main.c; no MSVC object uses it. */
#define ATTRIBUTE_ALIGN(value)
#else
#define ATTRIBUTE_ALIGN(value) __attribute__((aligned(value)))
#endif
#endif

/* NitroSDK link-time overlay ID symbols supplied by the game linker. */
#ifndef FS_EXTERN_OVERLAY
#define FS_EXTERN_OVERLAY(name) extern u32 SDK_OVERLAY_##name##_ID[1]
#endif
#ifndef FS_OVERLAY_ID
#define FS_OVERLAY_ID(name) ((u32)(uintptr_t)(&(SDK_OVERLAY_##name##_ID)))
#endif

/* Nitro OS calls made by the original entry/loop. Implementations are pending. */
void OS_WaitIrq(BOOL clear, OSIrqMask mask);
s32 OS_GetResetParameter(void);
void OS_ResetSystem(s32 parameter);

/* Cartridge-presence and cover/backlight requests used by main.c. */
BOOL CARD_IsPulledOut(void);
BOOL CTRDG_IsPulledOut(void);

#endif
