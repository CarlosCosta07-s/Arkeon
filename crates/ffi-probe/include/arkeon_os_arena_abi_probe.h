#ifndef ARKEON_OS_ARENA_ABI_PROBE_H
#define ARKEON_OS_ARENA_ABI_PROBE_H

#include <stdint.h>

#define OS_ARENA_MAIN 0u
#define OS_ARENA_MAINEX 2u

int32_t Arkeon_ConfigureHostArena(uint32_t arena_id, uint32_t capacity,
                                  uint32_t base_alignment);
int32_t Arkeon_ConfigurePlatinumMainArena(uint32_t main_arena_low,
                                          uint32_t main_arena_high,
                                          uint32_t base_alignment);
void Arkeon_ResetHostArenas(void);
int32_t Arkeon_HostArenaIsConfigured(uint32_t arena_id);
int32_t Arkeon_HostArenaIsInitialized(void);
uint32_t Arkeon_HostArenaCapacity(uint32_t arena_id);
uint64_t Arkeon_HostArenaInvalidCallCount(void);
void OS_InitArena(void);
void OS_InitArenaEx(void);
void OS_EnableMainExArena(void);
void OS_DisableMainExArena(void);
void *OS_GetArenaLo(uint32_t arena_id);
void *OS_GetArenaHi(uint32_t arena_id);
void OS_SetArenaLo(uint32_t arena_id, void *new_low);
void OS_SetArenaHi(uint32_t arena_id, void *new_high);
void *OS_AllocFromArenaLo(uint32_t arena_id, uint32_t size, uint32_t alignment);
void *OS_AllocFromArenaHi(uint32_t arena_id, uint32_t size, uint32_t alignment);
void *OS_AllocFromMainArenaLo(uint32_t size, uint32_t alignment);
void *OS_AllocFromMainExArenaHi(uint32_t size, uint32_t alignment);

int32_t arkeon_os_arena_abi_probe(void);

#endif
