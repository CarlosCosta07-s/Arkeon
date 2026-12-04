#ifndef ARKEON_POKEPLATINUM_HEAP_SHIM_H
#define ARKEON_POKEPLATINUM_HEAP_SHIM_H

#include <stdint.h>

#include "constants/heap.h"

void *Heap_Alloc(u32 heapID, u32 size);
void Heap_Free(void *pointer);

#endif
