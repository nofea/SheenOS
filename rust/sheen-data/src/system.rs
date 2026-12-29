//! What the kernel says about the partitions and what is mounted. SheenOS may write only
//! one partition for data, `userdata`, and finds it by its name in the partition table.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

/// Where the data is mounted.
pub const DATA: &str = "/data";

/// Name of the opened partition: `/dev/mapper/data`.
pub const MAPPING: &str = "data";

/// Name of the encrypted partition in the partition table. Nothing else is ever touched.
const USERDATA: &str = "userdata";

/// Name of the partition with the installed system (decision 30).
const SYSTEM: &str = "system_b";

/// The kernel's lists of partitions and mounts.
const BLOCK_DEVICES: &str = "/sys/class/block";
const MOUNTS: &str = "/proc/self/mountinfo";

/// A partition of the phone's disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Partition {
    /// The kernel's name, such as `mmcblk0p72`.
    pub device: String,
    /// Its size in sectors of 512 bytes.
    pub sectors: u64,
    /// The kernel's number, as in the list of mounts.
    number: String,
}

#[cfg(test)]
impl Partition {
    /// Makes one up.
    ///
    /// # Arguments
    ///
    /// * `device` - The kernel's name.
    /// * `sectors` - The size.
    ///
    /// # Returns
    ///
    /// The partition.
    pub fn for_test(device: &str, sectors: u64) -> Self {
        Self {
            device: device.to_owned(),
            sectors,
            number: String::new(),
        }
    }
}

/// What the system runs from, and what that means for the data.
#[derive(Debug, PartialEq, Eq)]
pub enum Situation {
    /// A RAM boot: the partition must not be opened. Says whether `/data` is there already.
    Ram { mounted: bool },
    /// The data is mounted, for example by a service that crashed afterwards.
    Mounted,
    /// The data can be opened. Says whether an opened, unmounted mapping was left behind.
    Closed { partition: Partition, mapping_left: bool },
}

/// Finds out what the system runs from and whether the data is mounted.
///
/// # Returns
///
/// The situation.
///
/// # Errors
///
/// If the kernel's lists can't be read, `userdata` isn't there exactly once, or
/// something else is mounted at `/data`.
pub fn look() -> io::Result<Situation> {
    situation(Path::new(BLOCK_DEVICES), &fs::read_to_string(MOUNTS)?)
}

/// Works out the situation from the kernel's lists.
///
/// # Arguments
///
/// * `devices` - Directory with one entry for each block device.
/// * `mounts` - The list of mounts.
///
/// # Returns
///
/// The situation.
///
/// # Errors
///
/// As for `look`.
fn situation(devices: &Path, mounts: &str) -> io::Result<Situation> {
    let root = mounted_at(mounts, "/").ok_or_else(|| io::Error::other("nothing is mounted at /"))?;
    let data = mounted_at(mounts, DATA);

    let installed = match find_partition(devices, SYSTEM) {
        Ok(system) => system.number == root,
        Err(error) if error.kind() == ErrorKind::NotFound => false,
        Err(error) => return Err(error),
    };

    if !installed {
        return Ok(Situation::Ram {
            mounted: data.is_some(),
        });
    }

    let partition = find_partition(devices, USERDATA)?;
    let mapping = find_mapping(devices, &partition)?;

    match (data, mapping) {
        (None, mapping) => Ok(Situation::Closed {
            partition,
            mapping_left: mapping.is_some(),
        }),
        (Some(data), Some(mapping)) if data == mapping => Ok(Situation::Mounted),
        (Some(data), _) => Err(io::Error::other(format!("device {data} is mounted at {DATA}"))),
    }
}

/// Finds a partition by its name in the partition table.
///
/// # Arguments
///
/// * `devices` - Directory with one entry for each block device.
/// * `name` - The name.
///
/// # Returns
///
/// The partition.
///
/// # Errors
///
/// `NotFound` if there is none, another error if there are several, or if the kernel's
/// answers can't be read.
fn find_partition(devices: &Path, name: &str) -> io::Result<Partition> {
    let wanted = format!("PARTNAME={name}");
    let mut found = None;

    for entry in fs::read_dir(devices)? {
        let entry = entry?;
        let event = fs::read_to_string(entry.path().join("uevent"))?;

        if !event.lines().any(|line| line == wanted) {
            continue;
        }

        if found.replace(entry).is_some() {
            return Err(io::Error::other(format!("there is more than one {name} partition")));
        }
    }

    let entry = found.ok_or_else(|| io::Error::new(ErrorKind::NotFound, format!("there is no {name} partition")))?;
    let device = entry
        .file_name()
        .into_string()
        .map_err(|_| io::Error::other("a device has an unreadable name"))?;
    let sectors = fs::read_to_string(entry.path().join("size"))?;

    Ok(Partition {
        device,
        sectors: sectors.trim_end().parse().map_err(io::Error::other)?,
        number: device_number(&entry.path())?,
    })
}

/// Looks for the opened `data` mapping, and makes sure that it belongs to the partition.
///
/// # Arguments
///
/// * `devices` - Directory with one entry for each block device.
/// * `partition` - The `userdata` partition.
///
/// # Returns
///
/// The mapping's device number, or `None` if there is no such mapping.
///
/// # Errors
///
/// If the mapping belongs to something else, or the kernel's answers can't be read.
fn find_mapping(devices: &Path, partition: &Partition) -> io::Result<Option<String>> {
    for entry in fs::read_dir(devices)? {
        let path = entry?.path();

        // Only mapped devices have this file.
        match fs::read_to_string(path.join("dm/name")) {
            Ok(name) if name.trim_end() == MAPPING => {}
            _ => continue,
        }

        if !path.join("slaves").join(&partition.device).exists() {
            return Err(io::Error::other(format!(
                "/dev/mapper/{MAPPING} doesn't belong to {USERDATA}"
            )));
        }

        return device_number(&path).map(Some);
    }

    Ok(None)
}

/// Reads the kernel's number of a block device.
///
/// # Arguments
///
/// * `device` - The device's directory.
///
/// # Returns
///
/// The number, such as `259:64`.
///
/// # Errors
///
/// If it can't be read.
fn device_number(device: &Path) -> io::Result<String> {
    Ok(fs::read_to_string(device.join("dev"))?.trim_end().to_owned())
}

/// Finds what is mounted at a path.
///
/// # Arguments
///
/// * `mounts` - The kernel's list of mounts.
/// * `point` - The path.
///
/// # Returns
///
/// The device's number, or `None` if nothing is mounted there. A later mount hides an
/// earlier one.
fn mounted_at(mounts: &str, point: &str) -> Option<String> {
    mounts.lines().rev().find_map(|line| {
        let fields: Vec<&str> = line.split(' ').collect();
        (fields.get(4) == Some(&point)).then(|| fields[2].to_owned())
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// The mounts of an installed system.
    const INSTALLED: &str = "21 1 259:61 / / rw,relatime - ext4 /dev/root rw\n\
                             22 21 0:20 / /proc rw - proc proc rw\n";

    /// The mounts of a RAM boot.
    const RAM: &str = "1 1 0:2 / / rw - rootfs rootfs rw\n22 1 0:20 / /proc rw - proc proc rw\n";

    /// Adds a block device to a fake list.
    ///
    /// # Arguments
    ///
    /// * `devices` - The list's directory.
    /// * `device` - The kernel's name.
    /// * `name` - The name in the partition table.
    /// * `number` - The kernel's number.
    ///
    /// # Panics
    ///
    /// If the files can't be written.
    fn add(devices: &Path, device: &str, name: &str, number: &str) {
        let dir = devices.join(device);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("uevent"), format!("DEVTYPE=partition\nPARTNAME={name}\n")).unwrap();
        fs::write(dir.join("size"), "104782815\n").unwrap();
        fs::write(dir.join("dev"), format!("{number}\n")).unwrap();
    }

    /// Adds an opened mapping to a fake list.
    ///
    /// # Arguments
    ///
    /// * `devices` - The list's directory.
    /// * `below` - The device that it belongs to.
    ///
    /// # Panics
    ///
    /// If the files can't be written.
    fn add_mapping(devices: &Path, below: &str) {
        let dir = devices.join("dm-0");
        fs::create_dir_all(dir.join("dm")).unwrap();
        fs::create_dir_all(dir.join("slaves").join(below)).unwrap();
        fs::write(dir.join("uevent"), "DEVTYPE=disk\n").unwrap();
        fs::write(dir.join("dev"), "254:0\n").unwrap();
        fs::write(dir.join("dm/name"), "data\n").unwrap();
    }

    /// Fakes the phone's list of block devices.
    ///
    /// # Arguments
    ///
    /// * `test` - Test name, to keep directories apart.
    ///
    /// # Returns
    ///
    /// The list's directory.
    ///
    /// # Panics
    ///
    /// If the files can't be written.
    fn phone(test: &str) -> PathBuf {
        let devices = std::env::temp_dir().join(format!("sheen-data-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&devices);
        add(&devices, "mmcblk0p46", "modemst1", "259:38");
        add(&devices, "mmcblk0p68", "system_a", "259:60");
        add(&devices, "mmcblk0p69", "system_b", "259:61");
        add(&devices, "mmcblk0p72", "userdata", "259:64");
        devices
    }

    #[test]
    fn fr51_userdata_is_found_by_its_name() {
        let Situation::Closed {
            partition,
            mapping_left,
        } = situation(&phone("found"), INSTALLED).unwrap()
        else {
            panic!("the data isn't closed");
        };

        assert_eq!(partition.device, "mmcblk0p72");
        assert_eq!(partition.sectors, 104_782_815);
        assert!(!mapping_left);
    }

    /// The names are compared as a whole: `userdata_b` is another partition.
    #[test]
    fn nfr01_no_other_partition_is_taken_for_userdata() {
        let devices = phone("missing");
        fs::remove_dir_all(devices.join("mmcblk0p72")).unwrap();
        add(&devices, "mmcblk0p73", "userdata_b", "259:65");
        add(&devices, "mmcblk0p74", "xuserdata", "259:66");
        assert_eq!(
            situation(&devices, INSTALLED).unwrap_err().to_string(),
            "there is no userdata partition"
        );
    }

    #[test]
    fn nfr01_two_userdata_partitions_are_refused() {
        let devices = phone("twice");
        add(&devices, "sda1", "userdata", "8:1");
        assert_eq!(
            situation(&devices, INSTALLED).unwrap_err().to_string(),
            "there is more than one userdata partition"
        );
    }

    #[test]
    fn fr51_a_ram_boot_never_opens_the_partition() {
        let devices = phone("ram");
        assert_eq!(situation(&devices, RAM).unwrap(), Situation::Ram { mounted: false });

        let mounted = format!("{RAM}30 1 0:40 / /data rw - tmpfs tmpfs rw\n");
        assert_eq!(situation(&devices, &mounted).unwrap(), Situation::Ram { mounted: true });

        // Neither does a system on another partition, or on a disk without ours.
        let other = INSTALLED.replace("259:61", "259:60");
        assert_eq!(situation(&devices, &other).unwrap(), Situation::Ram { mounted: false });
        fs::remove_dir_all(devices.join("mmcblk0p69")).unwrap();
        assert_eq!(
            situation(&devices, INSTALLED).unwrap(),
            Situation::Ram { mounted: false }
        );
    }

    #[test]
    fn fr51_mounted_data_is_recognised_after_a_crash() {
        let devices = phone("mounted");
        add_mapping(&devices, "mmcblk0p72");
        let mounted = format!("{INSTALLED}30 21 254:0 / /data rw - ext4 /dev/mapper/data rw\n");
        assert_eq!(situation(&devices, &mounted).unwrap(), Situation::Mounted);

        assert!(matches!(
            situation(&devices, INSTALLED).unwrap(),
            Situation::Closed { mapping_left: true, .. }
        ));
    }

    #[test]
    fn fr51_something_else_at_data_is_refused() {
        let devices = phone("other");
        let mounted = format!("{INSTALLED}30 21 0:40 / /data rw - tmpfs tmpfs rw\n");
        assert!(situation(&devices, &mounted).is_err());

        add_mapping(&devices, "mmcblk0p72");
        assert!(situation(&devices, &mounted).is_err());
    }

    #[test]
    fn nfr01_a_mapping_of_another_partition_is_refused() {
        let devices = phone("mapping");
        add_mapping(&devices, "mmcblk0p46");
        assert!(situation(&devices, INSTALLED).is_err());
    }
}
