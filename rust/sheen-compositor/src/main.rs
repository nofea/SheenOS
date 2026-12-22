//! SheenOS Wayland compositor and shell (decisions 6, 25 and 32).
//!
//! Started by the supervisor as the `compositor` user. Apps connect to `wayland-0`
//! in `XDG_RUNTIME_DIR`. Any failure of the display ends the program with a message
//! that names the cause; the supervisor starts it again.

mod clients;
mod frames;
mod log;
mod screen;

use std::error::Error;
use std::fs::{set_permissions, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use nix::unistd::User;
use smithay::backend::drm::DrmEvent;
use smithay::reexports::calloop::generic::Generic;
use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay::reexports::calloop::{EventLoop, Interest, LoopHandle, Mode, PostAction};
use smithay::reexports::wayland_server::Display;
use smithay::wayland::socket::ListeningSocketSource;

use crate::clients::Clients;
use crate::log::StderrLog;
use crate::screen::{Card, Screen};

/// The phone has one display device, which also owns the GPU.
const CARD: &str = "/dev/dri/card0";

/// Name of the socket in the runtime directory.
const SOCKET: &str = "wayland-0";

/// The account that apps run as (decision 29).
const APP_USER: &str = "app";

/// How long an app waits for its next frame when it changed nothing: about one at 60 Hz.
const UNCHANGED_FRAME: Duration = Duration::from_millis(16);

/// What the event loop works on.
struct Compositor {
    clients: Clients,
    screen: Screen,
    events: LoopHandle<'static, Compositor>,
    started: Instant,
    /// Set when the display failed; ends the event loop.
    failure: Option<Box<dyn Error>>,
}

/// Entry point.
///
/// # Returns
///
/// Never success: a compositor only ends when something went wrong.
fn main() -> ExitCode {
    if let Err(error) = tracing::subscriber::set_global_default(StderrLog) {
        eprintln!("sheen-compositor: no messages from smithay: {error}");
    }

    match run() {
        Ok(()) => eprintln!("sheen-compositor: stopped"),
        Err(error) => eprintln!("sheen-compositor: {error}"),
    }

    ExitCode::FAILURE
}

/// Sets everything up, then serves clients until the display fails.
///
/// # Errors
///
/// Whatever went wrong, with the part it went wrong in.
fn run() -> Result<(), Box<dyn Error>> {
    let app = User::from_name(APP_USER)?.ok_or("the app user doesn't exist")?;
    let (card, card_events) = Card::open(Path::new(CARD))?;

    let display: Display<Clients> = Display::new()?;
    let handle = display.handle();
    let mut clients = Clients::new(&handle, card.panel, app.uid.as_raw());
    let screen = card.into_screen(&mut clients, &handle)?;

    let mut event_loop: EventLoop<'static, Compositor> = EventLoop::try_new()?;
    let events = event_loop.handle();

    events.insert_source(card_events, |event, _, compositor| match event {
        DrmEvent::VBlank(_) => compositor.frame_shown(),
        DrmEvent::Error(error) => compositor.failure = Some(error.into()),
    })?;

    events.insert_source(
        Generic::new(display, Interest::READ, Mode::Level),
        |_, display, compositor| {
            // SAFETY: the display stays in its event source, so it isn't dropped here.
            unsafe { display.get_mut() }.dispatch_clients(&mut compositor.clients)?;
            Ok(PostAction::Continue)
        },
    )?;

    events.insert_source(open_socket()?, |stream, _, compositor| {
        if let Err(error) = compositor.clients.connect(stream) {
            eprintln!("sheen-compositor: refused a connection: {error}");
        }
    })?;

    let mut compositor = Compositor {
        clients,
        screen,
        events,
        started: Instant::now(),
        failure: None,
    };

    loop {
        compositor.draw_if_needed()?;
        // A client that can't be written to is dropped by the library.
        let _ = compositor.clients.flush();
        event_loop.dispatch(None, &mut compositor)?;

        if let Some(error) = compositor.failure.take() {
            return Err(error);
        }
    }
}

/// Creates the socket that apps connect to.
///
/// # Errors
///
/// If the runtime directory is missing or not writable.
fn open_socket() -> Result<ListeningSocketSource, Box<dyn Error>> {
    let directory = std::env::var_os("XDG_RUNTIME_DIR").ok_or("XDG_RUNTIME_DIR is not set")?;
    let socket =
        ListeningSocketSource::with_name(SOCKET).map_err(|error| format!("can't create the app socket: {error}"))?;

    // Connecting takes write permission. The directory gave the socket the app group.
    set_permissions(Path::new(&directory).join(SOCKET), Permissions::from_mode(0o660))?;
    Ok(socket)
}

impl Compositor {
    /// Draws a frame if something changed and the panel is ready for one.
    ///
    /// # Errors
    ///
    /// If the GPU, the panel or the event loop failed.
    fn draw_if_needed(&mut self) -> Result<(), Box<dyn Error>> {
        self.screen.check_buffers(&mut self.clients);

        if !self.clients.frames.start() {
            return Ok(());
        }

        if !self.screen.draw(self.clients.visible_window())? {
            // The panel reports nothing for an unchanged picture. The app still needs its
            // answer, but not at once, or it would redraw without a pause.
            let timer = Timer::from_duration(UNCHANGED_FRAME);
            self.events.insert_source(timer, |_, _, compositor: &mut Compositor| {
                compositor.clients.frame_shown(compositor.started.elapsed());
                TimeoutAction::Drop
            })?;
        }

        Ok(())
    }

    /// Handles the panel's report that it shows the last frame.
    fn frame_shown(&mut self) {
        if let Err(error) = self.screen.frame_shown() {
            self.failure = Some(error);
        }

        self.clients.frame_shown(self.started.elapsed());
    }
}
