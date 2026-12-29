//! SheenOS service supervisor.
//!
//! Started by `sheen-init`. Loads service files from `/etc/sheen/services`,
//! kills whatever a previous supervisor left running, starts the services in
//! dependency order, restarts them by policy, and logs their output and the
//! kernel's errors to `/run/sheen/log`. `SIGTERM` stops every service and exits.
//!
//! `sheen-supervisor --check <dir>... [--dev <dir>...]` validates services
//! directories, taken together as the one set that an image would start, and
//! exits; `make check` runs it so a broken service file fails on the PC instead
//! of at boot. Only services after `--dev` may keep all of root's power.

mod kernel_log;
mod lock;
mod logbook;
mod runner;
mod runtime_dir;

use std::io::ErrorKind;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{ExitCode, ExitStatus};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use nix::sys::signal::{sigaction, SaFlags, SigAction, SigHandler, SigSet, Signal};
use nix::sys::wait::{waitpid, WaitPidFlag, WaitStatus};
use nix::unistd::{getppid, Pid};

use sheen_service_spec::{load_dir, parse_service, start_order};

use crate::logbook::Logbook;
use crate::runner::Runner;

/// Directory holding the service files on the phone.
const SERVICES_DIR: &str = "/etc/sheen/services";

/// The system log file.
const LOG_PATH: &str = "/run/sheen/log";

/// The lock that keeps a second supervisor from running.
const LOCK_PATH: &str = "/run/sheen/supervisor.lock";

/// Marks the directories with developer services on the command line.
const DEV_FLAG: &str = "--dev";

/// How often the main loop reaps children and checks restart timers.
const TICK: Duration = Duration::from_millis(200);

/// PID of `sheen-init`, the only process that may start the supervisor.
const INIT_PID: Pid = Pid::from_raw(1);

/// Source name the supervisor uses for its own log lines.
const SELF_NAME: &str = "supervisor";

/// Set by the `SIGTERM` handler; read by the main loop.
static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Entry point.
///
/// # Returns
///
/// Success after an orderly stop or a passing `--check`; failure otherwise.
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();

    match args.as_slice() {
        ["--check", dirs @ ..] if !dirs.is_empty() => check(dirs),
        // Starting up kills every process in the services' cgroups, so a second
        // supervisor started by hand would take down SSH and everything else.
        [] if getppid() != INIT_PID => {
            eprintln!("sheen-supervisor: refusing to run: not started by init (PID 1)");
            ExitCode::FAILURE
        }
        [] => run(),
        _ => {
            eprintln!("usage: sheen-supervisor --check <dir>... [--dev <dir>...]");
            ExitCode::FAILURE
        }
    }
}

/// Validates services directories as one set, printing every problem found.
///
/// # Arguments
///
/// * `dirs` - Directories to check together. The ones after `--dev` are for
///   developer images only.
///
/// # Returns
///
/// Success if every file is valid and the set can be ordered.
fn check(dirs: &[&str]) -> ExitCode {
    let mut specs = Vec::new();
    let mut problems = Vec::new();
    let mut for_developers = false;

    for dir in dirs {
        if *dir == DEV_FLAG {
            for_developers = true;
            continue;
        }

        match load_dir(Path::new(dir), parse_service) {
            Ok(loaded) => {
                for spec in &loaded.specs {
                    if spec.privileges.has_all_capabilities() && !for_developers {
                        problems.push(format!(
                            "{dir}: {}: only developer services may have all capabilities",
                            spec.name
                        ));
                    }
                }

                specs.extend(loaded.specs);
                problems.extend(loaded.problems);
            }
            Err(error) => problems.push(format!("{dir}: {error}")),
        }
    }

    for problem in &problems {
        eprintln!("{problem}");
    }

    if let Err(error) = start_order(&specs) {
        eprintln!("{error}");
        return ExitCode::FAILURE;
    }

    if problems.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Runs services until `SIGTERM`.
///
/// # Returns
///
/// Success after an orderly stop, failure if another supervisor is running or
/// the services cannot be loaded.
fn run() -> ExitCode {
    // Before anything else: an orphan that root started in the background has
    // PID 1 as its parent too, and must not touch the live log or services.
    let lock = lock::acquire(Path::new(LOCK_PATH));

    if let Err(error) = &lock {
        if error.kind() == ErrorKind::WouldBlock {
            eprintln!("sheen-supervisor: refusing to run: {LOCK_PATH}: {error}");
            return ExitCode::FAILURE;
        }
    }

    let logbook = Logbook::start(PathBuf::from(LOG_PATH));
    logbook.line(
        SELF_NAME,
        &format!("sheen-supervisor {} starting", env!("CARGO_PKG_VERSION")),
    );
    install_stop_handler(&logbook);
    kernel_log::copy_errors(&logbook);

    // A broken lock file is no reason to leave the phone without services,
    // SSH included; only the protection against a second supervisor is lost.
    if let Err(error) = &lock {
        logbook.line(SELF_NAME, &format!("running without a lock: {LOCK_PATH}: {error}"));
    }

    let Some(mut runner) = load_runner(&logbook) else {
        // Exiting would make init restart us in a loop on the same bad
        // files; staying up keeps the log readable on the console.
        while !STOP_REQUESTED.load(Ordering::Relaxed) {
            thread::sleep(TICK);
        }

        return ExitCode::FAILURE;
    };

    runner.kill_leftovers();

    while !STOP_REQUESTED.load(Ordering::Relaxed) {
        reap_children(&mut runner);
        runner.start_ready();
        thread::sleep(TICK);
    }

    logbook.line(SELF_NAME, "stopping all services");
    runner.stop_all();

    // Give the log thread a moment to flush the last lines.
    thread::sleep(TICK);
    ExitCode::SUCCESS
}

/// Loads and orders the services, logging every problem.
///
/// # Arguments
///
/// * `logbook` - Where to log problems.
///
/// # Returns
///
/// A runner, or `None` if the directory is unreadable or cannot be ordered.
fn load_runner(logbook: &Logbook) -> Option<Runner> {
    let loaded = match load_dir(Path::new(SERVICES_DIR), parse_service) {
        Ok(loaded) => loaded,
        Err(error) => {
            logbook.line(SELF_NAME, &format!("cannot read {SERVICES_DIR}: {error}"));
            return None;
        }
    };

    for problem in &loaded.problems {
        logbook.line(SELF_NAME, &format!("skipped {problem}"));
    }

    let ordered = match start_order(&loaded.specs) {
        Ok(ordered) => ordered.into_iter().cloned().collect(),
        Err(error) => {
            logbook.line(SELF_NAME, &format!("cannot order services: {error}"));
            return None;
        }
    };

    Some(Runner::new(ordered, logbook.clone()))
}

/// Reaps every exited child and hands its status to the runner.
///
/// # Arguments
///
/// * `runner` - Receives each exit.
fn reap_children(runner: &mut Runner) {
    loop {
        let (pid, status) = match waitpid(None, Some(WaitPidFlag::WNOHANG)) {
            Ok(WaitStatus::Exited(pid, code)) => (pid, ExitStatus::from_raw((code & 0xff) << 8)),
            Ok(WaitStatus::Signaled(pid, signal, _)) => (pid, ExitStatus::from_raw(signal as i32)),
            Ok(WaitStatus::StillAlive) | Err(_) => return,
            Ok(_) => continue,
        };

        runner.on_exit(pid, status);
    }
}

/// Signal handler for `SIGTERM`. Only stores to an atomic, which is
/// async-signal-safe.
///
/// # Arguments
///
/// * `_signal` - The signal number; unused.
extern "C" fn request_stop(_signal: i32) {
    STOP_REQUESTED.store(true, Ordering::Relaxed);
}

/// Installs the `SIGTERM` handler.
///
/// # Arguments
///
/// * `logbook` - Where to log if installation fails.
fn install_stop_handler(logbook: &Logbook) {
    let action = SigAction::new(SigHandler::Handler(request_stop), SaFlags::SA_RESTART, SigSet::empty());

    // SAFETY: the handler only performs an atomic store, which is
    // async-signal-safe, and it replaces no handler Rust relies on.
    if let Err(error) = unsafe { sigaction(Signal::SIGTERM, &action) } {
        logbook.line(SELF_NAME, &format!("cannot install SIGTERM handler: {error}"));
    }
}
