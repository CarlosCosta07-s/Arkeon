#include <SDL3/SDL.h>
#if defined(ARKEON_SDL3_GL_HOST)
#include <SDL3/SDL_opengl.h>
#endif
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define ARKEON_KEY_A       (1u << 0)
#define ARKEON_KEY_B       (1u << 1)
#define ARKEON_KEY_SELECT  (1u << 2)
#define ARKEON_KEY_START   (1u << 3)
#define ARKEON_KEY_RIGHT   (1u << 4)
#define ARKEON_KEY_LEFT    (1u << 5)
#define ARKEON_KEY_UP      (1u << 6)
#define ARKEON_KEY_DOWN    (1u << 7)
#define ARKEON_KEY_R       (1u << 8)
#define ARKEON_KEY_L       (1u << 9)
#define ARKEON_KEY_X       (1u << 10)
#define ARKEON_KEY_Y       (1u << 11)

typedef struct ArkeonSdl3Input {
    uint16_t buttons;
    uint8_t stylus_down;
    uint8_t quit_requested;
    int32_t stylus_x;
    int32_t stylus_y;
    int32_t window_width;
    int32_t window_height;
} ArkeonSdl3Input;

#if defined(ARKEON_SDL3_GL_HOST)
/*
 * This narrow canvas presenter follows the generic screen quad and sharp
 * sampling rule in Project-Holon/eidos engine/platform/plat_gl.c (MIT,
 * revision 279f67100a5cc5f2bccd255cd6f02e6a8a8ac4ce). Eidos' DS 3D/2D GPU
 * pipelines remain separate until Arkeon supplies G3dSnapshot/G2dGpuFrame.
 */
typedef struct ArkeonGlApi {
    GLuint (GLAPIENTRY *create_shader)(GLenum);
    void (GLAPIENTRY *shader_source)(GLuint, GLsizei, const GLchar *const *, const GLint *);
    void (GLAPIENTRY *compile_shader)(GLuint);
    void (GLAPIENTRY *get_shader_iv)(GLuint, GLenum, GLint *);
    void (GLAPIENTRY *get_shader_log)(GLuint, GLsizei, GLsizei *, GLchar *);
    GLuint (GLAPIENTRY *create_program)(void);
    void (GLAPIENTRY *attach_shader)(GLuint, GLuint);
    void (GLAPIENTRY *link_program)(GLuint);
    void (GLAPIENTRY *get_program_iv)(GLuint, GLenum, GLint *);
    void (GLAPIENTRY *get_program_log)(GLuint, GLsizei, GLsizei *, GLchar *);
    void (GLAPIENTRY *delete_shader)(GLuint);
    void (GLAPIENTRY *delete_program)(GLuint);
    void (GLAPIENTRY *use_program)(GLuint);
    GLint (GLAPIENTRY *get_uniform_location)(GLuint, const GLchar *);
    void (GLAPIENTRY *uniform_1i)(GLint, GLint);
    void (GLAPIENTRY *uniform_2f)(GLint, GLfloat, GLfloat);
    void (GLAPIENTRY *uniform_4f)(GLint, GLfloat, GLfloat, GLfloat, GLfloat);
    void (GLAPIENTRY *gen_vertex_arrays)(GLsizei, GLuint *);
    void (GLAPIENTRY *bind_vertex_array)(GLuint);
    void (GLAPIENTRY *delete_vertex_arrays)(GLsizei, const GLuint *);
    void (GLAPIENTRY *gen_textures)(GLsizei, GLuint *);
    void (GLAPIENTRY *bind_texture)(GLenum, GLuint);
    void (GLAPIENTRY *delete_textures)(GLsizei, const GLuint *);
    void (GLAPIENTRY *tex_parameter_i)(GLenum, GLenum, GLint);
    void (GLAPIENTRY *pixel_store_i)(GLenum, GLint);
    void (GLAPIENTRY *tex_image_2d)(GLenum, GLint, GLint, GLsizei, GLsizei, GLint,
                                  GLenum, GLenum, const void *);
    void (GLAPIENTRY *tex_sub_image_2d)(GLenum, GLint, GLint, GLint, GLsizei, GLsizei,
                                      GLenum, GLenum, const void *);
    void (GLAPIENTRY *viewport)(GLint, GLint, GLsizei, GLsizei);
    void (GLAPIENTRY *clear_color)(GLfloat, GLfloat, GLfloat, GLfloat);
    void (GLAPIENTRY *clear)(GLbitfield);
    void (GLAPIENTRY *draw_arrays)(GLenum, GLint, GLsizei);
    GLuint program;
    GLuint vao;
    GLuint texture;
    GLint uniform_rect;
    GLint uniform_tex;
    GLint uniform_texsize;
    GLint uniform_dstsize;
} ArkeonGlApi;
#endif

typedef struct ArkeonSdl3Host {
    SDL_Window *window;
    SDL_Renderer *renderer;
    SDL_Texture *canvas;
#if defined(ARKEON_SDL3_GL_HOST)
    SDL_GLContext gl_context;
    ArkeonGlApi gl;
#endif
    SDL_AudioStream *audio_stream;
    SDL_Gamepad *gamepad;
    uint32_t canvas_width;
    uint32_t canvas_height;
    uint16_t buttons;
    int stylus_down;
    int stylus_x;
    int stylus_y;
    int quit_requested;
    int mouse_down;
    uint64_t perf_frequency;
    uint64_t next_frame_counter;
    uint64_t frame_remainder;
} ArkeonSdl3Host;

#if defined(ARKEON_SDL3_GL_HOST)
#define LOAD_GL(field, type, symbol) do { \
    host->gl.field = (type)SDL_GL_GetProcAddress(symbol); \
    if (host->gl.field == NULL) { \
        SDL_SetError("OpenGL entry point missing: %s", symbol); \
        return -1; \
    } \
} while (0)

/* Resolve every entry point through SDL so the host does not depend on a
 * platform-specific OpenGL loader library. */
static int arkeon_gl_load(ArkeonSdl3Host *host)
{
    LOAD_GL(create_shader, GLuint (GLAPIENTRY *)(GLenum), "glCreateShader");
    LOAD_GL(shader_source, void (GLAPIENTRY *)(GLuint, GLsizei, const GLchar *const *, const GLint *), "glShaderSource");
    LOAD_GL(compile_shader, void (GLAPIENTRY *)(GLuint), "glCompileShader");
    LOAD_GL(get_shader_iv, void (GLAPIENTRY *)(GLuint, GLenum, GLint *), "glGetShaderiv");
    LOAD_GL(get_shader_log, void (GLAPIENTRY *)(GLuint, GLsizei, GLsizei *, GLchar *), "glGetShaderInfoLog");
    LOAD_GL(create_program, GLuint (GLAPIENTRY *)(void), "glCreateProgram");
    LOAD_GL(attach_shader, void (GLAPIENTRY *)(GLuint, GLuint), "glAttachShader");
    LOAD_GL(link_program, void (GLAPIENTRY *)(GLuint), "glLinkProgram");
    LOAD_GL(get_program_iv, void (GLAPIENTRY *)(GLuint, GLenum, GLint *), "glGetProgramiv");
    LOAD_GL(get_program_log, void (GLAPIENTRY *)(GLuint, GLsizei, GLsizei *, GLchar *), "glGetProgramInfoLog");
    LOAD_GL(delete_shader, void (GLAPIENTRY *)(GLuint), "glDeleteShader");
    LOAD_GL(delete_program, void (GLAPIENTRY *)(GLuint), "glDeleteProgram");
    LOAD_GL(use_program, void (GLAPIENTRY *)(GLuint), "glUseProgram");
    LOAD_GL(get_uniform_location, GLint (GLAPIENTRY *)(GLuint, const GLchar *), "glGetUniformLocation");
    LOAD_GL(uniform_1i, void (GLAPIENTRY *)(GLint, GLint), "glUniform1i");
    LOAD_GL(uniform_2f, void (GLAPIENTRY *)(GLint, GLfloat, GLfloat), "glUniform2f");
    LOAD_GL(uniform_4f, void (GLAPIENTRY *)(GLint, GLfloat, GLfloat, GLfloat, GLfloat), "glUniform4f");
    LOAD_GL(gen_vertex_arrays, void (GLAPIENTRY *)(GLsizei, GLuint *), "glGenVertexArrays");
    LOAD_GL(bind_vertex_array, void (GLAPIENTRY *)(GLuint), "glBindVertexArray");
    LOAD_GL(delete_vertex_arrays, void (GLAPIENTRY *)(GLsizei, const GLuint *), "glDeleteVertexArrays");
    LOAD_GL(gen_textures, void (GLAPIENTRY *)(GLsizei, GLuint *), "glGenTextures");
    LOAD_GL(bind_texture, void (GLAPIENTRY *)(GLenum, GLuint), "glBindTexture");
    LOAD_GL(delete_textures, void (GLAPIENTRY *)(GLsizei, const GLuint *), "glDeleteTextures");
    LOAD_GL(tex_parameter_i, void (GLAPIENTRY *)(GLenum, GLenum, GLint), "glTexParameteri");
    LOAD_GL(pixel_store_i, void (GLAPIENTRY *)(GLenum, GLint), "glPixelStorei");
    LOAD_GL(tex_image_2d,
            void (GLAPIENTRY *)(GLenum, GLint, GLint, GLsizei, GLsizei, GLint, GLenum, GLenum, const void *),
            "glTexImage2D");
    LOAD_GL(tex_sub_image_2d,
            void (GLAPIENTRY *)(GLenum, GLint, GLint, GLint, GLsizei, GLsizei, GLenum, GLenum, const void *),
            "glTexSubImage2D");
    LOAD_GL(viewport, void (GLAPIENTRY *)(GLint, GLint, GLsizei, GLsizei), "glViewport");
    LOAD_GL(clear_color, void (GLAPIENTRY *)(GLfloat, GLfloat, GLfloat, GLfloat), "glClearColor");
    LOAD_GL(clear, void (GLAPIENTRY *)(GLbitfield), "glClear");
    LOAD_GL(draw_arrays, void (GLAPIENTRY *)(GLenum, GLint, GLsizei), "glDrawArrays");
    return 0;
}

#undef LOAD_GL

static GLuint arkeon_gl_compile_shader(
    ArkeonSdl3Host *host,
    GLenum type,
    const char *source)
{
    GLuint shader = host->gl.create_shader(type);
    GLint compiled = 0;
    if (shader == 0) return 0;
    host->gl.shader_source(shader, 1, (const GLchar *const *)&source, NULL);
    host->gl.compile_shader(shader);
    host->gl.get_shader_iv(shader, GL_COMPILE_STATUS, &compiled);
    if (!compiled) {
        char log[1024] = {0};
        host->gl.get_shader_log(shader, (GLsizei)sizeof(log), NULL, log);
        SDL_SetError("OpenGL shader compile failed: %s", log);
        host->gl.delete_shader(shader);
        return 0;
    }
    return shader;
}

static int arkeon_gl_init(ArkeonSdl3Host *host)
{
    static const char *vertex_source =
        "#version 330 core\n"
        "uniform vec4 rect;\n"
        "out vec2 uv;\n"
        "void main() {\n"
        " vec2 c = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1));\n"
        " uv = vec2(c.x, 1.0 - c.y);\n"
        " gl_Position = vec4(mix(rect.xy, rect.zw, c), 0.0, 1.0);\n"
        "}\n";
    /* Eidos' seam-aware scaling keeps integer multiples pixel-sharp while
     * avoiding harsh nearest-neighbour steps at fractional window sizes. */
    static const char *fragment_source =
        "#version 330 core\n"
        "uniform sampler2D tex;\n"
        "uniform vec2 texsize;\n"
        "uniform vec2 dstsize;\n"
        "in vec2 uv;\n"
        "out vec4 color;\n"
        "vec3 sharp(sampler2D s, vec2 p, vec2 ts, vec2 ds) {\n"
        " vec2 t = p * ts; vec2 sc = ds / ts;\n"
        " if (sc.x >= 1.0 && all(equal(sc, floor(sc))) && sc.x == sc.y)\n"
        "  return texelFetch(s, ivec2(clamp(floor(t), vec2(0.0), ts - 1.0)), 0).rgb;\n"
        " vec2 seam = floor(t + 0.5);\n"
        " vec2 q = seam + clamp((t - seam) * sc, -0.5, 0.5);\n"
        " q = mix(t, q, step(vec2(1.0), sc));\n"
        " return texture(s, q / ts).rgb;\n"
        "}\n"
        "void main() { color = vec4(sharp(tex, uv, texsize, dstsize), 1.0); }\n";

    GLuint vertex = 0;
    GLuint fragment = 0;
    GLint linked = 0;
    if (arkeon_gl_load(host) != 0) return -1;

    vertex = arkeon_gl_compile_shader(host, GL_VERTEX_SHADER, vertex_source);
    fragment = arkeon_gl_compile_shader(host, GL_FRAGMENT_SHADER, fragment_source);
    if (vertex == 0 || fragment == 0) goto fail;

    host->gl.program = host->gl.create_program();
    if (host->gl.program == 0) goto fail;
    host->gl.attach_shader(host->gl.program, vertex);
    host->gl.attach_shader(host->gl.program, fragment);
    host->gl.link_program(host->gl.program);
    host->gl.get_program_iv(host->gl.program, GL_LINK_STATUS, &linked);
    if (!linked) {
        char log[1024] = {0};
        host->gl.get_program_log(host->gl.program, (GLsizei)sizeof(log), NULL, log);
        SDL_SetError("OpenGL program link failed: %s", log);
        goto fail;
    }

    host->gl.uniform_rect = host->gl.get_uniform_location(host->gl.program, "rect");
    host->gl.uniform_tex = host->gl.get_uniform_location(host->gl.program, "tex");
    host->gl.uniform_texsize = host->gl.get_uniform_location(host->gl.program, "texsize");
    host->gl.uniform_dstsize = host->gl.get_uniform_location(host->gl.program, "dstsize");
    if (host->gl.uniform_rect < 0 || host->gl.uniform_tex < 0
        || host->gl.uniform_texsize < 0 || host->gl.uniform_dstsize < 0) goto fail;

    host->gl.gen_vertex_arrays(1, &host->gl.vao);
    host->gl.bind_vertex_array(host->gl.vao);
    host->gl.gen_textures(1, &host->gl.texture);
    host->gl.bind_texture(GL_TEXTURE_2D, host->gl.texture);
    host->gl.tex_parameter_i(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
    host->gl.tex_parameter_i(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
    host->gl.tex_parameter_i(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
    host->gl.tex_parameter_i(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
    host->gl.pixel_store_i(GL_UNPACK_ALIGNMENT, 1);
    host->gl.tex_image_2d(GL_TEXTURE_2D, 0, GL_RGBA8, (GLsizei)host->canvas_width,
                          (GLsizei)host->canvas_height, 0, GL_RGBA, GL_UNSIGNED_BYTE, NULL);
    host->gl.use_program(host->gl.program);
    host->gl.uniform_1i(host->gl.uniform_tex, 0);
    host->gl.bind_vertex_array(0);
    host->gl.delete_shader(vertex);
    host->gl.delete_shader(fragment);
    return 0;

fail:
    if (vertex != 0) host->gl.delete_shader(vertex);
    if (fragment != 0) host->gl.delete_shader(fragment);
    return -1;
}

static void arkeon_gl_destroy(ArkeonSdl3Host *host)
{
    if (host->gl.texture != 0 && host->gl.delete_textures != NULL) {
        host->gl.delete_textures(1, &host->gl.texture);
    }
    if (host->gl.vao != 0 && host->gl.delete_vertex_arrays != NULL) {
        host->gl.delete_vertex_arrays(1, &host->gl.vao);
    }
    if (host->gl.program != 0 && host->gl.delete_program != NULL) {
        host->gl.delete_program(host->gl.program);
    }
}

static int arkeon_gl_present(ArkeonSdl3Host *host, const uint8_t *rgba)
{
    int width = 0;
    int height = 0;
    float scale_x;
    float scale_y;
    float scale;
    float dst_w;
    float dst_h;
    float left;
    float bottom;

    if (!SDL_GetWindowSizeInPixels(host->window, &width, &height)
        || width <= 0 || height <= 0) return 1;

    host->gl.bind_texture(GL_TEXTURE_2D, host->gl.texture);
    host->gl.pixel_store_i(GL_UNPACK_ALIGNMENT, 1);
    host->gl.tex_sub_image_2d(GL_TEXTURE_2D, 0, 0, 0, (GLsizei)host->canvas_width,
                              (GLsizei)host->canvas_height, GL_RGBA, GL_UNSIGNED_BYTE, rgba);

    scale_x = (float)width / (float)host->canvas_width;
    scale_y = (float)height / (float)host->canvas_height;
    scale = scale_x < scale_y ? scale_x : scale_y;
    dst_w = (float)host->canvas_width * scale;
    dst_h = (float)host->canvas_height * scale;
    left = ((float)width - dst_w) * 0.5f;
    bottom = ((float)height - dst_h) * 0.5f;

    host->gl.viewport(0, 0, width, height);
    host->gl.clear_color(0.f, 0.f, 0.f, 1.f);
    host->gl.clear(GL_COLOR_BUFFER_BIT);
    host->gl.use_program(host->gl.program);
    host->gl.uniform_4f(
        host->gl.uniform_rect,
        left * 2.f / (float)width - 1.f,
        bottom * 2.f / (float)height - 1.f,
        (left + dst_w) * 2.f / (float)width - 1.f,
        (bottom + dst_h) * 2.f / (float)height - 1.f);
    host->gl.uniform_2f(host->gl.uniform_texsize, (float)host->canvas_width,
                        (float)host->canvas_height);
    host->gl.uniform_2f(host->gl.uniform_dstsize, dst_w, dst_h);
    host->gl.bind_vertex_array(host->gl.vao);
    host->gl.draw_arrays(GL_TRIANGLE_STRIP, 0, 4);
    return SDL_GL_SwapWindow(host->window) ? 0 : -1;
}
#endif

static void set_button(ArkeonSdl3Host *host, uint16_t mask, int down)
{
    if (down) {
        host->buttons |= mask;
    } else {
        host->buttons &= (uint16_t)~mask;
    }
}

static uint16_t key_mask(SDL_Scancode scancode)
{
    switch (scancode) {
    case SDL_SCANCODE_X: return ARKEON_KEY_A;
    case SDL_SCANCODE_Z: return ARKEON_KEY_B;
    case SDL_SCANCODE_RSHIFT: return ARKEON_KEY_SELECT;
    case SDL_SCANCODE_RETURN: return ARKEON_KEY_START;
    case SDL_SCANCODE_RIGHT: return ARKEON_KEY_RIGHT;
    case SDL_SCANCODE_LEFT: return ARKEON_KEY_LEFT;
    case SDL_SCANCODE_UP: return ARKEON_KEY_UP;
    case SDL_SCANCODE_DOWN: return ARKEON_KEY_DOWN;
    case SDL_SCANCODE_E: return ARKEON_KEY_R;
    case SDL_SCANCODE_Q: return ARKEON_KEY_L;
    case SDL_SCANCODE_S: return ARKEON_KEY_X;
    case SDL_SCANCODE_A: return ARKEON_KEY_Y;
    default: return 0;
    }
}

static uint16_t gamepad_mask(SDL_GamepadButton button)
{
    switch (button) {
    case SDL_GAMEPAD_BUTTON_EAST: return ARKEON_KEY_A;
    case SDL_GAMEPAD_BUTTON_SOUTH: return ARKEON_KEY_B;
    case SDL_GAMEPAD_BUTTON_BACK: return ARKEON_KEY_SELECT;
    case SDL_GAMEPAD_BUTTON_START: return ARKEON_KEY_START;
    case SDL_GAMEPAD_BUTTON_DPAD_RIGHT: return ARKEON_KEY_RIGHT;
    case SDL_GAMEPAD_BUTTON_DPAD_LEFT: return ARKEON_KEY_LEFT;
    case SDL_GAMEPAD_BUTTON_DPAD_UP: return ARKEON_KEY_UP;
    case SDL_GAMEPAD_BUTTON_DPAD_DOWN: return ARKEON_KEY_DOWN;
    case SDL_GAMEPAD_BUTTON_RIGHT_SHOULDER: return ARKEON_KEY_R;
    case SDL_GAMEPAD_BUTTON_LEFT_SHOULDER: return ARKEON_KEY_L;
    case SDL_GAMEPAD_BUTTON_NORTH: return ARKEON_KEY_X;
    case SDL_GAMEPAD_BUTTON_WEST: return ARKEON_KEY_Y;
    default: return 0;
    }
}

static void update_stylus(ArkeonSdl3Host *host, float x, float y)
{
    int window_width = 0;
    int window_height = 0;
    float scale_x;
    float scale_y;
    float scale;
    float offset_x;
    float offset_y;
    float canvas_x;
    float canvas_y;

    SDL_GetWindowSize(host->window, &window_width, &window_height);
    if (window_width <= 0 || window_height <= 0) {
        host->stylus_down = 0;
        return;
    }

    scale_x = (float)window_width / (float)host->canvas_width;
    scale_y = (float)window_height / (float)host->canvas_height;
    scale = scale_x < scale_y ? scale_x : scale_y;
    offset_x = ((float)window_width - (float)host->canvas_width * scale) * 0.5f;
    offset_y = ((float)window_height - (float)host->canvas_height * scale) * 0.5f;
    canvas_x = (x - offset_x) / scale;
    canvas_y = (y - offset_y) / scale;

    /* The touch target is the lower DS screen in a vertical two-screen canvas. */
    if (canvas_x < 0.0f || canvas_x >= (float)host->canvas_width
        || canvas_y < (float)host->canvas_height * 0.5f
        || canvas_y >= (float)host->canvas_height) {
        host->stylus_down = 0;
        return;
    }

    host->stylus_x = (int)(canvas_x * 256.0f / (float)host->canvas_width);
    host->stylus_y = (int)((canvas_y - (float)host->canvas_height * 0.5f)
                           * 192.0f / ((float)host->canvas_height * 0.5f));
    if (host->stylus_x < 0) host->stylus_x = 0;
    if (host->stylus_x > 255) host->stylus_x = 255;
    if (host->stylus_y < 0) host->stylus_y = 0;
    if (host->stylus_y > 191) host->stylus_y = 191;
    host->stylus_down = 1;
}

static void *sdl3_host_create(
    const char *title,
    uint32_t canvas_width,
    uint32_t canvas_height,
    int vsync,
    int use_opengl)
{
    ArkeonSdl3Host *host;
    SDL_AudioSpec audio_spec;

    if (title == NULL || canvas_width == 0 || canvas_height == 0
        || canvas_width > 4096u || canvas_height > 4096u) {
        return NULL;
    }
    if (!SDL_Init(SDL_INIT_VIDEO | SDL_INIT_AUDIO | SDL_INIT_GAMEPAD | SDL_INIT_EVENTS)) {
        return NULL;
    }

    host = (ArkeonSdl3Host *)calloc(1, sizeof(*host));
    if (host == NULL) {
        SDL_Quit();
        return NULL;
    }
    host->canvas_width = canvas_width;
    host->canvas_height = canvas_height;
    host->perf_frequency = SDL_GetPerformanceFrequency();
    if (host->perf_frequency == 0) {
        host->perf_frequency = 1000000000ull;
    }
    host->next_frame_counter = SDL_GetPerformanceCounter();

#if defined(ARKEON_SDL3_GL_HOST)
    if (use_opengl) {
        if (!SDL_GL_SetAttribute(SDL_GL_CONTEXT_MAJOR_VERSION, 3)
            || !SDL_GL_SetAttribute(SDL_GL_CONTEXT_MINOR_VERSION, 3)
            || !SDL_GL_SetAttribute(SDL_GL_CONTEXT_PROFILE_MASK, SDL_GL_CONTEXT_PROFILE_CORE)
            || !SDL_GL_SetAttribute(SDL_GL_DOUBLEBUFFER, 1)) {
            goto fail;
        }
    }
#else
    if (use_opengl) goto fail;
#endif
    host->window = SDL_CreateWindow(
        title, (int)canvas_width * 2, (int)canvas_height * 2,
        SDL_WINDOW_RESIZABLE | SDL_WINDOW_HIGH_PIXEL_DENSITY
#if defined(ARKEON_SDL3_GL_HOST)
            | (use_opengl ? SDL_WINDOW_OPENGL : 0)
#endif
    );
    if (host->window == NULL) goto fail;

#if defined(ARKEON_SDL3_GL_HOST)
    if (use_opengl) {
        host->gl_context = SDL_GL_CreateContext(host->window);
        if (host->gl_context == NULL || !SDL_GL_MakeCurrent(host->window, host->gl_context)) goto fail;
        if (arkeon_gl_init(host) != 0) goto fail;
        (void)SDL_GL_SetSwapInterval(vsync ? 1 : 0);
    } else
#endif
    {
        host->renderer = SDL_CreateRenderer(host->window, NULL);
        if (host->renderer == NULL) {
            host->renderer = SDL_CreateRenderer(host->window, "software");
        }
        if (host->renderer == NULL) goto fail;
        (void)SDL_SetRenderVSync(host->renderer, vsync ? 1 : 0);
        (void)SDL_SetRenderDrawColor(host->renderer, 0, 0, 0, 255);

        host->canvas = SDL_CreateTexture(
            host->renderer, SDL_PIXELFORMAT_RGBA32, SDL_TEXTUREACCESS_STREAMING,
            (int)canvas_width, (int)canvas_height);
        if (host->canvas == NULL) goto fail;
        (void)SDL_SetTextureScaleMode(host->canvas, SDL_SCALEMODE_NEAREST);
    }

    SDL_zero(audio_spec);
    audio_spec.freq = 32768;
    audio_spec.format = SDL_AUDIO_S16;
    audio_spec.channels = 2;
    host->audio_stream = SDL_OpenAudioDeviceStream(
        SDL_AUDIO_DEVICE_DEFAULT_PLAYBACK, &audio_spec, NULL, NULL);
    if (host->audio_stream != NULL) {
        (void)SDL_ResumeAudioStreamDevice(host->audio_stream);
    }

    {
        int count = 0;
        SDL_JoystickID *gamepads = SDL_GetGamepads(&count);
        if (gamepads != NULL && count > 0) {
            host->gamepad = SDL_OpenGamepad(gamepads[0]);
        }
        SDL_free(gamepads);
    }
    return host;

fail:
    if (host->audio_stream != NULL) SDL_DestroyAudioStream(host->audio_stream);
    if (host->gamepad != NULL) SDL_CloseGamepad(host->gamepad);
    if (host->canvas != NULL) SDL_DestroyTexture(host->canvas);
    if (host->renderer != NULL) SDL_DestroyRenderer(host->renderer);
#if defined(ARKEON_SDL3_GL_HOST)
    if (host->gl_context != NULL) {
        (void)SDL_GL_MakeCurrent(host->window, host->gl_context);
        arkeon_gl_destroy(host);
        SDL_GL_DestroyContext(host->gl_context);
    }
#endif
    if (host->window != NULL) SDL_DestroyWindow(host->window);
    free(host);
    SDL_Quit();
    return NULL;
}

void *arkeon_sdl3_host_create(
    const char *title,
    uint32_t canvas_width,
    uint32_t canvas_height,
    int vsync)
{
    return sdl3_host_create(title, canvas_width, canvas_height, vsync, 0);
}

#if defined(ARKEON_SDL3_GL_HOST)
void *arkeon_sdl3_gl_host_create(
    const char *title,
    uint32_t canvas_width,
    uint32_t canvas_height,
    int vsync)
{
    return sdl3_host_create(title, canvas_width, canvas_height, vsync, 1);
}
#endif

void arkeon_sdl3_host_destroy(void *opaque)
{
    ArkeonSdl3Host *host = (ArkeonSdl3Host *)opaque;
    if (host == NULL) return;
    if (host->audio_stream != NULL) SDL_DestroyAudioStream(host->audio_stream);
    if (host->gamepad != NULL) SDL_CloseGamepad(host->gamepad);
    if (host->canvas != NULL) SDL_DestroyTexture(host->canvas);
    if (host->renderer != NULL) SDL_DestroyRenderer(host->renderer);
#if defined(ARKEON_SDL3_GL_HOST)
    if (host->gl_context != NULL) {
        (void)SDL_GL_MakeCurrent(host->window, host->gl_context);
        arkeon_gl_destroy(host);
        SDL_GL_DestroyContext(host->gl_context);
    }
#endif
    if (host->window != NULL) SDL_DestroyWindow(host->window);
    free(host);
    SDL_Quit();
}

const char *arkeon_sdl3_host_last_error(void)
{
    return SDL_GetError();
}

int arkeon_sdl3_host_audio_available(const void *opaque)
{
    const ArkeonSdl3Host *host = (const ArkeonSdl3Host *)opaque;
    return host != NULL && host->audio_stream != NULL;
}

int arkeon_sdl3_host_submit_audio(void *opaque, const int16_t *stereo, uint32_t frames)
{
    ArkeonSdl3Host *host = (ArkeonSdl3Host *)opaque;
    uint64_t byte_count;
    if (host == NULL || host->audio_stream == NULL || (stereo == NULL && frames != 0u)) {
        return -1;
    }
    byte_count = (uint64_t)frames * 2u * sizeof(int16_t);
    if (byte_count > 16u * 1024u * 1024u) return -2;
    if (frames == 0u) return 0;
    return SDL_PutAudioStreamData(host->audio_stream, stereo, (int)byte_count) ? 0 : -3;
}

int arkeon_sdl3_host_poll(void *opaque, ArkeonSdl3Input *output)
{
    ArkeonSdl3Host *host = (ArkeonSdl3Host *)opaque;
    SDL_Event event;
    int width = 0;
    int height = 0;
    if (host == NULL || output == NULL) return -1;

    while (SDL_PollEvent(&event)) {
        switch (event.type) {
        case SDL_EVENT_QUIT:
        case SDL_EVENT_WINDOW_CLOSE_REQUESTED:
            host->quit_requested = 1;
            break;
        case SDL_EVENT_WINDOW_FOCUS_LOST:
            host->buttons = 0;
            host->stylus_down = 0;
            host->mouse_down = 0;
            break;
        case SDL_EVENT_KEY_DOWN:
        case SDL_EVENT_KEY_UP:
            if (!event.key.repeat) {
                set_button(host, key_mask(event.key.scancode), event.type == SDL_EVENT_KEY_DOWN);
            }
            break;
        case SDL_EVENT_MOUSE_BUTTON_DOWN:
            if (event.button.button == SDL_BUTTON_LEFT) {
                host->mouse_down = 1;
                update_stylus(host, event.button.x, event.button.y);
            }
            break;
        case SDL_EVENT_MOUSE_BUTTON_UP:
            if (event.button.button == SDL_BUTTON_LEFT) {
                host->mouse_down = 0;
                host->stylus_down = 0;
            }
            break;
        case SDL_EVENT_MOUSE_MOTION:
            if (host->mouse_down) update_stylus(host, event.motion.x, event.motion.y);
            break;
        case SDL_EVENT_FINGER_DOWN:
        case SDL_EVENT_FINGER_MOTION:
            SDL_GetWindowSize(host->window, &width, &height);
            update_stylus(host, event.tfinger.x * (float)width, event.tfinger.y * (float)height);
            break;
        case SDL_EVENT_FINGER_UP:
        case SDL_EVENT_FINGER_CANCELED:
            host->stylus_down = 0;
            break;
        case SDL_EVENT_GAMEPAD_ADDED:
            if (host->gamepad == NULL) host->gamepad = SDL_OpenGamepad(event.gdevice.which);
            break;
        case SDL_EVENT_GAMEPAD_REMOVED:
            if (host->gamepad != NULL
                && SDL_GetGamepadID(host->gamepad) == event.gdevice.which) {
                SDL_CloseGamepad(host->gamepad);
                host->gamepad = NULL;
                host->buttons = 0;
            }
            break;
        case SDL_EVENT_GAMEPAD_BUTTON_DOWN:
        case SDL_EVENT_GAMEPAD_BUTTON_UP:
            if (host->gamepad != NULL
                && SDL_GetGamepadID(host->gamepad) == event.gbutton.which) {
                set_button(host, gamepad_mask((SDL_GamepadButton)event.gbutton.button),
                           event.type == SDL_EVENT_GAMEPAD_BUTTON_DOWN);
            }
            break;
        default:
            break;
        }
    }

    SDL_GetWindowSize(host->window, &width, &height);
    output->buttons = host->buttons;
    output->stylus_down = host->stylus_down ? 1u : 0u;
    output->quit_requested = host->quit_requested ? 1u : 0u;
    output->stylus_x = host->stylus_x;
    output->stylus_y = host->stylus_y;
    output->window_width = width;
    output->window_height = height;
    host->quit_requested = 0;
    return 0;
}

int arkeon_sdl3_host_present(void *opaque, const uint8_t *rgba, size_t bytes)
{
    ArkeonSdl3Host *host = (ArkeonSdl3Host *)opaque;
    int width = 0;
    int height = 0;
    SDL_FRect dst;
    float scale_x;
    float scale_y;
    float scale;
    if (host == NULL || rgba == NULL) return -1;
    if (bytes != (size_t)host->canvas_width * (size_t)host->canvas_height * 4u) return -2;
#if defined(ARKEON_SDL3_GL_HOST)
    if (host->gl_context != NULL) return arkeon_gl_present(host, rgba);
#endif
    if (!SDL_UpdateTexture(host->canvas, NULL, rgba, (int)host->canvas_width * 4)) return -3;
    SDL_GetWindowSize(host->window, &width, &height);
    if (width <= 0 || height <= 0) return 1;
    scale_x = (float)width / (float)host->canvas_width;
    scale_y = (float)height / (float)host->canvas_height;
    scale = scale_x < scale_y ? scale_x : scale_y;
    dst.w = (float)host->canvas_width * scale;
    dst.h = (float)host->canvas_height * scale;
    dst.x = ((float)width - dst.w) * 0.5f;
    dst.y = ((float)height - dst.h) * 0.5f;
    if (!SDL_RenderClear(host->renderer)) return -4;
    if (!SDL_RenderTexture(host->renderer, host->canvas, NULL, &dst)) return -5;
    return SDL_RenderPresent(host->renderer) ? 0 : -6;
}

int arkeon_sdl3_host_set_vsync(void *opaque, int enabled)
{
    ArkeonSdl3Host *host = (ArkeonSdl3Host *)opaque;
    if (host == NULL) return -1;
#if defined(ARKEON_SDL3_GL_HOST)
    if (host->gl_context != NULL) return SDL_GL_SetSwapInterval(enabled ? 1 : 0) ? 0 : -2;
#endif
    if (!SDL_SetRenderVSync(host->renderer, enabled ? 1 : 0)) return -2;
    return 0;
}

void arkeon_sdl3_host_wait_frame(void *opaque)
{
    ArkeonSdl3Host *host = (ArkeonSdl3Host *)opaque;
    uint64_t numerator;
    uint64_t quotient;
    uint64_t remainder;
    uint64_t now;
    uint64_t remaining;
    if (host == NULL || host->perf_frequency == 0) return;

    numerator = host->perf_frequency * 560190u;
    quotient = numerator / 33513982u;
    remainder = numerator % 33513982u;
    host->frame_remainder += remainder;
    quotient += host->frame_remainder / 33513982u;
    host->frame_remainder %= 33513982u;
    host->next_frame_counter += quotient;

    now = SDL_GetPerformanceCounter();
    if (now > host->next_frame_counter + host->perf_frequency / 5u) {
        host->next_frame_counter = now;
        return;
    }
    while (now < host->next_frame_counter) {
        remaining = host->next_frame_counter - now;
        if (remaining > host->perf_frequency / 500u) {
            uint64_t wait_ms = remaining * 1000u / host->perf_frequency;
            SDL_Delay((uint32_t)(wait_ms > 1u ? wait_ms - 1u : 1u));
        } else {
            SDL_Delay(0);
        }
        now = SDL_GetPerformanceCounter();
    }
}
