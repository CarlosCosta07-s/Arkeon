#ifndef ARKEON_POKEPLATINUM_NITRO_FS_FILE_H
#define ARKEON_POKEPLATINUM_NITRO_FS_FILE_H

/*
 * Original host-side wire model of the synchronous Nitro FSFile contract.
 *
 * The retail DS ABI is 32-bit. Fields that are pointers in NitroSDK are
 * represented here as 32-bit guest tokens, never as native host pointers.
 * This preserves the guest object layout in 64-bit host builds. The C bridge
 * must resolve tokens through Arkeon's own registries before using them.
 *
 * This is a narrow compatibility declaration, not a copy/replacement of the
 * NitroSDK implementation or its full filesystem API.
 */
#include <stddef.h>
#include <stdint.h>

#include <nitro/types.h>

#define FS_FILE_NAME_MAX 127u
#define FS_DMA_NOT_USE ((u32)~0u)

#define FS_FILE_STATUS_BUSY      0x00000001u
#define FS_FILE_STATUS_CANCEL    0x00000002u
#define FS_FILE_STATUS_SYNC      0x00000004u
#define FS_FILE_STATUS_ASYNC     0x00000008u
#define FS_FILE_STATUS_IS_FILE   0x00000010u
#define FS_FILE_STATUS_IS_DIR    0x00000020u
#define FS_FILE_STATUS_OPERATING 0x00000040u

#define FS_RESULT_SUCCESS 0u

typedef u32 FSResult;
typedef u32 FSCommandType;
typedef u32 FSSeekFileMode;

#define FS_SEEK_SET 0u
#define FS_SEEK_CUR 1u
#define FS_SEEK_END 2u

typedef struct FSArchive FSArchive;
typedef struct FSDirEntry FSDirEntry;

/* Link members are guest-address tokens, each one ARM9 pointer-sized word. */
typedef struct {
    u32 prev;
    u32 next;
} FSFileLink;

/* FSFile's guest wire queue contains two 32-bit address tokens. It is
 * deliberately distinct from the native-pointer OSThreadQueue in thread.h. */
typedef struct {
    u32 head;
    u32 tail;
} FSOSThreadQueueWire;

typedef struct {
    u32 arc;
    u16 own_id;
    u16 index;
    u32 pos;
} FSDirPos;

typedef struct {
    u32 arc;
    u32 file_id;
} FSFileID;

typedef struct {
    u32 top;
    u32 bottom;
    u32 index;
} FSOpenFileDirectInfo;

typedef struct {
    u32 reserved;
} FSCloseFileInfo;

typedef struct {
    u32 dst;
    u32 len_org;
    u32 len;
} FSReadFileInfo;

typedef struct {
    u32 src;
    u32 len_org;
    u32 len;
} FSWriteFileInfo;

typedef struct {
    FSDirPos pos;
} FSSeekDirInfo;

typedef struct {
    u32 p_entry;
    BOOL skip_string;
} FSReadDirInfo;

typedef struct {
    FSDirPos pos;
    u32 path;
    BOOL find_directory;
    union {
        u32 file;
        u32 dir;
    } result;
} FSFindPathInfo;

typedef struct {
    u32 buf;
    u32 buf_len;
    u16 total_len;
    u16 dir_id;
} FSGetPathInfo;

typedef struct {
    FSFileID id;
} FSOpenFileFastInfo;

typedef union {
    struct {
        u32 own_id;
        u32 top;
        u32 bottom;
        u32 pos;
    } file;
    struct {
        FSDirPos pos;
        u32 parent;
    } dir;
} FSFileProperties;

typedef union {
    FSReadFileInfo readfile;
    FSWriteFileInfo writefile;
    FSSeekDirInfo seekdir;
    FSReadDirInfo readdir;
    FSFindPathInfo findpath;
    FSGetPathInfo getpath;
    FSOpenFileFastInfo openfilefast;
    FSOpenFileDirectInfo openfiledirect;
    FSCloseFileInfo closefile;
    u32 words[6];
} FSFileArguments;

typedef struct FSFile {
    FSFileLink link;
    u32 arc;
    u32 stat;
    FSCommandType command;
    FSResult error;
    FSOSThreadQueueWire queue[1];
    FSFileProperties prop;
    FSFileArguments arg;
} FSFile;

static inline u32 FS_GetLength(const FSFile *p_file)
{
    return p_file->prop.file.bottom - p_file->prop.file.top;
}

static inline u32 FS_GetPosition(const FSFile *p_file)
{
    return p_file->prop.file.pos - p_file->prop.file.top;
}

static inline u32 FS_GetFileImageTop(const FSFile *p_file)
{
    return p_file->prop.file.top;
}

static inline u32 FS_GetFileImageBottom(const FSFile *p_file)
{
    return p_file->prop.file.bottom;
}

static inline FSArchive *FS_GetAttachedArchive(const FSFile *p_file)
{
    return (FSArchive *)(uintptr_t)p_file->arc;
}

static inline BOOL FS_IsBusy(volatile const FSFile *p_file)
{
    return (p_file->stat & FS_FILE_STATUS_BUSY) != 0u ? TRUE : FALSE;
}

static inline BOOL FS_IsCanceling(volatile const FSFile *p_file)
{
    return (p_file->stat & FS_FILE_STATUS_CANCEL) != 0u ? TRUE : FALSE;
}

static inline BOOL FS_IsSucceeded(volatile const FSFile *p_file)
{
    return p_file->error == FS_RESULT_SUCCESS ? TRUE : FALSE;
}

static inline BOOL FS_IsFile(volatile const FSFile *p_file)
{
    return (p_file->stat & FS_FILE_STATUS_IS_FILE) != 0u ? TRUE : FALSE;
}

static inline BOOL FS_IsDir(volatile const FSFile *p_file)
{
    return (p_file->stat & FS_FILE_STATUS_IS_DIR) != 0u ? TRUE : FALSE;
}

static inline BOOL FS_IsFileSyncMode(const volatile FSFile *p_file)
{
    return (p_file->stat & FS_FILE_STATUS_SYNC) != 0u ? TRUE : FALSE;
}

static inline FSResult FS_GetResultCode(volatile const FSFile *p_file)
{
    return p_file->error;
}

/* Synchronous entry points used by audited Platinum callsites. */
void FS_Init(u32 default_dma_no);
void FS_InitFile(FSFile *p_file);
BOOL FS_OpenFile(FSFile *p_file, const char *path);
BOOL FS_OpenFileFast(FSFile *p_file, FSFileID file_id);
BOOL FS_CloseFile(FSFile *p_file);
s32 FS_GetPathLength(FSFile *p_file);
s32 FS_ReadFile(FSFile *p_file, void *dst, s32 len);
s32 FS_WriteFile(FSFile *p_file, const void *src, s32 len);
BOOL FS_SeekFile(FSFile *p_file, s32 offset, FSSeekFileMode origin);
BOOL FS_ConvertPathToFileID(FSFileID *p_file_id, const char *path);
BOOL FS_OpenFileDirect(
    FSFile *p_file,
    FSArchive *p_arc,
    u32 image_top,
    u32 image_bottom,
    u32 file_index
);
BOOL FS_CreateFileFromRom(FSFile *p_file, u32 offset, u32 size);
BOOL FS_CreateFileFromMemory(FSFile *p_file, void *buf, u32 size);

/* The table is parsed from the user cartridge by Arkeon's host implementation. */
void FS_End(void);
u32 FS_GetTableSize(void);
BOOL FS_LoadTable(void *p_mem, u32 size);
s32 FS_ReadFileAsync(FSFile *p_file, void *dst, s32 len);
s32 FS_WriteFileAsync(FSFile *p_file, const void *src, s32 len);
BOOL FS_WaitAsync(FSFile *p_file);
void FS_CancelFile(FSFile *p_file);

#endif
