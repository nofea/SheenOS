//! Cgroups (v2) of services and apps: one directory each, holding the process
//! and everything it forks.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

/// Root of the cgroup v2 hierarchy; each service gets a child directory.
const CGROUP_ROOT: &str = "/sys/fs/cgroup";

/// How often to check whether a killed cgroup is empty.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// Builds the cgroup directory for a service.
///
/// # Arguments
///
/// * `name` - Service name; validated, so safe as a directory name.
///
/// # Returns
///
/// `/sys/fs/cgroup/<name>`.
pub fn service_dir(name: &str) -> PathBuf {
    Path::new(CGROUP_ROOT).join(name)
}

/// Creates a cgroup if needed and opens its `cgroup.procs`.
///
/// # Arguments
///
/// * `dir` - The cgroup's directory.
///
/// # Returns
///
/// `cgroup.procs`, open for writing and closed on exec.
///
/// # Errors
///
/// Returns the I/O error from creating the directory or opening the file.
pub fn open_procs(dir: &Path) -> io::Result<File> {
    match fs::create_dir(dir) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }

    OpenOptions::new().write(true).open(dir.join("cgroup.procs"))
}

/// Sends `SIGKILL` to every process in a cgroup, if there are any.
///
/// # Arguments
///
/// * `dir` - The cgroup's directory; it may not exist yet.
///
/// # Returns
///
/// `true` if there were processes to kill. They may take a moment to die:
/// see `wait_until_empty`.
///
/// # Errors
///
/// Returns the I/O error from reading the cgroup's state or killing it.
pub fn kill_all(dir: &Path) -> io::Result<bool> {
    if !is_populated(dir)? {
        return Ok(false);
    }

    // The kernel kills the whole cgroup at once, so a process that keeps
    // forking cannot outrun this, unlike a loop over the PIDs in cgroup.procs.
    OpenOptions::new()
        .write(true)
        .open(dir.join("cgroup.kill"))
        .and_then(|mut file| file.write_all(b"1"))?;

    Ok(true)
}

/// Waits until no live process is left in a cgroup.
///
/// The kernel removes a process from its cgroup after closing its files, so
/// once this returns `true` the ports the processes listened on are free.
///
/// # Arguments
///
/// * `dir` - The cgroup's directory.
/// * `deadline` - When to give up.
///
/// # Returns
///
/// `true` once the cgroup is empty, `false` if the deadline passed first or
/// its state cannot be read.
pub fn wait_until_empty(dir: &Path, deadline: Instant) -> bool {
    loop {
        match is_populated(dir) {
            Ok(false) => return true,
            Ok(true) if Instant::now() < deadline => thread::sleep(POLL_INTERVAL),
            Ok(true) | Err(_) => return false,
        }
    }
}

/// Checks whether a process is alive and in a cgroup, as opposed to a later
/// process that got the same number.
///
/// # Arguments
///
/// * `dir` - The cgroup's directory; it may not exist.
/// * `pid` - The process.
///
/// # Returns
///
/// `true` if it is in there.
pub fn contains(dir: &Path, pid: u32) -> bool {
    fs::read_to_string(dir.join("cgroup.procs"))
        .is_ok_and(|processes| processes.lines().any(|line| line == pid.to_string()))
}

/// Checks whether a cgroup, or any cgroup below it, has live processes.
///
/// # Arguments
///
/// * `dir` - The cgroup's directory.
///
/// # Returns
///
/// `true` if it has processes; `false` if it is empty or does not exist, as
/// on the first start after boot.
///
/// # Errors
///
/// Returns the I/O error from reading `cgroup.events`.
fn is_populated(dir: &Path) -> io::Result<bool> {
    match fs::read_to_string(dir.join("cgroup.events")) {
        Ok(events) => Ok(events.lines().any(|line| line == "populated 1")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Content of `cgroup.events` while the cgroup has processes, as the
    /// kernel prints it.
    const POPULATED: &str = "populated 1\nfrozen 0\n";

    /// Content of `cgroup.events` once the last process is gone.
    const EMPTY: &str = "populated 0\nfrozen 0\n";

    /// Creates a directory with the files the kernel puts in a cgroup.
    ///
    /// # Arguments
    ///
    /// * `test` - Test name, to keep directories apart.
    /// * `events` - Content of `cgroup.events`.
    ///
    /// # Returns
    ///
    /// The directory.
    ///
    /// # Panics
    ///
    /// If the files cannot be written.
    fn fake_cgroup(test: &str, events: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sheen-cgroup-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("cgroup.events"), events).unwrap();
        fs::write(dir.join("cgroup.kill"), "").unwrap();
        dir
    }

    #[test]
    fn fr05_each_service_gets_its_own_cgroup_under_the_root() {
        assert_eq!(service_dir("sshd"), PathBuf::from("/sys/fs/cgroup/sshd"));
    }

    #[test]
    fn fr02_kills_processes_left_in_a_cgroup() {
        let dir = fake_cgroup("left", POPULATED);

        assert!(kill_all(&dir).unwrap());
        assert_eq!(fs::read_to_string(dir.join("cgroup.kill")).unwrap(), "1");
    }

    #[test]
    fn fr02_leaves_an_empty_cgroup_alone() {
        let dir = fake_cgroup("empty", EMPTY);

        assert!(!kill_all(&dir).unwrap());
        assert_eq!(fs::read_to_string(dir.join("cgroup.kill")).unwrap(), "");
    }

    #[test]
    fn fr02_first_boot_has_no_cgroup_to_kill() {
        let dir = std::env::temp_dir().join("sheen-cgroup-that-does-not-exist");

        assert!(!kill_all(&dir).unwrap());
    }

    #[test]
    fn fr02_reports_a_failed_kill() {
        let dir = fake_cgroup("unkillable", POPULATED);
        fs::remove_file(dir.join("cgroup.kill")).unwrap();

        assert!(kill_all(&dir).is_err());
    }

    #[test]
    fn fr02_wait_ends_when_the_last_process_is_gone() {
        let dir = fake_cgroup("dying", POPULATED);
        let events = dir.join("cgroup.events");
        let exit = thread::spawn(move || {
            thread::sleep(3 * POLL_INTERVAL);
            // Renaming keeps the reader from seeing a half-written file.
            let next = events.with_extension("next");
            fs::write(&next, EMPTY).unwrap();
            fs::rename(next, events).unwrap();
        });

        assert!(wait_until_empty(&dir, Instant::now() + Duration::from_secs(10)));
        exit.join().unwrap();
    }

    #[test]
    fn fr02_wait_gives_up_at_the_deadline() {
        let dir = fake_cgroup("stuck", POPULATED);

        assert!(!wait_until_empty(&dir, Instant::now() + 2 * POLL_INTERVAL));
    }

    #[test]
    fn fr02_finds_a_process_by_its_whole_number() {
        let dir = fake_cgroup("contains", POPULATED);
        fs::write(dir.join("cgroup.procs"), "123\n45\n").unwrap();

        assert!(contains(&dir, 45));
        assert!(!contains(&dir, 12));
        assert!(!contains(Path::new("/nonexistent"), 45));
    }
}
