/*
 * Narrow ABI probe for the original Platinum Camera API.
 *
 * This exercises only struct/value operations that do not require an active
 * NNS G3D renderer. It does not claim the view/projection pipeline is ready.
 */
#include <nitro.h>
#include "camera.h"
#include "nnsys.h"
#include <string.h>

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


/* Exercise the NNS G3D global-state calls from the real camera ABI object. */
int Arkeon_Pokeplatinum_NnsG3dAbiProbe(void)
{
    VecFx32 eye = { 0, 0, 2 * FX32_ONE };
    VecFx32 up = { 0, FX32_ONE, 0 };
    VecFx32 target = { 0, 0, 0 };
    fx32 view[16];
    fx32 projection[16];
    u32 projectionKind = 0;
    u32 generation = 0;

    Arkeon_NNS_G3dGlbReset();
    NNS_G3dGlbLookAt(&eye, &up, &target);
    if (Arkeon_NNS_G3dGlbGetState(
            view, projection, NULL, NULL, NULL, &projectionKind, &generation) != 0) {
        return 1;
    }
    if (view[0] != FX32_ONE || view[5] != FX32_ONE
        || view[10] != FX32_ONE || view[14] != -2 * FX32_ONE
        || view[15] != FX32_ONE) {
        return 2;
    }

    NNS_G3dGlbPerspective(0x0800, 0x0DDB, 0x1555, FX32_ONE, 10 * FX32_ONE);
    if (Arkeon_NNS_G3dGlbGetState(
            NULL, projection, NULL, NULL, NULL, &projectionKind, &generation) != 0) {
        return 3;
    }
    if (projectionKind != 1 || projection[11] != -FX32_ONE || projection[15] != 0
        || projection[0] == 0 || projection[5] == 0 || generation < 2) {
        return 4;
    }

    NNS_G3dGlbOrtho(
        FX32_ONE, -FX32_ONE, -FX32_ONE, FX32_ONE,
        FX32_ONE, 10 * FX32_ONE);
    if (Arkeon_NNS_G3dGlbGetState(
            NULL, projection, NULL, NULL, NULL, &projectionKind, &generation) != 0) {
        return 5;
    }
    if (projectionKind != 2 || projection[0] != FX32_ONE
        || projection[5] != FX32_ONE || projection[11] != 0
        || projection[15] != FX32_ONE || generation < 3) {
        return 6;
    }

    NNS_G3dGlbLightVector(GX_LIGHTID_1, 0x0100, -0x0200, 0x0300);
    NNS_G3dGlbLightColor(GX_LIGHTID_1, GX_RGB(1, 2, 3));
    NNS_G3dGlbMaterialColorDiffAmb(GX_RGB(4, 5, 6), GX_RGB(7, 8, 9), TRUE);
    NNS_G3dGlbMaterialColorSpecEmi(GX_RGB(10, 11, 12), GX_RGB(13, 14, 15), TRUE);
    NNS_G3dGlbPolygonAttr(
        0x0B, GX_POLYGONMODE_MODULATE, GX_CULL_BACK, 13, 31,
        GX_POLYGON_ATTR_MISC_FOG);
    {
        fx16 vectors[12];
        u16 colors[4];
        u16 material[4];
        u32 flags[2];
        s32 polygon[6];
        u32 lightingGeneration = 0;
        if (Arkeon_NNS_G3dGlbGetLightingState(
                vectors, colors, material, flags, polygon, &lightingGeneration) != 0) {
            return 7;
        }
        if (vectors[3] != 0x0100 || vectors[4] != -0x0200 || vectors[5] != 0x0300
            || colors[1] != GX_RGB(1, 2, 3)
            || material[0] != GX_RGB(4, 5, 6)
            || material[1] != GX_RGB(7, 8, 9)
            || material[2] != GX_RGB(10, 11, 12)
            || material[3] != GX_RGB(13, 14, 15)
            || flags[0] != TRUE || flags[1] != TRUE
            || polygon[0] != 0x0B || polygon[1] != GX_POLYGONMODE_MODULATE
            || polygon[2] != GX_CULL_BACK || polygon[3] != 13
            || polygon[4] != 31 || polygon[5] != GX_POLYGON_ATTR_MISC_FOG
            || lightingGeneration <= generation) {
            return 8;
        }
    }

    return 0;
}


/* Exercise NNS global flush operations against the active host GX command sink. */
int Arkeon_Pokeplatinum_NnsG3dFlushVPProbe(void)
{
    VecFx32 eye = { 0, 0, 2 * FX32_ONE };
    VecFx32 up = { 0, FX32_ONE, 0 };
    VecFx32 target = { 0, 0, 0 };

    Arkeon_NNS_G3dGlbReset();
    NNS_G3dGlbLookAt(&eye, &up, &target);
    NNS_G3dGlbOrtho(
        FX32_ONE, -FX32_ONE, -FX32_ONE, FX32_ONE,
        FX32_ONE, 10 * FX32_ONE);
    NNS_G3dGlbSetViewPort(3, 4, 200, 150);
    NNS_G3dGlbLightVector(GX_LIGHTID_0, 0x0FFF, -0x0800, 0x0400);
    NNS_G3dGlbLightColor(GX_LIGHTID_0, GX_RGB(1, 2, 3));
    NNS_G3dGlbMaterialColorDiffAmb(GX_RGB(4, 5, 6), GX_RGB(7, 8, 9), TRUE);
    NNS_G3dGlbMaterialColorSpecEmi(GX_RGB(10, 11, 12), GX_RGB(13, 14, 15), TRUE);
    NNS_G3dGlbPolygonAttr(
        0x0B, GX_POLYGONMODE_MODULATE, GX_CULL_BACK, 13, 31,
        GX_POLYGON_ATTR_MISC_FOG);
    NNS_G3dGlbFlushVP();
    NNS_G3dGeFlushBuffer();

    return Arkeon_NNS_G3dGeFailureCount() == 0 ? 0 : 1;
}

#define ARKEON_NNS_G3D_CAPTURE_MAX 128u
#define ARKEON_NNS_G3D_CAPTURE_WORDS 34u

static u32 sNnsG3dCaptured[ARKEON_NNS_G3D_CAPTURE_MAX][ARKEON_NNS_G3D_CAPTURE_WORDS];
static u32 sNnsG3dCaptureCount;

/* The process-global test capture buffer follows the Platinum machine reset. */
void Arkeon_NNS_G3dResetProbeCaptureState(void)
{
    memset(sNnsG3dCaptured, 0, sizeof(sNnsG3dCaptured));
    sNnsG3dCaptureCount = 0;
}

static int capture_nns_g3d_command(u8 opcode, const u32 *parameters, u32 parameterCount)
{
    u32 index;
    u32 *entry;

    if (sNnsG3dCaptureCount >= ARKEON_NNS_G3D_CAPTURE_MAX
        || parameterCount > 32u
        || (parameterCount != 0u && parameters == NULL)) {
        return -1;
    }

    entry = sNnsG3dCaptured[sNnsG3dCaptureCount];
    entry[0] = opcode;
    entry[1] = parameterCount;
    for (index = 0; index < parameterCount; index++) {
        entry[index + 2u] = parameters[index];
    }
    sNnsG3dCaptureCount++;
    return 0;
}

static void reset_nns_g3d_capture(void)
{
    sNnsG3dCaptureCount = 0;
}

static int captured_command_is(u32 index, u32 opcode, u32 parameterCount)
{
    return index < sNnsG3dCaptureCount
        && sNnsG3dCaptured[index][0] == opcode
        && sNnsG3dCaptured[index][1] == parameterCount;
}

/*
 * Exercise the complete model SRT, the three NNS flush contracts, and the
 * packed display-list CPU transfer using only synthetic commands.
 */
int Arkeon_Pokeplatinum_NnsG3dMatrixSendDlProbe(void)
{
    MtxFx33 rotation = { 0 };
    VecFx32 translation = { FX32_ONE, 2 * FX32_ONE, 3 * FX32_ONE };
    VecFx32 scale = { 2 * FX32_ONE, 3 * FX32_ONE, 4 * FX32_ONE };
    VecFx32 eye = { 0, 0, 2 * FX32_ONE };
    VecFx32 up = { 0, FX32_ONE, 0 };
    VecFx32 target = { 0, 0, 0 };
    fx32 baseRotation[9];
    fx32 baseTranslation[3];
    fx32 baseScale[3];
    u32 vpMatrix[16];
    u32 index;
    int status = 0;
    ArkeonNnsG3dGeometryCommandSink previousSink;
    int previousSinkAvailable;
    static const u32 nonTrailingEmptySlot[] = {
        0x00200010u, /* MTX_MODE, empty slot, COLOR, empty slot: invalid packing */
        0u
    };
    static const u32 displayList[] = {
        0x40201510u,  /* MTX_MODE, MTX_IDENTITY, COLOR, BEGIN_VTXS */
        2u,           /* MTX_MODE: position/vector */
        0x00007FFFu,  /* COLOR */
        0u,           /* BEGIN_VTXS: triangles */
        0x41232323u,  /* VTX_16 x3, END_VTXS */
        0x00020001u, 0x00000003u,
        0x00050004u, 0x00000006u,
        0x00080007u, 0x00000009u
    };

    Arkeon_NNS_G3dGlbReset();
    previousSink = Arkeon_NNS_G3dGeExchangeCommandSink(capture_nns_g3d_command);
    previousSinkAvailable = previousSink != NULL;
    reset_nns_g3d_capture();

    rotation._01 = -FX32_ONE;
    rotation._10 = FX32_ONE;
    rotation._22 = FX32_ONE;
    NNS_G3dGlbSetBaseRot(&rotation);
    NNS_G3dGlbSetBaseTrans(&translation);
    NNS_G3dGlbSetBaseScale(&scale);
    if (Arkeon_NNS_G3dGlbGetBaseState(
            baseRotation, baseTranslation, baseScale) != 0) {
        status = 2;
        goto cleanup;
    }
    if (baseRotation[1] != -FX32_ONE || baseRotation[3] != FX32_ONE
        || baseRotation[8] != FX32_ONE
        || baseTranslation[0] != FX32_ONE
        || baseTranslation[1] != 2 * FX32_ONE
        || baseTranslation[2] != 3 * FX32_ONE
        || baseScale[0] != 2 * FX32_ONE
        || baseScale[1] != 3 * FX32_ONE
        || baseScale[2] != 4 * FX32_ONE) {
        status = 3;
        goto cleanup;
    }

    NNS_G3dGlbLookAt(&eye, &up, &target);
    NNS_G3dGlbOrtho(
        FX32_ONE, -FX32_ONE, -FX32_ONE, FX32_ONE,
        FX32_ONE, 10 * FX32_ONE);

    /* game_opening calls the public default global flush entry point. */
    NNS_G3dGlbFlush();
    NNS_G3dGeFlushBuffer();
    if (!captured_command_is(0, 0x10u, 1u)
        || sNnsG3dCaptured[0][2] != 0u
        || !captured_command_is(1, 0x16u, 16u)
        || !captured_command_is(2, 0x10u, 1u)
        || sNnsG3dCaptured[2][2] != 2u
        || !captured_command_is(3, 0x17u, 12u)
        || !captured_command_is(4, 0x1Cu, 3u)
        || sNnsG3dCaptured[4][2] != (u32)FX32_ONE
        || sNnsG3dCaptured[4][3] != (u32)(2 * FX32_ONE)
        || sNnsG3dCaptured[4][4] != (u32)(3 * FX32_ONE)
        || !captured_command_is(5, 0x1Au, 9u)
        || sNnsG3dCaptured[5][2] != 0u
        || sNnsG3dCaptured[5][3] != (u32)-FX32_ONE
        || sNnsG3dCaptured[5][5] != (u32)FX32_ONE
        || sNnsG3dCaptured[5][10] != (u32)FX32_ONE
        || !captured_command_is(6, 0x1Bu, 3u)
        || sNnsG3dCaptured[6][2] != (u32)(2 * FX32_ONE)
        || sNnsG3dCaptured[6][3] != (u32)(3 * FX32_ONE)
        || sNnsG3dCaptured[6][4] != (u32)(4 * FX32_ONE)) {
        status = 4;
        goto cleanup;
    }

    reset_nns_g3d_capture();
    NNS_G3dGlbFlushVP();
    NNS_G3dGeFlushBuffer();
    if (!captured_command_is(0, 0x10u, 1u)
        || sNnsG3dCaptured[0][2] != 0u
        || !captured_command_is(1, 0x16u, 16u)
        || !captured_command_is(2, 0x10u, 1u)
        || sNnsG3dCaptured[2][2] != 2u
        || !captured_command_is(3, 0x15u, 0u)
        || !captured_command_is(4, 0x1Cu, 3u)
        || !captured_command_is(5, 0x1Au, 9u)
        || !captured_command_is(6, 0x1Bu, 3u)) {
        status = 6;
        goto cleanup;
    }
    for (index = 0; index < 16u; index++) {
        vpMatrix[index] = sNnsG3dCaptured[1][index + 2u];
    }

    reset_nns_g3d_capture();
    NNS_G3dGlbFlushWVP();
    NNS_G3dGeFlushBuffer();
    if (!captured_command_is(0, 0x10u, 1u)
        || !captured_command_is(1, 0x16u, 16u)
        || !captured_command_is(2, 0x10u, 1u)
        || !captured_command_is(3, 0x15u, 0u)) {
        status = 8;
        goto cleanup;
    }
    {
        int matrixChanged = 0;
        for (index = 0; index < 16u; index++) {
            if (vpMatrix[index] != sNnsG3dCaptured[1][index + 2u]) {
                matrixChanged = 1;
                break;
            }
        }
        if (!matrixChanged) {
            status = 9;
            goto cleanup;
        }
    }

    /*
     * With identity view/projection, FlushWVP must produce the exact Nitro
     * row-vector base matrix S*R*T for the synthetic quarter-turn SRT above.
     */
    {
        static const fx32 expectedWorld[16] = {
            0, -2 * FX32_ONE, 0, 0,
            3 * FX32_ONE, 0, 0, 0,
            0, 0, 4 * FX32_ONE, 0,
            FX32_ONE, 2 * FX32_ONE, 3 * FX32_ONE, FX32_ONE
        };

        Arkeon_NNS_G3dGlbReset();
        NNS_G3dGlbSetBaseRot(&rotation);
        NNS_G3dGlbSetBaseTrans(&translation);
        NNS_G3dGlbSetBaseScale(&scale);
        reset_nns_g3d_capture();
        NNS_G3dGlbFlushWVP();
        NNS_G3dGeFlushBuffer();

        if (!captured_command_is(0, 0x10u, 1u)
            || sNnsG3dCaptured[0][2] != 0u
            || !captured_command_is(1, 0x16u, 16u)
            || !captured_command_is(2, 0x10u, 1u)
            || sNnsG3dCaptured[2][2] != 2u
            || !captured_command_is(3, 0x15u, 0u)) {
            status = 16;
            goto cleanup;
        }
        for (index = 0; index < 16u; index++) {
            if (sNnsG3dCaptured[1][index + 2u] != (u32)expectedWorld[index]) {
                status = 17;
                goto cleanup;
            }
        }
    }

    reset_nns_g3d_capture();
    NNS_G3dGeSendDL(displayList, (u32)sizeof(displayList));
    if (sNnsG3dCaptureCount != 8u
        || !captured_command_is(0, 0x10u, 1u)
        || !captured_command_is(1, 0x15u, 0u)
        || !captured_command_is(2, 0x20u, 1u)
        || !captured_command_is(3, 0x40u, 1u)
        || !captured_command_is(4, 0x23u, 2u)
        || !captured_command_is(5, 0x23u, 2u)
        || !captured_command_is(6, 0x23u, 2u)
        || !captured_command_is(7, 0x41u, 0u)) {
        status = 11;
        goto cleanup;
    }

    reset_nns_g3d_capture();
    Arkeon_NNS_G3dGlbReset();
    NNS_G3dGeSendDL(
        nonTrailingEmptySlot,
        (u32)sizeof(nonTrailingEmptySlot));
    if (sNnsG3dCaptureCount != 0u
        || Arkeon_NNS_G3dGeFailureCount() != 1u) {
        status = 12;
        goto cleanup;
    }

    reset_nns_g3d_capture();
    Arkeon_NNS_G3dGlbReset();
    NNS_G3dGeSendDL(displayList, (u32)sizeof(displayList) - 4u);
    if (sNnsG3dCaptureCount != 0u
        || Arkeon_NNS_G3dGeFailureCount() != 1u) {
        status = 13;
        goto cleanup;
    }
    if (NNS_G3dGeIsSendDLBusy() != FALSE
        || NNS_G3dGeIsImmOK() != TRUE) {
        status = 14;
        goto cleanup;
    }
    NNS_G3dGeWaitSendDL();
    status = 0;

cleanup:
    sNnsG3dCaptureCount = 0;
    (void)Arkeon_NNS_G3dGeExchangeCommandSink(previousSink);
    if (status == 0
        && ((NNS_G3dGeIsImmOK() != FALSE) != previousSinkAvailable)) {
        status = 15;
    }
    return status;
}


/*
 * Invalid-resource probe for the Eidos-backed NNS model adapter. This checks
 * that an invalid NSBMD header is rejected without registering a live sidecar
 * or leaving the transient RenderObj partially initialized.
 */
u32 Arkeon_NNS_G3dLiveModelResourceCount(void);
u32 Arkeon_NNS_G3dModelFailureCount(void);
void Arkeon_NNS_G3dModelReset(void);

int Arkeon_Pokeplatinum_NnsG3dModelRejectProbe(void)
{
    union {
        NNSG3dResFileHeader header;
        u8 bytes[64];
    } invalidResource = { 0 };
    NNSG3dResMdlSet *modelSet;
    NNSG3dResMdl *model;
    NNSG3dRenderObj renderObject;

    invalidResource.header.fileSize = (u32)sizeof(invalidResource.bytes);
    modelSet = NNS_G3dGetMdlSet(&invalidResource.header);
    if (modelSet != NULL) {
        Arkeon_NNS_G3dModelReset();
        return 1;
    }
    if (Arkeon_NNS_G3dLiveModelResourceCount() != 0u) {
        Arkeon_NNS_G3dModelReset();
        return 2;
    }

    model = NNS_G3dGetMdlByIdx(NULL, 0u);
    if (model != NULL) {
        Arkeon_NNS_G3dModelReset();
        return 3;
    }

    renderObject.resMdl = (NNSG3dResMdl *)(uintptr_t)1u;
    NNS_G3dRenderObjInit(&renderObject, NULL);
    if (renderObject.resMdl != NULL) {
        Arkeon_NNS_G3dModelReset();
        return 4;
    }

    NNS_G3dDraw(&renderObject);
    if (Arkeon_NNS_G3dLiveModelResourceCount() != 0u
        || Arkeon_NNS_G3dModelFailureCount() != 4u) {
        Arkeon_NNS_G3dModelReset();
        return 5;
    }

    Arkeon_NNS_G3dModelReset();
    return 0;
}


/* Synthetic TEX0 probe for Nitro resource size and key-field contracts. */
int Arkeon_Pokeplatinum_NnsG3dTextureMetadataProbe(void)
{
    NNSG3dResTex texture;
    memset(&texture, 0, sizeof(texture));

    texture.texInfo.sizeTex = 0x0123u;
    texture.tex4x4Info.sizeTex = 0x0045u;
    texture.plttInfo.sizePltt = 0x0067u;
    if (NNS_G3dTexGetRequiredSize(&texture) != 0x0918u
        || NNS_G3dTex4x4GetRequiredSize(&texture) != 0x0228u
        || NNS_G3dPlttGetRequiredSize(&texture) != 0x0338u) {
        return 1;
    }
    if (NNS_G3dTexGetRequiredSize(NULL) != 0u
        || NNS_G3dTex4x4GetRequiredSize(NULL) != 0u
        || NNS_G3dPlttGetRequiredSize(NULL) != 0u) {
        return 2;
    }

    texture.texInfo.vramKey = 0x11111111u;
    texture.tex4x4Info.vramKey = 0x22222222u;
    texture.plttInfo.vramKey = 0x33333333u;

    NNS_G3dTexSetTexKey(&texture, 0xA1B2C3D4u, 0xE5F60718u);
    NNS_G3dPlttSetPlttKey(&texture, 0x89ABCDEFu);
    if (texture.texInfo.vramKey != 0xA1B2C3D4u
        || texture.tex4x4Info.vramKey != 0xE5F60718u
        || texture.plttInfo.vramKey != 0x89ABCDEFu) {
        return 3;
    }

    /* Nitro leaves existing keys unchanged when the replacement key is zero. */
    NNS_G3dTexSetTexKey(&texture, 0u, 0u);
    NNS_G3dPlttSetPlttKey(&texture, 0u);
    if (texture.texInfo.vramKey != 0xA1B2C3D4u
        || texture.tex4x4Info.vramKey != 0xE5F60718u
        || texture.plttInfo.vramKey != 0x89ABCDEFu) {
        return 4;
    }

    NNS_G3dTexSetTexKey(NULL, 1u, 1u);
    NNS_G3dPlttSetPlttKey(NULL, 1u);
    return 0;
}


static void write_nitro_probe_u32(u8 *bytes, u32 value)
{
    bytes[0] = (u8)value;
    bytes[1] = (u8)(value >> 8);
    bytes[2] = (u8)(value >> 16);
    bytes[3] = (u8)(value >> 24);
}

static void prepare_nitro_texture_file(
    u8 bytes[160],
    const char signature[4])
{
    memset(bytes, 0, 160u);
    memcpy(bytes, signature, 4u);
    write_nitro_probe_u32(bytes + 8u, 160u);
    bytes[12] = (u8)sizeof(NNSG3dResFileHeader);
    bytes[13] = 0u;
    bytes[14] = 1u;
    bytes[15] = 0u;
    write_nitro_probe_u32(bytes + sizeof(NNSG3dResFileHeader), 20u);
    memcpy(bytes + 20u, "TEX0", 4u);
    write_nitro_probe_u32(bytes + 24u, 140u);
}

/*
 * Texture-only BTX0 members are accepted by NNS_G3dGetTex without requiring a
 * model-set registration or an NSBMD sidecar. The probe also verifies that
 * lookup follows the outer Nitro block table instead of scanning payload data.
 */
int Arkeon_Pokeplatinum_NnsG3dStandaloneTextureProbe(void)
{
    union {
        NNSG3dResFileHeader file;
        u8 bytes[160];
    } resource = { 0 };
    NNSG3dResTex *texture;

    prepare_nitro_texture_file(resource.bytes, "BTX0");
    texture = NNS_G3dGetTex(&resource.file);
    if (texture == NULL || memcmp(&texture->header.kind, "TEX0", 4u) != 0) {
        return 1;
    }

    texture->texInfo.sizeTex = 0x10u;
    texture->tex4x4Info.sizeTex = 0x20u;
    texture->plttInfo.sizePltt = 0x30u;
    if (NNS_G3dTexGetRequiredSize(texture) != 0x80u
        || NNS_G3dTex4x4GetRequiredSize(texture) != 0x100u
        || NNS_G3dPlttGetRequiredSize(texture) != 0x180u) {
        return 2;
    }

    /* BMD0 model resources may also carry a TEX0 block. */
    prepare_nitro_texture_file(resource.bytes, "BMD0");
    if (NNS_G3dGetTex(&resource.file) == NULL) {
        return 3;
    }

    /* A TEX0 byte sequence embedded in another block is not a TEX0 block. */
    prepare_nitro_texture_file(resource.bytes, "BTX0");
    memcpy(resource.bytes + 20u, "DATA", 4u);
    memcpy(resource.bytes + 48u, "TEX0", 4u);
    write_nitro_probe_u32(resource.bytes + 52u, 72u);
    if (NNS_G3dGetTex(&resource.file) != NULL) {
        return 4;
    }

    /* Reject a block offset whose header would extend beyond fileSize. */
    prepare_nitro_texture_file(resource.bytes, "BTX0");
    write_nitro_probe_u32(
        resource.bytes + sizeof(NNSG3dResFileHeader), 156u);
    if (NNS_G3dGetTex(&resource.file) != NULL) {
        return 5;
    }

    prepare_nitro_texture_file(resource.bytes, "JUNK");
    if (NNS_G3dGetTex(&resource.file) != NULL) {
        return 6;
    }

    prepare_nitro_texture_file(resource.bytes, "BTX0");
    resource.file.dataBlocks = 0u;
    if (NNS_G3dGetTex(&resource.file) != NULL) {
        return 7;
    }

    prepare_nitro_texture_file(resource.bytes, "BTX0");
    resource.file.headerSize = 0xFFFFu;
    if (NNS_G3dGetTex(&resource.file) != NULL) {
        return 8;
    }

    prepare_nitro_texture_file(resource.bytes, "BTX0");
    resource.file.headerSize = 158u;
    if (NNS_G3dGetTex(&resource.file) != NULL) {
        return 9;
    }

    return 0;
}


/*
 * Exercise NNS texture/palette upload against the real GX host ABI.
 * The Rust integration test binds VRAM A/B and E/G before calling this probe.
 */
int Arkeon_Pokeplatinum_NnsG3dTextureUploadProbe(void)
{
    union {
        NNSG3dResTex texture;
        u8 bytes[160];
    } resource = { 0 };
    union {
        NNSG3dResTex texture;
        u8 bytes[80];
    } invalid = { 0 };
    NNSG3dResTex *texture = &resource.texture;
    u32 index;
    u32 failures_before;

    texture->header.size = (u32)sizeof(resource.bytes);
    texture->texInfo.sizeTex = 2u; /* 16 bytes */
    texture->texInfo.ofsTex = 72u;
    texture->texInfo.vramKey = 0x00010002u; /* 16-byte allocation at 0x10 */

    texture->tex4x4Info.sizeTex = 2u; /* 16 bytes + 8 auxiliary bytes */
    texture->tex4x4Info.ofsTex = 88u;
    texture->tex4x4Info.ofsTexPlttIdx = 104u;
    texture->tex4x4Info.vramKey = 0x80010020u; /* compressed allocation at 0x100 */

    texture->plttInfo.sizePltt = 1u; /* 8 bytes */
    texture->plttInfo.ofsPlttData = 112u;
    texture->plttInfo.vramKey = 0x00010004u; /* palette allocation at 0x20 */

    for (index = 0; index < 16u; index++) {
        resource.bytes[72u + index] = (u8)(0x10u + index);
        resource.bytes[88u + index] = (u8)(0x30u + index);
    }
    for (index = 0; index < 8u; index++) {
        resource.bytes[104u + index] = (u8)(0x50u + index);
        resource.bytes[112u + index] = (u8)(0x70u + index);
    }

    failures_before = Arkeon_NNS_G3dTextureFailureCount();
    NNS_G3dTexLoad(texture, TRUE);
    NNS_G3dPlttLoad(texture, TRUE);
    if ((texture->texInfo.flag & 1u) == 0u) {
        return 1;
    }
    if ((texture->tex4x4Info.flag & 1u) == 0u) {
        return 2;
    }
    if ((texture->plttInfo.flag & 1u) == 0u) {
        return 3;
    }
    if (Arkeon_NNS_G3dTextureFailureCount() != failures_before) {
        return 4;
    }

    invalid.texture.header.size = (u32)sizeof(invalid.bytes);
    invalid.texture.texInfo.sizeTex = 2u;
    invalid.texture.texInfo.ofsTex = 76u; /* 76 + 16 > 80 */
    invalid.texture.texInfo.vramKey = 0x00010008u;
    invalid.texture.plttInfo.sizePltt = 1u;
    invalid.texture.plttInfo.ofsPlttData = 76u; /* 76 + 8 > 80 */
    invalid.texture.plttInfo.vramKey = 0x0001000Cu;

    failures_before = Arkeon_NNS_G3dTextureFailureCount();
    NNS_G3dTexLoad(&invalid.texture, TRUE);
    NNS_G3dPlttLoad(&invalid.texture, TRUE);
    if ((invalid.texture.texInfo.flag & 1u) != 0u
        || (invalid.texture.plttInfo.flag & 1u) != 0u
        || Arkeon_NNS_G3dTextureFailureCount() != failures_before + 2u) {
        return 2;
    }

    return 0;
}

/* Verify the original GFD key ABI through the engine's session callbacks. */
int Arkeon_Pokeplatinum_NnsGfdAllocatorProbe(void)
{
    NNSGfdTexKey normal;
    NNSGfdTexKey compressed;
    NNSGfdPlttKey palette;
    u32 normal_address;
    u32 compressed_address;
    u32 palette_address;

    normal = NNS_GfdAllocTexVram(32u, FALSE, 0u);
    compressed = NNS_GfdAllocTexVram(32u, TRUE, 0u);
    palette = NNS_GfdAllocPlttVram(8u, TRUE, 0u);
    if (normal == NNS_GFD_ALLOC_ERROR_TEXKEY) {
        return 1;
    }
    if (compressed == NNS_GFD_ALLOC_ERROR_TEXKEY) {
        return 2;
    }
    if (palette == NNS_GFD_ALLOC_ERROR_PLTTKEY) {
        return 3;
    }

    normal_address = NNS_GfdGetTexKeyAddr(normal);
    compressed_address = NNS_GfdGetTexKeyAddr(compressed);
    palette_address = NNS_GfdGetPlttKeyAddr(palette);
    if ((normal & 0x80000000u) != 0u
        || (compressed & 0x80000000u) == 0u
        || normal_address == compressed_address
        || (normal_address & 15u) != 0u
        || (compressed_address & 15u) != 0u
        || (palette_address & 7u) != 0u) {
        return 4;
    }

    if (NNS_GfdFreeTexVram(normal) != 0u) {
        return 5;
    }
    if (NNS_GfdFreeTexVram(normal) == 0u) {
        return 6;
    }
    if (NNS_GfdFreeTexVram(compressed) != 0u) {
        return 7;
    }
    if (NNS_GfdFreePlttVram(palette) != 0) {
        return 8;
    }
    if (NNS_GfdFreePlttVram(palette) == 0) {
        return 9;
    }
    return 0;
}


/*
 * Run the Easy3D-style default setup path against a compact BTX0/TEX0 file.
 * The caller binds texture and palette VRAM banks before entering this probe.
 */
int Arkeon_Pokeplatinum_NnsG3dDefaultSetupProbe(void)
{
    union {
        u32 alignment[32];
        u8 bytes[128];
    } resource = { { 0 } };
    NNSG3dResFileHeader *header = (NNSG3dResFileHeader *)resource.bytes;
    NNSG3dResTex *texture = (NNSG3dResTex *)(resource.bytes + 20u);
    u32 index;

    memcpy(resource.bytes, "BTX0", 4u);
    write_nitro_probe_u32(resource.bytes + 8u, 116u);
    header->byteOrder = 0xFFFEu;
    header->version = 0x0100u;
    header->headerSize = 16u;
    header->dataBlocks = 1u;
    write_nitro_probe_u32(resource.bytes + 16u, 20u);

    memcpy(resource.bytes + 20u, "TEX0", 4u);
    write_nitro_probe_u32(resource.bytes + 24u, 96u);
    texture->texInfo.sizeTex = 2u;
    texture->texInfo.ofsTex = 72u;
    texture->plttInfo.sizePltt = 1u;
    texture->plttInfo.ofsPlttData = 88u;

    for (index = 0; index < 16u; index++) {
        resource.bytes[20u + 72u + index] = (u8)(0x21u + index);
    }
    for (index = 0; index < 8u; index++) {
        resource.bytes[20u + 88u + index] = (u8)(0x61u + index);
    }

    if (!NNS_G3dResDefaultSetup(header)) {
        return 1;
    }
    if ((texture->texInfo.flag & 1u) == 0u) {
        return 2;
    }
    if ((texture->plttInfo.flag & 1u) == 0u) {
        return 3;
    }
    if (texture->texInfo.vramKey == 0u || texture->plttInfo.vramKey == 0u) {
        return 4;
    }
    return 0;
}
