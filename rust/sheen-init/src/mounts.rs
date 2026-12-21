//! Early filesystem mounts needed before any service can run.

use nix::errno::Errno;
use nix::mount::{mount, MsFlags};
use nix::sys::stat::Mode;
use nix::unistd::mkdir;

/// One filesystem PID 1 mounts at boot.
struct EarlyMount {
    /// Filesystem type, also used as the source name.
    fstype: &'static str,
    /// Mount point.
    target: &'static str,
    /// Hardening flags such as `nosuid`.
    flags: MsFlags,
    /// Filesystem-specific options.
    options: &'static str,
}

/// Flags for virtual filesystems that never hold programs or devices.
const NO_EXEC_DEV_SUID: MsFlags = MsFlags::MS_NOSUID.union(MsFlags::MS_NODEV).union(MsFlags::MS_NOEXEC);

/// Flags for writable scratch filesystems.
const NO_DEV_SUID: MsFlags = MsFlags::MS_NOSUID.union(MsFlags::MS_NODEV);

/// Mounts in order; later entries live inside earlier ones.
const EARLY_MOUNTS: &[EarlyMount] = &[
    EarlyMount {
        fstype: "proc",
        target: "/proc",
        flags: NO_EXEC_DEV_SUID,
        options: "hidepid=invisible",
    },
    EarlyMount {
        fstype: "sysfs",
        target: "/sys",
        flags: NO_EXEC_DEV_SUID,
        options: "",
    },
    EarlyMount {
        fstype: "cgroup2",
        target: "/sys/fs/cgroup",
        flags: NO_EXEC_DEV_SUID,
        options: "nsdelegate",
    },
    EarlyMount {
        fstype: "devtmpfs",
        target: "/dev",
        flags: MsFlags::MS_NOSUID,
        options: "mode=0755",
    },
    EarlyMount {
        fstype: "devpts",
        target: "/dev/pts",
        flags: MsFlags::MS_NOSUID.union(MsFlags::MS_NOEXEC),
        options: "gid=5,mode=0620,ptmxmode=0666",
    },
    EarlyMount {
        fstype: "tmpfs",
        target: "/dev/shm",
        flags: NO_DEV_SUID,
        options: "mode=1777",
    },
    EarlyMount {
        fstype: "tmpfs",
        target: "/run",
        flags: NO_DEV_SUID,
        options: "mode=0755",
    },
    EarlyMount {
        fstype: "tmpfs",
        target: "/tmp",
        flags: NO_DEV_SUID,
        options: "mode=1777",
    },
];

/// Mounts every early filesystem. Failures are logged, not fatal: a phone
/// that boots with a missing mount can still be reached and diagnosed.
pub fn mount_early_filesystems() {
    for entry in EARLY_MOUNTS {
        if let Err(error) = mount_one(entry) {
            crate::log(&format!("mount {} on {} failed: {error}", entry.fstype, entry.target));
        }
    }
}

/// Creates the mount point if needed and mounts one filesystem.
///
/// # Arguments
///
/// * `entry` - The filesystem to mount.
///
/// # Errors
///
/// Returns the `Errno` from `mkdir` or `mount`. `EBUSY` is treated as
/// success, because the kernel may already have mounted it (for example
/// `devtmpfs` with `CONFIG_DEVTMPFS_MOUNT`).
fn mount_one(entry: &EarlyMount) -> Result<(), Errno> {
    match mkdir(entry.target, Mode::from_bits_truncate(0o755)) {
        Ok(()) | Err(Errno::EEXIST) => {}
        Err(error) => return Err(error),
    }

    let options = (!entry.options.is_empty()).then_some(entry.options);

    match mount(
        Some(entry.fstype),
        entry.target,
        Some(entry.fstype),
        entry.flags,
        options,
    ) {
        Ok(()) | Err(Errno::EBUSY) => Ok(()),
        Err(error) => Err(error),
    }
}
