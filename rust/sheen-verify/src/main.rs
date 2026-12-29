//! Compares an installed system with the image it was installed from (FR-53, T2).
//!
//! `sheen-verify <kept> <installed>` takes the two mounted file systems and prints every
//! difference, in both directions. `make verify-phone` runs it on a phone that was booted
//! from RAM, so nothing on the phone's storage has a say in the result. It only reads.

mod attributes;

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::io::{self, BufReader, ErrorKind, Read};
use std::path::Path;
use std::process::ExitCode;

use crate::attributes::{open, Attributes};

/// Files that the running system makes or changes. Their content may differ and they may
/// be missing on either side, but they must be plain files of root that nobody else can
/// write or start. A NEW FILE THAT THE SYSTEM KEEPS ON THE ROOTFS NEEDS A LINE HERE.
const MAY_DIFFER: [&str; 5] = [
    // The SSH host keys, which dropbear makes at the first start (decision 22).
    "etc/dropbear/dropbear_ed25519_host_key",
    "etc/dropbear/dropbear_ecdsa_host_key",
    "etc/dropbear/dropbear_rsa_host_key",
    // What was typed in an SSH session.
    "home/root/.ash_history",
    // The stored time (decision 37).
    "var/lib/sheen/clock",
];

/// Folders that the running system makes. What is in them is compared all the same.
const MAY_APPEAR: [&str; 2] = ["var/lib/sheen", "etc/dropbear"];

/// Bits of a mode that the files in `MAY_DIFFER` can't have: writable for others,
/// executable, setuid, setgid.
const DANGEROUS_MODE: u32 = 0o7133;

/// Entry point.
///
/// # Returns
///
/// Success only if nothing differs that shouldn't. An error counts as a difference.
fn main() -> ExitCode {
    let arguments: Vec<OsString> = std::env::args_os().skip(1).collect();

    let [kept, installed] = arguments.as_slice() else {
        eprintln!("usage: sheen-verify <kept> <installed>");
        return ExitCode::FAILURE;
    };

    let mut differences = Vec::new();

    if let Err(error) = compare(Path::new(kept), Path::new(installed), Path::new(""), &mut differences) {
        eprintln!("sheen-verify: {error}");
        return ExitCode::FAILURE;
    }

    for difference in &differences {
        println!("{difference}");
    }

    if differences.is_empty() {
        println!("no differences");
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Compares one file or folder and everything in it.
///
/// # Arguments
///
/// * `kept` - Root of the file system that is right.
/// * `installed` - Root of the one to check.
/// * `path` - The file, seen from the roots.
/// * `differences` - Gets one line for each difference.
///
/// # Errors
///
/// If something can't be read, with its path.
fn compare(kept: &Path, installed: &Path, path: &Path, differences: &mut Vec<String>) -> io::Result<()> {
    let explain = |error: io::Error| io::Error::new(error.kind(), format!("{}: {error}", path.display()));
    let (ours, theirs) = (kept.join(path), installed.join(path));
    let is_known = MAY_DIFFER.iter().any(|known| Path::new(known) == path);

    // Quoted, because a name can contain anything, line ends included.
    let mut report = |what: &str| differences.push(format!("{what}: {path:?}"));

    match (
        attributes(&ours).map_err(explain)?,
        attributes(&theirs).map_err(explain)?,
    ) {
        (None, None) => {}
        (Some(_), None) if is_known => {}
        (Some(_), None) => report("removed"),
        (None, Some(found)) if is_known => check_known(&found, &mut report),
        (None, Some(found)) => {
            let may_appear = MAY_APPEAR.iter().any(|known| Path::new(known) == path);

            if !may_appear || found.kind != "folder" || found.owner != (0, 0) || found.mode & 0o7022 != 0 {
                report("added");
            }

            // Names everything in an added folder, too.
            if found.kind == "folder" {
                compare_entries(kept, installed, path, differences)?;
            }
        }
        (Some(expected), Some(found)) => {
            for what in expected.differences(&found) {
                report(&format!("changed {what}"));
            }

            if is_known {
                check_known(&found, &mut report);
            } else if expected.kind == "file"
                && found.kind == "file"
                && !same_content(&ours, &theirs).map_err(explain)?
            {
                report("changed content");
            }

            if expected.kind == "folder" || found.kind == "folder" {
                compare_entries(kept, installed, path, differences)?;
            }
        }
    }

    Ok(())
}

/// Compares what is in a folder on either side.
///
/// # Arguments
///
/// As for `compare`; `path` is the folder.
///
/// # Errors
///
/// As for `compare`.
fn compare_entries(kept: &Path, installed: &Path, path: &Path, differences: &mut Vec<String>) -> io::Result<()> {
    let mut names = BTreeSet::new();

    for folder in [kept.join(path), installed.join(path)] {
        // A link to a folder isn't one: `read_dir` would follow it.
        if !fs::symlink_metadata(&folder).is_ok_and(|metadata| metadata.is_dir()) {
            continue;
        }

        for entry in fs::read_dir(folder)? {
            names.insert(entry?.file_name());
        }
    }

    names
        .iter()
        .try_for_each(|name| compare(kept, installed, &path.join(name), differences))
}

/// Checks a file whose content may differ. It could still be made into a danger.
///
/// # Arguments
///
/// * `found` - Its attributes on the installed system.
/// * `report` - Gets the difference.
fn check_known(found: &Attributes, report: &mut impl FnMut(&str)) {
    if found.kind != "file" || found.owner != (0, 0) || found.mode & DANGEROUS_MODE != 0 || !found.extended.is_empty() {
        report("not a plain file of root");
    }
}

/// Reads the attributes of a file that may not be there.
///
/// # Arguments
///
/// * `path` - The file.
///
/// # Returns
///
/// The attributes, or nothing if there is no such file.
///
/// # Errors
///
/// If it is there but can't be read.
fn attributes(path: &Path) -> io::Result<Option<Attributes>> {
    match Attributes::read(path) {
        Ok(attributes) => Ok(Some(attributes)),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Compares the content of two regular files.
///
/// # Arguments
///
/// * `one` - The first file.
/// * `other` - The second file.
///
/// # Returns
///
/// True if they are the same.
///
/// # Errors
///
/// If one can't be read.
fn same_content(one: &Path, other: &Path) -> io::Result<bool> {
    let (one, other) = (open(one)?, open(other)?);

    if one.metadata()?.len() != other.metadata()?.len() {
        return Ok(false);
    }

    let mut pairs = BufReader::new(one).bytes().zip(BufReader::new(other).bytes());
    pairs.try_fold(true, |same, (one, other)| Ok(same && one? == other?))
}

#[cfg(test)]
mod tests {
    use std::fs::{create_dir_all, remove_file, set_permissions, write, Permissions};
    use std::os::unix::fs::{symlink, PermissionsExt};
    use std::path::PathBuf;

    use nix::unistd::{getgid, getuid};

    use super::*;

    /// Makes two equal, small systems.
    ///
    /// # Arguments
    ///
    /// * `test` - Test name, to keep folders apart.
    ///
    /// # Returns
    ///
    /// The kept and the installed one.
    ///
    /// # Panics
    ///
    /// If the files can't be written.
    fn systems(test: &str) -> (PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!("sheen-verify-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);

        for system in ["kept", "installed"] {
            let root = base.join(system);
            create_dir_all(root.join("usr/sbin")).unwrap();
            create_dir_all(root.join("etc/dropbear")).unwrap();
            write(root.join("usr/sbin/init"), "program").unwrap();
            set_permissions(root.join("usr/sbin/init"), Permissions::from_mode(0o755)).unwrap();
            write(root.join("etc/config"), "setting").unwrap();
            symlink("usr/sbin", root.join("sbin")).unwrap();
        }

        (base.join("kept"), base.join("installed"))
    }

    /// Compares two systems.
    ///
    /// # Arguments
    ///
    /// * `kept` - The kept one.
    /// * `installed` - The installed one.
    ///
    /// # Returns
    ///
    /// The differences.
    fn differences((kept, installed): &(PathBuf, PathBuf)) -> Vec<String> {
        let mut found = Vec::new();
        compare(kept, installed, Path::new(""), &mut found).unwrap();
        found
    }

    #[test]
    fn fr53_an_untouched_system_has_no_differences() {
        let systems = systems("same");
        assert!(differences(&systems).is_empty());
    }

    #[test]
    fn fr53_every_kind_of_change_is_named() {
        /// Changes the installed system at this place.
        type Change = fn(&Path);

        let changes: [(&str, Change, &[&str]); 10] = [
            (
                "content",
                |root| write(root.join("etc/config"), "Setting").unwrap(),
                &["changed content: \"etc/config\""],
            ),
            (
                "longer",
                |root| write(root.join("etc/config"), "setting and more").unwrap(),
                &["changed content: \"etc/config\""],
            ),
            (
                "mode",
                |root| set_permissions(root.join("usr/sbin/init"), Permissions::from_mode(0o4755)).unwrap(),
                &["changed mode: \"usr/sbin/init\""],
            ),
            (
                "added",
                |root| write(root.join("etc/new\nline"), "").unwrap(),
                &["added: \"etc/new\\nline\""],
            ),
            (
                "folder",
                |root| {
                    create_dir_all(root.join("opt/deep")).unwrap();
                    write(root.join("opt/deep/file"), "").unwrap();
                },
                &["added: \"opt\"", "added: \"opt/deep\"", "added: \"opt/deep/file\""],
            ),
            (
                "removed",
                |root| remove_file(root.join("etc/config")).unwrap(),
                &["removed: \"etc/config\""],
            ),
            (
                "target",
                |root| {
                    remove_file(root.join("sbin")).unwrap();
                    symlink("usr/bin", root.join("sbin")).unwrap();
                },
                &["changed link target: \"sbin\""],
            ),
            (
                "type",
                |root| {
                    remove_file(root.join("etc/config")).unwrap();
                    symlink("/tmp/config", root.join("etc/config")).unwrap();
                },
                &[
                    "changed type: \"etc/config\"",
                    "changed mode: \"etc/config\"",
                    "changed link target: \"etc/config\"",
                ],
            ),
            (
                "root",
                |root| set_permissions(root, Permissions::from_mode(0o777)).unwrap(),
                &["changed mode: \"\""],
            ),
            (
                "case",
                |root| fs::rename(root.join("etc/config"), root.join("etc/Config")).unwrap(),
                &["added: \"etc/Config\"", "removed: \"etc/config\""],
            ),
        ];

        for (name, change, expected) in changes {
            let systems = systems(name);
            change(&systems.1);
            assert_eq!(differences(&systems), expected, "{name}");
        }
    }

    /// Changing the owner takes root, so this compares the attributes themselves.
    #[test]
    fn fr53_owner_and_attributes_are_compared() {
        let (kept, _) = systems("owner");
        let expected = Attributes::read(&kept.join("usr/sbin/init")).unwrap();
        assert_eq!(expected.owner, (getuid().as_raw(), getgid().as_raw()));
        assert!(expected.differences(&expected.clone()).is_empty());

        let mut found = expected.clone();
        found.owner.1 += 1;
        assert_eq!(expected.differences(&found), ["owner"]);

        let mut found = expected.clone();
        found.extended.insert(b"security.capability".to_vec(), vec![1]);
        assert_eq!(expected.differences(&found), ["attributes"]);

        let mut found = expected.clone();
        found.flags = 0x10;
        assert_eq!(expected.differences(&found), ["attributes"]);
    }

    /// Only a plain file of root is accepted in place of a host key. The test's files
    /// belong to its own account, so this checks made-up attributes.
    #[test]
    fn fr53_known_files_must_still_be_harmless() {
        let harmless = Attributes {
            kind: "file".into(),
            owner: (0, 0),
            mode: 0o600,
            target: None,
            extended: Default::default(),
            flags: 0,
        };
        let is_reported = |found: &Attributes| {
            let mut reports = 0;
            check_known(found, &mut |_| reports += 1);
            reports == 1
        };
        assert!(!is_reported(&harmless));

        for mode in [0o4600, 0o700, 0o622, 0o602] {
            assert!(is_reported(&Attributes {
                mode,
                ..harmless.clone()
            }));
        }

        assert!(is_reported(&Attributes {
            owner: (801, 0),
            ..harmless.clone()
        }));
        assert!(is_reported(&Attributes {
            kind: "link".into(),
            ..harmless
        }));
    }

    /// Without root the known files look wrong, but a missing one is fine.
    #[test]
    fn fr53_a_host_key_may_be_there_or_not() {
        let systems = systems("known");
        write(systems.0.join(MAY_DIFFER[0]), "key").unwrap();
        assert!(differences(&systems).is_empty());

        write(systems.1.join("etc/dropbear/another_key"), "key").unwrap();
        assert_eq!(differences(&systems), ["added: \"etc/dropbear/another_key\""]);
    }

    /// What can't be read must never pass as unchanged.
    #[test]
    fn fr53_an_unreadable_file_is_an_error() {
        let systems = systems("unreadable");
        let locked = systems.1.join("etc/config");
        set_permissions(&locked, Permissions::from_mode(0o000)).unwrap();

        // Root can read everything.
        if getuid().is_root() {
            return;
        }

        let result = compare(&systems.0, &systems.1, Path::new(""), &mut Vec::new());
        assert!(result.unwrap_err().to_string().contains("etc/config"));
        set_permissions(&locked, Permissions::from_mode(0o600)).unwrap();
    }
}
