#ifndef ARKEON_NITRO_OS_COMMON_CONTEXT_HOST_H
#define ARKEON_NITRO_OS_COMMON_CONTEXT_HOST_H

#include <nitro/types.h>
#include <nitro/cp/context.h>

/*
 * Host-native C OSContext matching the ARM9 NitroSDK v4 field sequence.
 * This is used only for pointers passed between native Platinum C functions.
 * The guest wire image is separately represented by OsContextWire in Rust.
 */
typedef struct OSContext {
    u32 cpsr;
    u32 r[13];
    u32 sp;
    u32 lr;
    u32 pc_plus4;
    u32 sp_svc;
    CPContext cp_context;
} OSContext;

#endif
