/*
 * ABI probe original do Arkeon.
 *
 * Não redefine nem distribui estruturas do NitroSDK: inclui os headers que o
 * próprio build fixado de Platinum declara como dependência e verifica apenas
 * propriedades de layout necessárias à fronteira hospedeira.
 */
#include <stddef.h>

#include <nitro/fs.h>
#include <nitro/version.h>

#if !defined(SDK_THREAD_INFINITY)
#error "Platinum requires the NitroSDK thread-infinity profile"
#endif

_Static_assert(SDK_VERSION_MAJOR == 4, "unexpected NitroSDK major version");
_Static_assert(sizeof(void *) == 4, "probe must target the 32-bit DS ABI");
_Static_assert(sizeof(u32) == 4, "Nitro u32 must be 32 bits");
_Static_assert(sizeof(OSThreadQueue) == 8,
               "unexpected NitroSDK OSThreadQueue layout");
_Static_assert(sizeof(FSFileLink) == 8, "unexpected FSFileLink layout");
_Static_assert(sizeof(FSFileID) == 8, "unexpected FSFileID layout");
_Static_assert(sizeof(FSFile) == 0x48, "unexpected Platinum FSFile size");
_Static_assert(_Alignof(FSFile) == 4, "unexpected Platinum FSFile alignment");

_Static_assert(offsetof(FSFile, link) == 0x00, "FSFile.link offset changed");
_Static_assert(offsetof(FSFile, arc) == 0x08, "FSFile.arc offset changed");
_Static_assert(offsetof(FSFile, stat) == 0x0C, "FSFile.stat offset changed");
_Static_assert(offsetof(FSFile, command) == 0x10, "FSFile.command offset changed");
_Static_assert(offsetof(FSFile, error) == 0x14, "FSFile.error offset changed");
_Static_assert(offsetof(FSFile, queue) == 0x18, "FSFile.queue offset changed");
_Static_assert(offsetof(FSFile, prop) == 0x20, "FSFile.prop offset changed");
_Static_assert(offsetof(FSFile, arg) == 0x30, "FSFile.arg offset changed");

_Static_assert(FS_ARCHIVE_NAME_LEN_MAX == 3, "unexpected FSArchive name limit");
_Static_assert(sizeof(FSArchiveFAT) == 8, "unexpected FSArchiveFAT size");
_Static_assert(sizeof(FSArchiveFNT) == 8, "unexpected FSArchiveFNT size");
_Static_assert(sizeof(FSArchive) == 0x5C, "unexpected Platinum FSArchive size");
_Static_assert(_Alignof(FSArchive) == 4, "unexpected Platinum FSArchive alignment");

_Static_assert(offsetof(FSArchive, name) == 0x00, "FSArchive.name offset changed");
_Static_assert(offsetof(FSArchive, next) == 0x04, "FSArchive.next offset changed");
_Static_assert(offsetof(FSArchive, prev) == 0x08, "FSArchive.prev offset changed");
_Static_assert(offsetof(FSArchive, sync_q) == 0x0C, "FSArchive.sync_q offset changed");
_Static_assert(offsetof(FSArchive, stat_q) == 0x14, "FSArchive.stat_q offset changed");
_Static_assert(offsetof(FSArchive, flag) == 0x1C, "FSArchive.flag offset changed");
_Static_assert(offsetof(FSArchive, list) == 0x20, "FSArchive.list offset changed");
_Static_assert(offsetof(FSArchive, base) == 0x28, "FSArchive.base offset changed");
_Static_assert(offsetof(FSArchive, fat) == 0x2C, "FSArchive.fat offset changed");
_Static_assert(offsetof(FSArchive, fat_size) == 0x30, "FSArchive.fat_size offset changed");
_Static_assert(offsetof(FSArchive, fnt) == 0x34, "FSArchive.fnt offset changed");
_Static_assert(offsetof(FSArchive, fnt_size) == 0x38, "FSArchive.fnt_size offset changed");
_Static_assert(offsetof(FSArchive, fat_bak) == 0x3C, "FSArchive.fat_bak offset changed");
_Static_assert(offsetof(FSArchive, fnt_bak) == 0x40, "FSArchive.fnt_bak offset changed");
_Static_assert(offsetof(FSArchive, load_mem) == 0x44, "FSArchive.load_mem offset changed");
_Static_assert(offsetof(FSArchive, read_func) == 0x48, "FSArchive.read_func offset changed");
_Static_assert(offsetof(FSArchive, write_func) == 0x4C, "FSArchive.write_func offset changed");
_Static_assert(offsetof(FSArchive, table_func) == 0x50, "FSArchive.table_func offset changed");
_Static_assert(offsetof(FSArchive, proc) == 0x54, "FSArchive.proc offset changed");
_Static_assert(offsetof(FSArchive, proc_flag) == 0x58, "FSArchive.proc_flag offset changed");

typedef struct {
    FSFile file;
    u32 following_field;
} ArkeonFsFileEmbeddingProbe;

_Static_assert(offsetof(ArkeonFsFileEmbeddingProbe, following_field) == 0x48,
               "FSFile embedding size changed");
