#include "arkeon_platinum_heap_init_abi.h"

#include <limits.h>
#include <string.h>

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

int32_t arkeon_platinum_heap_init_abi_layout(
    uint32_t template_count,
    uint32_t total_heap_count,
    ArkeonPlatinumHeapInitAbiLayout *layout
)
{
    uint32_t usable;
    uint32_t logical_count;
    size_t pointer_size = sizeof(void *);
    size_t cursor = 0;
    size_t handles_bytes;
    size_t parent_bytes;
    size_t subheap_bytes;
    size_t counts_bytes;

    if (layout == NULL) {
        return ARKEON_PLATINUM_HEAP_INIT_ABI_INVALID;
    }
    memset(layout, 0, sizeof(*layout));

    if (template_count > UINT32_MAX - 24U) {
        return ARKEON_PLATINUM_HEAP_INIT_ABI_OVERFLOW;
    }
    usable = template_count + 24U;
    if (usable > UINT8_MAX) {
        return ARKEON_PLATINUM_HEAP_INIT_ABI_INVALID;
    }

    logical_count = total_heap_count < usable ? usable : total_heap_count;
    if (logical_count > UINT16_MAX || logical_count <= usable) {
        /* The source writes heapIdxs[usable] as a sentinel. */
        return ARKEON_PLATINUM_HEAP_INIT_ABI_INVALID;
    }

    if (!multiply_size((size_t)usable + 1U, pointer_size, &handles_bytes)
        || !multiply_size((size_t)usable, pointer_size, &parent_bytes)
        || !multiply_size((size_t)usable, pointer_size, &subheap_bytes)
        || !multiply_size((size_t)logical_count, sizeof(uint16_t), &counts_bytes)) {
        return ARKEON_PLATINUM_HEAP_INIT_ABI_OVERFLOW;
    }

    layout->usable_heap_slots = usable;
    layout->logical_heap_count = logical_count;
    layout->pointer_size = pointer_size;
    layout->required_base_alignment =
        _Alignof(void *) > 4U ? _Alignof(void *) : 4U;

    layout->heap_handles_offset = cursor;
    layout->heap_handles_bytes = handles_bytes;
    if (!add_size(cursor, handles_bytes, &cursor)) {
        return ARKEON_PLATINUM_HEAP_INIT_ABI_OVERFLOW;
    }

    layout->parent_heap_handles_offset = cursor;
    layout->parent_heap_handles_bytes = parent_bytes;
    if (!add_size(cursor, parent_bytes, &cursor)) {
        return ARKEON_PLATINUM_HEAP_INIT_ABI_OVERFLOW;
    }

    layout->subheap_raw_pointers_offset = cursor;
    layout->subheap_raw_pointers_bytes = subheap_bytes;
    if (!add_size(cursor, subheap_bytes, &cursor)) {
        return ARKEON_PLATINUM_HEAP_INIT_ABI_OVERFLOW;
    }

    layout->allocation_counts_offset = cursor;
    layout->allocation_counts_bytes = counts_bytes;
    if (!add_size(cursor, counts_bytes, &cursor)) {
        return ARKEON_PLATINUM_HEAP_INIT_ABI_OVERFLOW;
    }

    layout->heap_indices_offset = cursor;
    layout->heap_indices_bytes = (size_t)logical_count;
    if (!add_size(cursor, layout->heap_indices_bytes, &cursor)) {
        return ARKEON_PLATINUM_HEAP_INIT_ABI_OVERFLOW;
    }

    layout->metadata_size = cursor;
    return ARKEON_PLATINUM_HEAP_INIT_ABI_OK;
}
