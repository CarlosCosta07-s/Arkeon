/*
 * ABI measurements for actual SaveData footer/page metadata declarations.
 * Every type and constant is supplied by the pinned upstream headers.
 */
#include <nitro.h>
#include <stddef.h>

#include "savedata.h"

void Arkeon_SaveData_Layout(size_t *values)
{
    size_t i = 0;

#define ARKEON_LAYOUT_VALUE(value) values[i++] = (size_t)(value)
    ARKEON_LAYOUT_VALUE(sizeof(SaveBlockFooter));
    ARKEON_LAYOUT_VALUE(_Alignof(SaveBlockFooter));
    ARKEON_LAYOUT_VALUE(offsetof(SaveBlockFooter, saveCounter));
    ARKEON_LAYOUT_VALUE(offsetof(SaveBlockFooter, blockCounter));
    ARKEON_LAYOUT_VALUE(offsetof(SaveBlockFooter, size));
    ARKEON_LAYOUT_VALUE(offsetof(SaveBlockFooter, signature));
    ARKEON_LAYOUT_VALUE(offsetof(SaveBlockFooter, saveBlockID));
    ARKEON_LAYOUT_VALUE(offsetof(SaveBlockFooter, checksum));

    ARKEON_LAYOUT_VALUE(sizeof(SaveBlockInfo));
    ARKEON_LAYOUT_VALUE(_Alignof(SaveBlockInfo));
    ARKEON_LAYOUT_VALUE(offsetof(SaveBlockInfo, saveBlockID));
    ARKEON_LAYOUT_VALUE(offsetof(SaveBlockInfo, sectorStartPos));
    ARKEON_LAYOUT_VALUE(offsetof(SaveBlockInfo, sectorsInUse));
    ARKEON_LAYOUT_VALUE(offsetof(SaveBlockInfo, offset));
    ARKEON_LAYOUT_VALUE(offsetof(SaveBlockInfo, size));

    ARKEON_LAYOUT_VALUE(sizeof(SavePageInfo));
    ARKEON_LAYOUT_VALUE(_Alignof(SavePageInfo));
    ARKEON_LAYOUT_VALUE(offsetof(SavePageInfo, pageID));
    ARKEON_LAYOUT_VALUE(offsetof(SavePageInfo, size));
    ARKEON_LAYOUT_VALUE(offsetof(SavePageInfo, location));
    ARKEON_LAYOUT_VALUE(offsetof(SavePageInfo, checksum));
    ARKEON_LAYOUT_VALUE(offsetof(SavePageInfo, blockID));

    ARKEON_LAYOUT_VALUE(sizeof(SaveCheckFooter));
    ARKEON_LAYOUT_VALUE(_Alignof(SaveCheckFooter));
    ARKEON_LAYOUT_VALUE(offsetof(SaveCheckFooter, signature));
    ARKEON_LAYOUT_VALUE(offsetof(SaveCheckFooter, saveCounter));
    ARKEON_LAYOUT_VALUE(offsetof(SaveCheckFooter, size));
    ARKEON_LAYOUT_VALUE(offsetof(SaveCheckFooter, id));
    ARKEON_LAYOUT_VALUE(offsetof(SaveCheckFooter, checksum));

    ARKEON_LAYOUT_VALUE(SAVE_SECTOR_SIZE);
    ARKEON_LAYOUT_VALUE(SAVE_PAGE_MAX);
    ARKEON_LAYOUT_VALUE(SAVE_BLOCK_ID_MAX);
    ARKEON_LAYOUT_VALUE(SAVE_TABLE_ENTRY_MAX);
    ARKEON_LAYOUT_VALUE(SECTOR_SIGNATURE);
    ARKEON_LAYOUT_VALUE(SECONDARY_FOOTER_SIZE);
    ARKEON_LAYOUT_VALUE(PRIMARY_SECTOR_START);
    ARKEON_LAYOUT_VALUE(BACKUP_SECTOR_START);
#undef ARKEON_LAYOUT_VALUE
}
