//! The system log: one size-capped file on tmpfs, plus a copy on the console.
//!
//! Every line goes through one writer thread, so lines from different
//! services never interleave mid-line.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::thread;

use nix::time::{clock_gettime, ClockId};

/// Size at which the log file is rotated to `<name>.1`. Two files of this
/// size bound the log's RAM use on tmpfs.
const ROTATE_AT: u64 = 1024 * 1024;

/// Longest line kept from a service; the rest is split into further lines,
/// so a runaway process cannot exhaust memory.
const MAX_LINE: u64 = 4096;

/// A handle for sending lines to the log. Cheap to clone.
#[derive(Clone)]
pub struct Logbook {
    /// Channel to the writer thread.
    sender: Sender<String>,
}

impl Logbook {
    /// Starts the writer thread.
    ///
    /// # Arguments
    ///
    /// * `path` - Log file, normally `/run/sheen/log`.
    ///
    /// # Returns
    ///
    /// A handle for writing lines.
    pub fn start(path: PathBuf) -> Self {
        let (sender, receiver) = mpsc::channel::<String>();

        thread::spawn(move || {
            let mut file = LogFile::new(path);

            for line in receiver {
                eprintln!("{line}");

                // A failing log file must not stop the console copy above.
                let _ = file.write_line(&line);
            }
        });

        Self { sender }
    }

    /// Logs one line with a timestamp and source.
    ///
    /// # Arguments
    ///
    /// * `source` - Who wrote the line, such as a service name.
    /// * `text` - The message.
    pub fn line(&self, source: &str, text: &str) {
        let _ = self.sender.send(format!("[{}] {source}: {text}", uptime()));
    }

    /// Copies a child's output pipe into the log on a background thread.
    ///
    /// # Arguments
    ///
    /// * `source` - Service name to prefix each line with.
    /// * `pipe` - The child's stdout or stderr.
    pub fn capture(&self, source: String, pipe: impl Read + Send + 'static) {
        let logbook = self.clone();

        thread::spawn(move || {
            let mut reader = BufReader::new(pipe);
            let mut buffer = Vec::new();

            loop {
                buffer.clear();

                match reader.by_ref().take(MAX_LINE).read_until(b'\n', &mut buffer) {
                    Ok(0) | Err(_) => return,
                    Ok(_) => {
                        let text = String::from_utf8_lossy(&buffer);
                        logbook.line(&source, text.trim_end());
                    }
                }
            }
        });
    }
}

/// Seconds since boot, including time suspended, as `seconds.millis`.
///
/// # Returns
///
/// The formatted time, or `?` if the clock cannot be read.
fn uptime() -> String {
    match clock_gettime(ClockId::CLOCK_BOOTTIME) {
        Ok(time) => format!("{}.{:03}", time.tv_sec(), time.tv_nsec() / 1_000_000),
        Err(_) => "?".to_owned(),
    }
}

/// The log file with rotation.
struct LogFile {
    /// Path of the current file.
    path: PathBuf,
    /// Open handle, or `None` until the first successful open.
    file: Option<File>,
    /// Bytes written to the current file.
    size: u64,
}

impl LogFile {
    /// Creates a log file writer; the file is opened on first write.
    ///
    /// # Arguments
    ///
    /// * `path` - Path of the current log file.
    ///
    /// # Returns
    ///
    /// The writer.
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            file: None,
            size: 0,
        }
    }

    /// Appends one line, rotating first if the file is full.
    ///
    /// # Arguments
    ///
    /// * `line` - Text without a trailing newline.
    ///
    /// # Errors
    ///
    /// Returns the I/O error from opening, renaming or writing.
    fn write_line(&mut self, line: &str) -> io::Result<()> {
        if self.size >= ROTATE_AT {
            self.file = None;
            fs::rename(&self.path, rotated_path(&self.path))?;
        }

        if self.file.is_none() {
            self.file = Some(open_log(&self.path)?);
            self.size = fs::metadata(&self.path)?.len();
        }

        if let Some(file) = self.file.as_mut() {
            writeln!(file, "{line}")?;
            self.size += line.len() as u64 + 1;
        }

        Ok(())
    }
}

/// Opens the log for appending, creating it and its directory if needed.
/// Mode 0640 keeps service output away from unprivileged users.
///
/// # Arguments
///
/// * `path` - Log file path.
///
/// # Returns
///
/// The open file.
///
/// # Errors
///
/// Returns the I/O error from creating the directory or file.
fn open_log(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;

    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }

    OpenOptions::new().create(true).append(true).mode(0o640).open(path)
}

/// Returns the path a full log is moved to.
///
/// # Arguments
///
/// * `path` - Current log path.
///
/// # Returns
///
/// The same path with `.1` appended.
fn rotated_path(path: &Path) -> PathBuf {
    let mut rotated = path.as_os_str().to_owned();
    rotated.push(".1");
    PathBuf::from(rotated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotates_when_full() {
        let dir = std::env::temp_dir().join(format!("sheen-log-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("log");
        let mut log = LogFile::new(path.clone());
        let line = "x".repeat(1023);

        for _ in 0..1024 {
            log.write_line(&line).unwrap();
        }

        log.write_line("after rotation").unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "after rotation\n");
        assert_eq!(fs::metadata(rotated_path(&path)).unwrap().len(), ROTATE_AT);
    }
}
