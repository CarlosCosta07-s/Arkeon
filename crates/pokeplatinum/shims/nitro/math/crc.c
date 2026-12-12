/*
 * Arkeon host implementation of the NitroSDK CRC16 table primitives.
 *
 * This supplies only the SDK service boundary. Platinum's CalcCRC16Checksum
 * and InitCRC16Table bodies are extracted unchanged from the pinned upstream
 * math_util.c and call these functions through the Nitro ABI.
 */
#include <nitro/math/crc.h>

#include <stddef.h>

_Static_assert(sizeof(MATHCRC16Table) == 512,
               "Nitro MATHCRC16Table must contain 256 u16 entries");

void MATH_CRC16CCITTInitTable(MATHCRC16Table *table)
{
    if (table == NULL) {
        return;
    }

    for (u32 index = 0; index < 256; index++) {
        u16 crc = (u16)(index << 8);
        for (u32 bit = 0; bit < 8; bit++) {
            if ((crc & 0x8000u) != 0) {
                crc = (u16)((crc << 1) ^ 0x1021u);
            } else {
                crc = (u16)(crc << 1);
            }
        }
        table->entries[index] = crc;
    }
}

u16 MATH_CalcCRC16CCITT(MATHCRC16Table *table, const void *data, u32 data_length)
{
    const u8 *bytes = (const u8 *)data;
    u16 crc = 0xFFFFu;

    if (table == NULL || (data == NULL && data_length != 0)) {
        return 0;
    }

    for (u32 index = 0; index < data_length; index++) {
        u8 table_index = (u8)((crc >> 8) ^ bytes[index]);
        crc = (u16)((crc << 8) ^ table->entries[table_index]);
    }

    return crc;
}
