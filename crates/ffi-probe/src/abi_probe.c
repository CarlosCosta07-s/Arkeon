#include "arkeon_abi_probe.h"

#include <limits.h>

_Static_assert(sizeof(ArkeonAbiProbeState) == 8,
               "Arkeon ABI probe state must occupy 8 bytes");
_Static_assert(_Alignof(ArkeonAbiProbeState) == _Alignof(uint32_t),
               "Arkeon ABI probe state alignment changed");
_Static_assert(offsetof(ArkeonAbiProbeState, accumulator) == 0,
               "accumulator offset changed");
_Static_assert(offsetof(ArkeonAbiProbeState, entry_count) == 4,
               "entry_count offset changed");
_Static_assert(offsetof(ArkeonAbiProbeState, flags) == 6,
               "flags offset changed");

int32_t arkeon_abi_probe_add(
    ArkeonAbiProbeState *state,
    uint32_t amount
) {
    if (state == NULL) {
        return ARKEON_ABI_PROBE_INVALID_ARGUMENT;
    }

    if (UINT32_MAX - state->accumulator < amount) {
        return ARKEON_ABI_PROBE_OVERFLOW;
    }

    state->accumulator += amount;
    return ARKEON_ABI_PROBE_OK;
}

size_t arkeon_abi_probe_state_size(void) {
    return sizeof(ArkeonAbiProbeState);
}

size_t arkeon_abi_probe_state_alignment(void) {
    return _Alignof(ArkeonAbiProbeState);
}

size_t arkeon_abi_probe_accumulator_offset(void) {
    return offsetof(ArkeonAbiProbeState, accumulator);
}

size_t arkeon_abi_probe_entry_count_offset(void) {
    return offsetof(ArkeonAbiProbeState, entry_count);
}

size_t arkeon_abi_probe_flags_offset(void) {
    return offsetof(ArkeonAbiProbeState, flags);
}
