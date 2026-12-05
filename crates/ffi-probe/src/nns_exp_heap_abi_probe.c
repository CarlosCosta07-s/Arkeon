#include "arkeon_nns_exp_heap_abi_probe.h"

#include <stddef.h>
#include <stdint.h>

extern int32_t Arkeon_NnsExpHeapLayout(size_t *values, size_t capacity);

int32_t arkeon_nns_exp_heap_c_layout_probe(void)
{
    size_t rust_layout[31] = { 0 };
    const size_t c_layout[21] = {
        sizeof(ArkeonNnsFndHeapHead),
        _Alignof(ArkeonNnsFndHeapHead),
        offsetof(ArkeonNnsFndHeapHead, signature),
        offsetof(ArkeonNnsFndHeapHead, link),
        offsetof(ArkeonNnsFndHeapHead, childList),
        offsetof(ArkeonNnsFndHeapHead, heapStart),
        offsetof(ArkeonNnsFndHeapHead, heapEnd),
        offsetof(ArkeonNnsFndHeapHead, attribute),
        sizeof(ArkeonNnsExpHeapHead),
        _Alignof(ArkeonNnsExpHeapHead),
        offsetof(ArkeonNnsExpHeapHead, freeList),
        offsetof(ArkeonNnsExpHeapHead, usedList),
        offsetof(ArkeonNnsExpHeapHead, groupID),
        offsetof(ArkeonNnsExpHeapHead, feature),
        sizeof(ArkeonNnsExpMemBlockHead),
        _Alignof(ArkeonNnsExpMemBlockHead),
        offsetof(ArkeonNnsExpMemBlockHead, signature),
        offsetof(ArkeonNnsExpMemBlockHead, attribute),
        offsetof(ArkeonNnsExpMemBlockHead, blockSize),
        offsetof(ArkeonNnsExpMemBlockHead, prev),
        offsetof(ArkeonNnsExpMemBlockHead, next),
        sizeof(ArkeonNnsFndAllocatorFunc),
        _Alignof(ArkeonNnsFndAllocatorFunc),
        offsetof(ArkeonNnsFndAllocatorFunc, alloc),
        offsetof(ArkeonNnsFndAllocatorFunc, free),
        sizeof(ArkeonNnsFndAllocator),
        _Alignof(ArkeonNnsFndAllocator),
        offsetof(ArkeonNnsFndAllocator, funcs),
        offsetof(ArkeonNnsFndAllocator, heap),
        offsetof(ArkeonNnsFndAllocator, heapParam1),
        offsetof(ArkeonNnsFndAllocator, heapParam2)
    };

    if (Arkeon_NnsExpHeapLayout(rust_layout, 31) != 0) {
        return -1;
    }
    for (size_t i = 0; i < 31; i++) {
        if (rust_layout[i] != c_layout[i]) {
            return (int32_t)(i + 1);
        }
    }
    return 0;
}
