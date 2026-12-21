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
    fx32 base_rotation[9];
    VecFx32 base_translation;
    VecFx32 base_scale;
    VecFx32 camera_position;
    VecFx32 camera_up;
    VecFx32 camera_target;
    fx16 light_vectors[4][3];
    u16 light_colors[4];
    u16 material_diffuse;
    u16 material_ambient;
    u16 material_specular;
    u16 material_emission;
    u32 use_vertex_color;
    u32 use_shininess;
    s32 polygon_light_mask;
    s32 polygon_mode;
    s32 polygon_cull_mode;
    s32 polygon_id;
    s32 polygon_alpha;
    s32 polygon_misc;
    u32 viewport;
    u32 projection_kind;
    u32 generation;
    u32 initialized;
} ArkeonNnsG3dGlobalState;

/* The Platinum game and its NNS global state are serialized by the session. */
static ArkeonNnsG3dGlobalState sNnsGlobalState;

/*
 * NNS geometry helpers use the same indirect DS command ports as the original
 * GX API. The installed callback is process-wide but stateless: its Rust
 * implementation resolves the active GuestMemorySession through thread-local
 * binding on the calling game thread.
 */
static ArkeonNnsG3dGeometryCommandSink sNnsG3dGeometryCommandSink;
static u32 sNnsG3dGeometryCommandFailures;

/* DS GX packed-command arities; 0xFF denotes a reserved opcode. */
static u32 nns_g3d_param_count(u32 opcode)
{
    static const u8 counts[0x73] = {
        /* 0x00 */ 0,    0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
        /* 0x08 */ 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
        /* 0x10 */ 1,    0,    1,    1,    1,    0,    16,   12,
        /* 0x18 */ 16,   12,   9,    3,    3,    0xFF, 0xFF, 0xFF,
        /* 0x20 */ 1,    1,    1,    2,    1,    1,    1,    1,
        /* 0x28 */ 1,    1,    1,    1,    0xFF, 0xFF, 0xFF, 0xFF,
        /* 0x30 */ 1,    1,    1,    1,    32,   0xFF, 0xFF, 0xFF,
        /* 0x38 */ 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
        /* 0x40 */ 1,    0,    0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
        /* 0x48 */ 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
        /* 0x50 */ 1,    0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
        /* 0x58 */ 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
        /* 0x60 */ 1,    0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
        /* 0x68 */ 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
        /* 0x70 */ 3,    2,    1
    };
    return opcode < (u32)(sizeof(counts) / sizeof(counts[0]))
        ? (u32)counts[opcode] : 0xFFu;
}

static u32 nns_g3d_read_le32(const u8 *bytes)
{
    return (u32)bytes[0]
        | ((u32)bytes[1] << 8)
        | ((u32)bytes[2] << 16)
        | ((u32)bytes[3] << 24);
}

static int nns_g3d_dispatch_command(u32 opcode, const u32 *parameters, u32 count)
{
    if (nns_g3d_param_count(opcode) != count
        || (count != 0u && parameters == NULL)
        || sNnsG3dGeometryCommandSink == NULL) {
        return -1;
    }
    return sNnsG3dGeometryCommandSink((u8)opcode, parameters, count);
}

/* Validate the entire list before submitting any command to the GX sink. */
static int nns_g3d_send_dl_pass(const u8 *bytes, u32 size, int submit)
{
    u32 offset = 0;
    while (offset < size) {
        u32 command_word;
        u32 parameter_offset;
        u32 slot;
        u32 saw_empty_slot = 0;
        if (size - offset < 4u) {
            return -1;
        }
        command_word = nns_g3d_read_le32(bytes + offset);
        parameter_offset = offset + 4u;
        for (slot = 0; slot < 4u; slot++) {
            const u32 opcode = (command_word >> (slot * 8u)) & 0xFFu;
            const u32 count = nns_g3d_param_count(opcode);
            u32 parameters[32];
            u32 index;
            if (opcode == 0u) {
                saw_empty_slot = 1;
                continue;
            }
            if (saw_empty_slot != 0u
                || count == 0xFFu || count > 32u
                || count > (size - parameter_offset) / 4u) {
                return -1;
            }
            if (submit != 0) {
                for (index = 0; index < count; index++) {
                    parameters[index] =
                        nns_g3d_read_le32(bytes + parameter_offset + index * 4u);
                }
                if (nns_g3d_dispatch_command(opcode, parameters, count) != 0) {
                    return -2;
                }
            }
            parameter_offset += count * 4u;
        }
        offset = parameter_offset;
    }
    return 0;
}

int Arkeon_NNS_G3dGeInstallCommandSink(ArkeonNnsG3dGeometryCommandSink sink)
{
    if (sink == NULL) {
        return -1;
    }
    if (sNnsG3dGeometryCommandSink != NULL && sNnsG3dGeometryCommandSink != sink) {
        return -2;
    }
    sNnsG3dGeometryCommandSink = sink;
    return 0;
}

/* Host probes temporarily exchange the process callback and restore it. */
ArkeonNnsG3dGeometryCommandSink Arkeon_NNS_G3dGeExchangeCommandSink(
    ArkeonNnsG3dGeometryCommandSink sink)
{
    ArkeonNnsG3dGeometryCommandSink previous = sNnsG3dGeometryCommandSink;
    sNnsG3dGeometryCommandSink = sink;
    return previous;
}

/*
 * Host SendDL uses a synchronous CPU parser. It never passes a host pointer to
 * DMA or treats a 32-bit guest address as a process pointer.
 */
void NNS_G3dGeSendDL(const void *source, u32 size)
{
    const u8 *bytes = (const u8 *)source;
    int status;
    if (size == 0u) {
        return;
    }
    if (bytes == NULL || size > 64u * 1024u * 1024u || (size & 3u) != 0u) {
        sNnsG3dGeometryCommandFailures++;
        return;
    }
    status = nns_g3d_send_dl_pass(bytes, size, 0);
    if (status != 0) {
        sNnsG3dGeometryCommandFailures++;
        return;
    }
    status = nns_g3d_send_dl_pass(bytes, size, 1);
    if (status != 0) {
        sNnsG3dGeometryCommandFailures++;
    }
}

/* The CPU display-list transfer is complete before SendDL returns. */
BOOL NNS_G3dGeIsSendDLBusy(void)
{
    return FALSE;
}

void NNS_G3dGeWaitSendDL(void)
{
    NNS_G3dGeFlushBuffer();
}

BOOL NNS_G3dGeIsImmOK(void)
{
    /* No NNS buffer/DMA is active; a live session sink is still required. */
    return sNnsG3dGeometryCommandSink != NULL ? TRUE : FALSE;
}

void NNS_G3dGeBufferOP_N(u32 opcode, const u32 *parameters, u32 parameterCount)
{
    if (nns_g3d_dispatch_command(opcode, parameters, parameterCount) != 0) {
        sNnsG3dGeometryCommandFailures++;
    }
}

void NNS_G3dGePushMtx(void)
{
    NNS_G3dGeBufferOP_N(0x11, NULL, 0);
}

void NNS_G3dGePopMtx(int count)
{
    const u32 parameter = (u32)count;
    NNS_G3dGeBufferOP_N(0x12, &parameter, 1);
}

/*
 * SendDL and BufferOP_N are synchronous on the host, so there are no pending
 * geometry bytes to drain here.
 */
void NNS_G3dGeFlushBuffer(void)
{
}

u32 Arkeon_NNS_G3dGeFailureCount(void)
{
    return sNnsG3dGeometryCommandFailures;
}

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

static void matrix_identity33(fx32 matrix[9])
{
    memset(matrix, 0, sizeof(fx32) * 9u);
    matrix[0] = FX32_ONE;
    matrix[4] = FX32_ONE;
    matrix[8] = FX32_ONE;
}

static void ensure_initialized(void)
{
    if (sNnsGlobalState.initialized != 0) {
        return;
    }
    matrix_identity(sNnsGlobalState.view_matrix);
    matrix_identity(sNnsGlobalState.projection_matrix);
    matrix_identity33(sNnsGlobalState.base_rotation);
    memset(&sNnsGlobalState.base_translation, 0, sizeof(VecFx32));
    sNnsGlobalState.base_scale.x = FX32_ONE;
    sNnsGlobalState.base_scale.y = FX32_ONE;
    sNnsGlobalState.base_scale.z = FX32_ONE;
    memset(&sNnsGlobalState.camera_position, 0, sizeof(VecFx32));
    memset(&sNnsGlobalState.camera_up, 0, sizeof(VecFx32));
    memset(&sNnsGlobalState.camera_target, 0, sizeof(VecFx32));
    sNnsGlobalState.viewport = 0xBFFF0000u;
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
    sNnsG3dGeometryCommandFailures = 0;
    matrix_identity(sNnsGlobalState.view_matrix);
    matrix_identity(sNnsGlobalState.projection_matrix);
    matrix_identity33(sNnsGlobalState.base_rotation);
    memset(&sNnsGlobalState.base_translation, 0, sizeof(VecFx32));
    sNnsGlobalState.base_scale.x = FX32_ONE;
    sNnsGlobalState.base_scale.y = FX32_ONE;
    sNnsGlobalState.base_scale.z = FX32_ONE;
    sNnsGlobalState.viewport = 0xBFFF0000u;
    sNnsGlobalState.initialized = 1;
}

/*
 * NitroSystem exposes both the global-state initializer and the library
 * initializer. This host build keeps the animation/model adapters stateless
 * at library startup; resource sidecars remain tied to Heap_Free and are not
 * discarded by a repeated NNS_G3dInit call.
 */
void NNS_G3dGlbInit(void)
{
    Arkeon_NNS_G3dGlbReset();
}

void NNS_G3dInit(void)
{
    NNS_G3dGlbInit();
}

/* Regression probe: library initialization must reset stale camera/SRT state. */
int Arkeon_NNS_G3dInitProbe(void)
{
    const VecFx32 translation = { 1234, -2345, 3456 };
    const VecFx32 scale = { 8192, 6144, 2048 };
    const VecFx32 camera_position = { 0, 0, 8192 };
    const VecFx32 camera_up = { 0, FX32_ONE, 0 };
    const VecFx32 camera_target = { 0, 0, 0 };
    fx32 base_rotation[9];
    fx32 base_translation[3];
    fx32 base_scale[3];
    fx32 view_matrix[16];
    fx32 projection_matrix[16];
    fx32 read_camera_position[3];
    fx32 read_camera_up[3];
    fx32 read_camera_target[3];
    u32 projection_kind = 0xFFFFFFFFu;
    u32 generation = 0xFFFFFFFFu;
    u32 index;

    NNS_G3dGlbSetBaseTrans(&translation);
    NNS_G3dGlbSetBaseScale(&scale);
    NNS_G3dGlbLookAt(&camera_position, &camera_up, &camera_target);
    NNS_G3dGlbPerspective(
        FX32_ONE, FX32_ONE, FX32_ONE, FX32_ONE, FX32_ONE * 100);

    NNS_G3dInit();

    if (Arkeon_NNS_G3dGlbGetBaseState(
            base_rotation, base_translation, base_scale) != 0
        || Arkeon_NNS_G3dGlbGetState(
            view_matrix,
            projection_matrix,
            read_camera_position,
            read_camera_up,
            read_camera_target,
            &projection_kind,
            &generation) != 0) {
        return 1;
    }

    for (index = 0; index < 16u; index++) {
        const fx32 expected = (index % 5u) == 0u ? FX32_ONE : 0;
        if (view_matrix[index] != expected
            || projection_matrix[index] != expected) {
            return 2;
        }
    }
    for (index = 0; index < 9u; index++) {
        const fx32 expected = (index % 4u) == 0u ? FX32_ONE : 0;
        if (base_rotation[index] != expected) {
            return 3;
        }
    }
    for (index = 0; index < 3u; index++) {
        if (base_translation[index] != 0
            || base_scale[index] != FX32_ONE
            || read_camera_position[index] != 0
            || read_camera_up[index] != 0
            || read_camera_target[index] != 0) {
            return 4;
        }
    }
    if (projection_kind != 0u || generation != 0u) {
        return 5;
    }
    return 0;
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

void NNS_G3dGlbLightVector(GXLightId light, fx16 x, fx16 y, fx16 z)
{
    if ((u32)light >= 4u) {
        return;
    }
    ensure_initialized();
    sNnsGlobalState.light_vectors[(u32)light][0] = x;
    sNnsGlobalState.light_vectors[(u32)light][1] = y;
    sNnsGlobalState.light_vectors[(u32)light][2] = z;
    sNnsGlobalState.generation++;
}

void NNS_G3dGlbLightColor(GXLightId light, GXRgb color)
{
    if ((u32)light >= 4u) {
        return;
    }
    ensure_initialized();
    sNnsGlobalState.light_colors[(u32)light] = (u16)color & 0x7FFFu;
    sNnsGlobalState.generation++;
}

void NNS_G3dGlbMaterialColorDiffAmb(
    GXRgb diffuse,
    GXRgb ambient,
    BOOL useVertexColor)
{
    ensure_initialized();
    sNnsGlobalState.material_diffuse = (u16)diffuse & 0x7FFFu;
    sNnsGlobalState.material_ambient = (u16)ambient & 0x7FFFu;
    sNnsGlobalState.use_vertex_color = useVertexColor != FALSE;
    sNnsGlobalState.generation++;
}

void NNS_G3dGlbMaterialColorSpecEmi(
    GXRgb specular,
    GXRgb emission,
    BOOL useShininess)
{
    ensure_initialized();
    sNnsGlobalState.material_specular = (u16)specular & 0x7FFFu;
    sNnsGlobalState.material_emission = (u16)emission & 0x7FFFu;
    sNnsGlobalState.use_shininess = useShininess != FALSE;
    sNnsGlobalState.generation++;
}

void NNS_G3dGlbPolygonAttr(
    int light,
    GXPolygonMode polygonMode,
    GXCull cullMode,
    int polygonID,
    int alpha,
    int misc)
{
    ensure_initialized();
    sNnsGlobalState.polygon_light_mask = light;
    sNnsGlobalState.polygon_mode = (s32)polygonMode;
    sNnsGlobalState.polygon_cull_mode = (s32)cullMode;
    sNnsGlobalState.polygon_id = polygonID;
    sNnsGlobalState.polygon_alpha = alpha;
    sNnsGlobalState.polygon_misc = misc;
    sNnsGlobalState.generation++;
}

void NNS_G3dGlbSetViewPort(int x1, int y1, int x2, int y2)
{
    ensure_initialized();
    sNnsGlobalState.viewport =
        ((u32)x1 & 0xFFu)
        | (((u32)y1 & 0xFFu) << 8)
        | (((u32)x2 & 0xFFu) << 16)
        | (((u32)y2 & 0xFFu) << 24);
    sNnsGlobalState.generation++;
}

void NNS_G3dGlbSetBaseRot(const MtxFx33 *rotation)
{
    fx32 values[9];
    if (rotation == NULL) {
        return;
    }
    ensure_initialized();
    values[0] = rotation->_00;
    values[1] = rotation->_01;
    values[2] = rotation->_02;
    values[3] = rotation->_10;
    values[4] = rotation->_11;
    values[5] = rotation->_12;
    values[6] = rotation->_20;
    values[7] = rotation->_21;
    values[8] = rotation->_22;
    memcpy(sNnsGlobalState.base_rotation, values, sizeof(values));
    sNnsGlobalState.generation++;
}

void NNS_G3dGlbSetBaseTrans(const VecFx32 *translation)
{
    if (translation == NULL) {
        return;
    }
    ensure_initialized();
    sNnsGlobalState.base_translation = *translation;
    sNnsGlobalState.generation++;
}

void NNS_G3dGlbSetBaseScale(const VecFx32 *scale)
{
    if (scale == NULL) {
        return;
    }
    ensure_initialized();
    sNnsGlobalState.base_scale = *scale;
    sNnsGlobalState.generation++;
}

static void matrix_multiply(fx32 out[16], const fx32 left[16], const fx32 right[16])
{
    fx32 result[16];
    u32 row;
    u32 column;
    u32 inner;

    for (row = 0; row < 4; row++) {
        for (column = 0; column < 4; column++) {
            int64_t accumulator = 0;
            for (inner = 0; inner < 4; inner++) {
                accumulator += (int64_t)left[row * 4u + inner]
                    * (int64_t)right[inner * 4u + column];
            }
            result[row * 4u + column] = wrap_i64(accumulator >> FX32_SHIFT);
        }
    }
    memcpy(out, result, sizeof(result));
}

static void submit_matrix4x4(const fx32 matrix[16])
{
    u32 parameters[16];
    u32 index;

    for (index = 0; index < 16; index++) {
        parameters[index] = (u32)matrix[index];
    }
    NNS_G3dGeBufferOP_N(0x16, parameters, 16);
}

static void submit_matrix4x3(const fx32 matrix[16])
{
    u32 parameters[12];
    u32 row;
    u32 column;
    for (row = 0; row < 4; row++) {
        for (column = 0; column < 3; column++) {
            parameters[row * 3u + column] =
                (u32)matrix[row * 4u + column];
        }
    }
    NNS_G3dGeBufferOP_N(0x17, parameters, 12);
}

static void submit_base_srt(void)
{
    u32 rotation[9];
    u32 scale[3];
    u32 translation[3];
    u32 index;
    for (index = 0; index < 9; index++) {
        rotation[index] = (u32)sNnsGlobalState.base_rotation[index];
    }
    scale[0] = (u32)sNnsGlobalState.base_scale.x;
    scale[1] = (u32)sNnsGlobalState.base_scale.y;
    scale[2] = (u32)sNnsGlobalState.base_scale.z;
    translation[0] = (u32)sNnsGlobalState.base_translation.x;
    translation[1] = (u32)sNnsGlobalState.base_translation.y;
    translation[2] = (u32)sNnsGlobalState.base_translation.z;
    /* The NNS global setters are flushed as T, R, S. GX pre-multiplies
     * each operation, producing S*R*T in the row-vector matrix convention. */
    NNS_G3dGeBufferOP_N(0x1C, translation, 3);
    NNS_G3dGeBufferOP_N(0x1A, rotation, 9);
    NNS_G3dGeBufferOP_N(0x1B, scale, 3);
}

/*
 * Match the Eidos/Nitro row-vector node transform: local = S*R*T.
 * GX pre-multiplies each command, so the flush sequence is T, R, S.
 */
static void build_base_matrix(fx32 output[16])
{
    fx32 rotation[16];
    fx32 scale[16];
    fx32 translation[16];
    fx32 intermediate[16];
    u32 row;
    u32 column;
    matrix_identity(rotation);
    matrix_identity(scale);
    matrix_identity(translation);
    for (row = 0; row < 3; row++) {
        for (column = 0; column < 3; column++) {
            rotation[row * 4u + column] =
                sNnsGlobalState.base_rotation[row * 3u + column];
        }
    }
    scale[0] = sNnsGlobalState.base_scale.x;
    scale[5] = sNnsGlobalState.base_scale.y;
    scale[10] = sNnsGlobalState.base_scale.z;
    translation[12] = sNnsGlobalState.base_translation.x;
    translation[13] = sNnsGlobalState.base_translation.y;
    translation[14] = sNnsGlobalState.base_translation.z;
    matrix_multiply(intermediate, scale, rotation);
    matrix_multiply(output, intermediate, translation);
}

static s32 fx16_to_signed_1_9(fx16 value)
{
    const s32 widened = (s32)value;
    if (widened >= 0) {
        return widened / 8;
    }
    return -(((-widened) + 7) / 8);
}

static void submit_global_lighting_and_viewport(void)
{
    u32 index;
    u32 parameter;

    NNS_G3dGeBufferOP_N(0x60, &sNnsGlobalState.viewport, 1);

    for (index = 0; index < 4; index++) {
        const u32 x = (u32)fx16_to_signed_1_9(sNnsGlobalState.light_vectors[index][0]) & 0x3FFu;
        const u32 y = (u32)fx16_to_signed_1_9(sNnsGlobalState.light_vectors[index][1]) & 0x3FFu;
        const u32 z = (u32)fx16_to_signed_1_9(sNnsGlobalState.light_vectors[index][2]) & 0x3FFu;
        parameter = (index << 30) | x | (y << 10) | (z << 20);
        NNS_G3dGeBufferOP_N(0x32, &parameter, 1);

        parameter = (index << 30) | ((u32)sNnsGlobalState.light_colors[index] & 0x7FFFu);
        NNS_G3dGeBufferOP_N(0x33, &parameter, 1);
    }

    parameter = ((u32)sNnsGlobalState.material_diffuse & 0x7FFFu)
        | ((sNnsGlobalState.use_vertex_color != 0) ? 0x8000u : 0u)
        | (((u32)sNnsGlobalState.material_ambient & 0x7FFFu) << 16);
    NNS_G3dGeBufferOP_N(0x30, &parameter, 1);

    parameter = ((u32)sNnsGlobalState.material_specular & 0x7FFFu)
        | ((sNnsGlobalState.use_shininess != 0) ? 0x8000u : 0u)
        | (((u32)sNnsGlobalState.material_emission & 0x7FFFu) << 16);
    NNS_G3dGeBufferOP_N(0x31, &parameter, 1);

    parameter = ((u32)sNnsGlobalState.polygon_light_mask & 0x0Fu)
        | (((u32)sNnsGlobalState.polygon_mode & 0x03u) << 4)
        | (((u32)sNnsGlobalState.polygon_cull_mode & 0x03u) << 6)
        | ((u32)sNnsGlobalState.polygon_misc & 0xF800u)
        | (((u32)sNnsGlobalState.polygon_alpha & 0x1Fu) << 16)
        | (((u32)sNnsGlobalState.polygon_id & 0x3Fu) << 24);
    NNS_G3dGeBufferOP_N(0x29, &parameter, 1);
}

/*
 * FlushP: P remains on the projection stack; camera and base SRT compose on
 * the position/vector stack.
 */
void NNS_G3dGlbFlushP(void)
{
    u32 mode;
    ensure_initialized();
    mode = 0;
    NNS_G3dGeBufferOP_N(0x10, &mode, 1);
    submit_matrix4x4(sNnsGlobalState.projection_matrix);
    mode = 2;
    NNS_G3dGeBufferOP_N(0x10, &mode, 1);
    submit_matrix4x3(sNnsGlobalState.view_matrix);
    submit_base_srt();
    submit_global_lighting_and_viewport();
}

/* FlushVP: V*P is projection, while the position/vector stack holds W. */
void NNS_G3dGlbFlushVP(void)
{
    fx32 viewProjection[16];
    u32 mode;
    ensure_initialized();
    matrix_multiply(
        viewProjection,
        sNnsGlobalState.view_matrix,
        sNnsGlobalState.projection_matrix);
    mode = 0;
    NNS_G3dGeBufferOP_N(0x10, &mode, 1);
    submit_matrix4x4(viewProjection);
    mode = 2;
    NNS_G3dGeBufferOP_N(0x10, &mode, 1);
    NNS_G3dGeBufferOP_N(0x15, NULL, 0);
    submit_base_srt();
    submit_global_lighting_and_viewport();
}

/* FlushWVP: W*V*P is folded into projection; position/vector becomes I. */
void NNS_G3dGlbFlushWVP(void)
{
    fx32 base[16];
    fx32 viewProjection[16];
    fx32 worldViewProjection[16];
    u32 mode;
    ensure_initialized();
    build_base_matrix(base);
    matrix_multiply(
        viewProjection,
        sNnsGlobalState.view_matrix,
        sNnsGlobalState.projection_matrix);
    matrix_multiply(worldViewProjection, base, viewProjection);
    mode = 0;
    NNS_G3dGeBufferOP_N(0x10, &mode, 1);
    submit_matrix4x4(worldViewProjection);
    mode = 2;
    NNS_G3dGeBufferOP_N(0x10, &mode, 1);
    NNS_G3dGeBufferOP_N(0x15, NULL, 0);
    submit_global_lighting_and_viewport();
}

void NNS_G3dGlbFlush(void)
{
    NNS_G3dGlbFlushP();
}

int Arkeon_NNS_G3dGlbGetLightingState(
    fx16 lightVectors[12],
    u16 lightColors[4],
    u16 materialColors[4],
    u32 materialFlags[2],
    s32 polygonState[6],
    u32 *generation)
{
    u32 index;
    ensure_initialized();

    if (lightVectors != NULL) {
        for (index = 0; index < 4; index++) {
            lightVectors[index * 3u] = sNnsGlobalState.light_vectors[index][0];
            lightVectors[index * 3u + 1u] = sNnsGlobalState.light_vectors[index][1];
            lightVectors[index * 3u + 2u] = sNnsGlobalState.light_vectors[index][2];
        }
    }
    if (lightColors != NULL) {
        memcpy(lightColors, sNnsGlobalState.light_colors, sizeof(sNnsGlobalState.light_colors));
    }
    if (materialColors != NULL) {
        materialColors[0] = sNnsGlobalState.material_diffuse;
        materialColors[1] = sNnsGlobalState.material_ambient;
        materialColors[2] = sNnsGlobalState.material_specular;
        materialColors[3] = sNnsGlobalState.material_emission;
    }
    if (materialFlags != NULL) {
        materialFlags[0] = sNnsGlobalState.use_vertex_color;
        materialFlags[1] = sNnsGlobalState.use_shininess;
    }
    if (polygonState != NULL) {
        polygonState[0] = sNnsGlobalState.polygon_light_mask;
        polygonState[1] = sNnsGlobalState.polygon_mode;
        polygonState[2] = sNnsGlobalState.polygon_cull_mode;
        polygonState[3] = sNnsGlobalState.polygon_id;
        polygonState[4] = sNnsGlobalState.polygon_alpha;
        polygonState[5] = sNnsGlobalState.polygon_misc;
    }
    if (generation != NULL) {
        *generation = sNnsGlobalState.generation;
    }
    return 0;
}

int Arkeon_NNS_G3dGlbGetBaseState(
    fx32 baseRotation[9],
    fx32 baseTranslation[3],
    fx32 baseScale[3])
{
    ensure_initialized();
    if (baseRotation != NULL) {
        memcpy(baseRotation, sNnsGlobalState.base_rotation, sizeof(sNnsGlobalState.base_rotation));
    }
    if (baseTranslation != NULL) {
        baseTranslation[0] = sNnsGlobalState.base_translation.x;
        baseTranslation[1] = sNnsGlobalState.base_translation.y;
        baseTranslation[2] = sNnsGlobalState.base_translation.z;
    }
    if (baseScale != NULL) {
        baseScale[0] = sNnsGlobalState.base_scale.x;
        baseScale[1] = sNnsGlobalState.base_scale.y;
        baseScale[2] = sNnsGlobalState.base_scale.z;
    }
    return 0;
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
