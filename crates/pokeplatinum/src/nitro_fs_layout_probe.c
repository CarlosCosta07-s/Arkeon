/*
 * ABI probe original do Arkeon.
 *
 * Não redefine nem distribui estruturas do NitroSDK: inclui os headers que o
 * próprio build fixado de Platinum declara como dependência e verifica apenas
 * propriedades de layout necessárias à fronteira hospedeira.
 */
#include <stddef.h>

#include <nitro/fs/file.h>
#include <nitro/version.h>

#if !defined(SDK_THREAD_INFINITY)
#error "Platinum requires the NitroSDK thread-infinity profile"
#endif

_Static_assert(SDK_VERSION_MAJOR == 4, "unexpected NitroSDK major version");
_Static_assert(sizeof(void *) == 4, "probe must target the 32-bit DS ABI");
_Static_assert(sizeof(u32) == 4, "Nitro u32 must be 32 bits");
_Static_assert(sizeof(OSThreadQueue) == 8,
               "unexpected NitroSDK OSThreadQueue layout");
_Static_assert(sizeof(FSFileLink) == 8, "unexpected FSFileLink layout");
_Static_assert(sizeof(FSFileID) == 8, "unexpected FSFileID layout");
_Static_assert(sizeof(FSFile) == 0x48, "unexpected Platinum FSFile size");
_Static_assert(_Alignof(FSFile) == 4, "unexpected Platinum FSFile alignment");

_Static_assert(offsetof(FSFile, link) == 0x00, "FSFile.link offset changed");
_Static_assert(offsetof(FSFile, arc) == 0x08, "FSFile.arc offset changed");
_Static_assert(offsetof(FSFile, stat) == 0x0C, "FSFile.stat offset changed");
_Static_assert(offsetof(FSFile, command) == 0x10, "FSFile.command offset changed");
_Static_assert(offsetof(FSFile, error) == 0x14, "FSFile.error offset changed");
_Static_assert(offsetof(FSFile, queue) == 0x18, "FSFile.queue offset changed");
_Static_assert(offsetof(FSFile, prop) == 0x20, "FSFile.prop offset changed");
_Static_assert(offsetof(FSFile, arg) == 0x30, "FSFile.arg offset changed");

typedef struct {
    FSFile file;
    u32 following_field;
} ArkeonFsFileEmbeddingProbe;

_Static_assert(offsetof(ArkeonFsFileEmbeddingProbe, following_field) == 0x48,
               "FSFile embedding size changed");
