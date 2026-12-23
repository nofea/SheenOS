//! SheenOS app launcher (decisions 29 and 36).
//!
//! Started by the supervisor as root, because it switches to the app user. The
//! compositor connects to `socket` in `XDG_RUNTIME_DIR` and sends app IDs, one per
//! line. Each is answered with a line that holds the running app's process ID, or 0
//! if the app can't be started. The apps end when that connection does.
//!
//! `sheen-launcher --check <dir>...` validates app files and exits; `make check` runs it.

mod apps;

use std::error::Error;
use std::fs::{set_permissions, Permissions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::process::ExitCode;

use nix::libc;
use nix::unistd::User;
use sheen_process::cgroup;
use sheen_service_spec::{load_dir, parse_app};

use crate::apps::Apps;

/// Directory holding the app files on the phone (decision 36).
const APPS_DIR: &str = "/etc/sheen/apps";

/// Name of the socket in the runtime directory.
const SOCKET: &str = "socket";

/// This service's name, which is also its cgroup's. The apps' cgroups are inside it,
/// so a new supervisor ends them together with the launcher.
const SERVICE: &str = "launcher";

/// The account that apps run as.
const APP_USER: &str = "app";

/// The only account whose requests are answered.
const COMPOSITOR_USER: &str = "compositor";

/// Longest request, with its line end. An ID has at most 32 bytes.
const MAX_REQUEST: u64 = 33;

/// Entry point.
///
/// # Returns
///
/// Success after a passing `--check`; failure otherwise, because the service never ends by itself.
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    match args.split_first() {
        Some((flag, dirs)) if flag == "--check" && !dirs.is_empty() => check(dirs),
        None => {
            if let Err(error) = run() {
                eprintln!("sheen-launcher: {error}");
            }

            ExitCode::FAILURE
        }
        _ => {
            eprintln!("usage: sheen-launcher --check <dir>...");
            ExitCode::FAILURE
        }
    }
}

/// Validates directories of app files, printing every problem found.
///
/// # Arguments
///
/// * `dirs` - The directories.
///
/// # Returns
///
/// Success if every file is valid.
fn check(dirs: &[String]) -> ExitCode {
    let mut result = ExitCode::SUCCESS;

    for dir in dirs {
        let problems = match load_dir(Path::new(dir), parse_app) {
            Ok(loaded) => loaded.problems,
            Err(error) => vec![format!("{dir}: {error}")],
        };

        for problem in problems {
            eprintln!("{problem}");
            result = ExitCode::FAILURE;
        }
    }

    result
}

/// Serves the compositor, one connection after the other.
///
/// # Errors
///
/// Whatever keeps the launcher from working at all. A failed app start isn't that.
fn run() -> Result<(), Box<dyn Error>> {
    let app = User::from_name(APP_USER)?.ok_or("the app user doesn't exist")?;
    let compositor = User::from_name(COMPOSITOR_USER)?.ok_or("the compositor user doesn't exist")?;
    let loaded = load_dir(Path::new(APPS_DIR), parse_app).map_err(|error| format!("{APPS_DIR}: {error}"))?;

    for problem in &loaded.problems {
        eprintln!("sheen-launcher: skipped {problem}");
    }

    let mut apps = Apps::new(loaded.specs, app, cgroup::service_dir(SERVICE));
    // An earlier launcher may have crashed. Its apps can't be watched any more.
    apps.close_all()
        .map_err(|error| format!("can't end old apps: {error}"))?;

    let directory = std::env::var_os("XDG_RUNTIME_DIR").ok_or("XDG_RUNTIME_DIR is not set")?;
    let path = Path::new(&directory).join(SOCKET);
    let listener = UnixListener::bind(&path)?;
    // Connecting takes write permission. The directory gave the socket the compositor's group.
    set_permissions(&path, Permissions::from_mode(0o660))?;

    loop {
        let (stream, _) = listener.accept()?;
        let peer = peer_of(&stream)?;

        if peer.uid != compositor.uid.as_raw() {
            eprintln!("sheen-launcher: refused process {} of user {}", peer.pid, peer.uid);
            continue;
        }

        if let Err(error) = serve(&stream, |id| apps.open(id)) {
            eprintln!("sheen-launcher: lost the compositor: {error}");
        }

        // The compositor has ended, and took the apps' windows with it.
        apps.close_all()?;
    }
}

/// Asks the kernel who opened a connection.
///
/// # Arguments
///
/// * `stream` - The connection.
///
/// # Returns
///
/// The process, user and group at the moment it connected.
///
/// # Errors
///
/// If the kernel can't tell.
fn peer_of(stream: &UnixStream) -> io::Result<libc::ucred> {
    let mut peer = libc::ucred { pid: 0, uid: 0, gid: 0 };
    let mut size = size_of::<libc::ucred>() as libc::socklen_t;

    // SAFETY: the socket is open for the whole call, `peer` is a plain structure that
    // the kernel fills with this option, and `size` says how much it may write.
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut peer).cast(),
            &mut size,
        )
    };

    if result == 0 && size as usize == size_of::<libc::ucred>() {
        Ok(peer)
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Answers requests until the connection ends.
///
/// # Arguments
///
/// * `stream` - The connection to the compositor.
/// * `open` - Starts the app with the given ID and returns its process ID.
///
/// # Errors
///
/// If the connection fails, or a request is longer than an ID can be.
fn serve(mut stream: &UnixStream, mut open: impl FnMut(&str) -> io::Result<u32>) -> io::Result<()> {
    let mut reader = BufReader::new(stream);
    let mut request = Vec::new();

    loop {
        request.clear();

        if reader.by_ref().take(MAX_REQUEST).read_until(b'\n', &mut request)? == 0 {
            return Ok(());
        }

        if request.pop() != Some(b'\n') {
            return Err(io::Error::other("a request is too long or cut off"));
        }

        let id = String::from_utf8_lossy(&request);
        let pid = open(&id).unwrap_or_else(|error| {
            eprintln!("sheen-launcher: can't start {id:?}: {error}");
            0
        });
        writeln!(stream, "{pid}")?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sends bytes as the compositor would and hangs up.
    ///
    /// # Arguments
    ///
    /// * `requests` - What to send.
    ///
    /// # Returns
    ///
    /// The IDs that arrived, the answers, and how serving ended.
    fn exchange(requests: &[u8]) -> (Vec<String>, String, io::Result<()>) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        (&theirs).write_all(requests).unwrap();
        theirs.shutdown(std::net::Shutdown::Write).unwrap();
        let mut asked = Vec::new();

        let end = serve(&ours, |id| {
            asked.push(id.to_owned());

            match id {
                "good" => Ok(42),
                _ => Err(io::Error::other("no")),
            }
        });

        drop(ours);
        let mut answers = String::new();
        let _ = (&theirs).read_to_string(&mut answers);
        (asked, answers, end)
    }

    /// The kernel's answer is about whoever connected.
    #[test]
    fn t13_the_peer_is_known() {
        let (ours, _theirs) = UnixStream::pair().unwrap();
        let peer = peer_of(&ours).unwrap();
        assert_eq!(peer.uid, nix::unistd::getuid().as_raw());
        assert_eq!(peer.pid as u32, std::process::id());
    }

    /// Each request gets one answer, and a refused one doesn't end the connection.
    #[test]
    fn fr22_requests_are_answered_in_order() {
        let (asked, answers, end) = exchange(b"good\nbad\ngood\n");
        assert_eq!(asked, ["good", "bad", "good"]);
        assert_eq!(answers, "42\n0\n42\n");
        assert!(end.is_ok());
    }

    /// The longest ID fits, and anything longer or unfinished ends the connection.
    #[test]
    fn t13_requests_are_limited() {
        let longest = "a".repeat(32);
        assert_eq!(exchange(format!("{longest}\n").as_bytes()).0, [longest]);

        for bad in ["a".repeat(33) + "\n", "a".repeat(100_000), "good".into()] {
            let (asked, answers, end) = exchange(bad.as_bytes());
            assert!(asked.is_empty() && answers.is_empty());
            assert!(end.is_err());
        }
    }

    /// Bytes that aren't text are just another unknown ID.
    #[test]
    fn t13_requests_may_hold_any_bytes() {
        let (_, answers, end) = exchange(b"\xff\0\n\n");
        assert_eq!(answers, "0\n0\n");
        assert!(end.is_ok());
    }
}
