//! Runs [`Clients`] with a real Wayland client over a socket pair.

use std::fs::File;
use std::os::fd::AsFd;

use nix::sys::memfd::{memfd_create, MFdFlags};
use smithay::reexports::wayland_server::Display;
use wayland_client::protocol::{
    wl_buffer, wl_compositor, wl_output, wl_registry, wl_seat, wl_shm, wl_shm_pool, wl_surface, wl_touch,
};
use wayland_client::{delegate_noop, Connection as Link, Dispatch, EventQueue, QueueHandle};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

use super::*;

/// Everything the client was told.
#[derive(Default)]
struct App {
    globals: Vec<(u32, String)>,
    mode: Option<(i32, i32)>,
    scale: Option<i32>,
    window_size: Option<(i32, i32)>,
    states: Vec<u8>,
    /// What the client was told about fingers, as text.
    touches: Vec<String>,
    /// The surface of the window that was opened last.
    surface: Option<wl_surface::WlSurface>,
}

impl Dispatch<wl_registry::WlRegistry, ()> for App {
    fn event(
        app: &mut Self,
        _: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Link,
        _: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global { name, interface, .. } = event {
            app.globals.push((name, interface));
        }
    }
}

impl Dispatch<wl_output::WlOutput, ()> for App {
    fn event(
        app: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Link,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_output::Event::Mode { width, height, .. } => app.mode = Some((width, height)),
            wl_output::Event::Scale { factor } => app.scale = Some(factor),
            _ => {}
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for App {
    fn event(
        app: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Link,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_toplevel::Event::Configure { width, height, states } = event {
            app.window_size = Some((width, height));
            app.states = states;
        }
    }
}

impl Dispatch<wl_touch::WlTouch, ()> for App {
    fn event(app: &mut Self, _: &wl_touch::WlTouch, event: wl_touch::Event, _: &(), _: &Link, _: &QueueHandle<Self>) {
        match event {
            wl_touch::Event::Down { id, x, y, .. } => app.touches.push(format!("down {id} {x} {y}")),
            wl_touch::Event::Motion { id, x, y, .. } => app.touches.push(format!("move {id} {x} {y}")),
            wl_touch::Event::Up { id, .. } => app.touches.push(format!("up {id}")),
            wl_touch::Event::Cancel => app.touches.push("cancel".into()),
            _ => {}
        }
    }
}

delegate_noop!(App: ignore wl_seat::WlSeat);
delegate_noop!(App: ignore wl_shm::WlShm);
delegate_noop!(App: ignore wl_shm_pool::WlShmPool);
delegate_noop!(App: ignore wl_buffer::WlBuffer);
delegate_noop!(App: ignore wl_compositor::WlCompositor);
delegate_noop!(App: ignore wl_surface::WlSurface);
delegate_noop!(App: ignore xdg_wm_base::XdgWmBase);
delegate_noop!(App: ignore xdg_surface::XdgSurface);

/// The compositor's Wayland side with one client.
struct Pair {
    display: Display<Clients>,
    clients: Clients,
    queue: EventQueue<App>,
    link: Link,
    app: App,
}

impl Pair {
    /// Connects a client that runs as this test's user.
    ///
    /// # Arguments
    ///
    /// * `app_uid` - The user the compositor accepts.
    ///
    /// # Returns
    ///
    /// Both ends, and the answer to the connection.
    fn connect(app_uid: u32) -> (Self, io::Result<()>) {
        let display: Display<Clients> = Display::new().unwrap();
        let mut clients = Clients::new(&display.handle(), sargo_panel(), app_uid);
        let (ours, theirs) = UnixStream::pair().unwrap();
        let answer = clients.connect(ours);
        let link = Link::from_socket(theirs).unwrap();
        let queue = link.new_event_queue();
        link.display().get_registry(&queue.handle(), ());

        (
            Self {
                display,
                clients,
                queue,
                link,
                app: App::default(),
            },
            answer,
        )
    }

    /// Passes everything that is waiting between the two, both ways.
    fn exchange(&mut self) {
        let _ = self.queue.flush();
        self.display.dispatch_clients(&mut self.clients).unwrap();
        self.clients.flush().unwrap();

        if let Some(guard) = self.queue.prepare_read() {
            let _ = guard.read();
        }

        let _ = self.queue.dispatch_pending(&mut self.app);
    }

    /// Binds an interface that the compositor offered.
    ///
    /// # Arguments
    ///
    /// * `version` - The version to use.
    ///
    /// # Returns
    ///
    /// The client's object for it.
    fn bind<I>(&self, version: u32) -> I
    where
        I: wayland_client::Proxy + 'static,
        App: Dispatch<I, ()>,
    {
        let global = self.app.globals.iter().find(|(_, name)| name == I::interface().name);
        let registry = self.link.display().get_registry(&self.queue.handle(), ());
        registry.bind(global.unwrap().0, version, &self.queue.handle(), ())
    }

    /// Opens a window, as any app does.
    ///
    /// # Returns
    ///
    /// The window.
    fn open_window(&mut self) -> xdg_toplevel::XdgToplevel {
        let queue = self.queue.handle();
        let surface = self.bind::<wl_compositor::WlCompositor>(4).create_surface(&queue, ());
        let shell = self.bind::<xdg_wm_base::XdgWmBase>(3);
        let window = shell.get_xdg_surface(&surface, &queue, ()).get_toplevel(&queue, ());
        surface.commit();
        self.app.surface = Some(surface);
        self.exchange();
        window
    }

    /// Opens a window that has a picture, because only such a window can be touched.
    ///
    /// # Returns
    ///
    /// The objects that keep the window open and touches arriving.
    fn open_touchable_window(&mut self) -> (xdg_toplevel::XdgToplevel, wl_touch::WlTouch) {
        let queue = self.queue.handle();
        let seat = self.bind::<wl_seat::WlSeat>(7);
        self.exchange();
        let touch = seat.get_touch(&queue, ());
        let window = self.open_window();

        let picture = tempfile();
        picture.set_len(360 * 740 * 4).unwrap();
        let pool = self
            .bind::<wl_shm::WlShm>(1)
            .create_pool(picture.as_fd(), 360 * 740 * 4, &queue, ());
        let buffer = pool.create_buffer(0, 360, 740, 360 * 4, wl_shm::Format::Xrgb8888, &queue, ());
        let surface = self.app.surface.as_ref().unwrap();
        surface.attach(Some(&buffer), 0, 0);
        surface.commit();
        self.exchange();
        (window, touch)
    }

    /// Sends touches to the compositor and lets the client answer.
    ///
    /// # Arguments
    ///
    /// * `touches` - What the fingers do, one event per frame.
    ///
    /// # Returns
    ///
    /// What the client was told since the last call.
    fn touch(&mut self, touches: &[Touch]) -> Vec<String> {
        for touch in touches {
            self.clients.touched(*touch);
            self.clients.touched(Touch::Frame);
        }

        self.exchange();
        std::mem::take(&mut self.app.touches)
    }
}

/// The Pixel 3a's panel.
///
/// # Returns
///
/// The values seen on the phone.
fn sargo_panel() -> Panel {
    Panel {
        pixels: (1080, 2220).into(),
        millimetres: (62, 128).into(),
        refresh: 60_000,
    }
}

/// Makes a file in memory, for a picture shared with the compositor.
///
/// # Returns
///
/// The empty file.
fn tempfile() -> File {
    memfd_create(c"picture", MFdFlags::empty()).unwrap().into()
}

/// Puts a finger on the screen.
///
/// # Arguments
///
/// * `id` - Which finger.
/// * `x`, `y` - Where, in layout units.
///
/// # Returns
///
/// The event.
fn down(id: u32, x: f64, y: f64) -> Touch {
    Touch::Down {
        slot: Some(id).into(),
        at: (x, y).into(),
        time: 1,
    }
}

/// Moves a finger.
///
/// # Arguments
///
/// * `id` - Which finger.
/// * `x`, `y` - Where to, in layout units.
///
/// # Returns
///
/// The event.
fn moved(id: u32, x: f64, y: f64) -> Touch {
    Touch::Moved {
        slot: Some(id).into(),
        at: (x, y).into(),
        time: 2,
    }
}

/// Lifts a finger.
///
/// # Arguments
///
/// * `id` - Which finger.
///
/// # Returns
///
/// The event.
fn up(id: u32) -> Touch {
    Touch::Up {
        slot: Some(id).into(),
        time: 3,
    }
}

/// The user running the test, which is also the client's.
///
/// # Returns
///
/// The numeric user ID.
fn own_uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

/// Apps get these protocols and no others: nothing that reads the screen, sends input or covers other apps.
#[test]
fn t11_clients_are_offered_no_privileged_protocol() {
    let (mut pair, answer) = Pair::connect(own_uid());
    answer.unwrap();
    pair.exchange();

    let mut offered: Vec<&str> = pair.app.globals.iter().map(|(_, name)| name.as_str()).collect();
    offered.sort_unstable();
    assert_eq!(
        offered,
        [
            "wl_compositor",
            "wl_output",
            "wl_seat",
            "wl_shm",
            "wl_subcompositor",
            "xdg_wm_base"
        ]
    );
}

/// A program of any other user is cut off before it learns anything.
#[test]
fn t11_other_users_are_refused() {
    let (mut pair, answer) = Pair::connect(own_uid() + 1);
    assert!(answer.is_err());
    pair.exchange();
    assert!(pair.app.globals.is_empty());
}

/// Connections beyond the limit are refused, and closing one makes room.
#[test]
fn t11_connections_are_limited() {
    let (mut pair, answer) = Pair::connect(own_uid());
    answer.unwrap();

    let mut others = Vec::new();

    for _ in 1..MAX_CLIENTS {
        let (ours, theirs) = UnixStream::pair().unwrap();
        pair.clients.connect(ours).unwrap();
        others.push(theirs);
    }

    assert!(pair.clients.connect(UnixStream::pair().unwrap().0).is_err());

    others.pop();
    pair.exchange();
    let (ours, _theirs) = UnixStream::pair().unwrap();
    pair.clients.connect(ours).unwrap();
}

/// The panel is announced with every pixel, and a window covers all of it.
#[test]
fn fr20_a_window_fills_the_panel() {
    let (mut pair, answer) = Pair::connect(own_uid());
    answer.unwrap();
    pair.exchange();
    let _output = pair.bind::<wl_output::WlOutput>(4);
    let _window = pair.open_window();

    assert_eq!(pair.app.mode, Some((1080, 2220)));
    assert_eq!(pair.app.scale, Some(3));
    assert_eq!(pair.app.window_size, Some((360, 740)));
    assert!(pair.clients.visible_window().is_some());
}

/// The newest window is on top, and closing it brings back the one below.
#[test]
fn fr20_the_newest_window_is_visible() {
    let (mut pair, answer) = Pair::connect(own_uid());
    answer.unwrap();
    pair.exchange();

    let _first = pair.open_window();
    let below = pair.clients.visible_window().cloned();
    let second = pair.open_window();
    assert_ne!(pair.clients.visible_window().cloned(), below);

    second.destroy();
    pair.exchange();
    assert_eq!(pair.clients.visible_window().cloned(), below);
}

/// The app learns where each finger is, with a new number for each one.
#[test]
fn fr21_touches_reach_the_visible_window() {
    let (mut pair, answer) = Pair::connect(own_uid());
    answer.unwrap();
    pair.exchange();
    let _window = pair.open_touchable_window();

    let told = pair.touch(&[
        down(0, 10.0, 20.0),
        down(1, 350.0, 700.0),
        moved(0, 15.0, 25.0),
        up(1),
        up(0),
    ]);
    assert_eq!(told, ["down 0 10 20", "down 1 350 700", "move 0 15 25", "up 1", "up 0"]);
}

/// A swipe from the bottom edge shows the home screen. The app never sees that
/// finger, loses the others, even ones that rest, and gets no touches afterwards.
#[test]
fn fr22_the_swipe_home_takes_the_touches_away() {
    let (mut pair, answer) = Pair::connect(own_uid());
    answer.unwrap();
    pair.exchange();
    let _window = pair.open_touchable_window();

    assert_eq!(pair.touch(&[down(0, 10.0, 20.0)]), ["down 0 10 20"]);
    let told = pair.touch(&[down(1, 180.0, 735.0), moved(1, 180.0, 600.0)]);
    assert_eq!(told, ["move 0 10 20", "cancel"]);
    assert!(pair.clients.visible_window().is_none());

    let told = pair.touch(&[moved(0, 30.0, 30.0), up(0), up(1), down(0, 50.0, 50.0), up(0)]);
    assert!(told.is_empty(), "{told:?}");
}

/// An app that opens a window leaves the home screen.
#[test]
fn fr22_a_new_window_covers_the_home_screen() {
    let (mut pair, answer) = Pair::connect(own_uid());
    answer.unwrap();
    pair.exchange();
    let _first = pair.open_window();
    pair.touch(&[down(0, 180.0, 735.0), moved(0, 180.0, 600.0)]);
    assert!(pair.clients.visible_window().is_none());

    let _second = pair.open_window();
    assert!(pair.clients.visible_window().is_some());
}

/// Tapping an app that is open already shows its window again, and only its own.
#[test]
fn fr22_an_open_app_returns_from_behind_the_home_screen() {
    let (mut pair, answer) = Pair::connect(own_uid());
    answer.unwrap();
    pair.exchange();
    let _window = pair.open_window();
    pair.touch(&[down(0, 180.0, 735.0), moved(0, 180.0, 600.0)]);
    let pid = std::process::id() as i32;

    pair.clients.show_app(pid + 1);
    assert!(pair.clients.visible_window().is_none());
    pair.clients.show_app(pid);
    assert!(pair.clients.visible_window().is_some());
}

/// While the passphrase prompt is open, no app is drawn or gets a touch, not even one
/// that opens a window then. The swipe home does nothing.
#[test]
fn t19_a_covered_app_gets_no_input() {
    let (mut pair, answer) = Pair::connect(own_uid());
    answer.unwrap();
    pair.exchange();
    let _window = pair.open_touchable_window();
    assert_eq!(pair.touch(&[down(0, 10.0, 20.0)]), ["down 0 10 20"]);

    pair.clients.cover(true);
    let told = pair.touch(&[moved(0, 30.0, 30.0), up(0), down(1, 50.0, 50.0)]);
    assert_eq!(told, ["move 0 10 20", "cancel"]);
    assert!(pair.clients.visible_window().is_none());

    let _second = pair.open_window();
    assert!(pair.clients.visible_window().is_none());
    let told = pair.touch(&[
        moved(1, 60.0, 60.0),
        up(1),
        down(0, 180.0, 735.0),
        moved(0, 180.0, 600.0),
    ]);
    assert!(told.is_empty(), "{told:?}");

    // The newest window shows again, not the home screen.
    pair.clients.cover(false);
    assert!(pair.clients.visible_window().is_some());
}

/// Fingers that rest when the screen is turned off don't act on the app later.
#[test]
fn fr21_released_fingers_are_cancelled() {
    let (mut pair, answer) = Pair::connect(own_uid());
    answer.unwrap();
    pair.exchange();
    let _window = pair.open_touchable_window();

    pair.touch(&[down(0, 10.0, 20.0)]);
    pair.clients.release_fingers();
    assert_eq!(pair.touch(&[up(0)]), ["move 0 10 20", "cancel"]);
    assert_eq!(pair.touch(&[down(0, 1.0, 2.0)]), ["down 0 1 2"]);
}
