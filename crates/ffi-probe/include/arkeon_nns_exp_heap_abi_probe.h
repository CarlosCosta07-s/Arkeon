#ifndef ARKEON_NNS_EXP_HEAP_ABI_PROBE_H
#define ARKEON_NNS_EXP_HEAP_ABI_PROBE_H

#include <stddef.h>
#include <stdint.h>

typedef struct ArkeonNnsFndLink {
    void *prevObject;
    void *nextObject;
} ArkeonNnsFndLink;

typedef struct ArkeonNnsFndList {
    void *headObject;
    void *tailObject;
    uint16_t numObjects;
    uint16_t offset;
} ArkeonNnsFndList;

typedef struct ArkeonNnsFndHeapHead {
    uint32_t signature;
    ArkeonNnsFndLink link;
    ArkeonNnsFndList childList;
    void *heapStart;
    void *heapEnd;
    uint32_t attribute;
} ArkeonNnsFndHeapHead;

typedef struct ArkeonNnsExpBlockList {
    void *head;
    void *tail;
} ArkeonNnsExpBlockList;

typedef struct ArkeonNnsExpHeapHead {
    ArkeonNnsExpBlockList freeList;
    ArkeonNnsExpBlockList usedList;
    uint16_t groupID;
    uint16_t feature;
} ArkeonNnsExpHeapHead;

typedef struct ArkeonNnsExpMemBlockHead {
    uint16_t signature;
    uint16_t attribute;
    uint32_t blockSize;
    void *prev;
    void *next;
} ArkeonNnsExpMemBlockHead;

typedef struct ArkeonNnsFndAllocator ArkeonNnsFndAllocator;
typedef void *(*ArkeonNnsFndAllocatorAllocFn)(ArkeonNnsFndAllocator *allocator, uint32_t size);
typedef void (*ArkeonNnsFndAllocatorFreeFn)(ArkeonNnsFndAllocator *allocator, void *memory);

typedef struct ArkeonNnsFndAllocatorFunc {
    ArkeonNnsFndAllocatorAllocFn alloc;
    ArkeonNnsFndAllocatorFreeFn free;
} ArkeonNnsFndAllocatorFunc;

struct ArkeonNnsFndAllocator {
    const ArkeonNnsFndAllocatorFunc *funcs;
    void *heap;
    uint32_t heapParam1;
    uint32_t heapParam2;
};


/* C layout indices 0..30 are compared with Rust repr(C) structures. */
int32_t arkeon_nns_exp_heap_c_layout_probe(void);

/* Arkeon's original host implementation of the Platinum-used NNS API surface. */
void *NNS_FndCreateExpHeapEx(void *startAddress, uint32_t size, uint16_t optFlag);
void NNS_FndDestroyExpHeap(void *heap);
void *NNS_FndAllocFromExpHeapEx(void *heap, uint32_t size, int alignment);
void NNS_FndFreeToExpHeap(void *heap, void *memBlock);
uint32_t NNS_FndResizeForMBlockExpHeap(void *heap, void *memBlock, uint32_t size);
uint32_t NNS_FndGetTotalFreeSizeForExpHeap(void *heap);
uint32_t NNS_FndGetAllocatableSizeForExpHeapEx(void *heap, int alignment);
uint16_t NNS_FndSetAllocModeForExpHeap(void *heap, uint16_t mode);
uint16_t NNS_FndGetAllocModeForExpHeap(void *heap);
uint16_t NNS_FndSetGroupIDForExpHeap(void *heap, uint16_t groupID);
uint16_t NNS_FndGetGroupIDForExpHeap(void *heap);
uint32_t NNS_FndGetSizeForMBlockExpHeap(const void *memBlock);
uint16_t NNS_FndGetGroupIDForMBlockExpHeap(const void *memBlock);
uint16_t NNS_FndGetAllocDirForMBlockExpHeap(const void *memBlock);
void *NNS_FndFindContainHeap(const void *memBlock);
int32_t NNS_FndCheckExpHeap(void *heap, uint32_t optFlag);
int32_t NNS_FndCheckForMBlockExpHeap(const void *memBlock, void *heap, uint32_t optFlag);
uint64_t Arkeon_NnsExpHeapInvalidCallCount(void);

typedef struct ArkeonPlatinumHeapParam {
    uint32_t size;
    uint32_t arena;
} ArkeonPlatinumHeapParam;

void Heap_InitSystem(const ArkeonPlatinumHeapParam *templates,
                     uint32_t template_count,
                     uint32_t total_num_heaps,
                     uint32_t pre_size);
int32_t Arkeon_PlatinumHeapIsInitialized(void);
uint64_t Arkeon_PlatinumHeapErrorCount(void);
void *Arkeon_PlatinumHeapHandle(uint32_t heap_id);
int32_t Heap_Create(uint32_t parent, uint32_t child, uint32_t size);
int32_t Heap_CreateAtEnd(uint32_t parent, uint32_t child, uint32_t size);
void Heap_Destroy(uint32_t heap_id);
void *Heap_Alloc(uint32_t heap_id, uint32_t size);
void *Heap_AllocAtEnd(uint32_t heap_id, uint32_t size);
void Heap_Free(void *memory);
void Heap_FreeExplicit(uint32_t heap_id, void *memory);
uint32_t HeapExp_FndGetTotalFreeSize(uint32_t heap_id);
void HeapExp_FndInitAllocator(ArkeonNnsFndAllocator *allocator,
                              uint32_t heap_id, int alignment);
void Heap_Realloc(void *memory, uint32_t new_size);
int32_t GF_heap_c_dummy_return_true(uint32_t heap_id);

int32_t Arkeon_NnsExpHeapCanDestroy(void *heap);
void NNS_FndInitAllocatorForExpHeap(ArkeonNnsFndAllocator *allocator, void *heap, int alignment);
void *NNS_FndAllocFromAllocator(ArkeonNnsFndAllocator *allocator, uint32_t size);
void NNS_FndFreeToAllocator(ArkeonNnsFndAllocator *allocator, void *memory);

#endif
