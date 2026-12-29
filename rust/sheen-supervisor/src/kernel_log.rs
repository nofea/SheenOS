//! Copies the kernel's errors into the system log. A driver whose firmware is
//! missing, for example, only tells the kernel log, which nobody can read on a
//! phone without a shell (NFR-07).

use std::fs::File;
use std::io::{ErrorKind, Read};
use std::thread;

use crate::logbook::Logbook;

/// Gives one record per read, from the oldest one the kernel still has.
const KERNEL_LOG: &str = "/dev/kmsg";

/// Source name of the copied lines.
const SOURCE: &str = "kernel";

/// Longest record that the kernel hands out. A read into less fails.
const MAX_RECORD: usize = 8192;

/// How many errors may be copied at once. A driver that repeats an error must not
/// push everything else out of the log, whose size is limited (FR-06).
const BURST: u64 = 100;

/// After that many, one error a minute is copied.
const MICROSECONDS_PER_ERROR: u64 = 60_000_000;

/// The least important level to copy: "error". Warnings include whole stack traces.
const ERROR: u32 = 3;

/// Starts copying on a background thread. The system works without it, so a failure
/// is only logged.
///
/// # Arguments
///
/// * `logbook` - Where the errors go.
pub fn copy_errors(logbook: &Logbook) {
    let mut records = match File::open(KERNEL_LOG) {
        Ok(records) => records,
        Err(error) => {
            logbook.line(SOURCE, &format!("can't read {KERNEL_LOG}: {error}"));
            return;
        }
    };

    let logbook = logbook.clone();

    thread::spawn(move || {
        let mut record = [0; MAX_RECORD];
        let mut limit = Limit::new();

        loop {
            match records.read(&mut record) {
                Ok(length) => {
                    let Some(error) = parse_error(&String::from_utf8_lossy(&record[..length])) else {
                        continue;
                    };

                    if limit.allows(error.microseconds) {
                        logbook.line(SOURCE, &error.line());
                    } else if limit.is_news() {
                        logbook.line(SOURCE, "too many errors: from now on only one a minute is copied");
                    }
                }
                // The kernel overwrote the next record before it was read. The
                // read after this one continues with the oldest that is left.
                Err(error) if matches!(error.kind(), ErrorKind::BrokenPipe | ErrorKind::Interrupted) => {}
                Err(error) => {
                    logbook.line(SOURCE, &format!("stopped reading {KERNEL_LOG}: {error}"));
                    return;
                }
            }
        }
    });
}

/// An error that the kernel reported.
#[derive(Debug, PartialEq)]
struct KernelError {
    /// Time since boot that the kernel gave it.
    microseconds: u64,
    message: String,
}

impl KernelError {
    /// Writes the error for the log.
    ///
    /// # Returns
    ///
    /// The message with its time in seconds.
    fn line(&self) -> String {
        format!(
            "[{}.{:03}] {}",
            self.microseconds / 1_000_000,
            self.microseconds / 1000 % 1000,
            self.message
        )
    }
}

/// Counts how many more errors may be copied. It goes by the errors' own times, so
/// reading old ones late doesn't count as a flood of new ones.
struct Limit {
    /// Errors that may still be copied.
    left: u64,
    /// Up to when `left` has been topped up.
    topped_up: u64,
    /// Set once the log says that errors are left out, until all of the room is back.
    announced: bool,
}

impl Limit {
    /// Starts with room for a full burst, as a boot can bring many errors at once.
    ///
    /// # Returns
    ///
    /// The limit at the time of boot.
    fn new() -> Self {
        Self {
            left: BURST,
            topped_up: 0,
            announced: false,
        }
    }

    /// Asks to copy an error, and counts it if that is allowed.
    ///
    /// # Arguments
    ///
    /// * `microseconds` - The error's time since boot.
    ///
    /// # Returns
    ///
    /// False if the error has to be left out.
    fn allows(&mut self, microseconds: u64) -> bool {
        let earned = microseconds.saturating_sub(self.topped_up) / MICROSECONDS_PER_ERROR;
        self.topped_up += earned * MICROSECONDS_PER_ERROR;
        self.left = self.left.saturating_add(earned).min(BURST);

        if self.left == BURST {
            self.announced = false;
        }

        if self.left == 0 {
            return false;
        }

        self.left -= 1;
        true
    }

    /// Tells whether the log still has to say that errors are left out. Asked after an
    /// error wasn't allowed.
    ///
    /// # Returns
    ///
    /// True the first time in every flood.
    fn is_news(&mut self) -> bool {
        !std::mem::replace(&mut self.announced, true)
    }
}

/// Picks the kernel's own errors out of its log.
///
/// # Arguments
///
/// * `record` - One record: `level,number,microseconds,flags;message`, then lines
///   with details about the device.
///
/// # Returns
///
/// The error, or nothing for a less important message and for one that a program wrote.
fn parse_error(record: &str) -> Option<KernelError> {
    let (header, text) = record.split_once(';')?;
    let mut fields = header.split(',');

    // The bits above the level say who wrote it, and are zero for the kernel.
    let level: u32 = fields.next()?.parse().ok()?;
    let microseconds: u64 = fields.nth(1)?.parse().ok()?;

    if level > ERROR {
        return None;
    }

    let message = text.lines().next()?;
    Some(KernelError {
        microseconds,
        message: message.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Turns a record into its log line.
    ///
    /// # Arguments
    ///
    /// * `record` - What the kernel hands out.
    ///
    /// # Returns
    ///
    /// The line, or nothing if the record isn't copied.
    fn copied(record: &str) -> Option<String> {
        parse_error(record).map(|error| error.line())
    }

    /// Errors keep their text and time, without the lines about the device.
    #[test]
    fn nfr07_kernel_errors_are_copied() {
        assert_eq!(
            copied("3,912,2913045,-;msm: failed to load a630_sqe.fw\n SUBSYSTEM=platform\n").as_deref(),
            Some("[2.913] msm: failed to load a630_sqe.fw")
        );
        assert_eq!(
            copied("0,1,61000000,c;a;b\n").as_deref(),
            Some("[61.000] a;b"),
            "an emergency whose text has a semicolon"
        );
    }

    /// Warnings, programs that write to the kernel log and broken records are left out.
    #[test]
    fn nfr07_other_kernel_messages_are_not_copied() {
        for record in [
            "4,913,2913045,-;a warning\n",
            "11,914,2913045,-;an error from a program\n",
            "",
            "3,915,2913045,-",
            "x,915,2913045,-;text\n",
            "3,915,-1,-;text\n",
            "3,915;text\n",
        ] {
            assert_eq!(copied(record), None, "{record:?}");
        }
    }

    /// A flood is cut off after the first errors, and then lets one a minute through.
    #[test]
    fn nfr07_a_flood_of_errors_is_limited() {
        let minute = MICROSECONDS_PER_ERROR;
        let mut limit = Limit::new();

        let burst = (0..BURST + 50).filter(|time| limit.allows(*time)).count();
        assert_eq!(burst as u64, BURST);
        assert!(limit.is_news());

        // One error a second for ten minutes.
        let steady = (0..600)
            .filter(|second| limit.allows(minute + second * 1_000_000))
            .count();
        assert_eq!(steady, 10);
        assert!(!limit.is_news(), "said once per flood");
    }

    /// After a quiet time there is room for a full burst again, and never for more.
    #[test]
    fn nfr07_the_limit_recovers() {
        let mut limit = Limit::new();

        while limit.allows(0) {}

        assert!(limit.is_news());
        let later = 1000 * BURST * MICROSECONDS_PER_ERROR;
        let burst = (0..BURST * 2).filter(|_| limit.allows(later)).count();
        assert_eq!(burst as u64, BURST);

        assert!(limit.is_news(), "a new flood");
    }
}
