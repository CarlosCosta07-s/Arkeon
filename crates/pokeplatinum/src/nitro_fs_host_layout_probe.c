/*
 * Layout probe for Arkeon's host-side FSFile wire model.
 *
 * This tests the original compatibility declaration, not the external
 * NitroSDK headers. The separate manual probe validates the pinned SDK
 * checkout when one is available locally.
 */
#include <stddef.h>

#include <nitro.h>

_Static_assert(sizeof(u32) == 4, "guest u32 must be four bytes");
_Static_assert(sizeof(FSFileLink) == 8, "FSFileLink wire size changed");
_Static_assert(sizeof(OSThreadQueue) == 8,
               "thread queue wire size changed");
_Static_assert(sizeof(FSDirPos) == 12, "FSDirPos wire size changed");
_Static_assert(sizeof(FSFileID) == 8, "FSFileID wire size changed");
_Static_assert(_Alignof(FSFileID) == 4, "FSFileID wire alignment changed");
_Static_assert(offsetof(FSFileID, arc) == 0, "FSFileID.arc offset changed");
_Static_assert(offsetof(FSFileID, file_id) == 4, "FSFileID.file_id offset changed");
_Static_assert(sizeof(FSFileProperties) == 16,
               "FSFile properties wire size changed");
_Static_assert(sizeof(FSFileArguments) == 24,
               "FSFile argument union wire size changed");
_Static_assert(_Alignof(FSFile) == 4, "FSFile wire alignment changed");
_Static_assert(sizeof(FSFile) == 0x48, "FSFile wire size changed");

_Static_assert(offsetof(FSFile, link) == 0x00, "FSFile.link offset changed");
_Static_assert(offsetof(FSFile, arc) == 0x08,
               "FSFile.archive_token offset changed");
_Static_assert(offsetof(FSFile, stat) == 0x0C,
               "FSFile.status offset changed");
_Static_assert(offsetof(FSFile, command) == 0x10,
               "FSFile.command offset changed");
_Static_assert(offsetof(FSFile, error) == 0x14,
               "FSFile.error offset changed");
_Static_assert(offsetof(FSFile, queue) == 0x18,
               "FSFile.queue offset changed");
_Static_assert(offsetof(FSFile, prop) == 0x20,
               "FSFile.prop offset changed");
_Static_assert(offsetof(FSFile, arg) == 0x30,
               "FSFile.arg offset changed");

u32 Arkeon_FSFile_LengthInline(const FSFile *file)
{
    return FS_GetLength(file);
}

u32 Arkeon_FSFile_PositionInline(const FSFile *file)
{
    return FS_GetPosition(file);
}

/*
 * Evaluate the inline FSFile helpers over a local wire object.
 * The caller receives only scalar results; no host pointer enters the object.
 */
void Arkeon_FSFile_ProbeInlineState(
    u32 top,
    u32 bottom,
    u32 position,
    u32 stat,
    FSResult error,
    u32 *results
)
{
    FSFile file = {0};
    file.prop.file.top = top;
    file.prop.file.bottom = bottom;
    file.prop.file.pos = position;
    file.stat = stat;
    file.error = error;

    results[0] = FS_GetLength(&file);
    results[1] = FS_GetPosition(&file);
    results[2] = (u32)FS_IsBusy(&file);
    results[3] = (u32)FS_IsCanceling(&file);
    results[4] = (u32)FS_IsSucceeded(&file);
    results[5] = (u32)FS_IsFile(&file);
    results[6] = (u32)FS_IsDir(&file);
    results[7] = (u32)FS_IsFileSyncMode(&file);
    results[8] = FS_GetResultCode(&file);
}
