#ifndef ARKEON_EIDOS_ARC_COMPAT_H
#define ARKEON_EIDOS_ARC_COMPAT_H
#include "port.h"
#ifdef __cplusplus
extern "C" {
#endif
/* Eidos path archives are disabled: Arkeon reads NARC members via its own VFS. */
int arkeon_eidos_arc_open(BwArcFile *arc, const char *rel_path);
void arkeon_eidos_arc_close(BwArcFile *arc);
long arkeon_eidos_arc_read_member(BwArcFile *arc, u32 member, void *dst, u32 dst_size);
long arkeon_eidos_arc_member_size(BwArcFile *arc, u32 member);
#ifdef __cplusplus
}
#endif
#endif
