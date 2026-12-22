//! Draws the window's picture with OpenGL ES through EGL.

use std::error::Error;
use std::ffi::c_void;

use glow::HasContext;
use khronos_egl as egl;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Proxy};
use wayland_egl::WlEglSurface;

use crate::touches::MAX_SHOWN;

/// `EGL_PLATFORM_WAYLAND_KHR`, which the EGL library has no name for.
const PLATFORM_WAYLAND: egl::Enum = 0x31D8;

/// EGL from the system's library.
type Egl = egl::DynamicInstance<egl::EGL1_5>;

/// The window's drawing surface and the program that fills it.
pub struct Gpu {
    egl: Egl,
    display: egl::Display,
    surface: egl::Surface,
    // Must outlive `surface`, which draws into it.
    window: WlEglSurface,
    gl: glow::Context,
    program: glow::Program,
}

impl Gpu {
    /// Starts OpenGL ES 3 on a window and logs which GPU driver it got (FR-20).
    ///
    /// # Arguments
    ///
    /// * `connection` - The connection that the window belongs to.
    /// * `surface` - The window's surface.
    /// * `size` - The window's size in pixels.
    ///
    /// # Errors
    ///
    /// If EGL, the driver or the shaders fail.
    pub fn start(connection: &Connection, surface: &WlSurface, size: (i32, i32)) -> Result<Self, Box<dyn Error>> {
        // SAFETY: libEGL is a system library whose load and unload code is safe to run.
        let egl = unsafe { Egl::load_required() }.map_err(|error| format!("can't load EGL: {error:?}"))?;

        // SAFETY: the pointer is a live wl_display. `connection` outlives this struct in main().
        let display = unsafe {
            let native = connection.backend().display_ptr().cast::<c_void>();
            egl.get_platform_display(PLATFORM_WAYLAND, native, &[egl::ATTRIB_NONE])?
        };
        egl.initialize(display)?;
        egl.bind_api(egl::OPENGL_ES_API)?;

        let wanted = [
            egl::SURFACE_TYPE,
            egl::WINDOW_BIT,
            egl::RENDERABLE_TYPE,
            egl::OPENGL_ES3_BIT,
            egl::RED_SIZE,
            8,
            egl::GREEN_SIZE,
            8,
            egl::BLUE_SIZE,
            8,
            egl::NONE,
        ];
        let config = egl
            .choose_first_config(display, &wanted)?
            .ok_or("no usable pixel format")?;
        let version = [egl::CONTEXT_CLIENT_VERSION, 3, egl::NONE];
        let context = egl.create_context(display, config, None, &version)?;

        let window = WlEglSurface::new(surface.id(), size.0, size.1)?;
        // SAFETY: the window is alive and stays so for as long as the surface (see the struct).
        let egl_surface =
            unsafe { egl.create_window_surface(display, config, window.ptr() as egl::NativeWindowType, None) }?;
        egl.make_current(display, Some(egl_surface), Some(egl_surface), Some(context))?;
        // main() waits for the compositor's frame callback. If EGL waited for one as
        // well, the app would hang while it isn't visible.
        egl.swap_interval(display, 0)?;

        // SAFETY: the context is current on this thread, and the functions come from its own driver.
        let (gl, program) = unsafe {
            let gl = glow::Context::from_loader_function(|name| {
                egl.get_proc_address(name)
                    .map_or(std::ptr::null(), |function| function as *const c_void)
            });
            eprintln!(
                "sheen-test-app: GL renderer: {}; {}",
                gl.get_parameter_string(glow::RENDERER),
                gl.get_parameter_string(glow::VERSION)
            );
            let program = build_program(&gl)?;
            gl.use_program(Some(program));
            // OpenGL ES 3 needs one bound to draw, even without vertex data.
            gl.bind_vertex_array(Some(gl.create_vertex_array()?));
            (gl, program)
        };

        Ok(Self {
            egl,
            display,
            surface: egl_surface,
            window,
            gl,
            program,
        })
    }

    /// Draws one frame and commits it to the window's surface.
    ///
    /// # Arguments
    ///
    /// * `size` - The window's size in pixels.
    /// * `seconds` - Time since the start, for the animation.
    /// * `fingers` - The x and y of each finger, from [`crate::touches::Touches::for_shader`].
    ///
    /// # Errors
    ///
    /// If the GPU failed.
    pub fn draw(&self, size: (i32, i32), seconds: f32, fingers: &[f32]) -> Result<(), Box<dyn Error>> {
        self.window.resize(size.0, size.1, 0, 0);

        // SAFETY: the context is current on this thread, and `fingers` fits the shader's array.
        let error = unsafe {
            let gl = &self.gl;
            let place = |name| gl.get_uniform_location(self.program, name);
            gl.viewport(0, 0, size.0, size.1);
            gl.uniform_2_f32(place("size").as_ref(), size.0 as f32, size.1 as f32);
            gl.uniform_1_f32(place("seconds").as_ref(), seconds);
            gl.uniform_1_i32(
                place("finger_count").as_ref(),
                (fingers.len() / 2).min(MAX_SHOWN) as i32,
            );

            if !fingers.is_empty() {
                gl.uniform_2_f32_slice(place("fingers").as_ref(), fingers);
            }

            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.get_error()
        };

        if error != glow::NO_ERROR {
            return Err(format!("OpenGL error {error:#x}").into());
        }

        self.egl.swap_buffers(self.display, self.surface)?;
        Ok(())
    }
}

/// Compiles the two shaders into a program.
///
/// # Arguments
///
/// * `gl` - The driver.
///
/// # Errors
///
/// The driver's message, if it rejects a shader.
///
/// # Safety
///
/// The context of `gl` must be current on this thread.
unsafe fn build_program(gl: &glow::Context) -> Result<glow::Program, String> {
    let sources = [
        (glow::VERTEX_SHADER, include_str!("scene.vert")),
        (glow::FRAGMENT_SHADER, include_str!("scene.frag")),
    ];

    // SAFETY: the caller made the context current.
    unsafe {
        let program = gl.create_program()?;

        for (kind, source) in sources {
            let shader = gl.create_shader(kind)?;
            gl.shader_source(shader, source);
            gl.compile_shader(shader);

            if !gl.get_shader_compile_status(shader) {
                return Err(gl.get_shader_info_log(shader));
            }

            gl.attach_shader(program, shader);
        }

        gl.link_program(program);

        if !gl.get_program_link_status(program) {
            return Err(gl.get_program_info_log(program));
        }

        Ok(program)
    }
}
