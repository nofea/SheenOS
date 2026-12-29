//! Tests the command line of `sheen-supervisor`: the exit status of `--check`,
//! which is what makes `make check` fail on a bad service file (FR-07), and the
//! refusal to run beside the supervisor that init started (FR-02).

use std::fs;
use std::process::{Command, Output};

/// Runs `sheen-supervisor --check` on a directory holding the given files.
///
/// # Arguments
///
/// * `test` - Test name, to keep directories apart.
/// * `files` - Name and content of each service file.
///
/// # Returns
///
/// The finished process's status and output.
///
/// # Panics
///
/// If the files cannot be written or the program cannot be run.
fn check(test: &str, files: &[(&str, &str)]) -> Output {
    check_dirs(test, &[files])
}

/// Runs `sheen-supervisor --check` on several directories at once.
///
/// # Arguments
///
/// * `test` - Test name, to keep directories apart.
/// * `dirs` - The files of each directory, as name and content.
///
/// # Returns
///
/// The finished process's status and output.
///
/// # Panics
///
/// If the files cannot be written or the program cannot be run.
fn check_dirs(test: &str, dirs: &[&[(&str, &str)]]) -> Output {
    check_with_dev(test, dirs, &[])
}

/// Runs `sheen-supervisor --check` on directories for every image and for developer
/// images.
///
/// # Arguments
///
/// * `test` - Test name, to keep directories apart.
/// * `base` - The files of each directory for every image, as name and content.
/// * `dev` - The files of a directory for developer images, or none for no directory.
///
/// # Returns
///
/// The finished process's status and output.
///
/// # Panics
///
/// If the files cannot be written or the program cannot be run.
fn check_with_dev(test: &str, base: &[&[(&str, &str)]], dev: &[(&str, &str)]) -> Output {
    let root = std::env::temp_dir().join(format!("sheen-check-{test}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let mut command = Command::new(env!("CARGO_BIN_EXE_sheen-supervisor"));
    command.arg("--check");

    for (index, files) in base.iter().copied().chain([dev]).enumerate() {
        if index == base.len() {
            if dev.is_empty() {
                break;
            }

            command.arg("--dev");
        }

        let dir = root.join(index.to_string());
        fs::create_dir_all(&dir).unwrap();

        for (name, content) in files {
            fs::write(dir.join(name), content).unwrap();
        }

        command.arg(dir);
    }

    let output = command.output().unwrap();
    fs::remove_dir_all(&root).unwrap();

    output
}

/// Builds a valid service file with the given dependencies.
///
/// # Arguments
///
/// * `after` - The `after` list as TOML.
///
/// # Returns
///
/// The file's content.
fn service(after: &str) -> String {
    format!("exec = [\"/bin/true\"]\nuser = \"root\"\nafter = {after}\nrestart = \"always\"")
}

#[test]
fn fr07_check_accepts_a_valid_set() {
    let output = check("valid", &[("a.toml", &service("[]")), ("b.toml", &service("[\"a\"]"))]);

    assert!(output.status.success());
    assert!(output.stderr.is_empty());
}

#[test]
fn fr07_check_fails_on_a_malformed_file() {
    let output = check(
        "malformed",
        &[("good.toml", &service("[]")), ("bad.toml", "exec = \"oops\"")],
    );

    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("bad.toml"));
}

#[test]
fn fr07_check_fails_on_a_dependency_cycle() {
    let output = check(
        "cycle",
        &[("a.toml", &service("[\"b\"]")), ("b.toml", &service("[\"a\"]"))],
    );

    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("cycle"));
}

#[test]
fn fr07_check_lets_after_cross_directories() {
    let output = check_dirs(
        "cross",
        &[
            &[("base.toml", &service("[]"))],
            &[("dev.toml", &service("[\"base\"]"))],
        ],
    );

    assert!(output.status.success());
}

#[test]
fn fr07_check_fails_when_two_directories_define_a_service() {
    let output = check_dirs(
        "duplicate",
        &[&[("a.toml", &service("[]"))], &[("a.toml", &service("[]"))]],
    );

    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("defined twice"));
}

/// `capabilities = ["all"]` is for the developer's shell. A release image must not have it.
#[test]
fn t4_check_allows_all_capabilities_only_for_developers() {
    let powerful = format!("{}\ncapabilities = [\"all\"]", service("[]"));
    let output = check("all-base", &[("a.toml", &powerful)]);
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("only developer services"));

    let base = [("b.toml", &*service("[]"))];
    let output = check_with_dev("all-dev", &[&base], &[("a.toml", &powerful)]);
    assert!(output.status.success());
}

#[test]
fn fr02_refuses_to_run_unless_started_by_init() {
    let output = Command::new(env!("CARGO_BIN_EXE_sheen-supervisor")).output().unwrap();

    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("not started by init"));
}

#[test]
fn fr07_check_without_a_directory_is_a_usage_error() {
    let output = Command::new(env!("CARGO_BIN_EXE_sheen-supervisor"))
        .arg("--check")
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("usage"));
}
