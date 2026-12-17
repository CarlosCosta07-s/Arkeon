/*
 * Narrow ABI probe for the original Platinum Camera API.
 *
 * This exercises only struct/value operations that do not require an active
 * NNS G3D renderer. It does not claim the view/projection pipeline is ready.
 */
#include <nitro.h>
#include "camera.h"

int Arkeon_Pokeplatinum_CameraAbiProbe(void)
{
    Camera source = { 0 };
    Camera destination = { 0 };
    VecFx32 up = { 0x0100, 0x0200, -0x0300 };
    VecFx32 target = { 0x0400, -0x0500, 0x0600 };
    VecFx32 position = { -0x0700, 0x0800, -0x0900 };
    CameraAngle angle = { 0x0100, 0x0200, 0x0300, 0 };

    source.lookAt.position.x = 0x1234;
    source.lookAt.position.y = -0x2345;
    source.lookAt.position.z = 0x3456;
    source.lookAt.target.x = -0x4567;
    source.lookAt.target.y = 0x5678;
    source.lookAt.target.z = -0x6789;
    source.distance = 0x123456;
    source.fovY = 0x2345;
    source.angle = angle;

    Camera_Copy(&source, &destination);
    if (destination.lookAt.position.x != source.lookAt.position.x
        || destination.lookAt.position.y != source.lookAt.position.y
        || destination.lookAt.position.z != source.lookAt.position.z
        || destination.lookAt.target.x != source.lookAt.target.x
        || destination.lookAt.target.y != source.lookAt.target.y
        || destination.lookAt.target.z != source.lookAt.target.z
        || destination.distance != source.distance
        || Camera_GetFOV(&destination) != source.fovY
        || Camera_GetDistance(&destination) != source.distance) {
        return 1;
    }

    Camera_SetUp(&up, &destination);
    Camera_SetTarget(&target, &destination);
    Camera_SetPosition(&position, &destination);
    if (destination.lookAt.up.x != up.x
        || destination.lookAt.up.y != up.y
        || destination.lookAt.up.z != up.z) {
        return 2;
    }

    {
        const VecFx32 actualTarget = Camera_GetTarget(&destination);
        const VecFx32 actualPosition = Camera_GetPosition(&destination);
        const CameraAngle actualAngle = Camera_GetAngle(&destination);
        if (actualTarget.x != target.x || actualTarget.y != target.y || actualTarget.z != target.z
            || actualPosition.x != position.x || actualPosition.y != position.y || actualPosition.z != position.z
            || actualAngle.x != angle.x || actualAngle.y != angle.y || actualAngle.z != angle.z) {
            return 3;
        }
    }

    Camera_TrackTarget(&target, &destination);
    if (destination.targetPos != &target
        || !destination.trackTargetX || !destination.trackTargetY || !destination.trackTargetZ) {
        return 4;
    }

    Camera_ReleaseTarget(&destination);
    if (destination.targetPos != NULL
        || destination.trackTargetX || destination.trackTargetY || destination.trackTargetZ) {
        return 5;
    }

    return 0;
}
