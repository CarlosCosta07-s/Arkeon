/*
 * Isolated bridge injected into the generated host copy of Platinum InitSystem.
 *
 * Keep this in its own translation unit: tests can exercise the C/Rust
 * callback boundary without pulling the full system.c object and its still
 * unresolved Nitro services into the test executable.
 */
#include <nitro.h>
#include <stdlib.h>

#include "system.h"

extern int Arkeon_Pokeplatinum_InvokeSystemTaskManagerBinding(void *system);

void Arkeon_Pokeplatinum_RequireSysTaskManagerBinding(void)
{
    if (Arkeon_Pokeplatinum_InvokeSystemTaskManagerBinding(&gSystem) != 1) {
        abort();
    }
}
