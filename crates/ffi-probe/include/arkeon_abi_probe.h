#ifndef ARKEON_ABI_PROBE_H
#define ARKEON_ABI_PROBE_H

#include <stddef.h>
#include <stdint.h>

typedef struct ArkeonAbiProbeState {
    uint32_t accumulator;
    uint16_t entry_count;
    uint16_t flags;
} ArkeonAbiProbeState;

enum {
    ARKEON_ABI_PROBE_OK = 0,
    ARKEON_ABI_PROBE_OVERFLOW = 1,
    ARKEON_ABI_PROBE_INVALID_ARGUMENT = -1
};

int32_t arkeon_abi_probe_add(
    ArkeonAbiProbeState *state,
    uint32_t amount
);

size_t arkeon_abi_probe_state_size(void);
size_t arkeon_abi_probe_state_alignment(void);
size_t arkeon_abi_probe_accumulator_offset(void);
size_t arkeon_abi_probe_entry_count_offset(void);
size_t arkeon_abi_probe_flags_offset(void);

#endif
