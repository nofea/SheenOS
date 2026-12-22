//! Runs [`Clients`] with a real Wayland client over a socket pair.

use smithay::reexports::wayland_server::Display;
use wayland_client::protocol::{wl_compositor, wl_output, wl_registry, wl_surface};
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
        self.exchange();
        window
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
