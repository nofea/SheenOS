//! SheenOS Wayland compositor and shell (decisions 6, 25 and 32).
//!
//! Started by the supervisor as the `compositor` user. Apps connect to `wayland-0`
//! in `XDG_RUNTIME_DIR`. Any failure of the display ends the program with a message
//! that names the cause; the supervisor starts it again.

mod clients;
mod frames;
mod gestures;
mod grid;
mod input;
mod launcher;
mod log;
mod screen;
mod shell;
mod status;
mod text;
mod volume;

use std::error::Error;
use std::fs::{set_permissions, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use nix::unistd::User;
use smithay::backend::drm::DrmEvent;
use smithay::backend::input::InputEvent;
use smithay::reexports::calloop::generic::Generic;
use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay::reexports::calloop::{EventLoop, Interest, LoopHandle, Mode, PostAction};
use smithay::reexports::wayland_server::Display;
use smithay::wayland::socket::ListeningSocketSource;

use crate::clients::Clients;
use crate::input::{Input, Key, Touch};
use crate::launcher::{Answers, Launcher};
use crate::log::StderrLog;
use crate::screen::{Card, Scene, Screen};
use crate::shell::{Shell, Tap};
use crate::volume::Volume;

/// The phone has one display device, which also owns the GPU.
const CARD: &str = "/dev/dri/card0";

/// Name of the socket in the runtime directory.
const SOCKET: &str = "wayland-0";

/// The account that apps run as (decision 29).
const APP_USER: &str = "app";

/// How long an app waits for its next frame when it changed nothing: about one at 60 Hz.
const UNCHANGED_FRAME: Duration = Duration::from_millis(16);

/// How long the touchscreen may take to appear before the log says that it's missing.
const TOUCHSCREEN_WAIT: Duration = Duration::from_secs(5);

/// How often the status bar looks at the time and the battery.
const STATUS_CHECK: Duration = Duration::from_secs(5);

/// What the event loop works on.
struct Compositor {
    clients: Clients,
    screen: Screen,
    shell: Shell,
    launcher: Launcher,
    volume: Volume,
    /// Set once a touchscreen was found, for the log.
    has_touchscreen: bool,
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
    // First, so that the log names the input devices even when the display fails.
    let (input_events, has_touchscreen) = input::listen()?;
    let (card, card_events) = Card::open(Path::new(CARD))?;

    let display: Display<Clients> = Display::new()?;
    let handle = display.handle();
    let shell = Shell::new(card.panel.pixels.w, shell::installed_apps());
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

    events.insert_source(input_events, |event, _, compositor| {
        if let InputEvent::DeviceAdded { device } = &event {
            compositor.has_touchscreen |= input::announce(device);
        }

        if let Some(input) = input::translate(event, compositor.clients.screen_size()) {
            compositor.handle(input);
        }
    })?;

    events.insert_source(Timer::from_duration(TOUCHSCREEN_WAIT), |_, _, compositor| {
        if !compositor.has_touchscreen {
            eprintln!("sheen-compositor: no touchscreen found; the screen still works");
        }

        TimeoutAction::Drop
    })?;

    events.insert_source(Timer::from_duration(STATUS_CHECK), |_, _, compositor| {
        compositor.refresh_status();
        TimeoutAction::ToDuration(STATUS_CHECK)
    })?;

    let mut compositor = Compositor {
        clients,
        screen,
        shell,
        launcher: Launcher::default(),
        volume: Volume::default(),
        has_touchscreen,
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

        let window = self.clients.visible_window();
        let scene = Scene {
            volume: self.volume.bar(Instant::now(), self.clients.screen_size().w),
            // The home screen shows when no app does.
            home: if window.is_none() {
                self.shell.pictures()
            } else {
                Vec::new()
            },
            window,
        };

        if !self.screen.draw(scene)? {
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

    /// Acts on a button or a touch. While the screen is off, only the power button does anything.
    ///
    /// # Arguments
    ///
    /// * `input` - What the user did.
    fn handle(&mut self, input: Input) {
        match input {
            Input::Pressed(Key::Power) => self.toggle_screen(),
            _ if !self.clients.frames.screen_is_on() => {}
            Input::Pressed(key) => self.change_volume(key == Key::VolumeUp),
            Input::Touched(touch) => self.touched(touch),
        }
    }

    /// Passes a touch to the home screen and the apps.
    ///
    /// # Arguments
    ///
    /// * `touch` - What a finger did.
    fn touched(&mut self, touch: Touch) {
        let at_home = self.clients.visible_window().is_none();

        if let Some(tap) = self.shell.touched(touch, at_home) {
            self.clients.frames.request();

            if let Tap::Opened(id) = tap {
                self.open_app(&id);
            }
        }

        self.clients.touched(touch);
    }

    /// Asks the launcher for an app, which is shown once it answers or opens a window.
    ///
    /// # Arguments
    ///
    /// * `id` - The app's ID.
    fn open_app(&mut self, id: &str) {
        let stream = match self.launcher.open(id) {
            Ok(Some(stream)) => stream,
            Ok(None) => return,
            Err(error) => {
                eprintln!("sheen-compositor: can't reach the launcher: {error}");
                return;
            }
        };

        let mut answers = Answers::new();
        let source = Generic::new(stream, Interest::READ, Mode::Level);
        let listening = self
            .events
            .insert_source(source, move |_, stream, compositor: &mut Compositor| {
                match answers.read(stream) {
                    Ok(pids) => {
                        for pid in pids {
                            compositor.clients.show_app(pid);
                        }

                        Ok(PostAction::Continue)
                    }
                    Err(error) => {
                        eprintln!("sheen-compositor: lost the launcher: {error}");
                        compositor.launcher.disconnected();
                        Ok(PostAction::Remove)
                    }
                }
            });

        if let Err(error) = listening {
            self.failure = Some(error.error.into());
        }
    }

    /// Turns the screen off, or on again with the same picture.
    fn toggle_screen(&mut self) {
        let on = !self.clients.frames.screen_is_on();

        if !on {
            self.clients.release_fingers();
            self.shell.release_finger();

            if let Err(error) = self.screen.turn_off() {
                self.failure = Some(error);
            }
        }

        self.clients.frames.set_screen(on);
        self.refresh_status();
        eprintln!("sheen-compositor: screen {}", if on { "on" } else { "off" });
    }

    /// Updates the status bar, unless the screen is off.
    fn refresh_status(&mut self) {
        if self.clients.frames.screen_is_on() && self.shell.refresh() {
            self.clients.frames.request();
        }
    }

    /// Changes the volume level by one step and shows it for a moment.
    ///
    /// # Arguments
    ///
    /// * `louder` - The direction.
    fn change_volume(&mut self, louder: bool) {
        self.volume.press(louder, Instant::now());
        self.clients.frames.request();

        // Draws again when the bar is due to disappear. After a later press this one
        // changes nothing, because that press has its own.
        let timer = Timer::from_duration(volume::SHOWN_FOR);
        let hidden = self.events.insert_source(timer, |_, _, compositor: &mut Compositor| {
            compositor.clients.frames.request();
            TimeoutAction::Drop
        });

        if let Err(error) = hidden {
            self.failure = Some(error.error.into());
        }
    }

    /// Handles the panel's report that it shows the last frame.
    fn frame_shown(&mut self) {
        if let Err(error) = self.screen.frame_shown() {
            self.failure = Some(error);
        }

        self.clients.frame_shown(self.started.elapsed());
    }
}
