//! Parsing and validation of a single service definition, and the rules it shares with apps.

use std::fmt;

use serde::Deserialize;

use crate::privileges::Privileges;

/// Longest service or user name accepted.
const MAX_NAME_LEN: usize = 32;

/// Most argv entries an `exec` line may have.
const MAX_EXEC_ARGS: usize = 64;

/// Longest single argv entry accepted, in bytes.
const MAX_ARG_LEN: usize = 4096;

/// Most dependencies a service may list in `after`.
const MAX_AFTER: usize = 32;

/// The service that serves the modem its EFS data, which can't be made again (T18), and
/// the option with which it never writes to it.
const MODEM_DATA_SERVICE: &str = "rmtfs";
const READ_ONLY: &str = "-r";

/// A validated service name: 1 to 32 characters of `a-z`, `0-9` and `-`,
/// starting with a letter.
///
/// The restricted alphabet makes the name safe to use as a cgroup directory
/// and in log lines without escaping.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ServiceName(String);

impl ServiceName {
    /// Validates and wraps a service name.
    ///
    /// # Arguments
    ///
    /// * `name` - Candidate name, usually a file stem.
    ///
    /// # Returns
    ///
    /// The validated name.
    ///
    /// # Errors
    ///
    /// Returns `SpecError::InvalidName` if the name is empty, too long, or
    /// uses characters outside `a-z`, `0-9` and `-`.
    pub fn new(name: &str) -> Result<Self, SpecError> {
        if is_valid_identifier(name) {
            Ok(Self(name.to_owned()))
        } else {
            Err(SpecError::InvalidName(name.to_owned()))
        }
    }

    /// Returns the name as a string slice.
    ///
    /// # Returns
    ///
    /// The validated name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ServiceName {
    /// Writes the name unchanged.
    ///
    /// # Arguments
    ///
    /// * `f` - Destination formatter.
    ///
    /// # Returns
    ///
    /// The formatter's result.
    ///
    /// # Errors
    ///
    /// Propagates formatter errors.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A validated account name for the user a service runs as. Uses the same
/// alphabet as `ServiceName`, which also rejects anything that could be
/// mistaken for a numeric ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserName(String);

impl UserName {
    /// Validates and wraps an account name.
    ///
    /// # Arguments
    ///
    /// * `name` - Candidate account name.
    ///
    /// # Returns
    ///
    /// The validated name.
    ///
    /// # Errors
    ///
    /// Returns `SpecError::InvalidUser` if the name fails validation.
    pub fn new(name: &str) -> Result<Self, SpecError> {
        if is_valid_identifier(name) {
            Ok(Self(name.to_owned()))
        } else {
            Err(SpecError::InvalidUser(name.to_owned()))
        }
    }

    /// Returns the name as a string slice.
    ///
    /// # Returns
    ///
    /// The validated account name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A validated name of a group that a service shares its runtime directory
/// with. Follows the same rule as `UserName`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupName(String);

impl GroupName {
    /// Validates and wraps a group name.
    ///
    /// # Arguments
    ///
    /// * `name` - Candidate group name.
    ///
    /// # Returns
    ///
    /// The validated name.
    ///
    /// # Errors
    ///
    /// Returns `SpecError::InvalidGroup` if the name fails validation.
    pub fn new(name: &str) -> Result<Self, SpecError> {
        if is_valid_identifier(name) {
            Ok(Self(name.to_owned()))
        } else {
            Err(SpecError::InvalidGroup(name.to_owned()))
        }
    }

    /// Returns the name as a string slice.
    ///
    /// # Returns
    ///
    /// The validated group name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What the supervisor does when a service's process exits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RestartPolicy {
    /// Run once; used for setup tasks. Dependents wait for it to succeed.
    Never,
    /// Run until it succeeds: restart only after a non-zero exit or a signal.
    /// Dependents wait for that success, so a daemon needs `Always` instead.
    OnFailure,
    /// Restart whenever the process exits.
    Always,
}

/// A fully validated service definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceSpec {
    /// Unique name, taken from the file stem.
    pub name: ServiceName,
    /// Program and arguments, run directly without a shell.
    pub exec: Vec<String>,
    /// Account the process runs as. Required, so privilege is always a
    /// visible decision in the service file.
    pub user: UserName,
    /// Group that may reach the service's sockets. If set, the service gets a
    /// directory for them; its path is never up to the service file.
    pub runtime_dir_group: Option<GroupName>,
    /// What it may do beyond an ordinary program.
    pub privileges: Privileges,
    /// Services that must be started before this one.
    pub after: Vec<ServiceName>,
    /// Behaviour when the process exits.
    pub restart: RestartPolicy,
}

/// Why a service definition was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpecError {
    /// The file is not valid TOML or has missing, extra or mistyped keys.
    Syntax(String),
    /// A service name or app ID fails validation.
    InvalidName(String),
    /// An app's displayed name fails validation.
    InvalidLabel(String),
    /// The `user` value fails validation.
    InvalidUser(String),
    /// The `runtime_dir_group` value fails validation.
    InvalidGroup(String),
    /// `exec` is empty, too long, or its program is not an absolute path.
    InvalidExec(String),
    /// The capabilities, folders or modem access aren't possible for this service.
    InvalidPrivileges(String),
    /// `after` lists too many services.
    TooManyDependencies(usize),
}

impl fmt::Display for SpecError {
    /// Writes a one-line, log-friendly description.
    ///
    /// # Arguments
    ///
    /// * `f` - Destination formatter.
    ///
    /// # Returns
    ///
    /// The formatter's result.
    ///
    /// # Errors
    ///
    /// Propagates formatter errors.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(detail) => write!(f, "syntax error: {detail}"),
            Self::InvalidName(name) => write!(f, "invalid name {name:?}"),
            Self::InvalidLabel(label) => write!(f, "invalid displayed name {label:?}"),
            Self::InvalidUser(name) => write!(f, "invalid user name {name:?}"),
            Self::InvalidGroup(name) => write!(f, "invalid group name {name:?}"),
            Self::InvalidExec(reason) => write!(f, "invalid exec: {reason}"),
            Self::InvalidPrivileges(reason) => write!(f, "invalid privileges: {reason}"),
            Self::TooManyDependencies(count) => {
                write!(f, "{count} dependencies listed, at most {MAX_AFTER} allowed")
            }
        }
    }
}

impl std::error::Error for SpecError {}

/// The file's raw shape, before validation.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSpec {
    exec: Vec<String>,
    user: String,
    runtime_dir_group: Option<String>,
    #[serde(default)]
    capabilities: Vec<String>,
    #[serde(default)]
    modem_socket: bool,
    write_paths: Option<Vec<String>>,
    #[serde(default)]
    after: Vec<String>,
    restart: RestartPolicy,
}

/// Parses and validates one service file.
///
/// # Arguments
///
/// * `name` - Service name, normally the file stem.
/// * `text` - The file's contents.
///
/// # Returns
///
/// The validated service definition.
///
/// # Errors
///
/// Returns a `SpecError` describing the first problem found.
pub fn parse_service(name: &str, text: &str) -> Result<ServiceSpec, SpecError> {
    let name = ServiceName::new(name)?;
    let raw: RawSpec = toml::from_str(text).map_err(|e| SpecError::Syntax(e.message().to_owned()))?;
    validate_exec(&raw.exec)?;

    if raw.after.len() > MAX_AFTER {
        return Err(SpecError::TooManyDependencies(raw.after.len()));
    }

    let after = raw
        .after
        .iter()
        .map(|dep| ServiceName::new(dep))
        .collect::<Result<Vec<_>, _>>()?;

    if name.as_str() == MODEM_DATA_SERVICE && !raw.exec.iter().any(|argument| argument == READ_ONLY) {
        return Err(SpecError::InvalidExec(format!(
            "{MODEM_DATA_SERVICE} must run with {READ_ONLY}, or the modem could damage its data"
        )));
    }

    let privileges = Privileges::new(
        name.as_str(),
        &raw.user,
        &raw.capabilities,
        raw.modem_socket,
        raw.write_paths,
    )?;

    Ok(ServiceSpec {
        name,
        exec: raw.exec,
        user: UserName::new(&raw.user)?,
        runtime_dir_group: raw.runtime_dir_group.as_deref().map(GroupName::new).transpose()?,
        privileges,
        after,
        restart: raw.restart,
    })
}

/// Checks that an argv list is bounded and starts with an absolute path,
/// so the program run never depends on `PATH`.
///
/// # Arguments
///
/// * `exec` - Program followed by its arguments.
///
/// # Errors
///
/// Returns `SpecError::InvalidExec` naming the first problem.
pub(crate) fn validate_exec(exec: &[String]) -> Result<(), SpecError> {
    let Some(program) = exec.first() else {
        return Err(SpecError::InvalidExec("empty".to_owned()));
    };

    if !program.starts_with('/') {
        return Err(SpecError::InvalidExec(format!("{program:?} is not an absolute path")));
    }

    if exec.len() > MAX_EXEC_ARGS {
        return Err(SpecError::InvalidExec(format!("more than {MAX_EXEC_ARGS} arguments")));
    }

    let has_bad_arg = exec.iter().any(|arg| arg.len() > MAX_ARG_LEN || arg.contains('\0'));

    if has_bad_arg {
        return Err(SpecError::InvalidExec("argument too long or contains NUL".to_owned()));
    }

    Ok(())
}

/// Checks the shared name rule for services, users, groups and apps.
///
/// # Arguments
///
/// * `name` - Candidate name.
///
/// # Returns
///
/// `true` if the name is 1 to 32 characters of `a-z`, `0-9` and `-`,
/// starting with a letter.
pub(crate) fn is_valid_identifier(name: &str) -> bool {
    let starts_with_letter = name.chars().next().is_some_and(|c| c.is_ascii_lowercase());
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';

    starts_with_letter && name.len() <= MAX_NAME_LEN && name.chars().all(allowed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SSHD: &str = r#"
        exec = ["/usr/sbin/dropbear", "-F", "-E", "-s"]
        user = "root"
        after = ["usb-gadget"]
        restart = "always"
    "#;

    #[test]
    fn parses_valid_service() {
        let spec = parse_service("sshd", SSHD).unwrap();

        assert_eq!(spec.name.as_str(), "sshd");
        assert_eq!(spec.exec[0], "/usr/sbin/dropbear");
        assert_eq!(spec.user.as_str(), "root");
        assert_eq!(spec.after, vec![ServiceName::new("usb-gadget").unwrap()]);
        assert_eq!(spec.restart, RestartPolicy::Always);
    }

    #[test]
    fn after_defaults_to_empty() {
        let text = "exec = [\"/bin/true\"]\nuser = \"root\"\nrestart = \"never\"";

        assert!(parse_service("setup", text).unwrap().after.is_empty());
    }

    #[test]
    fn rejects_unknown_keys() {
        let text = format!("{SSHD}\nshell = true");

        assert!(matches!(parse_service("sshd", &text), Err(SpecError::Syntax(_))));
    }

    #[test]
    fn rejects_missing_user() {
        let text = "exec = [\"/bin/true\"]\nrestart = \"never\"";

        assert!(matches!(parse_service("x", text), Err(SpecError::Syntax(_))));
    }

    #[test]
    fn rejects_relative_program() {
        let text = "exec = [\"dropbear\"]\nuser = \"root\"\nrestart = \"never\"";

        assert!(matches!(parse_service("x", text), Err(SpecError::InvalidExec(_))));
    }

    #[test]
    fn rejects_empty_exec() {
        let text = "exec = []\nuser = \"root\"\nrestart = \"never\"";

        assert!(matches!(parse_service("x", text), Err(SpecError::InvalidExec(_))));
    }

    /// Damaged EFS data ends calls for good, so this must not depend on anyone's care.
    #[test]
    fn t18_rmtfs_must_run_read_only() {
        let service = |name: &str, options: &str| {
            let text = format!("exec = [\"/usr/bin/rmtfs\", {options}]\nuser = \"rmtfs\"\nrestart = \"always\"");
            parse_service(name, &text)
        };
        assert!(service("rmtfs", "\"-r\", \"-P\", \"-s\"").is_ok());

        for missing in ["\"-P\", \"-s\"", "\"-rP\"", "\"-R\"", "\"-P -r\""] {
            assert!(service("rmtfs", missing).is_err(), "{missing}");
        }
    }

    #[test]
    fn rejects_bad_names() {
        for bad in ["", "Sshd", "1abc", "../etc", "a b", "a/b", &"a".repeat(33)] {
            assert!(ServiceName::new(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn rejects_bad_dependency_name() {
        let text = "exec = [\"/bin/true\"]\nuser = \"root\"\nafter = [\"../x\"]\nrestart = \"never\"";

        assert!(matches!(parse_service("x", text), Err(SpecError::InvalidName(_))));
    }

    #[test]
    fn runtime_dir_is_off_unless_a_group_is_named() {
        let shared = format!("{SSHD}\nruntime_dir_group = \"app\"");
        let group = parse_service("compositor", &shared).unwrap().runtime_dir_group;

        assert_eq!(group, Some(GroupName::new("app").unwrap()));
        assert_eq!(parse_service("sshd", SSHD).unwrap().runtime_dir_group, None);
    }

    #[test]
    fn rejects_a_path_or_number_as_runtime_dir_group() {
        for bad in ["/run/x", "../app", "0", ""] {
            let text = format!("{SSHD}\nruntime_dir_group = {bad:?}");

            assert!(
                matches!(parse_service("x", &text), Err(SpecError::InvalidGroup(_))),
                "{bad:?} should be rejected"
            );
        }
    }

    #[test]
    fn rejects_numeric_user() {
        let text = "exec = [\"/bin/true\"]\nuser = \"0\"\nrestart = \"never\"";

        assert!(matches!(parse_service("x", text), Err(SpecError::InvalidUser(_))));
    }
}
