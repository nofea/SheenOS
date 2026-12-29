//! The Wayland side: who may connect, what they are offered, their windows, and which one is touched.
//!
//! Nothing here touches the GPU, so the tests run it with a real client on the PC.

use std::io;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::time::Duration;

use smithay::backend::allocator::dmabuf::Dmabuf;
use smithay::backend::renderer::utils::on_commit_buffer_handler;
use smithay::desktop::utils::{send_frames_surface_tree, under_from_surface_tree};
use smithay::desktop::WindowSurfaceType;
use smithay::input::touch::{DownEvent, MotionEvent, TouchHandle, UpEvent};
use smithay::input::{Seat, SeatHandler, SeatState};
use smithay::output::{Mode, Output, PhysicalProperties, Scale, Subpixel};
use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel;
use smithay::reexports::wayland_server::backend::{ClientData, DisconnectReason};
use smithay::reexports::wayland_server::protocol::wl_buffer::WlBuffer;
use smithay::reexports::wayland_server::protocol::wl_seat::WlSeat;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::wayland_server::{Client, DisplayHandle, Resource};
use smithay::utils::{Logical, Physical, Point, Serial, Size, SERIAL_COUNTER};
use smithay::wayland::buffer::BufferHandler;
use smithay::wayland::compositor::{CompositorClientState, CompositorHandler, CompositorState};
use smithay::wayland::dmabuf::{DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier};
use smithay::wayland::output::OutputHandler;
use smithay::wayland::shell::xdg::{PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState};
use smithay::wayland::shm::{ShmHandler, ShmState};
use smithay::{delegate_compositor, delegate_dmabuf, delegate_output, delegate_seat, delegate_shm, delegate_xdg_shell};

use crate::frames::Frames;
use crate::gestures::{Fingers, Movement};
use crate::input::Touch;

/// Panel pixels per layout unit. At 441 dpi this gives apps a 360 units wide
/// screen, the usual width of a phone.
pub const SCALE: i32 = 3;

/// Connections allowed at the same time. Each one costs file descriptors, and
/// running out of those would take the screen down (T11).
const MAX_CLIENTS: usize = 32;

/// The panel as the kernel describes it.
#[derive(Debug, Clone, Copy)]
pub struct Panel {
    /// Resolution in pixels.
    pub pixels: Size<i32, Physical>,
    /// Size in millimetres.
    pub millimetres: Size<i32, smithay::utils::Raw>,
    /// Refresh rate in mHz.
    pub refresh: i32,
}

/// Everything the compositor knows about its clients.
pub struct Clients {
    display: DisplayHandle,
    compositor: CompositorState,
    xdg_shell: XdgShellState,
    /// Every open window; the last one is on top.
    windows: Vec<ToplevelSurface>,
    shm: ShmState,
    /// Buffer sharing with the GPU. The renderer decides which formats it offers.
    pub dmabuf: DmabufState,
    /// Buffers that apps offered and the renderer hasn't checked yet.
    pub unchecked_buffers: Vec<(Dmabuf, ImportNotifier)>,
    /// The panel, as clients see it.
    pub output: Output,
    /// When the next frame is due.
    pub frames: Frames,
    seats: SeatState<Self>,
    /// Passes touches on to the apps.
    touch: TouchHandle<Self>,
    fingers: Fingers,
    /// When the last touch happened, in milliseconds on the touchscreen's clock.
    touch_time: u32,
    /// True while the home screen covers the apps, which stay open behind it.
    home: bool,
    /// True while the passphrase prompt covers the apps (T19).
    covered: bool,
    app_uid: u32,
    /// Every connection holds a copy, so the count shows how many are open.
    connections: Arc<()>,
}

/// What the compositor stores with each connection.
struct Connection {
    compositor: CompositorClientState,
    _counted: Arc<()>,
}

impl ClientData for Connection {}

impl Clients {
    /// Sets up the protocols that every client is offered. None is privileged (T11).
    ///
    /// # Arguments
    ///
    /// * `display` - The Wayland display to offer them on.
    /// * `panel` - The panel to announce.
    /// * `app_uid` - The only user whose programs may connect.
    pub fn new(display: &DisplayHandle, panel: Panel, app_uid: u32) -> Self {
        let properties = PhysicalProperties {
            size: panel.millimetres,
            subpixel: Subpixel::Unknown,
            make: "Google".into(),
            model: "Pixel 3a".into(),
        };
        let mode = Mode {
            size: panel.pixels,
            refresh: panel.refresh,
        };
        let output = Output::new("panel".into(), properties);
        output.set_preferred(mode);
        output.change_current_state(Some(mode), None, Some(Scale::Integer(SCALE)), Some((0, 0).into()));
        output.create_global::<Self>(display);

        let mut seats = SeatState::new();
        let touch = seats.new_wl_seat(display, "seat0").add_touch();

        let mut frames = Frames::default();
        // The first frame replaces the kernel's text console.
        frames.request();

        Self {
            display: display.clone(),
            compositor: CompositorState::new::<Self>(display),
            xdg_shell: XdgShellState::new::<Self>(display),
            windows: Vec::new(),
            shm: ShmState::new::<Self>(display, []),
            dmabuf: DmabufState::new(),
            unchecked_buffers: Vec::new(),
            output,
            frames,
            seats,
            touch,
            fingers: Fingers::default(),
            touch_time: 0,
            home: false,
            covered: false,
            app_uid,
            connections: Arc::new(()),
        }
    }

    /// Takes a new connection if it comes from the app user, and closes it otherwise.
    ///
    /// # Arguments
    ///
    /// * `stream` - The connection, straight from the socket.
    ///
    /// # Errors
    ///
    /// Says why the connection was closed. That's never a reason to stop.
    pub fn connect(&mut self, stream: UnixStream) -> io::Result<()> {
        if Arc::strong_count(&self.connections) > MAX_CLIENTS {
            return Err(io::Error::other(format!("already {MAX_CLIENTS} connections")));
        }

        let connection = Connection {
            compositor: CompositorClientState::default(),
            _counted: self.connections.clone(),
        };
        let client = self.display.insert_client(stream, Arc::new(connection))?;
        let peer = client.get_credentials(&self.display).map_err(io::Error::other)?;

        // Nothing the client sent has been read yet, so it can't have done anything.
        if peer.uid != self.app_uid {
            let handle = self.display.backend_handle();
            handle.kill_client(client.id(), DisconnectReason::ConnectionClosed);
            return Err(io::Error::other(format!(
                "process {} runs as user {}",
                peer.pid, peer.uid
            )));
        }

        Ok(())
    }

    /// Sends every waiting message to the clients.
    ///
    /// # Errors
    ///
    /// If the display itself failed, not if one client is gone.
    pub fn flush(&mut self) -> io::Result<()> {
        self.display.flush_clients()
    }

    /// Finds the window to show: the top one covers all others.
    ///
    /// # Returns
    ///
    /// The window's surface, or nothing when the home screen is shown.
    pub fn visible_window(&self) -> Option<&WlSurface> {
        if self.home || self.covered {
            return None;
        }

        self.windows.last().map(ToplevelSurface::wl_surface)
    }

    /// Brings an app to the front, if it has a window. One that is just starting has
    /// none yet, and gets to the front when it opens one.
    ///
    /// # Arguments
    ///
    /// * `pid` - The app's process, as the launcher knows it.
    pub fn show_app(&mut self, pid: i32) {
        let owner = |window: &ToplevelSurface| {
            let client = window.wl_surface().client()?;
            Some(client.get_credentials(&self.display).ok()?.pid)
        };
        let found = self.windows.iter().rposition(|window| owner(window) == Some(pid));

        if let Some(index) = found {
            let window = self.windows.remove(index);
            self.windows.push(window);
            self.home = false;
            self.frames.request();
        }
    }

    /// Records that a frame reached the panel and tells the visible app to draw its next one.
    ///
    /// # Arguments
    ///
    /// * `time` - When that happened, on a clock that only moves forward.
    pub fn frame_shown(&mut self, time: Duration) {
        self.frames.finished();

        if let Some(surface) = self.visible_window() {
            send_frames_surface_tree(surface, &self.output, time, None, |_, _| Some(self.output.clone()));
        }
    }

    /// Covers all apps with the passphrase prompt, or uncovers them. While they are
    /// covered they aren't drawn and get no touches, and the swipe home does nothing.
    ///
    /// # Arguments
    ///
    /// * `covered` - Whether the prompt is open.
    pub fn cover(&mut self, covered: bool) {
        if covered && !self.covered {
            self.release_fingers();
        }

        self.covered = covered;
        self.frames.request();
    }

    /// Handles a touch: passes it to the visible app, or goes home on a swipe from the bottom edge.
    ///
    /// # Arguments
    ///
    /// * `touch` - What a finger did.
    pub fn touched(&mut self, touch: Touch) {
        let handle = self.touch.clone();

        if let Touch::Down { time, .. } | Touch::Moved { time, .. } | Touch::Up { time, .. } = touch {
            self.touch_time = time;
        }

        if self.covered {
            return;
        }

        match touch {
            Touch::Down { slot, at, time } => {
                if self.fingers.down(slot, at, self.screen_size().h) {
                    let event = DownEvent {
                        slot,
                        location: at,
                        serial: SERIAL_COUNTER.next_serial(),
                        time,
                    };
                    handle.down(self, self.surface_at(at), &event);
                }
            }
            Touch::Moved { slot, at, time } => match self.fingers.moved(slot, at) {
                Movement::App => handle.motion(
                    self,
                    None,
                    &MotionEvent {
                        slot,
                        location: at,
                        time,
                    },
                ),
                Movement::Home => self.go_home(),
                Movement::Ignored => {}
            },
            Touch::Up { slot, time } => {
                if self.fingers.up(slot) {
                    let serial = SERIAL_COUNTER.next_serial();
                    handle.up(self, &UpEvent { slot, serial, time });
                }
            }
            Touch::Frame => handle.frame(self),
            Touch::Cancelled => self.release_fingers(),
        }
    }

    /// Takes all fingers away from the app, so that it doesn't act on them.
    pub fn release_fingers(&mut self) {
        let handle = self.touch.clone();
        let time = self.touch_time;

        // smithay 0.7.1 only cancels fingers that have had an event since the last
        // frame, and keeps the others. So give each one an event: a move to where it is.
        for (slot, location) in self.fingers.clear() {
            handle.motion(self, None, &MotionEvent { slot, location, time });
        }

        handle.cancel(self);
    }

    /// Shows the home screen. The apps stay open.
    fn go_home(&mut self) {
        self.release_fingers();
        self.home = true;
        self.frames.request();
    }

    /// Finds what a finger touches.
    ///
    /// # Arguments
    ///
    /// * `at` - Where the finger is.
    ///
    /// # Returns
    ///
    /// The part of the visible window that takes touches there, and its top left corner.
    fn surface_at(&self, at: Point<f64, Logical>) -> Option<(WlSurface, Point<f64, Logical>)> {
        let window = self.visible_window()?;
        let (surface, corner) = under_from_surface_tree(window, at, (0, 0), WindowSurfaceType::ALL)?;
        Some((surface, corner.to_f64()))
    }

    /// Computes how large the screen, and so every window, is.
    ///
    /// # Returns
    ///
    /// The panel's size in layout units.
    pub fn screen_size(&self) -> Size<i32, Logical> {
        let pixels = self.output.current_mode().map(|mode| mode.size).unwrap_or_default();
        Size::from((pixels.w / SCALE, pixels.h / SCALE))
    }
}

impl CompositorHandler for Clients {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        let connection = client.get_data::<Connection>();
        &connection
            .expect("connect() is the only way in and always stores one")
            .compositor
    }

    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);
        self.frames.request();
    }
}

impl XdgShellHandler for Clients {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell
    }

    fn new_toplevel(&mut self, window: ToplevelSurface) {
        let size = self.screen_size();
        window.with_pending_state(|state| {
            state.size = Some(size);
            state.states.set(xdg_toplevel::State::Activated);
            state.states.set(xdg_toplevel::State::Fullscreen);
        });
        window.send_configure();
        self.output.enter(window.wl_surface());
        self.windows.push(window);
        self.home = false;
    }

    fn toplevel_destroyed(&mut self, window: ToplevelSurface) {
        self.windows.retain(|other| *other != window);
        self.frames.request();
    }

    fn new_popup(&mut self, popup: PopupSurface, _positioner: PositionerState) {
        // Not supported yet (no M2 app needs one). Closing it keeps the app from waiting for it.
        popup.send_popup_done();
    }

    fn grab(&mut self, _popup: PopupSurface, _seat: WlSeat, _serial: Serial) {}

    fn reposition_request(&mut self, _popup: PopupSurface, _positioner: PositionerState, _token: u32) {}
}

impl SeatHandler for Clients {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seats
    }

    fn focus_changed(&mut self, _seat: &Seat<Self>, _focused: Option<&WlSurface>) {}
}

impl DmabufHandler for Clients {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.dmabuf
    }

    fn dmabuf_imported(&mut self, _global: &DmabufGlobal, buffer: Dmabuf, notifier: ImportNotifier) {
        self.unchecked_buffers.push((buffer, notifier));
    }
}

impl ShmHandler for Clients {
    fn shm_state(&self) -> &ShmState {
        &self.shm
    }
}

impl BufferHandler for Clients {
    fn buffer_destroyed(&mut self, _buffer: &WlBuffer) {}
}

impl OutputHandler for Clients {}

delegate_compositor!(Clients);
delegate_dmabuf!(Clients);
delegate_output!(Clients);
delegate_seat!(Clients);
delegate_shm!(Clients);
delegate_xdg_shell!(Clients);

#[cfg(test)]
mod tests;
