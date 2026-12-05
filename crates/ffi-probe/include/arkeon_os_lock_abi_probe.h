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

#endif
