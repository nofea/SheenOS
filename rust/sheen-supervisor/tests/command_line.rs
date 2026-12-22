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
    let dir = std::env::temp_dir().join(format!("sheen-check-{test}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    for (name, content) in files {
        fs::write(dir.join(name), content).unwrap();
    }

    let output = Command::new(env!("CARGO_BIN_EXE_sheen-supervisor"))
        .arg("--check")
        .arg(&dir)
        .output()
        .unwrap();
    fs::remove_dir_all(&dir).unwrap();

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
