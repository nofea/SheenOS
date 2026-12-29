//! What the shell reads from the system: the time, the battery level, and whether the
//! data is open.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use sheen_data::{State, STATE_PATH};

/// The fuel gauge's level in percent.
const BATTERY: &str = "/sys/class/power_supply/qcom-battery/capacity";

/// Start of 2026, in seconds since 1970. The phone's clock starts in 1970 until it is
/// set, so an earlier time is always wrong.
const EARLIEST: u64 = 1_767_225_600;

/// Tells the time in the phone's time zone.
///
/// # Returns
///
/// Hours and minutes, or `--:--` until the clock has been set.
pub fn time() -> String {
    // A clock before 1970 counts as not set.
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs());
    let hours_and_minutes = Some(seconds)
        .filter(|seconds| *seconds >= EARLIEST)
        .and_then(local_time);
    time_text(hours_and_minutes)
}

/// Reads the battery level.
///
/// # Returns
///
/// The level with a percent sign, or `--%` if the battery doesn't report one.
pub fn battery() -> String {
    battery_text(&fs::read_to_string(BATTERY).unwrap_or_default())
}

/// Reads what the `data` service reports.
///
/// # Returns
///
/// The state, or nothing as long as the service hasn't written one.
pub fn data() -> Option<State> {
    State::parse(&fs::read_to_string(STATE_PATH).ok()?)
}

/// Converts a time to the phone's time zone, `/etc/localtime`.
///
/// # Arguments
///
/// * `seconds` - Seconds since 1970.
///
/// # Returns
///
/// Hours and minutes, or nothing if the time can't be converted.
fn local_time(seconds: u64) -> Option<(i32, i32)> {
    let seconds = nix::libc::time_t::try_from(seconds).ok()?;
    let mut local = std::mem::MaybeUninit::<nix::libc::tm>::uninit();

    // SAFETY: both pointers are valid for the call, and it keeps neither.
    let result = unsafe { nix::libc::localtime_r(&seconds, local.as_mut_ptr()) };

    if result.is_null() {
        return None;
    }

    // SAFETY: localtime_r succeeded, so it has filled the struct.
    let local = unsafe { local.assume_init() };
    Some((local.tm_hour, local.tm_min))
}

/// Writes the time for the status bar.
///
/// # Arguments
///
/// * `time` - Hours and minutes, if they are known.
///
/// # Returns
///
/// The time on a 24-hour clock.
fn time_text(time: Option<(i32, i32)>) -> String {
    match time {
        Some((hours, minutes)) => format!("{hours:02}:{minutes:02}"),
        None => "--:--".into(),
    }
}

/// Writes the battery level for the status bar.
///
/// # Arguments
///
/// * `contents` - What the kernel's `capacity` file says.
///
/// # Returns
///
/// The level, or `--%` if it isn't a number from 0 to 100.
fn battery_text(contents: &str) -> String {
    match contents.trim().parse::<u8>() {
        Ok(level) if level <= 100 => format!("{level}%"),
        _ => "--%".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An unset clock shows dashes, never a wrong time.
    #[test]
    fn fr22_the_time_is_readable() {
        assert_eq!(time_text(Some((9, 5))), "09:05");
        assert_eq!(time_text(Some((23, 59))), "23:59");
        assert_eq!(time_text(None), "--:--");
    }

    /// The conversion gives a time of day in any time zone.
    #[test]
    fn fr22_the_time_is_converted() {
        let (hours, minutes) = local_time(EARLIEST).unwrap();
        assert!((0..24).contains(&hours) && (0..60).contains(&minutes));
        assert!(local_time(u64::MAX).is_none());
    }

    /// The level is shown as the kernel reports it, and anything else as unknown.
    #[test]
    fn fr22_the_battery_level_is_readable() {
        assert_eq!(battery_text("70\n"), "70%");
        assert_eq!(battery_text("100\n"), "100%");
        assert_eq!(battery_text("0\n"), "0%");

        for wrong in ["", "101", "-1", "abc", "7 0"] {
            assert_eq!(battery_text(wrong), "--%", "{wrong:?}");
        }
    }
}
