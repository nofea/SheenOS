//! The touchscreen and the buttons, read through libinput. eudev reports the devices
//! and has given them to the compositor's group (decision 27).

use std::error::Error;
use std::fs::OpenOptions;
use std::os::fd::OwnedFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use smithay::backend::input::{
    AbsolutePositionEvent, Event, InputEvent, KeyState, KeyboardKeyEvent, TouchEvent, TouchSlot,
};
use smithay::backend::libinput::LibinputInputBackend;
use smithay::reexports::input::event::{DeviceEvent, EventTrait};
use smithay::reexports::input::{Device, DeviceCapability, Event as DeviceInput, Libinput, LibinputInterface};
use smithay::utils::{Logical, Point, Size};

/// udev's name for the one group of input devices there is.
const SEAT: &str = "seat0";

/// smithay counts keys as X11 does: the kernel's number plus this.
const X11_OFFSET: u32 = 8;

/// The phone's buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Power,
    VolumeUp,
    VolumeDown,
}

/// What a finger did. Positions are in layout units, times in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Touch {
    Down {
        slot: TouchSlot,
        at: Point<f64, Logical>,
        time: u32,
    },
    Moved {
        slot: TouchSlot,
        at: Point<f64, Logical>,
        time: u32,
    },
    Up {
        slot: TouchSlot,
        time: u32,
    },
    /// The events since the last one of these happened together.
    Frame,
    /// The touchscreen gave up on all fingers.
    Cancelled,
}

/// Something the user did.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Input {
    /// A button went down.
    Pressed(Key),
    Touched(Touch),
}

/// Opens input devices for libinput.
struct Devices;

impl LibinputInterface for Devices {
    fn open_restricted(&mut self, path: &Path, flags: i32) -> Result<OwnedFd, i32> {
        // The access mode comes from read() and write(); custom_flags() ignores it.
        let access = flags & nix::libc::O_ACCMODE;

        OpenOptions::new()
            .read(access != nix::libc::O_WRONLY)
            .write(access != nix::libc::O_RDONLY)
            .custom_flags(flags)
            .open(path)
            .map(OwnedFd::from)
            .map_err(|error| {
                eprintln!("sheen-compositor: can't open {}: {error}", path.display());
                error.raw_os_error().unwrap_or(nix::libc::EIO)
            })
    }

    fn close_restricted(&mut self, fd: OwnedFd) {
        drop(fd);
    }
}

/// Starts listening to every input device, including ones that appear later, and
/// logs the ones that are there.
///
/// # Returns
///
/// The event source, and whether there is a touchscreen. A missing device is not an
/// error: the screen still works without it.
///
/// # Errors
///
/// If udev can't be asked for the devices.
pub fn listen() -> Result<(LibinputInputBackend, bool), Box<dyn Error>> {
    let mut context = Libinput::new_with_udev(Devices);
    context
        .udev_assign_seat(SEAT)
        .map_err(|()| "can't look for input devices")?;

    // libinput has these waiting already, but the event loop would only fetch them
    // with the first touch or key press.
    let mut has_touchscreen = false;

    for event in &mut context {
        if let DeviceInput::Device(DeviceEvent::Added(added)) = event {
            has_touchscreen |= announce(&added.device());
        }
    }

    Ok((LibinputInputBackend::new(context), has_touchscreen))
}

/// Logs an input device.
///
/// # Arguments
///
/// * `device` - The device that was found.
///
/// # Returns
///
/// True if it is a touchscreen.
pub fn announce(device: &Device) -> bool {
    eprintln!("sheen-compositor: found input device {}", device.name());
    device.has_capability(DeviceCapability::Touch)
}

/// Translates an event from libinput.
///
/// # Arguments
///
/// * `event` - The event.
/// * `screen` - Size of the screen in layout units.
///
/// # Returns
///
/// What the user did, or nothing for events that SheenOS doesn't use, such as a
/// button that is released.
pub fn translate(event: InputEvent<LibinputInputBackend>, screen: Size<i32, Logical>) -> Option<Input> {
    let touch = match event {
        InputEvent::Keyboard { event } if event.state() == KeyState::Pressed => {
            return key(event.key_code().raw().checked_sub(X11_OFFSET)?).map(Input::Pressed);
        }
        InputEvent::TouchDown { event } => Touch::Down {
            slot: event.slot(),
            at: event.position_transformed(screen),
            time: event.time_msec(),
        },
        InputEvent::TouchMotion { event } => Touch::Moved {
            slot: event.slot(),
            at: event.position_transformed(screen),
            time: event.time_msec(),
        },
        InputEvent::TouchUp { event } => Touch::Up {
            slot: event.slot(),
            time: event.time_msec(),
        },
        InputEvent::TouchFrame { .. } => Touch::Frame,
        InputEvent::TouchCancel { .. } => Touch::Cancelled,
        _ => return None,
    };

    Some(Input::Touched(touch))
}

/// Finds the button for a key code.
///
/// # Arguments
///
/// * `code` - The kernel's number, from `linux/input-event-codes.h`.
///
/// # Returns
///
/// The button, or nothing for any other key.
fn key(code: u32) -> Option<Key> {
    match code {
        114 => Some(Key::VolumeDown),
        115 => Some(Key::VolumeUp),
        116 => Some(Key::Power),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The codes that the phone's three buttons send, read on the phone.
    #[test]
    fn fr21_buttons_are_recognised() {
        assert_eq!(key(116), Some(Key::Power));
        assert_eq!(key(115), Some(Key::VolumeUp));
        assert_eq!(key(114), Some(Key::VolumeDown));
        assert_eq!(key(30), None);
    }
}
