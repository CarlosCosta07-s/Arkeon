/*
 * Isolated storage for the original Platinum System global.
 *
 * The implementation functions are compiled separately from system.c.
 * Keeping this data symbol in its own archive member lets save initializers
 * reference gSystem without linking the full system runtime and its Nitro services.
 */
#include <nitro.h>
#include "system.h"

System gSystem;
