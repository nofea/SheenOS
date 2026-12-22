//! Directories for the sockets that a service shares with another account.

use std::fs::{self, DirBuilder, Permissions};
use std::io;
use std::os::unix::fs::{chown, DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};

use nix::unistd::{Group, User};
use sheen_service_spec::{GroupName, ServiceName};

/// Holds one directory per service that asks for one. Only root can write
/// here, so a service can't swap its directory for a link.
pub const BASE: &str = "/run/services";

/// Mode of a service's directory. The service may do anything in it, the group
/// may only look up files, and others may not enter. The setgid bit gives files
/// created in it the group, which the service itself isn't in.
const MODE: u32 = 0o2750;

/// Looks up the group that a service shares its directory with.
///
/// # Arguments
///
/// * `name` - The `runtime_dir_group` from the service file.
///
/// # Returns
///
/// The group.
///
/// # Errors
///
/// Returns `NotFound` if there is no such group, or the lookup's I/O error.
pub fn resolve_group(name: &GroupName) -> io::Result<Group> {
    Group::from_name(name.as_str())
        .map_err(io::Error::from)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("no group {}", name.as_str())))
}

/// Makes an empty directory for a service that is about to start. Whatever an
/// earlier run left there is deleted, so a dead socket never looks alive.
///
/// # Arguments
///
/// * `base` - Parent directory, normally `BASE`; created if missing.
/// * `name` - The service.
/// * `owner` - Account the service runs as.
/// * `group` - Group that may reach the files in it.
///
/// # Returns
///
/// The directory's path.
///
/// # Errors
///
/// Returns the I/O error of the step that failed.
pub fn create(base: &Path, name: &ServiceName, owner: &User, group: &Group) -> io::Result<PathBuf> {
    let dir = base.join(name.as_str());
    DirBuilder::new().recursive(true).mode(0o755).create(base)?;

    match fs::remove_dir_all(&dir) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }

    // Closed to everyone else until the owner and group are right.
    DirBuilder::new().mode(0o700).create(&dir)?;
    chown(&dir, Some(owner.uid.as_raw()), Some(group.gid.as_raw()))?;
    fs::set_permissions(&dir, Permissions::from_mode(MODE))?;

    Ok(dir)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{symlink, MetadataExt};

    use nix::unistd::{getgid, getuid};

    use super::*;

    /// Creates a directory for the service `demo`, owned by the test's own
    /// user and group, the only ones a non-root test may give it to.
    ///
    /// # Arguments
    ///
    /// * `base` - Parent directory.
    ///
    /// # Returns
    ///
    /// What `create` returns.
    ///
    /// # Panics
    ///
    /// If the test's own account can't be looked up.
    fn create_demo(base: &Path) -> io::Result<PathBuf> {
        let me = User::from_uid(getuid()).unwrap().unwrap();
        let my_group = Group::from_gid(getgid()).unwrap().unwrap();
        create(base, &ServiceName::new("demo").unwrap(), &me, &my_group)
    }

    /// Returns a path for a test's files that doesn't exist yet.
    ///
    /// # Arguments
    ///
    /// * `test` - Test name, to keep paths apart.
    ///
    /// # Returns
    ///
    /// The path.
    fn temp_base(test: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!("sheen-runtime-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        base
    }

    #[test]
    fn fr05_runtime_dir_is_closed_to_others_and_read_only_to_the_group() {
        let dir = create_demo(&temp_base("mode")).unwrap();

        assert_eq!(fs::metadata(&dir).unwrap().mode() & 0o7777, 0o2750);
        assert!(dir.ends_with("demo"));
    }

    #[test]
    fn fr05_runtime_dir_starts_empty_after_a_crash() {
        let base = temp_base("stale");
        let dir = create_demo(&base).unwrap();
        fs::write(dir.join("wayland-0"), "").unwrap();
        fs::create_dir(dir.join("nested")).unwrap();

        create_demo(&base).unwrap();

        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    }

    #[test]
    fn fr05_emptying_a_runtime_dir_does_not_follow_links() {
        let base = temp_base("link");
        let outside = temp_base("link-target");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("keep"), "").unwrap();
        let dir = create_demo(&base).unwrap();
        symlink(&outside, dir.join("link")).unwrap();

        create_demo(&base).unwrap();

        assert!(outside.join("keep").exists());
        assert!(!dir.join("link").exists());
    }

    #[test]
    fn fr05_unknown_group_is_an_error() {
        let error = resolve_group(&GroupName::new("no-such-sheen-group").unwrap()).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }
}
