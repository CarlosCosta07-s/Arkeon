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
