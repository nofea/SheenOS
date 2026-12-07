//! Service lifecycle: start when dependencies are met, restart by policy,
//! stop on shutdown.

use std::fs;
use std::io;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use nix::sys::signal::{kill, Signal};
use nix::unistd::{Pid, User};
use sheen_service_spec::{RestartPolicy, ServiceSpec};

use crate::logbook::Logbook;

/// Root of the cgroup v2 hierarchy; each service gets a child directory.
const CGROUP_ROOT: &str = "/sys/fs/cgroup";

/// `PATH` given to every service; the environment is otherwise empty.
const SERVICE_PATH: &str = "/usr/sbin:/usr/bin:/sbin:/bin";

/// Shortest wait before restarting a service.
const MIN_RESTART_DELAY: Duration = Duration::from_secs(1);

/// Longest wait before restarting a service that keeps failing.
const MAX_RESTART_DELAY: Duration = Duration::from_secs(30);

/// A service that ran this long counts as healthy, resetting its back-off.
const HEALTHY_RUN: Duration = Duration::from_secs(60);

/// Where a service is in its lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// Waiting for its dependencies.
    Pending,
    /// Process is running.
    Running { pid: Pid, started_at: Instant },
    /// Exited and will not be restarted.
    Finished { success: bool },
    /// Exited and will be restarted at the given time.
    RestartAt(Instant),
}

/// One service and its runtime state.
struct Service {
    /// The validated definition.
    spec: ServiceSpec,
    /// Current lifecycle state.
    state: State,
    /// Delay before the next restart.
    restart_delay: Duration,
}

/// Runs a set of services.
pub struct Runner {
    /// Services in start order, so one pass over them respects `after`.
    services: Vec<Service>,
    /// Destination for service output and lifecycle events.
    logbook: Logbook,
}

impl Runner {
    /// Creates a runner; nothing is started until `start_ready`.
    ///
    /// # Arguments
    ///
    /// * `ordered` - Services already sorted by `start_order`.
    /// * `logbook` - Where to log.
    ///
    /// # Returns
    ///
    /// The runner.
    pub fn new(ordered: Vec<ServiceSpec>, logbook: Logbook) -> Self {
        let services = ordered
            .into_iter()
            .map(|spec| Service { spec, state: State::Pending, restart_delay: MIN_RESTART_DELAY })
            .collect();

        Self { services, logbook }
    }

    /// Starts every service whose dependencies are met and every service
    /// whose restart time has come.
    pub fn start_ready(&mut self) {
        let now = Instant::now();

        for index in 0..self.services.len() {
            let due = match self.services[index].state {
                State::Pending => self.dependencies_met(index),
                State::RestartAt(when) => when <= now,
                State::Running { .. } | State::Finished { .. } => false,
            };

            if due {
                self.start(index);
            }
        }
    }

    /// Records a process exit and applies the service's restart policy.
    /// Exits of processes that are not services are ignored.
    ///
    /// # Arguments
    ///
    /// * `pid` - The process that exited.
    /// * `status` - How it exited.
    pub fn on_exit(&mut self, pid: Pid, status: ExitStatus) {
        let Some(service) = self.services.iter_mut().find(|s| matches!(s.state, State::Running { pid: p, .. } if p == pid))
        else {
            return;
        };

        let State::Running { started_at, .. } = service.state else {
            return;
        };

        let success = status.success();
        let restart = match service.spec.restart {
            RestartPolicy::Never => false,
            RestartPolicy::OnFailure => !success,
            RestartPolicy::Always => true,
        };

        self.logbook.line(service.spec.name.as_str(), &format!("exited: {}", describe(status)));

        if !restart {
            service.state = State::Finished { success };
            return;
        }

        if started_at.elapsed() >= HEALTHY_RUN {
            service.restart_delay = MIN_RESTART_DELAY;
        }

        service.state = State::RestartAt(Instant::now() + service.restart_delay);
        service.restart_delay = (service.restart_delay * 2).min(MAX_RESTART_DELAY);
    }

    /// Sends `SIGTERM` to every running service's process group, in reverse
    /// start order, so dependents stop before what they depend on. Init
    /// kills whatever is left after its grace period.
    pub fn stop_all(&mut self) {
        for service in self.services.iter_mut().rev() {
            if let State::Running { pid, .. } = service.state {
                let _ = kill(Pid::from_raw(-pid.as_raw()), Signal::SIGTERM);
                service.state = State::Finished { success: true };
            }
        }
    }

    /// Checks whether every dependency of a service is ready: a long-running
    /// dependency must be running, a run-once one must have succeeded.
    ///
    /// # Arguments
    ///
    /// * `index` - Position of the service in `services`.
    ///
    /// # Returns
    ///
    /// `true` if the service may start.
    fn dependencies_met(&self, index: usize) -> bool {
        self.services[index].spec.after.iter().all(|dep| {
            self.services.iter().find(|s| &s.spec.name == dep).is_some_and(|s| match s.state {
                State::Running { .. } => s.spec.restart != RestartPolicy::Never,
                State::Finished { success } => success,
                State::Pending | State::RestartAt(_) => false,
            })
        })
    }

    /// Starts one service and records the result.
    ///
    /// # Arguments
    ///
    /// * `index` - Position of the service in `services`.
    fn start(&mut self, index: usize) {
        let service = &mut self.services[index];
        let name = service.spec.name.as_str().to_owned();

        match spawn(&service.spec, &self.logbook) {
            Ok(pid) => {
                service.state = State::Running { pid, started_at: Instant::now() };
                self.logbook.line(&name, &format!("started, pid {pid}"));
            }
            Err(error) => {
                self.logbook.line(&name, &format!("cannot start: {error}"));
                service.state = State::RestartAt(Instant::now() + service.restart_delay);
                service.restart_delay = (service.restart_delay * 2).min(MAX_RESTART_DELAY);
            }
        }
    }
}

/// Spawns a service's process as its configured user, with an empty
/// environment, its own process group, output captured to the log, and
/// placed in its own cgroup.
///
/// # Arguments
///
/// * `spec` - The service to run.
/// * `logbook` - Receives the process's stdout and stderr.
///
/// # Returns
///
/// The new process's PID.
///
/// # Errors
///
/// Returns an I/O error if the user does not exist or the program cannot be
/// started.
fn spawn(spec: &ServiceSpec, logbook: &Logbook) -> io::Result<Pid> {
    let user = User::from_name(spec.user.as_str())
        .map_err(io::Error::from)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("no user {}", spec.user.as_str())))?;

    // std calls setgroups(0) before setuid when uid is set, so the service
    // does not keep the supervisor's supplementary groups.
    let mut child = Command::new(&spec.exec[0])
        .args(&spec.exec[1..])
        .env_clear()
        .env("PATH", SERVICE_PATH)
        .current_dir("/")
        .uid(user.uid.as_raw())
        .gid(user.gid.as_raw())
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    let pid = Pid::from_raw(child.id() as i32);
    let name = spec.name.as_str();

    if let Some(stdout) = child.stdout.take() {
        logbook.capture(name.to_owned(), stdout);
    }

    if let Some(stderr) = child.stderr.take() {
        logbook.capture(name.to_owned(), stderr);
    }

    if let Err(error) = move_to_cgroup(name, pid) {
        logbook.line(name, &format!("cgroup setup failed: {error}"));
    }

    Ok(pid)
}

/// Moves a process into `/sys/fs/cgroup/<service>`.
///
/// Known gap: processes the service forks before this write stay in the
/// supervisor's cgroup. Spawning straight into the cgroup needs
/// `clone3(CLONE_INTO_CGROUP)`, planned with the sandboxing work.
///
/// # Arguments
///
/// * `name` - Service name; validated, so safe as a directory name.
/// * `pid` - Process to move.
///
/// # Errors
///
/// Returns the I/O error from creating the cgroup or writing the PID.
fn move_to_cgroup(name: &str, pid: Pid) -> io::Result<()> {
    let dir = Path::new(CGROUP_ROOT).join(name);

    match fs::create_dir(&dir) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }

    fs::write(dir.join("cgroup.procs"), pid.as_raw().to_string())
}

/// Describes an exit status for the log.
///
/// # Arguments
///
/// * `status` - The exit status.
///
/// # Returns
///
/// `code N` or `signal N`.
fn describe(status: ExitStatus) -> String {
    match (status.code(), status.signal()) {
        (Some(code), _) => format!("code {code}"),
        (None, Some(signal)) => format!("signal {signal}"),
        (None, None) => "unknown".to_owned(),
    }
}
