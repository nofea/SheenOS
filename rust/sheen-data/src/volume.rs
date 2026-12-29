//! Opens, mounts, encrypts and closes the data partition, with cryptsetup and mkfs.
//! What can only be tried on a real partition is in `make vm-test`.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, FileExt, OpenOptionsExt};
use std::process::{Command, Stdio};

use nix::libc;
use nix::mount::{mount, MsFlags};
use sheen_data::{Answer, Passphrase, State, STATE_PATH};

use crate::system::{Partition, DATA, MAPPING};

/// The programs that do the work.
const CRYPTSETUP: &str = "/usr/sbin/cryptsetup";
const MKFS: &str = "/sbin/mkfs.ext4";

/// Exit status of cryptsetup for a passphrase that opens nothing.
const WRONG_PASSPHRASE: i32 = 2;

/// How the key is derived from the passphrase: argon2id with 512 MiB (T1). The number of
/// passes is fixed, not measured, so that the same setup always gives the same strength.
const KEY_DERIVATION: [&str; 8] = [
    "--pbkdf",
    "argon2id",
    "--pbkdf-memory",
    "524288",
    "--pbkdf-parallel",
    "4",
    "--pbkdf-force-iterations",
    "4",
];

/// Folder for what the system itself saves, for root only.
const SYSTEM_FOLDER: &str = "/data/system";

/// Held by whoever changes the partition: the service for one attempt, or the setup.
const LOCK_PATH: &str = "/run/sheen/data.lock";

/// How much of the partition is overwritten in one step.
const ERASE_STEP: u64 = 1 << 30;

/// Keeps the setup and the service from changing the partition at the same time.
///
/// # Returns
///
/// The lock, held until it is dropped or the process ends.
///
/// # Errors
///
/// If the other one holds it, or the file can't be made.
pub fn lock() -> io::Result<File> {
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(LOCK_PATH)?;
    file.try_lock()
        .map_err(|error| io::Error::other(format!("the partition is in use: {error}")))?;
    Ok(file)
}

/// Writes the state for the shell. The file is replaced in one step, so nobody reads half
/// of it.
///
/// # Arguments
///
/// * `state` - The new state.
///
/// # Errors
///
/// If the file can't be written.
pub fn publish(state: State) -> io::Result<()> {
    let new = format!("{STATE_PATH}.new");
    fs::write(&new, format!("{}\n", state.as_str()))?;
    fs::rename(new, STATE_PATH)?;
    eprintln!("state: {}", state.as_str());
    Ok(())
}

/// Looks at the partition's header.
///
/// # Arguments
///
/// * `partition` - The partition.
///
/// # Returns
///
/// `Locked` if it can be opened, `NotSetUp` if it was never encrypted, and `Failed` if
/// there is only a part of a header.
///
/// # Errors
///
/// If the partition can't be read, or cryptsetup can't be started.
pub fn inspect(partition: &Partition) -> io::Result<State> {
    let device = format!("/dev/{}", partition.device);

    if cryptsetup(&["isLuks", "--type", "luks2", &device], None)? == 0 {
        return Ok(State::Locked);
    }

    let mut start = vec![0; HEADER_START];
    File::open(&device)?.read_exact_at(&mut start, 0)?;

    Ok(if has_header_remains(&start) {
        State::Failed
    } else {
        State::NotSetUp
    })
}

/// How much of the partition holds the starts of both copies of the header.
const HEADER_START: usize = 0x4000 + 6;

/// Checks whether there are traces of a LUKS2 header, which has a second copy 16 KiB in.
///
/// # Arguments
///
/// * `start` - The first `HEADER_START` bytes of the partition.
///
/// # Returns
///
/// `true` if one of the copies starts like one.
fn has_header_remains(start: &[u8]) -> bool {
    start.starts_with(b"LUKS\xba\xbe") || start[0x4000..].starts_with(b"SKUL\xba\xbe")
}

/// Opens and mounts the data with a passphrase.
///
/// # Arguments
///
/// * `partition` - The partition.
/// * `passphrase` - The passphrase.
///
/// # Returns
///
/// `Open` if the data is mounted now, `Wrong` if the passphrase doesn't fit, and `Failed`
/// for everything else, with the reason in the log.
pub fn unlock(partition: &Partition, passphrase: &Passphrase) -> Answer {
    match open(partition, passphrase) {
        Ok(0) => {}
        Ok(WRONG_PASSPHRASE) => return Answer::Wrong,
        Ok(status) => {
            eprintln!("cryptsetup failed with status {status}");
            return Answer::Failed;
        }
        Err(error) => {
            eprintln!("can't open the partition: {error}");
            return Answer::Failed;
        }
    }

    let Err(error) = mount_data() else {
        return Answer::Open;
    };

    eprintln!("the partition opens, but can't be mounted: {error}");

    if let Err(error) = close() {
        eprintln!("{error}");
    }

    if let Err(error) = publish(State::Failed) {
        eprintln!("can't write the state: {error}");
    }

    Answer::Failed
}

/// Opens the partition, without mounting it.
///
/// # Arguments
///
/// * `partition` - The partition.
/// * `passphrase` - The passphrase.
///
/// # Returns
///
/// The exit status of cryptsetup.
///
/// # Errors
///
/// If the passphrase is too short, or cryptsetup can't be started.
fn open(partition: &Partition, passphrase: &Passphrase) -> io::Result<i32> {
    let device = format!("/dev/{}", partition.device);
    cryptsetup(
        &["open", "--type", "luks2", "--key-file", "-", &device, MAPPING],
        Some(passphrase),
    )
}

/// Mounts the opened partition and makes the system's own folder.
///
/// # Errors
///
/// If it can't be mounted, or the folder can't be made; nothing is mounted then.
fn mount_data() -> io::Result<()> {
    let source = format!("/dev/mapper/{MAPPING}");
    let flags = MsFlags::MS_NOSUID | MsFlags::MS_NODEV;
    mount(Some(source.as_str()), DATA, Some("ext4"), flags, None::<&str>)?;

    if let Err(error) = DirBuilder::new().recursive(true).mode(0o700).create(SYSTEM_FOLDER) {
        nix::mount::umount(DATA)?;
        return Err(error);
    }

    Ok(())
}

/// Closes the opened partition.
///
/// # Errors
///
/// If it is still in use, or cryptsetup can't be started.
pub fn close() -> io::Result<()> {
    match cryptsetup(&["close", MAPPING], None)? {
        0 => Ok(()),
        status => Err(io::Error::other(format!("can't close the partition: status {status}"))),
    }
}

/// Mounts an empty `/data` in RAM.
///
/// # Errors
///
/// If it can't be mounted.
pub fn mount_ram() -> io::Result<()> {
    let flags = MsFlags::MS_NOSUID | MsFlags::MS_NODEV;
    mount(Some("tmpfs"), DATA, Some("tmpfs"), flags, Some("mode=0755"))?;
    DirBuilder::new().mode(0o700).create(SYSTEM_FOLDER)
}

/// Erases the partition and makes an encrypted, empty file system on it.
///
/// # Arguments
///
/// * `partition` - The partition. Everything on it is lost.
/// * `passphrase` - The passphrase that opens it from now on.
///
/// # Errors
///
/// If the passphrase is too short, the partition is in use, or a step fails. Nothing has
/// been changed in the first two cases.
pub fn set_up(partition: &Partition, passphrase: &Passphrase) -> io::Result<()> {
    passphrase.complete().map_err(io::Error::other)?;
    let device = format!("/dev/{}", partition.device);
    // The kernel refuses this while anything else uses the partition.
    let disk = OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_EXCL)
        .open(&device)?;
    erase(&disk, partition.sectors * 512)?;
    drop(disk);

    let mut format = vec!["luksFormat", "--type", "luks2", "--batch-mode", "--key-file", "-"];
    format.extend(KEY_DERIVATION);
    format.push(&device);
    println!("Encrypting");
    succeed("cryptsetup luksFormat", cryptsetup(&format, Some(passphrase))?)?;
    succeed("cryptsetup open", open(partition, passphrase)?)?;

    println!("Making the file system");
    let mapped = format!("/dev/mapper/{MAPPING}");
    let made = run(MKFS, &["-q", "-L", "data", &mapped], None);
    // Also after a failure, so that another try finds the partition free.
    close()?;
    succeed("mkfs.ext4", made?)
}

/// Turns the exit status of a program into an error.
///
/// # Arguments
///
/// * `what` - What was run, for the message.
/// * `status` - The exit status.
///
/// # Errors
///
/// If the status isn't 0.
fn succeed(what: &str, status: i32) -> io::Result<()> {
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::other(format!("{what} failed with status {status}")))
    }
}

/// Overwrites a whole partition with zeros, because what was on it before isn't
/// encrypted. The kernel lets the storage do it if that can.
///
/// # Arguments
///
/// * `disk` - The partition, open for writing.
/// * `bytes` - Its size.
///
/// # Errors
///
/// If the kernel can't write to it.
fn erase(disk: &File, bytes: u64) -> io::Result<()> {
    let mut start = 0;

    while start < bytes {
        let range = [start, ERASE_STEP.min(bytes - start)];

        // SAFETY: `disk` is open for the whole call, and BLKZEROOUT reads two 64-bit
        // numbers, which `range` holds.
        if unsafe { libc::ioctl(disk.as_raw_fd(), BLKZEROOUT as _, range.as_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }

        start += range[1];
        println!("Erased {} of {} MiB", start >> 20, bytes >> 20);
    }

    disk.sync_all()
}

/// The kernel's request to fill a part of a block device with zeros: `_IO(0x12, 127)`.
const BLKZEROOUT: u32 = 0x127f;

/// Runs cryptsetup.
///
/// # Arguments
///
/// * `arguments` - Its arguments. Never the passphrase, because everyone can read them.
/// * `passphrase` - Is written to its standard input.
///
/// # Returns
///
/// The exit status.
///
/// # Errors
///
/// As for `run`.
fn cryptsetup(arguments: &[&str], passphrase: Option<&Passphrase>) -> io::Result<i32> {
    run(CRYPTSETUP, arguments, passphrase)
}

/// Runs a program and waits for it. What it prints goes to the log.
///
/// # Arguments
///
/// * `program` - The program.
/// * `arguments` - Its arguments.
/// * `passphrase` - Is written to its standard input.
///
/// # Returns
///
/// The exit status.
///
/// # Errors
///
/// If the passphrase is too short, or the program can't be started or is killed.
fn run(program: &str, arguments: &[&str], passphrase: Option<&Passphrase>) -> io::Result<i32> {
    let text = passphrase
        .map(Passphrase::complete)
        .transpose()
        .map_err(io::Error::other)?;
    let mut child = Command::new(program)
        .args(arguments)
        .stdin(if text.is_some() { Stdio::piped() } else { Stdio::null() })
        .spawn()
        .map_err(|error| io::Error::new(error.kind(), format!("{program}: {error}")))?;

    if let (Some(text), Some(mut input)) = (text, child.stdin.take()) {
        // A program that doesn't read it ends with an error status, which says more.
        let _ = input.write_all(text);
    }

    child
        .wait()?
        .code()
        .ok_or_else(|| io::Error::other(format!("{program} was killed")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A damaged header must not look like a partition that was never set up, because
    /// that would invite the owner to erase it.
    #[test]
    fn fr51_remains_of_a_header_are_recognised() {
        let empty = vec![0; HEADER_START];
        assert!(!has_header_remains(&empty));

        let mut first = empty.clone();
        first[..6].copy_from_slice(b"LUKS\xba\xbe");
        assert!(has_header_remains(&first));

        let mut second = empty;
        second[0x4000..].copy_from_slice(b"SKUL\xba\xbe");
        assert!(has_header_remains(&second));
    }

    /// The program gets exactly the passphrase, without a line end.
    #[test]
    fn t19_the_passphrase_goes_to_standard_input() {
        let mut passphrase = Passphrase::new();
        "twelve chars".chars().for_each(|c| passphrase.push(c).unwrap());
        let check = "test \"$(cat; echo end)\" = 'twelve charsend'";
        assert_eq!(run("/bin/sh", &["-c", check], Some(&passphrase)).unwrap(), 0);
        assert_eq!(run("/bin/sh", &["-c", "exit 7"], Some(&passphrase)).unwrap(), 7);
    }

    #[test]
    fn t19_a_short_passphrase_is_never_used() {
        let mut passphrase = Passphrase::new();
        passphrase.push('x').unwrap();
        assert!(run("/bin/sh", &["-c", "exit 0"], Some(&passphrase)).is_err());
    }

    /// The setup checks the passphrase before it touches the partition.
    #[test]
    fn fr51_a_short_passphrase_erases_nothing() {
        let file = std::env::temp_dir().join(format!("sheen-data-erase-{}", std::process::id()));
        fs::write(&file, "still here").unwrap();
        let partition = Partition::for_test(&format!("..{}", file.display()), 1);
        assert!(set_up(&partition, &Passphrase::new()).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "still here");
        fs::remove_file(file).unwrap();
    }
}
