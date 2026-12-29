//! Orderly reboot and power-off.

use std::thread;
use std::time::{Duration, Instant};

use nix::errno::Errno;
use nix::mount::{mount, umount, MsFlags};
use nix::sys::reboot::{reboot, RebootMode};
use nix::sys::signal::{kill, Signal};
use nix::sys::wait::{waitpid, WaitPidFlag, WaitStatus};
use nix::unistd::{sync, Pid};

/// How long the supervisor gets to stop its services.
const SUPERVISOR_GRACE: Duration = Duration::from_secs(5);

/// How long remaining processes get between `SIGTERM` and `SIGKILL`.
const STRAGGLER_GRACE: Duration = Duration::from_secs(2);

/// How often to check whether processes have exited.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// Where the `data` service mounts the encrypted partition.
const DATA: &str = "/data";

/// What to do once everything has stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerAction {
    /// Restart the phone.
    Reboot,
    /// Turn the phone off.
    PowerOff,
}

/// Stops all processes, flushes disks and performs the power action.
///
/// The supervisor is asked first, so services stop in its order; anything
/// left after that is terminated, then killed.
///
/// # Arguments
///
/// * `supervisor` - The supervisor's PID, if it is running.
/// * `action` - Reboot or power off.
pub fn run(supervisor: Option<Pid>, action: PowerAction) -> ! {
    crate::log(&format!("{action:?} requested"));

    if let Some(pid) = supervisor {
        let _ = kill(pid, Signal::SIGTERM);
        wait_for_exit(Some(pid), SUPERVISOR_GRACE);
    }

    // kill(-1) signals every process except PID 1 itself.
    let everyone = Pid::from_raw(-1);
    let _ = kill(everyone, Signal::SIGTERM);
    wait_for_exit(None, STRAGGLER_GRACE);
    let _ = kill(everyone, Signal::SIGKILL);
    wait_for_exit(None, STRAGGLER_GRACE);
    sync();
    unmount_data();
    remount_root_read_only();

    let mode = match action {
        PowerAction::Reboot => RebootMode::RB_AUTOBOOT,
        PowerAction::PowerOff => RebootMode::RB_POWER_OFF,
    };

    let error = reboot(mode).err();
    crate::log(&format!("reboot syscall failed: {error:?}; halting"));

    // PID 1 must never exit, or the kernel panics.
    loop {
        thread::sleep(Duration::from_secs(3600));
    }
}

/// Unmounts the data partition (decision 44), so that the next boot needs no journal
/// replay for it either. Nothing may be mounted there: the data waits for a passphrase.
fn unmount_data() {
    match umount(DATA) {
        // EINVAL: it isn't a mount point. ENOENT: an image without the directory.
        Ok(()) | Err(Errno::EINVAL | Errno::ENOENT) => {}
        Err(error) => crate::log(&format!("cannot unmount {DATA}: {error}")),
    }
}

/// Remounts `/` read-only so ext4 is marked clean and the next boot needs no
/// journal replay. Only possible once every other process has exited, since an
/// open writable file makes the remount fail; a failure is logged, and the
/// earlier `sync` has already flushed the data.
fn remount_root_read_only() {
    let flags = MsFlags::MS_REMOUNT | MsFlags::MS_RDONLY;

    if let Err(error) = mount(None::<&str>, "/", None::<&str>, flags, None::<&str>) {
        crate::log(&format!("cannot remount / read-only: {error}"));
    }
}

/// Reaps children until the target is gone, no children remain, or the
/// deadline passes.
///
/// # Arguments
///
/// * `target` - A process to wait for, or `None` to wait for all children.
/// * `grace` - Longest time to wait.
fn wait_for_exit(target: Option<Pid>, grace: Duration) {
    let deadline = Instant::now() + grace;

    while Instant::now() < deadline {
        match waitpid(None, Some(WaitPidFlag::WNOHANG)) {
            Ok(WaitStatus::StillAlive) => thread::sleep(POLL_INTERVAL),
            Ok(status) => {
                if target.is_some() && status.pid() == target {
                    return;
                }
            }
            // ECHILD: nothing left to wait for.
            Err(_) => return,
        }
    }
}
