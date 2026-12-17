/*
 * Host implementation of the NNS G3D global camera/projection state used by
 * Platinum's original camera.c. These APIs store matrices, as NitroSystem
 * does; they do not pretend to submit geometry commands or render a frame.
 */
#include <limits.h>
#include <stdint.h>
#include <string.h>

#include <nitro.h>
#include <nnsys.h>

enum {
    ARKEON_NNS_PROJECTION_NONE = 0,
    ARKEON_NNS_PROJECTION_PERSPECTIVE = 1,
    ARKEON_NNS_PROJECTION_ORTHOGRAPHIC = 2
};

typedef struct ArkeonNnsG3dGlobalState {
    fx32 view_matrix[16];
    fx32 projection_matrix[16];
    VecFx32 camera_position;
    VecFx32 camera_up;
    VecFx32 camera_target;
    u32 projection_kind;
    u32 generation;
    u32 initialized;
} ArkeonNnsG3dGlobalState;

/* The Platinum game and its NNS global state are serialized by the session. */
static ArkeonNnsG3dGlobalState sNnsGlobalState;

static fx32 wrap_i64(int64_t value)
{
    const u32 low = (u32)(uint64_t)value;
    fx32 result;
    memcpy(&result, &low, sizeof(result));
    return result;
}

static fx32 wrap_add(fx32 left, fx32 right)
{
    return wrap_i64((int64_t)left + (int64_t)right);
}

static fx32 wrap_subtract(fx32 left, fx32 right)
{
    return wrap_i64((int64_t)left - (int64_t)right);
}

static void matrix_identity(fx32 matrix[16])
{
    u32 index;
    memset(matrix, 0, sizeof(fx32) * 16u);
    for (index = 0; index < 4; index++) {
        matrix[index * 4u + index] = FX32_ONE;
    }
}

static void ensure_initialized(void)
{
    if (sNnsGlobalState.initialized != 0) {
        return;
    }
    matrix_identity(sNnsGlobalState.view_matrix);
    matrix_identity(sNnsGlobalState.projection_matrix);
    memset(&sNnsGlobalState.camera_position, 0, sizeof(VecFx32));
    memset(&sNnsGlobalState.camera_up, 0, sizeof(VecFx32));
    memset(&sNnsGlobalState.camera_target, 0, sizeof(VecFx32));
    sNnsGlobalState.projection_kind = ARKEON_NNS_PROJECTION_NONE;
    sNnsGlobalState.generation = 0;
    sNnsGlobalState.initialized = 1;
}

static u64 integer_sqrt_u64(u64 value)
{
    u64 remainder = value;
    u64 root = 0;
    u64 bit = UINT64_C(1) << 62;

    while (bit > remainder) {
        bit >>= 2;
    }
    while (bit != 0) {
        if (remainder >= root + bit) {
            remainder -= root + bit;
            root = (root >> 1) + bit;
        } else {
            root >>= 1;
        }
        bit >>= 2;
    }
    return root;
}

static fx32 vector_length(fx32 x, fx32 y, fx32 z)
{
    const u64 sx = (u64)((int64_t)x * (int64_t)x);
    const u64 sy = (u64)((int64_t)y * (int64_t)y);
    const u64 sz = (u64)((int64_t)z * (int64_t)z);
    const u64 sum = sx + sy + sz;
    const u64 radicand = (sum >> FX32_SHIFT) << FX32_SHIFT;
    const u64 root = integer_sqrt_u64(radicand);

    return root > (u64)INT32_MAX ? INT32_MAX : (fx32)root;
}

static void normalize_vector(fx32 *x, fx32 *y, fx32 *z)
{
    const fx32 length = vector_length(*x, *y, *z);

    if (length == 0) {
        return;
    }
    *x = FX_Div(*x, length);
    *y = FX_Div(*y, length);
    *z = FX_Div(*z, length);
}

static void cross_product(
    fx32 ax, fx32 ay, fx32 az,
    fx32 bx, fx32 by, fx32 bz,
    fx32 *out_x, fx32 *out_y, fx32 *out_z)
{
    *out_x = wrap_subtract(FX_Mul(ay, bz), FX_Mul(az, by));
    *out_y = wrap_subtract(FX_Mul(az, bx), FX_Mul(ax, bz));
    *out_z = wrap_subtract(FX_Mul(ax, by), FX_Mul(ay, bx));
}

static fx32 negative_dot3(
    fx32 ax, fx32 ay, fx32 az,
    fx32 bx, fx32 by, fx32 bz)
{
    const int64_t sum = (int64_t)FX_Mul(ax, bx)
        + (int64_t)FX_Mul(ay, by)
        + (int64_t)FX_Mul(az, bz);
    return wrap_i64(-sum);
}

static void make_frustum(
    fx32 out[16], fx32 top, fx32 bottom, fx32 left, fx32 right,
    fx32 near_clip, fx32 far_clip)
{
    const fx32 dx = wrap_subtract(right, left);
    const fx32 dy = wrap_subtract(top, bottom);
    const fx32 dz = wrap_subtract(far_clip, near_clip);

    if (dx == 0 || dy == 0 || dz == 0) {
        matrix_identity(out);
        return;
    }

    memset(out, 0, sizeof(fx32) * 16u);
    out[0] = FX_Div(wrap_i64((int64_t)2 * near_clip), dx);
    out[5] = FX_Div(wrap_i64((int64_t)2 * near_clip), dy);
    out[8] = FX_Div(wrap_add(right, left), dx);
    out[9] = FX_Div(wrap_add(top, bottom), dy);
    out[10] = -FX_Div(wrap_add(far_clip, near_clip), dz);
    out[11] = -FX32_ONE;
    out[14] = -FX_Div(
        wrap_i64((int64_t)2 * FX_Mul(far_clip, near_clip)), dz);
}

void Arkeon_NNS_G3dGlbReset(void)
{
    memset(&sNnsGlobalState, 0, sizeof(sNnsGlobalState));
    matrix_identity(sNnsGlobalState.view_matrix);
    matrix_identity(sNnsGlobalState.projection_matrix);
    sNnsGlobalState.initialized = 1;
}

void NNS_G3dGlbLookAt(
    const VecFx32 *cameraPosition,
    const VecFx32 *cameraUp,
    const VecFx32 *cameraTarget)
{
    fx32 zx;
    fx32 zy;
    fx32 zz;
    fx32 xx;
    fx32 xy;
    fx32 xz;
    fx32 yx;
    fx32 yy;
    fx32 yz;

    if (cameraPosition == NULL || cameraUp == NULL || cameraTarget == NULL) {
        return;
    }

    ensure_initialized();

    zx = wrap_subtract(cameraPosition->x, cameraTarget->x);
    zy = wrap_subtract(cameraPosition->y, cameraTarget->y);
    zz = wrap_subtract(cameraPosition->z, cameraTarget->z);
    normalize_vector(&zx, &zy, &zz);

    cross_product(
        cameraUp->x, cameraUp->y, cameraUp->z,
        zx, zy, zz,
        &xx, &xy, &xz);
    normalize_vector(&xx, &xy, &xz);
    cross_product(zx, zy, zz, xx, xy, xz, &yx, &yy, &yz);

    sNnsGlobalState.view_matrix[0] = xx;
    sNnsGlobalState.view_matrix[1] = yx;
    sNnsGlobalState.view_matrix[2] = zx;
    sNnsGlobalState.view_matrix[3] = 0;
    sNnsGlobalState.view_matrix[4] = xy;
    sNnsGlobalState.view_matrix[5] = yy;
    sNnsGlobalState.view_matrix[6] = zy;
    sNnsGlobalState.view_matrix[7] = 0;
    sNnsGlobalState.view_matrix[8] = xz;
    sNnsGlobalState.view_matrix[9] = yz;
    sNnsGlobalState.view_matrix[10] = zz;
    sNnsGlobalState.view_matrix[11] = 0;
    sNnsGlobalState.view_matrix[12] = negative_dot3(
        cameraPosition->x, cameraPosition->y, cameraPosition->z,
        xx, xy, xz);
    sNnsGlobalState.view_matrix[13] = negative_dot3(
        cameraPosition->x, cameraPosition->y, cameraPosition->z,
        yx, yy, yz);
    sNnsGlobalState.view_matrix[14] = negative_dot3(
        cameraPosition->x, cameraPosition->y, cameraPosition->z,
        zx, zy, zz);
    sNnsGlobalState.view_matrix[15] = FX32_ONE;

    sNnsGlobalState.camera_position = *cameraPosition;
    sNnsGlobalState.camera_up = *cameraUp;
    sNnsGlobalState.camera_target = *cameraTarget;
    sNnsGlobalState.generation++;
}

void NNS_G3dGlbPerspective(
    fx32 sinFovY,
    fx32 cosFovY,
    fx32 aspectRatio,
    fx32 nearClip,
    fx32 farClip)
{
    fx32 top;
    fx32 right;

    ensure_initialized();
    if (cosFovY == 0) {
        matrix_identity(sNnsGlobalState.projection_matrix);
    } else {
        top = FX_Mul(nearClip, FX_Div(sinFovY, cosFovY));
        right = FX_Mul(top, aspectRatio);
        make_frustum(
            sNnsGlobalState.projection_matrix,
            top, -top, -right, right, nearClip, farClip);
    }
    sNnsGlobalState.projection_kind = ARKEON_NNS_PROJECTION_PERSPECTIVE;
    sNnsGlobalState.generation++;
}

void NNS_G3dGlbOrtho(
    fx32 top,
    fx32 bottom,
    fx32 left,
    fx32 right,
    fx32 nearClip,
    fx32 farClip)
{
    const fx32 dx = wrap_subtract(right, left);
    const fx32 dy = wrap_subtract(top, bottom);
    const fx32 dz = wrap_subtract(farClip, nearClip);
    fx32 *out;

    ensure_initialized();
    out = sNnsGlobalState.projection_matrix;

    if (dx == 0 || dy == 0 || dz == 0) {
        matrix_identity(out);
    } else {
        memset(out, 0, sizeof(fx32) * 16u);
        out[0] = FX_Div(2 * FX32_ONE, dx);
        out[5] = FX_Div(2 * FX32_ONE, dy);
        out[10] = -FX_Div(2 * FX32_ONE, dz);
        out[12] = -FX_Div(wrap_add(right, left), dx);
        out[13] = -FX_Div(wrap_add(top, bottom), dy);
        out[14] = -FX_Div(wrap_add(farClip, nearClip), dz);
        out[15] = FX32_ONE;
    }

    sNnsGlobalState.projection_kind = ARKEON_NNS_PROJECTION_ORTHOGRAPHIC;
    sNnsGlobalState.generation++;
}

int Arkeon_NNS_G3dGlbGetState(
    fx32 viewMatrix[16],
    fx32 projectionMatrix[16],
    fx32 cameraPosition[3],
    fx32 cameraUp[3],
    fx32 cameraTarget[3],
    u32 *projectionKind,
    u32 *generation)
{
    ensure_initialized();

    if (viewMatrix != NULL) {
        memcpy(viewMatrix, sNnsGlobalState.view_matrix, sizeof(sNnsGlobalState.view_matrix));
    }
    if (projectionMatrix != NULL) {
        memcpy(
            projectionMatrix,
            sNnsGlobalState.projection_matrix,
            sizeof(sNnsGlobalState.projection_matrix));
    }
    if (cameraPosition != NULL) {
        cameraPosition[0] = sNnsGlobalState.camera_position.x;
        cameraPosition[1] = sNnsGlobalState.camera_position.y;
        cameraPosition[2] = sNnsGlobalState.camera_position.z;
    }
    if (cameraUp != NULL) {
        cameraUp[0] = sNnsGlobalState.camera_up.x;
        cameraUp[1] = sNnsGlobalState.camera_up.y;
        cameraUp[2] = sNnsGlobalState.camera_up.z;
    }
    if (cameraTarget != NULL) {
        cameraTarget[0] = sNnsGlobalState.camera_target.x;
        cameraTarget[1] = sNnsGlobalState.camera_target.y;
        cameraTarget[2] = sNnsGlobalState.camera_target.z;
    }
    if (projectionKind != NULL) {
        *projectionKind = sNnsGlobalState.projection_kind;
    }
    if (generation != NULL) {
        *generation = sNnsGlobalState.generation;
    }
    return 0;
}
