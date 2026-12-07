#ifndef ARKEON_DS_ADDRESS_H
#define ARKEON_DS_ADDRESS_H

#include <nitro/types.h>

/*
 * Resolve a Nintendo DS guest address through the active Arkeon session.
 *
 * access_size and required_alignment describe the complete C object/access,
 * not merely the first byte. Returns NULL when the active processor/session
 * has no backing for the requested interval, when the interval crosses a
 * non-contiguous VRAM mapping, or when alignment cannot be guaranteed.
 *
 * The returned host pointer is borrowed from the active session. It must not
 * be cached, retained by an asynchronous service, or used after the session's
 * C binding guard ends. MMIO with side effects must use its dedicated service
 * rather than treating the register file as an ordinary pointer-backed object.
 */
void *Arkeon_DsPtr(u32 address, u32 access_size, u32 required_alignment);

#endif /* ARKEON_DS_ADDRESS_H */
