#ifndef ARKEON_POKEPLATINUM_HEAP_SHIM_H
#define ARKEON_POKEPLATINUM_HEAP_SHIM_H

#include <stdint.h>
#include <nitro.h>
#include <nnsys.h>

#include "constants/heap.h"

typedef struct HeapParam {
    u32 size;
    OSArenaId arena;
} HeapParam;

/*
 * Declarations mirror the Platinum-facing heap surface. They are not
 * implementations; the existing Rust PlatinumHeapRuntime owns the host
 * allocations and will be bound to these calls in the runtime integration.
 */
void Heap_InitSystem(const HeapParam *templates, u32 template_count,
                     u32 total_heap_count, u32 pre_size);
BOOL Heap_Create(enum HeapID parent, enum HeapID child, u32 size);
BOOL Heap_CreateAtEnd(enum HeapID parent, enum HeapID child, u32 size);
void Heap_Destroy(enum HeapID heap_id);
void *Heap_Alloc(u32 heap_id, u32 size);
void *Heap_AllocAtEnd(u32 heap_id, u32 size);
void Heap_Free(void *pointer);
void Heap_FreeExplicit(u32 heap_id, void *pointer);
u32 HeapExp_FndGetTotalFreeSize(u32 heap_id);
void HeapExp_FndInitAllocator(NNSFndAllocator *allocator, u32 heap_id, int alignment);
void Heap_Realloc(void *pointer, u32 new_size);

#endif
