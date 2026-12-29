//! What the kernel knows about a file besides its content.

use std::collections::BTreeMap;
use std::ffi::{CString, OsString};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::Path;

use nix::libc;

/// Largest list of extended attributes, and largest value, that ext4 can store.
const MAX_ATTRIBUTES: usize = 65536;

/// The kernel's request for a file's flags: `FS_IOC_GETFLAGS`.
const GET_FLAGS: u32 = 0x8008_6601;

/// Flags that only say how ext4 stores the file: a tree of extents, an indexed folder,
/// a very large file and small content next to the inode.
const STORAGE_FLAGS: i32 = 0x0008_0000 | 0x1000 | 0x0004_0000 | 0x1000_0000;

/// Everything about a file but its name, its times and the content of a regular file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attributes {
    /// File, folder, link and so on, with the numbers of a device.
    pub kind: String,
    /// User and group.
    pub owner: (u32, u32),
    /// Permissions, with the setuid, setgid and sticky bits.
    pub mode: u32,
    /// Where a link points.
    pub target: Option<OsString>,
    /// Extended attributes, for example rights that a program gets when it is started.
    pub extended: BTreeMap<Vec<u8>, Vec<u8>>,
    /// Flags such as "immutable".
    pub flags: i32,
}

impl Attributes {
    /// Reads the attributes of a file, without following a link.
    ///
    /// # Arguments
    ///
    /// * `path` - The file.
    ///
    /// # Returns
    ///
    /// The attributes.
    ///
    /// # Errors
    ///
    /// If the file doesn't exist or can't be read.
    pub fn read(path: &Path) -> io::Result<Self> {
        let metadata = fs::symlink_metadata(path)?;
        let kind = metadata.file_type();
        let name = if kind.is_file() {
            "file"
        } else if kind.is_dir() {
            "folder"
        } else if kind.is_symlink() {
            "link"
        } else if kind.is_block_device() {
            "block device"
        } else if kind.is_char_device() {
            "character device"
        } else if kind.is_fifo() {
            "pipe"
        } else {
            "socket"
        };
        let is_device = kind.is_block_device() || kind.is_char_device();

        Ok(Self {
            kind: if is_device {
                format!("{name} {:#x}", metadata.rdev())
            } else {
                name.to_owned()
            },
            owner: (metadata.uid(), metadata.gid()),
            mode: metadata.mode() & 0o7777,
            target: kind
                .is_symlink()
                .then(|| fs::read_link(path))
                .transpose()?
                .map(Into::into),
            extended: extended(path)?,
            flags: if kind.is_file() || kind.is_dir() {
                flags(path)?
            } else {
                0
            },
        })
    }

    /// Names what differs from another file.
    ///
    /// # Arguments
    ///
    /// * `other` - The other file's attributes.
    ///
    /// # Returns
    ///
    /// One word for each difference.
    pub fn differences(&self, other: &Self) -> Vec<&'static str> {
        [
            (self.kind != other.kind, "type"),
            (self.owner != other.owner, "owner"),
            (self.mode != other.mode, "mode"),
            (self.target != other.target, "link target"),
            (
                self.extended != other.extended || self.flags != other.flags,
                "attributes",
            ),
        ]
        .into_iter()
        .filter_map(|(differs, what)| differs.then_some(what))
        .collect()
    }
}

/// Opens a file only for reading, without following a link or changing its time.
///
/// # Arguments
///
/// * `path` - A regular file or a folder.
///
/// # Returns
///
/// The open file.
///
/// # Errors
///
/// If it can't be opened, for example because it is a link.
pub fn open(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
}

/// Reads the flags of a file.
///
/// # Arguments
///
/// * `path` - A regular file or a folder.
///
/// # Returns
///
/// The flags, without those that only say how it is stored. A file system without flags
/// counts as having none.
///
/// # Errors
///
/// If the file can't be opened or the kernel can't read its flags.
fn flags(path: &Path) -> io::Result<i32> {
    let file = open(path)?;
    // The kernel writes 32 bits, although the request's number says 64.
    let mut flags: libc::c_long = 0;

    // SAFETY: the file is open for the whole call, and `flags` has room for what the
    // kernel writes.
    if unsafe { libc::ioctl(file.as_raw_fd(), GET_FLAGS as _, &raw mut flags) } == 0 {
        return Ok(flags as i32 & !STORAGE_FLAGS);
    }

    match io::Error::last_os_error() {
        error if matches!(error.raw_os_error(), Some(libc::ENOTTY | libc::EOPNOTSUPP)) => Ok(0),
        error => Err(error),
    }
}

/// Reads all extended attributes of a file, without following a link.
///
/// # Arguments
///
/// * `path` - The file.
///
/// # Returns
///
/// Names and values. A file system without them counts as having none.
///
/// # Errors
///
/// If the kernel can't read them.
fn extended(path: &Path) -> io::Result<BTreeMap<Vec<u8>, Vec<u8>>> {
    let path = CString::new(path.as_os_str().as_bytes())?;
    let mut names = vec![0u8; MAX_ATTRIBUTES];

    // SAFETY: `path` ends with a zero byte, and `names` has the size that is passed.
    let length = unsafe { libc::llistxattr(path.as_ptr(), names.as_mut_ptr().cast(), names.len()) };

    if length < 0 {
        return match io::Error::last_os_error() {
            error if error.raw_os_error() == Some(libc::EOPNOTSUPP) => Ok(BTreeMap::new()),
            error => Err(error),
        };
    }

    names.truncate(length as usize);
    let mut attributes = BTreeMap::new();

    for name in names.split(|byte| *byte == 0).filter(|name| !name.is_empty()) {
        let c_name = CString::new(name)?;
        let mut value = vec![0u8; MAX_ATTRIBUTES];

        // SAFETY: both texts end with a zero byte, and `value` has the size that is passed.
        let length = unsafe { libc::lgetxattr(path.as_ptr(), c_name.as_ptr(), value.as_mut_ptr().cast(), value.len()) };

        if length < 0 {
            return Err(io::Error::last_os_error());
        }

        value.truncate(length as usize);
        attributes.insert(name.to_vec(), value);
    }

    Ok(attributes)
}
