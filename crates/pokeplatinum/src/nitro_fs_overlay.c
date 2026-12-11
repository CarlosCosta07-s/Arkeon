/*
 * NitroSDK overlay API (libfs fs_overlay.o) for Arkeon's native Platinum build.
 *
 * Copyright (c) 2026 Arkeon contributors. Arkeon's own implementation.
 *
 * Functional reference: Project-Holon/eidos main
 * c2624cf264163c4746adf4f370f443485cc692a9 (10/12/2026), sdk/overlay.c. That
 * file establishes the contract followed here; no code was copied:
 *
 *   FS_LoadOverlayInfo   the y9 table entry of the overlay, from the table
 *                        the host read from the user's cartridge;
 *   FS_LoadOverlayImage  the overlay must be compiled into this executable;
 *                        every resident overlay whose RAM window intersects
 *                        the new one stops being resident (as its bytes would
 *                        be overwritten on the DS); the overlay's writable
 *                        globals return to their image state;
 *   FS_StartOverlay      its NitroStaticInit functions run in link order;
 *   FS_EndOverlay /      it is no longer resident. Platinum has no global
 *   FS_UnloadOverlay...  destructors in overlays, so there is nothing to run.
 *
 * Platinum adaptation: Platinum's own manager (src/game_overlay.c) keeps its
 * eight-slot tables per region and asserts on overlaps itself; this layer
 * keeps the SDK-level residency the way the SDK does and does not duplicate
 * those game-level rules.
 *
 * Failure policy: an overlay absent from the build, an unknown ID, an ARM7
 * request or a missing table returns FALSE with a recorded diagnosis (and a
 * line on stderr). No path reports success for code that is not present.
 */
#include <nitro.h>
#include <nitro/fs.h>

#include <stdio.h>
#include <string.h>

static FSOverlayInfoHeader sOverlayTable[ARKEON_NITRO_OVERLAY_MAX];
static u32 sOverlayCount;
static u8 sOverlayResident[ARKEON_NITRO_OVERLAY_MAX];
static u32 sDefaultDma = FS_DMA_NOT_USE;
static int sLastError;
static char sLastDiagnosis[256];

static void RecordFailure(int code, const char *format, unsigned long a, unsigned long b)
{
    sLastError = code;
    snprintf(sLastDiagnosis, sizeof(sLastDiagnosis), format, a, b);
    fprintf(stderr, "arkeon: overlay: %s\n", sLastDiagnosis);
}

static void ClearFailure(void)
{
    sLastError = ARKEON_NITRO_OVERLAY_OK;
    sLastDiagnosis[0] = '\0';
}

static const ArkeonNativeOverlayModule *FindModule(FSOverlayID id)
{
    u32 i;

    for (i = 0; i < gArkeonNativeOverlayModuleCount; i++) {
        if (gArkeonNativeOverlayModules[i].id == id) {
            return &gArkeonNativeOverlayModules[i];
        }
    }
    return NULL;
}

static u64 WindowEnd(const FSOverlayInfoHeader *entry)
{
    return (u64)entry->ram_address + (u64)entry->ram_size + (u64)entry->bss_size;
}

int Arkeon_NitroOverlay_InstallTable(const FSOverlayInfoHeader *entries, u32 count)
{
    u32 i;

    if (entries == NULL && count != 0) {
        return ARKEON_NITRO_OVERLAY_ERR_NULL;
    }
    if (count > ARKEON_NITRO_OVERLAY_MAX) {
        return ARKEON_NITRO_OVERLAY_ERR_TOO_MANY;
    }
    for (i = 0; i < count; i++) {
        if (entries[i].id != i) {
            return ARKEON_NITRO_OVERLAY_ERR_ID_MISMATCH;
        }
        /* The window (image + BSS) must fit in the 32-bit DS address space. */
        if (WindowEnd(&entries[i]) > 0x100000000ull) {
            return ARKEON_NITRO_OVERLAY_ERR_RANGE;
        }
    }

    if (count != 0) {
        memcpy(sOverlayTable, entries, (size_t)count * sizeof(entries[0]));
    }
    sOverlayCount = count;
    memset(sOverlayResident, 0, sizeof(sOverlayResident));
    ClearFailure();
    return ARKEON_NITRO_OVERLAY_OK;
}

void Arkeon_NitroOverlay_Reset(void)
{
    memset(sOverlayTable, 0, sizeof(sOverlayTable));
    memset(sOverlayResident, 0, sizeof(sOverlayResident));
    sOverlayCount = 0;
    sDefaultDma = FS_DMA_NOT_USE;
    ClearFailure();
}

BOOL Arkeon_NitroOverlay_IsResident(FSOverlayID id)
{
    return id < sOverlayCount && sOverlayResident[id] != 0 ? TRUE : FALSE;
}

BOOL Arkeon_NitroOverlay_IsCompiled(FSOverlayID id)
{
    return FindModule(id) != NULL ? TRUE : FALSE;
}

int Arkeon_NitroOverlay_LastError(void)
{
    return sLastError;
}

const char *Arkeon_NitroOverlay_LastDiagnosis(void)
{
    return sLastDiagnosis;
}

/* The table entry an info block names, or NULL when it names none. */
static const FSOverlayInfoHeader *EntryOf(const FSOverlayInfo *p_ovi)
{
    const FSOverlayInfoHeader *entry;

    if (p_ovi == NULL || p_ovi->target != MI_PROCESSOR_ARM9 || p_ovi->header.id >= sOverlayCount) {
        return NULL;
    }
    entry = &sOverlayTable[p_ovi->header.id];
    if (entry->ram_address != p_ovi->header.ram_address) {
        return NULL;
    }
    return entry;
}

BOOL FS_LoadOverlayInfo(FSOverlayInfo *p_ovi, MIProcessor target, FSOverlayID id)
{
    if (p_ovi == NULL) {
        RecordFailure(ARKEON_NITRO_OVERLAY_ERR_NULL, "FS_LoadOverlayInfo(%lu, %lu): NULL info", (unsigned long)target, (unsigned long)id);
        return FALSE;
    }
    if (target != MI_PROCESSOR_ARM9) {
        /* Platinum has no ARM7 overlays and the port has no ARM7 code. */
        RecordFailure(ARKEON_NITRO_OVERLAY_ERR_ARM7, "processor %lu overlay %lu: only ARM9 overlays exist in this port", (unsigned long)target, (unsigned long)id);
        return FALSE;
    }
    if (sOverlayCount == 0) {
        RecordFailure(ARKEON_NITRO_OVERLAY_ERR_NO_TABLE, "overlay %lu: no cartridge overlay table installed (%lu entries)", (unsigned long)id, 0ul);
        return FALSE;
    }
    if (id >= sOverlayCount) {
        RecordFailure(ARKEON_NITRO_OVERLAY_ERR_NO_SUCH, "overlay %lu: no such overlay (the cartridge table has %lu)", (unsigned long)id, (unsigned long)sOverlayCount);
        return FALSE;
    }

    p_ovi->header = sOverlayTable[id];
    p_ovi->target = target;
    p_ovi->file_pos.arc = 0;
    p_ovi->file_pos.file_id = sOverlayTable[id].file_id;
    return TRUE;
}

BOOL FS_LoadOverlayImage(FSOverlayInfo *p_ovi)
{
    const FSOverlayInfoHeader *entry = EntryOf(p_ovi);
    const ArkeonNativeOverlayModule *module;
    u64 lo;
    u64 hi;
    u32 i;

    if (entry == NULL) {
        RecordFailure(ARKEON_NITRO_OVERLAY_ERR_NO_SUCH, "FS_LoadOverlayImage: info does not name an installed ARM9 overlay (id %lu, 0x%08lX)",
            p_ovi != NULL ? (unsigned long)p_ovi->header.id : 0ul,
            p_ovi != NULL ? (unsigned long)p_ovi->header.ram_address : 0ul);
        return FALSE;
    }

    module = FindModule(entry->id);
    if (module == NULL) {
        RecordFailure(ARKEON_NITRO_OVERLAY_ERR_NOT_IN_BUILD, "overlay %lu (RAM 0x%08lX) is not compiled into this build; refusing to make it resident",
            (unsigned long)entry->id, (unsigned long)entry->ram_address);
        return FALSE;
    }

    /* Whatever shared this RAM window is overwritten, as on the DS. */
    lo = entry->ram_address;
    hi = WindowEnd(entry);
    for (i = 0; i < sOverlayCount; i++) {
        if (sOverlayResident[i] != 0 && sOverlayTable[i].ram_address < hi && lo < WindowEnd(&sOverlayTable[i])) {
            sOverlayResident[i] = 0;
        }
    }

    if (module->reset_globals != NULL) {
        module->reset_globals();
    }
    sOverlayResident[entry->id] = 1;
    ClearFailure();
    return TRUE;
}

void FS_StartOverlay(FSOverlayInfo *p_ovi)
{
    const FSOverlayInfoHeader *entry = EntryOf(p_ovi);
    const ArkeonNativeOverlayModule *module;
    u32 i;

    if (entry == NULL || sOverlayResident[entry->id] == 0) {
        return;
    }
    module = FindModule(entry->id);
    if (module == NULL) {
        return;
    }
    for (i = 0; i < module->static_init_count; i++) {
        module->static_inits[i]();
    }
}

void FS_EndOverlay(FSOverlayInfo *p_ovi)
{
    const FSOverlayInfoHeader *entry = EntryOf(p_ovi);

    if (entry != NULL) {
        sOverlayResident[entry->id] = 0;
    }
}

BOOL FS_UnloadOverlayImage(FSOverlayInfo *p_ovi)
{
    FS_EndOverlay(p_ovi);
    return TRUE;
}

BOOL FS_LoadOverlay(MIProcessor target, FSOverlayID id)
{
    FSOverlayInfo info;

    if (!FS_LoadOverlayInfo(&info, target, id)) {
        return FALSE;
    }
    if (!FS_LoadOverlayImage(&info)) {
        return FALSE;
    }
    FS_StartOverlay(&info);
    return TRUE;
}

BOOL FS_UnloadOverlay(MIProcessor target, FSOverlayID id)
{
    FSOverlayInfo info;

    if (!FS_LoadOverlayInfo(&info, target, id)) {
        return FALSE;
    }
    return FS_UnloadOverlayImage(&info);
}

/*
 * The SDK selects the DMA channel used by FS reads; overlays compiled into
 * the executable are never copied, so the value is only stored and returned
 * (Platinum saves and restores it around ITCM/DTCM loads).
 */
u32 FS_SetDefaultDMA(u32 dma_no)
{
    u32 previous = sDefaultDma;

    sDefaultDma = dma_no;
    return previous;
}

u32 FS_GetDefaultDMA(void)
{
    return sDefaultDma;
}
