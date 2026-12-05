#include "arkeon_os_lock_abi_probe.h"

size_t arkeon_os_lock_word_size(void)
{
    return sizeof(ArkeonNitroOsLockWord);
}

size_t arkeon_os_lock_word_alignment(void)
{
    return _Alignof(ArkeonNitroOsLockWord);
}

size_t arkeon_os_lock_flag_offset(void)
{
    return offsetof(ArkeonNitroOsLockWord, lock_flag);
}

size_t arkeon_os_lock_owner_id_offset(void)
{
    return offsetof(ArkeonNitroOsLockWord, owner_id);
}

size_t arkeon_os_lock_extension_offset(void)
{
    return offsetof(ArkeonNitroOsLockWord, extension);
}

size_t arkeon_os_system_work_size(void)
{
    return sizeof(ArkeonNitroOsSystemWork);
}

size_t arkeon_os_system_work_alignment(void)
{
    return _Alignof(ArkeonNitroOsSystemWork);
}

size_t arkeon_os_system_work_pxi_signal_offset(void)
{
    return offsetof(ArkeonNitroOsSystemWork, pxi_signal_parameters);
}

size_t arkeon_os_system_work_pxi_checker_offset(void)
{
    return offsetof(ArkeonNitroOsSystemWork, pxi_handle_checker);
}

size_t arkeon_os_system_work_lock_id_main_offset(void)
{
    return offsetof(ArkeonNitroOsSystemWork, lock_id_flags_mainp);
}

size_t arkeon_os_system_work_lock_id_sub_offset(void)
{
    return offsetof(ArkeonNitroOsSystemWork, lock_id_flags_subp);
}

size_t arkeon_os_system_work_lock_vram_c_offset(void)
{
    return offsetof(ArkeonNitroOsSystemWork, lock_vram_c);
}

size_t arkeon_os_system_work_lock_card_offset(void)
{
    return offsetof(ArkeonNitroOsSystemWork, lock_card);
}

size_t arkeon_os_system_work_lock_cartridge_offset(void)
{
    return offsetof(ArkeonNitroOsSystemWork, lock_cartridge);
}

size_t arkeon_os_system_work_lock_init_offset(void)
{
    return offsetof(ArkeonNitroOsSystemWork, lock_init);
}

size_t arkeon_os_system_work_command_area_offset(void)
{
    return offsetof(ArkeonNitroOsSystemWork, command_area);
}
