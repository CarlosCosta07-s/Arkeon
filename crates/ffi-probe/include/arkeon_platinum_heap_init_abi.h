#ifndef ARKEON_PLATINUM_HEAP_INIT_ABI_H
#define ARKEON_PLATINUM_HEAP_INIT_ABI_H

#include <stddef.h>
#include <stdint.h>

typedef struct ArkeonPlatinumHeapInitAbiLayout {
    uint32_t usable_heap_slots;
    uint32_t logical_heap_count;
    size_t pointer_size;
    size_t required_base_alignment;
    size_t heap_handles_offset;
    size_t heap_handles_bytes;
    size_t parent_heap_handles_offset;
    size_t parent_heap_handles_bytes;
    size_t subheap_raw_pointers_offset;
    size_t subheap_raw_pointers_bytes;
    size_t allocation_counts_offset;
    size_t allocation_counts_bytes;
    size_t heap_indices_offset;
    size_t heap_indices_bytes;
    size_t metadata_size;
} ArkeonPlatinumHeapInitAbiLayout;

enum {
    ARKEON_PLATINUM_HEAP_INIT_ABI_OK = 0,
    ARKEON_PLATINUM_HEAP_INIT_ABI_INVALID = -1,
    ARKEON_PLATINUM_HEAP_INIT_ABI_OVERFLOW = -2
};

/*
 * Measures the five contiguous arrays used by Heap_InitSystem.
 * Formula audited against pret/pokeplatinum at
 * 79f40c44924565dc1e88a498db9728f633dabe01 (src/heap.c).
 * This fixture reports the current C target's pointer ABI; it does not
 * allocate NNS heaps or reproduce proprietary NitroSystem internals.
 */
int32_t arkeon_platinum_heap_init_abi_layout(
    uint32_t template_count,
    uint32_t total_heap_count,
    ArkeonPlatinumHeapInitAbiLayout *layout
);

#endif
