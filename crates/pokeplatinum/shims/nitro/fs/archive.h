#ifndef ARKEON_POKEPLATINUM_NITRO_FS_ARCHIVE_H
#define ARKEON_POKEPLATINUM_NITRO_FS_ARCHIVE_H

/*
 * Original Arkeon host-side wire layout for Nitro FSArchive.
 *
 * Pointer and function-pointer fields are 32-bit guest tokens. They are never
 * converted to native host pointers or dereferenced by this declaration.
 * Field order follows the NitroSDK revision pinned by pret/pokeplatinum:
 * eaae40f199c0a8827947afbc33227b6ba2f9d45c.
 */
#include <stdint.h>

#ifndef ARKEON_POKEPLATINUM_NITRO_SHIM_H
#include <nitro.h>
#endif

#define FS_ARCHIVE_NAME_LEN_MAX 3u

typedef struct {
    u32 top;
    u32 bottom;
} FSArchiveFAT;

typedef struct {
    u32 start;
    u16 index;
    u16 parent;
} FSArchiveFNT;

struct FSArchive {
    union {
        char ptr[FS_ARCHIVE_NAME_LEN_MAX + 1u];
        u32 pack;
    } name;
    u32 next;
    u32 prev;
    OSThreadQueue sync_q;
    OSThreadQueue stat_q;
    u32 flag;
    FSFileLink list;
    u32 base;
    u32 fat;
    u32 fat_size;
    u32 fnt;
    u32 fnt_size;
    u32 fat_bak;
    u32 fnt_bak;
    u32 load_mem;
    u32 read_func;
    u32 write_func;
    u32 table_func;
    u32 proc;
    u32 proc_flag;
};

#endif
