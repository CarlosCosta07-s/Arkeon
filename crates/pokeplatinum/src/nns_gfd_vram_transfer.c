/*
 * Host implementation of the NitroSystem "Gfd" VRAM transfer manager.
 *
 * Platinum's original vram_transfer.c hands the manager a caller-owned task
 * array, queues transfers with NNS_GfdRegisterNewVramTransferTask and applies
 * them in registration order from NNS_GfdDoVramTransfer (called at the V-blank
 * point of each scene). Source buffers are not copied: they must stay valid
 * until the transfer runs, as in the original contract.
 *
 * Destinations are written through the GX load primitives, which resolve
 * guest VRAM, palette RAM and OAM through the active ARM9 session. Types that
 * have no real destination path yet (3D clear-image data and the extended
 * palette slots) are refused at registration with FALSE and counted, so the
 * caller sees an honest failure instead of a transfer that silently does
 * nothing. NitroSystem's optional per-frame byte limit is not implemented;
 * the pinned Platinum revision never sets one.
 *
 * Origin: Arkeon's own implementation. NitroSystem is closed source; the
 * behaviour follows the contract observable from pret/pokeplatinum
 * src/vram_transfer.c (79f40c44924565dc1e88a498db9728f633dabe01).
 */
#include <nitro.h>
#include <nnsys.h>

static NNSGfdVramTransferTask *sGfdVramTransferTasks;
static u32 sGfdVramTransferCapacity;
static u32 sGfdVramTransferCount;
static u32 sGfdVramTransferRejected;

void Arkeon_NNS_GfdVramTransferReset(void)
{
    sGfdVramTransferTasks = NULL;
    sGfdVramTransferCapacity = 0;
    sGfdVramTransferCount = 0;
    sGfdVramTransferRejected = 0;
}

u32 Arkeon_NNS_GfdVramTransferRejectedCount(void)
{
    return sGfdVramTransferRejected;
}

void NNS_GfdInitVramTransferManager(NNSGfdVramTransferTask *pTaskArray, u32 numTasks)
{
    sGfdVramTransferTasks = pTaskArray;
    sGfdVramTransferCapacity = numTasks;
    sGfdVramTransferCount = 0;
}

static BOOL IsTransferTypeSupported(u32 type)
{
    switch (type) {
    case NNS_GFD_DST_3D_TEX_VRAM:
    case NNS_GFD_DST_3D_TEX_PLTT:
    case NNS_GFD_DST_2D_BG0_CHAR_MAIN:
    case NNS_GFD_DST_2D_BG1_CHAR_MAIN:
    case NNS_GFD_DST_2D_BG2_CHAR_MAIN:
    case NNS_GFD_DST_2D_BG3_CHAR_MAIN:
    case NNS_GFD_DST_2D_BG0_SCR_MAIN:
    case NNS_GFD_DST_2D_BG1_SCR_MAIN:
    case NNS_GFD_DST_2D_BG2_SCR_MAIN:
    case NNS_GFD_DST_2D_BG3_SCR_MAIN:
    case NNS_GFD_DST_2D_BG2_BMP_MAIN:
    case NNS_GFD_DST_2D_BG3_BMP_MAIN:
    case NNS_GFD_DST_2D_OBJ_PLTT_MAIN:
    case NNS_GFD_DST_2D_BG_PLTT_MAIN:
    case NNS_GFD_DST_2D_OBJ_OAM_MAIN:
    case NNS_GFD_DST_2D_OBJ_CHAR_MAIN:
    case NNS_GFD_DST_2D_BG0_CHAR_SUB:
    case NNS_GFD_DST_2D_BG1_CHAR_SUB:
    case NNS_GFD_DST_2D_BG2_CHAR_SUB:
    case NNS_GFD_DST_2D_BG3_CHAR_SUB:
    case NNS_GFD_DST_2D_BG0_SCR_SUB:
    case NNS_GFD_DST_2D_BG1_SCR_SUB:
    case NNS_GFD_DST_2D_BG2_SCR_SUB:
    case NNS_GFD_DST_2D_BG3_SCR_SUB:
    case NNS_GFD_DST_2D_BG2_BMP_SUB:
    case NNS_GFD_DST_2D_BG3_BMP_SUB:
    case NNS_GFD_DST_2D_OBJ_PLTT_SUB:
    case NNS_GFD_DST_2D_BG_PLTT_SUB:
    case NNS_GFD_DST_2D_OBJ_OAM_SUB:
    case NNS_GFD_DST_2D_OBJ_CHAR_SUB:
        return TRUE;
    default:
        return FALSE;
    }
}

BOOL NNS_GfdRegisterNewVramTransferTask(NNS_GFD_DST_TYPE type, u32 dstAddr, void *pSrc, u32 szByte)
{
    NNSGfdVramTransferTask *task;

    if (sGfdVramTransferTasks == NULL || sGfdVramTransferCount >= sGfdVramTransferCapacity) {
        return FALSE;
    }

    if (!IsTransferTypeSupported((u32)type)) {
        sGfdVramTransferRejected++;
        return FALSE;
    }

    if (szByte != 0 && pSrc == NULL) {
        return FALSE;
    }

    task = &sGfdVramTransferTasks[sGfdVramTransferCount++];
    task->type = (u32)type;
    task->dstAddr = dstAddr;
    task->pSrc = pSrc;
    task->szByte = szByte;
    return TRUE;
}

static void RunTransferTask(const NNSGfdVramTransferTask *task)
{
    const void *src = task->pSrc;
    u32 dst = task->dstAddr;
    u32 size = task->szByte;

    switch (task->type) {
    case NNS_GFD_DST_3D_TEX_VRAM:
        GX_BeginLoadTex();
        GX_LoadTex(src, dst, size);
        GX_EndLoadTex();
        break;
    case NNS_GFD_DST_3D_TEX_PLTT:
        GX_BeginLoadTexPltt();
        GX_LoadTexPltt(src, dst, size);
        GX_EndLoadTexPltt();
        break;

    case NNS_GFD_DST_2D_BG0_CHAR_MAIN: GX_LoadBG0Char(src, dst, size); break;
    case NNS_GFD_DST_2D_BG1_CHAR_MAIN: GX_LoadBG1Char(src, dst, size); break;
    case NNS_GFD_DST_2D_BG2_CHAR_MAIN: GX_LoadBG2Char(src, dst, size); break;
    case NNS_GFD_DST_2D_BG3_CHAR_MAIN: GX_LoadBG3Char(src, dst, size); break;
    case NNS_GFD_DST_2D_BG0_SCR_MAIN: GX_LoadBG0Scr(src, dst, size); break;
    case NNS_GFD_DST_2D_BG1_SCR_MAIN: GX_LoadBG1Scr(src, dst, size); break;
    /* Bitmap BGs keep their pixel data in the screen-base region. */
    case NNS_GFD_DST_2D_BG2_SCR_MAIN:
    case NNS_GFD_DST_2D_BG2_BMP_MAIN: GX_LoadBG2Scr(src, dst, size); break;
    case NNS_GFD_DST_2D_BG3_SCR_MAIN:
    case NNS_GFD_DST_2D_BG3_BMP_MAIN: GX_LoadBG3Scr(src, dst, size); break;
    case NNS_GFD_DST_2D_OBJ_PLTT_MAIN: GX_LoadOBJPltt(src, dst, size); break;
    case NNS_GFD_DST_2D_BG_PLTT_MAIN: GX_LoadBGPltt(src, dst, size); break;
    case NNS_GFD_DST_2D_OBJ_OAM_MAIN: GX_LoadOAM(src, dst, size); break;
    case NNS_GFD_DST_2D_OBJ_CHAR_MAIN: GX_LoadOBJ(src, dst, size); break;

    case NNS_GFD_DST_2D_BG0_CHAR_SUB: GXS_LoadBG0Char(src, dst, size); break;
    case NNS_GFD_DST_2D_BG1_CHAR_SUB: GXS_LoadBG1Char(src, dst, size); break;
    case NNS_GFD_DST_2D_BG2_CHAR_SUB: GXS_LoadBG2Char(src, dst, size); break;
    case NNS_GFD_DST_2D_BG3_CHAR_SUB: GXS_LoadBG3Char(src, dst, size); break;
    case NNS_GFD_DST_2D_BG0_SCR_SUB: GXS_LoadBG0Scr(src, dst, size); break;
    case NNS_GFD_DST_2D_BG1_SCR_SUB: GXS_LoadBG1Scr(src, dst, size); break;
    case NNS_GFD_DST_2D_BG2_SCR_SUB:
    case NNS_GFD_DST_2D_BG2_BMP_SUB: GXS_LoadBG2Scr(src, dst, size); break;
    case NNS_GFD_DST_2D_BG3_SCR_SUB:
    case NNS_GFD_DST_2D_BG3_BMP_SUB: GXS_LoadBG3Scr(src, dst, size); break;
    case NNS_GFD_DST_2D_OBJ_PLTT_SUB: GXS_LoadOBJPltt(src, dst, size); break;
    case NNS_GFD_DST_2D_BG_PLTT_SUB: GXS_LoadBGPltt(src, dst, size); break;
    case NNS_GFD_DST_2D_OBJ_OAM_SUB: GXS_LoadOAM(src, dst, size); break;
    case NNS_GFD_DST_2D_OBJ_CHAR_SUB: GXS_LoadOBJ(src, dst, size); break;

    default:
        /* Registration only accepts the cases above. */
        break;
    }
}

void NNS_GfdDoVramTransfer(void)
{
    u32 i;

    for (i = 0; i < sGfdVramTransferCount; i++) {
        if (sGfdVramTransferTasks[i].szByte != 0) {
            RunTransferTask(&sGfdVramTransferTasks[i]);
        }
    }

    sGfdVramTransferCount = 0;
}

/*
 * Probe for the engine tests: queues OBJ, palette, OAM and BG transfers, checks
 * capacity and refusal behaviour, and runs them. Returns 0 on success or the
 * failing stage number. Guest-side effects are verified by the Rust test.
 */
int Arkeon_Pokeplatinum_GfdVramTransferProbe(void)
{
    NNSGfdVramTransferTask tasks[4];
    u8 tiles[8] = { 0x10, 0x20, 0x30, 0x40, 0x50, 0x60, 0x70, 0x80 };
    u16 colors[2] = { 0x7C00, 0x03E0 };
    u8 oam[8] = { 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7 };
    u8 extra[4] = { 1, 2, 3, 4 };

    Arkeon_NNS_GfdVramTransferReset();

    if (NNS_GfdRegisterNewVramTransferTask(NNS_GFD_DST_2D_OBJ_CHAR_MAIN, 0, tiles, 8)) {
        return 1; /* no manager initialized yet */
    }

    NNS_GfdInitVramTransferManager(tasks, 4);

    if (!NNS_GfdRegisterNewVramTransferTask(NNS_GFD_DST_2D_OBJ_CHAR_MAIN, 0x40, tiles, 8)) {
        return 2;
    }
    if (!NNS_GfdRegisterNewVramTransferTask(NNS_GFD_DST_2D_OBJ_PLTT_MAIN, 0x20, colors, 4)) {
        return 3;
    }
    if (!NNS_GfdRegisterNewVramTransferTask(NNS_GFD_DST_2D_OBJ_OAM_SUB, 0x10, oam, 8)) {
        return 4;
    }
    if (NNS_GfdRegisterNewVramTransferTask(NNS_GFD_DST_2D_OBJ_EXTPLTT_MAIN, 0, extra, 4)
        || NNS_GfdRegisterNewVramTransferTask(NNS_GFD_DST_3D_CLRIMG_COLOR, 0, extra, 4)
        || NNS_GfdRegisterNewVramTransferTask(NNS_GFD_DST_MAX, 0, extra, 4)) {
        return 5; /* unsupported destinations must be refused */
    }
    if (Arkeon_NNS_GfdVramTransferRejectedCount() != 3) {
        return 6;
    }
    if (NNS_GfdRegisterNewVramTransferTask(NNS_GFD_DST_2D_OBJ_CHAR_SUB, 0, NULL, 4)) {
        return 7; /* non-empty transfer without a source */
    }
    if (!NNS_GfdRegisterNewVramTransferTask(NNS_GFD_DST_2D_OBJ_CHAR_SUB, 0, tiles, 4)) {
        return 8;
    }
    if (NNS_GfdRegisterNewVramTransferTask(NNS_GFD_DST_2D_OBJ_CHAR_MAIN, 0, tiles, 4)) {
        return 9; /* queue is full at 4 tasks */
    }

    NNS_GfdDoVramTransfer();

    /* The queue is empty again, so a new task is accepted. */
    if (!NNS_GfdRegisterNewVramTransferTask(NNS_GFD_DST_2D_OBJ_CHAR_MAIN, 0, tiles, 4)) {
        return 10;
    }
    NNS_GfdDoVramTransfer();
    /* The task array lives on this stack frame; drop it before returning. */
    Arkeon_NNS_GfdVramTransferReset();
    return 0;
}
