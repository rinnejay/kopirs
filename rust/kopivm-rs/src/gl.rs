//! OpenGL ES backend through EGL, mirroring `vm/gfx_gl.inc`.
//!
//! Every entry point is resolved with `dlopen`, exactly like the C backend, so
//! the same `libEGL`/`libGLESv2` pair drives both implementations. Resource
//! tables, return codes, viewport/projection state and the FXAA/MSAA selection
//! follow the C code line by line.

use std::ffi::{CString, c_void};
use std::sync::{Mutex, MutexGuard, OnceLock};

use crate::dl::{Lib, func};
use crate::host;

// ── EGL / GL constants (from gfx_gl.inc) ─────────────────────────────
const EGL_NONE: i32 = 0x3038;
const EGL_SURFACE_TYPE: i32 = 0x3033;
const EGL_PBUFFER_BIT: i32 = 0x0001;
const EGL_WINDOW_BIT: i32 = 0x0004;
const EGL_RENDERABLE_TYPE: i32 = 0x3040;
const EGL_OPENGL_ES2_BIT: i32 = 0x0004;
const EGL_RED_SIZE: i32 = 0x3024;
const EGL_GREEN_SIZE: i32 = 0x3023;
const EGL_BLUE_SIZE: i32 = 0x3022;
const EGL_ALPHA_SIZE: i32 = 0x3021;
const EGL_DEPTH_SIZE: i32 = 0x3025;
const EGL_WIDTH: i32 = 0x3057;
const EGL_HEIGHT: i32 = 0x3056;
const EGL_CONTEXT_CLIENT_VERSION: i32 = 0x3098;
const EGL_SAMPLE_BUFFERS: i32 = 0x3041;
const EGL_SAMPLES: i32 = 0x3031;

const GL_DEPTH_BUFFER_BIT: u32 = 0x0100;
const GL_COLOR_BUFFER_BIT: u32 = 0x4000;
const GL_TRIANGLES: u32 = 0x0004;
const GL_TRIANGLE_STRIP: u32 = 0x0005;
const GL_UNSIGNED_BYTE: u32 = 0x1401;
const GL_UNSIGNED_INT: u32 = 0x1405;
const GL_FLOAT: u32 = 0x1406;
const GL_ARRAY_BUFFER: u32 = 0x8892;
const GL_ELEMENT_ARRAY_BUFFER: u32 = 0x8893;
const GL_STATIC_DRAW: u32 = 0x88E4;
const GL_DYNAMIC_DRAW: u32 = 0x88E8;
const GL_VERTEX_SHADER: u32 = 0x8B31;
const GL_FRAGMENT_SHADER: u32 = 0x8B30;
const GL_COMPILE_STATUS: u32 = 0x8B81;
const GL_LINK_STATUS: u32 = 0x8B82;
const GL_TEXTURE_2D: u32 = 0x0DE1;
const GL_TEXTURE_BINDING_2D: u32 = 0x8069;
const GL_RGBA: u32 = 0x1908;
const GL_TEXTURE_MIN_FILTER: u32 = 0x2801;
const GL_TEXTURE_WRAP_S: u32 = 0x2802;
const GL_TEXTURE_WRAP_T: u32 = 0x2803;
const GL_CLAMP_TO_EDGE: i32 = 0x812F;
const GL_REPEAT: i32 = 0x2901;
const GL_TEXTURE_MAG_FILTER: i32 = 0x2800;
const GL_LINEAR: i32 = 0x2601;
const GL_NEAREST: i32 = 0x2600;
const GL_BLEND: u32 = 0x0BE2;
const GL_POLYGON_OFFSET_FILL: u32 = 0x8037;
const GL_SRC_ALPHA: u32 = 0x0302;
const GL_ONE_MINUS_SRC_ALPHA: u32 = 0x0303;
const GL_DEPTH_TEST: u32 = 0x0B71;
const GL_VERSION: u32 = 0x1F02;
const GL_RENDERER: u32 = 0x1F01;
const GL_VENDOR: u32 = 0x1F00;
const GL_TEXTURE0: u32 = 0x84C0;
const GL_SAMPLES: i32 = 0x80A9;
const GL_FRAMEBUFFER: u32 = 0x8D40;
const GL_COLOR_ATTACHMENT0: u32 = 0x8CE0;
const GL_RGBA8: i32 = 0x8058;
const GL_RGBA16F: i32 = 0x881A;
const GL_RGBA32F: i32 = 0x8814;
const GL_HALF_FLOAT: u32 = 0x140B;
const GL_DEPTH_ATTACHMENT: u32 = 0x8D00;
const GL_FRAMEBUFFER_COMPLETE: u32 = 0x8CD5;
const GL_RENDERBUFFER: u32 = 0x8D41;
const GL_DEPTH_COMPONENT16: u32 = 0x81A5;
const GL_LINEAR_MIPMAP_LINEAR: i32 = 0x2703;

const AA_OFF: i32 = 0;
const AA_MSAA: i32 = 1;
const AA_FXAA: i32 = 2;
const AA_AUTO: i32 = 3;

const MAX_FBO: usize = 16;
const MAX_MRT: usize = 4;

// ── function pointer table ───────────────────────────────────────────

type FnVoid0 = unsafe extern "C" fn();
type FnU32U32 = unsafe extern "C" fn(u32, u32);
type FnU32 = unsafe extern "C" fn(u32);
type FnI32I32 = unsafe extern "C" fn(i32, i32);
type FnI32I32I32I32 = unsafe extern "C" fn(i32, i32, i32, i32);
type FnU32I32 = unsafe extern "C" fn(u32, i32);
type FnGetError = unsafe extern "C" fn() -> u32;

#[allow(clippy::struct_field_names)]
#[derive(Clone, Copy)]
struct Fns {
    // EGL
    egl_get_display: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    egl_initialize: unsafe extern "C" fn(*mut c_void, *mut i32, *mut i32) -> i32,
    egl_choose_config:
        unsafe extern "C" fn(*mut c_void, *const i32, *mut *mut c_void, i32, *mut i32) -> i32,
    egl_create_pbuffer_surface:
        unsafe extern "C" fn(*mut c_void, *mut c_void, *const i32) -> *mut c_void,
    egl_create_window_surface:
        unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *const i32) -> *mut c_void,
    egl_query_surface: unsafe extern "C" fn(*mut c_void, *mut c_void, i32, *mut i32) -> u32,
    egl_get_config_attrib:
        unsafe extern "C" fn(*mut c_void, *mut c_void, i32, *mut i32) -> i32,
    egl_create_context:
        unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *const i32) -> *mut c_void,
    egl_make_current:
        unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *mut c_void) -> i32,
    egl_swap_buffers: unsafe extern "C" fn(*mut c_void, *mut c_void) -> i32,
    egl_swap_interval: Option<unsafe extern "C" fn(*mut c_void, i32) -> i32>,
    egl_terminate: Option<unsafe extern "C" fn(*mut c_void) -> i32>,
    // GL: state
    gl_viewport: FnI32I32I32I32,
    gl_clear_color: unsafe extern "C" fn(f32, f32, f32, f32),
    gl_clear: unsafe extern "C" fn(u32),
    gl_enable: FnU32,
    gl_disable: FnU32,
    gl_blend_func: FnU32U32,
    gl_depth_mask: Option<unsafe extern "C" fn(u8)>,
    gl_polygon_offset: Option<unsafe extern "C" fn(f32, f32)>,
    // GL: shaders
    gl_create_shader: unsafe extern "C" fn(u32) -> u32,
    gl_shader_source: unsafe extern "C" fn(u32, i32, *const *const u8, *const i32),
    gl_compile_shader: FnU32,
    gl_get_shaderiv: unsafe extern "C" fn(u32, u32, *mut i32),
    gl_get_shader_info_log: unsafe extern "C" fn(u32, i32, *mut i32, *mut u8),
    gl_delete_shader: Option<FnU32>,
    gl_create_program: unsafe extern "C" fn() -> u32,
    gl_attach_shader: FnU32U32,
    gl_bind_attrib_location: unsafe extern "C" fn(u32, u32, *const u8),
    gl_link_program: FnU32,
    gl_get_programiv: unsafe extern "C" fn(u32, u32, *mut i32),
    gl_get_program_info_log: unsafe extern "C" fn(u32, i32, *mut i32, *mut u8),
    gl_delete_program: Option<FnU32>,
    gl_use_program: FnU32,
    gl_get_uniform_location: unsafe extern "C" fn(u32, *const u8) -> i32,
    gl_uniform_matrix4fv: unsafe extern "C" fn(i32, i32, u8, *const f32),
    gl_uniform1i: FnI32I32,
    gl_uniform1f: unsafe extern "C" fn(i32, f32),
    gl_uniform2f: unsafe extern "C" fn(i32, f32, f32),
    gl_uniform3f: unsafe extern "C" fn(i32, f32, f32, f32),
    gl_uniform4f: unsafe extern "C" fn(i32, f32, f32, f32, f32),
    // GL: buffers
    gl_gen_buffers: unsafe extern "C" fn(i32, *mut u32),
    gl_bind_buffer: FnU32U32,
    gl_buffer_data: unsafe extern "C" fn(u32, isize, *const c_void, u32),
    gl_buffer_sub_data: unsafe extern "C" fn(u32, isize, isize, *const c_void),
    gl_delete_buffers: Option<unsafe extern "C" fn(i32, *const u32)>,
    gl_vertex_attrib_pointer:
        unsafe extern "C" fn(u32, i32, u32, u8, i32, *const c_void),
    gl_enable_vertex_attrib_array: FnU32,
    gl_disable_vertex_attrib_array: FnU32,
    gl_draw_elements: unsafe extern "C" fn(u32, i32, u32, *const c_void),
    gl_draw_arrays: Option<unsafe extern "C" fn(u32, i32, i32)>,
    // GL: textures
    gl_gen_textures: unsafe extern "C" fn(i32, *mut u32),
    gl_bind_texture: FnU32U32,
    gl_active_texture: FnU32,
    gl_tex_image_2d: unsafe extern "C" fn(u32, i32, i32, i32, i32, i32, u32, u32, *const c_void),
    gl_tex_parameteri: unsafe extern "C" fn(u32, i32, i32),
    gl_delete_textures: Option<unsafe extern "C" fn(i32, *const u32)>,
    gl_generate_mipmap: Option<FnU32>,
    gl_read_pixels: unsafe extern "C" fn(i32, i32, i32, i32, u32, u32, *mut c_void),
    gl_get_string: Option<unsafe extern "C" fn(u32) -> *const u8>,
    gl_get_error: Option<FnGetError>,
    gl_get_integerv: Option<unsafe extern "C" fn(u32, *mut i32)>,
    gl_finish: unsafe extern "C" fn(),
    // GL: framebuffers
    gl_gen_framebuffers: Option<unsafe extern "C" fn(i32, *mut u32)>,
    gl_bind_framebuffer: Option<FnU32U32>,
    gl_framebuffer_texture_2d: Option<unsafe extern "C" fn(u32, u32, u32, u32, i32)>,
    gl_check_framebuffer_status: Option<unsafe extern "C" fn(u32) -> u32>,
    gl_delete_framebuffers: Option<unsafe extern "C" fn(i32, *const u32)>,
    gl_gen_renderbuffers: Option<unsafe extern "C" fn(i32, *mut u32)>,
    gl_bind_renderbuffer: Option<FnU32U32>,
    gl_renderbuffer_storage: Option<unsafe extern "C" fn(u32, u32, i32, i32)>,
    gl_framebuffer_renderbuffer: Option<unsafe extern "C" fn(u32, u32, u32, u32)>,
    gl_delete_renderbuffers: Option<unsafe extern "C" fn(i32, *const u32)>,
    gl_draw_buffers: Option<unsafe extern "C" fn(i32, *const u32)>,
    gl_get_program_binary: Option<unsafe extern "C" fn(u32, i32, *mut i32, *mut u32, *mut c_void)>,
    gl_program_binary: Option<unsafe extern "C" fn(u32, u32, *const c_void, i32)>,
}

// SAFETY: the table only holds C function pointers; GL calls are serialised by
// the single state mutex below, like the single-threaded C backend.
unsafe impl Send for Fns {}
// SAFETY: see above.
unsafe impl Sync for Fns {}

impl Fns {
    fn load() -> Option<Self> {
        let egl = Lib::open(&["libEGL.so", "libEGL.so.1"])?;
        let gl = Lib::open(&["libGLESv2.so", "libGLESv2.so.2"])?;
        macro_rules! req_egl {
            ($name:literal, $ty:ty) => {{
                // SAFETY: EGL API signature.
                unsafe { func::<$ty>(egl.sym($name)?) }
            }};
        }
        macro_rules! req_gl {
            ($name:literal, $ty:ty) => {{
                // SAFETY: GLES API signature.
                unsafe { func::<$ty>(gl.sym($name)?) }
            }};
        }
        macro_rules! opt_gl {
            ($name:literal, $ty:ty) => {{
                // SAFETY: GLES API signature.
                gl.sym($name).map(|p| unsafe { func::<$ty>(p) })
            }};
        }
        Some(Self {
            egl_get_display: req_egl!("eglGetDisplay", unsafe extern "C" fn(*mut c_void) -> *mut c_void),
            egl_initialize: req_egl!(
                "eglInitialize",
                unsafe extern "C" fn(*mut c_void, *mut i32, *mut i32) -> i32
            ),
            egl_choose_config: req_egl!(
                "eglChooseConfig",
                unsafe extern "C" fn(*mut c_void, *const i32, *mut *mut c_void, i32, *mut i32) -> i32
            ),
            egl_create_pbuffer_surface: req_egl!(
                "eglCreatePbufferSurface",
                unsafe extern "C" fn(*mut c_void, *mut c_void, *const i32) -> *mut c_void
            ),
            egl_create_window_surface: req_egl!(
                "eglCreateWindowSurface",
                unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *const i32) -> *mut c_void
            ),
            egl_query_surface: req_egl!(
                "eglQuerySurface",
                unsafe extern "C" fn(*mut c_void, *mut c_void, i32, *mut i32) -> u32
            ),
            egl_get_config_attrib: req_egl!(
                "eglGetConfigAttrib",
                unsafe extern "C" fn(*mut c_void, *mut c_void, i32, *mut i32) -> i32
            ),
            egl_create_context: req_egl!(
                "eglCreateContext",
                unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *const i32) -> *mut c_void
            ),
            egl_make_current: req_egl!(
                "eglMakeCurrent",
                unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *mut c_void) -> i32
            ),
            egl_swap_buffers: req_egl!(
                "eglSwapBuffers",
                unsafe extern "C" fn(*mut c_void, *mut c_void) -> i32
            ),
            // SAFETY: EGL API signature.
            egl_swap_interval: egl.sym("eglSwapInterval").map(|p| unsafe {
                func::<unsafe extern "C" fn(*mut c_void, i32) -> i32>(p)
            }),
            // SAFETY: EGL API signature.
            egl_terminate: egl.sym("eglTerminate").map(|p| unsafe {
                func::<unsafe extern "C" fn(*mut c_void) -> i32>(p)
            }),
            gl_viewport: req_gl!("glViewport", FnI32I32I32I32),
            gl_clear_color: req_gl!(
                "glClearColor",
                unsafe extern "C" fn(f32, f32, f32, f32)
            ),
            gl_clear: req_gl!("glClear", unsafe extern "C" fn(u32)),
            gl_enable: req_gl!("glEnable", FnU32),
            gl_disable: req_gl!("glDisable", FnU32),
            gl_blend_func: req_gl!("glBlendFunc", FnU32U32),
            gl_depth_mask: opt_gl!("glDepthMask", unsafe extern "C" fn(u8)),
            gl_polygon_offset: opt_gl!("glPolygonOffset", unsafe extern "C" fn(f32, f32)),
            gl_create_shader: req_gl!("glCreateShader", unsafe extern "C" fn(u32) -> u32),
            gl_shader_source: req_gl!(
                "glShaderSource",
                unsafe extern "C" fn(u32, i32, *const *const u8, *const i32)
            ),
            gl_compile_shader: req_gl!("glCompileShader", FnU32),
            gl_get_shaderiv: req_gl!(
                "glGetShaderiv",
                unsafe extern "C" fn(u32, u32, *mut i32)
            ),
            gl_get_shader_info_log: req_gl!(
                "glGetShaderInfoLog",
                unsafe extern "C" fn(u32, i32, *mut i32, *mut u8)
            ),
            gl_delete_shader: opt_gl!("glDeleteShader", FnU32),
            gl_create_program: req_gl!("glCreateProgram", unsafe extern "C" fn() -> u32),
            gl_attach_shader: req_gl!("glAttachShader", FnU32U32),
            gl_bind_attrib_location: req_gl!(
                "glBindAttribLocation",
                unsafe extern "C" fn(u32, u32, *const u8)
            ),
            gl_link_program: req_gl!("glLinkProgram", FnU32),
            gl_get_programiv: req_gl!(
                "glGetProgramiv",
                unsafe extern "C" fn(u32, u32, *mut i32)
            ),
            gl_get_program_info_log: req_gl!(
                "glGetProgramInfoLog",
                unsafe extern "C" fn(u32, i32, *mut i32, *mut u8)
            ),
            gl_delete_program: opt_gl!("glDeleteProgram", FnU32),
            gl_use_program: req_gl!("glUseProgram", FnU32),
            gl_get_uniform_location: req_gl!(
                "glGetUniformLocation",
                unsafe extern "C" fn(u32, *const u8) -> i32
            ),
            gl_uniform_matrix4fv: req_gl!(
                "glUniformMatrix4fv",
                unsafe extern "C" fn(i32, i32, u8, *const f32)
            ),
            gl_uniform1i: req_gl!("glUniform1i", FnI32I32),
            gl_uniform1f: req_gl!("glUniform1f", unsafe extern "C" fn(i32, f32)),
            gl_uniform2f: req_gl!("glUniform2f", unsafe extern "C" fn(i32, f32, f32)),
            gl_uniform3f: req_gl!(
                "glUniform3f",
                unsafe extern "C" fn(i32, f32, f32, f32)
            ),
            gl_uniform4f: req_gl!(
                "glUniform4f",
                unsafe extern "C" fn(i32, f32, f32, f32, f32)
            ),
            gl_gen_buffers: req_gl!("glGenBuffers", unsafe extern "C" fn(i32, *mut u32)),
            gl_bind_buffer: req_gl!("glBindBuffer", FnU32U32),
            gl_buffer_data: req_gl!(
                "glBufferData",
                unsafe extern "C" fn(u32, isize, *const c_void, u32)
            ),
            gl_buffer_sub_data: req_gl!(
                "glBufferSubData",
                unsafe extern "C" fn(u32, isize, isize, *const c_void)
            ),
            gl_delete_buffers: opt_gl!(
                "glDeleteBuffers",
                unsafe extern "C" fn(i32, *const u32)
            ),
            gl_vertex_attrib_pointer: req_gl!(
                "glVertexAttribPointer",
                unsafe extern "C" fn(u32, i32, u32, u8, i32, *const c_void)
            ),
            gl_enable_vertex_attrib_array: req_gl!("glEnableVertexAttribArray", FnU32),
            gl_disable_vertex_attrib_array: req_gl!("glDisableVertexAttribArray", FnU32),
            gl_draw_elements: req_gl!(
                "glDrawElements",
                unsafe extern "C" fn(u32, i32, u32, *const c_void)
            ),
            gl_draw_arrays: opt_gl!("glDrawArrays", unsafe extern "C" fn(u32, i32, i32)),
            gl_gen_textures: req_gl!("glGenTextures", unsafe extern "C" fn(i32, *mut u32)),
            gl_bind_texture: req_gl!("glBindTexture", FnU32U32),
            gl_active_texture: req_gl!("glActiveTexture", FnU32),
            gl_tex_image_2d: req_gl!(
                "glTexImage2D",
                unsafe extern "C" fn(u32, i32, i32, i32, i32, i32, u32, u32, *const c_void)
            ),
            gl_tex_parameteri: req_gl!(
                "glTexParameteri",
                unsafe extern "C" fn(u32, i32, i32)
            ),
            gl_delete_textures: opt_gl!(
                "glDeleteTextures",
                unsafe extern "C" fn(i32, *const u32)
            ),
            gl_generate_mipmap: opt_gl!("glGenerateMipmap", FnU32),
            gl_read_pixels: req_gl!(
                "glReadPixels",
                unsafe extern "C" fn(i32, i32, i32, i32, u32, u32, *mut c_void)
            ),
            gl_get_string: opt_gl!("glGetString", unsafe extern "C" fn(u32) -> *const u8),
            gl_get_error: opt_gl!("glGetError", FnGetError),
            gl_get_integerv: opt_gl!(
                "glGetIntegerv",
                unsafe extern "C" fn(u32, *mut i32)
            ),
            gl_finish: req_gl!("glFinish", unsafe extern "C" fn()),
            gl_gen_framebuffers: opt_gl!(
                "glGenFramebuffers",
                unsafe extern "C" fn(i32, *mut u32)
            ),
            gl_bind_framebuffer: opt_gl!("glBindFramebuffer", FnU32U32),
            gl_framebuffer_texture_2d: opt_gl!(
                "glFramebufferTexture2D",
                unsafe extern "C" fn(u32, u32, u32, u32, i32)
            ),
            gl_check_framebuffer_status: opt_gl!(
                "glCheckFramebufferStatus",
                unsafe extern "C" fn(u32) -> u32
            ),
            gl_delete_framebuffers: opt_gl!(
                "glDeleteFramebuffers",
                unsafe extern "C" fn(i32, *const u32)
            ),
            gl_gen_renderbuffers: opt_gl!(
                "glGenRenderbuffers",
                unsafe extern "C" fn(i32, *mut u32)
            ),
            gl_bind_renderbuffer: opt_gl!("glBindRenderbuffer", FnU32U32),
            gl_renderbuffer_storage: opt_gl!(
                "glRenderbufferStorage",
                unsafe extern "C" fn(u32, u32, i32, i32)
            ),
            gl_framebuffer_renderbuffer: opt_gl!(
                "glFramebufferRenderbuffer",
                unsafe extern "C" fn(u32, u32, u32, u32)
            ),
            gl_delete_renderbuffers: opt_gl!(
                "glDeleteRenderbuffers",
                unsafe extern "C" fn(i32, *const u32)
            ),
            gl_draw_buffers: opt_gl!(
                "glDrawBuffers",
                unsafe extern "C" fn(i32, *const u32)
            ),
            gl_get_program_binary: opt_gl!(
                "glGetProgramBinary",
                unsafe extern "C" fn(u32, i32, *mut i32, *mut u32, *mut c_void)
            ),
            gl_program_binary: opt_gl!(
                "glProgramBinary",
                unsafe extern "C" fn(u32, u32, *const c_void, i32)
            ),
        })
    }
}

// ── state ────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Default)]
struct FbTarget {
    fb: u32,
    color: u32,
    depth: u32,
    w: i32,
    h: i32,
    tex_id: i32,
    ncolor: i32,
    color_arr: [u32; MAX_MRT],
    tex_arr: [i32; MAX_MRT],
}

struct UniEntry {
    prog: i32,
    name: [u8; 32],
    loc: i32,
}

struct Gl {
    ready: bool,
    is_window: bool,
    width: i32,
    height: i32,
    dpy: *mut c_void,
    cfg: *mut c_void,
    surf: *mut c_void,
    pbuf: *mut c_void,
    ctx: *mut c_void,
    cur_win: u64,
    white_tex: u32,
    proj: [f32; 16],
    samples: i32,
    fxaa: bool,
    fxaa_defer: bool,
    surf_w: i32,
    surf_h: i32,
    vp_x: i32,
    vp_y: i32,
    vp_w: i32,
    vp_h: i32,
    fbo_w: i32,
    fbo_h: i32,
    fbo: u32,
    fbo_tex: u32,
    fx_prog: u32,
    fx_vb: u32,
    fx_tex: i32,
    fx_texel: i32,
    tex_w: [i32; 256],
    tex_h: [i32; 256],
    prog: [u32; 64],
    prog_proj: [i32; 64],
    prog_tex: [i32; 64],
    prog_n: i32,
    buf: [u32; 256],
    buf_n: i32,
    tex: [u32; 256],
    tex_n: i32,
    aa_mode: i32,
    fbt: [FbTarget; MAX_FBO + 1],
    fbt_n: i32,
    cur_fbo: i32,
    last_tex: i32,
    uni: Vec<UniEntry>,
    fns: Option<Fns>,
}

// SAFETY: all GL/EGL state is serialised behind the module mutex below.
unsafe impl Send for Gl {}
// SAFETY: see above.
unsafe impl Sync for Gl {}

fn state() -> MutexGuard<'static, Gl> {
    static STATE: OnceLock<Mutex<Gl>> = OnceLock::new();
    STATE
        .get_or_init(|| {
            Mutex::new(Gl {
                ready: false,
                is_window: false,
                width: 0,
                height: 0,
                dpy: std::ptr::null_mut(),
                cfg: std::ptr::null_mut(),
                surf: std::ptr::null_mut(),
                pbuf: std::ptr::null_mut(),
                ctx: std::ptr::null_mut(),
                cur_win: 0,
                white_tex: 0,
                proj: [0.0; 16],
                samples: 0,
                fxaa: false,
                fxaa_defer: false,
                surf_w: 0,
                surf_h: 0,
                vp_x: 0,
                vp_y: 0,
                vp_w: 0,
                vp_h: 0,
                fbo_w: 0,
                fbo_h: 0,
                fbo: 0,
                fbo_tex: 0,
                fx_prog: 0,
                fx_vb: 0,
                fx_tex: 0,
                fx_texel: 0,
                tex_w: [0; 256],
                tex_h: [0; 256],
                prog: [0; 64],
                prog_proj: [0; 64],
                prog_tex: [0; 64],
                prog_n: 0,
                buf: [0; 256],
                buf_n: 0,
                tex: [0; 256],
                tex_n: 0,
                aa_mode: AA_AUTO,
                fbt: [FbTarget::default(); MAX_FBO + 1],
                fbt_n: 0,
                cur_fbo: 0,
                last_tex: 0,
                uni: Vec::new(),
                fns: None,
            })
        })
        .lock()
        .unwrap()
}

fn ortho(l: f32, t: f32, r: f32, b: f32) -> [f32; 16] {
    let mut m = [0.0f32; 16];
    m[0] = 2.0 / (r - l);
    m[5] = 2.0 / (b - t);
    m[10] = -1.0;
    m[12] = -(r + l) / (r - l);
    m[13] = -(b + t) / (b - t);
    m[15] = 1.0;
    m
}

/// `gfx_gl_init`.
pub fn init(surface: i64, w: i32, h: i32) -> i32 {
    let mut st = state();
    if st.ready {
        return 0;
    }
    let Some(f) = Fns::load() else {
        return -1;
    };
    let mut w = w;
    let mut h = h;

    // The desktop host hands over an X11 window when `$DISPLAY` is set.
    let mut surface = surface;
    if surface == 0 {
        host::prepare_gl();
        let win = host::window();
        if win != 0 {
            surface = win as i64;
        }
    }

    // SAFETY: EGL calls on handles created here, same order as the C backend.
    unsafe {
        st.dpy = (f.egl_get_display)(std::ptr::null_mut());
        let mut maj = 0i32;
        let mut min = 0i32;
        if (f.egl_initialize)(st.dpy, &mut maj, &mut min) == 0 {
            return -1;
        }
        let want_window = surface != 0;
        let aa = if (AA_OFF..=AA_AUTO).contains(&st.aa_mode) {
            st.aa_mode
        } else {
            AA_AUTO
        };
        st.samples = 0;
        let mut n = 0i32;
        if aa == AA_MSAA || aa == AA_AUTO {
            for want in [4, 2] {
                let attrs = [
                    EGL_SURFACE_TYPE,
                    if want_window {
                        EGL_WINDOW_BIT | EGL_PBUFFER_BIT
                    } else {
                        EGL_PBUFFER_BIT
                    },
                    EGL_RENDERABLE_TYPE,
                    EGL_OPENGL_ES2_BIT,
                    EGL_RED_SIZE,
                    8,
                    EGL_GREEN_SIZE,
                    8,
                    EGL_BLUE_SIZE,
                    8,
                    EGL_ALPHA_SIZE,
                    8,
                    EGL_DEPTH_SIZE,
                    0,
                    EGL_SAMPLE_BUFFERS,
                    1,
                    EGL_SAMPLES,
                    want,
                    EGL_NONE,
                ];
                let mut cfg: *mut c_void = std::ptr::null_mut();
                if (f.egl_choose_config)(st.dpy, attrs.as_ptr(), &mut cfg, 1, &mut n) != 0
                    && n >= 1
                {
                    let mut got = 0i32;
                    if (f.egl_get_config_attrib)(st.dpy, cfg, EGL_SAMPLES, &mut got) != 0
                        && got >= 2
                    {
                        st.cfg = cfg;
                        st.samples = got;
                        break;
                    }
                }
            }
        }
        if st.samples < 2 {
            let attrs = [
                EGL_SURFACE_TYPE,
                if want_window {
                    EGL_WINDOW_BIT | EGL_PBUFFER_BIT
                } else {
                    EGL_PBUFFER_BIT
                },
                EGL_RENDERABLE_TYPE,
                EGL_OPENGL_ES2_BIT,
                EGL_RED_SIZE,
                8,
                EGL_GREEN_SIZE,
                8,
                EGL_BLUE_SIZE,
                8,
                EGL_ALPHA_SIZE,
                8,
                EGL_DEPTH_SIZE,
                0,
                EGL_NONE,
            ];
            let mut cfg: *mut c_void = std::ptr::null_mut();
            if (f.egl_choose_config)(st.dpy, attrs.as_ptr(), &mut cfg, 1, &mut n) == 0 || n < 1 {
                return -1;
            }
            st.cfg = cfg;
            st.samples = 0;
        }
        st.fxaa = aa == AA_FXAA
            || ((aa == AA_MSAA || aa == AA_AUTO) && st.samples < 2);

        if want_window {
            let sattr = [EGL_NONE];
            st.surf =
                (f.egl_create_window_surface)(st.dpy, st.cfg, surface as *mut c_void, sattr.as_ptr());
            st.is_window = true;
            st.cur_win = surface as u64;
            if !st.surf.is_null() {
                let mut qw = 0i32;
                let mut qh = 0i32;
                if (f.egl_query_surface)(st.dpy, st.surf, EGL_WIDTH, &mut qw) != 0
                    && (f.egl_query_surface)(st.dpy, st.surf, EGL_HEIGHT, &mut qh) != 0
                {
                    if qw > 0 {
                        w = qw;
                    }
                    if qh > 0 {
                        h = qh;
                    }
                }
            }
        } else {
            if w <= 0 {
                w = 640;
            }
            if h <= 0 {
                h = 480;
            }
            let sattr = [EGL_WIDTH, w, EGL_HEIGHT, h, EGL_NONE];
            st.surf = (f.egl_create_pbuffer_surface)(st.dpy, st.cfg, sattr.as_ptr());
            st.is_window = false;
            st.cur_win = 0;
        }
        if st.surf.is_null() {
            return -1;
        }
        let cattr = [EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE];
        st.ctx = (f.egl_create_context)(st.dpy, st.cfg, std::ptr::null_mut(), cattr.as_ptr());
        if st.ctx.is_null() {
            return -1;
        }
        if (f.egl_make_current)(st.dpy, st.surf, st.surf, st.ctx) == 0 {
            return -1;
        }
        if let Some(swap_interval) = f.egl_swap_interval {
            swap_interval(st.dpy, 1);
        }

        st.pbuf = std::ptr::null_mut();
        if st.is_window {
            let pbattr = [EGL_WIDTH, 1, EGL_HEIGHT, 1, EGL_NONE];
            st.pbuf = (f.egl_create_pbuffer_surface)(st.dpy, st.cfg, pbattr.as_ptr());
        }

        st.width = if w > 0 { w } else { 640 };
        st.height = if h > 0 { h } else { 480 };
        st.surf_w = st.width;
        st.surf_h = st.height;
        st.proj = ortho(0.0, 0.0, st.width as f32, st.height as f32);

        (f.gl_viewport)(0, 0, st.width, st.height);
        st.vp_x = 0;
        st.vp_y = 0;
        st.vp_w = st.width;
        st.vp_h = st.height;
        (f.gl_disable)(GL_DEPTH_TEST);
        (f.gl_enable)(GL_BLEND);
        (f.gl_blend_func)(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);

        let white = [255u8, 255, 255, 255];
        (f.gl_gen_textures)(1, &mut st.white_tex);
        (f.gl_active_texture)(GL_TEXTURE0);
        (f.gl_bind_texture)(GL_TEXTURE_2D, st.white_tex);
        (f.gl_tex_image_2d)(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as i32,
            1,
            1,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            white.as_ptr().cast::<c_void>(),
        );
        (f.gl_tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER as i32, GL_NEAREST);
        (f.gl_tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);

        if std::env::var_os("KOPGLINFO").is_some() {
            let gs = |name: u32| -> String {
                match f.gl_get_string {
                    Some(get) => {
                        let p = get(name);
                        if p.is_null() {
                            String::new()
                        } else {
                            unsafe { std::ffi::CStr::from_ptr(p.cast()) }
                                .to_string_lossy()
                                .into_owned()
                        }
                    }
                    None => String::new(),
                }
            };
            eprintln!("KOPGLINFO vendor={}", gs(GL_VENDOR));
            eprintln!("KOPGLINFO renderer={}", gs(GL_RENDERER));
            eprintln!("KOPGLINFO version={}", gs(GL_VERSION));
            eprintln!("KOPGLINFO sl={}", gs(0x8B8C));
            eprintln!("KOPGLINFO ext={}", gs(0x1F03));
        }

        st.ready = true;
        st.fns = Some(f);
        if st.fxaa {
            st.fxaa_defer = true;
        }
    }
    0
}

/// `gfx_gl_shutdown`.
pub fn shutdown() {
    let mut st = state();
    if !st.ready {
        return;
    }
    let Some(f) = st.fns.take() else {
        return;
    };
    // SAFETY: handles belong to this EGL display.
    unsafe {
        if !st.dpy.is_null() {
            (f.egl_make_current)(
                st.dpy,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            if let Some(terminate) = f.egl_terminate {
                terminate(st.dpy);
            }
        }
    }
    *st = Gl::default_state();
}

impl Gl {
    fn default_state() -> Self {
        Gl {
            ready: false,
            is_window: false,
            width: 0,
            height: 0,
            dpy: std::ptr::null_mut(),
            cfg: std::ptr::null_mut(),
            surf: std::ptr::null_mut(),
            pbuf: std::ptr::null_mut(),
            ctx: std::ptr::null_mut(),
            cur_win: 0,
            white_tex: 0,
            proj: [0.0; 16],
            samples: 0,
            fxaa: false,
            fxaa_defer: false,
            surf_w: 0,
            surf_h: 0,
            vp_x: 0,
            vp_y: 0,
            vp_w: 0,
            vp_h: 0,
            fbo_w: 0,
            fbo_h: 0,
            fbo: 0,
            fbo_tex: 0,
            fx_prog: 0,
            fx_vb: 0,
            fx_tex: 0,
            fx_texel: 0,
            tex_w: [0; 256],
            tex_h: [0; 256],
            prog: [0; 64],
            prog_proj: [0; 64],
            prog_tex: [0; 64],
            prog_n: 0,
            buf: [0; 256],
            buf_n: 0,
            tex: [0; 256],
            tex_n: 0,
            aa_mode: AA_AUTO,
            fbt: [FbTarget::default(); MAX_FBO + 1],
            fbt_n: 0,
            cur_fbo: 0,
            last_tex: 0,
            uni: Vec::new(),
            fns: None,
        }
    }
}

fn compile(f: Fns, kind: u32, src: &str) -> u32 {
    let Ok(csrc) = CString::new(src) else {
        return 0;
    };
    // SAFETY: shader calls on `src`, a valid NUL-terminated string.
    unsafe {
        let shader = (f.gl_create_shader)(kind);
        if shader == 0 {
            return 0;
        }
        let ptr = csrc.as_ptr().cast::<u8>();
        (f.gl_shader_source)(shader, 1, &ptr, std::ptr::null());
        (f.gl_compile_shader)(shader);
        let mut ok = 0i32;
        (f.gl_get_shaderiv)(shader, GL_COMPILE_STATUS, &mut ok);
        if ok == 0 {
            let mut log = [0u8; 512];
            (f.gl_get_shader_info_log)(
                shader,
                511,
                std::ptr::null_mut(),
                log.as_mut_ptr(),
            );
            let text = std::ffi::CStr::from_ptr(log.as_ptr().cast())
                .to_string_lossy()
                .into_owned();
            eprintln!("kopivm: gl shader gagal: {text}");
            if let Some(delete) = f.gl_delete_shader {
                delete(shader);
            }
            return 0;
        }
        shader
    }
}

/// `gfx_gl_create_program`.
pub fn create_program(vert: &str, frag: &str) -> i32 {
    let mut st = state();
    if !st.ready || st.prog_n >= 63 {
        return -1;
    }
    let Some(f) = st.fns.as_ref().copied() else {
        return -1;
    };
    // SAFETY: GL program calls; shader sources outlive the calls.
    let p = unsafe {
        let vs = compile(f, GL_VERTEX_SHADER, vert);
        if vs == 0 {
            return -1;
        }
        let fs = compile(f, GL_FRAGMENT_SHADER, frag);
        if fs == 0 {
            if let Some(delete) = f.gl_delete_shader {
                delete(vs);
            }
            return -1;
        }
        let p = (f.gl_create_program)();
        if p == 0 {
            if let Some(delete) = f.gl_delete_shader {
                delete(vs);
                delete(fs);
            }
            return -1;
        }
        (f.gl_attach_shader)(p, vs);
        (f.gl_attach_shader)(p, fs);
        for (index, name) in [(0u32, "aPos"), (1, "aNormal"), (2, "aUV"), (3, "aColor")] {
            if let Ok(cname) = CString::new(name) {
                (f.gl_bind_attrib_location)(p, index, cname.as_ptr().cast::<u8>());
            }
        }
        (f.gl_link_program)(p);
        let mut ok = 0i32;
        (f.gl_get_programiv)(p, GL_LINK_STATUS, &mut ok);
        if let Some(delete) = f.gl_delete_shader {
            delete(vs);
            delete(fs);
        }
        if ok == 0 {
            let mut log = [0u8; 512];
            (f.gl_get_program_info_log)(p, 511, std::ptr::null_mut(), log.as_mut_ptr());
            let text = std::ffi::CStr::from_ptr(log.as_ptr().cast())
                .to_string_lossy()
                .into_owned();
            eprintln!("kopivm: gl link gagal: {text}");
            if let Some(delete) = f.gl_delete_program {
                delete(p);
            }
            return -1;
        }
        p
    };
    st.prog_n += 1;
    let id = st.prog_n as usize;
    st.prog[id] = p;
    st.prog_proj[id] = uniform_location(f, p, "uProj");
    st.prog_tex[id] = uniform_location(f, p, "uTex");
    id as i32
}

fn uniform_location(f: Fns, program: u32, name: &str) -> i32 {
    match CString::new(name) {
        // SAFETY: uniform lookup on this program.
        Ok(cname) => unsafe { (f.gl_get_uniform_location)(program, cname.as_ptr().cast::<u8>()) },
        Err(_) => -1,
    }
}

fn fbo_tex_fmt(f: Fns, w: i32, h: i32, ifmt: i32, fmt: u32, ty: u32) -> u32 {
    // SAFETY: texture creation/upload.
    unsafe {
        let mut t = 0u32;
        (f.gl_gen_textures)(1, &mut t);
        if t == 0 {
            return 0;
        }
        let mut prev = 0i32;
        if let Some(get) = f.gl_get_integerv {
            get(GL_TEXTURE_BINDING_2D, &mut prev);
        }
        (f.gl_active_texture)(GL_TEXTURE0);
        (f.gl_bind_texture)(GL_TEXTURE_2D, t);
        (f.gl_tex_image_2d)(
            GL_TEXTURE_2D,
            0,
            ifmt,
            w,
            h,
            0,
            fmt,
            ty,
            std::ptr::null(),
        );
        (f.gl_tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER as i32, GL_LINEAR);
        (f.gl_tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
        (f.gl_tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S as i32, GL_CLAMP_TO_EDGE);
        (f.gl_tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T as i32, GL_CLAMP_TO_EDGE);
        (f.gl_bind_texture)(GL_TEXTURE_2D, prev as u32);
        t
    }
}

fn fbo_tex(f: Fns, w: i32, h: i32) -> u32 {
    fbo_tex_fmt(f, w, h, GL_RGBA as i32, GL_RGBA, GL_UNSIGNED_BYTE)
}

fn check_complete(f: Fns) -> u32 {
    // SAFETY: framebuffer status query.
    unsafe {
        f.gl_check_framebuffer_status
            .map_or(GL_FRAMEBUFFER_COMPLETE, |check| check(GL_FRAMEBUFFER))
    }
}

/// `gfx_gl_fbo_target`: internal FXAA target.
fn fbo_target(st: &mut Gl, w: i32, h: i32) -> i32 {
    let Some(f) = st.fns.as_ref().copied() else {
        return -1;
    };
    let (Some(gen_fb), Some(bind_fb), Some(attach)) = (
        f.gl_gen_framebuffers,
        f.gl_bind_framebuffer,
        f.gl_framebuffer_texture_2d,
    ) else {
        return -1;
    };
    if w <= 0 || h <= 0 {
        return -1;
    }
    // SAFETY: framebuffer/texture calls on this context.
    unsafe {
        bind_fb(GL_FRAMEBUFFER, 0);
        if st.fbo != 0 {
            if let Some(delete) = f.gl_delete_framebuffers {
                delete(1, &st.fbo);
            }
            st.fbo = 0;
        }
        if st.fbo_tex != 0 {
            if let Some(delete) = f.gl_delete_textures {
                delete(1, &st.fbo_tex);
            }
            st.fbo_tex = 0;
        }
        let tex = fbo_tex(f, w, h);
        if tex == 0 {
            return -1;
        }
        let mut fb = 0u32;
        gen_fb(1, &mut fb);
        if fb == 0 {
            if let Some(delete) = f.gl_delete_textures {
                delete(1, &tex);
            }
            return -1;
        }
        bind_fb(GL_FRAMEBUFFER, fb);
        attach(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        let status = check_complete(f);
        bind_fb(GL_FRAMEBUFFER, 0);
        if status != GL_FRAMEBUFFER_COMPLETE {
            if let Some(delete) = f.gl_delete_framebuffers {
                delete(1, &fb);
            }
            if let Some(delete) = f.gl_delete_textures {
                delete(1, &tex);
            }
            return -1;
        }
        st.fbo = fb;
        st.fbo_tex = tex;
        st.fbo_w = w;
        st.fbo_h = h;
    }
    0
}

fn create_fbo_fmt(st: &mut Gl, w: i32, h: i32, ifmt: i32, fmt: u32, ty: u32) -> i32 {
    if !st.ready || w <= 0 || h <= 0 {
        return -1;
    }
    let Some(f) = st.fns.as_ref().copied() else {
        return -1;
    };
    let (Some(gen_fb), Some(bind_fb), Some(attach), Some(gen_rb)) = (
        f.gl_gen_framebuffers,
        f.gl_bind_framebuffer,
        f.gl_framebuffer_texture_2d,
        f.gl_gen_renderbuffers,
    ) else {
        return -1;
    };
    if st.fbt_n as usize >= MAX_FBO || st.tex_n >= 255 {
        return -1;
    }
    // SAFETY: framebuffer/renderbuffer calls on this context.
    unsafe {
        let tex = fbo_tex_fmt(f, w, h, ifmt, fmt, ty);
        if tex == 0 {
            return -1;
        }
        let mut fb = 0u32;
        gen_fb(1, &mut fb);
        if fb == 0 {
            if let Some(delete) = f.gl_delete_textures {
                delete(1, &tex);
            }
            return -1;
        }
        let mut rb = 0u32;
        gen_rb(1, &mut rb);
        if rb == 0 {
            if let Some(delete) = f.gl_delete_framebuffers {
                delete(1, &fb);
            }
            if let Some(delete) = f.gl_delete_textures {
                delete(1, &tex);
            }
            return -1;
        }
        if let (Some(bind_rb), Some(storage)) = (f.gl_bind_renderbuffer, f.gl_renderbuffer_storage) {
            bind_rb(GL_RENDERBUFFER, rb);
            storage(GL_RENDERBUFFER, GL_DEPTH_COMPONENT16, w, h);
            bind_rb(GL_RENDERBUFFER, 0);
        }
        bind_fb(GL_FRAMEBUFFER, fb);
        attach(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        if let Some(fb_rb) = f.gl_framebuffer_renderbuffer {
            fb_rb(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb);
        }
        let status = check_complete(f);
        bind_fb(GL_FRAMEBUFFER, 0);
        if status != GL_FRAMEBUFFER_COMPLETE {
            if let Some(delete) = f.gl_delete_renderbuffers {
                delete(1, &rb);
            }
            if let Some(delete) = f.gl_delete_framebuffers {
                delete(1, &fb);
            }
            if let Some(delete) = f.gl_delete_textures {
                delete(1, &tex);
            }
            return -1;
        }
        st.tex_n += 1;
        let tid = st.tex_n as usize;
        st.tex[tid] = tex;
        st.tex_w[tid] = w;
        st.tex_h[tid] = h;

        st.fbt_n += 1;
        let id = st.fbt_n as usize;
        st.fbt[id] = FbTarget {
            fb,
            color: tex,
            depth: rb,
            w,
            h,
            tex_id: tid as i32,
            ncolor: 1,
            color_arr: [tex, 0, 0, 0],
            tex_arr: [tid as i32, 0, 0, 0],
        };
        if let Some(draw_buffers) = f.gl_draw_buffers {
            let b0 = GL_COLOR_ATTACHMENT0;
            bind_fb(GL_FRAMEBUFFER, fb);
            draw_buffers(1, &b0);
            bind_fb(GL_FRAMEBUFFER, 0);
        }
        id as i32
    }
}

fn make_fbo_mrt(st: &mut Gl, n: i32, w: i32, h: i32, f32_last: bool) -> i32 {
    if !st.ready || w <= 0 || h <= 0 || !(1..=MAX_MRT as i32).contains(&n) {
        return -1;
    }
    let Some(f) = st.fns.as_ref().copied() else {
        return -1;
    };
    let (Some(gen_fb), Some(bind_fb), Some(attach), Some(gen_rb), Some(draw_buffers)) = (
        f.gl_gen_framebuffers,
        f.gl_bind_framebuffer,
        f.gl_framebuffer_texture_2d,
        f.gl_gen_renderbuffers,
        f.gl_draw_buffers,
    ) else {
        return -1;
    };
    if st.fbt_n as usize >= MAX_FBO || st.tex_n + n >= 255 {
        return -1;
    }
    // SAFETY: framebuffer construction on this context.
    unsafe {
        let mut fb = 0u32;
        gen_fb(1, &mut fb);
        if fb == 0 {
            return -1;
        }
        let mut rb = 0u32;
        gen_rb(1, &mut rb);
        if rb == 0 {
            if let Some(delete) = f.gl_delete_framebuffers {
                delete(1, &fb);
            }
            return -1;
        }
        if let (Some(bind_rb), Some(storage)) = (f.gl_bind_renderbuffer, f.gl_renderbuffer_storage) {
            bind_rb(GL_RENDERBUFFER, rb);
            storage(GL_RENDERBUFFER, GL_DEPTH_COMPONENT16, w, h);
            bind_rb(GL_RENDERBUFFER, 0);
        }
        bind_fb(GL_FRAMEBUFFER, fb);
        let mut tex = [0u32; MAX_MRT];
        for (i, slot) in tex.iter_mut().enumerate().take(n as usize) {
            *slot = if f32_last && i == n as usize - 1 {
                fbo_tex_fmt(f, w, h, GL_RGBA32F, GL_RGBA, GL_FLOAT)
            } else {
                fbo_tex(f, w, h)
            };
            if *slot == 0 {
                if let Some(delete) = f.gl_delete_textures {
                    for t in tex.iter().take(i) {
                        delete(1, t);
                    }
                }
                if let Some(delete) = f.gl_delete_framebuffers {
                    delete(1, &fb);
                }
                if let Some(delete) = f.gl_delete_renderbuffers {
                    delete(1, &rb);
                }
                bind_fb(GL_FRAMEBUFFER, 0);
                return -1;
            }
            attach(
                GL_FRAMEBUFFER,
                GL_COLOR_ATTACHMENT0 + i as u32,
                GL_TEXTURE_2D,
                *slot,
                0,
            );
        }
        if let Some(fb_rb) = f.gl_framebuffer_renderbuffer {
            fb_rb(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb);
        }
        let bufs: Vec<u32> = (0..n as u32).map(|i| GL_COLOR_ATTACHMENT0 + i).collect();
        draw_buffers(n, bufs.as_ptr());

        let status = check_complete(f);
        bind_fb(GL_FRAMEBUFFER, 0);
        if status != GL_FRAMEBUFFER_COMPLETE {
            if let Some(delete) = f.gl_delete_textures {
                for t in tex.iter().take(n as usize) {
                    delete(1, t);
                }
            }
            if let Some(delete) = f.gl_delete_renderbuffers {
                delete(1, &rb);
            }
            if let Some(delete) = f.gl_delete_framebuffers {
                delete(1, &fb);
            }
            return -1;
        }

        st.fbt_n += 1;
        let id = st.fbt_n as usize;
        let mut target = FbTarget {
            fb,
            color: tex[0],
            depth: rb,
            w,
            h,
            ncolor: n,
            ..FbTarget::default()
        };
        for (i, t) in tex.iter().enumerate().take(n as usize) {
            st.tex_n += 1;
            let tid = st.tex_n as usize;
            st.tex[tid] = *t;
            st.tex_w[tid] = w;
            st.tex_h[tid] = h;
            target.color_arr[i] = *t;
            target.tex_arr[i] = tid as i32;
        }
        target.tex_id = target.tex_arr[0];
        st.fbt[id] = target;
        id as i32
    }
}

fn aa_setup() {
    let mut st = state();
    if !st.fxaa {
        return;
    }
    let Some(f) = st.fns.as_ref().copied() else {
        return;
    };
    let (Some(draw_arrays), Some(uniform2f)) = (f.gl_draw_arrays, Some(f.gl_uniform2f)) else {
        st.fxaa = false;
        return;
    };
    let (sw, sh) = (st.surf_w, st.surf_h);
    if fbo_target(&mut st, sw, sh) != 0 {
        st.fxaa = false;
        return;
    }
    const VS: &str = "attribute vec2 aPos; attribute vec2 aUV; attribute vec4 aColor;\
varying vec2 vUV;void main(){ vUV=aUV; gl_Position=vec4(aPos,0.0,1.0); }";
    const FS: &str = "precision mediump float;varying vec2 vUV;uniform sampler2D uTex;\
uniform vec2 uTexel;float luma(vec3 c){ return dot(c, vec3(0.299, 0.587, 0.114)); }\
void main(){ vec3 m  = texture2D(uTex, vUV).rgb;\
vec3 nw = texture2D(uTex, vUV + vec2(-1.0,-1.0)*uTexel).rgb;\
vec3 ne = texture2D(uTex, vUV + vec2( 1.0,-1.0)*uTexel).rgb;\
vec3 sw = texture2D(uTex, vUV + vec2(-1.0, 1.0)*uTexel).rgb;\
vec3 se = texture2D(uTex, vUV + vec2( 1.0, 1.0)*uTexel).rgb;\
float lm = luma(m);float lnw = luma(nw), lne = luma(ne), lsw = luma(sw), lse = luma(se);\
float lmin = min(lm, min(min(lnw,lne), min(lsw,lse)));\
float lmax = max(lm, max(max(lnw,lne), max(lsw,lse)));\
if (lmax - lmin < max(0.0312, lmax * 0.125)) { gl_FragColor = vec4(m, 1.0); return; }\
vec2 dir; dir.x = -((lnw + lne) - (lsw + lse)); dir.y =  ((lnw + lsw) - (lne + lse));\
float reduce = max((lnw + lne + lsw + lse) * 0.03125, 0.0078125);\
float rcp = 1.0 / (min(abs(dir.x), abs(dir.y)) + reduce);\
dir = clamp(dir * rcp, vec2(-8.0), vec2(8.0)) * uTexel;\
vec3 a = 0.5 * (texture2D(uTex, vUV + dir*(1.0/3.0-0.5)).rgb +\
texture2D(uTex, vUV + dir*(2.0/3.0-0.5)).rgb);\
vec3 b = a*0.5 + 0.25 * (texture2D(uTex, vUV - dir*0.5).rgb + texture2D(uTex, vUV + dir*0.5).rgb);\
float lb = luma(b); gl_FragColor = vec4((lb < lmin || lb > lmax) ? a : b, 1.0); }";
    // `create_program` re-locks the state, so release it first.
    drop(st);
    let pid = create_program(VS, FS);
    let mut st = state();
    if pid < 1 {
        st.fxaa = false;
        return;
    }
    let Some(f) = st.fns.as_ref().copied() else {
        return;
    };
    let id = pid as usize;
    st.fx_prog = st.prog[id];
    st.fx_tex = uniform_location(f, st.fx_prog, "uTex");
    st.fx_texel = uniform_location(f, st.fx_prog, "uTexel");

    const Q: [f32; 32] = [
        -1.0, -1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 1.0, -1.0,
        1.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
    ];
    // SAFETY: buffer setup for the full-screen quad.
    unsafe {
        (f.gl_gen_buffers)(1, &mut st.fx_vb);
        if st.fx_vb == 0 {
            st.fxaa = false;
            return;
        }
        (f.gl_bind_buffer)(GL_ARRAY_BUFFER, st.fx_vb);
        (f.gl_buffer_data)(
            GL_ARRAY_BUFFER,
            std::mem::size_of_val(&Q) as isize,
            Q.as_ptr().cast::<c_void>(),
            GL_STATIC_DRAW,
        );
        if let Some(bind_fb) = f.gl_bind_framebuffer {
            bind_fb(GL_FRAMEBUFFER, st.fbo);
        }
    }
    let _ = (draw_arrays, uniform2f);
}

/// `gfx_gl_create_buffer`: `n` is the source length, `data` holds float bits.
pub fn create_buffer(kind: i32, count: i32, n: i32, data: &[i64]) -> i32 {
    let mut st = state();
    if !st.ready || count < 0 || st.buf_n >= 255 {
        return -1;
    }
    let Some(f) = st.fns.as_ref().copied() else {
        return -1;
    };
    // SAFETY: buffer creation/upload.
    unsafe {
        let mut b = 0u32;
        (f.gl_gen_buffers)(1, &mut b);
        if b == 0 {
            return -1;
        }
        let target = if kind == 2 {
            GL_ELEMENT_ARRAY_BUFFER
        } else {
            GL_ARRAY_BUFFER
        };
        (f.gl_bind_buffer)(target, b);
        let mut tmp = vec![0f32; count as usize];
        let take = (n.max(0) as usize).min(tmp.len());
        for (i, slot) in tmp.iter_mut().enumerate().take(take) {
            if let Some(v) = data.get(i) {
                *slot = f32::from_bits(*v as u32);
            }
        }
        let bytes = std::mem::size_of_val(tmp.as_slice()).max(4) as isize;
        (f.gl_buffer_data)(target, bytes, tmp.as_ptr().cast::<c_void>(), GL_DYNAMIC_DRAW);
        st.buf_n += 1;
        let id = st.buf_n as usize;
        st.buf[id] = b;
        id as i32
    }
}

/// `gfx_gl_create_index_buffer`.
pub fn create_index_buffer(count: i32, n: i32, data: &[i64]) -> i32 {
    let mut st = state();
    if !st.ready || count < 0 || st.buf_n >= 255 {
        return -1;
    }
    let Some(f) = st.fns.as_ref().copied() else {
        return -1;
    };
    // SAFETY: buffer creation/upload.
    unsafe {
        let mut b = 0u32;
        (f.gl_gen_buffers)(1, &mut b);
        if b == 0 {
            return -1;
        }
        (f.gl_bind_buffer)(GL_ELEMENT_ARRAY_BUFFER, b);
        let mut tmp = vec![0u32; count as usize];
        let take = (n.max(0) as usize).min(tmp.len());
        for (i, slot) in tmp.iter_mut().enumerate().take(take) {
            if let Some(v) = data.get(i) {
                *slot = *v as u32;
            }
        }
        let bytes = std::mem::size_of_val(tmp.as_slice()).max(4) as isize;
        (f.gl_buffer_data)(
            GL_ELEMENT_ARRAY_BUFFER,
            bytes,
            tmp.as_ptr().cast::<c_void>(),
            GL_DYNAMIC_DRAW,
        );
        st.buf_n += 1;
        let id = st.buf_n as usize;
        st.buf[id] = b;
        id as i32
    }
}

/// `gfx_gl_update_buffer`: `n` is the uploaded float count.
pub fn update_buffer(id: i32, offset_floats: i32, n: i32, data: &[i64]) -> i32 {
    let mut st = state();
    if !st.ready || id < 1 || id > st.buf_n {
        return -1;
    }
    let Some(f) = st.fns.as_ref().copied() else {
        return -1;
    };
    let buf = st.buf[id as usize];
    // SAFETY: sub-upload into this buffer.
    let take = n.max(0) as usize;
    let tmp: Vec<f32> = (0..take)
        .map(|i| data.get(i).map_or(0.0, |v| f32::from_bits(*v as u32)))
        .collect();
    // SAFETY: sub-upload of `tmp` into this buffer.
    unsafe {
        (f.gl_bind_buffer)(GL_ARRAY_BUFFER, buf);
        (f.gl_buffer_sub_data)(
            GL_ARRAY_BUFFER,
            i64::from(offset_floats) as isize * 4,
            (tmp.len() * 4).max(0) as isize,
            tmp.as_ptr().cast::<c_void>(),
        );
    }
    0
}

fn pot(w: i32, h: i32) -> bool {
    w > 0 && h > 0 && (w & (w - 1)) == 0 && (h & (h - 1)) == 0
}

fn upload_texture(
    st: &mut Gl,
    w: i32,
    h: i32,
    px: &[u8],
    ifmt: i32,
) -> i32 {
    let Some(f) = st.fns.as_ref().copied() else {
        return -1;
    };
    // SAFETY: texture upload on this context.
    unsafe {
        let mut t = 0u32;
        (f.gl_gen_textures)(1, &mut t);
        if t == 0 {
            return -1;
        }
        (f.gl_active_texture)(GL_TEXTURE0);
        (f.gl_bind_texture)(GL_TEXTURE_2D, t);
        (f.gl_tex_image_2d)(
            GL_TEXTURE_2D,
            0,
            ifmt,
            w,
            h,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            px.as_ptr().cast::<c_void>(),
        );
        (f.gl_tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER as i32, GL_LINEAR);
        (f.gl_tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
        let wrap = if pot(w, h) { GL_REPEAT } else { GL_CLAMP_TO_EDGE };
        (f.gl_tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S as i32, wrap);
        (f.gl_tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T as i32, wrap);
        st.tex_n += 1;
        let id = st.tex_n as usize;
        st.tex[id] = t;
        st.tex_w[id] = w;
        st.tex_h[id] = h;
        id as i32
    }
}

/// `gfx_gl_create_texture`: `data` holds one byte per slot, `n` of them.
pub fn create_texture(w: i32, h: i32, _fmt: i32, n: i32, data: &[i64]) -> i32 {
    let mut st = state();
    if !st.ready || w <= 0 || h <= 0 || st.tex_n >= 255 {
        return -1;
    }
    let need = w as usize * h as usize * 4;
    let mut px = vec![255u8; need];
    let take = (n.max(0) as usize).min(need);
    for (i, value) in data.iter().enumerate().take(take) {
        px[i] = (*value & 0xff) as u8;
    }
    upload_texture(&mut st, w, h, &px, GL_RGBA as i32)
}

/// `gfx_gl_create_texture8`: `data` holds `n` packed bytes.
pub fn create_texture8(w: i32, h: i32, fmt: i32, n: i32, data: &[u8], off: i32) -> i32 {
    let mut st = state();
    if !st.ready || w <= 0 || h <= 0 || st.tex_n >= 255 {
        return -1;
    }
    let px_n = w as usize * h as usize;
    let need = px_n * 4;
    let mut px = vec![255u8; need];
    let start = off.max(0) as usize;
    let avail = (n.max(0) as usize).min(data.len());
    let src: Vec<u8> = data.iter().take(avail).skip(start).copied().collect();
    if fmt == 1 {
        for i in 0..src.len().min(px_n) {
            px[i * 4] = 255;
            px[i * 4 + 1] = 255;
            px[i * 4 + 2] = 255;
            px[i * 4 + 3] = src[i];
        }
    } else {
        let n = src.len().min(need);
        px[..n].copy_from_slice(&src[..n]);
    }
    upload_texture(&mut st, w, h, &px, GL_RGBA as i32)
}

/// `gfx_gl_bind_texture`.
pub fn bind_texture(id: i32) {
    let mut st = state();
    if !st.ready {
        return;
    }
    let Some(f) = st.fns.as_ref().copied() else {
        return;
    };
    let t = if id >= 1 && id <= st.tex_n {
        st.tex[id as usize]
    } else {
        st.white_tex
    };
    st.last_tex = id;
    // SAFETY: texture binding.
    unsafe {
        (f.gl_active_texture)(GL_TEXTURE0);
        (f.gl_bind_texture)(GL_TEXTURE_2D, t);
    }
}

/// `gfx_gl_tex_params`.
pub fn tex_params(id: i32, mn: i32, mag: i32) -> i32 {
    let mut st = state();
    if !st.ready || id < 1 || id > st.tex_n {
        return -1;
    }
    let Some(f) = st.fns.as_ref().copied() else {
        return -1;
    };
    let w = st.tex_w[id as usize];
    let h = st.tex_h[id as usize];
    let is_pot = pot(w, h);
    let minf = if mn >= 2 && is_pot && f.gl_generate_mipmap.is_some() {
        GL_LINEAR_MIPMAP_LINEAR
    } else if mn >= 1 {
        GL_LINEAR
    } else {
        GL_NEAREST
    };
    let magf = if mag >= 1 { GL_LINEAR } else { GL_NEAREST };
    let tex = st.tex[id as usize];
    // SAFETY: texture parameter changes.
    unsafe {
        let mut prev = 0i32;
        if let Some(get) = f.gl_get_integerv {
            get(GL_TEXTURE_BINDING_2D, &mut prev);
        }
        (f.gl_active_texture)(GL_TEXTURE0);
        (f.gl_bind_texture)(GL_TEXTURE_2D, tex);
        (f.gl_tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER as i32, minf);
        (f.gl_tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, magf);
        if minf == GL_LINEAR_MIPMAP_LINEAR {
            if let Some(generate) = f.gl_generate_mipmap {
                generate(GL_TEXTURE_2D);
            }
        }
        (f.gl_bind_texture)(GL_TEXTURE_2D, prev as u32);
    }
    0
}

/// `gfx_gl_samples`.
#[must_use]
pub fn samples() -> i32 {
    state().samples
}

/// `gfx_gl_fxaa`.
#[must_use]
pub fn fxaa() -> i32 {
    i32::from(state().fxaa)
}

/// `gfx_gl_set_aa`.
pub fn set_aa(mode: i32) -> i32 {
    let mut st = state();
    if st.ready {
        return -1;
    }
    st.aa_mode = if (AA_OFF..=AA_AUTO).contains(&mode) {
        mode
    } else {
        AA_AUTO
    };
    0
}

/// `gfx_gl_set_viewport`.
pub fn set_viewport(x: i32, y: i32, w: i32, h: i32) {
    let mut st = state();
    if !st.ready || w <= 0 || h <= 0 {
        return;
    }
    let Some(f) = st.fns.as_ref().copied() else {
        return;
    };
    st.width = w;
    st.height = h;
    st.vp_x = x;
    st.vp_y = y;
    st.vp_w = w;
    st.vp_h = h;
    // SAFETY: viewport call.
    unsafe {
        (f.gl_viewport)(x, y, w, h);
    }
}

/// `gfx_gl_set_projection`.
pub fn set_projection(l: f32, t: f32, r: f32, b: f32) {
    let mut st = state();
    if !st.ready {
        return;
    }
    st.proj = ortho(l, t, r, b);
}

fn uniform_loc(st: &mut Gl, prog: i32, name: &[u8]) -> i32 {
    let Some(f) = st.fns.as_ref().copied() else {
        return -1;
    };
    let len = name.len().min(31);
    for entry in &st.uni {
        if entry.prog != prog {
            continue;
        }
        if entry.name[..len] == name[..len] && entry.name[len] == 0 {
            return entry.loc;
        }
    }
    let mut cname = [0u8; 32];
    cname[..len].copy_from_slice(&name[..len]);
    // SAFETY: uniform lookup with a NUL-terminated name.
    let loc = unsafe { (f.gl_get_uniform_location)(st.prog[prog as usize], cname.as_ptr()) };
    if st.uni.len() < 64 {
        st.uni.push(UniEntry {
            prog,
            name: cname,
            loc,
        });
    }
    loc
}

fn uniform_prepare(st: &mut Gl, prog: i32, name: &[u8]) -> Option<i32> {
    if !st.ready || prog < 1 || prog > st.prog_n {
        return None;
    }
    let Some(f) = st.fns.as_ref().copied() else {
        return None;
    };
    // SAFETY: program bind.
    unsafe {
        (f.gl_use_program)(st.prog[prog as usize]);
    }
    let loc = uniform_loc(st, prog, name);
    (loc >= 0).then_some(loc)
}

fn uniform1f(prog: i32, name: &[u8], v: f32) -> i32 {
    let mut st = state();
    let Some(loc) = uniform_prepare(&mut st, prog, name) else {
        return -1;
    };
    let Some(f) = st.fns.as_ref().copied() else {
        return -1;
    };
    // SAFETY: uniform upload.
    unsafe {
        (f.gl_uniform1f)(loc, v);
    }
    0
}

fn uniform2f(prog: i32, name: &[u8], x: f32, y: f32) -> i32 {
    let mut st = state();
    let Some(loc) = uniform_prepare(&mut st, prog, name) else {
        return -1;
    };
    let Some(f) = st.fns.as_ref().copied() else {
        return -1;
    };
    // SAFETY: uniform upload.
    unsafe {
        (f.gl_uniform2f)(loc, x, y);
    }
    0
}

fn uniform3f(prog: i32, name: &[u8], x: f32, y: f32, z: f32) -> i32 {
    let mut st = state();
    let Some(loc) = uniform_prepare(&mut st, prog, name) else {
        return -1;
    };
    let Some(f) = st.fns.as_ref().copied() else {
        return -1;
    };
    // SAFETY: uniform upload.
    unsafe {
        (f.gl_uniform3f)(loc, x, y, z);
    }
    0
}

fn uniform4f(prog: i32, name: &[u8], x: f32, y: f32, z: f32, w: f32) -> i32 {
    let mut st = state();
    let Some(loc) = uniform_prepare(&mut st, prog, name) else {
        return -1;
    };
    let Some(f) = st.fns.as_ref().copied() else {
        return -1;
    };
    // SAFETY: uniform upload.
    unsafe {
        (f.gl_uniform4f)(loc, x, y, z, w);
    }
    0
}

/// `gfx_gl_uniform1f`.
pub fn uniform1f_export(prog: i32, name: &[u8], v: f32) -> i32 {
    uniform1f(prog, name, v)
}

/// `gfx_gl_uniform2f`.
pub fn uniform2f_export(prog: i32, name: &[u8], x: f32, y: f32) -> i32 {
    uniform2f(prog, name, x, y)
}

/// `gfx_gl_uniform3f`.
pub fn uniform3f_export(prog: i32, name: &[u8], x: f32, y: f32, z: f32) -> i32 {
    uniform3f(prog, name, x, y, z)
}

/// `gfx_gl_uniform4f`.
pub fn uniform4f_export(prog: i32, name: &[u8], x: f32, y: f32, z: f32, w: f32) -> i32 {
    uniform4f(prog, name, x, y, z, w)
}

/// `gfx_gl_uniform_sampler`.
pub fn uniform_sampler(prog: i32, name: &[u8], unit: i32) -> i32 {
    let mut st = state();
    let Some(loc) = uniform_prepare(&mut st, prog, name) else {
        return -1;
    };
    let Some(f) = st.fns.as_ref().copied() else {
        return -1;
    };
    // SAFETY: uniform upload.
    unsafe {
        (f.gl_uniform1i)(loc, unit);
    }
    0
}

/// `gfx_gl_uniform_mat4`: `n` is the array length, `m` holds float bits.
pub fn uniform_mat4(prog: i32, name: &[u8], n: i32, m: &[i64]) -> i32 {
    if n < 16 || m.len() < 16 {
        return -1;
    }
    let m: Vec<f32> = m.iter().take(16).map(|v| f32::from_bits(*v as u32)).collect();
    let mut st = state();
    let Some(loc) = uniform_prepare(&mut st, prog, name) else {
        return -1;
    };
    let Some(f) = st.fns.as_ref().copied() else {
        return -1;
    };
    // SAFETY: uniform upload.
    unsafe {
        (f.gl_uniform_matrix4fv)(loc, 1, 0, m.as_ptr());
    }
    0
}

/// `gfx_gl_draw_indexed`: 2D layout with stride 32.
pub fn draw_indexed(prog: i32, vb: i32, ib: i32, count: i32, _instances: i32) -> i32 {
    let st = state();
    if !st.ready || prog < 1 || prog > st.prog_n {
        return -1;
    }
    if vb < 1 || vb > st.buf_n || ib < 1 || ib > st.buf_n {
        return -1;
    }
    if count <= 0 {
        return 0;
    }
    let Some(f) = st.fns.as_ref().copied() else {
        return -1;
    };
    // SAFETY: draw setup and call, same layout as the C backend.
    unsafe {
        (f.gl_use_program)(st.prog[prog as usize]);
        (f.gl_bind_buffer)(GL_ARRAY_BUFFER, st.buf[vb as usize]);
        (f.gl_bind_buffer)(GL_ELEMENT_ARRAY_BUFFER, st.buf[ib as usize]);
        for index in [0u32, 2, 3] {
            (f.gl_enable_vertex_attrib_array)(index);
        }
        (f.gl_vertex_attrib_pointer)(0, 2, GL_FLOAT, 0, 32, std::ptr::null());
        (f.gl_vertex_attrib_pointer)(2, 2, GL_FLOAT, 0, 32, 8 as *const c_void);
        (f.gl_vertex_attrib_pointer)(3, 4, GL_FLOAT, 0, 32, 16 as *const c_void);
        let proj_loc = st.prog_proj[prog as usize];
        if proj_loc >= 0 {
            (f.gl_uniform_matrix4fv)(proj_loc, 1, 0, st.proj.as_ptr());
        }
        let tex_loc = st.prog_tex[prog as usize];
        if tex_loc >= 0 {
            (f.gl_uniform1i)(tex_loc, 0);
        }
        (f.gl_draw_elements)(GL_TRIANGLES, count, GL_UNSIGNED_INT, std::ptr::null());
    }
    0
}

/// `gfx_gl_draw_mesh3d`: stride 48 for `aPos/aNormal/aUV/aColor`.
pub fn draw_mesh3d(prog: i32, vb: i32, ib: i32, count: i32, tex_id: i32) -> i32 {
    let st = state();
    if !st.ready || prog < 1 || prog > st.prog_n {
        return -1;
    }
    if vb < 1 || vb > st.buf_n || ib < 1 || ib > st.buf_n {
        return -1;
    }
    if count <= 0 {
        return 0;
    }
    let Some(f) = st.fns.as_ref().copied() else {
        return -1;
    };
    // SAFETY: 3D draw setup and call.
    unsafe {
        (f.gl_use_program)(st.prog[prog as usize]);
        (f.gl_enable)(GL_DEPTH_TEST);
        (f.gl_bind_buffer)(GL_ARRAY_BUFFER, st.buf[vb as usize]);
        (f.gl_bind_buffer)(GL_ELEMENT_ARRAY_BUFFER, st.buf[ib as usize]);
        for (index, size, offset) in [(0u32, 3, 0u32), (1, 3, 12), (2, 2, 24), (3, 4, 32)] {
            (f.gl_enable_vertex_attrib_array)(index);
            (f.gl_vertex_attrib_pointer)(
                index,
                size,
                GL_FLOAT,
                0,
                48,
                offset as *const c_void,
            );
        }
        if tex_id > 0 && tex_id <= st.tex_n && st.tex[tex_id as usize] != 0 {
            (f.gl_active_texture)(GL_TEXTURE0);
            (f.gl_bind_texture)(GL_TEXTURE_2D, st.tex[tex_id as usize]);
            let tex_loc = st.prog_tex[prog as usize];
            if tex_loc >= 0 {
                (f.gl_uniform1i)(tex_loc, 0);
            }
        }
        (f.gl_draw_elements)(GL_TRIANGLES, count, GL_UNSIGNED_INT, std::ptr::null());
        for index in 0u32..4 {
            (f.gl_disable_vertex_attrib_array)(index);
        }
    }
    0
}

/// `gfx_gl_create_fbo`.
pub fn create_fbo(w: i32, h: i32) -> i32 {
    create_fbo_fmt(&mut state(), w, h, GL_RGBA as i32, GL_RGBA, GL_UNSIGNED_BYTE)
}

/// `gfx_gl_create_fbo_hdr`.
pub fn create_fbo_hdr(w: i32, h: i32) -> i32 {
    create_fbo_fmt(
        &mut state(),
        w,
        h,
        GL_RGBA16F,
        GL_RGBA,
        GL_HALF_FLOAT,
    )
}

/// `gfx_gl_create_fbo_mrt`.
pub fn create_fbo_mrt(n: i32, w: i32, h: i32, f32_last: bool) -> i32 {
    make_fbo_mrt(&mut state(), n, w, h, f32_last)
}

/// `gfx_gl_bind_fbo`.
pub fn bind_fbo(id: i32) -> i32 {
    let mut st = state();
    if !st.ready || id < 0 || id > st.fbt_n {
        return -1;
    }
    let Some(f) = st.fns.as_ref().copied() else {
        return -1;
    };
    let Some(bind) = f.gl_bind_framebuffer else {
        return -1;
    };
    if id == 0 {
        st.cur_fbo = 0;
        // SAFETY: bind default framebuffer and restore the surface viewport.
        unsafe {
            bind(GL_FRAMEBUFFER, 0);
            (f.gl_viewport)(0, 0, st.surf_w, st.surf_h);
        }
        return 0;
    }
    let target = st.fbt[id as usize];
    if target.fb == 0 {
        return -1;
    }
    st.cur_fbo = id;
    // SAFETY: bind this target's framebuffer.
    unsafe {
        bind(GL_FRAMEBUFFER, target.fb);
        (f.gl_viewport)(0, 0, target.w, target.h);
    }
    0
}

/// `gfx_gl_fbo_color_tex`.
#[must_use]
pub fn fbo_color_tex(id: i32) -> i32 {
    let st = state();
    if id < 1 || id > st.fbt_n {
        return -1;
    }
    st.fbt[id as usize].tex_id
}

/// `gfx_gl_fbo_color_tex_n`.
#[must_use]
pub fn fbo_color_tex_n(id: i32, idx: i32) -> i32 {
    let st = state();
    if id < 1 || id > st.fbt_n {
        return -1;
    }
    let target = st.fbt[id as usize];
    if idx < 0 || idx >= target.ncolor {
        return -1;
    }
    target.tex_arr[idx as usize]
}

/// `gfx_gl_bind_tex_unit`.
pub fn bind_tex_unit(unit: i32, id: i32) -> i32 {
    let mut st = state();
    if !st.ready || !(0..=7).contains(&unit) {
        return -1;
    }
    let Some(f) = st.fns.as_ref().copied() else {
        return -1;
    };
    let t = if id >= 1 && id <= st.tex_n {
        st.tex[id as usize]
    } else {
        st.white_tex
    };
    // SAFETY: texture unit binding.
    unsafe {
        (f.gl_active_texture)(GL_TEXTURE0 + unit as u32);
        (f.gl_bind_texture)(GL_TEXTURE_2D, t);
    }
    if unit == 0 {
        st.last_tex = id;
    }
    0
}

/// `gfx_gl_set_depth_test`.
pub fn set_depth_test(on: bool) -> i32 {
    let st = state();
    if !st.ready {
        return -1;
    }
    let Some(f) = st.fns.as_ref().copied() else {
        return -1;
    };
    // SAFETY: state toggle.
    unsafe {
        if on {
            (f.gl_enable)(GL_DEPTH_TEST);
        } else {
            (f.gl_disable)(GL_DEPTH_TEST);
        }
    }
    0
}

/// `gfx_gl_set_depth_mask`.
pub fn set_depth_mask(on: bool) -> i32 {
    let st = state();
    if !st.ready {
        return -1;
    }
    let Some(f) = st.fns.as_ref().copied() else {
        return -1;
    };
    let Some(depth_mask) = f.gl_depth_mask else {
        return -1;
    };
    // SAFETY: state toggle.
    unsafe {
        depth_mask(u8::from(on));
    }
    0
}

/// `gfx_gl_set_polygon_offset`.
pub fn set_polygon_offset(on: bool, factor: f32, units: f32) -> i32 {
    let st = state();
    if !st.ready {
        return -1;
    }
    let Some(f) = st.fns.as_ref().copied() else {
        return -1;
    };
    let Some(offset) = f.gl_polygon_offset else {
        return -1;
    };
    // SAFETY: state toggle.
    unsafe {
        if on {
            (f.gl_enable)(GL_POLYGON_OFFSET_FILL);
            offset(factor, units);
        } else {
            (f.gl_disable)(GL_POLYGON_OFFSET_FILL);
        }
    }
    0
}

/// `gfx_gl_set_blend`.
pub fn set_blend(on: bool) -> i32 {
    let st = state();
    if !st.ready {
        return -1;
    }
    let Some(f) = st.fns.as_ref().copied() else {
        return -1;
    };
    // SAFETY: state toggle.
    unsafe {
        if on {
            (f.gl_enable)(GL_BLEND);
            (f.gl_blend_func)(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
        } else {
            (f.gl_disable)(GL_BLEND);
        }
    }
    0
}

/// `gfx_gl_clear`.
pub fn clear(rgba: i32) {
    let mut st = state();
    if !st.ready {
        return;
    }
    let Some(f) = st.fns.as_ref().copied() else {
        return;
    };
    let (surf_w, surf_h) = (st.surf_w, st.surf_h);
    if st.fxaa && !st.fxaa_defer && st.cur_fbo == 0 {
        if st.fbo_w != surf_w || st.fbo_h != surf_h {
            if fbo_target(&mut st, surf_w, surf_h) != 0 {
                st.fxaa = false;
            }
        }
        if st.fxaa && st.fbo != 0 {
            if let Some(bind) = st.fns.as_ref().and_then(|f| f.gl_bind_framebuffer) {
                // SAFETY: bind the FXAA target.
                unsafe {
                    bind(GL_FRAMEBUFFER, st.fbo);
                }
            }
        }
    }
    let r = ((rgba >> 24) & 0xff) as f32 / 255.0;
    let g = ((rgba >> 16) & 0xff) as f32 / 255.0;
    let b = ((rgba >> 8) & 0xff) as f32 / 255.0;
    let a = (rgba & 0xff) as f32 / 255.0;
    // SAFETY: clear call.
    unsafe {
        (f.gl_clear_color)(r, g, b, a);
        (f.gl_clear)(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
    }
}

/// `gfx_gl_present`.
pub fn present() {
    host::frame();
    let mut st = state();
    if !st.ready {
        return;
    }
    let Some(f) = st.fns.as_ref().copied() else {
        return;
    };
    let defer = st.fxaa_defer;
    // SAFETY: state restore and swap, same order as the C backend.
    unsafe {
        if st.cur_fbo != 0 {
            st.cur_fbo = 0;
            if let Some(bind) = f.gl_bind_framebuffer {
                bind(GL_FRAMEBUFFER, 0);
            }
            (f.gl_viewport)(0, 0, st.surf_w, st.surf_h);
        }
        let paused = st.is_window && st.surf == st.pbuf;
        if defer {
            st.fxaa_defer = false;
        }
        let (sw, sh) = (st.surf_w, st.surf_h);
        if st.fxaa
            && !defer
            && !paused
            && (st.fbo_w != sw || st.fbo_h != sh)
        {
            if fbo_target(&mut st, sw, sh) != 0 {
                st.fxaa = false;
            }
        }
        // The C code resolves FXAA here when the FBO differs in size; the
        // quad pass uses glDrawArrays, which is only present on GLES3 drivers,
        // so a missing symbol disables FXAA exactly like `aa_setup`.
        if st.fxaa && st.fbo != 0 && !paused && !defer {
            if let (Some(draw_arrays), Some(uniform2f), Some(bind)) = (
                f.gl_draw_arrays,
                Some(f.gl_uniform2f),
                f.gl_bind_framebuffer,
            ) {
                bind(GL_FRAMEBUFFER, 0);
                (f.gl_viewport)(0, 0, st.surf_w, st.surf_h);
                (f.gl_disable)(GL_BLEND);
                (f.gl_use_program)(st.fx_prog);
                (f.gl_bind_buffer)(GL_ARRAY_BUFFER, st.fx_vb);
                for index in [0u32, 2, 3] {
                    (f.gl_enable_vertex_attrib_array)(index);
                }
                (f.gl_vertex_attrib_pointer)(0, 2, GL_FLOAT, 0, 32, std::ptr::null());
                (f.gl_vertex_attrib_pointer)(2, 2, GL_FLOAT, 0, 32, 8 as *const c_void);
                (f.gl_vertex_attrib_pointer)(3, 4, GL_FLOAT, 0, 32, 16 as *const c_void);
                (f.gl_active_texture)(GL_TEXTURE0);
                (f.gl_bind_texture)(GL_TEXTURE_2D, st.fbo_tex);
                if st.fx_tex >= 0 {
                    (f.gl_uniform1i)(st.fx_tex, 0);
                }
                if st.fx_texel >= 0 {
                    uniform2f(
                        st.fx_texel,
                        1.0 / st.surf_w as f32,
                        1.0 / st.surf_h as f32,
                    );
                }
                draw_arrays(GL_TRIANGLE_STRIP, 0, 4);
                (f.gl_enable)(GL_BLEND);
                (f.gl_viewport)(st.vp_x, st.vp_y, st.vp_w, st.vp_h);
                let last = st.last_tex;
                drop(st);
                bind_texture(last);
                let mut st = state();
                let fcopy = st.fns;
                let need_aa = fcopy.is_some_and(|f| finish_present(&mut st, f));
                drop(st);
                if need_aa {
                    aa_setup();
                }
                return;
            }
            st.fxaa = false;
        }
    }
    if st.is_window && !st.surf.is_null() && st.surf != st.pbuf {
        // SAFETY: swap the window surface.
        unsafe {
            (f.egl_swap_buffers)(st.dpy, st.surf);
        }
    } else {
        // SAFETY: offscreen frames just need to be finished.
        unsafe {
            (f.gl_finish)();
        }
    }
    let need_aa = defer;
    drop(st);
    if need_aa {
        aa_setup();
    }
}

fn finish_present(st: &mut Gl, f: Fns) -> bool {
    if st.is_window && !st.surf.is_null() && st.surf != st.pbuf {
        // SAFETY: swap the window surface.
        unsafe {
            (f.egl_swap_buffers)(st.dpy, st.surf);
        }
    } else {
        // SAFETY: finish the offscreen frame.
        unsafe {
            (f.gl_finish)();
        }
    }
    if st.fxaa_defer {
        st.fxaa_defer = false;
        true
    } else {
        false
    }
}

/// `gfx_gl_size`.
#[must_use]
pub fn size() -> i32 {
    let st = state();
    if !st.ready {
        return -1;
    }
    if st.is_window && st.surf == st.pbuf {
        return -1;
    }
    (st.surf_w << 16) | (st.surf_h & 0xffff)
}

/// `gfx_gl_read_pixels`: treats `out[0]` as capacity and fills `out[1..]`.
pub fn read_pixels(x: i32, y: i32, w: i32, h: i32, out: &mut [i64]) -> i32 {
    let st = state();
    if !st.ready || out.is_empty() || w <= 0 || h <= 0 {
        return -1;
    }
    let Some(f) = st.fns.as_ref().copied() else {
        return -1;
    };
    let total = (w * h * 4) as usize;
    let mut px = vec![0u8; total];
    // SAFETY: readback into this buffer.
    unsafe {
        (f.gl_read_pixels)(
            x,
            y,
            w,
            h,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            px.as_mut_ptr().cast::<c_void>(),
        );
    }
    let cap = out[0].max(0) as usize;
    let n = total.min(cap).min(out.len().saturating_sub(1));
    for (i, byte) in px.iter().take(n).enumerate() {
        out[1 + i] = i64::from(*byte);
    }
    n as i32
}

/// `gfx_gl_available` (capability bit 4).
#[must_use]
pub fn available() -> bool {
    crate::gfx::gl_available()
}

/// `gfx_gl_request_hz`: records the requested refresh cap.
pub fn request_hz(_hz: f32) -> i32 {
    0
}
