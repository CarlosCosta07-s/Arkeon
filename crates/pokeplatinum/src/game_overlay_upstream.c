/*
 * Native host wrapper around pret/pokeplatinum/src/game_overlay.c.
 *
 * Overlay_LoadByID, Overlay_UnloadByID and Overlay_GetLoadDestination are the
 * original Platinum code, compiled unchanged from the pinned revision. They
 * sit on the NitroSDK overlay API implemented by src/nitro_fs_overlay.c.
 *
 * OVERLAY_LOAD_ASYNC (the type ApplicationManager uses) opens an FSFile,
 * starts an asynchronous image read, waits for it and closes the file. An
 * overlay compiled into the executable has no image to read, so in this unit
 * those four calls are bound to an overlay-only file contract: the "read" is
 * FS_LoadOverlayImage, completed before FS_LoadOverlayImageAsync returns, and
 * the FSFile only carries its result. The general FS_InitFile/FS_WaitAsync/
 * FS_CloseFile of the ROM filesystem are not involved and are not replaced.
 *
 * Source: pret/pokeplatinum at the revision pinned by sync_pokeplatinum.sh.
 */
#include <nitro.h>
#include <nitro/fs.h>

#include <string.h>

/* NitroSDK FSResult codes used by this contract. */
#define ARKEON_FS_RESULT_FAILURE 1u

static void Arkeon_OverlayFile_Init(FSFile *file)
{
    memset(file, 0, sizeof(*file));
}

static BOOL Arkeon_OverlayFile_LoadImageAsync(FSOverlayInfo *info, FSFile *file)
{
    BOOL loaded = FS_LoadOverlayImage(info);

    file->stat = FS_FILE_STATUS_ASYNC;
    file->error = loaded ? FS_RESULT_SUCCESS : ARKEON_FS_RESULT_FAILURE;
    return loaded;
}

static BOOL Arkeon_OverlayFile_WaitAsync(FSFile *file)
{
    /* The command completed inside LoadImageAsync; nothing is ever busy. */
    return file->error == FS_RESULT_SUCCESS ? TRUE : FALSE;
}

static BOOL Arkeon_OverlayFile_Close(FSFile *file)
{
    file->stat = 0;
    return TRUE;
}

#define FS_InitFile Arkeon_OverlayFile_Init
#define FS_LoadOverlayImageAsync Arkeon_OverlayFile_LoadImageAsync
#define FS_WaitAsync Arkeon_OverlayFile_WaitAsync
#define FS_CloseFile Arkeon_OverlayFile_Close

#include "game_overlay.c"

#undef FS_InitFile
#undef FS_LoadOverlayImageAsync
#undef FS_WaitAsync
#undef FS_CloseFile

/* Machine reset: the region tables are BSS on the DS (cleared by crt0). */
void Arkeon_Pokeplatinum_ResetGameOverlayUnitGlobals(void)
{
    memset(&Unk_021BF370, 0, sizeof(Unk_021BF370));
}
