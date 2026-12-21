#ifndef ARKEON_POKEPLATINUM_NITRO_HW_ARM9_MMAP_GLOBAL_SHIM_H
#define ARKEON_POKEPLATINUM_NITRO_HW_ARM9_MMAP_GLOBAL_SHIM_H

/*
 * Narrow Nintendo DS ARM9 global memory map values used by the original
 * Platinum opening overlay. These are guest addresses, not host pointers.
 */
/* Physical Nintendo DS screen dimensions (both LCDs). */
#define HW_LCD_WIDTH  256
#define HW_LCD_HEIGHT 192

#define HW_BG_PLTT       0x05000000
#define HW_BG_PLTT_END   0x05000200
#define HW_BG_PLTT_SIZE  (HW_BG_PLTT_END - HW_BG_PLTT)

#define HW_OBJ_PLTT      0x05000200
#define HW_OBJ_PLTT_END  0x05000400

#define HW_DB_BG_PLTT      0x05000400
#define HW_DB_BG_PLTT_END  0x05000600
#define HW_DB_BG_PLTT_SIZE (HW_DB_BG_PLTT_END - HW_DB_BG_PLTT)

#define HW_DB_OBJ_PLTT      0x05000600
#define HW_DB_OBJ_PLTT_END  0x05000800

#endif
