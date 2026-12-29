//! Takes everything from a new process that its service file doesn't list (decision 46).
//!
//! The limits can't be undone by the process and apply to all that it starts:
//! - It runs as its account, without other groups.
//! - Of root's power it keeps the listed capabilities, and gains no others through setuid
//!   programs (`no_new_privs`).
//! - A seccomp filter refuses QRTR sockets, which lead to the modem, and system calls of
//!   another processor type, which would get around the filter.
//! - Landlock refuses writes outside the listed folders.

use std::fs::OpenOptions;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use nix::libc::{self, c_long, sock_filter};
use nix::unistd::User;

/// Address family of the sockets that lead to the modem. Not in libc's list for every system.
const AF_QIPCRTR: u32 = 42;

/// The kernel's number for this processor type, from `linux/audit.h`.
#[cfg(target_arch = "aarch64")]
const ARCHITECTURE: u32 = 0xc000_00b7;
#[cfg(target_arch = "x86_64")]
const ARCHITECTURE: u32 = 0xc000_003e;

/// Where the kernel puts what a filter looks at, from `struct seccomp_data`: the number
/// of the system call, the processor type, and the lower half of the first argument.
const CALL_NUMBER: u32 = 0;
const CALL_ARCHITECTURE: u32 = 4;
const CALL_FIRST_ARGUMENT: u32 = 16;

/// Everything that changes files or folders, from `linux/landlock.h`: writing (bit 1),
/// removing (4 and 5), making (6 to 12), moving (13) and shortening (14).
const WRITE_ACCESS: u64 = 1 << 1 | 0x7ff << 4;

/// The part of `WRITE_ACCESS` that makes sense for a single file.
const FILE_ACCESS: u64 = 1 << 1 | 1 << 14;

/// The oldest version of Landlock that knows all of `WRITE_ACCESS`.
const LANDLOCK_VERSION: c_long = 3;

/// Every program may write here, because nothing comes of it.
const NOWHERE: &str = "/dev/null";

/// Version of the capability calls, from `linux/capability.h`: two times 32 bits.
const CAPABILITY_VERSION: u32 = 0x2008_0522;

/// What a process keeps.
#[derive(Debug, Clone, Default)]
pub struct Limits {
    /// The capabilities, one bit for each. Nothing if all of them stay.
    pub capabilities: Option<u64>,
    /// Whether it may open QRTR sockets.
    pub modem_socket: bool,
    /// The only folders it may write to. Nothing if only file permissions decide.
    pub write_paths: Option<Vec<PathBuf>>,
}

/// The arguments of `capset`, from `linux/capability.h`.
#[repr(C)]
struct CapabilityHeader {
    version: u32,
    pid: i32,
}

/// Half of the capabilities that a process has, may turn on, and hands on.
#[repr(C)]
#[derive(Clone, Copy)]
struct CapabilityHalf {
    effective: u32,
    permitted: u32,
    inheritable: u32,
}

/// The argument of `landlock_add_rule` for a folder, from `linux/landlock.h`.
#[repr(C, packed)]
struct LandlockFolder {
    allowed: u64,
    folder: i32,
}

/// Makes the child switch to an account and give up everything but some rights, between
/// fork and exec. Replaces `uid` and `gid` of the command, which would lose the
/// capabilities on the way.
///
/// # Arguments
///
/// * `command` - The command to adjust.
/// * `user` - The account.
/// * `limits` - What it keeps.
///
/// # Errors
///
/// If a folder of `write_paths` doesn't exist, or the kernel lacks Landlock.
pub fn apply_before_exec(command: &mut Command, user: &User, limits: &Limits) -> io::Result<()> {
    let (uid, gid) = (user.uid.as_raw(), user.gid.as_raw());
    let capabilities = limits.capabilities;
    let folders = limits.write_paths.as_deref().map(allow_writes).transpose()?;
    let mut filter = call_filter(limits.modem_socket);

    // SAFETY: the closure runs in the forked child of a multi-threaded process, so it must
    // not allocate or take locks. It and the functions that it calls only make system
    // calls, on memory and file descriptors that were prepared before the fork.
    unsafe {
        command.pre_exec(move || {
            switch_user(uid, gid, capabilities)?;
            check(libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0).into())?;

            if let Some(folders) = &folders {
                check(libc::syscall(libc::SYS_landlock_restrict_self, folders.as_raw_fd(), 0))?;
            }

            let program = libc::sock_fprog {
                len: filter.len() as u16,
                filter: filter.as_mut_ptr(),
            };
            check(
                libc::prctl(
                    libc::PR_SET_SECCOMP,
                    libc::SECCOMP_MODE_FILTER,
                    &raw const program,
                    0,
                    0,
                )
                .into(),
            )
        });
    }

    Ok(())
}

/// Switches this process to an account and drops capabilities. Only for a forked child:
/// makes nothing but system calls.
///
/// # Arguments
///
/// * `uid` - The user.
/// * `gid` - The user's group. Others are given up.
/// * `capabilities` - What to keep, or nothing for all that the account has.
///
/// # Errors
///
/// If the kernel refuses a step. The process must not go on then.
fn switch_user(uid: u32, gid: u32, capabilities: Option<u64>) -> io::Result<()> {
    // SAFETY: none of the calls touches memory except for `capset`, whose two arguments
    // are live for the call and have the layout that the kernel expects.
    unsafe {
        // Only root can switch. The tests run without it, as the account they are.
        if libc::geteuid() == 0 {
            if let Some(kept) = capabilities {
                // What isn't in this set can't come back through any program.
                for capability in (0..64).filter(|bit| kept & (1 << bit) == 0) {
                    if libc::prctl(libc::PR_CAPBSET_DROP, capability, 0, 0, 0) != 0 {
                        // The kernel knows fewer than 64.
                        break;
                    }
                }

                check(libc::prctl(libc::PR_SET_KEEPCAPS, 1, 0, 0, 0).into())?;
            }

            check(libc::setgroups(0, std::ptr::null()).into())?;
            check(libc::setgid(gid).into())?;
            check(libc::setuid(uid).into())?;
        }

        let Some(kept) = capabilities else {
            return Ok(());
        };

        let header = CapabilityHeader {
            version: CAPABILITY_VERSION,
            pid: 0,
        };
        let half = |bits: u64| CapabilityHalf {
            effective: bits as u32,
            permitted: bits as u32,
            inheritable: bits as u32,
        };
        let halves = [half(kept), half(kept >> 32)];
        check(libc::syscall(
            libc::SYS_capset,
            &raw const header,
            (&raw const halves).cast::<CapabilityHalf>(),
        ))?;

        // Root keeps its permitted ones when it starts a program. Other accounts need this.
        if uid != 0 {
            for capability in (0..64).filter(|bit| kept & (1 << bit) != 0) {
                check(libc::prctl(libc::PR_CAP_AMBIENT, libc::PR_CAP_AMBIENT_RAISE, capability, 0, 0).into())?;
            }
        }
    }

    Ok(())
}

/// Turns the result of a system call into an error.
///
/// # Arguments
///
/// * `result` - Negative if the call failed.
///
/// # Errors
///
/// The reason that the kernel gave.
fn check(result: c_long) -> io::Result<()> {
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Writes the seccomp filter, a small program that the kernel runs for every system call.
///
/// io_uring could open a socket without such a call; the kernel is built without it.
///
/// # Arguments
///
/// * `modem_socket` - Whether QRTR sockets are allowed.
///
/// # Returns
///
/// The program.
fn call_filter(modem_socket: bool) -> Vec<sock_filter> {
    let step = |code: u32, value: u32, skip_if_equal: u8, skip_if_not: u8| sock_filter {
        code: code as u16,
        jt: skip_if_equal,
        jf: skip_if_not,
        k: value,
    };
    let load = |offset| step(libc::BPF_LD | libc::BPF_W | libc::BPF_ABS, offset, 0, 0);
    let equals = |value, yes, no| step(libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K, value, yes, no);
    let answer = |answer| step(libc::BPF_RET | libc::BPF_K, answer, 0, 0);

    let mut filter = vec![
        load(CALL_ARCHITECTURE),
        equals(ARCHITECTURE, 1, 0),
        answer(libc::SECCOMP_RET_KILL_PROCESS),
    ];

    if !modem_socket {
        filter.extend([
            load(CALL_NUMBER),
            equals(libc::SYS_socket as u32, 0, 3),
            // The kernel, too, only looks at the lower half.
            load(CALL_FIRST_ARGUMENT),
            equals(AF_QIPCRTR, 0, 1),
            answer(libc::SECCOMP_RET_ERRNO | libc::EACCES as u32),
        ]);
    }

    filter.push(answer(libc::SECCOMP_RET_ALLOW));
    filter
}

/// Prepares a Landlock ruleset that allows writes in some folders and nowhere else.
///
/// # Arguments
///
/// * `folders` - The folders. Whatever is mounted or made below them later is included.
///
/// # Returns
///
/// The ruleset, for `landlock_restrict_self`.
///
/// # Errors
///
/// If a folder doesn't exist, or the kernel lacks Landlock.
fn allow_writes(folders: &[PathBuf]) -> io::Result<OwnedFd> {
    // SAFETY: with these arguments the call only returns the version.
    let version = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            std::ptr::null::<u64>(),
            0,
            1, // LANDLOCK_CREATE_RULESET_VERSION
        )
    };

    if version < LANDLOCK_VERSION {
        return Err(io::Error::other("the kernel can't limit write_paths (Landlock)"));
    }

    // SAFETY: the kernel reads the 8 bytes of the constant, which is the first and only
    // field that this passes.
    let ruleset = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            &raw const WRITE_ACCESS_VALUE,
            size_of::<u64>(),
            0,
        )
    };
    check(ruleset)?;
    // SAFETY: the call succeeded, so this is a new file descriptor that nobody else owns.
    let ruleset = unsafe { OwnedFd::from_raw_fd(ruleset as i32) };

    for folder in folders {
        allow_write(&ruleset, folder, WRITE_ACCESS)
            .map_err(|error| io::Error::new(error.kind(), format!("write_paths: {}: {error}", folder.display())))?;
    }

    allow_write(&ruleset, Path::new(NOWHERE), FILE_ACCESS)?;
    Ok(ruleset)
}

/// `WRITE_ACCESS` with an address, which the kernel wants.
static WRITE_ACCESS_VALUE: u64 = WRITE_ACCESS;

/// Allows writes at one place.
///
/// # Arguments
///
/// * `ruleset` - The ruleset to extend.
/// * `path` - The folder or file.
/// * `allowed` - What is allowed there.
///
/// # Errors
///
/// If the place doesn't exist, or is a file and `allowed` is meant for folders.
fn allow_write(ruleset: &OwnedFd, path: &Path, allowed: u64) -> io::Result<()> {
    let place = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH | libc::O_CLOEXEC)
        .open(path)?;
    let rule = LandlockFolder {
        allowed,
        folder: place.as_raw_fd(),
    };

    // SAFETY: `rule` is live for the call and has the layout of landlock_path_beneath_attr,
    // which rule type 1 stands for. Both file descriptors are open.
    check(unsafe {
        libc::syscall(
            libc::SYS_landlock_add_rule,
            ruleset.as_raw_fd(),
            1, // LANDLOCK_RULE_PATH_BENEATH
            &raw const rule,
            0,
        )
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::process::Output;

    use nix::unistd::getuid;

    use super::*;

    /// Runs a shell command with limits, as the test's own account, the only one that a
    /// test without root can switch to.
    ///
    /// # Arguments
    ///
    /// * `limits` - The limits.
    /// * `script` - What to run.
    ///
    /// # Returns
    ///
    /// What came of it.
    ///
    /// # Panics
    ///
    /// If the limits can't be applied.
    fn run(limits: &Limits, script: &str) -> Output {
        let me = User::from_uid(getuid()).unwrap().unwrap();
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        apply_before_exec(&mut command, &me, limits).unwrap();
        command.output().unwrap()
    }

    /// Limits without any right.
    fn nothing() -> Limits {
        Limits {
            capabilities: Some(0),
            ..Limits::default()
        }
    }

    /// Makes a folder for a test.
    ///
    /// # Arguments
    ///
    /// * `test` - Test name, to keep folders apart.
    ///
    /// # Returns
    ///
    /// The folder, with an empty folder `allowed` and a folder `denied` with a file in it.
    fn folder(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sheen-limits-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("allowed")).unwrap();
        fs::create_dir_all(dir.join("denied")).unwrap();
        fs::write(dir.join("denied/file"), "old").unwrap();
        dir
    }

    /// The kernel's own report on the new process, and on one that it starts.
    #[test]
    fn t4_a_process_and_its_children_have_no_rights() {
        let output = run(&nothing(), "cat /proc/$$/status; sh -c 'cat /proc/$$/status'");
        let status = String::from_utf8(output.stdout).unwrap();
        let count = |line: &str| status.lines().filter(|other| *other == line).count();

        assert_eq!(count("NoNewPrivs:\t1"), 2, "{status}");
        assert_eq!(count("Seccomp:\t2"), 2, "{status}");
        assert_eq!(count("CapEff:\t0000000000000000"), 2, "{status}");
        assert_eq!(count("CapPrm:\t0000000000000000"), 2, "{status}");
        assert_eq!(count("CapInh:\t0000000000000000"), 2, "{status}");
    }

    #[test]
    fn fr05_writes_are_limited_to_the_listed_folders() {
        let dir = folder("write");
        let limits = Limits {
            write_paths: Some(vec![dir.join("allowed")]),
            ..nothing()
        };
        let output = run(
            &limits,
            &format!(
                "cd {} || exit 1
                 echo new > allowed/file && mkdir allowed/dir && mv allowed/file allowed/dir/ || echo 'BLOCKED: allowed'
                 echo > /dev/null || echo 'BLOCKED: /dev/null'
                 cat denied/file > /dev/null || echo 'BLOCKED: reading'
                 (echo x > denied/new) 2>/dev/null && echo 'POSSIBLE: a new file'
                 (echo x >> denied/file) 2>/dev/null && echo 'POSSIBLE: changing a file'
                 rm -f denied/file 2>/dev/null && echo 'POSSIBLE: removing a file'
                 mkdir denied/dir 2>/dev/null && echo 'POSSIBLE: a new folder'
                 ln -s /etc denied/link 2>/dev/null && echo 'POSSIBLE: a link'
                 mv allowed/dir denied/ 2>/dev/null && echo 'POSSIBLE: moving a folder there'
                 sh -c 'echo x > denied/new' 2>/dev/null && echo 'POSSIBLE: a new file from a child'
                 echo done",
                dir.display()
            ),
        );

        assert_eq!(String::from_utf8(output.stdout).unwrap(), "done\n");
        assert_eq!(fs::read_to_string(dir.join("denied/file")).unwrap(), "old");
        assert_eq!(fs::read_to_string(dir.join("allowed/dir/file")).unwrap(), "new\n");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn fr05_an_empty_list_allows_no_writes() {
        let dir = folder("nowhere");
        let limits = Limits {
            write_paths: Some(Vec::new()),
            ..nothing()
        };
        let output = run(&limits, &format!("echo x > {}/allowed/file", dir.display()));
        assert!(!output.status.success());
        assert!(!dir.join("allowed/file").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    /// A misspelt folder must not go unnoticed until something fails in an odd way.
    #[test]
    fn fr05_a_missing_folder_is_an_error() {
        let limits = Limits {
            write_paths: Some(vec!["/nonexistent/folder".into()]),
            ..nothing()
        };
        let me = User::from_uid(getuid()).unwrap().unwrap();
        let error = apply_before_exec(&mut Command::new("/bin/true"), &me, &limits).unwrap_err();
        assert!(error.to_string().contains("/nonexistent/folder"), "{error}");
    }

    /// Runs the filter on one system call, as the kernel does.
    ///
    /// # Arguments
    ///
    /// * `filter` - The program.
    /// * `architecture` - The processor type of the call.
    /// * `number` - The call.
    /// * `argument` - Its first argument.
    ///
    /// # Returns
    ///
    /// The filter's answer.
    ///
    /// # Panics
    ///
    /// If the program uses a step that it shouldn't.
    fn decide(filter: &[sock_filter], architecture: u32, number: u32, argument: u32) -> u32 {
        let (mut position, mut loaded) = (0, 0);

        loop {
            let step = &filter[position];
            position += 1;

            match u32::from(step.code) {
                code if code == libc::BPF_LD | libc::BPF_W | libc::BPF_ABS => {
                    loaded = match step.k {
                        0 => number,
                        4 => architecture,
                        16 => argument,
                        other => panic!("loads from {other}"),
                    }
                }
                code if code == libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K => {
                    position += usize::from(if loaded == step.k { step.jt } else { step.jf });
                }
                code if code == libc::BPF_RET | libc::BPF_K => return step.k,
                other => panic!("unknown step {other:#x}"),
            }
        }
    }

    #[test]
    fn t17_only_listed_services_may_open_a_modem_socket() {
        let socket = libc::SYS_socket as u32;
        let refused = libc::SECCOMP_RET_ERRNO | libc::EACCES as u32;
        let (without, with) = (call_filter(false), call_filter(true));

        assert_eq!(decide(&without, ARCHITECTURE, socket, AF_QIPCRTR), refused);
        assert_eq!(decide(&with, ARCHITECTURE, socket, AF_QIPCRTR), libc::SECCOMP_RET_ALLOW);

        for filter in [&without, &with] {
            for family in [libc::AF_UNIX, libc::AF_INET, libc::AF_INET6, libc::AF_NETLINK] {
                assert_eq!(
                    decide(filter, ARCHITECTURE, socket, family as u32),
                    libc::SECCOMP_RET_ALLOW
                );
            }

            // Another call with the same argument, and another processor type.
            assert_eq!(
                decide(filter, ARCHITECTURE, libc::SYS_close as u32, AF_QIPCRTR),
                libc::SECCOMP_RET_ALLOW
            );
            assert_eq!(decide(filter, 0x4000_0028, 281, 1), libc::SECCOMP_RET_KILL_PROCESS);
        }
    }

    /// The same with the real kernel. It refuses with "permission denied", while a kernel
    /// without QRTR would say that it doesn't know the address family.
    #[test]
    fn t17_the_kernel_refuses_a_modem_socket() {
        /// Set in the process that this test starts.
        const INSIDE: &str = "SHEEN_TEST_INSIDE_FILTER";

        if std::env::var_os(INSIDE).is_some() {
            // SAFETY: the call takes three numbers and touches no memory.
            let result = unsafe { libc::socket(AF_QIPCRTR as i32, libc::SOCK_DGRAM, 0) };
            assert_eq!(result, -1);
            assert_eq!(io::Error::last_os_error().raw_os_error(), Some(libc::EACCES));
            std::os::unix::net::UnixStream::pair().unwrap();
            return;
        }

        let me = User::from_uid(getuid()).unwrap().unwrap();
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "limits::tests::t17_the_kernel_refuses_a_modem_socket",
                "--nocapture",
            ])
            .env(INSIDE, "1");
        apply_before_exec(&mut command, &me, &nothing()).unwrap();
        let output = command.output().unwrap();
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && said.contains("1 passed"), "{said}");
    }
}
