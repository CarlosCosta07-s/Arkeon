#include <stdint.h>
#include <string.h>

extern void FS_Init(uint32_t default_dma_no);
extern int32_t FS_IsAvailable(void);
extern uint32_t FS_GetTableSize(void);
extern int32_t FS_LoadTable(void *destination, uint32_t size);
extern void FS_InitFile(void *file);
extern int32_t FS_OpenFile(void *file, const char *path);
extern int32_t FS_ReadFile(void *file, void *destination, int32_t length);
extern int32_t FS_SeekFile(void *file, int32_t offset, uint32_t origin);
extern int32_t FS_CloseFile(void *file);

enum {
    FS_SEEK_SET = 0,
};

int32_t arkeon_nitro_fs_abi_probe(void)
{
    uint32_t file_wire[18] = {0};
    _Alignas(4) uint8_t table_memory[512] = {0};
    uint8_t output[4] = {0};
    uint8_t tail[2] = {0};
    const char path[] = "a.b";
    uint32_t table_size;

    if (FS_IsAvailable() != 0) {
        return -1;
    }

    FS_Init(1);
    if (FS_IsAvailable() != 1) {
        return -2;
    }

    table_size = FS_GetTableSize();
    if (table_size == 0 || table_size > sizeof(table_memory)) {
        return -3;
    }
    if (FS_LoadTable(table_memory, table_size) != 1) {
        return -4;
    }

    FS_InitFile(file_wire);
    if (FS_OpenFile(file_wire, path) != 1) {
        return -5;
    }
    if (FS_ReadFile(file_wire, output, (int32_t)sizeof(output)) != 4) {
        return -6;
    }
    if (memcmp(output, "DATA", sizeof(output)) != 0) {
        return -7;
    }

    if (FS_SeekFile(file_wire, 1, FS_SEEK_SET) != 1) {
        return -8;
    }
    if (FS_ReadFile(file_wire, tail, (int32_t)sizeof(tail)) != 2) {
        return -9;
    }
    if (memcmp(tail, "AT", sizeof(tail)) != 0) {
        return -10;
    }

    if (FS_CloseFile(file_wire) != 1) {
        return -11;
    }
    if (FS_IsAvailable() != 1) {
        return -12;
    }

    return 0;
}
