#ifndef ARKEON_OS_LOCK_ABI_PROBE_H
#define ARKEON_OS_LOCK_ABI_PROBE_H

#include <stddef.h>
#include <stdint.h>

typedef volatile struct ArkeonNitroOsLockWord {
    uint32_t lock_flag;
    uint16_t owner_id;
    uint16_t extension;
} ArkeonNitroOsLockWord;

size_t arkeon_os_lock_word_size(void);
size_t arkeon_os_lock_word_alignment(void);
size_t arkeon_os_lock_flag_offset(void);
size_t arkeon_os_lock_owner_id_offset(void);
size_t arkeon_os_lock_extension_offset(void);

typedef struct ArkeonNitroOsSystemWork {
    uint8_t boot_check_info[0x20];
    uint32_t reset_parameter;
    uint8_t padding_after_reset[8];
    uint32_t rom_base_offset;
    uint8_t cartridge_module_info[12];
    uint32_t vblank_count;
    uint8_t wireless_boot_buffer[0x40];
    uint8_t nvram_user_info[0x100];
    uint8_t isd_reserved_1[0x20];
    uint8_t arena_info[0x48];
    uint8_t real_time_clock[8];
    uint32_t dma_clear_buffer[4];
    uint8_t rom_header[0x160];
    uint8_t isd_reserved_2[0x20];
    uint32_t pxi_signal_parameters[2];
    uint32_t pxi_handle_checker[2];
    uint32_t mic_last_address;
    uint16_t mic_sampling_data;
    uint16_t wireless_callback_control;
    uint16_t wireless_rssi_pool;
    uint8_t cartridge_module_info_set_once;
    uint8_t cartridge_exists;
    uint32_t component_parameter;
    uint32_t thread_info_mainp;
    uint32_t thread_info_subp;
    uint16_t button_xy;
    uint8_t touch_panel[4];
    uint16_t autoload_sync;
    uint32_t lock_id_flags_mainp[2];
    uint32_t lock_id_flags_subp[2];
    ArkeonNitroOsLockWord lock_vram_c;
    ArkeonNitroOsLockWord lock_vram_d;
    ArkeonNitroOsLockWord lock_wram_block_0;
    ArkeonNitroOsLockWord lock_wram_block_1;
    ArkeonNitroOsLockWord lock_card;
    ArkeonNitroOsLockWord lock_cartridge;
    ArkeonNitroOsLockWord lock_init;
    uint16_t memory_checker_mainp;
    uint16_t memory_checker_subp;
    uint8_t padding_before_command[2];
    uint16_t command_area;
} ArkeonNitroOsSystemWork;

size_t arkeon_os_system_work_size(void);
size_t arkeon_os_system_work_alignment(void);
size_t arkeon_os_system_work_pxi_signal_offset(void);
size_t arkeon_os_system_work_pxi_checker_offset(void);
size_t arkeon_os_system_work_lock_id_main_offset(void);
size_t arkeon_os_system_work_lock_id_sub_offset(void);
size_t arkeon_os_system_work_lock_vram_c_offset(void);
size_t arkeon_os_system_work_lock_card_offset(void);
size_t arkeon_os_system_work_lock_cartridge_offset(void);
size_t arkeon_os_system_work_lock_init_offset(void);
size_t arkeon_os_system_work_command_area_offset(void);

#endif
