//! Service lifecycle: start when dependencies are met, restart by policy,
//! stop on shutdown.

use std::io;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use nix::sys::signal::{kill, Signal};
use nix::unistd::{Pid, User};
use sheen_process::limits::{apply_before_exec, Limits};
use sheen_process::{cgroup, join_cgroup_before_exec};
use sheen_service_spec::{Privileges, RestartPolicy, ServiceSpec, UserName};

use crate::logbook::Logbook;
use crate::runtime_dir;

/// `PATH` given to every service. Only a runtime directory adds to it.
const SERVICE_PATH: &str = "/usr/sbin:/usr/bin:/sbin:/bin";

/// The marker of the developer image, from the `sheen-dev-access` package.
const DEV_IMAGE: &str = "/etc/sheen/dev-image";

/// Shortest wait before restarting a service.
const MIN_RESTART_DELAY: Duration = Duration::from_secs(1);

/// Longest wait before restarting a service that keeps failing.
const MAX_RESTART_DELAY: Duration = Duration::from_secs(30);

/// A service that ran this long counts as healthy, resetting its back-off.
const HEALTHY_RUN: Duration = Duration::from_secs(60);

/// Longest wait at start-up for a crashed supervisor's processes to die.
/// `SIGKILL` normally takes milliseconds; a process stuck in the kernel must
/// not keep every service, SSH included, from starting.
const LEFTOVER_GRACE: Duration = Duration::from_secs(2);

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
            .map(|spec| Service {
                spec,
                state: State::Pending,
                restart_delay: MIN_RESTART_DELAY,
            })
            .collect();

        Self { services, logbook }
    }

    /// Kills every process still in a service's cgroup, and waits for them to
    /// be gone so that ports and other resources they held are free.
    ///
    /// Call once, before the first `start_ready`. Anything found then was left
    /// by a previous supervisor: its services if it crashed, or open SSH
    /// sessions, which are outside dropbear's process group. Doing this on
    /// every service restart would drop those sessions whenever dropbear dies.
    pub fn kill_leftovers(&self) {
        let mut killed = Vec::new();

        for service in &self.services {
            let name = service.spec.name.as_str();
            let dir = cgroup::service_dir(name);

            match cgroup::kill_all(&dir) {
                Ok(true) => {
                    self.logbook
                        .line(name, "killing processes left by the previous supervisor");
                    killed.push((name, dir));
                }
                Ok(false) => {}
                Err(error) => self.logbook.line(name, &format!("cannot kill leftovers: {error}")),
            }
        }

        // One deadline for all of them, since they are dying in parallel.
        let deadline = Instant::now() + LEFTOVER_GRACE;

        for (name, dir) in killed {
            if !cgroup::wait_until_empty(&dir, deadline) {
                self.logbook
                    .line(name, "leftover processes are still running; starting anyway");
            }
        }
    }

    /// Starts every service whose dependencies are met and every service
    /// whose restart time has come.
    pub fn start_ready(&mut self) {
        let now = Instant::now();

        // Services are in start order, so a dependency started earlier in
        // this pass already counts for the services after it.
        for index in 0..self.services.len() {
            if self.is_due(index, now) {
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
        let Some(service) = self
            .services
            .iter_mut()
            .find(|s| matches!(s.state, State::Running { pid: p, .. } if p == pid))
        else {
            return;
        };

        let State::Running { started_at, .. } = service.state else {
            return;
        };

        let success = status.success();
        self.logbook
            .line(service.spec.name.as_str(), &format!("exited: {}", describe(status)));

        if !restarts(service.spec.restart, success) {
            service.state = State::Finished { success };
            return;
        }

        service.schedule_restart(started_at.elapsed());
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

    /// Checks whether a service should be started now: a pending one once
    /// its dependencies are ready, a restarting one once its wait is over.
    ///
    /// # Arguments
    ///
    /// * `index` - Position of the service in `services`.
    /// * `now` - The current time.
    ///
    /// # Returns
    ///
    /// `true` if the service should be started.
    fn is_due(&self, index: usize, now: Instant) -> bool {
        match self.services[index].state {
            State::Pending => self.dependencies_met(index),
            State::RestartAt(when) => when <= now,
            State::Running { .. } | State::Finished { .. } => false,
        }
    }

    /// Checks whether every dependency of a service is ready. An `always`
    /// dependency must be running. Any other policy ends with a successful
    /// exit, so the dependency must have got there.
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
            self.services
                .iter()
                .find(|s| &s.spec.name == dep)
                .is_some_and(|s| match s.state {
                    State::Running { .. } => s.spec.restart == RestartPolicy::Always,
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
                service.state = State::Running {
                    pid,
                    started_at: Instant::now(),
                };
                self.logbook.line(&name, &format!("started, pid {pid}"));
            }
            Err(error) => {
                self.logbook.line(&name, &format!("cannot start: {error}"));
                service.schedule_restart(Duration::ZERO);
            }
        }
    }
}

impl Service {
    /// Moves the service to `RestartAt`, applying the back-off.
    ///
    /// # Arguments
    ///
    /// * `ran_for` - How long the last process ran; zero if it never started.
    fn schedule_restart(&mut self, ran_for: Duration) {
        let (wait, next) = back_off(self.restart_delay, ran_for);
        self.state = State::RestartAt(Instant::now() + wait);
        self.restart_delay = next;
    }
}

/// Decides whether a service is restarted after its process exits.
///
/// # Arguments
///
/// * `policy` - The service's restart policy.
/// * `success` - Whether the process exited with code 0.
///
/// # Returns
///
/// `true` if the service should be started again.
fn restarts(policy: RestartPolicy, success: bool) -> bool {
    match policy {
        RestartPolicy::Never => false,
        RestartPolicy::OnFailure => !success,
        RestartPolicy::Always => true,
    }
}

/// Computes the exponential back-off for a restart. The wait doubles after
/// each restart, from `MIN_RESTART_DELAY` up to `MAX_RESTART_DELAY`, and
/// falls back to the minimum after a healthy run.
///
/// # Arguments
///
/// * `delay` - The delay saved after the previous restart.
/// * `ran_for` - How long the last process ran; zero if it never started.
///
/// # Returns
///
/// The wait before this restart, and the delay to save for the next one.
fn back_off(delay: Duration, ran_for: Duration) -> (Duration, Duration) {
    let wait = if ran_for >= HEALTHY_RUN {
        MIN_RESTART_DELAY
    } else {
        delay
    };

    (wait, (wait * 2).min(MAX_RESTART_DELAY))
}

/// Spawns a service's process as its configured user, with an empty
/// environment, its own process group, output captured to the log, and
/// placed in its own cgroup before it runs any of its own code. It keeps only
/// the privileges that its file lists (decision 46).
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
/// Returns an I/O error if the user or group does not exist, the runtime
/// directory or the cgroup cannot be made, a limit cannot be applied, or the
/// program cannot be started.
fn spawn(spec: &ServiceSpec, logbook: &Logbook) -> io::Result<Pid> {
    let name = spec.name.as_str();
    let user = resolve_user(&spec.user)?;
    let runtime_dir = match &spec.runtime_dir_group {
        Some(group) => {
            let group = runtime_dir::resolve_group(group)?;
            Some(runtime_dir::create(
                Path::new(runtime_dir::BASE),
                &spec.name,
                &user,
                &group,
            )?)
        }
        None => None,
    };
    let mut command = service_command(spec, runtime_dir.as_deref());

    // Before the limits, which take away the right to open it. A service without its
    // cgroup couldn't be ended reliably, so it doesn't start (decision 46).
    let procs = cgroup::open_procs(&cgroup::service_dir(name))
        .map_err(|error| io::Error::new(error.kind(), format!("no cgroup: {error}")))?;
    join_cgroup_before_exec(&mut command, procs);
    apply_before_exec(&mut command, &user, &limits(&spec.privileges, is_developer_image())?)?;

    let mut child = command.spawn()?;
    let pid = Pid::from_raw(child.id() as i32);

    if let Some(stdout) = child.stdout.take() {
        logbook.capture(name.to_owned(), stdout);
    }

    if let Some(stderr) = child.stderr.take() {
        logbook.capture(name.to_owned(), stderr);
    }

    Ok(pid)
}

/// Checks whether this is a developer image, the only one with services that keep all of
/// root's power.
///
/// # Returns
///
/// True if the package with the developer services is installed.
fn is_developer_image() -> bool {
    Path::new(DEV_IMAGE).exists()
}

/// Works out what a service keeps.
///
/// # Arguments
///
/// * `privileges` - What its file lists.
/// * `developer` - Whether this is a developer image.
///
/// # Returns
///
/// The limits.
///
/// # Errors
///
/// Returns `PermissionDenied` if the service wants all capabilities and this isn't a
/// developer image.
fn limits(privileges: &Privileges, developer: bool) -> io::Result<Limits> {
    let all = privileges.has_all_capabilities();

    if all && !developer {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "only developer images may have a service with all capabilities",
        ));
    }

    Ok(Limits {
        capabilities: (!all).then_some(privileges.capabilities),
        modem_socket: privileges.modem_socket,
        write_paths: privileges.write_paths.clone(),
    })
}

/// Looks up a service's configured user in the account database.
///
/// # Arguments
///
/// * `name` - The `user` from the service file.
///
/// # Returns
///
/// The account, with its UID and primary GID.
///
/// # Errors
///
/// Returns `NotFound` if there is no such user, or the lookup's I/O error.
fn resolve_user(name: &UserName) -> io::Result<User> {
    User::from_name(name.as_str())
        .map_err(io::Error::from)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("no user {}", name.as_str())))
}

/// Builds the command for a service: its argv run directly, with an empty environment except `PATH` and the runtime directory, in `/`,
/// in its own process group, and with stdout and stderr piped for the log. The
/// switch to its user is a part of its limits.
///
/// # Arguments
///
/// * `spec` - The service to run.
/// * `runtime_dir` - The service's directory for sockets, if it has one.
///
/// # Returns
///
/// The command, ready to spawn.
fn service_command(spec: &ServiceSpec, runtime_dir: Option<&Path>) -> Command {
    let mut command = Command::new(&spec.exec[0]);
    command
        .args(&spec.exec[1..])
        .env_clear()
        .env("PATH", SERVICE_PATH)
        .current_dir("/")
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    if let Some(dir) = runtime_dir {
        command.env("XDG_RUNTIME_DIR", dir);
    }

    command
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

#[cfg(test)]
mod tests {
    use std::io::Read;

    use sheen_service_spec::parse_service;

    use super::*;

    /// Builds a service from its parts, through the same parser the
    /// supervisor uses.
    ///
    /// # Arguments
    ///
    /// * `name` - Service name.
    /// * `exec` - Program and arguments.
    /// * `after` - Dependencies.
    /// * `restart` - Restart policy as written in a service file.
    ///
    /// # Returns
    ///
    /// The validated service, running as root.
    ///
    /// # Panics
    ///
    /// If the parts do not form a valid service.
    fn service(name: &str, exec: &[&str], after: &[&str], restart: &str) -> ServiceSpec {
        let exec: Vec<String> = exec.iter().map(|arg| format!("{arg:?}")).collect();
        let after: Vec<String> = after.iter().map(|dep| format!("{dep:?}")).collect();
        let text = format!(
            "exec = [{}]\nuser = \"root\"\nafter = [{}]\nrestart = \"{restart}\"",
            exec.join(", "),
            after.join(", ")
        );
        parse_service(name, &text).unwrap()
    }

    /// Builds a runner over services already in start order, logging to a
    /// temporary file.
    ///
    /// # Arguments
    ///
    /// * `test` - Test name, to keep log files apart.
    /// * `ordered` - Services in start order.
    ///
    /// # Returns
    ///
    /// A runner with every service pending.
    fn runner(test: &str, ordered: Vec<ServiceSpec>) -> Runner {
        let log = std::env::temp_dir().join(format!("sheen-runner-{test}-{}", std::process::id()));
        Runner::new(ordered, Logbook::start(log))
    }

    /// Finds a program on the host's `PATH`, so the test does not assume
    /// where the host keeps it.
    ///
    /// # Arguments
    ///
    /// * `name` - Program name.
    ///
    /// # Returns
    ///
    /// The program's absolute path.
    ///
    /// # Panics
    ///
    /// If the program is not on `PATH`.
    fn host_program(name: &str) -> String {
        let path = std::env::var_os("PATH").unwrap();
        let found = std::env::split_paths(&path)
            .map(|dir| dir.join(name))
            .find(|candidate| candidate.is_file())
            .unwrap();
        found.to_str().unwrap().to_owned()
    }

    #[test]
    fn fr04_never_policy_does_not_restart() {
        assert!(!restarts(RestartPolicy::Never, true));
        assert!(!restarts(RestartPolicy::Never, false));
    }

    #[test]
    fn fr04_on_failure_policy_restarts_only_failures() {
        assert!(!restarts(RestartPolicy::OnFailure, true));
        assert!(restarts(RestartPolicy::OnFailure, false));
    }

    #[test]
    fn fr04_always_policy_restarts_every_exit() {
        assert!(restarts(RestartPolicy::Always, true));
        assert!(restarts(RestartPolicy::Always, false));
    }

    #[test]
    fn fr04_back_off_doubles_from_1_s_up_to_30_s() {
        let mut delay = MIN_RESTART_DELAY;
        let mut waits = Vec::new();

        for _ in 0..7 {
            let (wait, next) = back_off(delay, Duration::ZERO);
            waits.push(wait.as_secs());
            delay = next;
        }

        assert_eq!(waits, [1, 2, 4, 8, 16, 30, 30]);
    }

    #[test]
    fn fr04_healthy_run_resets_back_off() {
        let (wait, next) = back_off(MAX_RESTART_DELAY, HEALTHY_RUN);

        assert_eq!(wait, MIN_RESTART_DELAY);
        assert_eq!(next, 2 * MIN_RESTART_DELAY);
    }

    #[test]
    fn fr04_short_run_keeps_back_off() {
        let (wait, _) = back_off(MAX_RESTART_DELAY, HEALTHY_RUN - Duration::from_millis(1));

        assert_eq!(wait, MAX_RESTART_DELAY);
    }

    #[test]
    fn fr03_service_waits_for_its_dependency() {
        let mut runner = runner(
            "order",
            vec![
                service("a", &["/bin/true"], &[], "always"),
                service("b", &["/bin/true"], &["a"], "always"),
            ],
        );
        let now = Instant::now();

        assert!(runner.is_due(0, now));
        assert!(!runner.is_due(1, now));

        runner.services[0].state = State::Running {
            pid: Pid::from_raw(1),
            started_at: now,
        };

        assert!(runner.is_due(1, now));
    }

    #[test]
    fn fr03_run_once_dependency_must_succeed_first() {
        let mut runner = runner(
            "once",
            vec![
                service("setup", &["/bin/true"], &[], "never"),
                service("b", &["/bin/true"], &["setup"], "always"),
            ],
        );
        let now = Instant::now();

        runner.services[0].state = State::Running {
            pid: Pid::from_raw(1),
            started_at: now,
        };
        assert!(!runner.is_due(1, now));

        runner.services[0].state = State::Finished { success: false };
        assert!(!runner.is_due(1, now));

        runner.services[0].state = State::Finished { success: true };
        assert!(runner.is_due(1, now));
    }

    #[test]
    fn fr03_retried_run_once_dependency_must_succeed_first() {
        let mut runner = runner(
            "retried-once",
            vec![
                service("setup", &["/bin/true"], &[], "on-failure"),
                service("b", &["/bin/true"], &["setup"], "always"),
            ],
        );
        let now = Instant::now();

        runner.services[0].state = State::Running {
            pid: Pid::from_raw(1),
            started_at: now,
        };
        assert!(!runner.is_due(1, now));

        runner.services[0].state = State::RestartAt(now + MIN_RESTART_DELAY);
        assert!(!runner.is_due(1, now));

        runner.services[0].state = State::Finished { success: true };
        assert!(runner.is_due(1, now));
    }

    #[test]
    fn fr03_restarting_dependency_holds_back_dependents() {
        let mut runner = runner(
            "restarting",
            vec![
                service("a", &["/bin/true"], &[], "always"),
                service("b", &["/bin/true"], &["a"], "always"),
            ],
        );
        let now = Instant::now();
        runner.services[0].state = State::RestartAt(now + MIN_RESTART_DELAY);

        assert!(!runner.is_due(0, now));
        assert!(!runner.is_due(1, now));
        assert!(runner.is_due(0, now + MIN_RESTART_DELAY));
    }

    #[test]
    fn fr05_resolves_the_configured_user() {
        let user = resolve_user(&UserName::new("root").unwrap()).unwrap();

        assert_eq!(user.uid.as_raw(), 0);
    }

    #[test]
    fn fr05_unknown_user_is_an_error() {
        let error = resolve_user(&UserName::new("no-such-sheen-user").unwrap()).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn t4_a_service_keeps_only_what_its_file_lists() {
        let mut privileges = Privileges::default();
        assert_eq!(limits(&privileges, true).unwrap().capabilities, Some(0));

        privileges.capabilities = 1 << 25;
        privileges.modem_socket = true;
        privileges.write_paths = Some(vec!["/run/example".into()]);
        let limits = limits(&privileges, false).unwrap();
        assert_eq!(limits.capabilities, Some(1 << 25));
        assert!(limits.modem_socket);
        assert_eq!(limits.write_paths, privileges.write_paths);
    }

    #[test]
    fn t4_all_capabilities_only_in_a_developer_image() {
        let text = "exec = [\"/bin/true\"]\nuser = \"root\"\nrestart = \"always\"\ncapabilities = [\"all\"]";
        let privileges = parse_service("sshd", text).unwrap().privileges;
        assert_eq!(limits(&privileges, true).unwrap().capabilities, None);
        assert_eq!(
            limits(&privileges, false).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
    }

    #[test]
    fn fr05_environment_is_empty_except_path() {
        let spec = service("env", &[&host_program("env")], &[], "never");
        let mut child = service_command(&spec, None).spawn().unwrap();
        let mut output = String::new();
        child.stdout.take().unwrap().read_to_string(&mut output).unwrap();
        child.wait().unwrap();

        assert_eq!(output, format!("PATH={SERVICE_PATH}\n"));
    }

    #[test]
    fn fr05_environment_names_the_runtime_dir_if_there_is_one() {
        let spec = service("env", &[&host_program("env")], &[], "never");
        let dir = Path::new("/run/services/env");
        let output = service_command(&spec, Some(dir)).output().unwrap();
        let mut lines: Vec<&str> = std::str::from_utf8(&output.stdout).unwrap().lines().collect();
        lines.sort_unstable();

        assert_eq!(
            lines,
            [&format!("PATH={SERVICE_PATH}"), "XDG_RUNTIME_DIR=/run/services/env"]
        );
    }
}
