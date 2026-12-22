//! The single-instance lock: at most one supervisor runs at a time (FR-02).

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// Takes the exclusive lock, without waiting.
///
/// The kernel drops the lock when the process holding it dies, however it
/// dies, so a crashed supervisor never blocks its replacement. Services don't
/// inherit it, because std opens files close-on-exec.
///
/// # Arguments
///
/// * `path` - Lock file, normally `/run/sheen/supervisor.lock`; it and its
///   directory are created if missing.
///
/// # Returns
///
/// The lock, held until the file is dropped.
///
/// # Errors
///
/// `WouldBlock` if another process holds the lock; any other I/O error if the
/// file cannot be created or locked.
pub fn acquire(path: &Path) -> io::Result<File> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }

    let file = OpenOptions::new().create(true).append(true).mode(0o600).open(path)?;

    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "another supervisor is already running",
        )),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::process::Command;
    use std::thread;
    use std::time::{Duration, Instant};

    use super::*;

    /// Picks a lock path in a directory that doesn't exist yet.
    ///
    /// # Arguments
    ///
    /// * `test` - Test name, to keep directories apart.
    ///
    /// # Returns
    ///
    /// The path of the future lock file.
    fn lock_path(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sheen-lock-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        dir.join("supervisor.lock")
    }

    /// Takes the lock, waiting briefly for it to become free.
    ///
    /// Tests run in parallel, and a child that another test is just forking
    /// holds a copy of every open file until it execs, this lock included.
    ///
    /// # Arguments
    ///
    /// * `path` - Lock file.
    ///
    /// # Returns
    ///
    /// Whether the lock was free within 5 seconds.
    fn becomes_free(path: &Path) -> bool {
        let deadline = Instant::now() + Duration::from_secs(5);

        while acquire(path).is_err() {
            if Instant::now() > deadline {
                return false;
            }

            thread::sleep(Duration::from_millis(5));
        }

        true
    }

    #[test]
    fn fr02_held_lock_refuses_a_second_supervisor() {
        let path = lock_path("held");
        let _first = acquire(&path).unwrap();

        let error = acquire(&path).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
        assert!(error.to_string().contains("already running"));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn fr02_lock_is_free_again_once_its_holder_is_gone() {
        let path = lock_path("released");
        drop(acquire(&path).unwrap());

        assert!(becomes_free(&path));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// A service that outlives a crashed supervisor must not keep the lock.
    #[test]
    fn fr02_services_do_not_inherit_the_lock() {
        let path = lock_path("inherit");
        let lock = acquire(&path).unwrap();
        let mut service = Command::new("sleep").arg("30").spawn().unwrap();
        drop(lock);

        let free = becomes_free(&path);

        service.kill().unwrap();
        service.wait().unwrap();
        assert!(free);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
