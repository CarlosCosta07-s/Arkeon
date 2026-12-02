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

#ifndef ARKEON_POKEPLATINUM_NITRO_SHIM_H
#include <nitro.h>
#endif

#define FS_FILE_STATUS_BUSY       0x00000001u
#define FS_FILE_STATUS_CANCEL     0x00000002u
#define FS_FILE_STATUS_SYNC       0x00000004u
#define FS_FILE_STATUS_ASYNC      0x00000008u
#define FS_FILE_STATUS_IS_FILE    0x00000010u
#define FS_FILE_STATUS_IS_DIR     0x00000020u
#define FS_FILE_STATUS_OPERATING  0x00000040u

#define FS_RESULT_SUCCESS 0u

typedef u32 FSResult;
typedef u32 FSCommandType;
typedef u32 FSSeekFileMode;

#define FS_SEEK_SET 0u
#define FS_SEEK_CUR 1u
#define FS_SEEK_END 2u

typedef struct FSArchive FSArchive;

/* Two guest-link tokens; each occupies one ARM9 pointer-sized word. */
typedef struct {
    u32 next;
    u32 previous;
} FSFileLink;

/* One NitroSDK thread queue in the SDK_THREAD_INFINITY profile. */
typedef struct {
    u32 head;
    u32 tail;
} ArkeonNitroThreadQueue;

/* Pointer fields are guest tokens; the remaining fields preserve SDK widths. */
typedef struct {
    u32 archive_token;
    u16 own_id;
    u16 index;
    u32 position;
} FSDirPos;

typedef struct {
    u32 archive_token;
    u32 file_id;
} FSFileID;

typedef union {
    struct {
        u32 own_id;
        u32 top;
        u32 bottom;
        u32 position;
    } file;
    struct {
        FSDirPos position;
        u32 parent;
    } directory;
} FSFileProperties;

/* Largest argument record in the supported FSFile union is six u32 words. */
typedef union {
    u32 words[6];
    struct {
        u32 destination_token;
        u32 original_length;
        u32 length;
    } read_file;
    struct {
        u32 source_token;
        u32 original_length;
        u32 length;
    } write_file;
} FSFileArguments;

typedef struct FSFile {
    FSFileLink link;
    u32 archive_token;
    u32 status;
    FSCommandType command;
    FSResult error;
    ArkeonNitroThreadQueue queue[1];
    FSFileProperties prop;
    FSFileArguments arg;
} FSFile;

typedef struct {
    u32 top;
    u32 bottom;
    u32 index;
} FSOpenFileDirectInfo;

static inline u32 FS_GetLength(const FSFile *file)
{
    return file->prop.file.bottom - file->prop.file.top;
}

static inline u32 FS_GetPosition(const FSFile *file)
{
    return file->prop.file.position - file->prop.file.top;
}

static inline u32 FS_GetFileImageTop(const FSFile *file)
{
    return file->prop.file.top;
}

static inline u32 FS_GetFileImageBottom(const FSFile *file)
{
    return file->prop.file.bottom;
}

static inline BOOL FS_IsBusy(const volatile FSFile *file)
{
    return (file->status & FS_FILE_STATUS_BUSY) != 0u ? TRUE : FALSE;
}

static inline BOOL FS_IsSucceeded(const volatile FSFile *file)
{
    return file->error == FS_RESULT_SUCCESS ? TRUE : FALSE;
}

static inline FSResult FS_GetResultCode(const volatile FSFile *file)
{
    return file->error;
}

/* Synchronous entry points used by audited Platinum callsites. */
void FS_Init(u32 default_dma_no);
void FS_InitFile(FSFile *file);
BOOL FS_OpenFile(FSFile *file, const char *path);
BOOL FS_CloseFile(FSFile *file);
s32 FS_ReadFile(FSFile *file, void *destination, s32 length);
BOOL FS_SeekFile(FSFile *file, s32 offset, FSSeekFileMode origin);

/* Table functions called during Platinum system initialization. */
u32 FS_GetTableSize(void);
BOOL FS_LoadTable(void *memory, u32 size);

/* Declared for ABI completeness; these ROM-only operations need fuller archive support. */
BOOL FS_OpenFileFast(FSFile *file, FSFileID file_id);
BOOL FS_OpenFileDirect(
    FSFile *file,
    FSArchive *archive,
    u32 image_top,
    u32 image_bottom,
    u32 file_index
);
BOOL FS_CreateFileFromMemory(FSFile *file, void *buffer, u32 size);

#endif
