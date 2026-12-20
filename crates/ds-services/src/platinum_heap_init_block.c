#include <stddef.h>
#include <stdint.h>
#include <limits.h>

enum {
    ARKEON_HEAP_INIT_BLOCK_OK = 0,
    ARKEON_HEAP_INIT_BLOCK_INVALID = -1,
    ARKEON_HEAP_INIT_BLOCK_OVERFLOW = -2,
    ARKEON_HEAP_INIT_BLOCK_MISMATCH = -3
};

typedef struct HeapInitBlockOffsets {
    size_t heap_handles;
    size_t parent_heap_handles;
    size_t subheap_raw_pointers;
    size_t allocation_counts;
    size_t heap_indices;
    size_t metadata_size;
} HeapInitBlockOffsets;

static int multiply_size(size_t left, size_t right, size_t *result)
{
    if (right != 0 && left > SIZE_MAX / right) {
        return 0;
    }
    *result = left * right;
    return 1;
}

static int add_size(size_t left, size_t right, size_t *result)
{
    if (left > SIZE_MAX - right) {
        return 0;
    }
    *result = left + right;
    return 1;
}

static int calculate_offsets(
    uint32_t template_count,
    uint32_t total_heap_count,
    HeapInitBlockOffsets *offsets,
    uint32_t *usable_out,
    uint32_t *logical_out
)
{
    uint32_t usable;
    uint32_t logical;
    size_t handles_bytes;
    size_t parent_bytes;
    size_t subheap_bytes;
    size_t counts_bytes;
    size_t cursor = 0;

    if (template_count > UINT32_MAX - 24U) {
        return ARKEON_HEAP_INIT_BLOCK_OVERFLOW;
    }
    usable = template_count + 24U;
    if (usable > UINT8_MAX) {
        return ARKEON_HEAP_INIT_BLOCK_INVALID;
    }

    logical = total_heap_count < usable ? usable : total_heap_count;
    if (logical > UINT16_MAX || logical <= usable) {
        return ARKEON_HEAP_INIT_BLOCK_INVALID;
    }

    if (!multiply_size((size_t)usable + 1U, sizeof(void *), &handles_bytes)
        || !multiply_size((size_t)usable, sizeof(void *), &parent_bytes)
        || !multiply_size((size_t)usable, sizeof(void *), &subheap_bytes)
        || !multiply_size((size_t)logical, sizeof(uint16_t), &counts_bytes)) {
        return ARKEON_HEAP_INIT_BLOCK_OVERFLOW;
    }

    offsets->heap_handles = cursor;
    if (!add_size(cursor, handles_bytes, &cursor)) {
        return ARKEON_HEAP_INIT_BLOCK_OVERFLOW;
    }
    offsets->parent_heap_handles = cursor;
    if (!add_size(cursor, parent_bytes, &cursor)) {
        return ARKEON_HEAP_INIT_BLOCK_OVERFLOW;
    }
    offsets->subheap_raw_pointers = cursor;
    if (!add_size(cursor, subheap_bytes, &cursor)) {
        return ARKEON_HEAP_INIT_BLOCK_OVERFLOW;
    }
    offsets->allocation_counts = cursor;
    if (!add_size(cursor, counts_bytes, &cursor)) {
        return ARKEON_HEAP_INIT_BLOCK_OVERFLOW;
    }
    offsets->heap_indices = cursor;
    if (!add_size(cursor, (size_t)logical, &cursor)) {
        return ARKEON_HEAP_INIT_BLOCK_OVERFLOW;
    }
    offsets->metadata_size = cursor;
    *usable_out = usable;
    *logical_out = logical;
    return ARKEON_HEAP_INIT_BLOCK_OK;
}

static int valid_base(const void *base, size_t capacity, size_t required)
{
    size_t alignment = _Alignof(void *) > 4U ? _Alignof(void *) : 4U;

    if (base == NULL || capacity < required) {
        return 0;
    }
    return ((uintptr_t)base % alignment) == 0;
}

/*
 * Initialize the physical five-array block. Pointer slots are assigned C NULL
 * values. Root NNS handles remain unbound until a real NNS backend exists.
 */
int32_t arkeon_platinum_heap_init_block_initialize(
    void *base,
    size_t capacity,
    uint32_t template_count,
    uint32_t total_heap_count,
    size_t *metadata_size_out
)
{
    HeapInitBlockOffsets offsets;
    uint32_t usable;
    uint32_t logical;
    uint32_t i;
    int status;
    uint8_t *bytes = (uint8_t *)base;
    void **heap_handles;
    void **parent_handles;
    void **subheap_pointers;
    uint16_t *allocation_counts;
    uint8_t *heap_indices;

    if (metadata_size_out == NULL) {
        return ARKEON_HEAP_INIT_BLOCK_INVALID;
    }
    *metadata_size_out = 0;

    status = calculate_offsets(
        template_count,
        total_heap_count,
        &offsets,
        &usable,
        &logical
    );
    if (status != ARKEON_HEAP_INIT_BLOCK_OK) {
        return status;
    }
    if (!valid_base(base, capacity, offsets.metadata_size)) {
        return ARKEON_HEAP_INIT_BLOCK_INVALID;
    }

    heap_handles = (void **)(bytes + offsets.heap_handles);
    parent_handles = (void **)(bytes + offsets.parent_heap_handles);
    subheap_pointers = (void **)(bytes + offsets.subheap_raw_pointers);
    allocation_counts = (uint16_t *)(bytes + offsets.allocation_counts);
    heap_indices = bytes + offsets.heap_indices;

    for (i = 0; i < usable + 1U; i++) {
        heap_handles[i] = NULL;
    }
    for (i = 0; i < usable; i++) {
        parent_handles[i] = NULL;
        subheap_pointers[i] = NULL;
    }
    for (i = 0; i < logical; i++) {
        allocation_counts[i] = 0;
        heap_indices[i] = (uint8_t)usable;
    }
    for (i = 0; i < template_count; i++) {
        heap_indices[i] = (uint8_t)i;
    }

    *metadata_size_out = offsets.metadata_size;
    return ARKEON_HEAP_INIT_BLOCK_OK;
}

/* Verify the C-visible pointer slots and logical arrays in the same block. */
int32_t arkeon_platinum_heap_init_block_verify(
    const void *base,
    size_t capacity,
    uint32_t template_count,
    uint32_t total_heap_count,
    const uint16_t *expected_counts,
    const uint8_t *expected_indices
)
{
    HeapInitBlockOffsets offsets;
    uint32_t usable;
    uint32_t logical;
    uint32_t i;
    int status;
    const uint8_t *bytes = (const uint8_t *)base;
    void *const *heap_handles;
    void *const *parent_handles;
    void *const *subheap_pointers;
    const uint16_t *allocation_counts;
    const uint8_t *heap_indices;

    status = calculate_offsets(
        template_count,
        total_heap_count,
        &offsets,
        &usable,
        &logical
    );
    if (status != ARKEON_HEAP_INIT_BLOCK_OK) {
        return status;
    }
    if (!valid_base(base, capacity, offsets.metadata_size)
        || expected_counts == NULL
        || expected_indices == NULL) {
        return ARKEON_HEAP_INIT_BLOCK_INVALID;
    }

    heap_handles = (void *const *)(bytes + offsets.heap_handles);
    parent_handles = (void *const *)(bytes + offsets.parent_heap_handles);
    subheap_pointers = (void *const *)(bytes + offsets.subheap_raw_pointers);
    allocation_counts = (const uint16_t *)(bytes + offsets.allocation_counts);
    heap_indices = bytes + offsets.heap_indices;

    for (i = 0; i < usable + 1U; i++) {
        if (heap_handles[i] != NULL) {
            return ARKEON_HEAP_INIT_BLOCK_MISMATCH;
        }
    }
    for (i = 0; i < usable; i++) {
        if (parent_handles[i] != NULL || subheap_pointers[i] != NULL) {
            return ARKEON_HEAP_INIT_BLOCK_MISMATCH;
        }
    }
    for (i = 0; i < logical; i++) {
        if (allocation_counts[i] != expected_counts[i]
            || heap_indices[i] != expected_indices[i]) {
            return ARKEON_HEAP_INIT_BLOCK_MISMATCH;
        }
    }
    return ARKEON_HEAP_INIT_BLOCK_OK;
}
