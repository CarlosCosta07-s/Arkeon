#include "arkeon_os_arena_abi_probe.h"
#include "arkeon_platinum_heap_init_abi.h"
#include "arkeon_sys_task_abi_probe.h"
#include "arkeon_nns_exp_heap_abi_probe.h"

#include <stddef.h>
#include <stdint.h>


static uint32_t g_platinum_task_calls;

static void platinum_task_probe(SysTask *task, void *param)
{
    (void)task;
    if ((uintptr_t)param == 0x504C4154u) {
        g_platinum_task_calls++;
    }
}

extern int32_t arkeon_platinum_heap_init_block_initialize(
    void *base, size_t capacity, uint32_t template_count,
    uint32_t total_heap_count, size_t *metadata_size_out
);

/*
 * C/Rust integration fixture for the known early InitSystem allocation order.
 * It reserves preSize and heap-init metadata, creates the viable root heaps
 * through Arkeon's NNS-compatible ExpHeap ABI (the 16-byte Debug template
 * correctly remains invalid), then creates the four SysTaskManagers.
 * It is not the original InitSystem callsite and does not execute full OS_Init.
 */
static int32_t probe_platinum_early_system_sequence(void)
{
    static const uint32_t root_heap_sizes[4] = {
        0xD200u, 0x20E00u, 0x10u, 0x10D800u
    };
    static const uint32_t task_capacities[4] = { 160u, 32u, 32u, 4u };
    ArkeonPlatinumHeapInitAbiLayout layout = { 0 };
    ArkeonSystemPrefix system = { 0 };
    SysTaskManager *managers[4] = { NULL, NULL, NULL, NULL };
    void *metadata;
    void *stale_system_heap = NULL;
    void **root_heap_handles;
    uint8_t *root_heap_indices;
    void *root_heap_backings[4] = { NULL, NULL, NULL, NULL };
    size_t initialized_metadata_size = 0;
    uint32_t i;

    Arkeon_ResetHostArenas();
    if (!Arkeon_ConfigurePlatinumMainArena(0x02100000u, 0x023E0000u, 32u)) return -40;
    OS_InitArena();
    if (Arkeon_HostArenaIsInitialized() != 1) return -41;

    /* InitSystem -> InitHeapSystem: digest-derived preSize (worst case 256). */
    if (OS_AllocFromMainArenaLo(256u, 4u) == NULL) return -42;

    if (arkeon_platinum_heap_init_abi_layout(4u, 128u, &layout) !=
        ARKEON_PLATINUM_HEAP_INIT_ABI_OK) return -43;
    metadata = OS_AllocFromMainArenaLo(
        (uint32_t)layout.metadata_size,
        (uint32_t)layout.required_base_alignment
    );
    if (metadata == NULL) return -44;
    if (arkeon_platinum_heap_init_block_initialize(
            metadata, layout.metadata_size, 4u, 128u,
            &initialized_metadata_size) != 0) return -45;
    if (initialized_metadata_size != layout.metadata_size) return -46;

    root_heap_handles = (void **)((uint8_t *)metadata + layout.heap_handles_offset);
    root_heap_indices = (uint8_t *)metadata + layout.heap_indices_offset;
    for (i = 0; i < 4u; i++) {
        root_heap_backings[i] = OS_AllocFromMainArenaLo(root_heap_sizes[i], 4u);
        if (root_heap_backings[i] == NULL) return -47;
        root_heap_handles[i] = NNS_FndCreateExpHeapEx(
            root_heap_backings[i], root_heap_sizes[i], 0u);
        /* Heap_InitSystem assigns each root's logical ID to its template index. */
        root_heap_indices[i] = (uint8_t)i;
        /* Platinum's 16-byte Debug template cannot hold an NNS ExpHeap. */
        if (i == 2u) {
            if (root_heap_handles[i] != NULL) return -56;
        } else if (root_heap_handles[i] == NULL) {
            return -57;
        }
    }

    if (arkeon_nns_exp_heap_c_layout_probe() != 0) return -58;

    /*
     * Exercise the System root as a real NNS handle: both allocation
     * directions, block metadata, resize, free/coalescing and a nested heap.
     */
    {
        void *heap = root_heap_handles[0];
        uint32_t original_free = NNS_FndGetTotalFreeSizeForExpHeap(heap);
        uint32_t invalid_before = (uint32_t)Arkeon_NnsExpHeapInvalidCallCount();
        void *front;
        void *rear;
        void *grouped;
        void *allocator_memory;
        ArkeonNnsFndAllocator allocator = { 0 };
        void *child_backing;
        void *child_heap;
        void *child_allocation;

        if (NNS_FndCheckExpHeap(heap, 0u) == 0) return -59;
        if (NNS_FndGetAllocatableSizeForExpHeapEx(heap, 4) == 0u) return -60;
        /* A heap header itself is outside its own allocatable subrange. */

        front = NNS_FndAllocFromExpHeapEx(heap, 13u, 4);
        if (front == NULL || ((uintptr_t)front & 3u) != 0u) return -62;
        if (NNS_FndGetSizeForMBlockExpHeap(front) != 16u) return -63;
        if (NNS_FndGetAllocDirForMBlockExpHeap(front) != 0u) return -64;
        if (NNS_FndCheckForMBlockExpHeap(front, heap, 0u) == 0) return -65;

        rear = NNS_FndAllocFromExpHeapEx(heap, 37u, -8);
        if (rear == NULL || ((uintptr_t)rear & 7u) != 0u) return -66;
        if (NNS_FndGetSizeForMBlockExpHeap(rear) != 40u) return -67;
        if (NNS_FndGetAllocDirForMBlockExpHeap(rear) != 1u) return -68;

        if (NNS_FndResizeForMBlockExpHeap(heap, front, 31u) != 32u) return -69;
        if (NNS_FndResizeForMBlockExpHeap(heap, front, 9u) != 16u) return -70;
        if (NNS_FndGetSizeForMBlockExpHeap(front) != 16u) return -71;

        if (NNS_FndSetGroupIDForExpHeap(heap, 7u) != 0u) return -72;
        grouped = NNS_FndAllocFromExpHeapEx(heap, 8u, 4);
        if (grouped == NULL || NNS_FndGetGroupIDForMBlockExpHeap(grouped) != 7u) return -73;
        (void)NNS_FndSetGroupIDForExpHeap(heap, 0u);

        /* Platinum's HeapExp_FndInitAllocator path must remain callable. */
        NNS_FndInitAllocatorForExpHeap(&allocator, heap, 4);
        if (allocator.heap != heap || allocator.heapParam1 != 4u) return -85;
        allocator_memory = NNS_FndAllocFromAllocator(&allocator, 19u);
        if (allocator_memory == NULL
            || NNS_FndGetSizeForMBlockExpHeap(allocator_memory) != 24u) return -86;
        NNS_FndFreeToAllocator(&allocator, allocator_memory);

        NNS_FndFreeToExpHeap(heap, front);
        NNS_FndFreeToExpHeap(heap, rear);
        NNS_FndFreeToExpHeap(heap, grouped);
        if (NNS_FndGetTotalFreeSizeForExpHeap(heap) != original_free) return -74;
        if (NNS_FndCheckExpHeap(heap, 0u) == 0) return -75;

        /* Invalid/double free must be rejected without corrupting free lists. */
        NNS_FndFreeToExpHeap(heap, (void *)(uintptr_t)1u);
        if (Arkeon_NnsExpHeapInvalidCallCount() != (uint64_t)invalid_before + 1u) return -76;
        if (NNS_FndGetTotalFreeSizeForExpHeap(heap) != original_free) return -77;

        child_backing = NNS_FndAllocFromExpHeapEx(heap, 1024u, 4);
        if (child_backing == NULL) return -78;
        child_heap = NNS_FndCreateExpHeapEx(child_backing, 1024u, 0u);
        if (child_heap == NULL) return -79;
        child_allocation = NNS_FndAllocFromExpHeapEx(child_heap, 24u, 4);
        if (child_allocation == NULL || NNS_FndFindContainHeap(child_allocation) != child_heap) return -80;
        NNS_FndFreeToExpHeap(child_heap, child_allocation);
        NNS_FndDestroyExpHeap(child_heap);
        NNS_FndFreeToExpHeap(heap, child_backing);
        if (NNS_FndGetTotalFreeSizeForExpHeap(heap) != original_free) return -81;
    }

    /* InitSystem's four manager callsites, in original order. */
    for (i = 0; i < 4u; i++) {
        uint32_t required = SysTaskManager_GetRequiredSize(task_capacities[i]);
        void *block;
        if (required == 0u) return -48;
        block = OS_AllocFromMainArenaLo(required, (uint32_t)_Alignof(SysTaskManager));
        if (block == NULL) return -49;
        managers[i] = SysTaskManager_Init(task_capacities[i], block);
        if (managers[i] == NULL || managers[i]->maxTasks != task_capacities[i]) return -50;
    }

    if (Arkeon_InstallPlatinumSystemTaskManagers(
            &system, managers[0], managers[1], managers[2], managers[3]) == 0) return -51;
    if (system.mainTaskMgr != managers[0] || system.vBlankTaskMgr != managers[1]
        || system.postVBlankTaskMgr != managers[2] || system.printTaskMgr != managers[3]) return -52;

    g_platinum_task_calls = 0;
    if (SysTaskManager_AddTask(
            system.mainTaskMgr, platinum_task_probe,
            (void *)(uintptr_t)0x504C4154u, 1u) == NULL) return -53;
    SysTaskManager_ExecuteTasks(system.mainTaskMgr);
    if (g_platinum_task_calls != 1u) return -54;

    stale_system_heap = root_heap_handles[0];
    if (stale_system_heap == NULL) return -82;
    Arkeon_UnbindSysTaskManagers();
    if (system.mainTaskMgr != NULL || system.vBlankTaskMgr != NULL
        || system.postVBlankTaskMgr != NULL || system.printTaskMgr != NULL) return -55;

    /*
     * Arena teardown must invalidate all NNS handles before releasing their
     * backing. A subsequent API call with a stale handle must fail without
     * dereferencing the freed Main Arena memory.
     */
    Arkeon_ResetHostArenas();
    if (NNS_FndGetTotalFreeSizeForExpHeap(stale_system_heap) != 0u) return -83;
    if (Arkeon_NnsExpHeapInvalidCallCount() != 1u) return -84;
    return 0;
}

int32_t arkeon_os_arena_abi_probe(void)
{
    uint8_t *main_lo;
    uint8_t *main_hi;
    uint8_t *main_ex_hi;
    uint8_t *first;
    uint8_t *second;
    uint8_t *reused;
    uint8_t *high;

    if (probe_platinum_early_system_sequence() != 0) return -38;

    Arkeon_ResetHostArenas();
    if (Arkeon_HostArenaIsInitialized() != 0) return -19;
    if (Arkeon_HostArenaIsConfigured(OS_ARENA_MAIN) != 0) return -20;

    /* OS_InitArena must expose a missing Main backing through diagnostics. */
    OS_InitArena();
    if (Arkeon_HostArenaIsInitialized() != 0) return -21;
    if (Arkeon_HostArenaInvalidCallCount() != 1u) return -22;

    if (!Arkeon_ConfigureHostArena(OS_ARENA_MAIN, 1024, 64)) return -1;
    if (!Arkeon_ConfigureHostArena(OS_ARENA_MAINEX, 512, 64)) return -2;

    if (Arkeon_HostArenaIsConfigured(OS_ARENA_MAIN) != 1) return -23;
    if (Arkeon_HostArenaIsConfigured(OS_ARENA_MAINEX) != 1) return -24;
    if (Arkeon_HostArenaCapacity(OS_ARENA_MAIN) != 1024u) return -25;
    if (Arkeon_HostArenaCapacity(OS_ARENA_MAINEX) != 512u) return -26;
    if (Arkeon_HostArenaCapacity(1u) != 0u) return -27;

    OS_InitArena();
    if (Arkeon_HostArenaIsInitialized() != 1) return -28;
    OS_InitArena(); /* Initialization is idempotent. */
    main_lo = (uint8_t *)OS_GetArenaLo(OS_ARENA_MAIN);
    main_hi = (uint8_t *)OS_GetArenaHi(OS_ARENA_MAIN);
    main_ex_hi = (uint8_t *)OS_GetArenaHi(OS_ARENA_MAINEX);

    if (main_lo == NULL || main_hi == NULL || main_ex_hi == NULL) return -3;
    if ((size_t)(main_hi - main_lo) != 1024u) return -4;
    if (Arkeon_ConfigureHostArena(OS_ARENA_MAIN, 2048, 64) != 0) return -5;
    if (OS_GetArenaLo(1u) != NULL) return -6;
    if (Arkeon_HostArenaInvalidCallCount() != 1u) return -29;

    first = (uint8_t *)OS_AllocFromArenaLo(OS_ARENA_MAIN, 33, 32);
    if (first != main_lo || ((uintptr_t)first & 31u) != 0) return -7;
    if (OS_GetArenaLo(OS_ARENA_MAIN) != first + 64) return -8;

    second = (uint8_t *)OS_AllocFromMainArenaLo(17, 16);
    if (second != first + 64 || ((uintptr_t)second & 15u) != 0) return -9;
    if (OS_GetArenaLo(OS_ARENA_MAIN) != second + 32) return -10;

    OS_SetArenaLo(OS_ARENA_MAIN, second);
    if (OS_GetArenaLo(OS_ARENA_MAIN) != second) return -11;
    reused = (uint8_t *)OS_AllocFromArenaLo(OS_ARENA_MAIN, 16, 16);
    if (reused != second) return -12;

    high = (uint8_t *)OS_AllocFromMainExArenaHi(33, 32);
    if (high != main_ex_hi - 64 || ((uintptr_t)high & 31u) != 0) return -13;
    if (OS_GetArenaHi(OS_ARENA_MAINEX) != high) return -14;
    OS_SetArenaHi(OS_ARENA_MAINEX, main_ex_hi);
    if (OS_GetArenaHi(OS_ARENA_MAINEX) != main_ex_hi) return -15;

    if (OS_AllocFromArenaLo(OS_ARENA_MAIN, 2048, 4) != NULL) return -16;
    if (OS_GetArenaLo(OS_ARENA_MAIN) != reused + 16) return -17;
    if (Arkeon_HostArenaInvalidCallCount() != 2u) return -30;

    Arkeon_ResetHostArenas();
    if (OS_GetArenaLo(OS_ARENA_MAIN) != NULL) return -18;
    if (Arkeon_HostArenaIsInitialized() != 0) return -31;
    if (Arkeon_HostArenaIsConfigured(OS_ARENA_MAIN) != 0) return -32;
    if (Arkeon_HostArenaInvalidCallCount() != 0u) return -33;
    return 0;
}
