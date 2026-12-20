#ifndef ARKEON_POKEPLATINUM_FIELD_SYSTEM_LAYOUT_SHIM_H
#define ARKEON_POKEPLATINUM_FIELD_SYSTEM_LAYOUT_SHIM_H

/* Also satisfy the exact guard used by the pinned upstream header. */
#ifndef POKEPLATINUM_FIELD_SYSTEM_STRUCT_H
#define POKEPLATINUM_FIELD_SYSTEM_STRUCT_H
#endif

/*
 * SaveTable size-probe include shim.
 *
 * In the pinned Platinum header, struct_defs/special_encounter.h includes
 * field/field_system.h solely to obtain NUM_HONEY_TREES for the persisted
 * PlayerHoneyTreeStates array. The upstream value is 21. The full FieldSystem
 * definition is transient and is not embedded in SpecialEncounter.
 *
 * This header is only selected by the isolated size-probe include path. It is
 * not a replacement for the real field system API and must not be used by
 * game/runtime compilation.
 */
#define NUM_HONEY_TREES 21

#endif
