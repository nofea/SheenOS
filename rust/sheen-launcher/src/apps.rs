//! The apps that were started, each in a cgroup of its own.

use std::collections::HashMap;
use std::io::{self, ErrorKind};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use std::{fs, thread};

use nix::unistd::User;
use sheen_process::{cgroup, for_each_line, join_cgroup_before_exec};
use sheen_service_spec::AppSpec;

/// `PATH` given to every app.
const APP_PATH: &str = "/usr/bin:/bin";

/// The compositor's socket (decision 32).
const WAYLAND_DISPLAY: &str = "/run/services/compositor/wayland-0";

/// Longest wait for killed processes to be gone. Normally it takes milliseconds.
const KILL_GRACE: Duration = Duration::from_secs(2);

/// Starts and ends apps.
pub struct Apps {
    /// The apps that may be started.
    installed: Vec<AppSpec>,
    /// The account they run as.
    user: User,
    /// Directory in which each app gets its cgroup.
    cgroups: PathBuf,
    /// The process that was started last for each app ID. It may have ended since.
    started: HashMap<String, u32>,
}

impl Apps {
    /// Creates the list; nothing is started or ended.
    ///
    /// # Arguments
    ///
    /// * `installed` - The apps that may be started.
    /// * `user` - The account they run as.
    /// * `cgroups` - Directory in which each app gets its cgroup.
    ///
    /// # Returns
    ///
    /// The list.
    pub fn new(installed: Vec<AppSpec>, user: User, cgroups: PathBuf) -> Self {
        Self {
            installed,
            user,
            cgroups,
            started: HashMap::new(),
        }
    }

    /// Starts an app, unless it is running already.
    ///
    /// # Arguments
    ///
    /// * `id` - The app's ID, straight from the request.
    ///
    /// # Returns
    ///
    /// The process ID of the running app, old or new.
    ///
    /// # Errors
    ///
    /// If there is no such app, or it can't be started in its own cgroup as its own
    /// user. Nothing runs then.
    pub fn open(&mut self, id: &str) -> io::Result<u32> {
        let app = self
            .installed
            .iter()
            .find(|app| app.id == id)
            .ok_or_else(|| io::Error::new(ErrorKind::NotFound, "no such app"))?;
        let dir = self.cgroups.join(&app.id);

        if let Some(&pid) = self.started.get(id) {
            if cgroup::contains(&dir, pid) {
                return Ok(pid);
            }
        }

        // The app itself has ended, but something it started may still be there.
        end(std::slice::from_ref(&dir))?;

        let mut command = app_command(app, &self.user);
        join_cgroup_before_exec(&mut command, cgroup::open_procs(&dir)?);
        let child = command.spawn()?;
        let pid = child.id();
        self.started.insert(app.id.clone(), pid);
        eprintln!("{id}: started, pid {pid}");
        watch(id, child);

        Ok(pid)
    }

    /// Ends every app at once, also ones that an earlier launcher started.
    ///
    /// # Errors
    ///
    /// If an app can't be ended, or the cgroups can't be listed.
    pub fn close_all(&mut self) -> io::Result<()> {
        let mut dirs = Vec::new();

        for entry in fs::read_dir(&self.cgroups)? {
            let entry = entry?;

            if entry.file_type()?.is_dir() {
                dirs.push(entry.path());
            }
        }

        self.started.clear();
        end(&dirs)
    }
}

/// Kills everything in some cgroups and waits until it is gone.
///
/// # Arguments
///
/// * `dirs` - The cgroups' directories. They may be empty or missing.
///
/// # Errors
///
/// If processes can't be killed or are still there after `KILL_GRACE`.
fn end(dirs: &[PathBuf]) -> io::Result<()> {
    let mut result = Ok(());
    let mut killed = Vec::new();

    // One that can't be killed must not save the others.
    for dir in dirs {
        match cgroup::kill_all(dir) {
            Ok(true) => killed.push(dir),
            Ok(false) => {}
            Err(error) => result = Err(error),
        }
    }

    let deadline = Instant::now() + KILL_GRACE;

    for dir in killed {
        if !cgroup::wait_until_empty(dir, deadline) {
            let message = format!("{} still has processes", dir.display());
            result = Err(io::Error::new(ErrorKind::TimedOut, message));
        }
    }

    result
}

/// Builds the command for an app: its argv run directly, as the app user, with only
/// two environment variables, in `/`, in its own process group.
///
/// # Arguments
///
/// * `app` - The app to run.
/// * `user` - The account to run it as.
///
/// # Returns
///
/// The command, ready to spawn.
fn app_command(app: &AppSpec, user: &User) -> Command {
    let mut command = Command::new(&app.exec[0]);

    // std calls setgroups(0) before setuid when uid is set, so the app keeps none
    // of the launcher's groups.
    command
        .args(&app.exec[1..])
        .env_clear()
        .env("PATH", APP_PATH)
        .env("WAYLAND_DISPLAY", WAYLAND_DISPLAY)
        .current_dir(Path::new("/"))
        .uid(user.uid.as_raw())
        .gid(user.gid.as_raw())
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    // SAFETY: the closure runs in the forked child of a multi-threaded process, so it
    // must not allocate or take locks. It only makes one prctl(2) call.
    unsafe {
        // Programs with the setuid bit, such as su, give an app no rights.
        command.pre_exec(|| nix::sys::prctl::set_no_new_privs().map_err(io::Error::from));
    }

    command
}

/// Logs an app's output and its end, on threads of their own.
///
/// # Arguments
///
/// * `id` - The app's ID, put in front of each line so that an app can't pass its
///   output off as the launcher's or another app's.
/// * `child` - The app's process.
fn watch(id: &str, mut child: Child) {
    let output = child.stdout.take();
    let errors = child.stderr.take();
    let source = id.to_owned();
    thread::spawn(move || output.map(|pipe| for_each_line(pipe, |line| eprintln!("{source}: {line}"))));
    let source = id.to_owned();
    thread::spawn(move || errors.map(|pipe| for_each_line(pipe, |line| eprintln!("{source}: {line}"))));
    let source = id.to_owned();
    thread::spawn(move || match child.wait() {
        Ok(status) => eprintln!("{source}: ended: {status}"),
        Err(error) => eprintln!("{source}: can't tell when it ends: {error}"),
    });
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use nix::unistd::getuid;
    use sheen_service_spec::parse_app;

    use super::*;

    /// The account running the test, the only one it may start programs as.
    fn me() -> User {
        User::from_uid(getuid()).unwrap().unwrap()
    }

    /// Makes an app that runs a shell script.
    fn app(id: &str, script: &str) -> AppSpec {
        parse_app(id, &format!("name = \"x\"\nexec = [\"/bin/sh\", \"-c\", {script:?}]")).unwrap()
    }

    /// Makes the apps `one` and `two`, which run until they are killed, and fake
    /// cgroups for them: plain files stand in for the kernel's.
    fn apps(test: &str) -> Apps {
        let cgroups = std::env::temp_dir().join(format!("sheen-apps-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&cgroups);

        for id in ["one", "two"] {
            let dir = cgroups.join(id);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("cgroup.events"), "populated 0\n").unwrap();
            fs::write(dir.join("cgroup.procs"), "").unwrap();
            fs::write(dir.join("cgroup.kill"), "").unwrap();
        }

        let installed = vec![app("one", "exec sleep 5"), app("two", "exec sleep 5")];
        Apps::new(installed, me(), cgroups)
    }

    /// Reads what was written to one of an app's fake cgroup files.
    fn read(apps: &Apps, file: &str) -> String {
        fs::read_to_string(apps.cgroups.join(file)).unwrap()
    }

    /// Only IDs from the list start something, whatever else a request says.
    #[test]
    fn t13_only_listed_apps_start() {
        let mut apps = apps("listed");

        for bad in ["", "three", "../one", "/bin/sh", "one two", "one\0"] {
            assert_eq!(apps.open(bad).unwrap_err().kind(), ErrorKind::NotFound, "{bad:?}");
        }

        assert!(apps.started.is_empty());
    }

    /// A running app isn't started twice, and one that has ended is started again.
    #[test]
    fn fr22_an_app_runs_once() {
        let mut apps = apps("once");
        let pid = apps.open("one").unwrap();
        // The app moved itself into its cgroup; the kernel would show its number.
        assert_eq!(read(&apps, "one/cgroup.procs"), "0");
        fs::write(apps.cgroups.join("one/cgroup.procs"), format!("{pid}\n")).unwrap();
        assert_eq!(apps.open("one").unwrap(), pid);
        assert_ne!(apps.open("two").unwrap(), pid);

        fs::write(apps.cgroups.join("one/cgroup.procs"), "").unwrap();
        assert_ne!(apps.open("one").unwrap(), pid);
    }

    /// Without a cgroup an app couldn't be ended reliably, so it doesn't start.
    #[test]
    fn t13_no_cgroup_no_app() {
        let mut apps = apps("no-cgroup");
        fs::remove_dir_all(&apps.cgroups).unwrap();

        assert!(apps.open("one").is_err());
        assert!(apps.started.is_empty());
    }

    /// Closing kills every cgroup that has processes, even if this launcher didn't start them.
    #[test]
    fn fr02_closing_ends_every_app() {
        let mut apps = apps("close");
        fs::write(apps.cgroups.join("two/cgroup.events"), "populated 1\n").unwrap();

        // The fake cgroup never gets empty, so this also shows that waiting ends.
        assert_eq!(apps.close_all().unwrap_err().kind(), ErrorKind::TimedOut);
        assert_eq!(read(&apps, "one/cgroup.kill"), "");
        assert_eq!(read(&apps, "two/cgroup.kill"), "1");
    }

    /// Apps get a fixed environment, no way to gain rights, and none of the launcher's input.
    #[test]
    fn t13_an_app_starts_clean() {
        // Shell built-ins only: the CI container has no grep in an app's PATH.
        let app = app(
            "env",
            "env; while read -r x; do case $x in NoNewPrivs*) echo \"$x\";; esac; done < /proc/self/status; \
             read -r x || echo no input",
        );
        let mut child = app_command(&app, &me()).spawn().unwrap();
        let mut output = String::new();
        child.stdout.take().unwrap().read_to_string(&mut output).unwrap();
        child.wait().unwrap();
        let mut lines: Vec<&str> = output.lines().filter(|line| !line.starts_with(['_', 'S'])).collect();
        lines.retain(|line| *line != "PWD=/");
        lines.sort_unstable();

        assert_eq!(
            lines,
            [
                "NoNewPrivs:\t1",
                "PATH=/usr/bin:/bin",
                "WAYLAND_DISPLAY=/run/services/compositor/wayland-0",
                "no input"
            ]
        );
    }
}
