#ifndef ARKEON_SAVE_PROBE_REGIONAL_POKEDEX_SIZE_H
#define ARKEON_SAVE_PROBE_REGIONAL_POKEDEX_SIZE_H

/*
 * SaveTable size-probe parse shim only.
 *
 * The upstream build generates REGIONAL_DEX_COUNT from the regional-to-national
 * Pokedex archive. That value is not part of the Pokedex save structure layout
 * and is not read by Pokedex_SaveSize(); the probe compiles only the sizeFunc
 * bodies, not regional-dex gameplay logic. The real game build must use the
 * upstream-generated header and must never use this placeholder.
 */
#define REGIONAL_DEX_COUNT 0

#endif
