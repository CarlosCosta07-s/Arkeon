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
_Static_assert(sizeof(FSOSThreadQueueWire) == 8,
               "FS thread queue wire size changed");
_Static_assert(_Alignof(FSOSThreadQueueWire) == 4,
               "FS thread queue wire alignment changed");
_Static_assert(sizeof(OSThreadQueue) == 2 * sizeof(void *),
               "native Nitro thread queue must contain two host pointers");
_Static_assert(_Alignof(OSThreadQueue) == _Alignof(void *),
               "native Nitro thread queue alignment changed");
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

_Static_assert(FS_ARCHIVE_FLAG_REGISTER == 0x00000001u, "FSArchive register flag changed");
_Static_assert(FS_ARCHIVE_FLAG_LOADED == 0x00000002u, "FSArchive loaded flag changed");
_Static_assert(FS_ARCHIVE_FLAG_TABLE_LOAD == 0x00000004u, "FSArchive table-load flag changed");
_Static_assert(FS_ARCHIVE_FLAG_SUSPEND == 0x00000008u, "FSArchive suspend flag changed");
_Static_assert(FS_ARCHIVE_FLAG_RUNNING == 0x00000010u, "FSArchive running flag changed");
_Static_assert(FS_ARCHIVE_FLAG_CANCELING == 0x00000020u, "FSArchive cancel flag changed");
_Static_assert(FS_ARCHIVE_FLAG_SUSPENDING == 0x00000040u, "FSArchive suspending flag changed");
_Static_assert(FS_ARCHIVE_FLAG_UNLOADING == 0x00000080u, "FSArchive unloading flag changed");
_Static_assert(FS_ARCHIVE_FLAG_IS_ASYNC == 0x00000100u, "FSArchive async flag changed");
_Static_assert(FS_ARCHIVE_FLAG_IS_SYNC == 0x00000200u, "FSArchive sync flag changed");
_Static_assert(sizeof(FSArchive) == 0x5C, "FSArchive wire size changed");
_Static_assert(_Alignof(FSArchive) == 4, "FSArchive wire alignment changed");
_Static_assert(sizeof(FSArchiveFAT) == 8, "FSArchiveFAT wire size changed");
_Static_assert(sizeof(FSArchiveFNT) == 8, "FSArchiveFNT wire size changed");
_Static_assert(offsetof(FSArchive, name) == 0x00, "FSArchive.name offset changed");
_Static_assert(offsetof(FSArchive, next) == 0x04, "FSArchive.next token offset changed");
_Static_assert(offsetof(FSArchive, prev) == 0x08, "FSArchive.prev token offset changed");
_Static_assert(offsetof(FSArchive, sync_q) == 0x0C, "FSArchive.sync_q offset changed");
_Static_assert(offsetof(FSArchive, stat_q) == 0x14, "FSArchive.stat_q offset changed");
_Static_assert(offsetof(FSArchive, flag) == 0x1C, "FSArchive.flag offset changed");
_Static_assert(offsetof(FSArchive, list) == 0x20, "FSArchive.list offset changed");
_Static_assert(offsetof(FSArchive, base) == 0x28, "FSArchive.base offset changed");
_Static_assert(offsetof(FSArchive, fat) == 0x2C, "FSArchive.fat token offset changed");
_Static_assert(offsetof(FSArchive, fat_size) == 0x30, "FSArchive.fat_size offset changed");
_Static_assert(offsetof(FSArchive, fnt) == 0x34, "FSArchive.fnt token offset changed");
_Static_assert(offsetof(FSArchive, fnt_size) == 0x38, "FSArchive.fnt_size offset changed");
_Static_assert(offsetof(FSArchive, fat_bak) == 0x3C, "FSArchive.fat_bak offset changed");
_Static_assert(offsetof(FSArchive, fnt_bak) == 0x40, "FSArchive.fnt_bak offset changed");
_Static_assert(offsetof(FSArchive, load_mem) == 0x44, "FSArchive.load_mem token offset changed");
_Static_assert(offsetof(FSArchive, read_func) == 0x48, "FSArchive.read_func token offset changed");
_Static_assert(offsetof(FSArchive, write_func) == 0x4C, "FSArchive.write_func token offset changed");
_Static_assert(offsetof(FSArchive, table_func) == 0x50, "FSArchive.table_func token offset changed");
_Static_assert(offsetof(FSArchive, proc) == 0x54, "FSArchive.proc token offset changed");
_Static_assert(offsetof(FSArchive, proc_flag) == 0x58, "FSArchive.proc_flag offset changed");

/*
 * The Rust wire model consumes these offsets rather than assuming a host
 * pointer width. This probe measures only the Arkeon compatibility header.
 */
void Arkeon_FSFile_Layout(size_t *values)
{
    values[0] = sizeof(FSFile);
    values[1] = _Alignof(FSFile);
    values[2] = offsetof(FSFile, link);
    values[3] = offsetof(FSFile, arc);
    values[4] = offsetof(FSFile, stat);
    values[5] = offsetof(FSFile, command);
    values[6] = offsetof(FSFile, error);
    values[7] = offsetof(FSFile, queue);
    values[8] = offsetof(FSFile, prop);
    values[9] = offsetof(FSFile, arg);
}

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
