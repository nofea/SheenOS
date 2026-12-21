//! SheenOS PID 1.
//!
//! Kept deliberately small, because a crash here panics the kernel. It
//! mounts the early filesystems, starts `sheen-supervisor`, restarts it if it
//! dies, reaps orphaned processes, and performs reboot or power-off.
//!
//! Signals: `SIGTERM` reboots, `SIGUSR2` powers off (the busybox convention,
//! so `reboot` and `poweroff` applets keep working). `SIGINT`, sent by the
//! kernel for Ctrl-Alt-Del, also reboots.

mod mounts;
mod shutdown;

use std::os::unix::process::CommandExt;
use std::process::Command;
use std::time::{Duration, Instant};

use nix::sys::signal::{SigSet, SigmaskHow, Signal};
use nix::sys::wait::{waitpid, WaitPidFlag, WaitStatus};
use nix::unistd::{alarm, getpid, Pid};

use crate::shutdown::PowerAction;

/// Program run as the service supervisor.
const SUPERVISOR_PATH: &str = "/usr/sbin/sheen-supervisor";

/// A supervisor that ran at least this long is considered healthy, so its
/// restart delay goes back to the minimum.
const HEALTHY_RUN: Duration = Duration::from_secs(60);

/// Shortest wait before restarting a supervisor that died.
const MIN_RESTART_DELAY: Duration = Duration::from_secs(1);

/// Longest wait before restarting a supervisor that keeps failing.
const MAX_RESTART_DELAY: Duration = Duration::from_secs(10);

/// The running supervisor process and its restart back-off.
struct SupervisorProcess {
    /// Process ID, or `None` while it is not running.
    pid: Option<Pid>,
    /// When the current process was started.
    started_at: Instant,
    /// Delay to apply before the next restart.
    restart_delay: Duration,
}

impl SupervisorProcess {
    /// Creates a tracker with no process running yet.
    ///
    /// # Returns
    ///
    /// A tracker ready for the first `start`.
    fn new() -> Self {
        Self {
            pid: None,
            started_at: Instant::now(),
            restart_delay: MIN_RESTART_DELAY,
        }
    }

    /// Starts the supervisor. A failure is logged and schedules a retry.
    fn start(&mut self) {
        self.started_at = Instant::now();

        let mut command = Command::new(SUPERVISOR_PATH);
        command.env_clear().env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin");
        unblock_signals_on_exec(&mut command);

        match command.spawn() {
            Ok(child) => {
                let pid = Pid::from_raw(child.id() as i32);
                log(&format!("started supervisor, pid {pid}"));
                self.pid = Some(pid);
            }
            Err(error) => {
                log(&format!("cannot start {SUPERVISOR_PATH}: {error}"));
                self.pid = None;
                self.schedule_restart();
            }
        }
    }

    /// Arms `SIGALRM` to restart the supervisor after the back-off.
    ///
    /// Using an alarm instead of sleeping keeps the main loop in `sigwait`,
    /// so a reboot request is never stuck behind a restart. The delay
    /// doubles after each quick failure, so a supervisor that crashes on
    /// start-up does not spin the CPU.
    fn schedule_restart(&mut self) {
        if self.started_at.elapsed() >= HEALTHY_RUN {
            self.restart_delay = MIN_RESTART_DELAY;
        }

        let seconds = self.restart_delay.as_secs() as u32;
        log(&format!("restarting supervisor in {seconds}s"));
        alarm::set(seconds);
        self.restart_delay = (self.restart_delay * 2).min(MAX_RESTART_DELAY);
    }
}

/// Entry point; never returns.
fn main() {
    if getpid().as_raw() != 1 {
        eprintln!("sheen-init: refusing to run: not PID 1");
        std::process::exit(1);
    }

    mounts::mount_early_filesystems();
    let signals = block_handled_signals();
    let mut supervisor = SupervisorProcess::new();
    supervisor.start();

    loop {
        match signals.wait() {
            Ok(Signal::SIGCHLD) => reap_children(&mut supervisor),
            Ok(Signal::SIGALRM) if supervisor.pid.is_none() => supervisor.start(),
            Ok(Signal::SIGTERM | Signal::SIGINT) => shutdown::run(supervisor.pid, PowerAction::Reboot),
            Ok(Signal::SIGUSR2) => shutdown::run(supervisor.pid, PowerAction::PowerOff),
            Ok(_) => {}
            Err(error) => log(&format!("sigwait failed: {error}")),
        }
    }
}

/// Blocks the signals PID 1 handles, so they queue up and are taken
/// synchronously with `sigwait`. That avoids async signal handlers and the
/// race between checking a flag and sleeping.
///
/// # Returns
///
/// The set of blocked signals, for `wait`.
fn block_handled_signals() -> SigSet {
    let mut signals = SigSet::empty();

    for signal in [
        Signal::SIGALRM,
        Signal::SIGCHLD,
        Signal::SIGTERM,
        Signal::SIGINT,
        Signal::SIGUSR2,
    ] {
        signals.add(signal);
    }

    if let Err(error) = nix::sys::signal::sigprocmask(SigmaskHow::SIG_BLOCK, Some(&signals), None) {
        log(&format!("cannot block signals: {error}"));
    }

    signals
}

/// Makes the child of `command` clear its signal mask before exec.
///
/// The mask survives fork and exec, and std does not reset it (only the
/// `SIGPIPE` disposition). Without this the supervisor, and every service it
/// starts, would run with `SIGCHLD` and `SIGTERM` blocked: dropbear would
/// never see its session commands exit, and the supervisor's stop handler
/// would never run.
///
/// # Arguments
///
/// * `command` - The command to adjust; takes effect at `spawn`.
fn unblock_signals_on_exec(command: &mut Command) {
    // SAFETY: the closure runs in the forked child, where only
    // async-signal-safe calls are allowed. It builds an empty sigset on the
    // stack and calls sigprocmask(2), which is async-signal-safe; nothing
    // allocates or takes a lock.
    unsafe {
        command.pre_exec(|| {
            nix::sys::signal::sigprocmask(SigmaskHow::SIG_SETMASK, Some(&SigSet::empty()), None)
                .map_err(std::io::Error::from)
        });
    }
}

/// Reaps every exited child. `SIGCHLD` signals merge while blocked, so one
/// signal may stand for many exits.
///
/// # Arguments
///
/// * `supervisor` - Tracker whose restart is scheduled if it was reaped.
fn reap_children(supervisor: &mut SupervisorProcess) {
    loop {
        match waitpid(None, Some(WaitPidFlag::WNOHANG)) {
            Ok(WaitStatus::StillAlive) | Err(_) => return,
            Ok(status) => {
                let is_supervisor = status.pid().is_some() && status.pid() == supervisor.pid;

                if is_supervisor {
                    log(&format!("supervisor exited: {status:?}"));
                    supervisor.pid = None;
                    supervisor.schedule_restart();
                }
            }
        }
    }
}

/// Writes one line to the console, which the kernel gives PID 1 as stderr.
///
/// # Arguments
///
/// * `message` - Text to log, without a trailing newline.
fn log(message: &str) {
    eprintln!("sheen-init: {message}");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs `cat /proc/self/status` from a thread that blocks the signals PID 1
    /// blocks, and returns the child's `SigBlk` mask.
    ///
    /// # Arguments
    ///
    /// * `unblock` - Whether to apply `unblock_signals_on_exec` to the command.
    ///
    /// # Returns
    ///
    /// The child's blocked-signal mask as printed by the kernel (hex).
    ///
    /// # Panics
    ///
    /// If the thread, the child or the status parsing fails.
    fn child_blocked_mask(unblock: bool) -> String {
        std::thread::spawn(move || {
            // Each test thread has its own mask, so this does not leak into
            // other tests.
            let mut signals = SigSet::empty();
            signals.add(Signal::SIGCHLD);
            signals.add(Signal::SIGTERM);
            signals.thread_block().expect("block signals");

            let mut command = Command::new("cat");
            command.arg("/proc/self/status");

            if unblock {
                unblock_signals_on_exec(&mut command);
            }

            let output = command.output().expect("run cat");
            let status = String::from_utf8(output.stdout).expect("utf-8 status");

            status
                .lines()
                .find_map(|line| line.strip_prefix("SigBlk:"))
                .expect("SigBlk line")
                .trim()
                .to_string()
        })
        .join()
        .expect("test thread")
    }

    /// Shows the bug found on the phone: without the reset, a child inherits
    /// the blocked mask (std does not clear it).
    #[test]
    fn blocked_signals_leak_into_children_without_the_reset() {
        assert_ne!(child_blocked_mask(false), "0000000000000000");
    }

    /// The supervisor, and so every service, starts with no signals blocked.
    #[test]
    fn supervisor_starts_with_no_blocked_signals() {
        assert_eq!(child_blocked_mask(true), "0000000000000000");
    }
}
