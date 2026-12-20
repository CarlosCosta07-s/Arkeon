#include <stddef.h>

typedef void (*ArkeonSystemCallback)(void *);
typedef void (*ArkeonSystemUnknownCallback)(void);

typedef struct ArkeonPlatinumSystemTaskPrefixProbe {
    ArkeonSystemCallback vblank_callback;
    void *vblank_callback_data;
    ArkeonSystemCallback hblank_callback;
    void *hblank_callback_data;
    ArkeonSystemUnknownCallback dummy_callback_10;
    ArkeonSystemUnknownCallback dummy_callback_14;
    void *main_task_mgr;
    void *vblank_task_mgr;
    void *post_vblank_task_mgr;
    void *print_task_mgr;
} ArkeonPlatinumSystemTaskPrefixProbe;

size_t arkeon_system_prefix_probe_size(void)
{
    return sizeof(ArkeonPlatinumSystemTaskPrefixProbe);
}

size_t arkeon_system_prefix_probe_alignment(void)
{
    return _Alignof(ArkeonPlatinumSystemTaskPrefixProbe);
}

#define ARKEON_SYSTEM_PREFIX_OFFSET(name) \
    size_t arkeon_system_prefix_probe_offset_##name(void) \
    { \
        return offsetof(ArkeonPlatinumSystemTaskPrefixProbe, name); \
    }

ARKEON_SYSTEM_PREFIX_OFFSET(vblank_callback)
ARKEON_SYSTEM_PREFIX_OFFSET(vblank_callback_data)
ARKEON_SYSTEM_PREFIX_OFFSET(hblank_callback)
ARKEON_SYSTEM_PREFIX_OFFSET(hblank_callback_data)
ARKEON_SYSTEM_PREFIX_OFFSET(dummy_callback_10)
ARKEON_SYSTEM_PREFIX_OFFSET(dummy_callback_14)
ARKEON_SYSTEM_PREFIX_OFFSET(main_task_mgr)
ARKEON_SYSTEM_PREFIX_OFFSET(vblank_task_mgr)
ARKEON_SYSTEM_PREFIX_OFFSET(post_vblank_task_mgr)
ARKEON_SYSTEM_PREFIX_OFFSET(print_task_mgr)
