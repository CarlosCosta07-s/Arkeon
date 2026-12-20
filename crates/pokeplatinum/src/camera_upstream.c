/*
 * Host wrapper for the original Platinum src/camera.c translation unit.
 * The source body is included unchanged from the pinned pret checkout.
 * Only legacy unused locals/parameters are suppressed for the host build.
 */
#include <nitro.h>

#if defined(__clang__)
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunused-parameter"
#pragma clang diagnostic ignored "-Wunused-variable"
#pragma clang diagnostic ignored "-Wunused-but-set-variable"
#elif defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wunused-parameter"
#pragma GCC diagnostic ignored "-Wunused-variable"
#pragma GCC diagnostic ignored "-Wunused-but-set-variable"
#endif

#include "camera.c"

/*
 * NitroMain starts with fresh C globals after a DS power-on reset. The
 * original camera module stores its active pointer in BSS and initializes
 * gBufferMode to GX_BUFFERMODE_W.
 */
void Arkeon_Pokeplatinum_ResetCameraUnitGlobals(void)
{
    Camera_ClearActive();
    Arkeon_NNS_G3dGlbReset();
    gBufferMode = GX_BUFFERMODE_W;
}

/* Verify the camera globals return to their original power-on state. */
int Arkeon_Pokeplatinum_CameraResetProbe(void)
{
    Camera camera = { 0 };
    gBufferMode = GX_BUFFERMODE_Z;
    Camera_SetAsActive(&camera);
    Arkeon_Pokeplatinum_ResetCameraUnitGlobals();
    return (sActiveCamera == NULL && gBufferMode == GX_BUFFERMODE_W) ? 0 : 1;
}

#if defined(__clang__)
#pragma clang diagnostic pop
#elif defined(__GNUC__)
#pragma GCC diagnostic pop
#endif
