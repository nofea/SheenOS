//! Test app for developer images: draws with the GPU, moves, and shows where it is touched.
//!
//! It is written against the Wayland protocol, not against `sheen-compositor`, so it
//! must also run on any other compositor.

mod gpu;
mod touches;

use std::error::Error;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::wl_callback::{self, WlCallback};
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_output::{self, WlOutput};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_seat::{self, Capability, WlSeat};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::protocol::wl_touch::{self, WlTouch};
use wayland_client::{delegate_noop, Connection, Dispatch, QueueHandle, WEnum};
use wayland_protocols::xdg::shell::client::xdg_surface::{self, XdgSurface};
use wayland_protocols::xdg::shell::client::xdg_toplevel::{self, XdgToplevel};
use wayland_protocols::xdg::shell::client::xdg_wm_base::{self, XdgWmBase};

use crate::gpu::Gpu;
use crate::touches::Touches;

/// Window size in layout units when the compositor leaves it to the app.
const DEFAULT_SIZE: (i32, i32) = (360, 640);

/// How often the frame rate is logged.
const REPORT_EVERY: Duration = Duration::from_secs(5);

/// The window and what is on it.
struct App {
    surface: WlSurface,
    touch: Option<WlTouch>,
    touches: Touches,
    /// Pixels per layout unit.
    scale: i32,
    /// Window size in layout units. Changes take effect with the next `xdg_surface.configure`.
    size: (i32, i32),
    /// Set once the compositor has said how large the window is.
    configured: bool,
    /// Set when the compositor is ready for the next frame.
    may_draw: bool,
    closed: bool,
}

/// Entry point.
///
/// # Returns
///
/// Success if the compositor closed the window; failure if anything went wrong.
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("sheen-test-app: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Opens the window and draws until the compositor closes it.
///
/// # Errors
///
/// If there is no compositor, it lacks a protocol, or drawing fails.
fn run() -> Result<(), Box<dyn Error>> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<App>(&connection)?;
    let handle = queue.handle();

    let compositor: WlCompositor = globals.bind(&handle, 3..=4, ())?;
    let shell: XdgWmBase = globals.bind(&handle, 1..=3, ())?;
    // Both are optional: without them the picture is unscaled or can't be touched.
    let _output: Option<WlOutput> = globals.bind(&handle, 2..=4, ()).ok();
    let _seat: Option<WlSeat> = globals.bind(&handle, 3..=7, ()).ok();

    let surface = compositor.create_surface(&handle, ());
    let shell_surface = shell.get_xdg_surface(&surface, &handle, ());
    let window = shell_surface.get_toplevel(&handle, ());
    window.set_app_id("org.sheenos.TestApp".into());
    window.set_title("SheenOS test app".into());
    // A commit without a picture asks the compositor for the window's size.
    surface.commit();

    let mut app = App {
        surface,
        touch: None,
        touches: Touches::default(),
        scale: 1,
        size: DEFAULT_SIZE,
        configured: false,
        may_draw: true,
        closed: false,
    };
    // By the end of this the answers to the requests above, such as the scale, are in.
    queue.roundtrip(&mut app)?;

    while !app.configured && !app.closed {
        queue.blocking_dispatch(&mut app)?;
    }

    let gpu = Gpu::start(&connection, &app.surface, app.pixels())?;
    let started = Instant::now();
    let mut frames = 0;
    let mut reported = started;

    while !app.closed {
        if app.may_draw {
            app.may_draw = false;
            app.surface.set_buffer_scale(app.scale);
            app.surface.frame(&handle, ());

            let size = app.pixels();
            let fingers = app.touches.for_shader(app.scale, size.1);
            gpu.draw(size, started.elapsed().as_secs_f32(), &fingers)?;
            frames += 1;
        }

        if reported.elapsed() >= REPORT_EVERY {
            let rate = f64::from(frames) / reported.elapsed().as_secs_f64();
            eprintln!("sheen-test-app: {rate:.1} frames per second");
            frames = 0;
            reported = Instant::now();
        }

        queue.blocking_dispatch(&mut app)?;
    }

    Ok(())
}

impl App {
    /// Computes the window's size in pixels.
    ///
    /// # Returns
    ///
    /// Width and height.
    fn pixels(&self) -> (i32, i32) {
        (self.size.0 * self.scale, self.size.1 * self.scale)
    }
}

impl Dispatch<XdgWmBase, ()> for App {
    fn event(
        _: &mut Self,
        shell: &XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            shell.pong(serial);
        }
    }
}

impl Dispatch<XdgToplevel, ()> for App {
    fn event(
        app: &mut Self,
        _: &XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            // Zero means that the app may choose.
            xdg_toplevel::Event::Configure { width, height, .. } => {
                app.size = (
                    if width > 0 { width } else { DEFAULT_SIZE.0 },
                    if height > 0 { height } else { DEFAULT_SIZE.1 },
                );
            }
            xdg_toplevel::Event::Close => app.closed = true,
            _ => {}
        }
    }
}

impl Dispatch<XdgSurface, ()> for App {
    fn event(
        app: &mut Self,
        surface: &XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            surface.ack_configure(serial);
            app.configured = true;
        }
    }
}

impl Dispatch<WlCallback, ()> for App {
    fn event(app: &mut Self, _: &WlCallback, event: wl_callback::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_callback::Event::Done { .. } = event {
            app.may_draw = true;
        }
    }
}

impl Dispatch<WlOutput, ()> for App {
    fn event(app: &mut Self, _: &WlOutput, event: wl_output::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_output::Event::Scale { factor } = event {
            app.scale = factor;
        }
    }
}

impl Dispatch<WlSeat, ()> for App {
    fn event(app: &mut Self, seat: &WlSeat, event: wl_seat::Event, _: &(), _: &Connection, queue: &QueueHandle<Self>) {
        let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(capabilities),
        } = event
        else {
            return;
        };

        if capabilities.contains(Capability::Touch) {
            app.touch.get_or_insert_with(|| seat.get_touch(queue, ()));
        } else if let Some(touch) = app.touch.take() {
            touch.release();
            app.touches.clear();
        }
    }
}

impl Dispatch<WlTouch, ()> for App {
    fn event(app: &mut Self, _: &WlTouch, event: wl_touch::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            wl_touch::Event::Down { id, x, y, .. } => {
                eprintln!("sheen-test-app: finger {id} down at {x:.0}, {y:.0}");
                app.touches.place(id, x, y);
            }
            wl_touch::Event::Motion { id, x, y, .. } => app.touches.place(id, x, y),
            wl_touch::Event::Up { id, .. } => app.touches.lift(id),
            wl_touch::Event::Cancel => app.touches.clear(),
            _ => {}
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for App {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // Everything the app uses is there from the start.
    }
}

delegate_noop!(App: ignore WlCompositor);
delegate_noop!(App: ignore WlSurface);
