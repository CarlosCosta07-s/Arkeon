#ifndef ARKEON_NITRO_MATH_CRC_H
#define ARKEON_NITRO_MATH_CRC_H

#include <nitro/types.h>

/*
 * NitroSDK CRC-16/CCITT lookup table.
 *
 * The SDK table contains 256 16-bit entries. Keep this exact storage size:
 * Platinum allocates it with sizeof(MATHCRC16Table) from HEAP_ID_SYSTEM.
 */
typedef struct MATHCRC16Table {
    u16 entries[256];
} MATHCRC16Table;

void MATH_CRC16CCITTInitTable(MATHCRC16Table *table);
u16 MATH_CalcCRC16CCITT(MATHCRC16Table *table, const void *data, u32 data_length);

#endif
